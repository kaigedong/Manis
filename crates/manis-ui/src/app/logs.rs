mod detail;
mod parser;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    ClipboardItem, Div, FontWeight, ParentElement, Rgba, Styled, UniformListScrollHandle, div,
    point, prelude::*, px,
};
use gpui_component::{
    IconName, Selectable as _, Sizable as _,
    button::{Button, ButtonVariant, ButtonVariants},
};
use manis_core::WindowSizeClass;
use manis_profile::{MANIS_EXIT_IP_PROBE_GROUP_NAME, MANIS_GLOBAL_GROUP_NAME};

use super::{
    ManisApp,
    activity::{format_rule_kind, humanize_process_name},
};
use crate::{
    components::{ActionRole, action_button, card_surface, empty_state, style_action_button},
    diagnostics::{UiLogEntry, recent_ui_logs, ui_log_count_since, ui_log_generation},
    localization::{Language, Message, copy},
    mihomo::KernelLogEntry,
    smooth_scroll::{SmoothScrollState, smooth_uniform_list_viewport},
    theme::{ControlSize, MONO_FAMILY, Radius, Space, TextRole, Theme},
};
use detail::log_detail_drawer;
#[cfg_attr(windows, allow(unused_imports))]
pub(crate) use parser::{ParsedTrafficLog, parse_mihomo_traffic_log};

const LOG_ROW_HEIGHT: f32 = 38.0;

/// Persistent UI state for the Logs workspace: source filter, pause snapshot, clear watermarks,
/// scroll anchoring, view-model cache, and the currently inspected entry.
#[derive(Default)]
pub(super) struct LogsWorkspaceState {
    source_filter: LogSourceFilter,
    paused: Option<PausedLogSnapshot>,
    cleared_kernel_seq: u64,
    cleared_ui_seq: u64,
    pub(super) selected: Option<LogEntryId>,
    scroll_handle: UniformListScrollHandle,
    smooth_scroll: SmoothScrollState,
    cached_view: RefCell<Option<CachedLogsView>>,
    anchor_top_entry: Cell<Option<LogEntryId>>,
}

#[derive(Clone, Eq, PartialEq)]
struct LogsViewCacheKey {
    kernel_latest_seq: u64,
    kernel_len: usize,
    ui_generation: u64,
    cleared_kernel_seq: u64,
    cleared_ui_seq: u64,
    paused_len: Option<usize>,
    paused_kernel_seq: Option<u64>,
    paused_ui_seq: Option<u64>,
    source_filter: LogSourceFilter,
    level_filter: LogLevelFilter,
    language: Language,
    normalized_query: String,
}

impl LogsViewCacheKey {
    fn same_live_filter(&self, other: &Self) -> bool {
        self.source_filter == other.source_filter
            && self.level_filter == other.level_filter
            && self.normalized_query == other.normalized_query
            && self.cleared_kernel_seq == other.cleared_kernel_seq
            && self.cleared_ui_seq == other.cleared_ui_seq
            && self.paused_len.is_none()
            && other.paused_len.is_none()
    }
}

struct CachedLogsView {
    key: LogsViewCacheKey,
    view: LogsViewModel,
}

/// Identifies a single kernel or application log entry across live updates.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum LogEntryId {
    Kernel(u64),
    Ui(u64),
}

/// Filters the merged log stream by origin.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum LogSourceFilter {
    #[default]
    All,
    Kernel,
    App,
}

impl LogSourceFilter {
    const ALL: [Self; 3] = [Self::All, Self::Kernel, Self::App];

    const fn slot(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Kernel => "kernel",
            Self::App => "app",
        }
    }

    const fn label(self, language: Language) -> &'static str {
        match (language, self) {
            (Language::SimplifiedChinese, Self::All) => "全部",
            (Language::SimplifiedChinese, Self::Kernel) => "内核",
            (Language::SimplifiedChinese, Self::App) => "应用",
            (Language::English, Self::All) => "All",
            (Language::English, Self::Kernel) => "Kernel",
            (Language::English, Self::App) => "App",
        }
    }

    const fn accepts_kernel(self) -> bool {
        matches!(self, Self::All | Self::Kernel)
    }

    const fn accepts_ui(self) -> bool {
        matches!(self, Self::All | Self::App)
    }
}

/// Owned log entry used for pause snapshots and the inline inspection drawer.
#[derive(Clone)]
pub(super) enum LogEntryDetail {
    Kernel(KernelLogEntry),
    Ui(UiLogEntry),
}

impl LogEntryDetail {
    const fn id(&self) -> LogEntryId {
        match self {
            Self::Kernel(entry) => LogEntryId::Kernel(entry.sequence),
            Self::Ui(entry) => LogEntryId::Ui(entry.sequence),
        }
    }

    pub(super) const fn is_kernel(&self) -> bool {
        matches!(self, Self::Kernel(_))
    }

    pub(super) fn level(&self) -> &str {
        match self {
            Self::Kernel(entry) => &entry.level,
            Self::Ui(entry) => &entry.level,
        }
    }

    pub(super) const fn timestamp_ms(&self) -> u128 {
        match self {
            Self::Kernel(entry) => entry.timestamp_ms,
            Self::Ui(entry) => entry.timestamp_ms,
        }
    }

    pub(super) fn copy_line(&self, language: Language, offset_seconds: i32) -> String {
        let time = format_local_time(self.timestamp_ms(), offset_seconds);
        let level = self.level().to_uppercase();
        match self {
            Self::Kernel(entry) => {
                format!(
                    "{time} {level} {}",
                    display_log_text(&entry.payload, language)
                )
            }
            Self::Ui(entry) => match entry.detail.as_deref() {
                Some(detail) if !detail.is_empty() => format!(
                    "{time} {level} {} · {}",
                    display_log_text(&entry.event, language),
                    display_log_text(detail, language),
                ),
                _ => format!(
                    "{time} {level} {}",
                    display_log_text(&entry.event, language)
                ),
            },
        }
    }
}

struct PausedLogSnapshot {
    entries: Vec<LogEntryDetail>,
    latest_kernel_seq: u64,
    latest_ui_seq: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LogRowRef {
    LiveKernel(usize),
    LiveUi(usize),
    Paused(usize),
}

#[derive(Clone, Copy, Default)]
struct LogSeverityCounts {
    errors: usize,
    warnings: usize,
}

#[derive(Clone)]
struct LogsViewModel {
    rows: Rc<Vec<LogRowRef>>,
    ui_logs: Rc<Vec<UiLogEntry>>,
    counts: LogSeverityCounts,
    pending_while_paused: u64,
    has_any_entries: bool,
}

#[derive(Clone, Copy)]
struct LogRowContext {
    compact: bool,
    language: Language,
    offset_seconds: i32,
    theme: Theme,
}

impl ManisApp {
    /// Count of non-cleared log entries shown in the workspace header subtitle.
    pub(super) fn visible_logs_count(&self) -> usize {
        if let Some(snapshot) = self.logs_state.paused.as_ref() {
            return snapshot.entries.len();
        }
        if self.logs_state.cleared_kernel_seq == 0 && self.logs_state.cleared_ui_seq == 0 {
            return self.kernel_logs.len() + crate::diagnostics::ui_log_count();
        }
        let kernel = self
            .kernel_logs
            .iter()
            .filter(|entry| entry.sequence > self.logs_state.cleared_kernel_seq)
            .count();
        let ui = ui_log_count_since(self.logs_state.cleared_ui_seq);
        kernel + ui
    }

