use gpui::{Div, FontWeight, ParentElement, Styled, div, prelude::*, px};

use super::{
    LogEntryDetail, LogEntryId, LogRowContext,
    filter::{LogLevel, display_log_text, format_local_time},
    parser::{ParsedTrafficLog, parse_mihomo_traffic_log},
};
use crate::{
    app::{
        ManisApp,
        activity::{format_rule_kind, humanize_process_name},
    },
    components::empty_state,
    diagnostics::UiLogEntry,
    localization::{Language, Message, copy},
    mihomo::KernelLogEntry,
    theme::{MONO_FAMILY, Radius, Space, TextRole, Theme},
};

pub(super) const LOG_ROW_HEIGHT: f32 = 38.0;

#[derive(Clone, Copy)]
pub(super) enum LogRowCorners {
    None,
    Top,
    Bottom,
    Both,
}

impl LogRowCorners {
    pub(super) const fn from_edges(top: bool, bottom: bool) -> Self {
        match (top, bottom) {
            (true, true) => Self::Both,
            (true, false) => Self::Top,
            (false, true) => Self::Bottom,
            (false, false) => Self::None,
        }
    }

    const fn round_top(self) -> bool {
        matches!(self, Self::Top | Self::Both)
    }

    const fn round_bottom(self) -> bool {
        matches!(self, Self::Bottom | Self::Both)
    }
}

#[derive(Clone, Copy)]
pub(super) struct LogRowFlags {
    pub(super) selected: bool,
    pub(super) last: bool,
    pub(super) corners: LogRowCorners,
}

struct LogRowShellInput<'a> {
    id: LogEntryId,
    visible_idx: usize,
    level: &'a str,
    timestamp: String,
    columns: Div,
    flags: LogRowFlags,
}

pub(super) fn logs_table_header(language: Language, theme: Theme) -> Div {
    let (time_label, level_label, content_label, rule_label, exit_label) =
        copy::logs::table_headers(language);
    let cell = |text: &'static str| {
        div()
            .text_size(px(11.0))
            .line_height(px(16.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text_tertiary)
            .child(text)
    };
    div()
        .w_full()
        .h(px(32.0))
        .flex_shrink_0()
        .px(Space::Lg.px())
        .rounded_t(Radius::Card.px() - px(1.0))
        .bg(theme.surface_low)
        .border_b_1()
        .border_color(theme.outline_subtle)
        .flex()
        .items_center()
        .gap(Space::Md.px())
        .child(div().w(px(64.0)).flex_shrink_0().child(cell(time_label)))
        .child(div().w(px(54.0)).flex_shrink_0().child(cell(level_label)))
        .child(div().flex_1().min_w_0().child(cell(content_label)))
        .child(div().w(px(136.0)).flex_shrink_0().child(cell(rule_label)))
        .child(
            div()
                .w(px(210.0))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .child(cell(exit_label)),
        )
}

pub(super) fn logs_empty_state(language: Language, no_logs_yet: bool, theme: Theme) -> Div {
    let (title, detail) = if no_logs_yet {
        (
            language.message(Message::NoLogs),
            language
                .localized(copy::logs::LOGS_WILL_APPEAR_HERE_AFTER_MIHOMO_STARTS_OR_MANIS_PERFORMS),
        )
    } else {
        (
            language.message(Message::NoFilterMatches),
            language
                .localized(copy::logs::CLEAR_THE_FILTER_OR_SEARCH_BY_OPERATION_ERROR_MESSAGE_OR),
        )
    };
    empty_state(title, detail, None, theme)
}

pub(super) fn render_detail_row(
    entry: &LogEntryDetail,
    visible_idx: usize,
    flags: LogRowFlags,
    ctx: LogRowContext,
    cx: &mut gpui::Context<ManisApp>,
) -> gpui::Stateful<Div> {
    match entry {
        LogEntryDetail::Kernel(kernel) => render_kernel_row(kernel, visible_idx, flags, ctx, cx),
        LogEntryDetail::Ui(ui) => render_ui_row(ui, visible_idx, flags, ctx, cx),
    }
}

pub(super) fn render_kernel_row(
    entry: &KernelLogEntry,
    visible_idx: usize,
    flags: LogRowFlags,
    ctx: LogRowContext,
    cx: &mut gpui::Context<ManisApp>,
) -> gpui::Stateful<Div> {
    let id = LogEntryId::Kernel(entry.sequence);
    let display = display_log_text(&entry.payload, ctx.language);
    let columns = if let Some(parsed) = parse_mihomo_traffic_log(&display) {
        traffic_log_columns(&parsed, ctx)
    } else {
        plain_log_columns(
            None,
            display.into_owned(),
            format!("K#{:04}", entry.sequence),
            ctx,
        )
    };
    log_row_shell(
        LogRowShellInput {
            id,
            visible_idx,
            level: &entry.level,
            timestamp: format_local_time(entry.timestamp_ms, ctx.offset_seconds),
            columns,
            flags,
        },
        ctx.theme,
        cx,
    )
}

