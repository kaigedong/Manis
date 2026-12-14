use std::cell::RefCell;

use gpui::{Pixels, Task};
use manis_core::{NodeIdentity, PrimaryWorkspace};

mod auto_scroll;
mod canvas;
mod nodes_tree;
mod rules_tree;
#[cfg(all(test, not(windows)))]
mod tests;

use auto_scroll::build_column_auto_scroll_track;
use canvas::{
    BezierEdge, EdgeOrientation, LayoutRegistry, PortRegistry, PortSide, ScrollableTreeColumn,
    TREE_COL_LEFT_PAD, TREE_COL_RIGHT_PAD, card_port_tracker, col_tag, compact_protocol_label,
    legend_entry, new_layout_registry, paint_edges_canvas, port_dot, scrollable_tree_column,
    scrollable_virtual_tree_column, topology_arrow_sep, topology_card_shell,
    topology_inspector_bar, with_alpha,
};

/// How a workspace lays out its policies, nodes, and routing rules.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::app) enum WorkspaceViewMode {
    #[default]
    Tree,
    List,
}

impl WorkspaceViewMode {
    pub(in crate::app) const fn toggled(self) -> Self {
        match self {
            Self::Tree => Self::List,
            Self::List => Self::Tree,
        }
    }
}

/// Active focus target in the policy-to-nodes topology tree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::app) enum NodesTreeFocus {
    Policy(String),
    Node(String),
}

/// Active focus target in the `rule -> policy group -> active exit` topology tree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::app) enum RulesTreeFocus {
    Rule(String),
    Policy(String),
    Exit(String),
}

/// Live in-flight drag preview for routing rule group priority reordering.
#[derive(Clone, Debug)]
pub(in crate::app) struct RuleGroupDragPreview {
    pub(in crate::app) dragged_id: String,
    pub(in crate::app) order: Vec<String>,
    pub(in crate::app) slot_height: Pixels,
}

/// Add/remove operation armed via the left-edge `+` / `-` button on a downstream tree card.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::app) enum PolicyMemberEditOp {
    Add,
    Remove,
}

/// Armed two-step confirmation for adding or removing a candidate from a pinned policy group.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::app) struct PendingPolicyMemberEdit {
    pub(in crate::app) parent_policy_id: String,
    pub(in crate::app) parent_policy_name: String,
    pub(in crate::app) target_key: String,
    pub(in crate::app) target_label: String,
    pub(in crate::app) member_identity: NodeIdentity,
    pub(in crate::app) op: PolicyMemberEditOp,
    pub(in crate::app) animation_nonce: u64,
}

/// Interactive view-mode and hover/pin state shared by the desktop topology workspaces.
#[derive(Default)]
pub(in crate::app) struct TopologyState {
    pub(in crate::app) nodes_view: WorkspaceViewMode,
    pub(in crate::app) rules_view: WorkspaceViewMode,
    pub(in crate::app) node_source_filter: Option<String>,
    pub(in crate::app) hovered_nodes: Option<NodesTreeFocus>,
    pub(in crate::app) pinned_nodes: Option<NodesTreeFocus>,
    pub(in crate::app) hovered_member_target: Option<String>,
    pub(in crate::app) pending_member_edit: Option<PendingPolicyMemberEdit>,
    pub(in crate::app) member_edit_nonce: u64,
    pub(in crate::app) hovered_rules: Option<RulesTreeFocus>,
    pub(in crate::app) pinned_rules: Option<RulesTreeFocus>,
    pub(in crate::app) rules_manual_group_expanded: bool,
    pub(in crate::app) nodes_policy_col_scrolls: RefCell<Vec<gpui::ScrollHandle>>,
    pub(in crate::app) nodes_leaf_col_scroll: gpui::ScrollHandle,
    pub(in crate::app) nodes_leaf_uniform_scroll: gpui::UniformListScrollHandle,
    pub(in crate::app) nodes_horizontal_scroll: gpui::ScrollHandle,
    pub(in crate::app) rules_col_scrolls: [gpui::ScrollHandle; 3],
    nodes_layout: RefCell<LayoutRegistry>,
    rules_layout: RefCell<LayoutRegistry>,
    auto_scroll_generation: u64,
    auto_scroll_task: Option<Task<()>>,
    pub(in crate::app) rule_group_drag_preview: Option<RuleGroupDragPreview>,
    pub(in crate::app) rule_group_row_bounds: PortRegistry,
}

