use std::collections::BTreeSet;

use gpui::{
    AnyElement, Context, Div, InteractiveElement, IntoElement, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, div, px,
};
use manis_core::WindowSizeClass;

use super::{
    LayoutRegistry, RulesTreeFocus, ScrollableTreeColumn, build_column_auto_scroll_track, col_tag,
    new_layout_registry, paint_edges_canvas, scrollable_tree_column,
};
use crate::{
    app::ManisApp,
    components::{card_surface, empty_state},
    localization::{Language, copy},
    theme::{Space, Theme},
};

mod cards;
mod data;
mod graph;
mod inspector;

use cards::ManualGroupCardView;
use graph::{build_rules_tree_edges, compute_rules_tree_highlights};
use inspector::RulesTreeInspectorView;

pub(super) const DIRECT_TARGET: &str = "DIRECT";
pub(super) const REJECT_TARGET: &str = "REJECT";

#[derive(Clone, Copy)]
pub(super) struct RulesTreeViewCtx {
    pub(super) language: Language,
    pub(super) theme: Theme,
}

pub(super) enum RuleToggleAction {
    ManualRule(usize),
    Remote(String),
    Local(usize),
}

#[derive(Clone)]
pub(super) enum RuleRetargetAction {
    ManualRule(usize),
    RemoteSource(String),
    LocalGroup(usize),
    FinalFallback,
}

impl RuleRetargetAction {
    pub(super) fn accepts_policy(
        &self,
        policy_name: &str,
        global_label: &str,
        managed_policy_names: &BTreeSet<String>,
    ) -> bool {
        match self {
            Self::ManualRule(_) | Self::LocalGroup(_) => {
                policy_name == DIRECT_TARGET
                    || policy_name == REJECT_TARGET
                    || managed_policy_names.contains(policy_name)
            }
            Self::RemoteSource(_) => {
                policy_name == DIRECT_TARGET || managed_policy_names.contains(policy_name)
            }
            Self::FinalFallback => {
                policy_name == global_label
                    || policy_name == DIRECT_TARGET
                    || policy_name == REJECT_TARGET
                    || managed_policy_names.contains(policy_name)
            }
        }
    }
}

pub(super) struct RuleTreeItem {
    pub(super) id: String,
    pub(super) order: String,
    pub(super) title: String,
    pub(super) subtitle: String,
    pub(super) samples: Vec<String>,
    pub(super) target_policy: String,
    pub(super) enabled: bool,
    pub(super) is_manual_child: bool,
    pub(super) group_order_id: Option<String>,
    pub(super) group_position: Option<(usize, usize)>,
    pub(super) toggle: Option<RuleToggleAction>,
    pub(super) retarget: Option<RuleRetargetAction>,
}

pub(super) enum RuleColumnEntry {
    ManualGroup {
        order: String,
        group_position: (usize, usize),
        children: Vec<RuleTreeItem>,
    },
    Single(RuleTreeItem),
}

pub(super) struct PolicySlot {
    pub(super) name: String,
    pub(super) strategy: String,
    pub(super) exit_name: String,
    pub(super) latency_ms: Option<u64>,
    pub(super) latency_measured_at: Option<u64>,
    pub(super) is_testing: bool,
    pub(super) is_direct: bool,
    pub(super) is_reject: bool,
}

pub(super) struct ActiveExitSlot {
    pub(super) name: String,
    pub(super) region: String,
    pub(super) protocol: String,
    pub(super) latency_ms: Option<u64>,
    pub(super) latency_measured_at: Option<u64>,
    pub(super) exit_ip: Option<String>,
    pub(super) is_testing: bool,
    pub(super) serving_count: usize,
    pub(super) is_direct: bool,
    pub(super) is_reject: bool,
}

