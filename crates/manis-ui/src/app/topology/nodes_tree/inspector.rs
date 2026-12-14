use std::collections::{BTreeMap, BTreeSet};

use gpui::{
    Context, Div, ElementId, FontWeight, InteractiveElement, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};

use super::super::{
    NodesTreeFocus, PolicyMemberEditOp, col_tag, legend_entry, topology_arrow_sep,
    topology_inspector_bar,
};
use super::{TreeNodeData, TreePolicyData, TreeSourceChip, graph::policy_member_summary};
use crate::{
    app::{ManisApp, nodes::region_code},
    components::{RouteSegmentKind, StatusTone, region_code_badge, route_segment, status_badge},
    localization::{Language, copy},
    mihomo::ControllerState,
    theme::{Space, Theme},
};

#[derive(Clone, Copy)]
pub(super) struct NodesTreeInspectorView<'a> {
    pub(super) policies: &'a [TreePolicyData],
    pub(super) all_nodes: &'a [TreeNodeData],
    pub(super) focus: Option<&'a NodesTreeFocus>,
    pub(super) pinned_policy_id: Option<&'a str>,
}

#[derive(Clone, Copy)]
pub(super) struct NodesColHeaderView<'a> {
    pub(super) col_number: usize,
    pub(super) visible_count: usize,
    pub(super) total_count: usize,
    pub(super) source_chips: &'a [TreeSourceChip],
    pub(super) active_filter: Option<&'a str>,
}

impl ManisApp {
    pub(super) fn nodes_tree_inspector(
        &self,
        view: NodesTreeInspectorView<'_>,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut summary = div()
            .flex()
            .items_center()
            .gap(Space::Sm.px())
            .flex_wrap()
            .min_w_0()
            .flex_1();

        match view.focus {
            None => {}
            Some(NodesTreeFocus::Policy(policy_id)) => {
                if let Some(policy) = view.policies.iter().find(|item| item.id == *policy_id) {
                    summary = self
                        .populate_policy_inspector_summary(summary, policy, view, language, theme);
                }
            }
            Some(NodesTreeFocus::Node(node_name)) => {
                summary =
                    populate_node_inspector_summary(summary, node_name, view, language, theme);
            }
        }

        let mut right = div()
            .flex()
            .items_center()
            .gap(Space::Md.px())
            .flex_shrink_0()
            .child(legend_entry(
                theme.status_success,
                language.localized(copy::topology::NODES_LEGEND_ACTIVE_EXIT),
                theme.text_tertiary,
            ))
            .child(legend_entry(
                theme.action_primary,
                language.localized(copy::topology::NODES_LEGEND_GROUP_MEMBER),
                theme.text_tertiary,
            ));

        if !matches!(self.controller, ControllerState::Connected { .. }) {
            right = right.child(self.connection_button(theme, cx));
        }
        right = right.child(Self::managed_policy_add_button(
            "add-policy-group-tree",
            language,
            theme,
            cx,
        ));

        topology_inspector_bar(
            "nodes-tree-inspector",
            theme.action_primary,
            view.focus.is_some(),
            summary,
            right,
            theme,
        )
    }

    fn populate_policy_inspector_summary(
        &self,
        mut summary: Div,
        policy: &TreePolicyData,
        view: NodesTreeInspectorView<'_>,
        language: Language,
        theme: Theme,
    ) -> Div {
        let policy_name_map: BTreeMap<String, usize> = view
            .policies
            .iter()
            .enumerate()
            .map(|(idx, p)| (p.name.clone(), idx))
            .collect();
        let member_summary = policy_member_summary(policy, &policy_name_map, language);
        summary = summary
            .child(route_segment(
                policy.name.clone(),
                RouteSegmentKind::Group,
                None,
                theme,
            ))
            .child(status_badge(
                format!("{} · {member_summary}", policy.strategy),
                StatusTone::Neutral,
                theme,
            ));

        // Walk active exit chain (cycle-safe) so nested policy groups display
        // every hop down to the final exit node.
        let mut visited_ids = BTreeSet::from([policy.id.clone()]);
        let mut curr = policy;
        let mut had_hop = false;
        while let Some(exit_name) = curr.current_exit.as_deref() {
            had_hop = true;
            summary = summary.child(topology_arrow_sep(theme));
            if let Some(next_policy) = view.policies.iter().find(|p| p.name == exit_name) {
                summary = summary.child(route_segment(
                    next_policy.name.clone(),
                    RouteSegmentKind::Group,
                    None,
                    theme,
                ));
                if !visited_ids.insert(next_policy.id.clone()) {
                    break;
                }
                curr = next_policy;
            } else {
                let display = Self::policy_candidate_display_name(exit_name);
                let exit_label = match curr.current_latency_ms {
                    Some(ms) => format!("{display} · {ms} ms"),
                    None => display.to_owned(),
                };
                summary = summary.child(route_segment(
                    exit_label,
                    RouteSegmentKind::Exit,
                    curr.current_latency_ms,
                    theme,
                ));
                break;
            }
        }
        if !had_hop {
            summary = summary
                .child(topology_arrow_sep(theme))
                .child(route_segment(
                    language.localized(copy::topology::NO_EXIT),
                    RouteSegmentKind::Exit,
                    None,
                    theme,
                ));
        }

        if view.pinned_policy_id == Some(policy.id.as_str()) {
            summary = self.append_pinned_policy_badge(summary, policy, language, theme);
        }
        summary
    }

