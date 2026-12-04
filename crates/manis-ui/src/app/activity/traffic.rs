//! Traffic statistics sub-view inside the Activity workspace.
//!
//! Presents time-bucketed traffic trends (hourly / daily), exact global totals vs attributed
//! coverage, and multi-dimensional rankings (`Node`, `App`, `Rule`, `Domain`) with interactive
//! 2D cross-breakdown (`Node <-> App`).

use gpui::{Div, FontWeight, ParentElement, Stateful, Styled, div, prelude::*, px};
use gpui_component::tooltip::Tooltip;
use manis_core::{
    OTHER_DOMAIN_KEY, TrafficDimension, TrafficQuery, TrafficRankingRow, TrafficReport,
    TrafficSeriesPoint, TrafficTimeRange, WindowSizeClass, billing_cycle_start_day,
    civil_from_days,
};

use super::ActivityWorkspaceTab;
use crate::{
    app::{ManisApp, format_bytes},
    components::{ActionRole, action_button, card_surface, empty_state},
    localization::{Language, copy},
    telemetry::now_unix_secs,
    theme::{ControlSize, MONO_FAMILY, Radius, Space, TextRole, Theme},
};

const TREND_BAR_MAX_HEIGHT: f32 = 108.0;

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

impl ManisApp {
    pub(super) fn traffic_workspace(
        &self,
        theme: Theme,
        size_class: WindowSizeClass,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let compact = size_class == WindowSizeClass::Compact;
        let language = self.language();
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
                compact,
                show_direct,
                record_domains,
                billing_reset_day,
                language,
                theme,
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
                            .child(traffic_kpi_strip(
                                &report,
                                rate_bps,
                                show_direct,
                                compact,
                                language,
                                theme,
                                cx,
                            ))
                            .child(self.traffic_trend_card(
                                &report,
                                billing_cycle_info,
                                show_direct,
                                compact,
                                language,
                                theme,
                                cx,
                            ))
                            .child(self.traffic_rankings_card(
                                &report,
                                show_direct,
                                record_domains,
                                compact,
                                language,
                                theme,
                                cx,
                            )),
                    ),
                )
                .flex_1()
                .min_h_0()
                .w_full(),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn traffic_toolbar(
        &self,
        compact: bool,
        show_direct: bool,
        record_domains: bool,
        billing_reset_day: u8,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let pad_x = if compact {
            Space::Lg.px()
        } else {
            Space::Xl.px()
        };
        let view_tabs = self.activity_view_tabs(language, theme, cx);
        let range_tabs = self.traffic_range_bar(billing_reset_day, language, theme, cx);
        let direct_toggle = traffic_direct_toggle(show_direct, language, theme, cx);
        let domain_toggle = traffic_domain_toggle(record_domains, language, theme, cx);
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

    #[allow(clippy::too_many_arguments)]
    fn traffic_trend_card(
        &self,
        report: &TrafficReport,
        billing_cycle_info: Option<(u8, i64)>,
        show_direct: bool,
        compact: bool,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let selected_slot = self.activity.traffic.selected_slot;
        let max_bytes = report
            .series
            .iter()
            .map(|point| {
                if show_direct {
                    point.total()
                } else {
                    point.proxy_bytes
                }
            })
            .max()
            .unwrap_or(0);

        let chart_body = if report.series.is_empty() {
            div()
                .h(px(96.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(TextRole::Metadata.size())
                .text_color(theme.text_tertiary)
                .child(language.localized(copy::activity::NO_TRAFFIC_IN_WINDOW))
        } else {
            let count = report.series.len();
            let label_stride = trend_label_stride(count, compact);
            let mut bars = div()
                .w_full()
                .h(px(TREND_BAR_MAX_HEIGHT + 28.0))
                .flex()
                .items_end()
                .gap(if count > 24 { px(3.0) } else { px(6.0) });
            for (index, point) in report.series.iter().enumerate() {
                let show_label = index == 0 || index + 1 == count || index % label_stride == 0;
                bars = bars.child(Self::traffic_trend_bar(
                    index,
                    point,
                    max_bytes,
                    TrendBarStyle {
                        hourly: report.hourly_granularity,
                        scope: if show_direct {
                            TrafficDisplayScope::All
                        } else {
                            TrafficDisplayScope::ProxyOnly
                        },
                        selected: selected_slot == Some(point.slot_key),
                        show_label,
                    },
                    language,
                    theme,
                    cx,
                ));
            }
            bars
        };

        card_surface(theme)
            .p(Space::Lg.px())
            .flex()
            .flex_col()
            .gap(Space::Md.px())
            .child(Self::traffic_trend_header(
                report.hourly_granularity,
                billing_cycle_info,
                selected_slot,
                show_direct,
                language,
                theme,
                cx,
            ))
            .child(chart_body)
    }

    #[allow(clippy::too_many_arguments)]
    fn traffic_trend_header(
        hourly_granularity: bool,
        billing_cycle_info: Option<(u8, i64)>,
        selected_slot: Option<i64>,
        show_direct: bool,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let title =
            copy::activity::trend_title(language, hourly_granularity, billing_cycle_info.is_some());
        let proxy_label = language.localized(copy::activity::FILTER_PROXY);
        let direct_label = language.localized(copy::activity::FILTER_DIRECT);
        let mut header_left = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(Space::Sm.px())
            .child(
                div()
                    .text_size(TextRole::Label.size())
                    .line_height(TextRole::Label.line_height())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child(title),
            );
        if let Some((reset_day, start_day)) = billing_cycle_info {
            header_left = header_left.child(Self::billing_cycle_stepper(
                reset_day, start_day, language, theme, cx,
            ));
        }

        let mut header_right = div().flex().items_center().gap(px(12.0));
        if let Some(slot) = selected_slot {
            let slot_text = format_slot_title(slot, hourly_granularity);
            let clear_label = language.localized(copy::activity::CLEAR_SLOT);
            header_right = header_right.child(
                div()
                    .id("traffic-clear-slot")
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded(Radius::Badge.px())
                    .bg(theme.action_soft)
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .text_color(theme.action_primary)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.activity.traffic.selected_slot = None;
                        this.activity.traffic.confirm_clear = false;
                        cx.notify();
                    }))
                    .child(format!("{slot_text} · {clear_label}")),
            );
        }
        header_right = header_right.child(legend_dot(proxy_label, theme.action_primary, theme));
        if show_direct {
            header_right =
                header_right.child(legend_dot(direct_label, theme.outline_strong, theme));
        } else {
            header_right = header_right.child(
                div()
                    .text_size(px(11.0))
                    .line_height(px(16.0))
                    .text_color(theme.text_tertiary)
                    .child(language.localized(copy::activity::PROXY_ONLY)),
            );
        }

        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(Space::Sm.px())
            .child(header_left)
            .child(header_right)
    }

    fn billing_cycle_stepper(
        reset_day: u8,
        start_day: i64,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let (_, start_month, start_dom) = civil_from_days(start_day);
        let prev_day = if reset_day <= 1 { 31 } else { reset_day - 1 };
        let next_day = if reset_day >= 31 { 1 } else { reset_day + 1 };
        let label =
            copy::activity::billing_cycle_label(language, reset_day, start_month, start_dom);
        let step_btn = |id: &'static str, symbol: &'static str, target_day: u8| {
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .w(px(20.0))
                .h(px(20.0))
                .rounded(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_secondary)
                .cursor_pointer()
                .hover(move |style| style.bg(theme.surface_high).text_color(theme.text_primary))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.activity
                        .collector
                        .set_billing_reset_day(Some(target_day));
                    this.activity.traffic.range = TrafficTimeRange::BillingCycle {
                        reset_day: target_day,
                    };
                    this.activity.traffic.reset_selection();
                    cx.notify();
                }))
                .child(symbol)
        };

        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .px(px(4.0))
            .py(px(2.0))
            .rounded(Radius::Control.px())
            .bg(theme.surface_low)
            .border_1()
            .border_color(theme.outline_subtle)
            .child(step_btn("traffic-cycle-day-dec", "−", prev_day))
            .child(
                div()
                    .px(px(4.0))
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .text_color(theme.text_secondary)
                    .child(label),
            )
            .child(step_btn("traffic-cycle-day-inc", "+", next_day))
    }

    #[allow(clippy::too_many_arguments)]
    fn traffic_trend_bar(
        index: usize,
        point: &TrafficSeriesPoint,
        max_bytes: u64,
        style: TrendBarStyle,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Stateful<Div> {
        let slot_key = point.slot_key;
        let show_direct = style.scope == TrafficDisplayScope::All;
        let visible_total = if show_direct {
            point.total()
        } else {
            point.proxy_bytes
        };
        let (proxy_h, direct_h, unattr_h) = compute_bar_heights(point, max_bytes, show_direct);
        let axis_label = if style.show_label {
            format_slot_axis_label(slot_key, style.hourly)
        } else {
            String::new()
        };
        let tooltip_text = format_slot_tooltip(point, style.hourly, show_direct, language);
        let selected_bg = theme.surface_base.blend(theme.action_primary.opacity(0.10));

        let mut stack = div()
            .w_full()
            .max_w(px(28.0))
            .flex()
            .flex_col()
            .justify_end()
            .rounded_t(px(3.0))
            .overflow_hidden();
        if unattr_h > 0.0 {
            stack = stack.child(div().w_full().h(px(unattr_h)).bg(theme.surface_high));
        }
        if direct_h > 0.0 {
            stack = stack.child(div().w_full().h(px(direct_h)).bg(theme.outline_strong));
        }
        if proxy_h > 0.0 {
            stack = stack.child(div().w_full().h(px(proxy_h)).bg(theme.action_primary));
        }
        if visible_total == 0 {
            stack = stack.child(
                div()
                    .w_full()
                    .h(px(2.0))
                    .rounded(px(1.0))
                    .bg(theme.outline_subtle),
            );
        }

        div()
            .id(gpui::ElementId::Name(format!("traffic-bar-{index}").into()))
            .flex_1()
            .min_w(px(6.0))
            .h_full()
            .px(px(1.0))
            .pt(px(4.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .when(style.selected, |col| col.bg(selected_bg))
            .when(!style.selected, |col| {
                col.hover(move |s| s.bg(theme.surface_low))
            })
            .tooltip(move |window, cx| Tooltip::new(tooltip_text.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.activity.traffic.confirm_clear = false;
                this.activity.traffic.selected_slot =
                    if this.activity.traffic.selected_slot == Some(slot_key) {
                        None
                    } else {
                        Some(slot_key)
                    };
                cx.notify();
            }))
            .flex()
            .flex_col()
            .items_center()
            .justify_end()
            .gap(px(6.0))
            .child(
                div()
                    .w_full()
                    .h(px(TREND_BAR_MAX_HEIGHT))
                    .flex()
                    .items_end()
                    .justify_center()
                    .child(stack),
            )
            .child(
                div()
                    .h(px(16.0))
                    .font_family(MONO_FAMILY)
                    .text_size(px(10.0))
                    .line_height(px(16.0))
                    .text_color(if style.selected {
                        theme.action_primary
                    } else {
                        theme.text_tertiary
                    })
                    .child(axis_label),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn traffic_rankings_card(
        &self,
        report: &TrafficReport,
        show_direct: bool,
        record_domains: bool,
        compact: bool,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let dimension = self.activity.traffic.dimension;
        let selected_key = self.activity.traffic.selected_key.as_deref();
        let can_drill = matches!(dimension, TrafficDimension::Node | TrafficDimension::App);
        let has_drawer = can_drill && selected_key.is_some() && !report.cross_breakdown.is_empty();
        let inner_radius = Radius::Card.px() - px(1.0);

        let header = div()
            .w_full()
            .px(Space::Lg.px())
            .py(px(10.0))
            .rounded_t(inner_radius)
            .bg(theme.surface_low)
            .border_b_1()
            .border_color(theme.outline_subtle)
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(Space::Sm.px())
            .child(self.traffic_dimension_bar(language, theme, cx))
            .when(can_drill && !compact, |bar| {
                bar.child(
                    div()
                        .text_size(TextRole::Metadata.size())
                        .line_height(TextRole::Metadata.line_height())
                        .text_color(theme.text_tertiary)
                        .child(language.localized(copy::activity::CLICK_ROW_FOR_BREAKDOWN)),
                )
            });

        let body = if dimension == TrafficDimension::Domain && !record_domains {
            Self::traffic_domains_paused_state(language, theme, cx)
        } else if report.rankings.is_empty() {
            if !show_direct && (report.direct_bytes() > 0 || report.proxy_bytes() > 0) {
                Self::traffic_direct_hidden_empty_state(
                    dimension,
                    report.proxy_bytes() > 0,
                    language,
                    theme,
                    cx,
                )
            } else {
                traffic_rankings_empty_state(language, theme)
            }
        } else {
            let max_row_bytes = report.rankings.first().map_or(0, TrafficRankingRow::total);
            let total_rows = report.rankings.len().min(60);
            let mut list = div().w_full().flex().flex_col();
            for (idx, row) in report.rankings.iter().take(total_rows).enumerate() {
                let edge = if idx + 1 < total_rows {
                    RankingRowEdge::Middle
                } else if has_drawer {
                    RankingRowEdge::LastFlat
                } else {
                    RankingRowEdge::LastRounded
                };
                let style = RankingRowStyle {
                    clickable: can_drill,
                    selected: can_drill && selected_key == Some(row.key.as_str()),
                    compact,
                    edge,
                };
                list = list.child(Self::traffic_ranking_row(
                    idx,
                    row,
                    max_row_bytes,
                    style,
                    language,
                    theme,
                    cx,
                ));
            }
            list
        };

        let mut card = card_surface(theme)
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(header)
            .child(body);

        if let Some(selected_key) = selected_key
            && has_drawer
        {
            card = card.child(Self::traffic_cross_drawer(
                dimension,
                selected_key,
                &report.cross_breakdown,
                language,
                theme,
                cx,
            ));
        }

        card
    }

    fn traffic_domains_paused_state(
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let enable_btn = action_button(
            "traffic-enable-domains-empty",
            language.localized(copy::activity::ENABLE_DOMAIN_STATS),
            ActionRole::Primary,
            ControlSize::Compact,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.activity.collector.set_record_domains(true);
            cx.notify();
        }))
        .into_any_element();
        div().p(Space::Lg.px()).child(empty_state(
            language.localized(copy::activity::DOMAIN_STATS_PAUSED),
            language.localized(copy::activity::DOMAIN_STATS_PAUSED_BODY),
            Some(enable_btn),
            theme,
        ))
    }

    fn traffic_direct_hidden_empty_state(
        dimension: TrafficDimension,
        has_proxy_bytes: bool,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let show_btn = action_button(
            "traffic-show-direct-empty",
            language.localized(copy::activity::SHOW_DIRECT_TRAFFIC),
            ActionRole::Secondary,
            ControlSize::Compact,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.activity.collector.set_show_direct(true);
            this.activity.traffic.confirm_clear = false;
            cx.notify();
        }))
        .into_any_element();
        let legacy_dimension = has_proxy_bytes
            && matches!(dimension, TrafficDimension::Rule | TrafficDimension::Domain);
        let (title, body) = copy::activity::direct_hidden_empty_copy(language, legacy_dimension);
        div()
            .p(Space::Lg.px())
            .child(empty_state(title, body, Some(show_btn), theme))
    }

    fn traffic_dimension_bar(
        &self,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let active = self.activity.traffic.dimension;
        let items = [
            (
                "traffic-dim-node",
                TrafficDimension::Node,
                language.localized(copy::activity::DIM_NODES),
            ),
            (
                "traffic-dim-app",
                TrafficDimension::App,
                language.localized(copy::activity::DIM_APPS),
            ),
            (
                "traffic-dim-rule",
                TrafficDimension::Rule,
                language.localized(copy::activity::DIM_RULES),
            ),
            (
                "traffic-dim-domain",
                TrafficDimension::Domain,
                language.localized(copy::activity::DIM_DOMAINS),
            ),
        ];

        let mut bar = segmented_shell(theme);
        for (id, dim, label) in items {
            let selected = active == dim;
            bar = bar.child(
                segmented_item(id, label, selected, theme).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if this.activity.traffic.dimension != dim {
                            this.activity.traffic.dimension = dim;
                            this.activity.traffic.selected_key = None;
                            this.activity.traffic.confirm_clear = false;
                            cx.notify();
                        }
                    },
                )),
            );
        }
        bar
    }

    fn traffic_ranking_row(
        index: usize,
        row: &TrafficRankingRow,
        max_bytes: u64,
        style: RankingRowStyle,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Stateful<Div> {
        let inner_radius = Radius::Card.px() - px(1.0);
        let selected_bg = theme.surface_base.blend(theme.action_primary.opacity(0.08));
        let display_name = display_ranking_key(&row.key, language);
        let bar_fraction = if max_bytes == 0 {
            0.0_f32
        } else {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let ratio = (row.total() as f64 / max_bytes as f64).clamp(0.02, 1.0) as f32;
            ratio
        };
        let bar_color = if row.key.eq_ignore_ascii_case("DIRECT") {
            theme.outline_strong
        } else {
            theme.action_primary
        };
        let key_for_click = row.key.clone();

        let el = div()
            .id(gpui::ElementId::Name(
                format!("traffic-rank-row-{index}").into(),
            ))
            .debug_selector(move || format!("traffic-rank-row-{index}"))
            .w_full()
            .min_h(px(42.0))
            .px(Space::Lg.px())
            .py(px(8.0))
            .flex()
            .items_center()
            .gap(Space::Md.px())
            .when(style.edge == RankingRowEdge::LastRounded, |row| {
                row.rounded_b(inner_radius)
            })
            .when(style.edge == RankingRowEdge::Middle, |row| {
                row.border_b_1().border_color(theme.outline_subtle)
            })
            .when(style.selected, |row| row.bg(selected_bg))
            .when(style.clickable, |row| {
                row.cursor_pointer()
                    .when(!style.selected, |row| {
                        row.hover(move |s| s.bg(theme.surface_low))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.activity.traffic.confirm_clear = false;
                        if this.activity.traffic.selected_key.as_deref()
                            == Some(key_for_click.as_str())
                        {
                            this.activity.traffic.selected_key = None;
                        } else {
                            this.activity.traffic.selected_key = Some(key_for_click.clone());
                        }
                        cx.notify();
                    }))
            });

        el.child(ranking_index_cell(index, theme))
            .child(ranking_label_bar(
                display_name,
                bar_fraction,
                bar_color,
                style.selected,
                theme,
            ))
            .child(ranking_metrics_cells(row, style.compact, theme))
    }

    fn traffic_cross_drawer(
        dimension: TrafficDimension,
        selected_key: &str,
        rows: &[TrafficRankingRow],
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let subtitle = match dimension {
            TrafficDimension::Node => language.localized(copy::activity::APP_BREAKDOWN),
            TrafficDimension::App => language.localized(copy::activity::NODE_BREAKDOWN),
            _ => "",
        };
        let close_label = language.localized(copy::activity::CLOSE_DRAWER);
        let mut drawer = div()
            .debug_selector(|| "traffic-cross-drawer".to_owned())
            .w_full()
            .px(Space::Lg.px())
            .py(Space::Md.px())
            .rounded_b(Radius::Card.px() - px(1.0))
            .bg(theme.surface_low)
            .border_t_1()
            .border_color(theme.outline_subtle)
            .flex()
            .flex_col()
            .gap(Space::Sm.px())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(Space::Sm.px())
                    .child(
                        div()
                            .text_size(TextRole::Label.size())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child(format!(
                                "{} · {subtitle}",
                                display_ranking_key(selected_key, language)
                            )),
                    )
                    .child(
                        action_button(
                            "traffic-close-drawer",
                            close_label,
                            ActionRole::Secondary,
                            ControlSize::Compact,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.activity.traffic.selected_key = None;
                            cx.notify();
                        })),
                    ),
            );

        for row in rows.iter().take(12) {
            drawer = drawer.child(cross_drawer_row(row, language, theme));
        }
        drawer
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TrafficDisplayScope {
    All,
    ProxyOnly,
}