pub(super) struct RulesTreeData {
    pub(super) entries: Vec<RuleColumnEntry>,
    pub(super) policy_slots: Vec<PolicySlot>,
    pub(super) exit_slots: Vec<ActiveExitSlot>,
    pub(super) managed_policy_names: BTreeSet<String>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum RuleCardEmphasis {
    SuppressedByManual,
    Pinned,
    Highlighted,
    Dimmed,
    Normal,
}

pub(super) enum PolicyPinRole {
    None,
    CurrentTarget,
    SwitchCandidate {
        action: RuleRetargetAction,
        hovered: bool,
    },
}

pub(super) struct PolicyCardViewState {
    pub(super) highlighted: bool,
    pub(super) has_focus: bool,
    pub(super) pin_role: PolicyPinRole,
}

pub(super) fn active_rules_in_mode(
    entries: &[RuleColumnEntry],
    manual_expanded: bool,
) -> Vec<&RuleTreeItem> {
    let mut items = Vec::new();
    for entry in entries {
        match entry {
            RuleColumnEntry::ManualGroup { children, .. } if manual_expanded => {
                items.extend(children.iter());
            }
            RuleColumnEntry::Single(item) if !manual_expanded => {
                items.push(item);
            }
            RuleColumnEntry::ManualGroup { .. } | RuleColumnEntry::Single(_) => {}
        }
    }
    items
}

struct RulesTreeColumnBuild<'a> {
    data: &'a RulesTreeData,
    manual_expanded: bool,
    pinned_rule_id: Option<&'a str>,
    pinned_rule: Option<&'a RuleTreeItem>,
    hovered_policy_name: Option<&'a str>,
    global_label: &'a str,
    preview_exit_name: Option<&'a str>,
    hl_rules: &'a BTreeSet<&'a str>,
    hl_policies: &'a BTreeSet<&'a str>,
    hl_exits: &'a BTreeSet<&'a str>,
    has_focus: bool,
}

impl ManisApp {
    /// Three-column routing flow workspace: `Rules -> Policy Group -> Active Exit Node`.
    pub(in crate::app) fn rules_tree_workspace(
        &self,
        theme: Theme,
        size_class: WindowSizeClass,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let compact = size_class == WindowSizeClass::Compact;
        let language = self.language();
        let ctx = RulesTreeViewCtx { language, theme };
        let manual_expanded =
            self.topology.rules_manual_group_expanded && self.has_regular_manual_rules();
        let pinned_rule_id = match self.topology.pinned_rules.as_ref() {
            Some(RulesTreeFocus::Rule(id)) => Some(id.as_str()),
            _ => None,
        };
        let hovered_policy_name = match self.topology.hovered_rules.as_ref() {
            Some(RulesTreeFocus::Policy(name)) => Some(name.as_str()),
            _ => None,
        };
        self.topology.rule_group_row_bounds.borrow_mut().clear();
        let preview_order = self
            .active_rule_group_drag_preview(cx)
            .map(|preview| preview.order.as_slice());
        let data =
            self.collect_rules_tree_data(language, pinned_rule_id, manual_expanded, preview_order);
        let active_rules = active_rules_in_mode(&data.entries, manual_expanded);
        let pinned_rule =
            pinned_rule_id.and_then(|id| active_rules.iter().copied().find(|item| item.id == id));

        let focus = self.topology.active_rules_focus().cloned();
        let inspector = Self::rules_tree_inspector(
            RulesTreeInspectorView {
                rule_items: &active_rules,
                policy_slots: &data.policy_slots,
                exit_slots: &data.exit_slots,
                focus: focus.as_ref(),
                pinned_rule,
                manual_expanded,
            },
            ctx,
            cx,
        );

        if data.entries.is_empty() {
            return rules_tree_empty_shell(inspector, compact, ctx);
        }

        let global_label = language.localized(copy::configuration::GLOBAL_EXIT);
        let preview_switch_target = pinned_rule.and_then(|rule| {
            let candidate = hovered_policy_name?;
            if candidate == rule.target_policy {
                return None;
            }
            let action = rule.retarget.as_ref()?;
            action
                .accepts_policy(candidate, global_label, &data.managed_policy_names)
                .then_some((rule.id.as_str(), candidate))
        });

        let registry = new_layout_registry();
        self.topology.replace_rules_layout(registry.clone());
        let edges = build_rules_tree_edges(
            &active_rules,
            &data.policy_slots,
            focus.as_ref(),
            preview_switch_target,
            manual_expanded,
            theme,
        );

        let (hl_rules, hl_policies, hl_exits) =
            compute_rules_tree_highlights(&active_rules, &data.policy_slots, focus.as_ref());
        let preview_exit_name = preview_switch_target.and_then(|(_, candidate)| {
            data.policy_slots
                .iter()
                .find(|slot| slot.name == candidate)
                .map(|slot| slot.exit_name.as_str())
        });
        let column_build = RulesTreeColumnBuild {
            data: &data,
            manual_expanded,
            pinned_rule_id,
            pinned_rule,
            hovered_policy_name,
            global_label,
            preview_exit_name,
            hl_rules: &hl_rules,
            hl_policies: &hl_policies,
            hl_exits: &hl_exits,
            has_focus: focus.is_some(),
        };

        let col1_cards = self.build_rules_column_cards(&column_build, &registry, ctx, cx);
        let col2_cards = Self::build_policies_column_cards(&column_build, &registry, ctx, cx);
        let col3_cards = Self::build_exits_column_cards(&column_build, &registry, ctx, cx);

        let canvas_card = self.build_rules_flow_canvas(
            &data,
            (col1_cards, col2_cards, col3_cards),
            (edges, registry),
            compact,
            ctx,
            cx,
        );

        rules_tree_workspace_shell(inspector, canvas_card, compact)
    }

