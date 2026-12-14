use std::borrow::Cow;

use gpui::Rgba;
use manis_profile::{MANIS_EXIT_IP_PROBE_GROUP_NAME, MANIS_GLOBAL_GROUP_NAME};

use super::{LogEntryDetail, LogRowRef, LogSeverityCounts};
use crate::{
    diagnostics::UiLogEntry,
    localization::{Language, copy},
    mihomo::KernelLogEntry,
    theme::Theme,
};

/// Filters the merged log stream by origin.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum LogSourceFilter {
    #[default]
    All,
    Kernel,
    App,
}

impl LogSourceFilter {
    pub(super) const ALL: [Self; 3] = [Self::All, Self::Kernel, Self::App];

    pub(super) const fn slot(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Kernel => "kernel",
            Self::App => "app",
        }
    }

    pub(super) const fn label(self, language: Language) -> &'static str {
        match self {
            Self::All => language.localized(copy::logs::SOURCE_ALL),
            Self::Kernel => language.localized(copy::logs::SOURCE_KERNEL),
            Self::App => language.localized(copy::logs::SOURCE_APP),
        }
    }

    pub(super) const fn accepts_kernel(self) -> bool {
        matches!(self, Self::All | Self::Kernel)
    }

    pub(super) const fn accepts_ui(self) -> bool {
        matches!(self, Self::All | Self::App)
    }
}

/// The level filter a log stream is narrowed to.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum LogLevelFilter {
    #[default]
    All,
    Error,
    Warn,
    Info,
    Debug,
}

impl LogLevelFilter {
    pub(super) const ALL: [Self; 5] = [Self::All, Self::Error, Self::Warn, Self::Info, Self::Debug];

    pub(super) const fn slot(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }

    pub(super) const fn label(self, language: Language) -> &'static str {
        match self {
            Self::All => language.localized(copy::logs::SOURCE_ALL),
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
        }
    }

    pub(super) const fn accepts(self, level: LogLevel) -> bool {
        match self {
            Self::All => true,
            Self::Error => matches!(level, LogLevel::Error),
            Self::Warn => matches!(level, LogLevel::Warn),
            Self::Info => matches!(level, LogLevel::Info),
            // TRACE is finer than DEBUG, so the debug filter keeps it visible.
            Self::Debug => matches!(level, LogLevel::Debug | LogLevel::Trace),
        }
    }
}

/// The severity a log level names, independent of how the kernel spells it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::app::logs) enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
    Other,
}

impl LogLevel {
    pub(in crate::app::logs) fn classify(level: &str) -> Self {
        match level.to_ascii_lowercase().as_str() {
            "error" | "fatal" | "panic" => Self::Error,
            "warn" | "warning" => Self::Warn,
            "info" => Self::Info,
            "debug" => Self::Debug,
            "trace" => Self::Trace,
            _ => Self::Other,
        }
    }

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
            Self::Trace => "TRACE",
            Self::Other => "",
        }
    }

    /// The tag's colour pair: status soft fills for the two warning tones, a tint of the level
    /// colour everywhere else, so no level borrows a colour it does not own.
    pub(super) fn fill(self, theme: Theme) -> (Rgba, Rgba) {
        match self {
            Self::Error => (theme.status_error, theme.status_error_soft),
            Self::Warn => (theme.status_warning, theme.status_warning_soft),
            Self::Info => (theme.log_info, tinted(theme, theme.log_info)),
            Self::Debug => (theme.log_debug, tinted(theme, theme.log_debug)),
            Self::Trace => (theme.log_trace, tinted(theme, theme.log_trace)),
            Self::Other => (theme.text_secondary, theme.surface_low),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct LogClearWatermarks {
    pub(super) kernel_seq: u64,
    pub(super) ui_seq: u64,
}

#[derive(Clone, Copy)]
pub(super) struct LogFilterQuery<'a> {
    pub(super) normalized_query: &'a str,
    pub(super) level_filter: LogLevelFilter,
    pub(super) source_filter: LogSourceFilter,
    pub(super) language: Language,
}

pub(super) fn merge_and_filter_live_logs<'a>(
    kernel_logs: impl ExactSizeIterator<Item = &'a KernelLogEntry>,
    ui_logs: &[UiLogEntry],
    watermarks: LogClearWatermarks,
    query: LogFilterQuery<'_>,
) -> (Vec<LogRowRef>, LogSeverityCounts, bool) {
    let mut counts = LogSeverityCounts::default();
    let mut has_any_entries = false;
    let mut candidates = Vec::with_capacity(kernel_logs.len() + ui_logs.len());

    for (idx, entry) in kernel_logs.enumerate() {
        if entry.sequence <= watermarks.kernel_seq {
            continue;
        }
        has_any_entries = true;
        if !query.source_filter.accepts_kernel() {
            continue;
        }
        if !kernel_log_matches(
            entry,
            query.normalized_query,
            LogLevelFilter::All,
            query.language,
        ) {
            continue;
        }
        let severity = LogLevel::classify(&entry.level);
        record_severity_count(&mut counts, severity);
        if query.level_filter.accepts(severity) {
            candidates.push((
                entry.timestamp_ms,
                entry.sequence,
                true,
                LogRowRef::LiveKernel(idx),
            ));
        }
    }

    for (idx, entry) in ui_logs.iter().enumerate() {
        if entry.sequence <= watermarks.ui_seq {
            continue;
        }
        has_any_entries = true;
        if !query.source_filter.accepts_ui() {
            continue;
        }
        if !ui_log_matches(
            entry,
            query.normalized_query,
            LogLevelFilter::All,
            query.language,
        ) {
            continue;
        }
        let severity = LogLevel::classify(&entry.level);
        record_severity_count(&mut counts, severity);
        if query.level_filter.accepts(severity) {
            candidates.push((
                entry.timestamp_ms,
                entry.sequence,
                false,
                LogRowRef::LiveUi(idx),
            ));
        }
    }

    candidates.sort_unstable_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| right.1.cmp(&left.1))
            .then_with(|| right.2.cmp(&left.2))
    });
    let rows = candidates.into_iter().map(|item| item.3).collect();
    (rows, counts, has_any_entries)
}

