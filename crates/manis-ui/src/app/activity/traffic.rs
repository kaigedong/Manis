//! Traffic statistics sub-view inside the Activity workspace.
//!
//! Presents time-bucketed traffic trends (hourly / daily), exact global totals vs attributed
//! coverage, and multi-dimensional rankings (`Node`, `App`, `Rule`, `Domain`) with interactive
//! 2D cross-breakdown (`Node <-> App`).

use gpui::{Div, FontWeight, ParentElement, Stateful, Styled, div, prelude::*, px};
use gpui_component::tooltip::Tooltip;
use manis_core::{
    TrafficDimension, TrafficQuery, TrafficTimeRange, WindowSizeClass, billing_cycle_start_day,
};

use super::ActivityWorkspaceTab;
use crate::{
    app::ManisApp,
    components::{ActionRole, action_button},
    localization::{Language, copy},
    telemetry::now_unix_secs,
    theme::{ControlSize, Radius, Space, Theme},
};

mod kpi;
mod rankings;
#[cfg(test)]
mod tests;
mod trend;

/// UI selection state for the Activity -> Traffic Statistics sub-view.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(in crate::app) struct TrafficViewState {
    pub range: TrafficTimeRange,
    pub dimension: TrafficDimension,
    pub selected_slot: Option<i64>,
    pub selected_key: Option<String>,
    pub confirm_clear: bool,
}

impl TrafficViewState {
    fn reset_selection(&mut self) {
        self.selected_slot = None;
        self.selected_key = None;
        self.confirm_clear = false;
    }
}

#[derive(Clone, Copy)]
struct TrafficViewContext {
    compact: bool,
    language: Language,
    theme: Theme,
}

#[derive(Clone, Copy)]
struct TrafficToolbarOptions {
    show_direct: bool,
    record_domains: bool,
    billing_reset_day: u8,
}

impl ManisApp {
    pub(super) fn traffic_workspace(
        &self,
        theme: Theme,
        size_class: WindowSizeClass,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let compact = size_class == WindowSizeClass::Compact;
        let language = self.language();
        let view = TrafficViewContext {
            compact,
            language,
            theme,
        };
        let now_secs = now_unix_secs();
        let tz_offset_secs = i64::from(local_utc_offset_seconds());
        let billing_reset_day = self.activity.collector.billing_reset_day().unwrap_or(1);
        let active_range = match self.activity.traffic.range {
            TrafficTimeRange::BillingCycle { .. } => TrafficTimeRange::BillingCycle {
                reset_day: billing_reset_day,
            },
            other => other,
        };
        let billing_cycle_info = match active_range {
            TrafficTimeRange::BillingCycle { reset_day } => {
                let local_day = i64::try_from(now_secs)
                    .unwrap_or(i64::MAX)
                    .saturating_add(tz_offset_secs)
                    .div_euclid(86_400);
                Some((reset_day, billing_cycle_start_day(local_day, reset_day)))
            }
            _ => None,
        };
        let show_direct = self.activity.collector.show_direct();
        let query = TrafficQuery {
            range: active_range,
            dimension: self.activity.traffic.dimension,
            now_secs,
            tz_offset_secs,
            selected_slot: self.activity.traffic.selected_slot,
            selected_key: self.activity.traffic.selected_key.clone(),
            include_direct: show_direct,
        };
        let report = self.activity.collector.query(&query);
        let rate_bps = self.activity.collector.current_rate_bps();
        let record_domains = self.activity.collector.record_domains();
        let pad_x = if compact {
            Space::Lg.px()
        } else {
            Space::Xl.px()
        };

        div()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(theme.surface_base)
            .child(self.traffic_toolbar(
                TrafficToolbarOptions {
                    show_direct,
                    record_domains,
                    billing_reset_day,
                },
                view,
                cx,
            ))
            .child(
                crate::smooth_scroll::smooth_vertical_scroll(
                    "traffic-stats-scroll-viewport",
                    div().id("traffic-stats-scroll").size_full().child(
                        div()
                            .w_full()
                            .px(pad_x)
                            .pb(Space::Xl.px())
                            .flex()
                            .flex_col()
                            .gap(Space::Md.px())
                            .child(kpi::traffic_kpi_strip(
                                &report,
                                rate_bps,
                                show_direct,
                                view,
                                cx,
                            ))
                            .child(self.traffic_trend_card(
                                &report,
                                billing_cycle_info,
                                show_direct,
                                view,
                                cx,
                            ))
                            .child(self.traffic_rankings_card(
                                &report,
                                show_direct,
                                record_domains,
                                view,
                                cx,
                            )),
                    ),
                )
                .flex_1()
                .min_h_0()
                .w_full(),
            )
    }

