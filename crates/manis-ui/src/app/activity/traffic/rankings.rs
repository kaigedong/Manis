use gpui::{Div, FontWeight, ParentElement, Stateful, Styled, div, prelude::*, px};
use manis_core::{OTHER_DOMAIN_KEY, TrafficDimension, TrafficRankingRow, TrafficReport};

use super::{
    TrafficViewContext, clamped_byte_ratio_f32, format_share_percent, segmented_item,
    segmented_shell,
};
use crate::{
    app::{ManisApp, format_bytes},
    components::{ActionRole, action_button, card_surface, empty_state},
    localization::{Language, copy},
    theme::{ControlSize, MONO_FAMILY, Radius, Space, TextRole, Theme},
};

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

#[derive(Clone, Copy)]
struct RankingRowInput<'a> {
    index: usize,
    row: &'a TrafficRankingRow,
    max_bytes: u64,
    style: RankingRowStyle,
}

impl ManisApp {
    pub(super) fn traffic_rankings_card(
        &self,
        report: &TrafficReport,
        show_direct: bool,
        record_domains: bool,
        view: TrafficViewContext,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let TrafficViewContext {
            compact,
            language,
            theme,
        } = view;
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
            for (index, row) in report.rankings.iter().take(total_rows).enumerate() {
                let edge = if index + 1 < total_rows {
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
                    RankingRowInput {
                        index,
                        row,
                        max_bytes: max_row_bytes,
                        style,
                    },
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
        input: RankingRowInput<'_>,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Stateful<Div> {
        let RankingRowInput {
            index,
            row,
            max_bytes,
            style,
        } = input;
        let inner_radius = Radius::Card.px() - px(1.0);
        let selected_bg = theme.surface_base.blend(theme.action_primary.opacity(0.08));
        let display_name = display_ranking_key(&row.key, language);
        let bar_fraction = clamped_byte_ratio_f32(row.total(), max_bytes, 1.0, 0.02, 1.0);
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
