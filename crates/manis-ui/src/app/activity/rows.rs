use gpui::{AnyElement, Div, FontWeight, ParentElement, Styled, div, prelude::*, px};
use gpui_component::tooltip::Tooltip;
use manis_mihomo::Connection;

use super::{
    ActivityRowsView,
    format::{
        RouteChain, RuleDraft, connection_network, display_process_name, display_rule_parts,
        observed_route, route_stage_label, rule_draft_from_connection, split_target_host_port,
    },
    matching::ActivityRuleMatcher,
};
use crate::{
    app::{ManisApp, format_bytes},
    components::{card_surface, compact_latency_badge},
    localization::{Language, copy},
    smooth_scroll::smooth_uniform_list_viewport,
    theme::{MONO_FAMILY, Radius, Space, Theme},
};

#[derive(Clone, Copy)]
struct ActivityRowContext {
    compact: bool,
    language: Language,
    theme: Theme,
    index: usize,
    is_last: bool,
}

impl ManisApp {
    pub(super) fn activity_rows(
        &self,
        view: ActivityRowsView,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let ActivityRowsView {
            visible_indices,
            visible_count,
            no_query,
            compact,
        } = view;
        let pad_x = if compact {
            Space::Lg.px()
        } else {
            Space::Xl.px()
        };
        if visible_count == 0 {
            return div()
                .flex_1()
                .min_h_0()
                .px(pad_x)
                .pb(Space::Lg.px())
                .child(Self::activity_empty_state(no_query, language, theme, cx));
        }
        let last_index = visible_count.saturating_sub(1);
        let list = gpui::uniform_list(
            "activity-scroll",
            visible_count,
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let matcher = visible_indices.is_none().then(|| {
                    let group_order = crate::mihomo::normalized_routing_rule_group_order(
                        &this.rule_sources.group_order,
                        this.has_regular_manual_rules(),
                        &this.rule_sources.sources,
                        &this.local_rule_groups,
                    );
                    ActivityRuleMatcher::new(
                        &group_order,
                        &this.manual_rules,
                        &this.local_rule_groups,
                        &this.rule_sources.sources,
                        language,
                    )
                });
                let mut rows = Vec::with_capacity(range.len());
                for visible_idx in range {
                    let (conn_idx, precomputed_group) = match &visible_indices {
                        Some(indices) => match indices.get(visible_idx) {
                            Some((idx, group)) => (*idx, group.as_deref()),
                            None => continue,
                        },
                        None => (visible_idx, None),
                    };
                    let Some(connection) = this.activity.connections.get(conn_idx) else {
                        continue;
                    };
                    let rule_group = precomputed_group.or_else(|| {
                        matcher
                            .as_ref()
                            .and_then(|matcher| matcher.matching_group(connection))
                    });
                    rows.push(this.activity_row(
                        connection,
                        rule_group,
                        ActivityRowContext {
                            compact,
                            language,
                            theme,
                            index: visible_idx,
                            is_last: visible_idx == last_index,
                        },
                        cx,
                    ));
                }
                rows
            }),
        );
        let viewport = smooth_uniform_list_viewport(
            "activity-scroll-viewport",
            &self.activity.live.scroll_handle,
            list,
        )
        .flex_1()
        .min_h_0()
        .w_full();

        let card = card_surface(theme)
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .when(!compact, |card| {
                card.child(activity_table_header(language, theme))
            })
            .child(viewport);
        div()
            .flex_1()
            .min_h_0()
            .px(pad_x)
            .pb(Space::Lg.px())
            .flex()
            .flex_col()
            .child(card)
    }

    fn activity_row(
        &self,
        connection: &Connection,
        rule_group: Option<&str>,
        row_ctx: ActivityRowContext,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<Div> {
        let ActivityRowContext {
            compact,
            language,
            theme,
            index,
            is_last,
        } = row_ctx;
        let chain = observed_route(connection, rule_group, language);
        let draft = rule_draft_from_connection(connection);
        let policy_hint = connection.chains.first().cloned();
        let row_body = if compact {
            self.activity_row_compact(connection, &chain, row_ctx)
        } else {
            self.activity_row_table(connection, &chain, row_ctx)
        };
        let inner_radius = Radius::Card.px() - px(1.0);
        let mut row = div()
            .id(gpui::ElementId::Name(
                format!("activity-connection-{index}").into(),
            ))
            .debug_selector(move || format!("activity-connection-{index}"))
            .w_full()
            .h(if compact { px(64.0) } else { px(58.0) })
            .flex_shrink_0()
            .px(Space::Lg.px())
            .flex()
            .items_center()
            .when(compact && index == 0, |row| row.rounded_t(inner_radius))
            .when(is_last, |row| row.rounded_b(inner_radius))
            .when(!is_last, |row| {
                row.border_b_1().border_color(theme.outline_subtle)
            })
            .child(row_body);
        if let Some(draft) = draft {
            let RuleDraft {
                kind,
                value,
                prefills,
            } = draft;
            let click_hint = language.localized(copy::activity::CLICK_TO_CREATE_RULE);
            row = row
                .cursor_pointer()
                .hover(move |style| style.bg(theme.surface_low))
                .tooltip(move |window, cx| Tooltip::new(click_hint).build(window, cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_manual_rule_editor_for_connection(
                        kind,
                        value.clone(),
                        policy_hint.clone(),
                        prefills.clone(),
                        window,
                        cx,
                    );
                }));
        }
        row
    }

    fn activity_row_table(
        &self,
        connection: &Connection,
        chain: &RouteChain,
        row_ctx: ActivityRowContext,
    ) -> Div {
        let ActivityRowContext {
            language,
            theme,
            index,
            ..
        } = row_ctx;
        div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap(Space::Md.px())
            .child(target_process_column(connection, language, theme))
            .child(rule_group_column(connection, chain, language, theme))
            .child(self.exit_column(chain, index, language, theme))
            .child(traffic_column(connection, theme))
    }

    fn activity_row_compact(
        &self,
        connection: &Connection,
        chain: &RouteChain,
        row_ctx: ActivityRowContext,
    ) -> Div {
        let ActivityRowContext {
            language, theme, ..
        } = row_ctx;
        let (host, port) = split_target_host_port(connection, language);
        let process = display_process_name(connection);
        let (rule_tag, rule_value) = display_rule_parts(connection, language);
        let exit_chip = self.compact_exit_pill(chain, language, theme);

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(4.0))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(Space::Sm.px())
                    .child(target_line(
                        host,
                        port,
                        connection_network(connection),
                        theme,
                    ))
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_family(MONO_FAMILY)
                            .text_size(px(11.0))
                            .text_color(theme.text_secondary)
                            .child(format!(
                                "↓ {} · ↑ {}",
                                format_bytes(connection.download),
                                format_bytes(connection.upload)
                            )),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(Space::Sm.px())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .overflow_hidden()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(11.5))
                                    .text_color(if process.is_some() {
                                        theme.text_secondary
                                    } else {
                                        theme.text_tertiary
                                    })
                                    .child(process.unwrap_or("—").to_owned()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.text_tertiary)
                                    .child("·"),
                            )
                            .child(rule_kind_tag(rule_tag, theme))
                            .when_some(rule_value, |line, value| {
                                line.child(
                                    div()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .font_family(MONO_FAMILY)
                                        .text_size(px(11.0))
                                        .text_color(theme.text_tertiary)
                                        .child(value),
                                )
                            }),
                    )
                    .child(exit_chip),
            )
    }

    fn exit_column(
        &self,
        chain: &RouteChain,
        row_index: usize,
        language: Language,
        theme: Theme,
    ) -> Div {
        let (pill, subline): (Div, Option<AnyElement>) = match chain.exit.as_deref() {
            Some("DIRECT") => (
                exit_status_pill(
                    route_stage_label("DIRECT", language),
                    theme.text_secondary,
                    theme.surface_low,
                    Some(theme.outline_subtle),
                    None,
                ),
                Some(
                    div()
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .text_color(theme.text_tertiary)
                        .child(language.localized(copy::activity::LOCAL_DIRECT))
                        .into_any_element(),
                ),
            ),
            Some("REJECT") => (
                exit_status_pill(
                    language.localized(copy::activity::FILTER_REJECT),
                    theme.status_error,
                    theme.status_error_soft,
                    None,
                    Some(theme.status_error),
                ),
                None,
            ),
            Some(node) => {
                let (latency, measured_at) = self.exit_latency(node);
                let dot_color = theme.latency_color(latency);
                let latency_el = latency.map(|ms| {
                    compact_latency_badge(
                        format!("activity-latency-{row_index}"),
                        Some(ms),
                        measured_at,
                        format!("{ms} ms"),
                        dot_color,
                        px(11.0),
                        language,
                    )
                    .into_any_element()
                });
                (
                    exit_status_pill(
                        node,
                        theme.text_primary,
                        theme.status_success_soft,
                        None,
                        Some(dot_color),
                    ),
                    latency_el,
                )
            }
            None => (
                exit_status_pill(
                    language.localized(copy::activity::ROUTE_UNAVAILABLE),
                    theme.text_tertiary,
                    theme.surface_low,
                    Some(theme.outline_subtle),
                    None,
                ),
                None,
            ),
        };

        div()
            .w(px(210.0))
            .flex_shrink_0()
            .min_w_0()
            .flex()
            .flex_col()
            .justify_center()
            .items_start()
            .gap(px(3.0))
            .child(pill)
            .when_some(subline, |col, sub| col.child(div().pl(px(2.0)).child(sub)))
    }

    fn compact_exit_pill(&self, chain: &RouteChain, language: Language, theme: Theme) -> Div {
        match chain.exit.as_deref() {
            Some("DIRECT") => exit_status_pill(
                route_stage_label("DIRECT", language),
                theme.text_secondary,
                theme.surface_low,
                Some(theme.outline_subtle),
                None,
            ),
            Some("REJECT") => exit_status_pill(
                language.localized(copy::activity::FILTER_REJECT),
                theme.status_error,
                theme.status_error_soft,
                None,
                Some(theme.status_error),
            ),
            Some(node) => {
                let (latency, _) = self.exit_latency(node);
                exit_status_pill(
                    node,
                    theme.text_primary,
                    theme.status_success_soft,
                    None,
                    Some(theme.latency_color(latency)),
                )
            }
            None => exit_status_pill(
                language.localized(copy::activity::ROUTE_UNAVAILABLE),
                theme.text_tertiary,
                theme.surface_low,
                Some(theme.outline_subtle),
                None,
            ),
        }
    }

    /// The last measured delay and measurement timestamp for an exit node.
    fn exit_latency(&self, node: &str) -> (Option<u64>, Option<u64>) {
        let catalog_ms = self
            .policy_groups()
            .flat_map(|group| group.nodes.iter())
            .find(|candidate| candidate.name == node)
            .and_then(|candidate| candidate.latency_ms)
            .map(u64::from);
        self.resolved_policy_exit_latency(node, catalog_ms)
    }
}