    pub(super) fn logs_workspace(
        &self,
        theme: Theme,
        size_class: WindowSizeClass,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let compact = size_class == WindowSizeClass::Compact;
        let pad_x = if compact {
            Space::Lg.px()
        } else {
            Space::Xl.px()
        };
        let query = logs_search_query(self, cx);
        let normalized_query = query.to_lowercase();
        let level_filter = log_level_filter();
        let source_filter = self.logs_state.source_filter;
        let language = self.language();
        let offset_seconds = local_utc_offset_seconds();
        let view = self.build_logs_view(&normalized_query, level_filter, source_filter, language);
        let selected_detail = self
            .logs_state
            .selected
            .and_then(|id| self.resolve_log_detail(id, &view.ui_logs));

        let toolbar = self.logs_toolbar(
            compact,
            pad_x,
            source_filter,
            level_filter,
            view.counts,
            view.pending_while_paused,
            language,
            theme,
            cx,
        );
        let body = self.logs_table_body(
            view,
            selected_detail,
            !normalized_query.is_empty()
                || level_filter != LogLevelFilter::All
                || source_filter != LogSourceFilter::All,
            pad_x,
            LogRowContext {
                compact,
                language,
                offset_seconds,
                theme,
            },
            cx,
        );

        div()
            .flex_1()
            .h_full()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(theme.surface_base)
            .child(toolbar)
            .child(body)
    }

