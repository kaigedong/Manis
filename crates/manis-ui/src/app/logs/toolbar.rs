use gpui::{Div, FontWeight, ParentElement, Styled, div, prelude::*, px};
use gpui_component::{IconName, button::Button};

use super::{
    LogSeverityCounts,
    filter::{LogLevelFilter, LogSourceFilter},
};
use crate::{
    app::ManisApp,
    components::{ActionRole, action_button, style_action_button},
    localization::{Language, Message, copy},
    theme::{ControlSize, MONO_FAMILY, Space, Theme},
};

#[derive(Clone, Copy)]
pub(super) struct LogsToolbarView {
    pub(super) compact: bool,
    pub(super) pad_x: gpui::Pixels,
    pub(super) source_filter: LogSourceFilter,
    pub(super) level_filter: LogLevelFilter,
    pub(super) counts: LogSeverityCounts,
    pub(super) pending_while_paused: u64,
}

impl ManisApp {
    pub(super) fn logs_toolbar(
        &self,
        view: LogsToolbarView,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let LogsToolbarView {
            compact,
            pad_x,
            source_filter,
            level_filter,
            counts,
            pending_while_paused,
        } = view;
        let paused = self.telemetry.logs_state.paused.is_some();
        let pause_action = pause_resume_button(paused, pending_while_paused, language, theme, cx);
        let clear_action = action_button(
            "clear-logs",
            language.localized(copy::logs::CLEAR),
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
}

pub(super) fn logs_search_query(app: &ManisApp, cx: &gpui::App) -> String {
    app.inputs
        .logs_search
        .as_ref()
        .map(|input| input.read(cx).value().trim().to_owned())
        .unwrap_or_default()
}

fn log_source_segments(
    current: LogSourceFilter,
    language: Language,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> Div {
    let mut track = crate::components::segmented_track(theme).h(px(28.0));
    for filter in LogSourceFilter::ALL {
        let selected = filter == current;
        let label = filter.label(language);
        track = track.child(
            crate::components::segmented_button(
                format!("log-source-filter-{}", filter.slot()),
                label,
                selected,
                theme,
            )
            .label(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if this.telemetry.logs_state.source_filter != filter {
                    this.telemetry.logs_state.source_filter = filter;
                    cx.notify();
                }
            })),
        );
    }
    track
}

fn log_level_segments(
    current: LogLevelFilter,
    counts: LogSeverityCounts,
    language: Language,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> Div {
    let mut track = crate::components::segmented_track(theme).h(px(28.0));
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
        track = track.child(
            crate::components::segmented_button(
                format!("log-level-filter-{}", filter.slot()),
                base_label,
                selected,
                theme,
            )
            .child(content)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.telemetry.logs_state.level_filter = filter;
                cx.notify();
            })),
        );
    }
    track
}

fn pause_resume_button(
    paused: bool,
    pending_while_paused: u64,
    language: Language,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> Button {
    let label = copy::logs::pause_resume_label(language, paused, pending_while_paused);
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

pub(super) fn logs_summary(language: Language) -> String {
    copy::logs::summary(language)
}

pub(super) fn logs_copied(language: Language) -> &'static str {
    language.localized(copy::logs::VISIBLE_LOGS_COPIED)
}

fn logs_copy_label(language: Language) -> &'static str {
    language.localized(copy::logs::COPY_VISIBLE_LOGS)
}