    fn traffic_toolbar(
        &self,
        options: TrafficToolbarOptions,
        view: TrafficViewContext,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let TrafficViewContext {
            compact,
            language,
            theme,
        } = view;
        let pad_x = if compact {
            Space::Lg.px()
        } else {
            Space::Xl.px()
        };
        let view_tabs = self.activity_view_tabs(language, theme, cx);
        let range_tabs = self.traffic_range_bar(options.billing_reset_day, language, theme, cx);
        let direct_toggle = traffic_direct_toggle(options.show_direct, language, theme, cx);
        let domain_toggle = traffic_domain_toggle(options.record_domains, language, theme, cx);
        let clear_button = self.traffic_clear_button(language, cx);

        div()
            .flex_shrink_0()
            .px(pad_x)
            .pt(Space::Md.px())
            .pb(px(10.0))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(Space::Sm.px())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(Space::Sm.px())
                    .child(view_tabs)
                    .child(range_tabs),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Sm.px())
                    .child(direct_toggle)
                    .child(domain_toggle)
                    .child(clear_button),
            )
    }

    pub(super) fn activity_view_tabs(
        &self,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let active = self.activity.tab;
        let tabs = [
            (
                "activity-tab-live",
                ActivityWorkspaceTab::Live,
                language.localized(copy::activity::TAB_LIVE),
            ),
            (
                "activity-tab-traffic",
                ActivityWorkspaceTab::Traffic,
                language.localized(copy::activity::TAB_TRAFFIC),
            ),
        ];

        let mut bar = segmented_shell(theme);
        for (id, tab, label) in tabs {
            let selected = active == tab;
            bar = bar.child(
                segmented_item(id, label, selected, theme).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if this.activity.tab != tab {
                            this.activity.tab = tab;
                            this.activity.traffic.confirm_clear = false;
                            cx.notify();
                        }
                    },
                )),
            );
        }
        bar
    }

    fn traffic_range_bar(
        &self,
        billing_reset_day: u8,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let active = self.activity.traffic.range;
        let cycle_range = TrafficTimeRange::BillingCycle {
            reset_day: billing_reset_day,
        };
        let ranges = [
            (
                "traffic-range-today",
                TrafficTimeRange::Today,
                language.localized(copy::activity::RANGE_TODAY),
            ),
            (
                "traffic-range-24h",
                TrafficTimeRange::Last24Hours,
                language.localized(copy::activity::RANGE_24H),
            ),
            (
                "traffic-range-7d",
                TrafficTimeRange::Last7Days,
                language.localized(copy::activity::RANGE_7D),
            ),
            (
                "traffic-range-30d",
                TrafficTimeRange::Last30Days,
                language.localized(copy::activity::RANGE_30D),
            ),
            (
                "traffic-range-cycle",
                cycle_range,
                language.localized(copy::activity::RANGE_CYCLE),
            ),
            (
                "traffic-range-all",
                TrafficTimeRange::All,
                language.localized(copy::activity::FILTER_ALL),
            ),
        ];

        let mut bar = segmented_shell(theme);
        for (id, range, label) in ranges {
            let selected = match (active, range) {
                (TrafficTimeRange::BillingCycle { .. }, TrafficTimeRange::BillingCycle { .. }) => {
                    true
                }
                _ => active == range,
            };
            bar = bar.child(
                segmented_item(id, label, selected, theme).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let already_selected = matches!(
                            (this.activity.traffic.range, range),
                            (
                                TrafficTimeRange::BillingCycle { .. },
                                TrafficTimeRange::BillingCycle { .. }
                            )
                        ) || this.activity.traffic.range == range;
                        if !already_selected {
                            this.activity.traffic.range = range;
                            this.activity.traffic.reset_selection();
                            cx.notify();
                        }
                    },
                )),
            );
        }
        bar
    }

    fn traffic_clear_button(
        &self,
        language: Language,
        cx: &mut gpui::Context<Self>,
    ) -> gpui_component::button::Button {
        let confirm = self.activity.traffic.confirm_clear;
        let (label, role) = if confirm {
            (
                language.localized(copy::activity::CLEAR_CONFIRM),
                ActionRole::SubtleDanger,
            )
        } else {
            (
                language.localized(copy::activity::CLEAR),
                ActionRole::Secondary,
            )
        };
        action_button("traffic-clear-history", label, role, ControlSize::Compact)
            .debug_selector(|| "traffic-clear-history".to_owned())
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.activity.traffic.confirm_clear {
                    this.activity.collector.clear_history();
                    this.activity.traffic.reset_selection();
                } else {
                    this.activity.traffic.confirm_clear = true;
                }
                cx.notify();
            }))
    }
}

