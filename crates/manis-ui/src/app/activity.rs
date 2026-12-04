use std::cell::RefCell;
use std::net::IpAddr;
use std::rc::Rc;

use gpui::{
    AnyElement, Div, FontWeight, ParentElement, Styled, UniformListScrollHandle, div, prelude::*,
    px,
};
use gpui_component::tooltip::Tooltip;
use manis_core::WindowSizeClass;
use manis_mihomo::Connection;

use crate::manual_rule::ManualRuleKind;
use crate::smooth_scroll::smooth_uniform_list_viewport;

mod matching;
mod search;
mod traffic;

use matching::ActivityRuleMatcher;
use search::{ConnectionSearchText, user_route_stages};
pub(in crate::app) use traffic::TrafficViewState;

/// Persistent scroll handle and per-snapshot view cache for the Live Activity table.
#[derive(Default)]
pub(super) struct ActivityLiveState {
    scroll_handle: UniformListScrollHandle,
    cached_view: RefCell<Option<CachedActivityLiveView>>,
}

#[derive(Clone, Eq, PartialEq)]
struct ActivityLiveCacheKey {
    connections_generation: u64,
    connections_fingerprint: u64,
    active_filter: ActivityRouteFilter,
    normalized_query: String,
    language: Language,
    routing_fingerprint: u64,
}

fn fingerprint_connections(connections: &[Connection]) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    connections.len().hash(&mut hasher);
    if let Some(first) = connections.first() {
        first.id.hash(&mut hasher);
        first.upload.hash(&mut hasher);
        first.download.hash(&mut hasher);
    }
    if let Some(last) = connections.last() {
        last.id.hash(&mut hasher);
        last.upload.hash(&mut hasher);
        last.download.hash(&mut hasher);
    }
    hasher.finish()
}

fn fingerprint_routing_state(
    manual_rules: &[crate::manual_rule::ManualRule],
    local_groups: &[crate::mihomo::LocalRoutingRuleGroup],
    rule_sources: &[crate::mihomo::StoredQxRuleSource],
    group_order: &[String],
) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    manual_rules.len().hash(&mut hasher);
    for rule in manual_rules {
        rule.is_enabled().hash(&mut hasher);
        rule.target().hash(&mut hasher);
        rule.is_final().hash(&mut hasher);
        for condition in rule.conditions() {
            condition.kind().storage_key().hash(&mut hasher);
            condition.parameter().hash(&mut hasher);
        }
    }
    local_groups.len().hash(&mut hasher);
    for group in local_groups {
        group.id.hash(&mut hasher);
        group.name.hash(&mut hasher);
        group.enabled.hash(&mut hasher);
        group.target_policy.as_str().hash(&mut hasher);
        group.rules.len().hash(&mut hasher);
        for rule in &group.rules {
            rule.is_enabled().hash(&mut hasher);
            for condition in rule.conditions() {
                condition.kind().storage_key().hash(&mut hasher);
                condition.parameter().hash(&mut hasher);
            }
        }
    }
    rule_sources.len().hash(&mut hasher);
    for source in rule_sources {
        source.id.hash(&mut hasher);
        source.name.hash(&mut hasher);
        source.enabled.hash(&mut hasher);
        source.target_policy.as_str().hash(&mut hasher);
        source.rule_count.hash(&mut hasher);
        source.content.len().hash(&mut hasher);
        source.last_successful_update_unix_secs.hash(&mut hasher);
    }
    group_order.hash(&mut hasher);
    hasher.finish()
}

type ActivityVisibleIndices = Rc<Vec<(usize, Option<String>)>>;

#[derive(Clone)]
struct ActivityLiveViewData {
    route_counts: ActivityRouteCounts,
    visible_indices: Option<ActivityVisibleIndices>,
    total_upload: u64,
    total_download: u64,
}

struct CachedActivityLiveView {
    key: ActivityLiveCacheKey,
    data: ActivityLiveViewData,
}

/// Top-level sub-view switch inside the Activity workspace (`Live` connections vs `Traffic` stats).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::app) enum ActivityWorkspaceTab {
    #[default]
    Live,
    Traffic,
}

use super::{ManisApp, ManualRulePrefill, format_bytes};
use crate::{
    components::{ActionRole, action_button, card_surface, compact_latency_badge, empty_state},
    localization::{Language, Message, copy},
    theme::{ControlSize, MONO_FAMILY, Radius, Space, TextRole, Theme},
};

/// Quick route-outcome filter in the Network Activity toolbar.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::app) enum ActivityRouteFilter {
    #[default]
    All,
    Proxied,
    Direct,
    Rejected,
}

#[derive(Clone, Copy, Debug, Default)]
struct ActivityRouteCounts {
    all: usize,
    proxied: usize,
    direct: usize,
    rejected: usize,
}

