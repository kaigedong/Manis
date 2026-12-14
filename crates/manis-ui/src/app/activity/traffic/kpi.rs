use gpui::{Div, FontWeight, ParentElement, Stateful, Styled, div, prelude::*, px};
use gpui_component::tooltip::Tooltip;
use manis_core::TrafficReport;

use super::{TrafficViewContext, format_share_percent, share_bps_u64, toggle_show_direct};
use crate::{
    app::{ManisApp, format_bytes},
    components::card_surface,
    localization::copy,
    theme::{MONO_FAMILY, Space, TextRole, Theme},
};

struct TrafficKpiCard {
    id: &'static str,
    label: &'static str,
    value: String,
    subline: String,
    value_color: gpui::Rgba,
    tooltip: Option<String>,
}

pub(super) fn traffic_kpi_strip(
    report: &TrafficReport,
    rate_bps: (u64, u64),
    show_direct: bool,
    view: TrafficViewContext,
    cx: &mut gpui::Context<ManisApp>,
) -> Div {
    let TrafficViewContext {
        compact,
        language,
        theme,
    } = view;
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
            TrafficKpiCard {
                id: "traffic-kpi-total",
                label: first_label,
                value: first_value,
                subline: first_sub,
                value_color: first_color,
                tooltip: None,
            },
            compact,
            theme,
        ))
        .child(traffic_kpi_card(
            TrafficKpiCard {
                id: "traffic-kpi-proxy",
                label: second_label,
                value: second_value,
                subline: second_sub,
                value_color: second_color,
                tooltip: None,
            },
            compact,
            theme,
        ))
        .child(direct_kpi_card(report, show_direct, view, cx))
        .child(rate_kpi_card(report, rate_bps, view))
}

fn direct_kpi_card(
    report: &TrafficReport,
    show_direct: bool,
    view: TrafficViewContext,
    cx: &mut gpui::Context<ManisApp>,
) -> Stateful<Div> {
    let TrafficViewContext {
        compact,
        language,
        theme,
    } = view;
    let direct = report.direct_bytes();
    let direct_bps = share_bps_u64(direct, report.total_bytes());
    let (direct_label, direct_tooltip, direct_sub) =
        copy::activity::direct_kpi_copy(language, show_direct, &format_share_percent(direct_bps));
    traffic_kpi_card(
        TrafficKpiCard {
            id: "traffic-kpi-direct",
            label: direct_label,
            value: format_bytes(direct),
            subline: direct_sub,
            value_color: if show_direct {
                theme.text_primary
            } else {
                theme.text_tertiary
            },
            tooltip: Some(direct_tooltip.to_owned()),
        },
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
    view: TrafficViewContext,
) -> Stateful<Div> {
    let TrafficViewContext {
        compact,
        language,
        theme,
    } = view;
    let attr_bps = report.attribution_bps();
    let unattr = report.unattributed_bytes();
    let attr_percent = format_share_percent(attr_bps);
    let attr_tooltip =
        copy::activity::attribution_tooltip(language, &format_bytes(unattr), &attr_percent);
    let rate_label = language.localized(copy::activity::KPI_LIVE_RATE);
    traffic_kpi_card(
        TrafficKpiCard {
            id: "traffic-kpi-rate",
            label: rate_label,
            value: format!("↓ {}/s", format_bytes(rate_bps.1)),
            subline: copy::activity::live_rate_sub(
                language,
                &format_bytes(rate_bps.0),
                &attr_percent,
            ),
            value_color: theme.text_primary,
            tooltip: Some(attr_tooltip),
        },
        compact,
        theme,
    )
}

fn traffic_kpi_card(card: TrafficKpiCard, compact: bool, theme: Theme) -> Stateful<Div> {
    let TrafficKpiCard {
        id,
        label,
        value,
        subline,
        value_color,
        tooltip,
    } = card;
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
