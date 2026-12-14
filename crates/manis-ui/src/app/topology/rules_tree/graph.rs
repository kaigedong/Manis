use std::collections::BTreeSet;

use super::super::{BezierEdge, EdgeOrientation, RulesTreeFocus, with_alpha};
use super::{PolicyCardViewState, PolicyPinRole, PolicySlot, RuleTreeItem};
use crate::theme::Theme;

pub(super) fn compute_rules_tree_highlights<'a>(
    rule_items: &[&'a RuleTreeItem],
    policy_slots: &'a [PolicySlot],
    focus: Option<&RulesTreeFocus>,
) -> (BTreeSet<&'a str>, BTreeSet<&'a str>, BTreeSet<&'a str>) {
    let mut rules = BTreeSet::new();
    let mut policies = BTreeSet::new();
    let mut exits = BTreeSet::new();

    match focus {
        None => {}
        Some(RulesTreeFocus::Rule(rule_id)) => {
            if let Some(item) = rule_items.iter().copied().find(|r| r.id == *rule_id) {
                rules.insert(item.id.as_str());
                if let Some(slot) = policy_slots.iter().find(|p| p.name == item.target_policy) {
                    policies.insert(slot.name.as_str());
                    exits.insert(slot.exit_name.as_str());
                }
            }
        }
        Some(RulesTreeFocus::Policy(policy_name)) => {
            if let Some(slot) = policy_slots.iter().find(|p| p.name == *policy_name) {
                policies.insert(slot.name.as_str());
                exits.insert(slot.exit_name.as_str());
                for item in rule_items {
                    if item.enabled && item.target_policy == slot.name {
                        rules.insert(item.id.as_str());
                    }
                }
            }
        }
        Some(RulesTreeFocus::Exit(exit_name)) => {
            for slot in policy_slots {
                if slot.exit_name == *exit_name {
                    exits.insert(slot.exit_name.as_str());
                    policies.insert(slot.name.as_str());
                }
            }
            for item in rule_items {
                if item.enabled && policies.contains(item.target_policy.as_str()) {
                    rules.insert(item.id.as_str());
                }
            }
        }
    }

    (rules, policies, exits)
}

pub(super) fn build_rules_tree_edges(
    rule_items: &[&RuleTreeItem],
    policy_slots: &[PolicySlot],
    focus: Option<&RulesTreeFocus>,
    preview_switch_target: Option<(&str, &str)>,
    manual_expanded: bool,
    theme: Theme,
) -> Vec<BezierEdge> {
    let (hl_rules, hl_policies, hl_exits) =
        compute_rules_tree_highlights(rule_items, policy_slots, focus);
    let has_focus = focus.is_some();
    let referenced_policies: BTreeSet<&str> = rule_items
        .iter()
        .map(|item| item.target_policy.as_str())
        .collect();
    let mut edges = Vec::new();

    // Stage 1 -> Stage 2: Rule -> Policy Group (only active-mode rules emit wires).
    for item in rule_items {
        let highlighted = hl_rules.contains(item.id.as_str())
            && hl_policies.contains(item.target_policy.as_str());
        let (color, width, dashed, layer) = if highlighted {
            (theme.route_trace, 2.5, !item.enabled, 2)
        } else if !item.enabled {
            (with_alpha(theme.outline_strong, 0.14), 1.1, true, 0)
        } else if has_focus {
            (with_alpha(theme.outline_strong, 0.06), 1.0, false, 0)
        } else {
            (with_alpha(theme.route_trace, 0.30), 1.45, false, 1)
        };
        edges.push(BezierEdge {
            from_key: format!("r:{}", item.id),
            to_key: format!("rp:{}", item.target_policy),
            orientation: EdgeOrientation::Horizontal,
            color,
            width,
            dashed,
            layer,
        });
    }

    // Live dashed preview wire when hovering a candidate policy while a rule is pinned.
    if let Some((rule_id, candidate_policy)) = preview_switch_target {
        edges.push(BezierEdge {
            from_key: format!("r:{rule_id}"),
            to_key: format!("rp:{candidate_policy}"),
            orientation: EdgeOrientation::Horizontal,
            color: with_alpha(theme.route_trace, 0.88),
            width: 2.2,
            dashed: true,
            layer: 3,
        });
    }

    // Stage 2 -> Stage 3: Policy Group -> Active Exit
    for slot in policy_slots {
        let is_preview_policy =
            preview_switch_target.is_some_and(|(_, target)| target == slot.name);
        if manual_expanded
            && !referenced_policies.contains(slot.name.as_str())
            && !hl_policies.contains(slot.name.as_str())
            && !is_preview_policy
        {
            continue;
        }
        let highlighted = is_preview_policy
            || (hl_policies.contains(slot.name.as_str())
                && hl_exits.contains(slot.exit_name.as_str()));
        let (color, width, dashed, layer) = if is_preview_policy {
            (with_alpha(theme.status_success, 0.85), 2.2, true, 3)
        } else if highlighted {
            if slot.is_direct || slot.is_reject {
                (theme.text_primary, 2.4, false, 2)
            } else {
                (theme.status_success, 2.6, false, 2)
            }
        } else if has_focus {
            (with_alpha(theme.outline_strong, 0.06), 1.0, false, 0)
        } else {
            (with_alpha(theme.status_success, 0.34), 1.5, false, 1)
        };
        edges.push(BezierEdge {
            from_key: format!("rp:{}", slot.name),
            to_key: format!("re:{}", slot.exit_name),
            orientation: EdgeOrientation::Horizontal,
            color,
            width,
            dashed,
            layer,
        });
    }

    edges
}