impl ActivityRouteCounts {
    fn from_connections(connections: &[Connection]) -> Self {
        let mut counts = Self {
            all: connections.len(),
            ..Self::default()
        };
        for connection in connections {
            match classify_connection_route(connection) {
                ActivityRouteFilter::Proxied => counts.proxied += 1,
                ActivityRouteFilter::Direct => counts.direct += 1,
                ActivityRouteFilter::Rejected => counts.rejected += 1,
                ActivityRouteFilter::All => {}
            }
        }
        counts
    }
}

#[derive(Clone, Copy)]
struct ActivityRowContext {
    compact: bool,
    language: Language,
    theme: Theme,
    index: usize,
    is_last: bool,
}

/// What the rule editor should be prefilled with when a connection row is clicked.
struct RuleDraft {
    kind: ManualRuleKind,
    value: String,
    /// The process name and executable path this connection reported, offered as chips.
    prefills: Vec<ManualRulePrefill>,
}

/// The route the kernel observed for one connection, in the order a user reads it.
///
/// `exit` keeps the raw stage so the view can decide whether it is a node with a measured
/// delay, a direct connection or a rejection.
struct RouteChain {
    #[cfg_attr(not(test), allow(dead_code))]
    rule: String,
    group: Option<String>,
    exit: Option<String>,
}

impl ManisApp {
    pub(super) fn activity_workspace(
        &self,
        theme: Theme,
        size_class: WindowSizeClass,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        match self.activity_tab {
            ActivityWorkspaceTab::Live => self.activity_live_workspace(theme, size_class, cx),
            ActivityWorkspaceTab::Traffic => self.traffic_workspace(theme, size_class, cx),
        }
    }

    fn build_activity_live_view(
        &self,
        normalized_query: &str,
        active_filter: ActivityRouteFilter,
        language: Language,
    ) -> ActivityLiveViewData {
        let cache_key = ActivityLiveCacheKey {
            connections_generation: self.active_connections_generation,
            connections_fingerprint: fingerprint_connections(&self.active_connections),
            active_filter,
            normalized_query: normalized_query.to_owned(),
            language,
            routing_fingerprint: fingerprint_routing_state(
                &self.manual_rules,
                &self.local_rule_groups,
                &self.rule_sources.sources,
                &self.rule_sources.group_order,
            ),
        };
        if let Some(cached) = self.activity_live.cached_view.borrow().as_ref()
            && cached.key == cache_key
        {
            return cached.data.clone();
        }

        let route_counts = ActivityRouteCounts::from_connections(&self.active_connections);
        let unfiltered = normalized_query.is_empty() && active_filter == ActivityRouteFilter::All;
        let (visible_indices, total_upload, total_download) = if unfiltered {
            let mut upload = 0_u64;
            let mut download = 0_u64;
            for connection in &self.active_connections {
                upload = upload.saturating_add(connection.upload);
                download = download.saturating_add(connection.download);
            }
            (None, upload, download)
        } else {
            let rule_matcher = (!normalized_query.is_empty()).then(|| {
                let group_order = crate::mihomo::normalized_routing_rule_group_order(
                    &self.rule_sources.group_order,
                    self.has_regular_manual_rules(),
                    &self.rule_sources.sources,
                    &self.local_rule_groups,
                );
                ActivityRuleMatcher::new(
                    &group_order,
                    &self.manual_rules,
                    &self.local_rule_groups,
                    &self.rule_sources.sources,
                    language,
                )
            });
            let mut indices = Vec::new();
            let mut upload = 0_u64;
            let mut download = 0_u64;
            for (index, connection) in self.active_connections.iter().enumerate() {
                if !matches_route_filter(connection, active_filter) {
                    continue;
                }
                let rule_group = rule_matcher
                    .as_ref()
                    .and_then(|matcher| matcher.matching_group(connection));
                if normalized_query.is_empty()
                    || ConnectionSearchText::new(connection, rule_group).matches(normalized_query)
                {
                    upload = upload.saturating_add(connection.upload);
                    download = download.saturating_add(connection.download);
                    indices.push((index, rule_group.map(str::to_owned)));
                }
            }
            (Some(Rc::new(indices)), upload, download)
        };
        let data = ActivityLiveViewData {
            route_counts,
            visible_indices,
            total_upload,
            total_download,
        };
        *self.activity_live.cached_view.borrow_mut() = Some(CachedActivityLiveView {
            key: cache_key,
            data: data.clone(),
        });
        data
    }

