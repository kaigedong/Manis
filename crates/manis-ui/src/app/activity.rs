use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, Div, FontWeight, ParentElement, Styled, UniformListScrollHandle, div, prelude::*,
    px,
};
use manis_core::WindowSizeClass;
use manis_mihomo::Connection;

mod format;
mod matching;
mod rows;
mod search;
#[cfg(test)]
mod tests;
mod traffic;

use format::{classify_connection_route, matches_route_filter};
#[cfg(test)]
use format::{connection_target, observed_route, rule_draft_from_connection};
pub(super) use format::{format_rule_kind, humanize_process_name};
use matching::ActivityRuleMatcher;
use search::ConnectionSearchText;
pub(in crate::app) use traffic::TrafficViewState;

/// Persistent scroll handle and per-snapshot view cache for the Live Activity table.
#[derive(Default)]
pub(super) struct ActivityLiveState {
    pub(super) scroll_handle: UniformListScrollHandle,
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

use super::{ManisApp, format_bytes};
use crate::{
    components::{ActionRole, action_button, empty_state},
    localization::{Language, Message, copy},
    theme::{ControlSize, MONO_FAMILY, Space, TextRole, Theme},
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

struct ActivityToolbarView {
    pub(super) compact: bool,
    counts: ActivityRouteCounts,
    pub(super) visible_count: usize,
    total_count: usize,
    unfiltered: bool,
    total_download: u64,
    total_upload: u64,
    reconnect: AnyElement,
}

pub(super) struct ActivityRowsView {
    pub(super) visible_indices: Option<ActivityVisibleIndices>,
    pub(super) visible_count: usize,
    pub(super) no_query: bool,
    pub(super) compact: bool,
}

impl ManisApp {
    pub(super) fn activity_workspace(
        &self,
        theme: Theme,
        size_class: WindowSizeClass,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        match self.activity.tab {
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
            connections_generation: self.activity.connections_generation,
            connections_fingerprint: fingerprint_connections(&self.activity.connections),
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
        if let Some(cached) = self.activity.live.cached_view.borrow().as_ref()
            && cached.key == cache_key
        {
            return cached.data.clone();
        }

        let route_counts = ActivityRouteCounts::from_connections(&self.activity.connections);
        let unfiltered = normalized_query.is_empty() && active_filter == ActivityRouteFilter::All;
        let (visible_indices, total_upload, total_download) = if unfiltered {
            let mut upload = 0_u64;
            let mut download = 0_u64;
            for connection in &self.activity.connections {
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
            for (index, connection) in self.activity.connections.iter().enumerate() {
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
        *self.activity.live.cached_view.borrow_mut() = Some(CachedActivityLiveView {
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
        let active_filter = self.activity.filter;
        let unfiltered = normalized_query.is_empty() && active_filter == ActivityRouteFilter::All;
        let view = self.build_activity_live_view(&normalized_query, active_filter, language);
        let total_count = self.activity.connections.len();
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
            ActivityRowsView {
                visible_indices: view.visible_indices,
                visible_count,
                no_query: unfiltered,
                compact,
            },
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
                ActivityToolbarView {
                    compact,
                    counts: view.route_counts,
                    visible_count,
                    total_count,
                    unfiltered,
                    total_download: view.total_download,
                    total_upload: view.total_upload,
                    reconnect,
                },
                language,
                theme,
                cx,
            ))
            .child(rows)
    }

    /// Filter chips, search input, live tabular traffic totals and a refresh command.
    fn activity_toolbar(
        &self,
        view: ActivityToolbarView,
        language: Language,
        theme: Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let ActivityToolbarView {
            compact,
            counts,
            visible_count,
            total_count,
            unfiltered,
            total_download,
            total_upload,
            reconnect,
        } = view;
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
        let active_filter = self.activity.filter;
        let show_rejected = counts.rejected > 0 || active_filter == ActivityRouteFilter::Rejected;
        let mut filter_tabs = crate::components::segmented_track(theme)
            .child(Self::activity_filter_tab(
                "activity-filter-all",
                ActivityRouteFilter::All,
                active_filter == ActivityRouteFilter::All,
                language.localized(copy::activity::FILTER_ALL),
                counts.all,
                theme,
                cx,
            ))
            .child(Self::activity_filter_tab(
                "activity-filter-proxied",
                ActivityRouteFilter::Proxied,
                active_filter == ActivityRouteFilter::Proxied,
                language.localized(copy::activity::FILTER_PROXY),
                counts.proxied,
                theme,
                cx,
            ))
            .child(Self::activity_filter_tab(
                "activity-filter-direct",
                ActivityRouteFilter::Direct,
                active_filter == ActivityRouteFilter::Direct,
                language.localized(copy::activity::FILTER_DIRECT),
                counts.direct,
                theme,
                cx,
            ));
        if show_rejected {
            filter_tabs = filter_tabs.child(Self::activity_filter_tab(
                "activity-filter-rejected",
                ActivityRouteFilter::Rejected,
                active_filter == ActivityRouteFilter::Rejected,
                language.localized(copy::activity::FILTER_REJECT),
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
        crate::components::segmented_pill(id, selected, theme)
            .h(px(26.0))
            .gap(px(5.0))
            .border_1()
            .border_color(if selected {
                theme.outline_subtle
            } else {
                gpui::rgba(0x0000_0000)
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.activity.filter != filter {
                    this.activity.filter = filter;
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

    pub(super) fn activity_empty_state(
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
}
