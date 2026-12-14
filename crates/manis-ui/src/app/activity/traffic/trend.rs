use gpui::{Div, FontWeight, ParentElement, Stateful, Styled, div, prelude::*, px};
use gpui_component::tooltip::Tooltip;
use manis_core::{TrafficReport, TrafficSeriesPoint, TrafficTimeRange, civil_from_days};

use super::{TrafficViewContext, clamped_byte_ratio_f32};
use crate::{
    app::{ManisApp, format_bytes},
    components::card_surface,
    localization::{Language, copy},
    theme::{MONO_FAMILY, Radius, Space, TextRole, Theme},
};

const TREND_BAR_MAX_HEIGHT: f32 = 108.0;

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

#[derive(Clone, Copy)]
struct TrafficTrendHeader {
    hourly_granularity: bool,
    billing_cycle_info: Option<(u8, i64)>,
    selected_slot: Option<i64>,
    show_direct: bool,
}

#[derive(Clone, Copy)]
struct TrendBarInput<'a> {
    index: usize,
    point: &'a TrafficSeriesPoint,
    max_bytes: u64,
    style: TrendBarStyle,
}

impl ManisApp {
    pub(super) fn traffic_trend_card(
        &self,
        report: &TrafficReport,
        billing_cycle_info: Option<(u8, i64)>,
        show_direct: bool,
        view: TrafficViewContext,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let TrafficViewContext {
            compact,
            language,
            theme,
        } = view;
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
                    TrendBarInput {
                        index,
                        point,
                        max_bytes,
                        style: TrendBarStyle {
                            hourly: report.hourly_granularity,
                            scope: if show_direct {
                                TrafficDisplayScope::All
                            } else {
                                TrafficDisplayScope::ProxyOnly
                            },
                            selected: selected_slot == Some(point.slot_key),
                            show_label,
                        },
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
                TrafficTrendHeader {
                    hourly_granularity: report.hourly_granularity,
                    billing_cycle_info,
                    selected_slot,
                    show_direct,
                },
                language,
                theme,
                cx,
            ))
            .child(chart_body)
    }

    fn traffic_trend_header(
        header: TrafficTrendHeader,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let TrafficTrendHeader {
            hourly_granularity,
            billing_cycle_info,
            selected_slot,
            show_direct,
        } = header;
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

    fn traffic_trend_bar(
        input: TrendBarInput<'_>,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Stateful<Div> {
        let TrendBarInput {
            index,
            point,
            max_bytes,
            style,
        } = input;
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
    let max_height = f64::from(TREND_BAR_MAX_HEIGHT);
    if !show_direct {
        let proxy_h =
            clamped_byte_ratio_f32(point.proxy_bytes, max_bytes, max_height, 4.0, max_height);
        return (proxy_h, 0.0, 0.0);
    }
    let total = point.total();
    if total == 0 || max_bytes == 0 {
        return (0.0, 0.0, 0.0);
    }
    let total_h = clamped_byte_ratio_f32(total, max_bytes, max_height, 4.0, max_height);
    let proxy_ratio = clamped_byte_ratio_f32(point.proxy_bytes, total, 1.0, 0.0, 1.0);
    let direct_ratio = clamped_byte_ratio_f32(
        point.direct_bytes,
        total,
        1.0,
        0.0,
        1.0 - f64::from(proxy_ratio),
    );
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