fn activity_table_header(language: Language, theme: Theme) -> Div {
    let (target_label, rule_label, exit_label, traffic_label) =
        copy::activity::table_headers(language);
    let header_cell = |text: &'static str| {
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
        .child(div().flex_1().min_w_0().child(header_cell(target_label)))
        .child(
            div()
                .w(px(230.0))
                .flex_shrink_0()
                .child(header_cell(rule_label)),
        )
        .child(
            div()
                .w(px(210.0))
                .flex_shrink_0()
                .child(header_cell(exit_label)),
        )
        .child(
            div()
                .w(px(116.0))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .child(header_cell(traffic_label)),
        )
}

fn target_process_column(connection: &Connection, language: Language, theme: Theme) -> Div {
    let (host, port) = split_target_host_port(connection, language);
    let network = connection_network(connection);
    let process = display_process_name(connection);

    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(3.0))
        .child(target_line(host, port, network, theme))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(11.5))
                .line_height(px(16.0))
                .text_color(if process.is_some() {
                    theme.text_secondary
                } else {
                    theme.text_tertiary
                })
                .child(process.unwrap_or("—").to_owned()),
        )
}

fn target_line(
    host: String,
    port: Option<String>,
    network: Option<&'static str>,
    theme: Theme,
) -> Div {
    div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(
            div()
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
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(12.5))
                        .line_height(px(18.0))
                        .text_color(theme.text_primary)
                        .child(host),
                )
                .when_some(port, |el, port| {
                    el.child(
                        div()
                            .flex_shrink_0()
                            .font_family(MONO_FAMILY)
                            .text_size(px(11.5))
                            .line_height(px(18.0))
                            .text_color(theme.text_tertiary)
                            .child(format!(":{port}")),
                    )
                }),
        )
        .when_some(network, |el, proto| {
            el.child(
                div()
                    .flex_shrink_0()
                    .h(px(16.0))
                    .px(px(5.0))
                    .rounded(px(4.0))
                    .bg(theme.surface_low)
                    .flex()
                    .items_center()
                    .font_family(MONO_FAMILY)
                    .text_size(px(9.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_tertiary)
                    .child(proto),
            )
        })
}