pub(super) fn render_ui_row(
    entry: &UiLogEntry,
    visible_idx: usize,
    flags: LogRowFlags,
    ctx: LogRowContext,
    cx: &mut gpui::Context<ManisApp>,
) -> gpui::Stateful<Div> {
    let id = LogEntryId::Ui(entry.sequence);
    let reference = entry.operation_id.map_or_else(
        || format!("#{:04}", entry.sequence),
        |operation| format!("OP-{operation:04}"),
    );
    let summary = match entry.detail.as_deref() {
        Some(detail) if !detail.is_empty() => format!(
            "{} · {}",
            display_log_text(&entry.event, ctx.language),
            display_log_text(detail, ctx.language),
        ),
        _ => display_log_text(&entry.event, ctx.language).into_owned(),
    };
    let app_tag = ctx.language.localized(copy::logs::APP_TAG);
    let columns = plain_log_columns(Some(app_tag), summary, reference, ctx);
    log_row_shell(
        LogRowShellInput {
            id,
            visible_idx,
            level: &entry.level,
            timestamp: format_local_time(entry.timestamp_ms, ctx.offset_seconds),
            columns,
            flags,
        },
        ctx.theme,
        cx,
    )
}

fn log_row_shell(
    input: LogRowShellInput<'_>,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> gpui::Stateful<Div> {
    let LogRowShellInput {
        id,
        visible_idx,
        level,
        timestamp,
        columns,
        flags,
    } = input;
    let selected_bg = theme.surface_base.blend(theme.action_primary.opacity(0.08));
    let inner_radius = Radius::Card.px() - px(1.0);
    div()
        .id(gpui::ElementId::Name(
            format!("log-row-{visible_idx}").into(),
        ))
        .w_full()
        .h(px(LOG_ROW_HEIGHT))
        .flex_shrink_0()
        .px(Space::Lg.px())
        .flex()
        .items_center()
        .gap(Space::Md.px())
        .cursor_pointer()
        .when(flags.corners.round_top(), |row| row.rounded_t(inner_radius))
        .when(flags.corners.round_bottom(), |row| {
            row.rounded_b(inner_radius)
        })
        .when(flags.selected, |row| row.bg(selected_bg))
        .when(!flags.selected, |row| {
            row.hover(move |style| style.bg(theme.surface_low))
        })
        .when(!flags.last, |row| {
            row.border_b_1().border_color(theme.outline_subtle)
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.toggle_selected_log(id, cx);
        }))
        .child(log_timestamp(timestamp, theme))
        .child(log_level_badge(level, theme))
        .child(columns)
}

fn traffic_log_columns(parsed: &ParsedTrafficLog<'_>, ctx: LogRowContext) -> Div {
    let theme = ctx.theme;
    let mut target_cell = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(6.0))
        .overflow_hidden()
        .child(
            div()
                .flex_shrink_0()
                .font_family(MONO_FAMILY)
                .text_size(px(10.5))
                .line_height(px(15.0))
                .text_color(theme.text_tertiary)
                .child(parsed.protocol.to_owned()),
        );

    if let Some(process) = parsed.process {
        let label = humanize_process_name(process);
        target_cell = target_cell.child(
            div()
                .flex_shrink_0()
                .max_w(px(126.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(theme.surface_low)
                .text_size(px(11.5))
                .line_height(px(16.0))
                .text_color(theme.text_secondary)
                .child(label.to_owned()),
        );
    }

    target_cell = target_cell.child(
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_baseline()
            .overflow_hidden()
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .font_family(MONO_FAMILY)
                    .text_size(TextRole::Data.size())
                    .line_height(TextRole::Data.line_height())
                    .text_color(theme.text_primary)
                    .child(parsed.target_host.to_owned()),
            )
            .when_some(parsed.target_port, |el, port| {
                el.child(
                    div()
                        .flex_shrink_0()
                        .font_family(MONO_FAMILY)
                        .text_size(px(11.5))
                        .line_height(TextRole::Data.line_height())
                        .text_color(theme.text_tertiary)
                        .child(format!(":{port}")),
                )
            }),
    );

    let mut row = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(Space::Md.px())
        .child(target_cell);

    if !ctx.compact {
        row = row
            .child(traffic_rule_cell(parsed, ctx.language, theme))
            .child(traffic_exit_cell(parsed, ctx.language, theme));
    }
    row
}