    #[allow(clippy::too_many_arguments)]
    fn logs_toolbar(
        &self,
        compact: bool,
        pad_x: gpui::Pixels,
        source_filter: LogSourceFilter,
        level_filter: LogLevelFilter,
        counts: LogSeverityCounts,
        pending_while_paused: u64,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let paused = self.logs_state.paused.is_some();
        let pause_action = pause_resume_button(paused, pending_while_paused, language, theme, cx);
        let clear_action = action_button(
            "clear-logs",
            match language {
                Language::SimplifiedChinese => "清空",
                Language::English => "Clear",
            },
            ActionRole::Secondary,
            ControlSize::Compact,
        )
        .on_click(cx.listener(|this, _, _, cx| this.clear_logs_view(cx)));

        let copy_tooltip = format!("{} · {}", logs_copy_label(language), logs_summary(language));
        let copy_action = style_action_button(
            Button::new("copy-logs").icon(IconName::Copy),
            ActionRole::Secondary,
            ControlSize::Icon,
        )
        .accessibility_label(logs_copy_label(language))
        .tooltip(copy_tooltip)
        .on_click(cx.listener(|this, _, _, cx| this.copy_logs_to_clipboard(cx)));

        let refresh_action = action_button(
            "refresh-logs",
            language.message(Message::RefreshData),
            ActionRole::Secondary,
            ControlSize::Compact,
        )
        .icon(IconName::RefreshCw)
        .accessibility_label(language.localized(copy::logs::REFRESH_LOG_DATA))
        .on_click(cx.listener(|this, _, _, cx| this.connect_mihomo(cx)));

        div()
            .flex_shrink_0()
            .px(pad_x)
            .pt(Space::Md.px())
            .pb(px(10.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(Space::Sm.px())
            .child(log_source_segments(source_filter, language, theme, cx))
            .when_some(self.inputs.logs_search.clone(), |header, input| {
                header.child(
                    div()
                        .flex_1()
                        .min_w(px(160.0))
                        .when(compact, gpui::Styled::w_full)
                        .child(input),
                )
            })
            .child(log_level_segments(
                level_filter,
                counts,
                language,
                theme,
                cx,
            ))
            .child(pause_action)
            .child(clear_action)
            .child(copy_action)
            .child(refresh_action)
    }

    fn logs_table_body(
        &self,
        view: LogsViewModel,
        selected_detail: Option<LogEntryDetail>,
        filtered: bool,
        pad_x: gpui::Pixels,
        row_ctx: LogRowContext,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let total = view.rows.len();
        if total == 0 {
            return div()
                .flex_1()
                .min_h_0()
                .px(pad_x)
                .pb(Space::Lg.px())
                .child(logs_empty_state(
                    row_ctx.language,
                    !filtered && !view.has_any_entries,
                    row_ctx.theme,
                ));
        }
        let rows_ref = view.rows;
        let ui_logs = view.ui_logs;
        let selected_id = self.logs_state.selected;
        let has_detail_drawer = selected_detail.is_some();
        let last_index = total.saturating_sub(1);
        let list = gpui::uniform_list(
            "logs-scroll",
            total,
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                range
                    .filter_map(|visible_idx| {
                        this.render_visible_log_row(
                            rows_ref[visible_idx],
                            &ui_logs,
                            visible_idx,
                            last_index,
                            selected_id,
                            has_detail_drawer,
                            row_ctx,
                            cx,
                        )
                    })
                    .collect()
            }),
        );
        let viewport = smooth_uniform_list_viewport(
            "logs-scroll-viewport",
            &self.logs_state.scroll_handle,
            list,
        )
        .smooth_state(&self.logs_state.smooth_scroll)
        .flex_1()
        .min_h_0()
        .w_full();

        let card = card_surface(row_ctx.theme)
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .when(!row_ctx.compact, |card| {
                card.child(logs_table_header(row_ctx.language, row_ctx.theme))
            })
            .child(viewport)
            .when_some(selected_detail, |card, detail| {
                card.child(log_detail_drawer(
                    &detail,
                    row_ctx.offset_seconds,
                    row_ctx.language,
                    row_ctx.theme,
                    cx,
                ))
            });

        div()
            .flex_1()
            .min_h_0()
            .px(pad_x)
            .pb(Space::Lg.px())
            .flex()
            .flex_col()
            .child(card)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_visible_log_row(
        &self,
        row_ref: LogRowRef,
        ui_logs: &[UiLogEntry],
        visible_idx: usize,
        last_index: usize,
        selected_id: Option<LogEntryId>,
        has_detail_drawer: bool,
        row_ctx: LogRowContext,
        cx: &mut gpui::Context<Self>,
    ) -> Option<gpui::Stateful<Div>> {
        let is_last = visible_idx == last_index;
        let corners = LogRowCorners::from_edges(
            row_ctx.compact && visible_idx == 0,
            is_last && !has_detail_drawer,
        );
        let base_flags = LogRowFlags {
            selected: false,
            last: is_last,
            corners,
        };
        match row_ref {
            LogRowRef::LiveKernel(idx) => self.kernel_logs.get(idx).map(|entry| {
                let flags = LogRowFlags {
                    selected: selected_id == Some(LogEntryId::Kernel(entry.sequence)),
                    ..base_flags
                };
                render_kernel_row(entry, visible_idx, flags, row_ctx, cx)
            }),
            LogRowRef::LiveUi(idx) => ui_logs.get(idx).map(|entry| {
                let flags = LogRowFlags {
                    selected: selected_id == Some(LogEntryId::Ui(entry.sequence)),
                    ..base_flags
                };
                render_ui_row(entry, visible_idx, flags, row_ctx, cx)
            }),
            LogRowRef::Paused(idx) => self
                .logs_state
                .paused
                .as_ref()
                .and_then(|snap| snap.entries.get(idx))
                .map(|entry| {
                    let flags = LogRowFlags {
                        selected: selected_id == Some(entry.id()),
                        ..base_flags
                    };
                    render_detail_row(entry, visible_idx, flags, row_ctx, cx)
                }),
        }
    }

    fn log_row_entry_id(&self, row_ref: LogRowRef, ui_logs: &[UiLogEntry]) -> Option<LogEntryId> {
        match row_ref {
            LogRowRef::LiveKernel(idx) => self
                .kernel_logs
                .get(idx)
                .map(|entry| LogEntryId::Kernel(entry.sequence)),
            LogRowRef::LiveUi(idx) => ui_logs.get(idx).map(|entry| LogEntryId::Ui(entry.sequence)),
            LogRowRef::Paused(idx) => self
                .logs_state
                .paused
                .as_ref()
                .and_then(|snap| snap.entries.get(idx))
                .map(LogEntryDetail::id),
        }
    }

    fn anchor_logs_scroll_for_prepended_rows(&self, view: &LogsViewModel) {
        let new_top = view
            .rows
            .first()
            .and_then(|&row| self.log_row_entry_id(row, &view.ui_logs));
        let prev_top = self.logs_state.anchor_top_entry.replace(new_top);
        if self.logs_state.paused.is_some() {
            return;
        }
        let Some(prev_top_id) = prev_top else {
            return;
        };
        if new_top == Some(prev_top_id) {
            return;
        }
        let base_handle = self.logs_state.scroll_handle.0.borrow().base_handle.clone();
        let offset = base_handle.offset();
        let current_y = f32::from(offset.y);
        // Only anchor when the user has scrolled away from the live top edge.
        if current_y >= -1.0 {
            return;
        }
        let Some(prepended) = view
            .rows
            .iter()
            .take(128)
            .position(|&row| self.log_row_entry_id(row, &view.ui_logs) == Some(prev_top_id))
        else {
            return;
        };
        if prepended == 0 {
            return;
        }
        let delta_rows = f32::from(u16::try_from(prepended).unwrap_or(u16::MAX));
        let shift_y = -(delta_rows * LOG_ROW_HEIGHT);
        let max_y = f32::from(base_handle.max_offset().y) + delta_rows * LOG_ROW_HEIGHT;
        let next_y = (current_y + shift_y).clamp(-max_y, 0.0);
        base_handle.set_offset(point(offset.x, px(next_y)));
        self.logs_state.smooth_scroll.shift_by(next_y - current_y);
    }

    fn logs_view_cache_key(
        &self,
        normalized_query: &str,
        level_filter: LogLevelFilter,
        source_filter: LogSourceFilter,
        language: Language,
    ) -> LogsViewCacheKey {
        LogsViewCacheKey {
            kernel_latest_seq: self.kernel_logs.back().map_or(0, |entry| entry.sequence),
            kernel_len: self.kernel_logs.len(),
            ui_generation: ui_log_generation(),
            cleared_kernel_seq: self.logs_state.cleared_kernel_seq,
            cleared_ui_seq: self.logs_state.cleared_ui_seq,
            paused_len: self
                .logs_state
                .paused
                .as_ref()
                .map(|snap| snap.entries.len()),
            paused_kernel_seq: self
                .logs_state
                .paused
                .as_ref()
                .map(|snap| snap.latest_kernel_seq),
            paused_ui_seq: self
                .logs_state
                .paused
                .as_ref()
                .map(|snap| snap.latest_ui_seq),
            source_filter,
            level_filter,
            language,
            normalized_query: normalized_query.to_owned(),
        }
    }

    fn build_logs_view(
        &self,
        normalized_query: &str,
        level_filter: LogLevelFilter,
        source_filter: LogSourceFilter,
        language: Language,
    ) -> LogsViewModel {
        let cache_key =
            self.logs_view_cache_key(normalized_query, level_filter, source_filter, language);
        if let Some(cached) = self.logs_state.cached_view.borrow().as_ref()
            && cached.key == cache_key
        {
            return cached.view.clone();
        }

        let ui_logs = Rc::new(recent_ui_logs());
        let view = if let Some(snapshot) = self.logs_state.paused.as_ref() {
            let live_kernel_seq = self
                .kernel_logs
                .back()
                .map_or(snapshot.latest_kernel_seq, |entry| entry.sequence);
            let live_ui_seq = ui_logs
                .last()
                .map_or(snapshot.latest_ui_seq, |entry| entry.sequence);
            let pending_while_paused = live_kernel_seq
                .saturating_sub(snapshot.latest_kernel_seq)
                .saturating_add(live_ui_seq.saturating_sub(snapshot.latest_ui_seq));
            let (rows, counts) = filter_paused_snapshot(
                &snapshot.entries,
                normalized_query,
                level_filter,
                source_filter,
                language,
            );
            LogsViewModel {
                rows: Rc::new(rows),
                ui_logs,
                counts,
                pending_while_paused,
                has_any_entries: !snapshot.entries.is_empty(),
            }
        } else {
            let (rows, counts, has_any_entries) = merge_and_filter_live_logs(
                self.kernel_logs.iter(),
                &ui_logs,
                self.logs_state.cleared_kernel_seq,
                self.logs_state.cleared_ui_seq,
                normalized_query,
                level_filter,
                source_filter,
                language,
            );
            LogsViewModel {
                rows: Rc::new(rows),
                ui_logs,
                counts,
                pending_while_paused: 0,
                has_any_entries,
            }
        };

        let same_filters = self
            .logs_state
            .cached_view
            .borrow()
            .as_ref()
            .is_some_and(|prev| prev.key.same_live_filter(&cache_key));
        if same_filters {
            self.anchor_logs_scroll_for_prepended_rows(&view);
        } else {
            let new_top = view
                .rows
                .first()
                .and_then(|&row| self.log_row_entry_id(row, &view.ui_logs));
            self.logs_state.anchor_top_entry.set(new_top);
        }
        *self.logs_state.cached_view.borrow_mut() = Some(CachedLogsView {
            key: cache_key,
            view: view.clone(),
        });
        view
    }

    fn resolve_log_detail(&self, id: LogEntryId, ui_logs: &[UiLogEntry]) -> Option<LogEntryDetail> {
        if let Some(snapshot) = self.logs_state.paused.as_ref() {
            return snapshot
                .entries
                .iter()
                .find(|entry| entry.id() == id)
                .cloned();
        }
        match id {
            LogEntryId::Kernel(seq) => self
                .kernel_logs
                .iter()
                .rev()
                .find(|entry| entry.sequence == seq)
                .cloned()
                .map(LogEntryDetail::Kernel),
            LogEntryId::Ui(seq) => ui_logs
                .iter()
                .rev()
                .find(|entry| entry.sequence == seq)
                .cloned()
                .map(LogEntryDetail::Ui),
        }
    }

    fn toggle_logs_paused(&mut self, cx: &mut gpui::Context<Self>) {
        if self.logs_state.paused.is_some() {
            self.logs_state.paused = None;
            cx.notify();
            return;
        }
        let ui_logs = recent_ui_logs();
        let latest_kernel_seq = self
            .kernel_logs
            .back()
            .map_or(self.logs_state.cleared_kernel_seq, |entry| entry.sequence);
        let latest_ui_seq = ui_logs
            .last()
            .map_or(self.logs_state.cleared_ui_seq, |entry| entry.sequence);
        let (refs, _, _) = merge_and_filter_live_logs(
            self.kernel_logs.iter(),
            &ui_logs,
            self.logs_state.cleared_kernel_seq,
            self.logs_state.cleared_ui_seq,
            "",
            LogLevelFilter::All,
            LogSourceFilter::All,
            self.language(),
        );
        let mut entries = Vec::with_capacity(refs.len());
        for row_ref in refs {
            match row_ref {
                LogRowRef::LiveKernel(idx) => {
                    if let Some(entry) = self.kernel_logs.get(idx) {
                        entries.push(LogEntryDetail::Kernel(entry.clone()));
                    }
                }
                LogRowRef::LiveUi(idx) => {
                    if let Some(entry) = ui_logs.get(idx) {
                        entries.push(LogEntryDetail::Ui(entry.clone()));
                    }
                }
                LogRowRef::Paused(_) => {}
            }
        }
        self.logs_state.paused = Some(PausedLogSnapshot {
            entries,
            latest_kernel_seq,
            latest_ui_seq,
        });
        cx.notify();
    }

    fn clear_logs_view(&mut self, cx: &mut gpui::Context<Self>) {
        if let Some(last_kernel) = self.kernel_logs.back() {
            self.logs_state.cleared_kernel_seq =
                self.logs_state.cleared_kernel_seq.max(last_kernel.sequence);
        }
        if let Some(last_ui) = recent_ui_logs().last() {
            self.logs_state.cleared_ui_seq = self.logs_state.cleared_ui_seq.max(last_ui.sequence);
        }
        self.kernel_logs.clear();
        self.logs_state.paused = None;
        self.logs_state.selected = None;
        self.logs_state.anchor_top_entry.set(None);
        *self.logs_state.cached_view.borrow_mut() = None;
        cx.notify();
    }

    fn toggle_selected_log(&mut self, id: LogEntryId, cx: &mut gpui::Context<Self>) {
        if self.logs_state.selected == Some(id) {
            self.logs_state.selected = None;
        } else {
            self.logs_state.selected = Some(id);
        }
        cx.notify();
    }

    /// Copies the entries the current search, source, and level filters leave visible.
    fn copy_logs_to_clipboard(&mut self, cx: &mut gpui::Context<Self>) {
        let normalized_query = logs_search_query(self, cx).to_lowercase();
        let level_filter = log_level_filter();
        let source_filter = self.logs_state.source_filter;
        let language = self.language();
        let offset_seconds = local_utc_offset_seconds();
        let view = self.build_logs_view(&normalized_query, level_filter, source_filter, language);
        let mut lines = Vec::with_capacity(view.rows.len());
        for &row_ref in view.rows.iter() {
            match row_ref {
                LogRowRef::LiveKernel(idx) => {
                    if let Some(entry) = self.kernel_logs.get(idx) {
                        lines.push(
                            LogEntryDetail::Kernel(entry.clone())
                                .copy_line(language, offset_seconds),
                        );
                    }
                }
                LogRowRef::LiveUi(idx) => {
                    if let Some(entry) = view.ui_logs.get(idx) {
                        lines.push(
                            LogEntryDetail::Ui(entry.clone()).copy_line(language, offset_seconds),
                        );
                    }
                }
                LogRowRef::Paused(idx) => {
                    if let Some(entry) = self
                        .logs_state
                        .paused
                        .as_ref()
                        .and_then(|snap| snap.entries.get(idx))
                    {
                        lines.push(entry.copy_line(language, offset_seconds));
                    }
                }
            }
        }
        cx.write_to_clipboard(ClipboardItem::new_string(lines.join("\n")));
        logs_copied(language).clone_into(&mut self.status);
        cx.notify();
    }
}

#[allow(clippy::too_many_arguments)]
fn merge_and_filter_live_logs<'a>(
    kernel_logs: impl ExactSizeIterator<Item = &'a KernelLogEntry>,
    ui_logs: &[UiLogEntry],
    cleared_kernel_seq: u64,
    cleared_ui_seq: u64,
    normalized_query: &str,
    level_filter: LogLevelFilter,
    source_filter: LogSourceFilter,
    language: Language,
) -> (Vec<LogRowRef>, LogSeverityCounts, bool) {
    let mut counts = LogSeverityCounts::default();
    let mut has_any_entries = false;
    let mut candidates = Vec::with_capacity(kernel_logs.len() + ui_logs.len());

    for (idx, entry) in kernel_logs.enumerate() {
        if entry.sequence <= cleared_kernel_seq {
            continue;
        }
        has_any_entries = true;
        if !source_filter.accepts_kernel() {
            continue;
        }
        if !kernel_log_matches(entry, normalized_query, LogLevelFilter::All, language) {
            continue;
        }
        let severity = LogLevel::classify(&entry.level);
        record_severity_count(&mut counts, severity);
        if level_filter.accepts(severity) {
            candidates.push((
                entry.timestamp_ms,
                entry.sequence,
                true,
                LogRowRef::LiveKernel(idx),
            ));
        }
    }

    for (idx, entry) in ui_logs.iter().enumerate() {
        if entry.sequence <= cleared_ui_seq {
            continue;
        }
        has_any_entries = true;
        if !source_filter.accepts_ui() {
            continue;
        }
        if !ui_log_matches(entry, normalized_query, LogLevelFilter::All, language) {
            continue;
        }
        let severity = LogLevel::classify(&entry.level);
        record_severity_count(&mut counts, severity);
        if level_filter.accepts(severity) {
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

fn filter_paused_snapshot(
    entries: &[LogEntryDetail],
    normalized_query: &str,
    level_filter: LogLevelFilter,
    source_filter: LogSourceFilter,
    language: Language,
) -> (Vec<LogRowRef>, LogSeverityCounts) {
    let mut counts = LogSeverityCounts::default();
    let mut rows = Vec::with_capacity(entries.len());
    for (idx, entry) in entries.iter().enumerate() {
        let query_ok = match entry {
            LogEntryDetail::Kernel(k) => {
                source_filter.accepts_kernel()
                    && kernel_log_matches(k, normalized_query, LogLevelFilter::All, language)
            }
            LogEntryDetail::Ui(u) => {
                source_filter.accepts_ui()
                    && ui_log_matches(u, normalized_query, LogLevelFilter::All, language)
            }
        };
        if !query_ok {
            continue;
        }
        let severity = LogLevel::classify(entry.level());
        record_severity_count(&mut counts, severity);
        if level_filter.accepts(severity) {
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

/// The level filter a log stream is narrowed to.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum LogLevelFilter {
    #[default]
    All,
    Error,
    Warn,
    Info,
    Debug,
}

impl LogLevelFilter {
    const ALL: [Self; 5] = [Self::All, Self::Error, Self::Warn, Self::Info, Self::Debug];

    const fn slot(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }

    const fn label(self, language: Language) -> &'static str {
        match (language, self) {
            (Language::SimplifiedChinese, Self::All) => "全部",
            (Language::English, Self::All) => "All",
            (_, Self::Error) => "ERROR",
            (_, Self::Warn) => "WARN",
            (_, Self::Info) => "INFO",
            (_, Self::Debug) => "DEBUG",
        }
    }

    const fn accepts(self, level: LogLevel) -> bool {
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

// A level filter is a view preference the workspace owns no state for, so it is kept beside the
// workspace's own thread of control rather than on the application.
thread_local! {
    static LOG_LEVEL_FILTER: Cell<LogLevelFilter> = const { Cell::new(LogLevelFilter::All) };
}

fn log_level_filter() -> LogLevelFilter {
    LOG_LEVEL_FILTER.with(Cell::get)
}

fn set_log_level_filter(filter: LogLevelFilter) {
    LOG_LEVEL_FILTER.with(|cell| cell.set(filter));
}

/// The severity a log level names, independent of how the kernel spells it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
    Other,
}

impl LogLevel {
    pub(super) fn classify(level: &str) -> Self {
        match level.to_ascii_lowercase().as_str() {
            "error" | "fatal" | "panic" => Self::Error,
            "warn" | "warning" => Self::Warn,
            "info" => Self::Info,
            "debug" => Self::Debug,
            "trace" => Self::Trace,
            _ => Self::Other,
        }
    }

    const fn name(self) -> &'static str {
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
    fn fill(self, theme: Theme) -> (Rgba, Rgba) {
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

fn tinted(theme: Theme, color: Rgba) -> Rgba {
    theme.surface_base.blend(color.opacity(0.1))
}

fn logs_search_query(app: &ManisApp, cx: &gpui::App) -> String {
    app.inputs
        .logs_search
        .as_ref()
        .map(|input| input.read(cx).value().trim().to_owned())
        .unwrap_or_default()
}

fn segment_selected_fill(theme: Theme) -> Rgba {
    if theme.surface_elevated == theme.surface_base {
        theme.surface_high
    } else {
        theme.surface_elevated
    }
}

fn log_source_segments(
    current: LogSourceFilter,
    language: Language,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> Div {
    let selected_fill = segment_selected_fill(theme);
    let mut segments = div().flex().items_center().gap(px(2.0)).h_full();
    for filter in LogSourceFilter::ALL {
        let selected = filter == current;
        let label = filter.label(language);
        segments = segments.child(
            Button::new(format!("log-source-filter-{}", filter.slot()))
                .map(crate::components::primary_button_interaction)
                .debug_selector(move || format!("log-source-filter-{}", filter.slot()))
                .accessibility_label(label)
                .label(label)
                .selected(selected)
                .with_variant(ButtonVariant::Ghost)
                .with_size(gpui_component::Size::Small)
                .h_full()
                .px(px(9.0))
                .rounded(px(6.0))
                .text_size(TextRole::Metadata.size())
                .line_height(TextRole::Metadata.line_height())
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    TextRole::Label.weight()
                })
                .when(selected, |button| {
                    button
                        .bg(selected_fill)
                        .text_color(theme.text_primary)
                        .cursor_pointer()
                })
                .when(!selected, |button| {
                    button.text_color(theme.text_secondary).cursor_pointer()
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if this.logs_state.source_filter != filter {
                        this.logs_state.source_filter = filter;
                        cx.notify();
                    }
                })),
        );
    }
    segmented_container(segments, theme)
}

fn log_level_segments(
    current: LogLevelFilter,
    counts: LogSeverityCounts,
    language: Language,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> Div {
    let selected_fill = segment_selected_fill(theme);
    let mut segments = div().flex().items_center().gap(px(2.0)).h_full();
    for filter in LogLevelFilter::ALL {
        let selected = filter == current;
        let base_label = filter.label(language);
        let badge_count = match filter {
            LogLevelFilter::Error if counts.errors > 0 => Some((counts.errors, theme.status_error)),
            LogLevelFilter::Warn if counts.warnings > 0 => {
                Some((counts.warnings, theme.status_warning))
            }
            _ => None,
        };
        let mut content = div().flex().items_center().gap(px(4.0)).child(base_label);
        if let Some((count, color)) = badge_count {
            content = content.child(
                div()
                    .font_family(MONO_FAMILY)
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color)
                    .child(count.to_string()),
            );
        }
        segments = segments.child(
            Button::new(format!("log-level-filter-{}", filter.slot()))
                .map(crate::components::primary_button_interaction)
                .debug_selector(move || format!("log-level-filter-{}", filter.slot()))
                .accessibility_label(base_label)
                .selected(selected)
                .with_variant(ButtonVariant::Ghost)
                .with_size(gpui_component::Size::Small)
                .h_full()
                .px(px(9.0))
                .rounded(px(6.0))
                .text_size(TextRole::Metadata.size())
                .line_height(TextRole::Metadata.line_height())
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    TextRole::Label.weight()
                })
                .when(selected, |button| {
                    button
                        .bg(selected_fill)
                        .text_color(theme.text_primary)
                        .cursor_pointer()
                })
                .when(!selected, |button| {
                    button.text_color(theme.text_secondary).cursor_pointer()
                })
                .child(content)
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    set_log_level_filter(filter);
                    cx.notify();
                })),
        );
    }
    segmented_container(segments, theme)
}

fn segmented_container(segments: Div, theme: Theme) -> Div {
    div()
        .flex_shrink_0()
        .h(px(28.0))
        .p(px(2.0))
        .rounded(Radius::Control.px())
        .border_1()
        .border_color(theme.outline_subtle)
        .bg(theme.surface_low)
        .flex()
        .items_center()
        .child(segments)
}

fn pause_resume_button(
    paused: bool,
    pending_while_paused: u64,
    language: Language,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> Button {
    let label = match (language, paused, pending_while_paused) {
        (Language::SimplifiedChinese, false, _) => "暂停".to_owned(),
        (Language::SimplifiedChinese, true, 0) => "继续".to_owned(),
        (Language::SimplifiedChinese, true, n) => format!("继续 +{n}"),
        (Language::English, false, _) => "Pause".to_owned(),
        (Language::English, true, 0) => "Resume".to_owned(),
        (Language::English, true, n) => format!("Resume +{n}"),
    };
    let button = action_button(
        "toggle-pause-logs",
        label,
        ActionRole::Secondary,
        ControlSize::Compact,
    )
    .on_click(cx.listener(|this, _, _, cx| this.toggle_logs_paused(cx)));

    if paused {
        button
            .bg(theme.status_warning_soft)
            .text_color(theme.status_warning)
    } else {
        button
    }
}

fn logs_table_header(language: Language, theme: Theme) -> Div {
    let (time_label, level_label, content_label, rule_label, exit_label) = match language {
        Language::SimplifiedChinese => ("时间", "级别", "目标 / 内容", "规则", "出口"),
        Language::English => ("TIME", "LEVEL", "TARGET / MESSAGE", "RULE", "EXIT"),
    };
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

fn logs_empty_state(language: Language, no_logs_yet: bool, theme: Theme) -> Div {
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

#[derive(Clone, Copy)]
enum LogRowCorners {
    None,
    Top,
    Bottom,
    Both,
}

impl LogRowCorners {
    const fn from_edges(top: bool, bottom: bool) -> Self {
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
struct LogRowFlags {
    selected: bool,
    last: bool,
    corners: LogRowCorners,
}

fn render_detail_row(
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

fn render_kernel_row(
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
        id,
        visible_idx,
        &entry.level,
        format_local_time(entry.timestamp_ms, ctx.offset_seconds),
        columns,
        flags,
        ctx.theme,
        cx,
    )
}

fn render_ui_row(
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
    let app_tag = match ctx.language {
        Language::SimplifiedChinese => "应用",
        Language::English => "APP",
    };
    let columns = plain_log_columns(Some(app_tag), summary, reference, ctx);
    log_row_shell(
        id,
        visible_idx,
        &entry.level,
        format_local_time(entry.timestamp_ms, ctx.offset_seconds),
        columns,
        flags,
        ctx.theme,
        cx,
    )
}

#[allow(clippy::too_many_arguments)]
fn log_row_shell(
    id: LogEntryId,
    visible_idx: usize,
    level: &str,
    timestamp: String,
    columns: Div,
    flags: LogRowFlags,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> gpui::Stateful<Div> {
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
        let label = match language {
            Language::SimplifiedChinese => "直连",
            Language::English => "DIRECT",
        };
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
        let label = match language {
            Language::SimplifiedChinese => "拦截",
            Language::English => "REJECT",
        };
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
pub(super) fn log_level_badge(level: &str, theme: Theme) -> Div {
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

/// Replaces internal Mihomo selector identifiers with localized user-facing labels.
pub(super) fn display_log_text(text: &str, language: Language) -> Cow<'_, str> {
    if !text.contains(MANIS_GLOBAL_GROUP_NAME) && !text.contains(MANIS_EXIT_IP_PROBE_GROUP_NAME) {
        return Cow::Borrowed(text);
    }
    let global_label = match language {
        Language::English => "Global",
        Language::SimplifiedChinese => "全局",
    };
    let exit_ip_probe_label = match language {
        Language::English => "Exit IP probe",
        Language::SimplifiedChinese => "出口探测",
    };
    Cow::Owned(
        text.replace(MANIS_GLOBAL_GROUP_NAME, global_label)
            .replace(MANIS_EXIT_IP_PROBE_GROUP_NAME, exit_ip_probe_label),
    )
}

fn ui_log_matches(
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

fn kernel_log_matches(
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

fn logs_summary(language: Language) -> String {
    copy::logs::summary(language)
}

fn logs_copied(language: Language) -> &'static str {
    match language {
        Language::English => "Visible logs copied.",
        Language::SimplifiedChinese => "已复制当前可见日志。",
    }
}

fn logs_copy_label(language: Language) -> &'static str {
    match language {
        Language::English => "Copy the visible logs",
        Language::SimplifiedChinese => "复制当前可见的日志",
    }
}

fn local_utc_offset_seconds() -> i32 {
    // `ZonedDateTime` falls back to an unknown UTC zone when the system zone is unreadable,
    // and `try_from` avoids panicking if the system clock is out of range.
    jiff::ZonedDateTime::try_from(std::time::SystemTime::now())
        .map_or(0, |zdt| zdt.offset().seconds())
}

/// Renders a timestamp on the viewer's own wall clock.
fn format_local_time(timestamp_ms: u128, offset_seconds: i32) -> String {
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
pub(super) fn format_local_time_ms(timestamp_ms: u128, offset_seconds: i32) -> String {
    let millis = timestamp_ms % 1_000;
    format!(
        "{}.{millis:03}",
        format_local_time(timestamp_ms, offset_seconds)
    )
}

#[cfg(test)]
mod tests {
    use crate::diagnostics::UiLogEntry;
    use crate::mihomo::KernelLogEntry;

    #[test]
    fn log_time_is_shown_in_the_local_offset() {
        // 01:02:03 UTC on each viewer's own wall clock.
        assert_eq!(super::format_local_time(3_723_000, 8 * 3_600), "09:02:03");
        assert_eq!(super::format_local_time(3_723_000, 0), "01:02:03");
        // Half-hour zones such as India must not be rounded away.
        assert_eq!(
            super::format_local_time(3_723_000, 5 * 3_600 + 1_800),
            "06:32:03"
        );
    }

    #[test]
    fn a_local_offset_may_move_the_clock_across_midnight() {
        // 02:00:00 UTC is the previous evening in New York.
        assert_eq!(super::format_local_time(7_200_000, -5 * 3_600), "21:00:00");
        // 23:00:00 UTC is the next morning in Shanghai.
        assert_eq!(super::format_local_time(82_800_000, 8 * 3_600), "07:00:00");
    }

    #[test]
    fn severity_drives_the_level_colour() {
        let theme = crate::theme::Theme::light();

        assert_eq!(
            super::LogLevel::classify("ERROR").fill(theme).0,
            theme.status_error
        );
        assert_eq!(
            super::LogLevel::classify("WARN").fill(theme).0,
            theme.status_warning
        );
        assert_eq!(
            super::LogLevel::classify("INFO").fill(theme).0,
            theme.log_info
        );
        assert_eq!(
            super::LogLevel::classify("DEBUG").fill(theme).0,
            theme.log_debug
        );
        assert_eq!(
            super::LogLevel::classify("TRACE").fill(theme).0,
            theme.log_trace
        );
    }

    #[test]
    fn kernel_level_spellings_map_to_the_same_colours() {
        let theme = crate::theme::Theme::dark();

        // Mihomo writes "warning" and lowercases everything.
        assert_eq!(
            super::LogLevel::classify("warning").fill(theme).0,
            theme.status_warning
        );
        assert_eq!(
            super::LogLevel::classify("warn").fill(theme).0,
            theme.status_warning
        );
        assert_eq!(
            super::LogLevel::classify("error").fill(theme).0,
            theme.status_error
        );
        assert_eq!(
            super::LogLevel::classify("fatal").fill(theme).0,
            theme.status_error
        );
        assert_eq!(
            super::LogLevel::classify("panic").fill(theme).0,
            theme.status_error
        );
        assert_eq!(
            super::LogLevel::classify("info").fill(theme).0,
            theme.log_info
        );
        assert_eq!(
            super::LogLevel::classify("debug").fill(theme).0,
            theme.log_debug
        );
        assert_eq!(
            super::LogLevel::classify("trace").fill(theme).0,
            theme.log_trace
        );
        // An unknown level must stay legible rather than borrow a severity colour.
        assert_eq!(
            super::LogLevel::classify("silly").fill(theme).0,
            theme.text_secondary
        );
    }

    #[test]
    fn log_levels_are_visually_distinct_in_both_themes() {
        for theme in [crate::theme::Theme::light(), crate::theme::Theme::dark()] {
            let colors = [
                theme.log_trace,
                theme.log_debug,
                theme.log_info,
                theme.status_warning,
                theme.status_error,
            ];
            for (index, color) in colors.iter().enumerate() {
                for other in &colors[index + 1..] {
                    assert_ne!(color, other);
                }
                assert_ne!(*color, theme.action_primary);
                assert_ne!(*color, theme.text_tertiary);
            }
        }
    }

    #[test]
    fn log_summary_uses_selected_language() {
        assert_eq!(
            super::logs_summary(crate::localization::Language::English),
            "Sensitive data hidden"
        );
        assert_eq!(
            super::logs_summary(crate::localization::Language::SimplifiedChinese),
            "敏感信息已隐藏"
        );
    }

    #[test]
    fn log_filter_matches_event_detail_level_and_operation_number() {
        let entry = UiLogEntry {
            sequence: 12,
            timestamp_ms: 0,
            level: "ERROR".to_owned(),
            operation_id: Some(5),
            event: "proxy.mode.failed".to_owned(),
            detail: Some("helper timed out".to_owned()),
        };

        for query in ["proxy", "ERROR", "timed out", "op-0005", "12", ""] {
            assert!(super::ui_log_matches(
                &entry,
                &query.to_lowercase(),
                super::LogLevelFilter::All,
                crate::localization::Language::English,
            ));
        }
        assert!(!super::ui_log_matches(
            &entry,
            "routing",
            super::LogLevelFilter::All,
            crate::localization::Language::English,
        ));
    }

    /// The level filter narrows by severity, and DEBUG keeps the finer TRACE lines visible.
    #[test]
    fn the_level_filter_narrows_by_severity() {
        let entries = [
            ("ERROR", super::LogLevelFilter::Error),
            ("warning", super::LogLevelFilter::Warn),
            ("info", super::LogLevelFilter::Info),
            ("debug", super::LogLevelFilter::Debug),
            ("trace", super::LogLevelFilter::Debug),
        ];
        for (level, filter) in entries {
            for candidate in super::LogLevelFilter::ALL {
                let kept = super::ui_log_matches(
                    &UiLogEntry {
                        sequence: 1,
                        timestamp_ms: 0,
                        level: level.to_owned(),
                        operation_id: None,
                        event: "kernel.started".to_owned(),
                        detail: None,
                    },
                    "",
                    candidate,
                    crate::localization::Language::English,
                );
                let expected = candidate == super::LogLevelFilter::All || candidate == filter;
                assert_eq!(kept, expected, "{level} under {candidate:?}");
            }
        }
    }

    /// Copying puts exactly the entries the filter leaves visible on the clipboard.
    #[gpui::test]
    fn copying_logs_writes_the_visible_entries_to_the_clipboard(cx: &mut gpui::TestAppContext) {
        use gpui::{AppContext as _, ClipboardItem};

        cx.update(crate::init);
        let mut app = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| super::ManisApp::with_fixture_controller("http://127.0.0.1:1"));
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.expect("fixture app");
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.write_to_clipboard(ClipboardItem::new_string(String::new()));

        crate::diagnostics::record_event(
            crate::diagnostics::LogLevel::Info,
            "logs.copy.fixture",
            "visible detail",
        );
        super::set_log_level_filter(super::LogLevelFilter::Info);

        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            app.update(cx, super::ManisApp::copy_logs_to_clipboard);
        });

        let copied = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .expect("clipboard text");
        assert!(copied.contains("logs.copy.fixture"), "{copied}");
        assert!(!copied.contains("workspace."), "{copied}");
        app.read_with(cx, |app, _| {
            // The notice follows the interface language, which the fixture resolves from the
            // host locale, so assert the pair rather than one fixed translation.
            assert_eq!(app.status, super::logs_copied(app.language()));
        });
        super::set_log_level_filter(super::LogLevelFilter::All);
    }

    #[test]
    fn the_level_filter_labels_match_the_design_copy() {
        for (filter, chinese, english) in [
            (super::LogLevelFilter::All, "全部", "All"),
            (super::LogLevelFilter::Error, "ERROR", "ERROR"),
            (super::LogLevelFilter::Warn, "WARN", "WARN"),
            (super::LogLevelFilter::Info, "INFO", "INFO"),
            (super::LogLevelFilter::Debug, "DEBUG", "DEBUG"),
        ] {
            assert_eq!(
                filter.label(crate::localization::Language::SimplifiedChinese),
                chinese
            );
            assert_eq!(
                filter.label(crate::localization::Language::English),
                english
            );
        }
    }

    #[test]
    fn the_level_tag_shows_one_canonical_label_per_severity() {
        assert_eq!(super::LogLevel::classify("warning").name(), "WARN");
        assert_eq!(super::LogLevel::classify("fatal").name(), "ERROR");
        assert_eq!(super::LogLevel::classify("silly").name(), "");
    }

    #[test]
    fn internal_group_names_are_humanized_in_display_and_search() {
        let probe =
            "[TCP] 127.0.0.1:60626 --> api.ipify.org:443 using __MANIS_EXIT_IP_PROBE__[AU 01]";
        assert_eq!(
            super::display_log_text(probe, crate::localization::Language::SimplifiedChinese),
            "[TCP] 127.0.0.1:60626 --> api.ipify.org:443 using 出口探测[AU 01]"
        );
        assert_eq!(
            super::display_log_text(probe, crate::localization::Language::English),
            "[TCP] 127.0.0.1:60626 --> api.ipify.org:443 using Exit IP probe[AU 01]"
        );

        let global = "match Match using __MANIS_GLOBAL__[HK 01]";
        assert_eq!(
            super::display_log_text(global, crate::localization::Language::SimplifiedChinese),
            "match Match using 全局[HK 01]"
        );
        assert_eq!(
            super::display_log_text(global, crate::localization::Language::English),
            "match Match using Global[HK 01]"
        );

        let entry = KernelLogEntry {
            sequence: 7,
            level: "info".to_owned(),
            payload: probe.to_owned(),
            timestamp_ms: 0,
        };
        assert!(super::kernel_log_matches(
            &entry,
            "出口探测",
            super::LogLevelFilter::All,
            crate::localization::Language::SimplifiedChinese,
        ));
        assert!(!super::kernel_log_matches(
            &entry,
            "__manis_exit_ip_probe__",
            super::LogLevelFilter::All,
            crate::localization::Language::SimplifiedChinese,
        ));
        assert!(super::kernel_log_matches(
            &entry,
            "exit ip probe",
            super::LogLevelFilter::All,
            crate::localization::Language::English,
        ));
    }

    #[test]
    fn live_merge_interleaves_kernel_and_app_logs_chronologically_and_counts_severities() {
        let kernel = [
            KernelLogEntry {
                sequence: 1,
                level: "info".to_owned(),
                payload: "older kernel".to_owned(),
                timestamp_ms: 1_000,
            },
            KernelLogEntry {
                sequence: 2,
                level: "error".to_owned(),
                payload: "newest kernel".to_owned(),
                timestamp_ms: 3_000,
            },
        ];
        let ui = [UiLogEntry {
            sequence: 5,
            timestamp_ms: 2_000,
            level: "WARN".to_owned(),
            operation_id: Some(9),
            event: "middle.ui.event".to_owned(),
            detail: None,
        }];

        let (rows, counts, has_any) = super::merge_and_filter_live_logs(
            kernel.iter(),
            &ui,
            0,
            0,
            "",
            super::LogLevelFilter::All,
            super::LogSourceFilter::All,
            crate::localization::Language::English,
        );
        assert!(has_any);
        assert_eq!(counts.errors, 1);
        assert_eq!(counts.warnings, 1);
        assert_eq!(
            rows,
            vec![
                super::LogRowRef::LiveKernel(1),
                super::LogRowRef::LiveUi(0),
                super::LogRowRef::LiveKernel(0),
            ]
        );

        let (app_only, app_counts, _) = super::merge_and_filter_live_logs(
            kernel.iter(),
            &ui,
            0,
            0,
            "",
            super::LogLevelFilter::All,
            super::LogSourceFilter::App,
            crate::localization::Language::English,
        );
        assert_eq!(app_only, vec![super::LogRowRef::LiveUi(0)]);
        assert_eq!(app_counts.errors, 0);
        assert_eq!(app_counts.warnings, 1);
    }

    #[test]
    fn clear_watermarks_hide_older_entries_without_blocking_newer_ones() {
        let kernel = [
            KernelLogEntry {
                sequence: 10,
                level: "info".to_owned(),
                payload: "cleared".to_owned(),
                timestamp_ms: 1_000,
            },
            KernelLogEntry {
                sequence: 11,
                level: "info".to_owned(),
                payload: "kept".to_owned(),
                timestamp_ms: 2_000,
            },
        ];
        let ui = [
            UiLogEntry {
                sequence: 4,
                timestamp_ms: 1_500,
                level: "ERROR".to_owned(),
                operation_id: None,
                event: "cleared.ui".to_owned(),
                detail: None,
            },
            UiLogEntry {
                sequence: 5,
                timestamp_ms: 2_500,
                level: "INFO".to_owned(),
                operation_id: None,
                event: "kept.ui".to_owned(),
                detail: None,
            },
        ];

        let (rows, counts, has_any) = super::merge_and_filter_live_logs(
            kernel.iter(),
            &ui,
            10,
            4,
            "",
            super::LogLevelFilter::All,
            super::LogSourceFilter::All,
            crate::localization::Language::English,
        );
        assert!(has_any);
        assert_eq!(counts.errors, 0);
        assert_eq!(
            rows,
            vec![super::LogRowRef::LiveUi(1), super::LogRowRef::LiveKernel(1),]
        );
    }

    #[gpui::test]
    fn logs_scroll_anchors_viewport_when_new_entries_arrive_while_scrolled_down(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::{AppContext as _, point, px};
        use manis_core::PrimaryWorkspace;

        cx.update(crate::init);
        let mut app = None;
        let (_, window_cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| {
                let mut app =
                    crate::app::ManisApp::with_fixture_controller("http://127.0.0.1:9090");
                app.primary_workspace = PrimaryWorkspace::Logs;
                app.logs_state.source_filter = super::LogSourceFilter::Kernel;
                for seq in 1..=60_u64 {
                    app.kernel_logs.push_back(KernelLogEntry {
                        sequence: seq,
                        level: "info".to_owned(),
                        payload: format!("log entry {seq}"),
                        timestamp_ms: u128::from(seq) * 1_000,
                    });
                }
                app
            });
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.expect("fixture app");

        // Initial render at top: prepending new logs stays pinned at y == 0.
        window_cx.update(|window, cx| window.draw(cx).clear(cx));
        window_cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.kernel_logs.push_back(KernelLogEntry {
                    sequence: 61,
                    level: "info".to_owned(),
                    payload: "new top log 61".to_owned(),
                    timestamp_ms: 61_000,
                });
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        let offset_at_top = window_cx.update(|_, cx| {
            app.read_with(cx, |app, _| {
                app.logs_state
                    .scroll_handle
                    .0
                    .borrow()
                    .base_handle
                    .offset()
                    .y
            })
        });
        assert_eq!(offset_at_top, px(0.0));

        // Scroll down 200px into older logs, then prepend 3 newer entries.
        window_cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                let base = app.logs_state.scroll_handle.0.borrow().base_handle.clone();
                base.set_offset(point(px(0.0), px(-200.0)));
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        window_cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                for seq in 62..=64_u64 {
                    app.kernel_logs.push_back(KernelLogEntry {
                        sequence: seq,
                        level: "info".to_owned(),
                        payload: format!("new log {seq}"),
                        timestamp_ms: u128::from(seq) * 1_000,
                    });
                }
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        let anchored_y = window_cx.update(|_, cx| {
            app.read_with(cx, |app, _| {
                app.logs_state
                    .scroll_handle
                    .0
                    .borrow()
                    .base_handle
                    .offset()
                    .y
            })
        });
        assert!(
            (f32::from(anchored_y) - (-200.0 - 3.0 * super::LOG_ROW_HEIGHT)).abs() < 1.0,
            "expected scroll offset to shift by 3 rows (-314px), got {anchored_y:?}"
        );
    }
}