#[derive(Clone, Copy)]
struct TrendBarStyle {
    hourly: bool,
    scope: TrafficDisplayScope,
    selected: bool,
    show_label: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RankingRowEdge {
    Middle,
    LastFlat,
    LastRounded,
}

#[derive(Clone, Copy)]
struct RankingRowStyle {
    clickable: bool,
    selected: bool,
    compact: bool,
    edge: RankingRowEdge,
}

fn traffic_rankings_empty_state(language: Language, theme: Theme) -> Div {
    div().p(Space::Lg.px()).child(empty_state(
        language.localized(copy::activity::NO_TRAFFIC_STATS_YET),
        language.localized(copy::activity::NO_TRAFFIC_STATS_BODY),
        None,
        theme,
    ))
}

fn ranking_index_cell(index: usize, theme: Theme) -> Div {
    div()
        .w(px(26.0))
        .flex_shrink_0()
        .font_family(MONO_FAMILY)
        .text_size(px(11.0))
        .text_color(theme.text_tertiary)
        .child(format!("{:02}", index + 1))
}

fn ranking_label_bar(
    display_name: String,
    bar_fraction: f32,
    bar_color: gpui::Rgba,
    selected: bool,
    theme: Theme,
) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(TextRole::Label.size())
                .line_height(TextRole::Label.line_height())
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if selected {
                    theme.action_primary
                } else {
                    theme.text_primary
                })
                .child(display_name),
        )
        .child(
            div()
                .w_full()
                .max_w(px(260.0))
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(theme.surface_low)
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(bar_fraction))
                        .rounded(px(2.0))
                        .bg(bar_color),
                ),
        )
}