fn traffic_rule_cell(parsed: &ParsedTrafficLog<'_>, language: Language, theme: Theme) -> Div {
    let mut cell = div()
        .w(px(136.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(5.0))
        .overflow_hidden();

    let Some(raw_kind) = parsed.rule_kind else {
        return cell.child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_tertiary)
                .child("—"),
        );
    };

    let is_fallback = raw_kind.eq_ignore_ascii_case("match");
    let kind_label = format_rule_kind(raw_kind, language);
    cell = cell.child(
        div()
            .flex_shrink_0()
            .px(px(5.0))
            .py(px(1.0))
            .rounded(px(4.0))
            .bg(theme.surface_low)
            .text_size(px(11.0))
            .line_height(px(15.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if is_fallback {
                theme.text_tertiary
            } else {
                theme.text_secondary
            })
            .child(kind_label),
    );

    if let Some(payload) = parsed.rule_payload {
        cell = cell.child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .font_family(MONO_FAMILY)
                .text_size(px(11.5))
                .line_height(px(16.0))
                .text_color(theme.text_secondary)
                .child(payload.to_owned()),
        );
    }
    cell
}

fn traffic_exit_cell(parsed: &ParsedTrafficLog<'_>, language: Language, theme: Theme) -> Div {
    let cell = div()
        .w(px(210.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(6.0))
        .overflow_hidden();

    if parsed.exit.eq_ignore_ascii_case("DIRECT") {
        let label = language.localized(copy::logs::EXIT_DIRECT);
        return cell.child(
            div()
                .px(px(7.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(theme.surface_low)
                .text_size(px(11.5))
                .line_height(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_secondary)
                .child(label),
        );
    }

    if parsed.exit.to_ascii_uppercase().starts_with("REJECT") {
        let label = language.localized(copy::logs::EXIT_REJECT);
        return cell.child(
            div()
                .px(px(7.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(theme.status_error_soft)
                .text_size(px(11.5))
                .line_height(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.status_error)
                .child(label),
        );
    }

    cell.when_some(parsed.group, |el, group| {
        el.child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_right()
                .text_size(px(11.5))
                .line_height(px(16.0))
                .text_color(theme.text_tertiary)
                .child(group.to_owned()),
        )
    })
    .child(
        div()
            .flex_shrink_0()
            .max_w(px(170.0))
            .px(px(7.0))
            .py(px(1.0))
            .rounded(px(4.0))
            .bg(theme.status_success_soft)
            .flex()
            .items_center()
            .gap(px(5.0))
            .overflow_hidden()
            .child(
                div()
                    .w(px(5.0))
                    .h(px(5.0))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(theme.status_success),
            )
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .font_family(MONO_FAMILY)
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.status_success)
                    .child(parsed.exit.to_owned()),
            ),
    )
}

fn plain_log_columns(
    source_tag: Option<&'static str>,
    message: String,
    reference: String,
    ctx: LogRowContext,
) -> Div {
    let theme = ctx.theme;
    let body = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(6.0))
        .overflow_hidden()
        .when_some(source_tag, |el, tag| {
            el.child(
                div()
                    .flex_shrink_0()
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(4.0))
                    .bg(theme.surface_low)
                    .text_size(px(10.5))
                    .line_height(px(15.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_secondary)
                    .child(tag),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .font_family(MONO_FAMILY)
                .text_size(TextRole::Data.size())
                .line_height(TextRole::Data.line_height())
                .text_color(theme.text_primary)
                .child(message),
        );

    let mut row = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(Space::Md.px())
        .child(body);

    if !ctx.compact {
        row = row.child(
            div()
                .flex_shrink_0()
                .font_family(MONO_FAMILY)
                .text_size(TextRole::Metadata.size())
                .line_height(TextRole::Metadata.line_height())
                .text_color(theme.text_tertiary)
                .child(reference),
        );
    }
    row
}

/// Fixed 54px level column: soft semantic pills for ERROR/WARN so problems stand out, and quiet
/// dot-prefixed labels for INFO/DEBUG/TRACE so dense streams stay visually calm.
pub(in crate::app::logs) fn log_level_badge(level: &str, theme: Theme) -> Div {
    let severity = LogLevel::classify(level);
    let (foreground, background) = severity.fill(theme);
    let label: gpui::SharedString = match severity.name() {
        "" => level.to_uppercase().into(),
        name => name.into(),
    };

    if matches!(severity, LogLevel::Error | LogLevel::Warn) {
        return div()
            .w(px(54.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .child(
                div()
                    .h(px(19.0))
                    .px(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(Radius::Badge.px() - px(1.0))
                    .bg(background)
                    .font_family(MONO_FAMILY)
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(foreground)
                    .child(label),
            );
    }

    div()
        .w(px(54.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(5.0))
        .overflow_hidden()
        .child(
            div()
                .w(px(5.0))
                .h(px(5.0))
                .flex_shrink_0()
                .rounded_full()
                .bg(foreground),
        )
        .child(
            div()
                .font_family(MONO_FAMILY)
                .text_size(px(10.5))
                .line_height(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_tertiary)
                .child(label),
        )
}

fn log_timestamp(timestamp: String, theme: Theme) -> Div {
    div()
        .w(px(64.0))
        .flex_shrink_0()
        .font_family(MONO_FAMILY)
        .text_size(TextRole::Metadata.size())
        .line_height(TextRole::Metadata.line_height())
        .text_color(theme.text_tertiary)
        .child(timestamp)
}
