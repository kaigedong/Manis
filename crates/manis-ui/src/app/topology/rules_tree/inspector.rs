use std::collections::BTreeSet;

use gpui::{Context, Div, ParentElement, Stateful, Styled, div, prelude::FluentBuilder as _};
use gpui_component::IconName;

use super::super::{
    RulesTreeFocus, legend_entry, topology_arrow_sep as arrow_sep, topology_inspector_bar,
};
use super::{
    ActiveExitSlot, DIRECT_TARGET, PolicySlot, REJECT_TARGET, RuleTreeItem, RulesTreeViewCtx,
};
use crate::{
    app::ManisApp,
    components::{
        ActionRole, RouteSegmentKind, StatusTone, action_button, route_segment, status_badge,
    },
    localization::{Message, copy},
    theme::{ControlSize, Space},
};

#[derive(Clone, Copy)]
pub(super) struct RulesTreeInspectorView<'a> {
    pub(super) rule_items: &'a [&'a RuleTreeItem],
    pub(super) policy_slots: &'a [PolicySlot],
    pub(super) exit_slots: &'a [ActiveExitSlot],
    pub(super) focus: Option<&'a RulesTreeFocus>,
    pub(super) pinned_rule: Option<&'a RuleTreeItem>,
    pub(super) manual_expanded: bool,
}

impl ManisApp {
    pub(super) fn rules_tree_inspector(
        view: RulesTreeInspectorView<'_>,
        ctx: RulesTreeViewCtx,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let RulesTreeViewCtx { language, theme } = ctx;
        let summary = build_rules_inspector_summary(view, ctx);

        let actions = div()
            .flex()
            .items_center()
            .gap(Space::Md.px())
            .flex_shrink_0()
            .child(legend_entry(
                theme.route_trace,
                language.localized(copy::topology::RULES_LEGEND_RULE_MATCH),
                theme.text_tertiary,
            ))
            .child(legend_entry(
                theme.status_success,
                language.localized(copy::topology::RULES_LEGEND_ACTIVE_EXIT),
                theme.text_tertiary,
            ))
            .child(
                action_button(
                    "open-local-rule-group-editor-tree",
                    language.localized(copy::configuration::ADD_LOCAL_RULE_GROUP),
                    ActionRole::Secondary,
                    ControlSize::Compact,
                )
                .icon(IconName::Plus)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_local_rule_group_editor_new(window, cx);
                })),
            )
            .child(
                action_button(
                    "open-manual-rule-editor-tree",
                    language.message(Message::AddRule),
                    ActionRole::Primary,
                    ControlSize::Compact,
                )
                .icon(IconName::Plus)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_manual_rule_editor(window, cx);
                })),
            );

        topology_inspector_bar(
            "rules-tree-inspector",
            theme.route_trace,
            view.focus.is_some(),
            summary,
            actions,
            theme,
        )
    }
}

fn build_rules_inspector_summary(view: RulesTreeInspectorView<'_>, ctx: RulesTreeViewCtx) -> Div {
    let RulesTreeViewCtx { language, theme } = ctx;
    let summary = div()
        .flex()
        .items_center()
        .gap(Space::Sm.px())
        .flex_wrap()
        .min_w_0()
        .flex_1();

    match view.focus {
        None => {
            if view.manual_expanded {
                summary.child(status_badge(
                    language.localized(copy::topology::MANUAL_RULES_EXPANDED_HINT),
                    StatusTone::Neutral,
                    theme,
                ))
            } else {
                summary
            }
        }
        Some(RulesTreeFocus::Rule(rule_id)) => rule_focus_summary(summary, rule_id, view, ctx),
        Some(RulesTreeFocus::Policy(policy_name)) => {
            policy_focus_summary(summary, policy_name, view, ctx)
        }
        Some(RulesTreeFocus::Exit(exit_name)) => exit_focus_summary(summary, exit_name, view, ctx),
    }
}

