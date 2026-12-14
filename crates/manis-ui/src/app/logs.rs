mod detail;
mod filter;
mod parser;
mod rows;
#[cfg(test)]
mod tests;
mod toolbar;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    ClipboardItem, Div, ParentElement, Styled, UniformListScrollHandle, div, point, prelude::*, px,
};
use manis_core::WindowSizeClass;

use super::ManisApp;
use crate::{
    components::card_surface,
    diagnostics::{UiLogEntry, recent_ui_logs, ui_log_count_since, ui_log_generation},
    localization::Language,
    mihomo::KernelLogEntry,
    smooth_scroll::{SmoothScrollState, smooth_uniform_list_viewport},
    theme::{Space, Theme},
};
use detail::log_detail_drawer;
use filter::{
    LogClearWatermarks, LogFilterQuery, LogLevel, LogLevelFilter, LogSourceFilter,
    display_log_text, filter_paused_snapshot, format_local_time, format_local_time_ms,
    local_utc_offset_seconds, merge_and_filter_live_logs,
};
use rows::{
    LOG_ROW_HEIGHT, LogRowCorners, LogRowFlags, log_level_badge, logs_empty_state,
    logs_table_header, render_detail_row, render_kernel_row, render_ui_row,
};
use toolbar::{LogsToolbarView, logs_copied, logs_search_query};