fn ranking_metrics_cells(row: &TrafficRankingRow, compact: bool, theme: Theme) -> Div {
    let mut metrics = div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(Space::Md.px());
    if !compact {
        metrics = metrics
            .child(
                div()
                    .w(px(86.0))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .font_family(MONO_FAMILY)
                    .text_size(px(11.5))
                    .text_color(theme.text_secondary)
                    .child(format!("↓ {}", format_bytes(row.download))),
            )
            .child(
                div()
                    .w(px(78.0))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .font_family(MONO_FAMILY)
                    .text_size(px(11.5))
                    .text_color(theme.text_tertiary)
                    .child(format!("↑ {}", format_bytes(row.upload))),
            );
    }
    metrics
        .child(
            div()
                .w(px(78.0))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .font_family(MONO_FAMILY)
                .text_size(TextRole::Data.size())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_primary)
                .child(format_bytes(row.total())),
        )
        .child(
            div()
                .w(px(48.0))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .font_family(MONO_FAMILY)
                .text_size(px(11.5))
                .text_color(theme.text_tertiary)
                .child(format_share_percent(row.share_bps)),
        )
}

fn cross_drawer_row(row: &TrafficRankingRow, language: Language, theme: Theme) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(Space::Md.px())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(TextRole::Metadata.size())
                .text_color(theme.text_primary)
                .child(display_ranking_key(&row.key, language)),
        )
        .child(
            div()
                .font_family(MONO_FAMILY)
                .text_size(px(11.0))
                .text_color(theme.text_tertiary)
                .child(format!(
                    "↓ {} · ↑ {}",
                    format_bytes(row.download),
                    format_bytes(row.upload)
                )),
        )
        .child(
            div()
                .w(px(72.0))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .font_family(MONO_FAMILY)
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_primary)
                .child(format_bytes(row.total())),
        )
        .child(
            div()
                .w(px(46.0))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .font_family(MONO_FAMILY)
                .text_size(px(11.0))
                .text_color(theme.text_tertiary)
                .child(format_share_percent(row.share_bps)),
        )
}