pub(super) fn policy_card_visual_style(
    state: &PolicyCardViewState,
    neutral_builtin: bool,
    theme: Theme,
) -> (gpui::Rgba, gpui::Rgba, bool) {
    let is_hovered_switch = matches!(
        state.pin_role,
        PolicyPinRole::SwitchCandidate { hovered: true, .. }
    );
    let dimmed = state.has_focus && !state.highlighted && !is_hovered_switch;
    let (card_bg, card_border) = if is_hovered_switch {
        (theme.route_soft, theme.route_trace)
    } else if state.highlighted {
        if neutral_builtin {
            (theme.surface_high, theme.outline_strong)
        } else {
            (theme.action_soft, theme.action_primary)
        }
    } else {
        (theme.surface_elevated, theme.outline_subtle)
    };
    (card_bg, card_border, dimmed)
}

#[cfg(test)]
mod tests {
    use super::super::{PolicyCardViewState, PolicyPinRole, RuleRetargetAction};
    use super::policy_card_visual_style;
    use crate::theme::Theme;

    #[test]
    fn pinned_rule_dims_unhovered_policy_candidates_until_hovered() {
        let theme = Theme::light();

        let current_target = policy_card_visual_style(
            &PolicyCardViewState {
                highlighted: true,
                has_focus: true,
                pin_role: PolicyPinRole::CurrentTarget,
            },
            false,
            theme,
        );
        assert_eq!(
            current_target,
            (theme.action_soft, theme.action_primary, false)
        );

        let unhovered_candidate = policy_card_visual_style(
            &PolicyCardViewState {
                highlighted: false,
                has_focus: true,
                pin_role: PolicyPinRole::SwitchCandidate {
                    action: RuleRetargetAction::LocalGroup(0),
                    hovered: false,
                },
            },
            false,
            theme,
        );
        assert_eq!(
            unhovered_candidate,
            (theme.surface_elevated, theme.outline_subtle, true)
        );

        let hovered_candidate = policy_card_visual_style(
            &PolicyCardViewState {
                highlighted: false,
                has_focus: true,
                pin_role: PolicyPinRole::SwitchCandidate {
                    action: RuleRetargetAction::LocalGroup(0),
                    hovered: true,
                },
            },
            false,
            theme,
        );
        assert_eq!(
            hovered_candidate,
            (theme.route_soft, theme.route_trace, false)
        );
    }
}