    fn activity_live_workspace(
        &self,
        theme: Theme,
        size_class: WindowSizeClass,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let compact = size_class == WindowSizeClass::Compact;
        let query = self
            .inputs
            .activity_search
            .as_ref()
            .map(|input| input.read(cx).value().trim().to_owned())
            .unwrap_or_default();
        let normalized_query = query.to_lowercase();
        let language = self.language();
        let active_filter = self.activity_filter;
        let unfiltered = normalized_query.is_empty() && active_filter == ActivityRouteFilter::All;
        let view = self.build_activity_live_view(&normalized_query, active_filter, language);
        let total_count = self.active_connections.len();
        let visible_count = view
            .visible_indices
            .as_ref()
            .map_or(total_count, |v| v.len());
        let reconnect: AnyElement = action_button(
            "refresh-activity",
            language.message(Message::RefreshData),
            ActionRole::Secondary,
            ControlSize::Compact,
        )
        .accessibility_label(
            language.localized(copy::activity::REFRESH_ACTIVITY_DATA_BY_RECONNECTING_THE_KERNEL),
        )
        .on_click(cx.listener(|this, _, _, cx| this.connect_mihomo(cx)))
        .into_any_element();
        let rows = self.activity_rows(
            view.visible_indices,
            visible_count,
            unfiltered,
            compact,
            language,
            theme,
            cx,
        );

        div()
            .flex_1()
            .h_full()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(theme.surface_base)
            .child(self.activity_toolbar(
                compact,
                view.route_counts,
                visible_count,
                total_count,
                unfiltered,
                view.total_download,
                view.total_upload,
                reconnect,
                language,
                theme,
                cx,
            ))
            .child(rows)
    }

    /// Filter chips, search input, live tabular traffic totals and a refresh command.
    #[allow(clippy::too_many_arguments)]
    fn activity_toolbar(
        &self,
        compact: bool,
        counts: ActivityRouteCounts,
        visible_count: usize,
        total_count: usize,
        unfiltered: bool,
        total_download: u64,
        total_upload: u64,
        reconnect: AnyElement,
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
        let filter_tabs = self.activity_filter_bar(counts, language, theme, cx);

        let traffic_readout = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(4.0))
            .font_family(MONO_FAMILY)
            .text_size(TextRole::Metadata.size())
            .line_height(TextRole::Metadata.line_height())
            .when(!unfiltered, |el| {
                el.child(
                    div()
                        .text_color(theme.text_primary)
                        .font_weight(FontWeight::MEDIUM)
                        .child(format!("{visible_count}/{total_count}")),
                )
            })
            .child(
                div()
                    .text_color(theme.text_secondary)
                    .child(format!("↓ {}", format_bytes(total_download))),
            )
            .child(
                div()
                    .text_color(theme.text_tertiary)
                    .child(format!("↑ {}", format_bytes(total_upload))),
            );

