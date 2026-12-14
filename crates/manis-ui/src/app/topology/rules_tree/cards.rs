use std::collections::BTreeSet;

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use gpui_component::{
    Disableable as _, Icon, IconName, Sizable as _, switch::Switch, tooltip::Tooltip,
};

use super::super::{
    LayoutRegistry, PortSide, RulesTreeFocus, card_port_tracker, port_dot, topology_card_shell,
    with_alpha,
};
use super::{
    ActiveExitSlot, DIRECT_TARGET, PolicyCardViewState, PolicyPinRole, PolicySlot, REJECT_TARGET,
    RuleCardEmphasis, RuleRetargetAction, RuleToggleAction, RuleTreeItem, RulesTreeViewCtx,
    graph::policy_card_visual_style,
};
use crate::{
    app::{
        ManisApp, RuleRowScope,
        configuration::{RuleGroupDrag, RuleGroupDragPlaceholder},
    },
    components::{StatusTone, compact_latency_badge, region_code_badge, status_badge},
    localization::copy,
    mihomo,
    theme::{MONO_FAMILY, Radius},
};

#[derive(Clone, Copy)]
pub(super) struct ManualGroupCardView<'a> {
    pub(super) index: usize,
    pub(super) order: &'a str,
    pub(super) group_position: (usize, usize),
    pub(super) children: &'a [RuleTreeItem],
    pub(super) expanded: bool,
    pub(super) pinned_rule_id: Option<&'a str>,
    pub(super) hl_rules: &'a BTreeSet<&'a str>,
    pub(super) has_focus: bool,
}

#[derive(Clone, Copy)]
struct ManualChildCardView<'a> {
    child_index: usize,
    item: &'a RuleTreeItem,
    highlighted: bool,
    is_pinned: bool,
    has_focus: bool,
}