impl TopologyState {
    pub(in crate::app) fn nodes_policy_col_scroll(&self, layer_idx: usize) -> gpui::ScrollHandle {
        let mut scrolls = self.nodes_policy_col_scrolls.borrow_mut();
        while scrolls.len() <= layer_idx {
            scrolls.push(gpui::ScrollHandle::new());
        }
        scrolls[layer_idx].clone()
    }

    fn replace_nodes_layout(&self, layout: LayoutRegistry) {
        *self.nodes_layout.borrow_mut() = layout;
    }

    fn nodes_layout(&self) -> LayoutRegistry {
        self.nodes_layout.borrow().clone()
    }

    fn replace_rules_layout(&self, layout: LayoutRegistry) {
        *self.rules_layout.borrow_mut() = layout;
    }

    fn rules_layout(&self) -> LayoutRegistry {
        self.rules_layout.borrow().clone()
    }

    pub(in crate::app) fn cancel_auto_scroll(&mut self) {
        self.auto_scroll_generation = self.auto_scroll_generation.wrapping_add(1);
        self.auto_scroll_task = None;
    }

    pub(in crate::app) fn active_nodes_focus(&self) -> Option<&NodesTreeFocus> {
        self.pinned_nodes.as_ref().or(self.hovered_nodes.as_ref())
    }

    pub(in crate::app) fn active_rules_focus(&self) -> Option<&RulesTreeFocus> {
        self.pinned_rules.as_ref().or(self.hovered_rules.as_ref())
    }

    pub(super) fn update_hovered_nodes(&mut self, focus: NodesTreeFocus, hovered: bool) -> bool {
        if hovered {
            self.hovered_nodes = Some(focus);
            true
        } else if self.hovered_nodes.as_ref() == Some(&focus) {
            self.hovered_nodes = None;
            true
        } else {
            false
        }
    }

    pub(super) fn update_hovered_rules(&mut self, focus: RulesTreeFocus, hovered: bool) -> bool {
        if hovered {
            self.hovered_rules = Some(focus);
            true
        } else if self.hovered_rules.as_ref() == Some(&focus) {
            self.hovered_rules = None;
            true
        } else {
            false
        }
    }

    pub(in crate::app) fn view_for(
        &self,
        workspace: PrimaryWorkspace,
    ) -> Option<WorkspaceViewMode> {
        match workspace {
            PrimaryWorkspace::Nodes => Some(self.nodes_view),
            PrimaryWorkspace::RoutingRules => Some(self.rules_view),
            PrimaryWorkspace::Activity
            | PrimaryWorkspace::Logs
            | PrimaryWorkspace::Configuration => None,
        }
    }

    pub(in crate::app) fn set_view_for(
        &mut self,
        workspace: PrimaryWorkspace,
        mode: WorkspaceViewMode,
    ) -> bool {
        match workspace {
            PrimaryWorkspace::Nodes => {
                if self.nodes_view == mode {
                    return false;
                }
                self.nodes_view = mode;
                self.hovered_nodes = None;
                self.hovered_member_target = None;
                self.pending_member_edit = None;
                self.cancel_auto_scroll();
                true
            }
            PrimaryWorkspace::RoutingRules => {
                if self.rules_view == mode {
                    return false;
                }
                self.rules_view = mode;
                self.hovered_rules = None;
                self.cancel_auto_scroll();
                true
            }
            PrimaryWorkspace::Activity
            | PrimaryWorkspace::Logs
            | PrimaryWorkspace::Configuration => false,
        }
    }

    pub(in crate::app) fn toggle_view_for(
        &mut self,
        workspace: PrimaryWorkspace,
    ) -> Option<WorkspaceViewMode> {
        let current = self.view_for(workspace)?;
        let next = current.toggled();
        self.set_view_for(workspace, next);
        Some(next)
    }

    pub(in crate::app) fn clear_pins(&mut self) -> bool {
        let had = self.pinned_nodes.is_some()
            || self.pinned_rules.is_some()
            || self.pending_member_edit.is_some();
        self.pinned_nodes = None;
        self.pinned_rules = None;
        self.hovered_member_target = None;
        self.pending_member_edit = None;
        self.cancel_auto_scroll();
        had
    }
}