    fn build_rules_flow_canvas(
        &self,
        data: &RulesTreeData,
        (col1_cards, col2_cards, col3_cards): (Vec<AnyElement>, Vec<AnyElement>, Vec<AnyElement>),
        (edges, registry): (Vec<super::BezierEdge>, LayoutRegistry),
        compact: bool,
        ctx: RulesTreeViewCtx,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let RulesTreeViewCtx { language, theme } = ctx;
        let bay_width = if compact { px(28.0) } else { px(44.0) };
        let col1_header = col_tag(
            copy::topology::routing_rules_column(language, data.entries.len()),
            theme.route_trace,
            theme.route_soft,
        )
        .into_any_element();
        let col2_header = col_tag(
            copy::topology::policy_groups_column(language, 2, data.policy_slots.len()),
            theme.action_primary,
            theme.action_soft,
        )
        .into_any_element();
        let col3_header = col_tag(
            copy::topology::active_exits_column(language, data.exit_slots.len()),
            theme.status_success,
            theme.status_success_soft,
        )
        .into_any_element();

        let flow_inner = div()
            .relative()
            .size_full()
            .min_h_0()
            .flex()
            .items_stretch()
            .child(paint_edges_canvas(registry.clone(), edges))
            .child(scrollable_tree_column(
                ScrollableTreeColumn {
                    scroll_id: "rules-tree-col-rules-scroll".into(),
                    column_key: "col:rules".to_owned(),
                    header: col1_header,
                    cards: col1_cards,
                    card_gap: px(5.0),
                    scroll_handle: &self.topology.rules_col_scrolls[0],
                    registry: registry.clone(),
                    min_width: None,
                    card_horizontal_padding: true,
                },
                theme,
            ))
            .child(div().w(bay_width).flex_shrink_0())
            .child(scrollable_tree_column(
                ScrollableTreeColumn {
                    scroll_id: "rules-tree-col-policies-scroll".into(),
                    column_key: "col:policies".to_owned(),
                    header: col2_header,
                    cards: col2_cards,
                    card_gap: px(5.0),
                    scroll_handle: &self.topology.rules_col_scrolls[1],
                    registry: registry.clone(),
                    min_width: None,
                    card_horizontal_padding: true,
                },
                theme,
            ))
            .child(div().w(bay_width).flex_shrink_0())
            .child(scrollable_tree_column(
                ScrollableTreeColumn {
                    scroll_id: "rules-tree-col-exits-scroll".into(),
                    column_key: "col:exits".to_owned(),
                    header: col3_header,
                    cards: col3_cards,
                    card_gap: px(5.0),
                    scroll_handle: &self.topology.rules_col_scrolls[2],
                    registry,
                    min_width: None,
                    card_horizontal_padding: true,
                },
                theme,
            ));

        Self::rule_group_drag_scroll_target(
            card_surface(theme)
                .id("rules-tree-canvas")
                .debug_selector(|| "rules-tree-canvas".to_owned())
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .p(px(14.0))
                .flex()
                .flex_col()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.topology.cancel_auto_scroll();
                    if this.topology.pinned_rules.take().is_some() {
                        cx.notify();
                    }
                }))
                .child(flow_inner),
            self.topology.rules_col_scrolls[0].clone(),
            cx,
        )
    }

    fn build_rules_column_cards(
        &self,
        build: &RulesTreeColumnBuild<'_>,
        registry: &LayoutRegistry,
        ctx: RulesTreeViewCtx,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        build
            .data
            .entries
            .iter()
            .enumerate()
            .map(|(index, entry)| match entry {
                RuleColumnEntry::ManualGroup {
                    order,
                    group_position,
                    children,
                } => self.rules_tree_manual_group_card(
                    ManualGroupCardView {
                        index,
                        order,
                        group_position: *group_position,
                        children,
                        expanded: build.manual_expanded,
                        pinned_rule_id: build.pinned_rule_id,
                        hl_rules: build.hl_rules,
                        has_focus: build.has_focus,
                    },
                    registry,
                    ctx,
                    cx,
                ),
                RuleColumnEntry::Single(item) => {
                    let highlighted = build.hl_rules.contains(item.id.as_str());
                    let is_pinned = build.pinned_rule_id == Some(item.id.as_str());
                    let emphasis = if build.manual_expanded && !item.is_manual_child {
                        RuleCardEmphasis::SuppressedByManual
                    } else if is_pinned {
                        RuleCardEmphasis::Pinned
                    } else if highlighted {
                        RuleCardEmphasis::Highlighted
                    } else if build.has_focus {
                        RuleCardEmphasis::Dimmed
                    } else {
                        RuleCardEmphasis::Normal
                    };
                    self.rules_tree_rule_card(index, item, emphasis, registry.clone(), ctx, cx)
                }
            })
            .collect()
    }

    fn build_policies_column_cards(
        build: &RulesTreeColumnBuild<'_>,
        registry: &LayoutRegistry,
        ctx: RulesTreeViewCtx,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        build
            .data
            .policy_slots
            .iter()
            .enumerate()
            .map(|(index, slot)| {
                let pin_role = if build
                    .pinned_rule
                    .is_some_and(|rule| rule.target_policy == slot.name)
                {
                    PolicyPinRole::CurrentTarget
                } else if let Some(action) = build.pinned_rule.and_then(|rule| {
                    let action = rule.retarget.as_ref()?;
                    action
                        .accepts_policy(
                            &slot.name,
                            build.global_label,
                            &build.data.managed_policy_names,
                        )
                        .then(|| action.clone())
                }) {
                    PolicyPinRole::SwitchCandidate {
                        action,
                        hovered: build.hovered_policy_name == Some(slot.name.as_str()),
                    }
                } else {
                    PolicyPinRole::None
                };
                Self::rules_tree_policy_card(
                    index,
                    slot,
                    PolicyCardViewState {
                        highlighted: build.hl_policies.contains(slot.name.as_str()),
                        has_focus: build.has_focus,
                        pin_role,
                    },
                    build.global_label,
                    registry.clone(),
                    ctx,
                    cx,
                )
            })
            .collect()
    }

    fn build_exits_column_cards(
        build: &RulesTreeColumnBuild<'_>,
        registry: &LayoutRegistry,
        ctx: RulesTreeViewCtx,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        build
            .data
            .exit_slots
            .iter()
            .enumerate()
            .map(|(index, exit)| {
                Self::rules_tree_exit_card(
                    index,
                    exit,
                    build.hl_exits.contains(exit.name.as_str())
                        || build.preview_exit_name == Some(exit.name.as_str()),
                    build.has_focus,
                    registry.clone(),
                    ctx,
                    cx,
                )
            })
            .collect()
    }

    pub(super) fn start_rules_tree_auto_scroll(
        &mut self,
        focus: &RulesTreeFocus,
        cx: &mut Context<Self>,
    ) {
        let layout_registry = self.topology.rules_layout();
        let layout = layout_registry.borrow();
        let language = self.language();
        let manual_expanded =
            self.topology.rules_manual_group_expanded && self.has_regular_manual_rules();
        let pinned_rule_id = match focus {
            RulesTreeFocus::Rule(id) => Some(id.as_str()),
            _ => None,
        };
        let data = self.collect_rules_tree_data(language, pinned_rule_id, manual_expanded, None);
        let active_rules = active_rules_in_mode(&data.entries, manual_expanded);
        let (hl_rules, hl_policies, hl_exits) =
            compute_rules_tree_highlights(&active_rules, &data.policy_slots, Some(focus));

        let mut tracks = Vec::new();
        if !matches!(focus, RulesTreeFocus::Rule(_))
            && let Some(viewport) = layout.viewport("col:rules")
        {
            let active_bounds: Vec<_> = hl_rules
                .iter()
                .filter_map(|id| layout.port_bounds(&format!("r:{id}")))
                .collect();
            if let Some(track) = build_column_auto_scroll_track(
                self.topology.rules_col_scrolls[0].clone(),
                viewport,
                &active_bounds,
            ) {
                tracks.push(track);
            }
        }
        if !matches!(focus, RulesTreeFocus::Policy(_))
            && let Some(viewport) = layout.viewport("col:policies")
        {
            let active_bounds: Vec<_> = hl_policies
                .iter()
                .filter_map(|name| layout.port_bounds(&format!("rp:{name}")))
                .collect();
            if let Some(track) = build_column_auto_scroll_track(
                self.topology.rules_col_scrolls[1].clone(),
                viewport,
                &active_bounds,
            ) {
                tracks.push(track);
            }
        }
        if !matches!(focus, RulesTreeFocus::Exit(_))
            && let Some(viewport) = layout.viewport("col:exits")
        {
            let active_bounds: Vec<_> = hl_exits
                .iter()
                .filter_map(|name| layout.port_bounds(&format!("re:{name}")))
                .collect();
            if let Some(track) = build_column_auto_scroll_track(
                self.topology.rules_col_scrolls[2].clone(),
                viewport,
                &active_bounds,
            ) {
                tracks.push(track);
            }
        }
        drop(layout);

        self.start_topology_auto_scroll(tracks, cx);
    }
}