fn rule_focus_summary(
    summary: Div,
    rule_id: &str,
    view: RulesTreeInspectorView<'_>,
    ctx: RulesTreeViewCtx,
) -> Div {
    let RulesTreeViewCtx { language, theme } = ctx;
    let Some(item) = view.rule_items.iter().copied().find(|r| r.id == rule_id) else {
        return summary;
    };
    let slot = view
        .policy_slots
        .iter()
        .find(|p| p.name == item.target_policy);
    let exit_name = slot.map_or(DIRECT_TARGET, |p| p.exit_name.as_str());
    let exit_kind = if exit_name.eq_ignore_ascii_case(DIRECT_TARGET) {
        RouteSegmentKind::Direct
    } else if exit_name.eq_ignore_ascii_case(REJECT_TARGET) {
        RouteSegmentKind::Reject
    } else {
        RouteSegmentKind::Exit
    };
    let exit_label = match slot.and_then(|s| s.latency_ms) {
        Some(ms) => format!(
            "{} · {ms} ms",
            ManisApp::policy_candidate_display_name(exit_name)
        ),
        None => ManisApp::policy_candidate_display_name(exit_name).to_owned(),
    };
    summary
        .child(route_segment(
            item.title.clone(),
            RouteSegmentKind::Rule,
            None,
            theme,
        ))
        .child(arrow_sep(theme))
        .child(route_segment(
            item.target_policy.clone(),
            RouteSegmentKind::Group,
            None,
            theme,
        ))
        .child(arrow_sep(theme))
        .child(route_segment(
            exit_label,
            exit_kind,
            slot.and_then(|s| s.latency_ms),
            theme,
        ))
        .when(!item.enabled, |row| {
            row.child(status_badge(
                language.localized(copy::configuration::DISABLED),
                StatusTone::Neutral,
                theme,
            ))
        })
        .when(
            view.pinned_rule.is_some_and(|pinned| pinned.id == item.id),
            |row| {
                row.child(status_badge(
                    language.localized(copy::topology::PINNED_RULE_RETARGET_HINT),
                    StatusTone::Route,
                    theme,
                ))
            },
        )
}

fn policy_focus_summary(
    summary: Div,
    policy_name: &str,
    view: RulesTreeInspectorView<'_>,
    ctx: RulesTreeViewCtx,
) -> Div {
    let RulesTreeViewCtx { language, theme } = ctx;
    let upstream_count = view
        .rule_items
        .iter()
        .filter(|r| r.enabled && r.target_policy == policy_name)
        .count();
    let slot = view.policy_slots.iter().find(|p| p.name == policy_name);
    let exit_name = slot.map_or(DIRECT_TARGET, |p| p.exit_name.as_str());
    summary
        .child(status_badge(
            copy::topology::upstream_rules_count(language, upstream_count),
            StatusTone::Route,
            theme,
        ))
        .child(arrow_sep(theme))
        .child(route_segment(
            policy_name.to_owned(),
            RouteSegmentKind::Group,
            None,
            theme,
        ))
        .child(arrow_sep(theme))
        .child(route_segment(
            ManisApp::policy_candidate_display_name(exit_name).to_owned(),
            if exit_name.eq_ignore_ascii_case(DIRECT_TARGET) {
                RouteSegmentKind::Direct
            } else {
                RouteSegmentKind::Exit
            },
            slot.and_then(|s| s.latency_ms),
            theme,
        ))
}

fn exit_focus_summary(
    summary: Div,
    exit_name: &str,
    view: RulesTreeInspectorView<'_>,
    ctx: RulesTreeViewCtx,
) -> Div {
    let RulesTreeViewCtx { language, theme } = ctx;
    let using_policies: BTreeSet<&str> = view
        .policy_slots
        .iter()
        .filter(|p| p.exit_name == exit_name)
        .map(|p| p.name.as_str())
        .collect();
    let rule_count = view
        .rule_items
        .iter()
        .filter(|r| r.enabled && using_policies.contains(r.target_policy.as_str()))
        .count();
    let exit = view.exit_slots.iter().find(|e| e.name == exit_name);
    summary
        .child(route_segment(
            ManisApp::policy_candidate_display_name(exit_name).to_owned(),
            if exit_name.eq_ignore_ascii_case(DIRECT_TARGET) {
                RouteSegmentKind::Direct
            } else {
                RouteSegmentKind::Exit
            },
            exit.and_then(|e| e.latency_ms),
            theme,
        ))
        .child(arrow_sep(theme))
        .child(status_badge(
            copy::topology::exit_policy_groups_count(language, using_policies.len()),
            StatusTone::Neutral,
            theme,
        ))
        .child(arrow_sep(theme))
        .child(status_badge(
            copy::topology::exit_active_rules_count(language, rule_count),
            StatusTone::Route,
            theme,
        ))
}