    fn append_pinned_policy_badge(
        &self,
        summary: Div,
        policy: &TreePolicyData,
        language: Language,
        theme: Theme,
    ) -> Div {
        if let Some(pending) = self
            .topology
            .pending_member_edit
            .as_ref()
            .filter(|pending| {
                policy.managed_id.as_deref() == Some(pending.parent_policy_id.as_str())
            })
        {
            let (badge_text, tone) = match pending.op {
                PolicyMemberEditOp::Add => (
                    copy::topology::confirm_add_member_banner(
                        language,
                        &pending.target_label,
                        &pending.parent_policy_name,
                    ),
                    StatusTone::Success,
                ),
                PolicyMemberEditOp::Remove => (
                    copy::topology::confirm_remove_member_banner(
                        language,
                        &pending.target_label,
                        &pending.parent_policy_name,
                    ),
                    StatusTone::Danger,
                ),
            };
            return summary.child(status_badge(badge_text, tone, theme));
        }

        let pin_hint = if policy.managed_id.is_some() {
            language.localized(copy::topology::PINNED_EDIT_MEMBERS_HINT)
        } else if policy.allows_manual_selection {
            language.localized(copy::topology::PINNED_SWITCH_EXIT_HINT)
        } else {
            language.localized(copy::topology::PINNED_AUTO_POLICY_HINT)
        };
        summary.child(status_badge(pin_hint, StatusTone::Route, theme))
    }

    pub(super) fn nodes_tree_nodes_col_header(
        view: NodesColHeaderView<'_>,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut header = div().flex().flex_col().gap(px(6.0)).child(col_tag(
            copy::topology::all_nodes_column(language, view.col_number, view.visible_count),
            theme.status_success,
            theme.status_success_soft,
        ));

        if view.source_chips.len() > 1 {
            let mut filters = div().flex().items_center().gap(px(4.0)).flex_wrap();
            let all_selected = view.active_filter.is_none();
            filters = filters.child(
                source_filter_chip("tree-source-filter-all", all_selected, theme)
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.topology.cancel_auto_scroll();
                        this.topology.node_source_filter = None;
                        cx.notify();
                    }))
                    .child(copy::topology::all_sources_filter(
                        language,
                        view.total_count,
                    )),
            );

            for chip in view.source_chips {
                let selected = view.active_filter == Some(chip.id.as_str());
                let dot_color = match chip.color_index % 3 {
                    0 => theme.action_primary,
                    1 => theme.route_trace,
                    _ => theme.status_success,
                };
                let chip_id = chip.id.clone();
                filters = filters.child(
                    source_filter_chip(
                        format!("tree-source-filter-{}", chip.color_index),
                        selected,
                        theme,
                    )
                    .gap(px(4.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.topology.cancel_auto_scroll();
                        this.topology.node_source_filter = Some(chip_id.clone());
                        cx.notify();
                    }))
                    .child(div().size(px(5.0)).rounded_full().bg(dot_color))
                    .child(format!("{} ({})", chip.name, chip.count)),
                );
            }
            header = header.child(filters);
        }

        header
    }
}

fn populate_node_inspector_summary(
    summary: Div,
    node_name: &str,
    view: NodesTreeInspectorView<'_>,
    language: Language,
    theme: Theme,
) -> Div {
    let belong_count = view
        .policies
        .iter()
        .filter(|policy| policy.members.iter().any(|(_, name)| name == node_name))
        .count();
    let active_count = view
        .policies
        .iter()
        .filter(|policy| policy.current_exit.as_deref() == Some(node_name))
        .count();
    let node = view.all_nodes.iter().find(|item| item.name == node_name);
    summary
        .child(region_code_badge(
            node.map_or_else(|| region_code(node_name), |n| n.region.clone()),
            theme,
        ))
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_primary)
                .child(ManisApp::policy_candidate_display_name(node_name).to_owned()),
        )
        .child(status_badge(
            copy::topology::in_policy_groups_count(language, belong_count),
            StatusTone::Neutral,
            theme,
        ))
        .when(active_count > 0, |row| {
            row.child(status_badge(
                copy::topology::active_in_groups_count(language, active_count),
                StatusTone::Success,
                theme,
            ))
        })
}

fn source_filter_chip(id: impl Into<ElementId>, selected: bool, theme: Theme) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(8.0))
        .h(px(22.0))
        .rounded_full()
        .cursor_pointer()
        .flex()
        .items_center()
        .bg(if selected {
            theme.action_soft
        } else {
            theme.surface_low
        })
        .border_1()
        .border_color(if selected {
            theme.action_primary
        } else {
            theme.outline_subtle
        })
        .text_size(px(10.5))
        .font_weight(if selected {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if selected {
            theme.action_primary
        } else {
            theme.text_secondary
        })
}