fn rule_group_column(
    connection: &Connection,
    chain: &RouteChain,
    language: Language,
    theme: Theme,
) -> Div {
    let (rule_tag, rule_value) = display_rule_parts(connection, language);
    let group_label = chain.group.as_deref();
    let (primary_value, secondary_group) = match (rule_value, group_label) {
        (Some(value), group) => (Some(value), group),
        (None, Some(group)) => (Some(group.to_owned()), None),
        (None, None) => (None, None),
    };

    div()
        .w(px(230.0))
        .flex_shrink_0()
        .min_w_0()
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(3.0))
        .child(
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(rule_kind_tag(rule_tag, theme))
                .when_some(primary_value, |row, value| {
                    row.child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .font_family(MONO_FAMILY)
                            .text_size(px(11.5))
                            .line_height(px(17.0))
                            .text_color(theme.text_primary)
                            .child(value),
                    )
                }),
        )
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(11.0))
                .line_height(px(15.0))
                .text_color(theme.text_tertiary)
                .child(secondary_group.unwrap_or("—").to_owned()),
        )
}

fn rule_kind_tag(label: String, theme: Theme) -> Div {
    div()
        .flex_shrink_0()
        .h(px(18.0))
        .px(px(6.0))
        .rounded(px(4.0))
        .bg(theme.route_soft)
        .flex()
        .items_center()
        .text_size(px(10.5))
        .line_height(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.route_trace)
        .child(label)
}