impl ManisApp {
    #[expect(
        clippy::too_many_lines,
        reason = "Renders the visually distinct collapsible Manual Rules group container and its indented child cards"
    )]
    pub(super) fn rules_tree_manual_group_card(
        &self,
        view: ManualGroupCardView<'_>,
        registry: &LayoutRegistry,
        ctx: RulesTreeViewCtx,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ManualGroupCardView {
            index,
            order,
            group_position,
            children,
            expanded,
            pinned_rule_id,
            hl_rules,
            has_focus,
        } = view;
        let RulesTreeViewCtx { language, theme } = ctx;
        let group_id = mihomo::MANUAL_ROUTING_RULE_GROUP_ID;
        let group_name = language.localized(copy::common::MANUAL_RULES);
        let (pos, total) = group_position;
        if let Some(preview) = self.active_rule_group_drag_preview(cx)
            && preview.dragged_id == group_id
        {
            return Self::rule_group_drag_placeholder(
                RuleGroupDragPlaceholder {
                    group_id,
                    name: group_name,
                    position: pos,
                    slot_height: preview.slot_height,
                    compact: true,
                    port_tracker: None,
                },
                theme,
                cx,
            );
        }

        let enabled_count = children.iter().filter(|rule| rule.enabled).count();
        let selector = format!("tree-rule-{index}");
        let drag_enabled =
            total > 1 && !self.busy.routing_apply.is_busy() && !self.configuration_transfer.active;
        let drag_handle = (total > 1).then(|| {
            self.rule_group_compact_drag_handle(
                group_id,
                group_name,
                (pos, total),
                theme,
                language,
                cx,
            )
        });
        let subtitle = if expanded {
            copy::topology::manual_group_expanded_subtitle(language, children.len())
        } else {
            copy::topology::manual_group_collapsed_subtitle(language, children.len(), enabled_count)
        };
        let toggle_label = language.localized(if expanded {
            copy::common::COLLAPSE
        } else {
            copy::common::EXPAND
        });

        let drag = RuleGroupDrag::new(
            group_id,
            group_name,
            subtitle.clone(),
            None,
            pos,
            true,
            theme,
        );
        let has_drag_handle = drag_handle.is_some();

        let header = div()
            .id("tree-rule-manual-header")
            .debug_selector(|| "tree-rule-manual-toggle".to_owned())
            .px(px(10.0))
            .py(px(7.5))
            .cursor_pointer()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.topology.cancel_auto_scroll();
                let next_expanded = !this.topology.rules_manual_group_expanded;
                this.topology.rules_manual_group_expanded = next_expanded;
                this.topology.hovered_rules = None;
                // Clear any pin belonging to the opposite visibility mode.
                if let Some(RulesTreeFocus::Rule(id)) = this.topology.pinned_rules.as_ref() {
                    let is_manual_pin = id.starts_with("manual:");
                    if is_manual_pin != next_expanded {
                        this.topology.pinned_rules = None;
                    }
                }
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .min_w(px(30.0))
                            .px(px(5.0))
                            .py(px(1.5))
                            .rounded(Radius::Badge.px())
                            .bg(theme.action_soft)
                            .border_1()
                            .border_color(with_alpha(theme.action_primary, 0.35))
                            .font_family(MONO_FAMILY)
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.action_primary)
                            .text_center()
                            .child(order.to_owned()),
                    )
                    .when_some(drag_handle, ParentElement::child)
                    .child({
                        let manual_targets: Vec<String> = children
                            .iter()
                            .filter(|child| child.enabled)
                            .map(|child| child.target_policy.clone())
                            .collect();
                        let has_testable = manual_targets.iter().any(|target| {
                            !target.eq_ignore_ascii_case(DIRECT_TARGET)
                                && !target.eq_ignore_ascii_case(REJECT_TARGET)
                        });
                        let manual_label = group_name.to_owned();
                        let dblclick_hint =
                            language.localized(copy::topology::DOUBLE_CLICK_TEST_TARGET_NODES);
                        div()
                            .id(format!("tree-rule-manual-group-title-{index}"))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .when(has_testable, |el| {
                                el.tooltip(move |window, cx| {
                                    Tooltip::new(dblclick_hint).build(window, cx)
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                        if event.click_count >= 2 {
                                            cx.stop_propagation();
                                            this.benchmark_tree_targets(
                                                &manual_targets,
                                                &manual_label,
                                                cx,
                                            );
                                        }
                                    }),
                                )
                            })
                            .child(group_name)
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded_full()
                            .bg(if expanded {
                                theme.action_primary
                            } else {
                                theme.surface_elevated
                            })
                            .border_1()
                            .border_color(if expanded {
                                theme.action_primary
                            } else {
                                theme.outline_strong
                            })
                            .flex()
                            .items_center()
                            .gap(px(3.0))
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if expanded {
                                theme.action_on_primary
                            } else {
                                theme.text_secondary
                            })
                            .child(toggle_label)
                            .child(
                                Icon::new(if expanded {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .size(px(11.0))
                                .text_color(if expanded {
                                    theme.action_on_primary
                                } else {
                                    theme.text_secondary
                                }),
                            ),
                    ),
            )
            .child(
                div()
                    .pl(if has_drag_handle { px(64.0) } else { px(36.0) })
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .flex_wrap()
                    .child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(theme.action_soft)
                            .text_size(px(10.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.action_primary)
                            .child(language.localized(copy::topology::PER_RULE_TARGETS)),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.text_tertiary)
                            .child(subtitle),
                    ),
            );
        let header =
            Self::rule_group_drag_surface(header.into_any_element(), drag, drag_enabled, cx);

        let mut container = div()
            .id(format!("tree-rule-manual-group-{index}"))
            .debug_selector(move || selector)
            .relative()
            .rounded(px(11.0))
            .bg(if expanded {
                theme.surface_low
            } else {
                theme.surface_chrome
            })
            .border_1()
            .border_color(if expanded {
                with_alpha(theme.action_primary, 0.55)
            } else {
                theme.outline_strong
            })
            .border_l_4()
            .when(!expanded && has_focus, |el| el.opacity(0.45))
            .flex()
            .flex_col()
            .child(header);

        if expanded {
            let child_cards = children
                .iter()
                .enumerate()
                .map(|(child_idx, item)| {
                    self.rules_tree_manual_child_card(
                        ManualChildCardView {
                            child_index: child_idx,
                            item,
                            highlighted: hl_rules.contains(item.id.as_str()),
                            is_pinned: pinned_rule_id == Some(item.id.as_str()),
                            has_focus,
                        },
                        registry.clone(),
                        ctx,
                        cx,
                    )
                })
                .collect::<Vec<_>>();
            container = container.child(
                div()
                    .mx(px(8.0))
                    .mb(px(8.0))
                    .pl(px(10.0))
                    .pt(px(4.0))
                    .border_l_2()
                    .border_color(with_alpha(theme.action_primary, 0.42))
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .children(child_cards),
            );
        }

        self.rule_group_drop_target(div().w_full().child(container), group_id, cx)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "Indented compact sub-card for each individual manual rule inside the expanded Manual Rules group"
    )]
    fn rules_tree_manual_child_card(
        &self,
        view: ManualChildCardView<'_>,
        registry: LayoutRegistry,
        ctx: RulesTreeViewCtx,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ManualChildCardView {
            child_index,
            item,
            highlighted,
            is_pinned,
            has_focus,
        } = view;
        let RulesTreeViewCtx { language, theme } = ctx;
        let dimmed = has_focus && !highlighted;
        let card_bg = if highlighted {
            theme.route_soft
        } else {
            theme.surface_elevated
        };
        let card_border = if is_pinned || highlighted {
            theme.route_trace
        } else {
            theme.outline_subtle
        };
        let hover_id = item.id.clone();
        let click_id = item.id.clone();
        let selector = format!("tree-manual-rule-{child_index}");

        let switch_el: Option<AnyElement> = match &item.toggle {
            Some(RuleToggleAction::ManualRule(rule_index)) => {
                let idx = *rule_index;
                let enabled = item.enabled;
                let interactive =
                    !self.busy.routing_apply.is_busy() && !self.configuration_transfer.active;
                Some(
                    Switch::new(format!("tree-manual-rule-switch-{child_index}"))
                        .checked(enabled)
                        .disabled(!interactive)
                        .small()
                        .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                            cx.stop_propagation();
                            this.set_rule_enabled(RuleRowScope::Manual, idx, *checked, cx);
                        }))
                        .into_any_element(),
                )
            }
            _ => None,
        };

        div()
            .id(format!("tree-manual-rule-card-{child_index}"))
            .debug_selector(move || selector)
            .relative()
            .px(px(9.0))
            .py(px(5.5))
            .rounded(px(8.0))
            .bg(card_bg)
            .border_1()
            .border_color(card_border)
            .when(dimmed, |el| el.opacity(0.28))
            .when(!item.enabled && !dimmed, |el| el.opacity(0.55))
            .cursor_pointer()
            .flex()
            .flex_col()
            .gap(px(2.5))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if this
                    .topology
                    .update_hovered_rules(RulesTreeFocus::Rule(hover_id.clone()), *hovered)
                {
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if matches!(
                    this.topology.pinned_rules.as_ref(),
                    Some(RulesTreeFocus::Rule(current)) if current == &click_id
                ) {
                    this.topology.pinned_rules = None;
                    this.topology.cancel_auto_scroll();
                } else {
                    let focus = RulesTreeFocus::Rule(click_id.clone());
                    this.topology.pinned_rules = Some(focus.clone());
                    this.start_rules_tree_auto_scroll(&focus, cx);
                }
                cx.notify();
            }))
            .child(card_port_tracker(
                registry,
                format!("r:{}", item.id),
                "col:rules".to_owned(),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .px(px(4.5))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(theme.surface_low)
                            .font_family(MONO_FAMILY)
                            .text_size(px(10.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_tertiary)
                            .child(item.order.clone()),
                    )
                    .child({
                        let benchmark_target = item.target_policy.clone();
                        let is_testable = !benchmark_target.eq_ignore_ascii_case(DIRECT_TARGET)
                            && !benchmark_target.eq_ignore_ascii_case(REJECT_TARGET);
                        let dblclick_hint =
                            language.localized(copy::topology::DOUBLE_CLICK_TEST_TARGET_LATENCY);
                        div()
                            .id(format!("tree-manual-child-title-{child_index}"))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .font_family(MONO_FAMILY)
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_primary)
                            .when(is_testable, |el| {
                                el.tooltip(move |window, cx| {
                                    Tooltip::new(dblclick_hint).build(window, cx)
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                        if event.click_count >= 2 {
                                            cx.stop_propagation();
                                            this.benchmark_tree_policy_or_target(
                                                &benchmark_target,
                                                cx,
                                            );
                                        }
                                    }),
                                )
                            })
                            .child(item.title.clone())
                    })
                    .when(is_pinned, |row| {
                        row.child(
                            div()
                                .flex_shrink_0()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(Radius::Badge.px())
                                .bg(theme.route_trace)
                                .text_size(px(9.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.action_on_primary)
                                .child(language.localized(copy::topology::PINNED)),
                        )
                    })
                    .when_some(switch_el, ParentElement::child),
            )
            .child(
                div()
                    .pl(px(26.0))
                    .text_size(px(10.5))
                    .text_color(theme.text_tertiary)
                    .child(item.subtitle.clone()),
            )
            .child(port_dot(
                PortSide::Right,
                if highlighted {
                    theme.route_trace
                } else {
                    theme.surface_elevated
                },
                if highlighted {
                    theme.route_trace
                } else {
                    theme.outline_strong
                },
                highlighted,
            ))
            .into_any_element()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "Single GPUI rule card builder with drag-and-drop handle, toggle switch, sample chips, and port dot"
    )]
    pub(super) fn rules_tree_rule_card(
        &self,
        index: usize,
        item: &RuleTreeItem,
        emphasis: RuleCardEmphasis,
        registry: LayoutRegistry,
        ctx: RulesTreeViewCtx,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let RulesTreeViewCtx { language, theme } = ctx;
        if let Some((group_id, (pos, _))) = item.group_order_id.as_deref().zip(item.group_position)
            && let Some(preview) = self.active_rule_group_drag_preview(cx)
            && preview.dragged_id == group_id
        {
            return Self::rule_group_drag_placeholder(
                RuleGroupDragPlaceholder {
                    group_id,
                    name: &item.title,
                    position: pos,
                    slot_height: preview.slot_height,
                    compact: true,
                    port_tracker: Some(
                        card_port_tracker(
                            registry,
                            format!("r:{}", item.id),
                            "col:rules".to_owned(),
                        )
                        .into_any_element(),
                    ),
                },
                theme,
                cx,
            );
        }

        let suppressed_by_manual = emphasis == RuleCardEmphasis::SuppressedByManual;
        let is_pinned = emphasis == RuleCardEmphasis::Pinned;
        let highlighted = matches!(
            emphasis,
            RuleCardEmphasis::Pinned | RuleCardEmphasis::Highlighted
        );
        let dimmed = matches!(
            emphasis,
            RuleCardEmphasis::SuppressedByManual | RuleCardEmphasis::Dimmed
        );
        let card_bg = if !suppressed_by_manual && highlighted {
            theme.route_soft
        } else {
            theme.surface_elevated
        };
        let card_border = if !suppressed_by_manual && (is_pinned || highlighted) {
            theme.route_trace
        } else {
            theme.outline_subtle
        };
        let hover_id = item.id.clone();
        let click_id = item.id.clone();
        let selector = format!("tree-rule-{index}");

        let reorder_meta = item.group_order_id.as_deref().zip(item.group_position);
        let drag_handle =
            reorder_meta
                .filter(|(_, (_, total))| *total > 1)
                .map(|(group_id, (pos, total))| {
                    self.rule_group_compact_drag_handle(
                        group_id,
                        &item.title,
                        (pos, total),
                        theme,
                        language,
                        cx,
                    )
                });
        let has_drag_handle = drag_handle.is_some();

        let switch_el: Option<AnyElement> = match &item.toggle {
            Some(RuleToggleAction::Remote(source_id)) => {
                let id = source_id.clone();
                let enabled = item.enabled;
                let interactive = !self.source_refresh_busy();
                Some(
                    Switch::new(format!("tree-rule-remote-switch-{index}"))
                        .checked(enabled)
                        .disabled(!interactive)
                        .small()
                        .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                            cx.stop_propagation();
                            this.set_qx_rule_source_enabled(id.clone(), *checked, cx);
                        }))
                        .into_any_element(),
                )
            }
            Some(RuleToggleAction::Local(group_index)) => {
                let idx = *group_index;
                let enabled = item.enabled;
                let interactive =
                    !self.busy.routing_apply.is_busy() && !self.configuration_transfer.active;
                Some(
                    Switch::new(format!("tree-rule-local-switch-{index}"))
                        .checked(enabled)
                        .disabled(!interactive)
                        .small()
                        .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                            cx.stop_propagation();
                            this.set_local_rule_group_enabled(idx, *checked, cx);
                        }))
                        .into_any_element(),
                )
            }
            None if item.id == "final" => Some(self.final_fallback_target_select(
                "tree-rule-fallback-target",
                true,
                language,
                theme,
                cx,
            )),
            Some(RuleToggleAction::ManualRule(_)) | None => None,
        };

        let card = div()
            .id(format!("tree-rule-card-{index}"))
            .debug_selector(move || selector)
            .relative()
            .px(px(10.0))
            .py(px(6.5))
            .rounded(px(10.0))
            .bg(card_bg)
            .border_1()
            .border_color(card_border)
            .when(dimmed, |el| {
                el.opacity(if suppressed_by_manual { 0.44 } else { 0.28 })
            })
            .when(!item.enabled && !dimmed, |el| el.opacity(0.58))
            .cursor_pointer()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if this.topology.rules_manual_group_expanded || cx.has_active_drag() {
                    return;
                }
                if this
                    .topology
                    .update_hovered_rules(RulesTreeFocus::Rule(hover_id.clone()), *hovered)
                {
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                // Clicking another top-level rule group while Manual Rules is expanded
                // collapses Manual Rules so this group's wire becomes active immediately.
                if this.topology.rules_manual_group_expanded {
                    this.topology.rules_manual_group_expanded = false;
                    let focus = RulesTreeFocus::Rule(click_id.clone());
                    this.topology.pinned_rules = Some(focus.clone());
                    this.start_rules_tree_auto_scroll(&focus, cx);
                    cx.notify();
                    return;
                }
                if matches!(
                    this.topology.pinned_rules.as_ref(),
                    Some(RulesTreeFocus::Rule(current)) if current == &click_id
                ) {
                    this.topology.pinned_rules = None;
                    this.topology.cancel_auto_scroll();
                } else {
                    let focus = RulesTreeFocus::Rule(click_id.clone());
                    this.topology.pinned_rules = Some(focus.clone());
                    this.start_rules_tree_auto_scroll(&focus, cx);
                }
                cx.notify();
            }))
            .child(card_port_tracker(
                registry,
                format!("r:{}", item.id),
                "col:rules".to_owned(),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .min_w(px(30.0))
                            .px(px(5.0))
                            .py(px(1.5))
                            .rounded(Radius::Badge.px())
                            .bg(theme.surface_low)
                            .border_1()
                            .border_color(theme.outline_subtle)
                            .font_family(MONO_FAMILY)
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_tertiary)
                            .text_center()
                            .child(item.order.clone()),
                    )
                    .when_some(drag_handle, ParentElement::child)
                    .child({
                        let benchmark_target = item.target_policy.clone();
                        let is_testable = !benchmark_target.eq_ignore_ascii_case(DIRECT_TARGET)
                            && !benchmark_target.eq_ignore_ascii_case(REJECT_TARGET);
                        let dblclick_hint =
                            language.localized(copy::topology::DOUBLE_CLICK_TEST_TARGET_LATENCY);
                        div()
                            .id(format!("tree-rule-title-{index}"))
                            .debug_selector(move || format!("tree-rule-title-{index}"))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .when(is_testable, |el| {
                                el.tooltip(move |window, cx| {
                                    Tooltip::new(dblclick_hint).build(window, cx)
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                        if event.click_count >= 2 {
                                            cx.stop_propagation();
                                            this.benchmark_tree_policy_or_target(
                                                &benchmark_target,
                                                cx,
                                            );
                                        }
                                    }),
                                )
                            })
                            .child(item.title.clone())
                    })
                    .when(is_pinned && !suppressed_by_manual, |row| {
                        row.child(
                            div()
                                .flex_shrink_0()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(Radius::Badge.px())
                                .bg(theme.route_trace)
                                .text_size(px(9.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.action_on_primary)
                                .child(language.localized(copy::topology::PINNED)),
                        )
                    })
                    .when_some(switch_el, |row, control| {
                        row.child(
                            div()
                                .flex_shrink_0()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .child(control),
                        )
                    }),
            )
            .child(
                div()
                    .pl(if has_drag_handle { px(64.0) } else { px(36.0) })
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .flex_wrap()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.text_tertiary)
                            .child(item.subtitle.clone()),
                    )
                    .children(item.samples.iter().map(|sample| {
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(5.0))
                            .bg(theme.surface_low)
                            .border_1()
                            .border_color(theme.outline_subtle)
                            .font_family(MONO_FAMILY)
                            .text_size(px(10.0))
                            .text_color(theme.text_secondary)
                            .max_w(px(130.0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(sample.clone())
                    })),
            )
            .when(!suppressed_by_manual, |card| {
                card.child(port_dot(
                    PortSide::Right,
                    if highlighted {
                        theme.route_trace
                    } else {
                        theme.surface_elevated
                    },
                    if highlighted {
                        theme.route_trace
                    } else {
                        theme.outline_strong
                    },
                    highlighted,
                ))
            });

        if let Some((group_id, (pos, total))) = reorder_meta {
            let drag_enabled = total > 1
                && !self.busy.routing_apply.is_busy()
                && !self.configuration_transfer.active;
            let drag = RuleGroupDrag::new(
                group_id,
                &item.title,
                item.subtitle.clone(),
                Some(item.target_policy.clone()),
                pos,
                true,
                theme,
            );
            let drag_surface =
                Self::rule_group_drag_surface(card.into_any_element(), drag, drag_enabled, cx);
            self.rule_group_drop_target(div().w_full().child(drag_surface), group_id, cx)
        } else {
            card.into_any_element()
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "Single GPUI policy slot card builder with dual anchor ports and pin-to-retarget support"
    )]
    pub(super) fn rules_tree_policy_card(
        index: usize,
        slot: &PolicySlot,
        state: PolicyCardViewState,
        global_label: &str,
        registry: LayoutRegistry,
        ctx: RulesTreeViewCtx,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let RulesTreeViewCtx { language, theme } = ctx;
        let neutral_builtin = slot.is_direct || slot.is_reject;
        let (card_bg, card_border, dimmed) =
            policy_card_visual_style(&state, neutral_builtin, theme);
        let PolicyCardViewState {
            highlighted,
            pin_role,
            ..
        } = state;
        let is_current_pinned_target = matches!(pin_role, PolicyPinRole::CurrentTarget);
        let (switch_action, is_hovered_switch) = match pin_role {
            PolicyPinRole::SwitchCandidate { action, hovered } => (Some(action), hovered),
            PolicyPinRole::None | PolicyPinRole::CurrentTarget => (None, false),
        };
        let hover_name = slot.name.clone();
        let click_name = slot.name.clone();
        let global_label_owned = global_label.to_owned();
        let selector = format!("tree-rule-policy-{index}");

        let exit_display = if slot.is_direct {
            language
                .localized(copy::topology::DIRECT_EXIT_DESCRIPTION)
                .to_owned()
        } else if slot.is_reject {
            language
                .localized(copy::topology::REJECT_EXIT_DESCRIPTION)
                .to_owned()
        } else {
            let exit = Self::policy_candidate_display_name(&slot.exit_name);
            copy::topology::active_exit_label(language, exit)
        };

        let latency_color = theme.latency_color(slot.latency_ms);
        let latency_label = if slot.is_direct {
            "0ms".to_owned()
        } else {
            slot.latency_ms
                .map_or_else(|| "—".to_owned(), |ms| format!("{ms}ms"))
        };

        let right_badge: AnyElement = if is_current_pinned_target {
            status_badge(
                language.localized(copy::topology::BADGE_CURRENT_TARGET),
                StatusTone::Success,
                theme,
            )
            .into_any_element()
        } else if is_hovered_switch {
            status_badge(
                language.localized(copy::topology::BADGE_SWITCH),
                StatusTone::Route,
                theme,
            )
            .into_any_element()
        } else {
            status_badge(slot.strategy.clone(), StatusTone::Neutral, theme).into_any_element()
        };

        topology_card_shell(
            format!("tree-rule-policy-card-{index}"),
            selector,
            card_bg,
            card_border,
            dimmed,
        )
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if this
                .topology
                .update_hovered_rules(RulesTreeFocus::Policy(hover_name.clone()), *hovered)
            {
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            if let Some(action) = switch_action.clone() {
                this.topology.cancel_auto_scroll();
                match action {
                    RuleRetargetAction::ManualRule(rule_index) => {
                        this.update_manual_rule_target(rule_index, &click_name, cx);
                    }
                    RuleRetargetAction::RemoteSource(source_id) => {
                        this.update_qx_rule_source_target(source_id, click_name.clone(), cx);
                    }
                    RuleRetargetAction::LocalGroup(group_index) => {
                        this.update_local_rule_group_target(group_index, &click_name, cx);
                    }
                    RuleRetargetAction::FinalFallback => {
                        let target =
                            (click_name != global_label_owned).then_some(click_name.as_str());
                        this.set_final_fallback_target(target, cx);
                    }
                }
                cx.notify();
                return;
            }
            if matches!(
                this.topology.pinned_rules.as_ref(),
                Some(RulesTreeFocus::Policy(current)) if current == &click_name
            ) {
                this.topology.pinned_rules = None;
                this.topology.cancel_auto_scroll();
            } else {
                let focus = RulesTreeFocus::Policy(click_name.clone());
                this.topology.pinned_rules = Some(focus.clone());
                this.start_rules_tree_auto_scroll(&focus, cx);
            }
            cx.notify();
        }))
        .child(card_port_tracker(
            registry,
            format!("rp:{}", slot.name),
            "col:policies".to_owned(),
        ))
        .child(port_dot(
            PortSide::Left,
            if highlighted || is_hovered_switch {
                theme.route_trace
            } else {
                theme.surface_elevated
            },
            if highlighted || is_hovered_switch {
                theme.route_trace
            } else {
                theme.outline_strong
            },
            highlighted || is_hovered_switch,
        ))
        .child({
            let benchmark_policy_name = slot.name.clone();
            let is_testable = !slot.is_direct && !slot.is_reject;
            let dblclick_hint = language.localized(copy::topology::DOUBLE_CLICK_TEST_LATENCY);
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .id(format!("tree-rule-policy-title-{index}"))
                        .debug_selector(move || format!("tree-rule-policy-title-{index}"))
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .when(is_testable, |el| {
                            el.tooltip(move |window, cx| {
                                Tooltip::new(dblclick_hint).build(window, cx)
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    if event.click_count >= 2 {
                                        cx.stop_propagation();
                                        this.benchmark_tree_policy_or_target(
                                            &benchmark_policy_name,
                                            cx,
                                        );
                                    }
                                }),
                            )
                        })
                        .child(slot.name.clone()),
                )
                .child(right_badge)
        })
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(11.0))
                        .text_color(theme.text_tertiary)
                        .child(exit_display),
                )
                .child(if slot.is_direct || slot.is_reject {
                    div()
                        .flex_shrink_0()
                        .font_family(MONO_FAMILY)
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_tertiary)
                        .child(latency_label)
                        .into_any_element()
                } else if slot.is_testing {
                    Self::benchmark_latency_spinner(
                        format!("tree-rule-policy-spinner-{index}"),
                        theme,
                    )
                    .into_any_element()
                } else {
                    compact_latency_badge(
                        format!("tree-rule-policy-latency-{index}"),
                        slot.latency_ms,
                        slot.latency_measured_at,
                        latency_label,
                        latency_color,
                        px(11.0),
                        language,
                    )
                    .into_any_element()
                }),
        )
        .child(port_dot(
            PortSide::Right,
            if highlighted || is_hovered_switch {
                if neutral_builtin {
                    theme.text_primary
                } else {
                    theme.status_success
                }
            } else {
                theme.surface_elevated
            },
            if highlighted || is_hovered_switch {
                if neutral_builtin {
                    theme.text_primary
                } else {
                    theme.status_success
                }
            } else {
                theme.outline_strong
            },
            highlighted || is_hovered_switch,
        ))
        .into_any_element()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "Single GPUI active exit card builder with region badge and latency"
    )]
    pub(super) fn rules_tree_exit_card(
        index: usize,
        exit: &ActiveExitSlot,
        highlighted: bool,
        has_focus: bool,
        registry: LayoutRegistry,
        ctx: RulesTreeViewCtx,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let RulesTreeViewCtx { language, theme } = ctx;
        let dimmed = has_focus && !highlighted;
        let neutral_builtin = exit.is_direct || exit.is_reject;
        let (card_bg, card_border) = if highlighted {
            if neutral_builtin {
                (theme.surface_high, theme.outline_strong)
            } else {
                (theme.status_success_soft, theme.status_success)
            }
        } else {
            (theme.surface_elevated, theme.outline_subtle)
        };
        let hover_name = exit.name.clone();
        let click_name = exit.name.clone();
        let selector = format!("tree-rule-exit-{index}");

        let title = if exit.is_direct {
            language
                .localized(copy::topology::DIRECT_EXIT_TITLE)
                .to_owned()
        } else if exit.is_reject {
            language
                .localized(copy::topology::REJECT_EXIT_TITLE)
                .to_owned()
        } else {
            Self::policy_candidate_display_name(&exit.name).to_owned()
        };

        let latency_color = theme.latency_color(exit.latency_ms);
        let right_pill: AnyElement = if exit.is_direct || exit.is_reject {
            status_badge(exit.protocol.clone(), StatusTone::Neutral, theme).into_any_element()
        } else if exit.is_testing {
            Self::benchmark_latency_spinner(format!("tree-rule-exit-spinner-{index}"), theme)
                .into_any_element()
        } else {
            compact_latency_badge(
                format!("tree-rule-exit-latency-{index}"),
                exit.latency_ms,
                exit.latency_measured_at,
                exit.latency_ms
                    .map_or_else(|| "—".to_owned(), |ms| format!("{ms}ms")),
                latency_color,
                px(11.0),
                language,
            )
            .into_any_element()
        };
        let benchmark_exit_name = exit.name.clone();
        let exit_is_testable = !exit.is_direct && !exit.is_reject;
        let exit_ip_label = if exit.is_direct || exit.is_reject {
            None
        } else {
            Some(
                exit.exit_ip
                    .as_deref()
                    .map_or_else(|| "IP —".to_owned(), |ip| format!("IP {ip}")),
            )
        };
        let exit_dblclick_hint =
            language.localized(copy::topology::DOUBLE_CLICK_TEST_LATENCY_AND_IP);

        topology_card_shell(
            format!("tree-rule-exit-card-{index}"),
            selector,
            card_bg,
            card_border,
            dimmed,
        )
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if this
                .topology
                .update_hovered_rules(RulesTreeFocus::Exit(hover_name.clone()), *hovered)
            {
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            if matches!(
                this.topology.pinned_rules.as_ref(),
                Some(RulesTreeFocus::Exit(current)) if current == &click_name
            ) {
                this.topology.pinned_rules = None;
                this.topology.cancel_auto_scroll();
            } else {
                let focus = RulesTreeFocus::Exit(click_name.clone());
                this.topology.pinned_rules = Some(focus.clone());
                this.start_rules_tree_auto_scroll(&focus, cx);
            }
            cx.notify();
        }))
        .child(card_port_tracker(
            registry,
            format!("re:{}", exit.name),
            "col:exits".to_owned(),
        ))
        .child(port_dot(
            PortSide::Left,
            if highlighted {
                if neutral_builtin {
                    theme.text_primary
                } else {
                    theme.status_success
                }
            } else {
                theme.surface_elevated
            },
            if highlighted {
                if neutral_builtin {
                    theme.text_primary
                } else {
                    theme.status_success
                }
            } else {
                theme.outline_strong
            },
            highlighted,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .flex_1()
                        .min_w_0()
                        .child(region_code_badge(exit.region.clone(), theme))
                        .child(
                            div()
                                .id(format!("tree-rule-exit-title-{index}"))
                                .debug_selector(move || format!("tree-rule-exit-title-{index}"))
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .when(exit_is_testable, |el| {
                                    el.tooltip(move |window, cx| {
                                        Tooltip::new(exit_dblclick_hint).build(window, cx)
                                    })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                            if event.click_count >= 2 {
                                                cx.stop_propagation();
                                                this.start_single_node_benchmark(
                                                    &benchmark_exit_name,
                                                    cx,
                                                );
                                            }
                                        }),
                                    )
                                })
                                .child(title),
                        ),
                )
                .child(right_pill),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(11.0))
                .text_color(theme.text_tertiary)
                .child(div().font_family(MONO_FAMILY).child(exit.protocol.clone()))
                .child(copy::topology::serves_groups_count(
                    language,
                    exit.serving_count,
                )),
        )
        .when_some(exit_ip_label, |card, ip_text| {
            card.child(
                div()
                    .w_full()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .font_family(MONO_FAMILY)
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .text_color(if exit.exit_ip.is_some() {
                        theme.text_secondary
                    } else {
                        theme.text_tertiary
                    })
                    .child(ip_text),
            )
        })
        .into_any_element()
    }
}