fn traffic_kpi_strip(
    report: &TrafficReport,
    rate_bps: (u64, u64),
    show_direct: bool,
    compact: bool,
    language: Language,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> Div {
    let total = report.total_bytes();
    let proxy = report.proxy_bytes();
    let proxy_bps = share_bps_u64(proxy, total);

    let (first_label, first_value, first_sub, first_color) = if show_direct {
        (
            language.localized(copy::activity::KPI_TOTAL_TRAFFIC),
            format_bytes(total),
            format!(
                "↓ {} · ↑ {}",
                format_bytes(report.total_download),
                format_bytes(report.total_upload)
            ),
            theme.text_primary,
        )
    } else {
        (
            language.localized(copy::activity::KPI_PROXIED_TRAFFIC),
            format_bytes(proxy),
            format!(
                "↓ {} · ↑ {}",
                format_bytes(report.proxy_download),
                format_bytes(report.proxy_upload)
            ),
            theme.action_primary,
        )
    };

    let (second_label, second_value, second_sub, second_color) = if show_direct {
        (
            language.localized(copy::activity::KPI_PROXIED),
            format_bytes(proxy),
            copy::activity::share_label(language, &format_share_percent(proxy_bps)),
            theme.action_primary,
        )
    } else {
        (
            language.localized(copy::activity::KPI_PROXY_SHARE),
            format_share_percent(proxy_bps),
            copy::activity::of_total_label(language, &format_bytes(total)),
            theme.text_primary,
        )
    };

    div()
        .w_full()
        .flex()
        .when(compact, gpui::Styled::flex_wrap)
        .gap(Space::Sm.px())
        .child(traffic_kpi_card(
            "traffic-kpi-total",
            first_label,
            first_value,
            first_sub,
            first_color,
            None,
            compact,
            theme,
        ))
        .child(traffic_kpi_card(
            "traffic-kpi-proxy",
            second_label,
            second_value,
            second_sub,
            second_color,
            None,
            compact,
            theme,
        ))
        .child(direct_kpi_card(
            report,
            show_direct,
            compact,
            language,
            theme,
            cx,
        ))
        .child(rate_kpi_card(report, rate_bps, compact, language, theme))
}

fn direct_kpi_card(
    report: &TrafficReport,
    show_direct: bool,
    compact: bool,
    language: Language,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> Stateful<Div> {
    let direct = report.direct_bytes();
    let direct_bps = share_bps_u64(direct, report.total_bytes());
    let (direct_label, direct_tooltip, direct_sub) =
        copy::activity::direct_kpi_copy(language, show_direct, &format_share_percent(direct_bps));
    traffic_kpi_card(
        "traffic-kpi-direct",
        direct_label,
        format_bytes(direct),
        direct_sub,
        if show_direct {
            theme.text_primary
        } else {
            theme.text_tertiary
        },
        Some(direct_tooltip.to_owned()),
        compact,
        theme,
    )
    .cursor_pointer()
    .hover(move |style| style.bg(theme.surface_low))
    .on_click(cx.listener(move |this, _, _, cx| {
        toggle_show_direct(this, !show_direct, cx);
    }))
}

fn rate_kpi_card(
    report: &TrafficReport,
    rate_bps: (u64, u64),
    compact: bool,
    language: Language,
    theme: Theme,
) -> Stateful<Div> {
    let attr_bps = report.attribution_bps();
    let unattr = report.unattributed_bytes();
    let attr_percent = format_share_percent(attr_bps);
    let attr_tooltip =
        copy::activity::attribution_tooltip(language, &format_bytes(unattr), &attr_percent);
    let rate_label = language.localized(copy::activity::KPI_LIVE_RATE);
    traffic_kpi_card(
        "traffic-kpi-rate",
        rate_label,
        format!("↓ {}/s", format_bytes(rate_bps.1)),
        copy::activity::live_rate_sub(language, &format_bytes(rate_bps.0), &attr_percent),
        theme.text_primary,
        Some(attr_tooltip),
        compact,
        theme,
    )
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

#[allow(clippy::too_many_arguments)]
fn traffic_kpi_card(
    id: &'static str,
    label: &'static str,
    value: String,
    subline: String,
    value_color: gpui::Rgba,
    tooltip: Option<String>,
    compact: bool,
    theme: Theme,
) -> Stateful<Div> {
    card_surface(theme)
        .id(id)
        .debug_selector(move || id.to_owned())
        .flex_1()
        .min_w(if compact { px(160.0) } else { px(130.0) })
        .px(px(14.0))
        .py(px(12.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .when_some(tooltip, |card, tip| {
            card.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        })
        .child(
            div()
                .text_size(TextRole::Metadata.size())
                .line_height(TextRole::Metadata.line_height())
                .text_color(theme.text_tertiary)
                .child(label),
        )
        .child(
            div()
                .font_family(MONO_FAMILY)
                .text_size(px(18.0))
                .line_height(px(24.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(value_color)
                .child(value),
        )
        .child(
            div()
                .font_family(MONO_FAMILY)
                .text_size(px(11.0))
                .line_height(px(16.0))
                .text_color(theme.text_secondary)
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(subline),
        )
}

fn traffic_direct_toggle(
    enabled: bool,
    language: Language,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> Stateful<Div> {
    let label = language.localized(copy::activity::TOGGLE_SHOW_DIRECT);
    let tip = language.localized(copy::activity::TOGGLE_SHOW_DIRECT_TIP);
    div()
        .id("traffic-toggle-direct")
        .debug_selector(|| "traffic-toggle-direct".to_owned())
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
        .on_click(cx.listener(move |this, _, _, cx| {
            toggle_show_direct(this, !enabled, cx);
        }))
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

fn traffic_domain_toggle(
    enabled: bool,
    language: Language,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> Stateful<Div> {
    let label = language.localized(copy::activity::TOGGLE_DOMAINS);
    let tip = language.localized(copy::activity::TOGGLE_DOMAINS_TIP);
    div()
        .id("traffic-toggle-domains")
        .debug_selector(|| "traffic-toggle-domains".to_owned())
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
        .on_click(cx.listener(move |this, _, _, cx| {
            this.activity.collector.set_record_domains(!enabled);
            this.activity.traffic.confirm_clear = false;
            cx.notify();
        }))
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

fn legend_dot(label: &'static str, color: gpui::Rgba, theme: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(5.0))
        .child(div().size(px(7.0)).rounded_full().bg(color))
        .child(
            div()
                .text_size(px(11.5))
                .line_height(px(16.0))
                .text_color(theme.text_secondary)
                .child(label),
        )
}

fn compute_bar_heights(
    point: &TrafficSeriesPoint,
    max_bytes: u64,
    show_direct: bool,
) -> (f32, f32, f32) {
    if !show_direct {
        if point.proxy_bytes == 0 || max_bytes == 0 {
            return (0.0, 0.0, 0.0);
        }
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let proxy_h = ((point.proxy_bytes as f64 / max_bytes as f64)
            * f64::from(TREND_BAR_MAX_HEIGHT))
        .clamp(4.0, f64::from(TREND_BAR_MAX_HEIGHT)) as f32;
        return (proxy_h, 0.0, 0.0);
    }
    let total = point.total();
    if total == 0 || max_bytes == 0 {
        return (0.0, 0.0, 0.0);
    }
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let total_h = ((total as f64 / max_bytes as f64) * f64::from(TREND_BAR_MAX_HEIGHT))
        .clamp(4.0, f64::from(TREND_BAR_MAX_HEIGHT)) as f32;
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let proxy_ratio = (point.proxy_bytes as f64 / total as f64).clamp(0.0, 1.0) as f32;
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let direct_ratio =
        (point.direct_bytes as f64 / total as f64).clamp(0.0, 1.0 - f64::from(proxy_ratio)) as f32;
    let proxy_h = total_h * proxy_ratio;
    let direct_h = total_h * direct_ratio;
    let unattr_h = (total_h - proxy_h - direct_h).max(0.0);
    (proxy_h, direct_h, unattr_h)
}

const fn trend_label_stride(count: usize, compact: bool) -> usize {
    if count <= 7 {
        1
    } else if count <= 14 {
        if compact { 3 } else { 2 }
    } else if count <= 24 {
        if compact { 6 } else { 4 }
    } else if compact {
        7
    } else {
        5
    }
}

fn display_ranking_key(key: &str, language: Language) -> String {
    if key == OTHER_DOMAIN_KEY {
        return language
            .localized(copy::activity::RANKING_OTHER_DOMAINS)
            .to_owned();
    }
    if key.eq_ignore_ascii_case("DIRECT") {
        return language
            .localized(copy::activity::RANKING_DIRECT)
            .to_owned();
    }
    if key.eq_ignore_ascii_case("REJECT") || key.eq_ignore_ascii_case("REJECT-DROP") {
        return language
            .localized(copy::activity::RANKING_REJECT)
            .to_owned();
    }
    key.to_owned()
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

fn format_slot_axis_label(slot_key: i64, hourly: bool) -> String {
    if hourly {
        let hour = slot_key.rem_euclid(24);
        format!("{hour:02}:00")
    } else {
        let (_, month, day) = civil_from_days(slot_key);
        format!("{month:02}-{day:02}")
    }
}

fn format_slot_title(slot_key: i64, hourly: bool) -> String {
    if hourly {
        let day_index = slot_key.div_euclid(24);
        let hour = slot_key.rem_euclid(24);
        let (_, month, day) = civil_from_days(day_index);
        format!("{month:02}-{day:02} {hour:02}:00")
    } else {
        let (year, month, day) = civil_from_days(slot_key);
        format!("{year:04}-{month:02}-{day:02}")
    }
}

fn format_slot_tooltip(
    point: &TrafficSeriesPoint,
    hourly: bool,
    show_direct: bool,
    language: Language,
) -> String {
    let title = format_slot_title(point.slot_key, hourly);
    if !show_direct {
        let hidden_direct = (point.direct_bytes > 0).then(|| format_bytes(point.direct_bytes));
        return copy::activity::slot_tooltip_proxy_only(
            language,
            &title,
            &format_bytes(point.proxy_bytes),
            &format_bytes(point.proxy_download),
            &format_bytes(point.proxy_upload),
            hidden_direct.as_deref(),
        );
    }
    copy::activity::slot_tooltip_all(
        language,
        &title,
        &format_bytes(point.total()),
        &format_bytes(point.download),
        &format_bytes(point.upload),
        &format_bytes(point.proxy_bytes),
        &format_bytes(point.direct_bytes),
    )
}

#[cfg(test)]
mod tests {
    use manis_mihomo::{Connection, ConnectionMetadata, ConnectionsState};

    use super::*;

    fn fixture_connection(
        id: &str,
        upload: u64,
        download: u64,
        exit: &str,
        process: &str,
        host: &str,
    ) -> Connection {
        Connection {
            id: Some(id.to_owned()),
            metadata: ConnectionMetadata {
                host: Some(host.to_owned()),
                process: Some(process.to_owned()),
                ..ConnectionMetadata::default()
            },
            upload,
            download,
            start: None,
            chains: vec![exit.to_owned(), "Proxy".to_owned()],
            provider_chains: Vec::new(),
            rule: Some("DOMAIN-SUFFIX".to_owned()),
            rule_payload: Some("github.com".to_owned()),
        }
    }

    #[gpui::test]
    fn traffic_tab_renders_rankings_and_node_app_cross_breakdown(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let mut app = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| {
                let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:9090");
                let now_ms = now_unix_secs() * 1_000;
                app.activity.collector.ingest_mihomo_at(
                    now_ms,
                    &ConnectionsState {
                        download_total: 1_000,
                        upload_total: 200,
                        connections: vec![fixture_connection(
                            "c1",
                            200,
                            1_000,
                            "HK-01",
                            "Cursor",
                            "api.github.com",
                        )],
                    },
                );
                app.activity.collector.ingest_mihomo_at(
                    now_ms + 1_000,
                    &ConnectionsState {
                        download_total: 5_000,
                        upload_total: 900,
                        connections: vec![fixture_connection(
                            "c1",
                            900,
                            5_000,
                            "HK-01",
                            "Cursor",
                            "api.github.com",
                        )],
                    },
                );
                app.primary_workspace = manis_core::PrimaryWorkspace::Activity;
                app.activity.tab = ActivityWorkspaceTab::Traffic;
                app
            });
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.expect("fixture app");

        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        assert!(cx.debug_bounds("traffic-kpi-total").is_some());
        let first_row = cx
            .debug_bounds("traffic-rank-row-0")
            .expect("first node ranking row");
        cx.simulate_click(first_row.center(), gpui::Modifiers::none());
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        assert!(
            cx.debug_bounds("traffic-cross-drawer").is_some(),
            "clicking a node row should open its app cross-breakdown drawer"
        );

        let domain_toggle = cx
            .debug_bounds("traffic-toggle-domains")
            .expect("domain toggle");
        cx.simulate_click(domain_toggle.center(), gpui::Modifiers::none());
        app.read_with(cx, |app, _| {
            assert!(!app.activity.collector.record_domains());
        });

        let cycle_tab = cx
            .debug_bounds("traffic-range-cycle")
            .expect("billing cycle tab");
        cx.simulate_click(cycle_tab.center(), gpui::Modifiers::none());
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        let inc_day = cx
            .debug_bounds("traffic-cycle-day-inc")
            .expect("billing reset day increment button");
        cx.simulate_click(inc_day.center(), gpui::Modifiers::none());
        app.read_with(cx, |app, _| {
            assert_eq!(app.activity.collector.billing_reset_day(), Some(2));
        });

        let clear = cx
            .debug_bounds("traffic-clear-history")
            .expect("clear button");
        cx.simulate_click(clear.center(), gpui::Modifiers::none());
        app.read_with(cx, |app, _| assert!(app.activity.traffic.confirm_clear));
        cx.simulate_click(clear.center(), gpui::Modifiers::none());
        app.read_with(cx, |app, _| {
            assert!(!app.activity.traffic.confirm_clear);
            let report = app.activity.collector.query(&TrafficQuery {
                range: TrafficTimeRange::All,
                dimension: TrafficDimension::Node,
                now_secs: now_unix_secs(),
                tz_offset_secs: 0,
                selected_slot: None,
                selected_key: None,
                include_direct: true,
            });
            assert_eq!(report.total_bytes(), 0);
        });
    }

    #[gpui::test]
    fn traffic_tab_toggles_direct_visibility_via_toolbar_and_kpi_card(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(crate::init);
        let mut app = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| {
                let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:9090");
                let now_ms = now_unix_secs() * 1_000;
                app.activity.collector.ingest_mihomo_at(
                    now_ms,
                    &ConnectionsState {
                        download_total: 0,
                        upload_total: 0,
                        connections: Vec::new(),
                    },
                );
                app.activity.collector.ingest_mihomo_at(
                    now_ms + 1_000,
                    &ConnectionsState {
                        download_total: 100_000,
                        upload_total: 10_000,
                        connections: vec![
                            fixture_connection(
                                "d1",
                                9_000,
                                90_000,
                                "DIRECT",
                                "Chrome",
                                "bilibili.com",
                            ),
                            fixture_connection(
                                "p1",
                                1_000,
                                10_000,
                                "US-03",
                                "Cursor",
                                "api.github.com",
                            ),
                        ],
                    },
                );
                app.primary_workspace = manis_core::PrimaryWorkspace::Activity;
                app.activity.tab = ActivityWorkspaceTab::Traffic;
                app.activity.traffic.selected_key = Some("DIRECT".to_owned());
                app
            });
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.expect("fixture app");

        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        assert!(cx.debug_bounds("traffic-rank-row-0").is_some());
        assert!(cx.debug_bounds("traffic-rank-row-1").is_some());

        // Toggle direct OFF from toolbar pill -> DIRECT disappears and its selection clears.
        let toggle = cx
            .debug_bounds("traffic-toggle-direct")
            .expect("show direct toggle");
        cx.simulate_click(toggle.center(), gpui::Modifiers::none());
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        app.read_with(cx, |app, _| {
            assert!(!app.activity.collector.show_direct());
            assert_eq!(app.activity.traffic.selected_key, None);
        });
        assert!(cx.debug_bounds("traffic-rank-row-0").is_some());
        assert!(cx.debug_bounds("traffic-rank-row-1").is_none());

        // Clicking the muted Direct KPI card restores direct traffic.
        let direct_kpi = cx
            .debug_bounds("traffic-kpi-direct")
            .expect("direct KPI card");
        cx.simulate_click(direct_kpi.center(), gpui::Modifiers::none());
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        app.read_with(cx, |app, _| {
            assert!(app.activity.collector.show_direct());
        });
        assert!(cx.debug_bounds("traffic-rank-row-1").is_some());
    }
}