fn exit_status_pill(
    label: &str,
    text_color: gpui::Rgba,
    bg_color: gpui::Rgba,
    border_color: Option<gpui::Rgba>,
    dot_color: Option<gpui::Rgba>,
) -> Div {
    div()
        .max_w_full()
        .h(px(22.0))
        .px(px(8.0))
        .rounded(Radius::Badge.px())
        .bg(bg_color)
        .when_some(border_color, |el, color| el.border_1().border_color(color))
        .flex()
        .items_center()
        .gap(px(5.0))
        .when_some(dot_color, |el, color| {
            el.child(div().size(px(6.0)).rounded_full().flex_shrink_0().bg(color))
        })
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(11.5))
                .line_height(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(text_color)
                .child(label.to_owned()),
        )
}

fn traffic_column(connection: &Connection, theme: Theme) -> Div {
    let down_color = if connection.download > 0 {
        theme.text_primary
    } else {
        theme.text_tertiary
    };
    let up_color = if connection.upload > 0 {
        theme.text_secondary
    } else {
        theme.text_tertiary
    };
    div()
        .w(px(116.0))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .justify_center()
        .items_end()
        .gap(px(2.0))
        .font_family(MONO_FAMILY)
        .text_size(px(11.5))
        .line_height(px(16.0))
        .child(
            div()
                .text_color(down_color)
                .whitespace_nowrap()
                .child(format!("↓ {}", format_bytes(connection.download))),
        )
        .child(
            div()
                .text_color(up_color)
                .whitespace_nowrap()
                .child(format!("↑ {}", format_bytes(connection.upload))),
        )
}