        div()
            .flex_shrink_0()
            .px(pad_x)
            .pt(Space::Md.px())
            .pb(px(10.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(Space::Sm.px())
            .child(view_tabs)
            .child(filter_tabs)
            .when_some(self.inputs.activity_search.clone(), |toolbar, input| {
                toolbar.child(
                    div()
                        .flex_1()
                        .min_w(px(180.0))
                        .when(compact, gpui::Styled::w_full)
                        .child(input),
                )
            })
            .child(traffic_readout)
            .child(reconnect)
    }

    fn activity_filter_bar(
        &self,
        counts: ActivityRouteCounts,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let active_filter = self.activity_filter;
        let show_rejected = counts.rejected > 0 || active_filter == ActivityRouteFilter::Rejected;
        let mut filter_tabs = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded(Radius::Control.px())
            .bg(theme.surface_low)
            .border_1()
            .border_color(theme.outline_subtle)
            .child(Self::activity_filter_tab(
                "activity-filter-all",
                ActivityRouteFilter::All,
                active_filter == ActivityRouteFilter::All,
                match language {
                    Language::SimplifiedChinese => "全部",
                    Language::English => "All",
                },
                counts.all,
                theme,
                cx,
            ))
            .child(Self::activity_filter_tab(
                "activity-filter-proxied",
                ActivityRouteFilter::Proxied,
                active_filter == ActivityRouteFilter::Proxied,
                match language {
                    Language::SimplifiedChinese => "代理",
                    Language::English => "Proxy",
                },
                counts.proxied,
                theme,
                cx,
            ))
            .child(Self::activity_filter_tab(
                "activity-filter-direct",
                ActivityRouteFilter::Direct,
                active_filter == ActivityRouteFilter::Direct,
                match language {
                    Language::SimplifiedChinese => "直连",
                    Language::English => "Direct",
                },
                counts.direct,
                theme,
                cx,
            ));
        if show_rejected {
            filter_tabs = filter_tabs.child(Self::activity_filter_tab(
                "activity-filter-rejected",
                ActivityRouteFilter::Rejected,
                active_filter == ActivityRouteFilter::Rejected,
                match language {
                    Language::SimplifiedChinese => "拦截",
                    Language::English => "Reject",
                },
                counts.rejected,
                theme,
                cx,
            ));
        }
        filter_tabs
    }

    fn activity_filter_tab(
        id: &'static str,
        filter: ActivityRouteFilter,
        selected: bool,
        label: &'static str,
        count: usize,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<Div> {
        div()
            .id(id)
            .h(px(26.0))
            .px(px(9.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .gap(px(5.0))
            .cursor_pointer()
            .border_1()
            .border_color(if selected {
                theme.outline_subtle
            } else {
                gpui::rgba(0x0000_0000)
            })
            .bg(if selected {
                theme.surface_elevated
            } else {
                gpui::rgba(0x0000_0000)
            })
            .text_size(px(12.0))
            .line_height(px(16.0))
            .font_weight(if selected {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .text_color(if selected {
                theme.text_primary
            } else {
                theme.text_secondary
            })
            .when(!selected, |tab| {
                tab.hover(move |style| style.text_color(theme.text_primary))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.activity_filter != filter {
                    this.activity_filter = filter;
                    cx.notify();
                }
            }))
            .child(label)
            .child(
                div()
                    .font_family(MONO_FAMILY)
                    .text_size(px(10.5))
                    .text_color(if selected {
                        theme.text_secondary
                    } else {
                        theme.text_tertiary
                    })
                    .child(count.to_string()),
            )
    }

    fn activity_empty_state(
        no_query: bool,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        if no_query {
            empty_state(
                language.message(Message::NoActiveConnections),
                language.localized(
                    copy::activity::LIVE_TRAFFIC_APPEARS_HERE_AS_SOON_AS_THE_KERNEL_REPORTS,
                ),
                Some(
                    action_button(
                        "refresh-activity-empty",
                        language.message(Message::RefreshData),
                        ActionRole::Secondary,
                        ControlSize::Compact,
                    )
                    .accessibility_label(language.localized(
                        copy::activity::REFRESH_ACTIVITY_DATA_BY_RECONNECTING_THE_KERNEL,
                    ))
                    .border_color(theme.outline_subtle)
                    .bg(theme.surface_base)
                    .text_color(theme.text_primary)
                    .on_click(cx.listener(|this, _, _, cx| this.connect_mihomo(cx)))
                    .into_any_element(),
                ),
                theme,
            )
        } else {
            empty_state(
                language.message(Message::NoFilterMatches),
                language
                    .localized(copy::activity::TRY_A_TARGET_HOST_PROCESS_NAME_RULE_OR_ROUTE_STAGE),
                None,
                theme,
            )
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn activity_rows(
        &self,
        visible_indices: Option<ActivityVisibleIndices>,
        visible_count: usize,
        no_query: bool,
        compact: bool,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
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
                    let Some(connection) = this.active_connections.get(conn_idx) else {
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
            &self.activity_live.scroll_handle,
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
            let click_hint = match language {
                Language::SimplifiedChinese => "点击为该连接创建分流规则",
                Language::English => "Click to create a routing rule for this connection",
            };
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
                        .child(match language {
                            Language::SimplifiedChinese => "本地直连",
                            Language::English => "Local direct",
                        })
                        .into_any_element(),
                ),
            ),
            Some("REJECT") => (
                exit_status_pill(
                    match language {
                        Language::SimplifiedChinese => "拦截",
                        Language::English => "Reject",
                    },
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
                match language {
                    Language::SimplifiedChinese => "拦截",
                    Language::English => "Reject",
                },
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
    let (target_label, rule_label, exit_label, traffic_label) = match language {
        Language::SimplifiedChinese => ("目标 / 进程", "命中规则", "出口", "流量"),
        Language::English => ("TARGET / PROCESS", "RULE", "EXIT", "TRAFFIC"),
    };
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

fn classify_connection_route(connection: &Connection) -> ActivityRouteFilter {
    match user_route_stages(&connection.chains).next() {
        Some("DIRECT") | None => ActivityRouteFilter::Direct,
        Some("REJECT") => ActivityRouteFilter::Rejected,
        Some(_) => ActivityRouteFilter::Proxied,
    }
}

fn matches_route_filter(connection: &Connection, filter: ActivityRouteFilter) -> bool {
    filter == ActivityRouteFilter::All || classify_connection_route(connection) == filter
}

fn connection_network(connection: &Connection) -> Option<&'static str> {
    let raw = connection.metadata.network.as_deref()?.trim();
    if raw.eq_ignore_ascii_case("tcp") {
        Some("TCP")
    } else if raw.eq_ignore_ascii_case("udp") {
        Some("UDP")
    } else {
        None
    }
}

fn split_target_host_port(connection: &Connection, language: Language) -> (String, Option<String>) {
    let host = connection.metadata.target_host();
    let port = connection
        .metadata
        .destination_port
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    match (host, port) {
        (Some(host), Some(port)) if host.contains(':') && !host.starts_with('[') => {
            (format!("[{host}]"), Some(port.to_owned()))
        }
        (Some(host), Some(port)) => (host.to_owned(), Some(port.to_owned())),
        (Some(host), None) => (host.to_owned(), None),
        (None, Some(port)) => (copy::activity::unknown_target_port(language, port), None),
        (None, None) => (
            language
                .localized(copy::activity::UNKNOWN_TARGET)
                .to_owned(),
            None,
        ),
    }
}

/// Simplifies noisy macOS Chromium/Electron helper names (e.g. `Google Chrome Helper (Aperitif)`
/// -> `Google Chrome`) while keeping full process metadata intact for search and rule creation.
pub(super) fn humanize_process_name(raw: &str) -> &str {
    let trimmed = raw.trim();
    let basename = trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|part| !part.is_empty())
        .unwrap_or(trimmed);
    if let Some((prefix, suffix)) = basename.split_once(" Helper")
        && !prefix.is_empty()
        && (suffix.is_empty() || suffix.starts_with(" ("))
    {
        return prefix;
    }
    basename
}

fn display_process_name(connection: &Connection) -> Option<&str> {
    connection
        .metadata
        .process
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            connection
                .metadata
                .process_path
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
        .map(humanize_process_name)
        .filter(|value| !value.is_empty())
}

fn display_rule_parts(connection: &Connection, language: Language) -> (String, Option<String>) {
    let Some(kind) = connection
        .rule
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return (
            language
                .localized(copy::activity::NO_MATCHED_RULE)
                .to_owned(),
            None,
        );
    };
    let label = format_rule_kind(kind, language);
    let payload = connection
        .rule_payload
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    (label, payload)
}

pub(super) fn format_rule_kind(kind: &str, language: Language) -> String {
    let normalized = kind.to_ascii_lowercase();
    let compact = normalized.replace(['-', '_'], "");
    match (language, compact.as_str()) {
        (Language::SimplifiedChinese, "domain" | "domainsuffix") => "域名".to_owned(),
        (Language::SimplifiedChinese, "domainkeyword") => "关键词".to_owned(),
        (Language::SimplifiedChinese, "domainregex") => "正则".to_owned(),
        (Language::SimplifiedChinese, "processname") => "进程".to_owned(),
        (Language::SimplifiedChinese, "processpath") => "路径".to_owned(),
        (Language::SimplifiedChinese, "geoip") => "地区".to_owned(),
        (Language::SimplifiedChinese, "geosite" | "ruleset") => "规则集".to_owned(),
        (Language::SimplifiedChinese | Language::English, "ipcidr" | "ipcidr6" | "srcipcidr") => {
            "IP".to_owned()
        }
        (Language::SimplifiedChinese, "match") => "兜底".to_owned(),
        (Language::English, "domain" | "domainsuffix") => "Domain".to_owned(),
        (Language::English, "domainkeyword") => "Keyword".to_owned(),
        (Language::English, "domainregex") => "Regex".to_owned(),
        (Language::English, "processname") => "Process".to_owned(),
        (Language::English, "processpath") => "Path".to_owned(),
        (Language::English, "geoip") => "GeoIP".to_owned(),
        (Language::English, "geosite") => "GeoSite".to_owned(),
        (Language::English, "ruleset") => "RuleSet".to_owned(),
        (Language::English, "match") => "Match".to_owned(),
        _ => kind.to_owned(),
    }
}

/// Reads the observed chain in display order, hiding the runtime groups the kernel adds.
fn observed_route(
    connection: &Connection,
    rule_group: Option<&str>,
    language: Language,
) -> RouteChain {
    let rule_kind = connection
        .rule
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let rule = match rule_kind {
        Some(kind) => match connection
            .rule_payload
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(payload) => format!("{kind} {payload}"),
            None => kind.to_owned(),
        },
        None => language
            .localized(copy::activity::NO_MATCHED_RULE)
            .to_owned(),
    };
    let stages = user_route_stages(&connection.chains).collect::<Vec<_>>();
    let group = rule_group
        .map(str::trim)
        .filter(|group| !group.is_empty())
        .map(str::to_owned)
        .or_else(|| stages.get(1).map(|stage| (*stage).to_owned()));
    RouteChain {
        rule,
        group,
        exit: stages.first().map(|stage| (*stage).to_owned()),
    }
}

/// Picks the rule a click on this connection should create: its domain as a suffix rule, or the
/// destination address as a CIDR rule when no hostname was sniffed.
fn rule_draft_from_connection(connection: &Connection) -> Option<RuleDraft> {
    let host = [
        connection.metadata.sniff_host.as_deref(),
        connection.metadata.host.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .find(|value| !value.is_empty());
    let mut draft = if let Some(host) = host {
        ip_or_suffix_draft(host)
    } else {
        let destination = connection.metadata.destination_ip.as_deref()?.trim();
        if destination.parse::<IpAddr>().is_err() {
            return None;
        }
        ip_or_suffix_draft(destination)
    };
    draft.prefills = process_prefills(connection, &draft.value);
    Some(draft)
}

/// The process name first and the executable path second, both trimmed, without repeats and
/// without a value the draft already holds.
fn process_prefills(connection: &Connection, draft_value: &str) -> Vec<ManualRulePrefill> {
    let mut prefills: Vec<ManualRulePrefill> = Vec::new();
    for (kind, observed) in [
        (
            ManualRuleKind::ProcessName,
            connection.metadata.process.as_deref(),
        ),
        (
            ManualRuleKind::ProcessPath,
            connection.metadata.process_path.as_deref(),
        ),
    ] {
        let Some(value) = observed.map(str::trim).filter(|value| !value.is_empty()) else {
            continue;
        };
        if value == draft_value || prefills.iter().any(|prefill| prefill.value == value) {
            continue;
        }
        prefills.push(ManualRulePrefill {
            kind,
            value: value.to_owned(),
        });
    }
    prefills
}

fn ip_or_suffix_draft(value: &str) -> RuleDraft {
    let (kind, value) = match value.parse::<IpAddr>() {
        Ok(IpAddr::V4(address)) => (ManualRuleKind::IpCidr, format!("{address}/32")),
        Ok(IpAddr::V6(address)) => (ManualRuleKind::Ip6Cidr, format!("{address}/128")),
        Err(_) => (ManualRuleKind::HostSuffix, value.to_owned()),
    };
    RuleDraft {
        kind,
        value,
        prefills: Vec::new(),
    }
}

fn route_stage_label(stage: &str, language: Language) -> &str {
    match stage {
        "DIRECT" => language.localized(copy::common::DIRECT),
        _ => stage,
    }
}

#[cfg(test)]
fn connection_target(connection: &Connection, language: Language) -> String {
    let (host, port) = split_target_host_port(connection, language);
    match port {
        Some(port) => format!("{host}:{port}"),
        None => host,
    }
}

#[cfg(test)]
mod tests {
    use manis_mihomo::{Connection, ConnectionMetadata};

    fn connection(value: serde_json::Value) -> Connection {
        serde_json::from_value(value).expect("connection fixture")
    }

    #[test]
    fn rule_draft_uses_the_sniffed_host_as_a_suffix_rule() {
        let connection = connection(serde_json::json!({
            "metadata": {
                "sniffHost": "cache11-lax2.steamcontent.com",
                "host": "155.133.231.9",
                "destinationIP": "155.133.231.9",
                "destinationPort": "443"
            }
        }));
        let draft = super::rule_draft_from_connection(&connection).expect("draft");
        assert_eq!(draft.kind, crate::manual_rule::ManualRuleKind::HostSuffix);
        assert_eq!(draft.value, "cache11-lax2.steamcontent.com");
    }

    #[test]
    fn rule_draft_falls_back_to_the_destination_address() {
        let v4 = connection(serde_json::json!({"metadata": {"destinationIP": "203.0.113.7"}}));
        let draft = super::rule_draft_from_connection(&v4).expect("draft");
        assert_eq!(draft.kind, crate::manual_rule::ManualRuleKind::IpCidr);
        assert_eq!(draft.value, "203.0.113.7/32");

        let v6 = connection(serde_json::json!({"metadata": {"destinationIP": "2001:db8::1"}}));
        let draft = super::rule_draft_from_connection(&v6).expect("draft");
        assert_eq!(draft.kind, crate::manual_rule::ManualRuleKind::Ip6Cidr);
        assert_eq!(draft.value, "2001:db8::1/128");
    }

    #[gpui::test]
    fn activity_click_opens_the_rule_editor_prefilled(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext as _;
        use gpui_component::WindowExt as _;

        cx.update(crate::init);
        cx.update(|cx| cx.set_reduce_motion(true));
        let mut app = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let entity =
                cx.new(|_| super::ManisApp::with_fixture_controller("http://127.0.0.1:9090"));
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.expect("fixture app");
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.open_manual_rule_editor_for_connection(
                    crate::manual_rule::ManualRuleKind::HostSuffix,
                    "cache11-lax2.steamcontent.com".to_owned(),
                    Some("DIRECT".to_owned()),
                    Vec::new(),
                    window,
                    cx,
                );
            });
            window.draw(cx).clear(cx);
        });

        app.update(cx, |app, cx| {
            assert_eq!(
                app.manual_rule_editor_state,
                crate::app::ManualRuleEditorState::Creating
            );
            assert_eq!(
                app.manual_rule_insert,
                crate::app::ManualRuleInsert::Prepend
            );
            assert_eq!(app.manual_rule_target, "DIRECT");
            let condition = app.manual_rule_conditions.first().expect("condition");
            assert_eq!(
                condition.kind,
                crate::manual_rule::ManualRuleKind::HostSuffix
            );
            assert_eq!(
                condition.input.read(cx).value(),
                "cache11-lax2.steamcontent.com"
            );
        });
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert!(window.has_active_dialog(cx), "the rule dialog stays open");
        });
    }

    #[test]
    fn rule_draft_offers_the_process_name_then_the_process_path() {
        let connection = connection(serde_json::json!({
            "metadata": {
                "sniffHost": "cache11-lax2.steamcontent.com",
                "process": " magpie ",
                "processPath": "/Applications/magpie.app/Contents/MacOS/magpie"
            }
        }));

        let draft = super::rule_draft_from_connection(&connection).expect("draft");

        assert_eq!(
            draft
                .prefills
                .iter()
                .map(|prefill| (prefill.kind, prefill.value.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (crate::manual_rule::ManualRuleKind::ProcessName, "magpie"),
                (
                    crate::manual_rule::ManualRuleKind::ProcessPath,
                    "/Applications/magpie.app/Contents/MacOS/magpie"
                ),
            ]
        );
    }

    #[test]
    fn rule_draft_skips_prefills_that_repeat_its_own_value_or_each_other() {
        let repeated = connection(serde_json::json!({
            "metadata": { "sniffHost": "magpie", "process": "magpie" }
        }));
        assert!(
            super::rule_draft_from_connection(&repeated)
                .expect("draft")
                .prefills
                .is_empty()
        );

        let duplicated = connection(serde_json::json!({
            "metadata": {
                "destinationIP": "203.0.113.7",
                "process": "magpie",
                "processPath": "magpie"
            }
        }));
        let draft = super::rule_draft_from_connection(&duplicated).expect("draft");
        assert_eq!(
            draft
                .prefills
                .iter()
                .map(|prefill| (prefill.kind, prefill.value.as_str()))
                .collect::<Vec<_>>(),
            vec![(crate::manual_rule::ManualRuleKind::ProcessName, "magpie")]
        );
    }

    #[test]
    fn rule_draft_has_no_prefills_without_process_metadata() {
        let connection =
            connection(serde_json::json!({"metadata": {"destinationIP": "203.0.113.7"}}));

        assert!(
            super::rule_draft_from_connection(&connection)
                .expect("draft")
                .prefills
                .is_empty()
        );
    }

    #[test]
    fn rule_draft_skips_connections_without_a_target() {
        let empty = connection(serde_json::json!({"metadata": {}}));
        assert!(super::rule_draft_from_connection(&empty).is_none());
    }

    /// A rendered connection row is the whole click-to-prefill path: it must exist in the list,
    /// take the click, and open the editor on the host's suffix rule.
    #[gpui::test]
    fn a_rendered_connection_row_opens_the_rule_editor_prefilled(cx: &mut gpui::TestAppContext) {
        use gpui::{AppContext as _, Modifiers};

        cx.update(crate::init);
        let mut app = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| {
                let mut app = super::ManisApp::with_fixture_controller("http://127.0.0.1:1");
                app.primary_workspace = manis_core::PrimaryWorkspace::Activity;
                app.active_connections = vec![connection(serde_json::json!({
                    "metadata": {
                        "sniffHost": "chat.openai.com",
                        "process": "Safari",
                        "destinationPort": "443",
                        "destinationIP": "203.0.113.10"
                    },
                    "chains": ["SG-02", "AI 自动选择", "__MANIS_GLOBAL__", "GLOBAL"],
                    "rule": "DOMAIN-SUFFIX",
                    "rulePayload": "openai.com",
                    "download": 14_200_000,
                    "upload": 3_100_000
                }))];
                app
            });
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.expect("fixture app");
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let bounds = cx
            .debug_bounds("activity-connection-0")
            .expect("the connection row renders");
        cx.simulate_click(bounds.center(), Modifiers::none());

        app.read_with(cx, |app, cx| {
            assert_eq!(
                app.manual_rule_editor_state,
                crate::app::ManualRuleEditorState::Creating
            );
            let condition = app.manual_rule_conditions.first().expect("condition");
            assert_eq!(
                condition.kind,
                crate::manual_rule::ManualRuleKind::HostSuffix
            );
            assert_eq!(condition.input.read(cx).value(), "chat.openai.com");
            // The exit the chain reports becomes the draft's target; this fixture has no
            // catalog, so the editor falls back to DIRECT.
            assert!(!app.manual_rule_target.is_empty());
        });
    }

    /// The chain reads rule, then policy group, then exit, and never shows a runtime group.
    #[test]
    fn observed_route_reads_from_the_matched_group_to_the_exit_node() {
        let mut connection = connection(serde_json::json!({
            "metadata": {"host": "www.example.com"},
            "rule": "DomainSuffix",
            "rulePayload": "example.com",
            "chains": ["HK05", "__MANIS_GLOBAL__", "GLOBAL"]
        }));
        let chain = super::observed_route(
            &connection,
            Some("Manual rules"),
            crate::localization::Language::SimplifiedChinese,
        );
        assert_eq!(chain.rule, "DomainSuffix example.com");
        assert_eq!(chain.group.as_deref(), Some("Manual rules"));
        assert_eq!(chain.exit.as_deref(), Some("HK05"));

        connection.chains = vec![
            "HK05".to_owned(),
            "Hong Kong".to_owned(),
            "Streaming".to_owned(),
        ];
        let chain = super::observed_route(
            &connection,
            Some("Streaming rules"),
            crate::localization::Language::English,
        );
        assert_eq!(chain.group.as_deref(), Some("Streaming rules"));
        assert_eq!(chain.exit.as_deref(), Some("HK05"));

        // Without a matched rule group the chain falls back to the exit's own policy group.
        let chain =
            super::observed_route(&connection, None, crate::localization::Language::English);
        assert_eq!(chain.group.as_deref(), Some("Hong Kong"));
    }

    #[test]
    fn observed_route_names_direct_connections_and_missing_rules() {
        let connection = connection(serde_json::json!({
            "metadata": {"host": "www.example.com"},
            "chains": ["DIRECT"]
        }));
        let chain = super::observed_route(
            &connection,
            None,
            crate::localization::Language::SimplifiedChinese,
        );
        assert_eq!(chain.rule, "未匹配规则");
        assert_eq!(chain.group, None);
        assert_eq!(chain.exit.as_deref(), Some("DIRECT"));
    }

    #[test]
    fn activity_target_skips_blank_hosts_and_uses_every_mihomo_fallback() {
        let mut connection = Connection {
            id: Some("fixture".to_owned()),
            metadata: ConnectionMetadata {
                host: Some(String::new()),
                destination_ip: Some("93.184.216.34".to_owned()),
                destination_port: Some("443".to_owned()),
                ..ConnectionMetadata::default()
            },
            upload: 0,
            download: 0,
            start: None,
            chains: Vec::new(),
            provider_chains: Vec::new(),
            rule: None,
            rule_payload: None,
        };

        assert_eq!(
            super::connection_target(&connection, crate::localization::Language::English),
            "93.184.216.34:443"
        );

        connection.metadata.sniff_host = Some("www.example.com".to_owned());
        connection.metadata.remote_destination = Some("203.0.113.10".to_owned());
        assert_eq!(
            super::connection_target(&connection, crate::localization::Language::English),
            "www.example.com:443"
        );

        connection.metadata.sniff_host = None;
        connection.metadata.destination_ip = Some("2001:db8::1".to_owned());
        assert_eq!(
            super::connection_target(&connection, crate::localization::Language::English),
            "[2001:db8::1]:443"
        );

        connection.metadata.destination_ip = None;
        connection.metadata.remote_destination = None;
        assert_eq!(
            super::connection_target(
                &connection,
                crate::localization::Language::SimplifiedChinese
            ),
            "未知目标 · 端口 443"
        );
    }

    #[test]
    fn activity_helpers_humanize_process_names_rules_and_route_filters() {
        assert_eq!(
            super::humanize_process_name("Google Chrome Helper (Aperitif)"),
            "Google Chrome"
        );
        assert_eq!(super::humanize_process_name("Arc Helper"), "Arc");
        assert_eq!(
            super::humanize_process_name("/Applications/Telegram.app/Contents/MacOS/Telegram"),
            "Telegram"
        );
        assert_eq!(
            super::format_rule_kind(
                "DomainSuffix",
                crate::localization::Language::SimplifiedChinese
            ),
            "域名"
        );
        assert_eq!(
            super::format_rule_kind(
                "ProcessName",
                crate::localization::Language::SimplifiedChinese
            ),
            "进程"
        );
        assert_eq!(
            super::format_rule_kind("GeoIP", crate::localization::Language::SimplifiedChinese),
            "地区"
        );
        assert_eq!(
            super::format_rule_kind("Match", crate::localization::Language::SimplifiedChinese),
            "兜底"
        );

        let proxied = connection(serde_json::json!({
            "chains": ["JP 01", "默认兜底", "__MANIS_GLOBAL__", "GLOBAL"]
        }));
        let direct = connection(serde_json::json!({ "chains": ["DIRECT"] }));
        let rejected = connection(serde_json::json!({ "chains": ["REJECT"] }));
        assert_eq!(
            super::classify_connection_route(&proxied),
            super::ActivityRouteFilter::Proxied
        );
        assert_eq!(
            super::classify_connection_route(&direct),
            super::ActivityRouteFilter::Direct
        );
        assert_eq!(
            super::classify_connection_route(&rejected),
            super::ActivityRouteFilter::Rejected
        );
    }
}