fn rules_tree_workspace_shell(
    inspector: Stateful<Div>,
    canvas_card: Stateful<Div>,
    compact: bool,
) -> Stateful<Div> {
    let horizontal_pad = if compact {
        Space::Md.px()
    } else {
        Space::Xl.px()
    };
    div()
        .id("rules-tree-workspace")
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .pt(Space::Lg.px())
        .gap(Space::Md.px())
        .child(div().flex_shrink_0().px(horizontal_pad).child(inspector))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .px(horizontal_pad)
                .pb(Space::Lg.px())
                .flex()
                .flex_col()
                .child(canvas_card),
        )
}

fn rules_tree_empty_shell(
    inspector: Stateful<Div>,
    compact: bool,
    ctx: RulesTreeViewCtx,
) -> Stateful<Div> {
    let RulesTreeViewCtx { language, theme } = ctx;
    div()
        .id("rules-tree-empty-shell")
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(
            crate::smooth_scroll::smooth_vertical_scroll(
                "rules-tree-empty-viewport",
                div()
                    .id("rules-tree-empty")
                    .size_full()
                    .px(if compact { Space::Md.px() } else { Space::Xl.px() })
                    .py(Space::Lg.px())
                    .flex()
                    .flex_col()
                    .gap(Space::Md.px())
                    .child(inspector)
                    .child(empty_state(
                        language.localized(copy::configuration::NO_ROUTING_RULES_YET),
                        language.localized(
                            copy::configuration::ADD_RULES_TO_SEND_MATCHING_CONNECTIONS_THROUGH_A_POLICY_GROUP,
                        ),
                        None,
                        theme,
                    )),
            )
            .scrollbar(false)
            .flex_1()
            .min_h_0()
            .w_full(),
        )
}