/// Persistent UI state for the Logs workspace: source filter, pause snapshot, clear watermarks,
/// scroll anchoring, view-model cache, and the currently inspected entry.
#[derive(Default)]
pub(super) struct LogsWorkspaceState {
    source_filter: LogSourceFilter,
    level_filter: LogLevelFilter,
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

#[derive(Clone, Copy)]
struct VisibleLogRowSlot {
    visible_idx: usize,
    last_index: usize,
    selected_id: Option<LogEntryId>,
    has_detail_drawer: bool,
}

impl ManisApp {
    /// Count of non-cleared log entries shown in the workspace header subtitle.
    pub(super) fn visible_logs_count(&self) -> usize {
        if let Some(snapshot) = self.telemetry.logs_state.paused.as_ref() {
            return snapshot.entries.len();
        }
        if self.telemetry.logs_state.cleared_kernel_seq == 0
            && self.telemetry.logs_state.cleared_ui_seq == 0
        {
            return self.telemetry.kernel_logs.len() + crate::diagnostics::ui_log_count();
        }
        let kernel = self
            .telemetry
            .kernel_logs
            .iter()
            .filter(|entry| entry.sequence > self.telemetry.logs_state.cleared_kernel_seq)
            .count();
        let ui = ui_log_count_since(self.telemetry.logs_state.cleared_ui_seq);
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
        let level_filter = self.telemetry.logs_state.level_filter;
        let source_filter = self.telemetry.logs_state.source_filter;
        let language = self.language();
        let offset_seconds = local_utc_offset_seconds();
        let view = self.build_logs_view(&normalized_query, level_filter, source_filter, language);
        let selected_detail = self
            .telemetry
            .logs_state
            .selected
            .and_then(|id| self.resolve_log_detail(id, &view.ui_logs));

        let toolbar = self.logs_toolbar(
            LogsToolbarView {
                compact,
                pad_x,
                source_filter,
                level_filter,
                counts: view.counts,
                pending_while_paused: view.pending_while_paused,
            },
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
        let selected_id = self.telemetry.logs_state.selected;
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
                            VisibleLogRowSlot {
                                visible_idx,
                                last_index,
                                selected_id,
                                has_detail_drawer,
                            },
                            row_ctx,
                            cx,
                        )
                    })
                    .collect()
            }),
        );
        let viewport = smooth_uniform_list_viewport(
            "logs-scroll-viewport",
            &self.telemetry.logs_state.scroll_handle,
            list,
        )
        .smooth_state(&self.telemetry.logs_state.smooth_scroll)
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

    fn render_visible_log_row(
        &self,
        row_ref: LogRowRef,
        ui_logs: &[UiLogEntry],
        slot: VisibleLogRowSlot,
        row_ctx: LogRowContext,
        cx: &mut gpui::Context<Self>,
    ) -> Option<gpui::Stateful<Div>> {
        let VisibleLogRowSlot {
            visible_idx,
            last_index,
            selected_id,
            has_detail_drawer,
        } = slot;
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
            LogRowRef::LiveKernel(idx) => self.telemetry.kernel_logs.get(idx).map(|entry| {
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
                .telemetry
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
                .telemetry
                .kernel_logs
                .get(idx)
                .map(|entry| LogEntryId::Kernel(entry.sequence)),
            LogRowRef::LiveUi(idx) => ui_logs.get(idx).map(|entry| LogEntryId::Ui(entry.sequence)),
            LogRowRef::Paused(idx) => self
                .telemetry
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
        let prev_top = self.telemetry.logs_state.anchor_top_entry.replace(new_top);
        if self.telemetry.logs_state.paused.is_some() {
            return;
        }
        let Some(prev_top_id) = prev_top else {
            return;
        };
        if new_top == Some(prev_top_id) {
            return;
        }
        let base_handle = self
            .telemetry
            .logs_state
            .scroll_handle
            .0
            .borrow()
            .base_handle
            .clone();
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
        self.telemetry
            .logs_state
            .smooth_scroll
            .shift_by(next_y - current_y);
    }

    fn logs_view_cache_key(
        &self,
        normalized_query: &str,
        level_filter: LogLevelFilter,
        source_filter: LogSourceFilter,
        language: Language,
    ) -> LogsViewCacheKey {
        LogsViewCacheKey {
            kernel_latest_seq: self
                .telemetry
                .kernel_logs
                .back()
                .map_or(0, |entry| entry.sequence),
            kernel_len: self.telemetry.kernel_logs.len(),
            ui_generation: ui_log_generation(),
            cleared_kernel_seq: self.telemetry.logs_state.cleared_kernel_seq,
            cleared_ui_seq: self.telemetry.logs_state.cleared_ui_seq,
            paused_len: self
                .telemetry
                .logs_state
                .paused
                .as_ref()
                .map(|snap| snap.entries.len()),
            paused_kernel_seq: self
                .telemetry
                .logs_state
                .paused
                .as_ref()
                .map(|snap| snap.latest_kernel_seq),
            paused_ui_seq: self
                .telemetry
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
        if let Some(cached) = self.telemetry.logs_state.cached_view.borrow().as_ref()
            && cached.key == cache_key
        {
            return cached.view.clone();
        }

        let query = LogFilterQuery {
            normalized_query,
            level_filter,
            source_filter,
            language,
        };
        let ui_logs = Rc::new(recent_ui_logs());
        let view = if let Some(snapshot) = self.telemetry.logs_state.paused.as_ref() {
            let live_kernel_seq = self
                .telemetry
                .kernel_logs
                .back()
                .map_or(snapshot.latest_kernel_seq, |entry| entry.sequence);
            let live_ui_seq = ui_logs
                .last()
                .map_or(snapshot.latest_ui_seq, |entry| entry.sequence);
            let pending_while_paused = live_kernel_seq
                .saturating_sub(snapshot.latest_kernel_seq)
                .saturating_add(live_ui_seq.saturating_sub(snapshot.latest_ui_seq));
            let (rows, counts) = filter_paused_snapshot(&snapshot.entries, query);
            LogsViewModel {
                rows: Rc::new(rows),
                ui_logs,
                counts,
                pending_while_paused,
                has_any_entries: !snapshot.entries.is_empty(),
            }
        } else {
            let (rows, counts, has_any_entries) = merge_and_filter_live_logs(
                self.telemetry.kernel_logs.iter(),
                &ui_logs,
                LogClearWatermarks {
                    kernel_seq: self.telemetry.logs_state.cleared_kernel_seq,
                    ui_seq: self.telemetry.logs_state.cleared_ui_seq,
                },
                query,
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
            .telemetry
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
            self.telemetry.logs_state.anchor_top_entry.set(new_top);
        }
        *self.telemetry.logs_state.cached_view.borrow_mut() = Some(CachedLogsView {
            key: cache_key,
            view: view.clone(),
        });
        view
    }

    fn resolve_log_detail(&self, id: LogEntryId, ui_logs: &[UiLogEntry]) -> Option<LogEntryDetail> {
        if let Some(snapshot) = self.telemetry.logs_state.paused.as_ref() {
            return snapshot
                .entries
                .iter()
                .find(|entry| entry.id() == id)
                .cloned();
        }
        match id {
            LogEntryId::Kernel(seq) => self
                .telemetry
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
        if self.telemetry.logs_state.paused.is_some() {
            self.telemetry.logs_state.paused = None;
            cx.notify();
            return;
        }
        let ui_logs = recent_ui_logs();
        let latest_kernel_seq = self
            .telemetry
            .kernel_logs
            .back()
            .map_or(self.telemetry.logs_state.cleared_kernel_seq, |entry| {
                entry.sequence
            });
        let latest_ui_seq = ui_logs
            .last()
            .map_or(self.telemetry.logs_state.cleared_ui_seq, |entry| {
                entry.sequence
            });
        let (refs, _, _) = merge_and_filter_live_logs(
            self.telemetry.kernel_logs.iter(),
            &ui_logs,
            LogClearWatermarks {
                kernel_seq: self.telemetry.logs_state.cleared_kernel_seq,
                ui_seq: self.telemetry.logs_state.cleared_ui_seq,
            },
            LogFilterQuery {
                normalized_query: "",
                level_filter: LogLevelFilter::All,
                source_filter: LogSourceFilter::All,
                language: self.language(),
            },
        );
        let mut entries = Vec::with_capacity(refs.len());
        for row_ref in refs {
            match row_ref {
                LogRowRef::LiveKernel(idx) => {
                    if let Some(entry) = self.telemetry.kernel_logs.get(idx) {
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
        self.telemetry.logs_state.paused = Some(PausedLogSnapshot {
            entries,
            latest_kernel_seq,
            latest_ui_seq,
        });
        cx.notify();
    }

    fn clear_logs_view(&mut self, cx: &mut gpui::Context<Self>) {
        if let Some(last_kernel) = self.telemetry.kernel_logs.back() {
            self.telemetry.logs_state.cleared_kernel_seq = self
                .telemetry
                .logs_state
                .cleared_kernel_seq
                .max(last_kernel.sequence);
        }
        if let Some(last_ui) = recent_ui_logs().last() {
            self.telemetry.logs_state.cleared_ui_seq = self
                .telemetry
                .logs_state
                .cleared_ui_seq
                .max(last_ui.sequence);
        }
        self.telemetry.kernel_logs.clear();
        self.telemetry.logs_state.paused = None;
        self.telemetry.logs_state.selected = None;
        self.telemetry.logs_state.anchor_top_entry.set(None);
        *self.telemetry.logs_state.cached_view.borrow_mut() = None;
        cx.notify();
    }

    fn toggle_selected_log(&mut self, id: LogEntryId, cx: &mut gpui::Context<Self>) {
        if self.telemetry.logs_state.selected == Some(id) {
            self.telemetry.logs_state.selected = None;
        } else {
            self.telemetry.logs_state.selected = Some(id);
        }
        cx.notify();
    }

    /// Copies the entries the current search, source, and level filters leave visible.
    fn copy_logs_to_clipboard(&mut self, cx: &mut gpui::Context<Self>) {
        let normalized_query = logs_search_query(self, cx).to_lowercase();
        let level_filter = self.telemetry.logs_state.level_filter;
        let source_filter = self.telemetry.logs_state.source_filter;
        let language = self.language();
        let offset_seconds = local_utc_offset_seconds();
        let view = self.build_logs_view(&normalized_query, level_filter, source_filter, language);
        let mut lines = Vec::with_capacity(view.rows.len());
        for &row_ref in view.rows.iter() {
            match row_ref {
                LogRowRef::LiveKernel(idx) => {
                    if let Some(entry) = self.telemetry.kernel_logs.get(idx) {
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
                        .telemetry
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