fn toggle_show_direct(this: &mut ManisApp, enabled: bool, cx: &mut gpui::Context<ManisApp>) {
    this.activity.collector.set_show_direct(enabled);
    this.activity.traffic.confirm_clear = false;
    if !enabled
        && this
            .activity
            .traffic
            .selected_key
            .as_deref()
            .is_some_and(|key| key.eq_ignore_ascii_case("DIRECT"))
    {
        this.activity.traffic.selected_key = None;
    }
    cx.notify();
}

fn traffic_toggle_pill(
    id: &'static str,
    label: &'static str,
    tip: &'static str,
    enabled: bool,
    theme: Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .h(ControlSize::Compact.height())
        .px(px(10.0))
        .rounded(Radius::Control.px())
        .border_1()
        .border_color(theme.outline_subtle)
        .bg(if enabled {
            theme.surface_elevated
        } else {
            theme.surface_low
        })
        .cursor_pointer()
        .hover(move |style| style.bg(theme.surface_high))
        .flex()
        .items_center()
        .gap(px(6.0))
        .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
        .child(div().size(px(6.0)).rounded_full().bg(if enabled {
            theme.status_success
        } else {
            theme.text_tertiary
        }))
        .child(
            div()
                .text_size(px(12.0))
                .line_height(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if enabled {
                    theme.text_primary
                } else {
                    theme.text_tertiary
                })
                .child(label),
        )
}

fn traffic_direct_toggle(
    enabled: bool,
    language: Language,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> Stateful<Div> {
    traffic_toggle_pill(
        "traffic-toggle-direct",
        language.localized(copy::activity::TOGGLE_SHOW_DIRECT),
        language.localized(copy::activity::TOGGLE_SHOW_DIRECT_TIP),
        enabled,
        theme,
    )
    .on_click(cx.listener(move |this, _, _, cx| {
        toggle_show_direct(this, !enabled, cx);
    }))
}

fn traffic_domain_toggle(
    enabled: bool,
    language: Language,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> Stateful<Div> {
    traffic_toggle_pill(
        "traffic-toggle-domains",
        language.localized(copy::activity::TOGGLE_DOMAINS),
        language.localized(copy::activity::TOGGLE_DOMAINS_TIP),
        enabled,
        theme,
    )
    .on_click(cx.listener(move |this, _, _, cx| {
        this.activity.collector.set_record_domains(!enabled);
        this.activity.traffic.confirm_clear = false;
        cx.notify();
    }))
}

fn segmented_shell(theme: Theme) -> Div {
    crate::components::segmented_track(theme)
}

fn segmented_item(
    id: &'static str,
    label: &'static str,
    selected: bool,
    theme: Theme,
) -> Stateful<Div> {
    crate::components::segmented_pill(id, selected, theme)
        .rounded(px(5.0))
        .child(label)
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "visual chart proportions and bar heights tolerate f64/f32 rounding"
)]
fn clamped_byte_ratio_f32(part: u64, total: u64, scale: f64, min: f64, max: f64) -> f32 {
    if total == 0 || part == 0 {
        return 0.0;
    }
    ((part as f64 / total as f64) * scale).clamp(min, max) as f32
}

fn format_share_percent(bps: u16) -> String {
    format!("{}.{}%", bps / 100, (bps % 100) / 10)
}

fn share_bps_u64(part: u64, total: u64) -> u16 {
    if total == 0 || part == 0 {
        return 0;
    }
    let scaled = u128::from(part)
        .saturating_mul(10_000)
        .saturating_add(u128::from(total) / 2)
        / u128::from(total);
    u16::try_from(scaled.min(10_000)).unwrap_or(10_000)
}

fn local_utc_offset_seconds() -> i32 {
    crate::telemetry::local_utc_offset_seconds()
}