pub(super) fn filter_paused_snapshot(
    entries: &[LogEntryDetail],
    query: LogFilterQuery<'_>,
) -> (Vec<LogRowRef>, LogSeverityCounts) {
    let mut counts = LogSeverityCounts::default();
    let mut rows = Vec::with_capacity(entries.len());
    for (idx, entry) in entries.iter().enumerate() {
        let query_ok = match entry {
            LogEntryDetail::Kernel(k) => {
                query.source_filter.accepts_kernel()
                    && kernel_log_matches(
                        k,
                        query.normalized_query,
                        LogLevelFilter::All,
                        query.language,
                    )
            }
            LogEntryDetail::Ui(u) => {
                query.source_filter.accepts_ui()
                    && ui_log_matches(
                        u,
                        query.normalized_query,
                        LogLevelFilter::All,
                        query.language,
                    )
            }
        };
        if !query_ok {
            continue;
        }
        let severity = LogLevel::classify(entry.level());
        record_severity_count(&mut counts, severity);
        if query.level_filter.accepts(severity) {
            rows.push(LogRowRef::Paused(idx));
        }
    }
    (rows, counts)
}

const fn record_severity_count(counts: &mut LogSeverityCounts, severity: LogLevel) {
    match severity {
        LogLevel::Error => counts.errors += 1,
        LogLevel::Warn => counts.warnings += 1,
        _ => {}
    }
}

fn tinted(theme: Theme, color: Rgba) -> Rgba {
    theme.surface_base.blend(color.opacity(0.1))
}

/// Replaces internal Mihomo selector identifiers with localized user-facing labels.
pub(in crate::app::logs) fn display_log_text(text: &str, language: Language) -> Cow<'_, str> {
    if !text.contains(MANIS_GLOBAL_GROUP_NAME) && !text.contains(MANIS_EXIT_IP_PROBE_GROUP_NAME) {
        return Cow::Borrowed(text);
    }
    let global_label = language.localized(copy::logs::GLOBAL_GROUP_LABEL);
    let exit_ip_probe_label = language.localized(copy::logs::EXIT_IP_PROBE_LABEL);
    Cow::Owned(
        text.replace(MANIS_GLOBAL_GROUP_NAME, global_label)
            .replace(MANIS_EXIT_IP_PROBE_GROUP_NAME, exit_ip_probe_label),
    )
}

pub(super) fn ui_log_matches(
    entry: &UiLogEntry,
    normalized_query: &str,
    filter: LogLevelFilter,
    language: Language,
) -> bool {
    if !filter.accepts(LogLevel::classify(&entry.level)) {
        return false;
    }
    if normalized_query.is_empty() {
        return true;
    }
    let operation = entry
        .operation_id
        .map(|operation| format!("op-{operation:04}"));
    let event = display_log_text(&entry.event, language);
    let detail = entry
        .detail
        .as_deref()
        .map(|value| display_log_text(value, language));
    [
        Some(event.as_ref()),
        Some(entry.level.as_str()),
        detail.as_deref(),
        operation.as_deref(),
    ]
    .into_iter()
    .flatten()
    .any(|value| value.to_lowercase().contains(normalized_query))
        || entry.sequence.to_string().contains(normalized_query)
}

pub(super) fn kernel_log_matches(
    entry: &KernelLogEntry,
    normalized_query: &str,
    filter: LogLevelFilter,
    language: Language,
) -> bool {
    if !filter.accepts(LogLevel::classify(&entry.level)) {
        return false;
    }
    if normalized_query.is_empty() {
        return true;
    }
    entry.level.to_lowercase().contains(normalized_query)
        || display_log_text(&entry.payload, language)
            .to_lowercase()
            .contains(normalized_query)
        || format!("k#{:04}", entry.sequence).contains(normalized_query)
}

pub(super) fn local_utc_offset_seconds() -> i32 {
    crate::telemetry::local_utc_offset_seconds()
}

/// Renders a timestamp on the viewer's own wall clock.
pub(super) fn format_local_time(timestamp_ms: u128, offset_seconds: i32) -> String {
    // Reducing to one day first keeps the value trivially in range for the signed arithmetic.
    let day_seconds = i64::try_from(timestamp_ms / 1_000 % 86_400).unwrap_or(0);
    // `rem_euclid` keeps a westward offset from underflowing into a negative clock.
    let seconds = (day_seconds + i64::from(offset_seconds)).rem_euclid(86_400);
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3_600,
        seconds % 3_600 / 60,
        seconds % 60
    )
}

/// Renders a millisecond-precision timestamp for the inspection drawer.
pub(in crate::app::logs) fn format_local_time_ms(
    timestamp_ms: u128,
    offset_seconds: i32,
) -> String {
    let millis = timestamp_ms % 1_000;
    format!(
        "{}.{millis:03}",
        format_local_time(timestamp_ms, offset_seconds)
    )
}
