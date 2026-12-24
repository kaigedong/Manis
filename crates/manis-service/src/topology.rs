//! Pure, zero-UI interactive topology graph & highlight computation shared by native desktop
//! and mobile shells:
//! - **Nodes DAG Topology**: Multi-tier policy hierarchy (`01 · 复合策略组` -> `02 · 策略组` ->
//!   `03 · 全部节点`) with cycle-safe DAG layering, transitive active-exit tracing, candidate
//!   fan-out alpha calibration, click-to-switch targets, and two-step `+`/`-` member edit guards.
//! - **Rules Flow Topology**: 3-column `01 · 分流规则 -> 02 · 策略组 -> 03 · 当前激活出口`
//!   bidirectional tracing, collapsible `手动规则` focused-wire mode, and pin-to-retarget preview.

use std::collections::{BTreeMap, BTreeSet};

use crate::node_sources::region_code;
use crate::service::ServiceWorkspaceSnapshot;

/// Built-in direct target name.
pub const DIRECT_TARGET: &str = "DIRECT";
/// Built-in reject target name.
pub const REJECT_TARGET: &str = "REJECT";

/// Semantic visual tone for a cubic Bézier edge or anchor port dot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopoEdgeTone {
    /// Subtle unselected background wire.
    Idle,
    /// Strongly dimmed wire while another node/policy/rule is focused.
    Dimmed,
    /// Accent wire for policy candidate members.
    Candidate,
    /// Route-colored wire for upstream parent policy references.
    ParentRoute,
    /// Route-colored wire connecting a rule to its target policy group.
    RouteMatch,
    /// Emerald green wire along the active exit chain.
    ActiveExit,
    /// Neutral high-contrast wire for `DIRECT` / `REJECT` built-in exits.
    NeutralBuiltin,
    /// Dashed green preview wire for a pending `+` member addition.
    PendingAdd,
    /// Dashed red preview wire for a pending `-` member removal.
    PendingRemove,
}

/// A cubic Bézier edge connecting `from_key` (right port) to `to_key` (left port).
#[derive(Clone, Debug, PartialEq)]
pub struct TopoEdge {
    pub from_key: String,
    pub to_key: String,
    pub tone: TopoEdgeTone,
    pub alpha: f32,
    pub width: f32,
    pub dashed: bool,
    pub layer: u8,
    pub prefer_fg: bool,
}

/// Short protocol badge matching compact topology node tiles.
#[must_use]
pub fn compact_protocol_label(protocol: &str) -> String {
    let trimmed = protocol.trim();
    if trimmed.eq_ignore_ascii_case("hysteria2") {
        "Hy2".to_owned()
    } else if trimmed.eq_ignore_ascii_case("shadowsocks") {
        "SS".to_owned()
    } else if trimmed.eq_ignore_ascii_case("wireguard") {
        "WG".to_owned()
    } else if trimmed.eq_ignore_ascii_case("reality") {
        "REAL".to_owned()
    } else if trimmed.len() > 6 {
        trimmed.chars().take(6).collect()
    } else {
        trimmed.to_owned()
    }
}

// ============================================================================
// Nodes DAG Topology (`Policy Groups DAG` -> `All Physical Nodes`)
// ============================================================================

/// Active hover or pinned focus inside the Nodes DAG Topology.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NodesTopoFocus {
    /// Policy group card focused by its `TopoPolicyItem::id`.
    Policy(String),
    /// Physical / built-in node card focused by its exact `TopoNodeItem::name`.
    Node(String),
}

/// Two-step policy membership operation armed from a downstream card's `+` / `-` button.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemberEditOp {
    Add,
    Remove,
}

impl MemberEditOp {
    /// Wire value expected by `ServiceCommand::EditPolicyGroupMember`.
    #[must_use]
    pub const fn wire_action(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Remove => "remove",
        }
    }
}

/// Eligible `+` or `-` membership edit linking a pinned managed policy to a downstream target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MemberEditAction {
    pub parent_policy_id: String,
    pub parent_policy_name: String,
    pub target_key: String,
    pub target_label: String,
    pub source_id: String,
    pub node_name: String,
    pub op: MemberEditOp,
}

/// One policy group node inside the Nodes DAG Topology.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TopoPolicyItem {
    pub id: String,
    pub managed_id: Option<String>,
    pub name: String,
    pub strategy: String,
    pub allows_manual_selection: bool,
    pub current_exit: Option<String>,
    pub latency_ms: Option<u64>,
    pub latency_measured_at_unix_secs: Option<u64>,
    pub members: Vec<String>,
    pub sub_group_count: usize,
    pub leaf_node_count: usize,
}

/// One physical or built-in exit node tile in the rightmost Nodes Topology column.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TopoNodeItem {
    pub name: String,
    pub region: String,
    pub protocol: String,
    pub latency_ms: Option<u64>,
    pub latency_measured_at_unix_secs: Option<u64>,
    pub exit_ip: Option<String>,
    pub source_id: String,
    pub runtime_provider_name: Option<String>,
    pub source_index: usize,
    pub member_source_id: Option<String>,
    pub active_anywhere: bool,
    pub selected_global: bool,
}

/// Source filter chip shown in the `All Nodes` column header.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TopoSourceChip {
    pub id: String,
    pub name: String,
    pub count: usize,
    pub color_index: usize,
}

/// Strictly acyclic policy hierarchy layered left-to-right (`layer_of[from] < layer_of[to]`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TopoPolicyGraph {
    pub name_to_idx: BTreeMap<String, usize>,
    pub policy_edges: Vec<(usize, usize)>,
    pub layer_of: Vec<usize>,
    pub layers: Vec<Vec<usize>>,
    pub has_incoming_policy: Vec<bool>,
    pub ancestors_of: Vec<BTreeSet<usize>>,
}

/// Complete Nodes DAG Topology model built from a [`ServiceWorkspaceSnapshot`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NodesTopologyModel {
    pub policies: Vec<TopoPolicyItem>,
    pub graph: TopoPolicyGraph,
    pub all_nodes: Vec<TopoNodeItem>,
    pub visible_nodes: Vec<TopoNodeItem>,
    pub source_chips: Vec<TopoSourceChip>,
    pub active_source_filter: Option<String>,
}

/// Visual highlight role of a policy card inside the Nodes DAG Topology.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PolicyHighlightRole {
    Focused,
    ActiveChild,
    CandidateChild,
    ActiveDescendant,
    Parent,
}

/// Visual highlight role of a leaf node card inside the Nodes DAG Topology.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NodeHighlightRole {
    ActiveExit,
    SwitchCandidate,
    CandidateMember,
    ActiveNode,
    StandbyNode,
}

/// Evaluated interactive state (roles, edges, click-to-switch & `+`/`-` edits) for Nodes Topology.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodesTopologyViewState {
    pub has_focus: bool,
    pub policy_roles: BTreeMap<String, PolicyHighlightRole>,
    pub node_roles: BTreeMap<String, NodeHighlightRole>,
    pub active_chain_policy_edges: BTreeSet<(usize, usize)>,
    pub active_chain_node_edges: BTreeSet<(usize, String)>,
    pub active_chain_nodes: BTreeSet<String>,
    pub highlighted_policy_edges: BTreeSet<(usize, usize)>,
    /// Downstream card key (`p:<id>` or `n:<name>`) -> `(parent_group_name, target_name)` switch.
    pub pinned_switches: BTreeMap<String, (String, String)>,
    /// Downstream card key (`p:<id>` or `n:<name>`) -> eligible `+`/`-` member edit action.
    pub member_actions: BTreeMap<String, MemberEditAction>,
    pub bg_edges: Vec<TopoEdge>,
    pub fg_edges: Vec<TopoEdge>,
}

fn can_reach(start: usize, target: usize, children: &[Vec<usize>]) -> bool {
    let mut stack = vec![start];
    let mut visited = vec![false; children.len()];
    while let Some(curr) = stack.pop() {
        if curr == target {
            return true;
        }
        if visited[curr] {
            continue;
        }
        visited[curr] = true;
        for &next in &children[curr] {
            if !visited[next] {
                stack.push(next);
            }
        }
    }
    false
}

fn policy_graph_height(idx: usize, children: &[Vec<usize>], memo: &mut [Option<usize>]) -> usize {
    if let Some(cached) = memo[idx] {
        return cached;
    }
    let height = children[idx]
        .iter()
        .map(|&child| policy_graph_height(child, children, memo) + 1)
        .max()
        .unwrap_or(0);
    memo[idx] = Some(height);
    height
}

/// Computes the strict left-to-right acyclic DAG layout for a slice of policy groups.
#[must_use]
pub fn build_policy_graph(policies: &[TopoPolicyItem]) -> TopoPolicyGraph {
    let n = policies.len();
    let mut name_to_idx = BTreeMap::new();
    for (idx, policy) in policies.iter().enumerate() {
        name_to_idx.entry(policy.name.clone()).or_insert(idx);
    }

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut parents: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut policy_edges = Vec::new();
    let mut has_incoming_policy = vec![false; n];

    for (from_idx, policy) in policies.iter().enumerate() {
        let mut seen_children = BTreeSet::new();
        for member_name in &policy.members {
            if let Some(&to_idx) = name_to_idx.get(member_name)
                && to_idx != from_idx
                && seen_children.insert(to_idx)
                && !can_reach(to_idx, from_idx, &children)
            {
                children[from_idx].push(to_idx);
                parents[to_idx].push(from_idx);
                policy_edges.push((from_idx, to_idx));
                has_incoming_policy[to_idx] = true;
            }
        }
    }

    let mut memo = vec![None; n];
    let heights: Vec<usize> = (0..n)
        .map(|idx| policy_graph_height(idx, &children, &mut memo))
        .collect();
    let max_height = heights.iter().copied().max().unwrap_or(0);

    let layer_of: Vec<usize> = heights.iter().map(|&h| max_height - h).collect();
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); max_height + 1];
    for (idx, &layer) in layer_of.iter().enumerate() {
        layers[layer].push(idx);
    }
    let non_empty_layers: Vec<Vec<usize>> = layers
        .into_iter()
        .filter(|layer| !layer.is_empty())
        .collect();
    let mut normalized_layer_of = vec![0usize; n];
    for (layer_idx, group) in non_empty_layers.iter().enumerate() {
        for &idx in group {
            normalized_layer_of[idx] = layer_idx;
        }
    }

    let ancestors_of: Vec<BTreeSet<usize>> = (0..n)
        .map(|idx| {
            let mut ancestors = BTreeSet::new();
            let mut stack = parents[idx].clone();
            while let Some(parent) = stack.pop() {
                if ancestors.insert(parent) {
                    stack.extend(&parents[parent]);
                }
            }
            ancestors
        })
        .collect();

    TopoPolicyGraph {
        name_to_idx,
        policy_edges,
        layer_of: normalized_layer_of,
        layers: non_empty_layers,
        has_incoming_policy,
        ancestors_of,
    }
}

/// Builds the complete Nodes DAG Topology model from `snap` with optional source & text filters.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn build_nodes_topology(
    snap: &ServiceWorkspaceSnapshot,
    source_filter: Option<&str>,
    search_filter: &str,
) -> NodesTopologyModel {
    let managed_by_name: BTreeMap<&str, &str> = snap
        .managed_policies
        .iter()
        .map(|m| (m.name.as_str(), m.id.as_str()))
        .collect();

    let mut policies: Vec<TopoPolicyItem> = snap
        .policies
        .groups
        .iter()
        .filter(|g| g.name != manis_profile::MANIS_GLOBAL_GROUP_NAME)
        .map(|g| {
            let managed_id = managed_by_name
                .get(g.name.as_str())
                .map(|s| (*s).to_owned());
            let id = managed_id.clone().unwrap_or_else(|| g.name.clone());
            let members: Vec<String> = g.candidates.iter().map(|c| c.name.clone()).collect();
            TopoPolicyItem {
                id,
                managed_id,
                name: g.name.clone(),
                strategy: g.strategy.clone(),
                allows_manual_selection: g.allows_manual_selection,
                current_exit: g.current.clone().or_else(|| g.saved_target.clone()),
                latency_ms: g.latency_ms,
                latency_measured_at_unix_secs: g.latency_measured_at_unix_secs,
                members,
                sub_group_count: 0,
                leaf_node_count: 0,
            }
        })
        .collect();

    let graph = build_policy_graph(&policies);
    for policy in &mut policies {
        let sub_groups = policy
            .members
            .iter()
            .filter(|name| graph.name_to_idx.contains_key(*name))
            .count();
        policy.sub_group_count = sub_groups;
        policy.leaf_node_count = policy.members.len().saturating_sub(sub_groups);
    }

    let active_exits: BTreeSet<&str> = policies
        .iter()
        .filter_map(|p| p.current_exit.as_deref())
        .collect();

    let mut catalog_latency: BTreeMap<&str, (Option<u64>, Option<u64>)> = BTreeMap::new();
    for g in &snap.policies.groups {
        for cand in &g.candidates {
            catalog_latency
                .entry(cand.name.as_str())
                .or_insert((cand.latency_ms, cand.latency_measured_at_unix_secs));
        }
    }

    let mut all_nodes = Vec::new();
    let mut seen = BTreeSet::new();
    let mut source_chips = Vec::new();

    for (source_index, src) in snap.node_sources.iter().enumerate() {
        let mut count_in_source = 0usize;
        for node in &src.nodes {
            if !seen.insert(node.name.clone()) {
                continue;
            }
            count_in_source += 1;
            let cat = catalog_latency.get(node.name.as_str()).copied();
            let latency_ms = node.latency_ms.or_else(|| cat.and_then(|(ms, _)| ms));
            let latency_measured_at_unix_secs = node
                .latency_measured_at_unix_secs
                .or_else(|| cat.and_then(|(_, ts)| ts));
            let member_source_id = (!node.source_id.is_empty()).then(|| node.source_id.clone());
            all_nodes.push(TopoNodeItem {
                region: node.region.clone(),
                protocol: compact_protocol_label(&node.protocol),
                latency_ms,
                latency_measured_at_unix_secs,
                exit_ip: node.exit_ip.clone(),
                source_id: src.id.clone(),
                runtime_provider_name: node.runtime_provider_name.clone(),
                source_index,
                member_source_id,
                active_anywhere: active_exits.contains(node.name.as_str()),
                selected_global: node.selected_global,
                name: node.name.clone(),
            });
        }
        if count_in_source > 0 {
            source_chips.push(TopoSourceChip {
                id: src.id.clone(),
                name: src.name.clone(),
                count: count_in_source,
                color_index: source_index,
            });
        }
    }

    // Include built-in (`DIRECT`/`REJECT`) or runtime-only leaf exits referenced by policies,
    // never duplicating policy group names in the physical node column.
    let policy_names: BTreeSet<&str> = policies.iter().map(|p| p.name.as_str()).collect();
    for policy in &policies {
        for member_name in &policy.members {
            if policy_names.contains(member_name.as_str()) || !seen.insert(member_name.clone()) {
                continue;
            }
            let is_direct = member_name.eq_ignore_ascii_case(DIRECT_TARGET);
            let is_reject = member_name.eq_ignore_ascii_case(REJECT_TARGET);
            let member_source_id = (is_direct || is_reject).then(|| "builtin".to_owned());
            let region = if is_direct {
                "CN".to_owned()
            } else if is_reject {
                "NO".to_owned()
            } else {
                region_code(member_name)
            };
            let protocol = if is_direct {
                DIRECT_TARGET.to_owned()
            } else if is_reject {
                REJECT_TARGET.to_owned()
            } else {
                "Proxy".to_owned()
            };
            let (latency_ms, latency_measured_at_unix_secs) = catalog_latency
                .get(member_name.as_str())
                .copied()
                .unwrap_or((None, None));
            all_nodes.push(TopoNodeItem {
                name: member_name.clone(),
                region,
                protocol,
                latency_ms,
                latency_measured_at_unix_secs,
                exit_ip: None,
                source_id: "runtime".to_owned(),
                runtime_provider_name: None,
                source_index: source_chips.len(),
                member_source_id,
                active_anywhere: active_exits.contains(member_name.as_str()),
                selected_global: false,
            });
        }
    }

    let active_source_filter = source_filter
        .filter(|id| source_chips.iter().any(|chip| chip.id == *id))
        .map(str::to_owned);
    let needle = search_filter.trim().to_lowercase();

    let visible_nodes: Vec<TopoNodeItem> = all_nodes
        .iter()
        .filter(|node| {
            active_source_filter
                .as_deref()
                .is_none_or(|fid| node.source_id == fid)
        })
        .filter(|node| {
            needle.is_empty()
                || node.name.to_lowercase().contains(&needle)
                || node.region.to_lowercase().contains(&needle)
                || node.protocol.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect();

    NodesTopologyModel {
        policies,
        graph,
        all_nodes,
        visible_nodes,
        source_chips,
        active_source_filter,
    }
}

/// Evaluates highlight roles, click-to-switch targets, eligible `+`/`-` member edits, and
/// layered cubic Bézier edges for the Nodes DAG Topology.
#[must_use]
pub fn compute_nodes_view_state(
    model: &NodesTopologyModel,
    focus: Option<&NodesTopoFocus>,
    pinned_policy_id: Option<&str>,
    pending_edit: Option<&MemberEditAction>,
) -> NodesTopologyViewState {
    let mut state = NodesTopologyViewState {
        has_focus: focus.is_some(),
        ..NodesTopologyViewState::default()
    };

    match focus {
        None => {}
        Some(NodesTopoFocus::Policy(focused_id)) => {
            highlight_policy_focus(&model.policies, &model.graph, focused_id, &mut state);
        }
        Some(NodesTopoFocus::Node(focused_node)) => {
            highlight_node_focus(&model.policies, &model.graph, focused_node, &mut state);
        }
    }

    populate_node_roles(model, focus, pinned_policy_id, &mut state);
    populate_pinned_switches_and_edits(model, pinned_policy_id, &mut state);

    let dense_mode = model.visible_nodes.len() > 10;
    build_nodes_edges(model, focus, pending_edit, dense_mode, &mut state);
    state
}

fn highlight_policy_focus(
    policies: &[TopoPolicyItem],
    graph: &TopoPolicyGraph,
    focused_id: &str,
    state: &mut NodesTopologyViewState,
) {
    let Some(focused_idx) = policies.iter().position(|p| p.id == focused_id) else {
        return;
    };
    let focused = &policies[focused_idx];
    state
        .policy_roles
        .insert(focused.id.clone(), PolicyHighlightRole::Focused);

    for &(from_idx, to_idx) in &graph.policy_edges {
        if from_idx == focused_idx {
            let child = &policies[to_idx];
            let is_active = focused.current_exit.as_deref() == Some(child.name.as_str());
            state.highlighted_policy_edges.insert((from_idx, to_idx));
            if is_active {
                state
                    .policy_roles
                    .insert(child.id.clone(), PolicyHighlightRole::ActiveChild);
                state.active_chain_policy_edges.insert((from_idx, to_idx));
            } else {
                state
                    .policy_roles
                    .entry(child.id.clone())
                    .or_insert(PolicyHighlightRole::CandidateChild);
            }
        } else if to_idx == focused_idx {
            let parent = &policies[from_idx];
            state
                .policy_roles
                .entry(parent.id.clone())
                .or_insert(PolicyHighlightRole::Parent);
            state.highlighted_policy_edges.insert((from_idx, to_idx));
        }
    }

    // Transitively walk active exit chain down to final physical node (cycle-safe).
    let mut visited = BTreeSet::from([focused_idx]);
    let mut curr_idx = focused_idx;
    while let Some(exit_name) = policies[curr_idx].current_exit.as_deref() {
        if let Some(&next_idx) = graph.name_to_idx.get(exit_name) {
            state.active_chain_policy_edges.insert((curr_idx, next_idx));
            state.highlighted_policy_edges.insert((curr_idx, next_idx));
            if !visited.insert(next_idx) {
                break;
            }
            state
                .policy_roles
                .entry(policies[next_idx].id.clone())
                .or_insert(PolicyHighlightRole::ActiveDescendant);
            curr_idx = next_idx;
        } else {
            state
                .active_chain_node_edges
                .insert((curr_idx, exit_name.to_owned()));
            state.active_chain_nodes.insert(exit_name.to_owned());
            break;
        }
    }
}

fn highlight_node_focus(
    policies: &[TopoPolicyItem],
    graph: &TopoPolicyGraph,
    focused_node: &str,
    state: &mut NodesTopologyViewState,
) {
    let mut active_owners = BTreeSet::new();
    let mut queue = Vec::new();
    let mut visited = BTreeSet::new();

    for (idx, policy) in policies.iter().enumerate() {
        if policy.members.iter().any(|name| name == focused_node) {
            let is_active = policy.current_exit.as_deref() == Some(focused_node);
            state.policy_roles.insert(
                policy.id.clone(),
                if is_active {
                    PolicyHighlightRole::ActiveChild
                } else {
                    PolicyHighlightRole::Focused
                },
            );
            if is_active {
                active_owners.insert(idx);
            }
            visited.insert(idx);
            queue.push(idx);
        }
    }

    let mut head = 0;
    while head < queue.len() {
        let child_idx = queue[head];
        head += 1;
        let child_name = policies[child_idx].name.as_str();
        let child_is_active = active_owners.contains(&child_idx);

        for &(parent_idx, target_idx) in &graph.policy_edges {
            if target_idx != child_idx {
                continue;
            }
            state
                .highlighted_policy_edges
                .insert((parent_idx, child_idx));
            let parent_points_here =
                policies[parent_idx].current_exit.as_deref() == Some(child_name);
            if child_is_active && parent_points_here {
                state
                    .active_chain_policy_edges
                    .insert((parent_idx, child_idx));
                active_owners.insert(parent_idx);
                state.policy_roles.insert(
                    policies[parent_idx].id.clone(),
                    PolicyHighlightRole::ActiveDescendant,
                );
            } else {
                state
                    .policy_roles
                    .entry(policies[parent_idx].id.clone())
                    .or_insert(PolicyHighlightRole::Parent);
            }
            if visited.insert(parent_idx) {
                queue.push(parent_idx);
            }
        }
    }
}

fn populate_node_roles(
    model: &NodesTopologyModel,
    focus: Option<&NodesTopoFocus>,
    pinned_policy_id: Option<&str>,
    state: &mut NodesTopologyViewState,
) {
    match focus {
        Some(NodesTopoFocus::Policy(policy_id)) => {
            let Some(policy) = model.policies.iter().find(|p| p.id == *policy_id) else {
                return;
            };
            let can_click_switch =
                pinned_policy_id == Some(policy.id.as_str()) && policy.allows_manual_selection;
            for node in &model.visible_nodes {
                if policy.current_exit.as_deref() == Some(node.name.as_str())
                    || state.active_chain_nodes.contains(&node.name)
                {
                    state
                        .node_roles
                        .insert(node.name.clone(), NodeHighlightRole::ActiveExit);
                } else if policy.members.iter().any(|name| name == &node.name) {
                    state.node_roles.insert(
                        node.name.clone(),
                        if can_click_switch {
                            NodeHighlightRole::SwitchCandidate
                        } else {
                            NodeHighlightRole::CandidateMember
                        },
                    );
                }
            }
        }
        Some(NodesTopoFocus::Node(focused_name)) => {
            if let Some(node) = model.visible_nodes.iter().find(|n| n.name == *focused_name) {
                state.node_roles.insert(
                    node.name.clone(),
                    if node.active_anywhere {
                        NodeHighlightRole::ActiveNode
                    } else {
                        NodeHighlightRole::StandbyNode
                    },
                );
            }
        }
        None => {}
    }
}

fn populate_pinned_switches_and_edits(
    model: &NodesTopologyModel,
    pinned_policy_id: Option<&str>,
    state: &mut NodesTopologyViewState,
) {
    let Some(pid) = pinned_policy_id else {
        return;
    };
    let Some(parent_idx) = model.policies.iter().position(|p| p.id == pid) else {
        return;
    };
    let parent = &model.policies[parent_idx];

    // 1. Click-to-switch targets when pinned policy allows manual selection.
    if parent.allows_manual_selection {
        for child in &model.policies {
            if child.id != parent.id && parent.members.iter().any(|name| name == &child.name) {
                state.pinned_switches.insert(
                    format!("p:{}", child.id),
                    (parent.name.clone(), child.name.clone()),
                );
            }
        }
        for node in &model.visible_nodes {
            if parent.members.iter().any(|name| name == &node.name) {
                state.pinned_switches.insert(
                    format!("n:{}", node.name),
                    (parent.name.clone(), node.name.clone()),
                );
            }
        }
    }

    // 2. Eligible `+` / `-` member edit controls when pinned policy is managed.
    let Some(parent_managed_id) = parent.managed_id.as_deref() else {
        return;
    };
    let parent_layer = model.graph.layer_of[parent_idx];

    for (idx, target) in model.policies.iter().enumerate() {
        if model.graph.layer_of[idx] <= parent_layer {
            continue;
        }
        if model.graph.ancestors_of[parent_idx].contains(&idx) {
            continue;
        }
        let Some(target_managed_id) = target.managed_id.as_deref() else {
            continue;
        };
        let is_direct_member = parent.members.iter().any(|name| name == &target.name);
        let op = if is_direct_member {
            if parent.members.len() <= 1 {
                continue;
            }
            MemberEditOp::Remove
        } else {
            MemberEditOp::Add
        };
        let target_key = format!("p:{}", target.id);
        state.member_actions.insert(
            target_key.clone(),
            MemberEditAction {
                parent_policy_id: parent_managed_id.to_owned(),
                parent_policy_name: parent.name.clone(),
                target_key,
                target_label: target.name.clone(),
                source_id: format!("policy:{target_managed_id}"),
                node_name: target.name.clone(),
                op,
            },
        );
    }

    for node in &model.visible_nodes {
        let Some(member_src) = node.member_source_id.as_deref() else {
            continue;
        };
        let is_direct_member = parent.members.iter().any(|name| name == &node.name);
        let op = if is_direct_member {
            if parent.members.len() <= 1 {
                continue;
            }
            MemberEditOp::Remove
        } else {
            MemberEditOp::Add
        };
        let target_key = format!("n:{}", node.name);
        state.member_actions.insert(
            target_key.clone(),
            MemberEditAction {
                parent_policy_id: parent_managed_id.to_owned(),
                parent_policy_name: parent.name.clone(),
                target_key,
                target_label: node.name.clone(),
                source_id: member_src.to_owned(),
                node_name: node.name.clone(),
                op,
            },
        );
    }
}

#[allow(clippy::too_many_lines)]
fn build_nodes_edges(
    model: &NodesTopologyModel,
    focus: Option<&NodesTopoFocus>,
    pending_edit: Option<&MemberEditAction>,
    dense_mode: bool,
    state: &mut NodesTopologyViewState,
) {
    let pending_remove = pending_edit.and_then(|pending| {
        (pending.op == MemberEditOp::Remove).then_some((
            pending.parent_policy_id.as_str(),
            pending.target_key.as_str(),
        ))
    });

    // Policy -> Policy edges
    for &(from_idx, to_idx) in &model.graph.policy_edges {
        let from_policy = &model.policies[from_idx];
        let to_policy = &model.policies[to_idx];
        let to_key = format!("p:{}", to_policy.id);
        if pending_remove == Some((from_policy.id.as_str(), to_key.as_str())) {
            continue;
        }
        let crosses_columns = model.graph.layer_of[to_idx] > model.graph.layer_of[from_idx] + 1;
        let is_active_exit = from_policy.current_exit.as_deref() == Some(to_policy.name.as_str());
        let on_active_chain = state
            .active_chain_policy_edges
            .contains(&(from_idx, to_idx));
        let is_highlighted = state.highlighted_policy_edges.contains(&(from_idx, to_idx));

        let (tone, alpha, width, dashed, layer, prefer_fg) = if on_active_chain {
            (TopoEdgeTone::ActiveExit, 1.0, 2.75, false, 3, true)
        } else if is_highlighted {
            let is_parent_incoming = matches!(
                state.policy_roles.get(&from_policy.id),
                Some(PolicyHighlightRole::Parent)
            );
            if is_parent_incoming {
                (TopoEdgeTone::ParentRoute, 0.85, 2.0, true, 2, true)
            } else {
                (TopoEdgeTone::Candidate, 0.90, 2.0, false, 2, true)
            }
        } else if focus.is_some() {
            (TopoEdgeTone::Dimmed, 0.06, 1.0, false, 0, false)
        } else if is_active_exit {
            (TopoEdgeTone::ActiveExit, 0.62, 1.9, false, 2, true)
        } else {
            (TopoEdgeTone::Candidate, 0.24, 1.25, false, 1, false)
        };

        let edge = TopoEdge {
            from_key: format!("p:{}", from_policy.id),
            to_key,
            tone,
            alpha,
            width,
            dashed,
            layer,
            prefer_fg: prefer_fg && crosses_columns,
        };
        if edge.prefer_fg {
            state.fg_edges.push(edge);
        } else {
            state.bg_edges.push(edge);
        }
    }

    // Policy -> Leaf Node edges
    let visible_names: BTreeSet<&str> = model
        .visible_nodes
        .iter()
        .map(|n| n.name.as_str())
        .collect();
    let policy_layer_count = model.graph.layers.len().max(1);

    for (policy_idx, policy) in model.policies.iter().enumerate() {
        let spans_intermediate = model.graph.layer_of[policy_idx] + 1 < policy_layer_count;
        let visible_member_count = policy
            .members
            .iter()
            .filter(|name| {
                !model.graph.name_to_idx.contains_key(*name)
                    && visible_names.contains(name.as_str())
            })
            .count();

        for member_name in &policy.members {
            if model.graph.name_to_idx.contains_key(member_name)
                || !visible_names.contains(member_name.as_str())
            {
                continue;
            }
            let target_key = format!("n:{member_name}");
            if pending_remove == Some((policy.id.as_str(), target_key.as_str())) {
                continue;
            }
            let is_active_exit = policy.current_exit.as_deref() == Some(member_name.as_str());
            let on_active_chain = state
                .active_chain_node_edges
                .contains(&(policy_idx, member_name.clone()));
            let highlighted = match focus {
                Some(NodesTopoFocus::Policy(id)) => *id == policy.id,
                Some(NodesTopoFocus::Node(name)) => name == member_name,
                None => false,
            };

            if highlighted || on_active_chain {
                let (tone, alpha, width, dashed, layer) = if is_active_exit || on_active_chain {
                    (TopoEdgeTone::ActiveExit, 1.0, 2.75, !highlighted, 2)
                } else if visible_member_count > 16 {
                    (TopoEdgeTone::Candidate, 0.42, 1.35, false, 1)
                } else if visible_member_count > 8 {
                    (TopoEdgeTone::Candidate, 0.68, 1.7, false, 1)
                } else {
                    (TopoEdgeTone::Candidate, 0.92, 2.1, false, 1)
                };
                let edge = TopoEdge {
                    from_key: format!("p:{}", policy.id),
                    to_key: target_key,
                    tone,
                    alpha,
                    width,
                    dashed,
                    layer,
                    prefer_fg: spans_intermediate,
                };
                if spans_intermediate {
                    state.fg_edges.push(edge);
                } else {
                    state.bg_edges.push(edge);
                }
            } else if focus.is_some() {
                if !dense_mode || is_active_exit {
                    state.bg_edges.push(TopoEdge {
                        from_key: format!("p:{}", policy.id),
                        to_key: target_key,
                        tone: TopoEdgeTone::Dimmed,
                        alpha: 0.06,
                        width: 1.0,
                        dashed: false,
                        layer: 0,
                        prefer_fg: false,
                    });
                }
            } else if is_active_exit {
                let edge = TopoEdge {
                    from_key: format!("p:{}", policy.id),
                    to_key: target_key,
                    tone: TopoEdgeTone::ActiveExit,
                    alpha: if dense_mode { 0.44 } else { 0.36 },
                    width: 1.6,
                    dashed: false,
                    layer: 1,
                    prefer_fg: spans_intermediate,
                };
                if spans_intermediate {
                    state.fg_edges.push(edge);
                } else {
                    state.bg_edges.push(edge);
                }
            } else if !dense_mode {
                state.bg_edges.push(TopoEdge {
                    from_key: format!("p:{}", policy.id),
                    to_key: target_key,
                    tone: TopoEdgeTone::Idle,
                    alpha: 0.14,
                    width: 1.0,
                    dashed: false,
                    layer: 0,
                    prefer_fg: false,
                });
            }
        }
    }

    if let Some(pending) = pending_edit {
        let (tone, width) = match pending.op {
            MemberEditOp::Add => (TopoEdgeTone::PendingAdd, 2.4),
            MemberEditOp::Remove => (TopoEdgeTone::PendingRemove, 2.5),
        };
        state.fg_edges.push(TopoEdge {
            from_key: format!("p:{}", pending.parent_policy_id),
            to_key: pending.target_key.clone(),
            tone,
            alpha: 0.96,
            width,
            dashed: true,
            layer: 4,
            prefer_fg: true,
        });
    }
}

/// Walks a policy's active exit chain down to the final leaf exit (cycle-safe), returning
/// `(hops, final_exit_latency_ms, final_exit_measured_at_unix_secs)`.
#[must_use]
pub fn resolve_policy_exit_chain(
    policies: &[TopoPolicyItem],
    policy_id: &str,
) -> (Vec<(String, bool)>, Option<u64>, Option<u64>) {
    let Some(mut curr) = policies.iter().find(|p| p.id == policy_id) else {
        return (Vec::new(), None, None);
    };
    let mut visited = BTreeSet::from([curr.id.clone()]);
    let mut hops = Vec::new();
    let mut latency = curr.latency_ms;
    let mut measured_at = curr.latency_measured_at_unix_secs;
    while let Some(exit_name) = curr.current_exit.as_deref() {
        if let Some(next_policy) = policies.iter().find(|p| p.name == exit_name) {
            hops.push((next_policy.name.clone(), true));
            latency = next_policy.latency_ms.or(latency);
            measured_at = next_policy.latency_measured_at_unix_secs.or(measured_at);
            if !visited.insert(next_policy.id.clone()) {
                break;
            }
            curr = next_policy;
        } else {
            hops.push((exit_name.to_owned(), false));
            latency = curr.latency_ms.or(latency);
            measured_at = curr.latency_measured_at_unix_secs.or(measured_at);
            break;
        }
    }
    (hops, latency, measured_at)
}

// ============================================================================
// Rules 3-Column Flow Topology (`Rules -> Policy Group -> Active Exit`)
// ============================================================================

/// Active hover or pinned focus inside the Rules 3-Column Flow Topology.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RulesTopoFocus {
    /// Column 1 rule or rule-block card (`manual:<idx>`, `local:<id>`, `remote:<id>`, `final`).
    Rule(String),
    /// Column 2 policy slot card (policy name, `DIRECT`, or `REJECT`).
    Policy(String),
    /// Column 3 active exit card (exit node name, `DIRECT`, or `REJECT`).
    Exit(String),
}

/// Retarget command target when a pinned rule card is re-wired to a Column 2 policy group.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RuleRetargetKind {
    ManualRule(usize),
    RuleBlock(String),
    FinalFallback,
}

impl RuleRetargetKind {
    /// Returns whether `policy_name` is an acceptable target for this rule type.
    #[must_use]
    pub fn accepts_policy(
        &self,
        policy_name: &str,
        managed_policy_names: &BTreeSet<String>,
    ) -> bool {
        match self {
            Self::ManualRule(_) | Self::FinalFallback => {
                policy_name == DIRECT_TARGET
                    || policy_name == REJECT_TARGET
                    || managed_policy_names.contains(policy_name)
            }
            Self::RuleBlock(block_id) => {
                if block_id.starts_with("qx-rule-") {
                    policy_name == DIRECT_TARGET || managed_policy_names.contains(policy_name)
                } else {
                    policy_name == DIRECT_TARGET
                        || policy_name == REJECT_TARGET
                        || managed_policy_names.contains(policy_name)
                }
            }
        }
    }
}

/// Kind of Column 1 rule item in the Rules Flow Topology.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopoRuleItemKind {
    ManualChild,
    LocalGroup,
    RemoteSource,
    FinalFallback,
}

/// One wire-emitting rule card in Column 1 of the Rules Flow Topology.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TopoRuleItem {
    pub id: String,
    pub order: String,
    pub title: String,
    pub rule_count: usize,
    pub kind: TopoRuleItemKind,
    pub manual_index: Option<usize>,
    pub block_id: Option<String>,
    pub samples: Vec<String>,
    pub target_policy: String,
    pub enabled: bool,
    pub retarget: Option<RuleRetargetKind>,
}

/// Top-level Column 1 entry (`手动规则` collapsible container or a single block/FINAL card).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TopoRuleEntry {
    ManualGroup {
        order: String,
        enabled_count: usize,
        children: Vec<TopoRuleItem>,
    },
    Single(TopoRuleItem),
}

/// Column 2 Policy Group slot in the Rules Flow Topology.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TopoPolicySlot {
    pub name: String,
    pub strategy: String,
    pub exit_name: String,
    pub latency_ms: Option<u64>,
    pub latency_measured_at_unix_secs: Option<u64>,
    pub is_direct: bool,
    pub is_reject: bool,
}

/// Column 3 Active Exit slot in the Rules Flow Topology.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TopoExitSlot {
    pub name: String,
    pub region: String,
    pub protocol: String,
    pub latency_ms: Option<u64>,
    pub latency_measured_at_unix_secs: Option<u64>,
    pub exit_ip: Option<String>,
    pub serving_count: usize,
    pub is_direct: bool,
    pub is_reject: bool,
}

/// Complete 3-column Rules Flow Topology model built from a [`ServiceWorkspaceSnapshot`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RulesTopologyModel {
    pub entries: Vec<TopoRuleEntry>,
    pub policy_slots: Vec<TopoPolicySlot>,
    pub exit_slots: Vec<TopoExitSlot>,
    pub policy_names: BTreeSet<String>,
}

/// Role of a Column 2 policy card when a Column 1 rule is pinned for retargeting.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PolicyPinRole {
    None,
    CurrentTarget,
    SwitchCandidate {
        retarget: RuleRetargetKind,
        hovered: bool,
    },
}

/// Evaluated highlights, pin-retarget roles, and cubic Bézier edges for Rules Flow Topology.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RulesTopologyViewState {
    pub has_focus: bool,
    pub hl_rules: BTreeSet<String>,
    pub hl_policies: BTreeSet<String>,
    pub hl_exits: BTreeSet<String>,
    pub policy_pin_roles: BTreeMap<String, PolicyPinRole>,
    pub preview_exit_name: Option<String>,
    pub edges: Vec<TopoEdge>,
}

/// Returns the wire-emitting rule items active under the current `manual_expanded` mode.
#[must_use]
pub fn active_rules_in_mode(
    entries: &[TopoRuleEntry],
    manual_expanded: bool,
) -> Vec<&TopoRuleItem> {
    let mut out = Vec::new();
    for entry in entries {
        match entry {
            TopoRuleEntry::ManualGroup { children, .. } if manual_expanded => {
                out.extend(children.iter());
            }
            TopoRuleEntry::Single(item) if !manual_expanded => {
                out.push(item);
            }
            TopoRuleEntry::ManualGroup { .. } | TopoRuleEntry::Single(_) => {}
        }
    }
    out
}

type RulesNodeMeta = (String, Option<u64>, Option<u64>, Option<String>);

/// Builds the 3-column Rules Flow Topology model from `snap`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn build_rules_topology(
    snap: &ServiceWorkspaceSnapshot,
    manual_expanded: bool,
    pinned_rule_id: Option<&str>,
) -> RulesTopologyModel {
    let mut entries = Vec::new();
    for (pos, block_id) in snap.rules.group_order.iter().enumerate() {
        let order = format!("{:02}", pos + 1);
        if block_id == "manual" {
            let children: Vec<TopoRuleItem> = snap
                .rules
                .manual_rules
                .iter()
                .filter(|r| !r.is_final)
                .enumerate()
                .map(|(child_idx, rule)| TopoRuleItem {
                    id: format!("manual:{}", rule.index),
                    order: format!("#{}", child_idx + 1),
                    title: rule.match_expression.clone(),
                    rule_count: 1,
                    kind: TopoRuleItemKind::ManualChild,
                    manual_index: Some(rule.index),
                    block_id: None,
                    samples: Vec::new(),
                    target_policy: rule.target_policy.clone(),
                    enabled: rule.enabled,
                    retarget: Some(RuleRetargetKind::ManualRule(rule.index)),
                })
                .collect();
            if !children.is_empty() {
                let enabled_count = children.iter().filter(|c| c.enabled).count();
                entries.push(TopoRuleEntry::ManualGroup {
                    order,
                    enabled_count,
                    children,
                });
            }
        } else if let Some(local) = snap.rules.local_groups.iter().find(|g| g.id == *block_id) {
            let samples: Vec<String> = local
                .rules
                .iter()
                .take(2)
                .map(|r| r.match_expression.clone())
                .collect();
            entries.push(TopoRuleEntry::Single(TopoRuleItem {
                id: format!("local:{}", local.id),
                order,
                title: local.name.clone(),
                rule_count: local.rule_count,
                kind: TopoRuleItemKind::LocalGroup,
                manual_index: None,
                block_id: Some(local.id.clone()),
                samples,
                target_policy: local.target_policy.clone(),
                enabled: local.enabled,
                retarget: Some(RuleRetargetKind::RuleBlock(local.id.clone())),
            }));
        } else if let Some(remote) = snap.rules.remote_sources.iter().find(|s| s.id == *block_id) {
            let samples: Vec<String> = remote.preview_rules.iter().take(2).cloned().collect();
            entries.push(TopoRuleEntry::Single(TopoRuleItem {
                id: format!("remote:{}", remote.id),
                order,
                title: remote.name.clone(),
                rule_count: remote.rule_count,
                kind: TopoRuleItemKind::RemoteSource,
                manual_index: None,
                block_id: Some(remote.id.clone()),
                samples,
                target_policy: remote.target_policy.clone(),
                enabled: remote.enabled,
                retarget: Some(RuleRetargetKind::RuleBlock(remote.id.clone())),
            }));
        }
    }

    if !entries.is_empty() || !snap.rules.final_target.is_empty() {
        entries.push(TopoRuleEntry::Single(TopoRuleItem {
            id: "final".to_owned(),
            order: "END".to_owned(),
            title: "FINAL".to_owned(),
            rule_count: 1,
            kind: TopoRuleItemKind::FinalFallback,
            manual_index: None,
            block_id: None,
            samples: vec!["MATCH".to_owned()],
            target_policy: snap.rules.final_target.clone(),
            enabled: true,
            retarget: Some(RuleRetargetKind::FinalFallback),
        }));
    }

    // Build node metadata lookup for exit protocol, latency, measurement timestamp, and exit IP.
    let mut node_meta: BTreeMap<&str, RulesNodeMeta> = BTreeMap::new();
    for src in &snap.node_sources {
        for node in &src.nodes {
            node_meta.entry(node.name.as_str()).or_insert_with(|| {
                (
                    compact_protocol_label(&node.protocol),
                    node.latency_ms,
                    node.latency_measured_at_unix_secs,
                    node.exit_ip.clone(),
                )
            });
        }
    }

    // Resolve policy group -> final physical exit (walking nested policy groups safely).
    let raw_policy_exits: BTreeMap<&str, (&str, Option<u64>, Option<u64>)> = snap
        .policies
        .groups
        .iter()
        .map(|g| {
            let exit = g
                .current
                .as_deref()
                .or(g.saved_target.as_deref())
                .unwrap_or(DIRECT_TARGET);
            (
                g.name.as_str(),
                (exit, g.latency_ms, g.latency_measured_at_unix_secs),
            )
        })
        .collect();

    let resolve_final_exit = |start_policy: &str| -> (String, Option<u64>, Option<u64>) {
        let mut visited = BTreeSet::from([start_policy]);
        let mut curr = start_policy;
        let mut latency = None;
        let mut measured_at = None;
        while let Some((next_exit, ms, ts)) = raw_policy_exits.get(curr).copied() {
            latency = ms.or(latency);
            measured_at = ts.or(measured_at);
            if raw_policy_exits.contains_key(next_exit) && visited.insert(next_exit) {
                curr = next_exit;
            } else {
                return (next_exit.to_owned(), latency, measured_at);
            }
        }
        (DIRECT_TARGET.to_owned(), latency, measured_at)
    };

    let mut policy_slots = Vec::new();
    let mut seen_policies = BTreeSet::new();
    let mut policy_names = BTreeSet::new();

    for group in &snap.policies.groups {
        if group.name == manis_profile::MANIS_GLOBAL_GROUP_NAME {
            continue;
        }
        policy_names.insert(group.name.clone());
        seen_policies.insert(group.name.clone());
        let (exit_name, latency_ms, latency_measured_at_unix_secs) =
            resolve_final_exit(&group.name);
        policy_slots.push(TopoPolicySlot {
            name: group.name.clone(),
            strategy: group.strategy.clone(),
            exit_name,
            latency_ms,
            latency_measured_at_unix_secs,
            is_direct: false,
            is_reject: false,
        });
    }

    let active_rules = active_rules_in_mode(&entries, manual_expanded);
    let mut extra_targets: Vec<String> = active_rules
        .iter()
        .map(|r| r.target_policy.clone())
        .collect();
    if let Some(pid) = pinned_rule_id
        && let Some(pinned) = active_rules.iter().find(|r| r.id == pid)
        && let Some(retarget) = pinned.retarget.as_ref()
    {
        match retarget {
            RuleRetargetKind::ManualRule(_) | RuleRetargetKind::FinalFallback => {
                extra_targets.push(DIRECT_TARGET.to_owned());
                extra_targets.push(REJECT_TARGET.to_owned());
            }
            RuleRetargetKind::RuleBlock(bid) => {
                extra_targets.push(DIRECT_TARGET.to_owned());
                if !bid.starts_with("qx-rule-") {
                    extra_targets.push(REJECT_TARGET.to_owned());
                }
            }
        }
    }

    for target_name in extra_targets {
        if target_name.is_empty() || !seen_policies.insert(target_name.clone()) {
            continue;
        }
        let is_direct = target_name.eq_ignore_ascii_case(DIRECT_TARGET);
        let is_reject = target_name.eq_ignore_ascii_case(REJECT_TARGET);
        let (strategy, exit_name, latency_ms, latency_measured_at_unix_secs) = if is_direct {
            ("builtin".to_owned(), DIRECT_TARGET.to_owned(), None, None)
        } else if is_reject {
            ("builtin".to_owned(), REJECT_TARGET.to_owned(), None, None)
        } else {
            let global_exit = snap
                .policies
                .global_target
                .clone()
                .unwrap_or_else(|| DIRECT_TARGET.to_owned());
            let (lat, ts) = node_meta
                .get(global_exit.as_str())
                .map_or((None, None), |m| (m.1, m.2));
            ("global".to_owned(), global_exit, lat, ts)
        };
        policy_slots.push(TopoPolicySlot {
            name: target_name,
            strategy,
            exit_name,
            latency_ms,
            latency_measured_at_unix_secs,
            is_direct,
            is_reject,
        });
    }

    let mut exit_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut exit_order = Vec::new();
    for slot in &policy_slots {
        let count = exit_counts.entry(slot.exit_name.clone()).or_insert(0);
        if *count == 0 {
            exit_order.push(slot.exit_name.clone());
        }
        *count += 1;
    }

    let exit_slots: Vec<TopoExitSlot> = exit_order
        .into_iter()
        .map(|exit_name| {
            let is_direct = exit_name.eq_ignore_ascii_case(DIRECT_TARGET);
            let is_reject = exit_name.eq_ignore_ascii_case(REJECT_TARGET);
            let serving_count = exit_counts.get(&exit_name).copied().unwrap_or(0);
            let region = if is_direct {
                "CN".to_owned()
            } else if is_reject {
                "NO".to_owned()
            } else {
                region_code(&exit_name)
            };
            let (protocol, meta_lat, meta_ts, exit_ip) = if is_direct {
                (DIRECT_TARGET.to_owned(), None, None, None)
            } else if is_reject {
                (REJECT_TARGET.to_owned(), None, None, None)
            } else {
                node_meta
                    .get(exit_name.as_str())
                    .cloned()
                    .unwrap_or_else(|| ("Proxy".to_owned(), None, None, None))
            };
            let latency_ms = if is_direct || is_reject {
                None
            } else {
                meta_lat.or_else(|| {
                    policy_slots
                        .iter()
                        .find(|s| s.exit_name == exit_name)
                        .and_then(|s| s.latency_ms)
                })
            };
            let latency_measured_at_unix_secs = if is_direct || is_reject {
                None
            } else {
                meta_ts.or_else(|| {
                    policy_slots
                        .iter()
                        .find(|s| s.exit_name == exit_name)
                        .and_then(|s| s.latency_measured_at_unix_secs)
                })
            };
            TopoExitSlot {
                name: exit_name,
                region,
                protocol,
                latency_ms,
                latency_measured_at_unix_secs,
                exit_ip,
                serving_count,
                is_direct,
                is_reject,
            }
        })
        .collect();

    RulesTopologyModel {
        entries,
        policy_slots,
        exit_slots,
        policy_names,
    }
}

/// Computes bidirectional highlight sets, pin-to-retarget roles, and cubic Bézier edges for the
/// 3-column Rules Flow Topology.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn compute_rules_view_state(
    model: &RulesTopologyModel,
    manual_expanded: bool,
    focus: Option<&RulesTopoFocus>,
    pinned_rule_id: Option<&str>,
    hovered_policy_name: Option<&str>,
) -> RulesTopologyViewState {
    let active_rules = active_rules_in_mode(&model.entries, manual_expanded);
    let mut state = RulesTopologyViewState {
        has_focus: focus.is_some(),
        ..RulesTopologyViewState::default()
    };

    match focus {
        None => {}
        Some(RulesTopoFocus::Rule(rule_id)) => {
            if let Some(item) = active_rules.iter().copied().find(|r| r.id == *rule_id) {
                state.hl_rules.insert(item.id.clone());
                if let Some(slot) = model
                    .policy_slots
                    .iter()
                    .find(|p| p.name == item.target_policy)
                {
                    state.hl_policies.insert(slot.name.clone());
                    state.hl_exits.insert(slot.exit_name.clone());
                }
            }
        }
        Some(RulesTopoFocus::Policy(policy_name)) => {
            if let Some(slot) = model.policy_slots.iter().find(|p| p.name == *policy_name) {
                state.hl_policies.insert(slot.name.clone());
                state.hl_exits.insert(slot.exit_name.clone());
                for item in &active_rules {
                    if item.enabled && item.target_policy == slot.name {
                        state.hl_rules.insert(item.id.clone());
                    }
                }
            }
        }
        Some(RulesTopoFocus::Exit(exit_name)) => {
            for slot in &model.policy_slots {
                if slot.exit_name == *exit_name {
                    state.hl_exits.insert(slot.exit_name.clone());
                    state.hl_policies.insert(slot.name.clone());
                }
            }
            for item in &active_rules {
                if item.enabled && state.hl_policies.contains(&item.target_policy) {
                    state.hl_rules.insert(item.id.clone());
                }
            }
        }
    }

    let pinned_rule =
        pinned_rule_id.and_then(|id| active_rules.iter().copied().find(|r| r.id == id));

    let preview_switch = pinned_rule.and_then(|rule| {
        let candidate = hovered_policy_name?;
        if candidate == rule.target_policy {
            return None;
        }
        let retarget = rule.retarget.as_ref()?;
        retarget
            .accepts_policy(candidate, &model.policy_names)
            .then_some((rule.id.as_str(), candidate))
    });

    state.preview_exit_name = preview_switch.and_then(|(_, candidate)| {
        model
            .policy_slots
            .iter()
            .find(|s| s.name == candidate)
            .map(|s| s.exit_name.clone())
    });

    for slot in &model.policy_slots {
        let role = if pinned_rule.is_some_and(|rule| rule.target_policy == slot.name) {
            PolicyPinRole::CurrentTarget
        } else if let Some(retarget) = pinned_rule.and_then(|rule| {
            let r = rule.retarget.as_ref()?;
            r.accepts_policy(&slot.name, &model.policy_names)
                .then(|| r.clone())
        }) {
            PolicyPinRole::SwitchCandidate {
                retarget,
                hovered: hovered_policy_name == Some(slot.name.as_str()),
            }
        } else {
            PolicyPinRole::None
        };
        state.policy_pin_roles.insert(slot.name.clone(), role);
    }

    let referenced_policies: BTreeSet<&str> = active_rules
        .iter()
        .map(|item| item.target_policy.as_str())
        .collect();

    // Stage 1 -> Stage 2: Rule -> Policy Group
    for item in &active_rules {
        let highlighted =
            state.hl_rules.contains(&item.id) && state.hl_policies.contains(&item.target_policy);
        let (tone, alpha, width, dashed, layer) = if highlighted {
            (TopoEdgeTone::RouteMatch, 1.0, 2.5, !item.enabled, 2)
        } else if !item.enabled {
            (TopoEdgeTone::Idle, 0.16, 1.1, true, 0)
        } else if state.has_focus {
            (TopoEdgeTone::Dimmed, 0.06, 1.0, false, 0)
        } else {
            (TopoEdgeTone::RouteMatch, 0.32, 1.45, false, 1)
        };
        state.edges.push(TopoEdge {
            from_key: format!("r:{}", item.id),
            to_key: format!("rp:{}", item.target_policy),
            tone,
            alpha,
            width,
            dashed,
            layer,
            prefer_fg: false,
        });
    }

    // Live dashed preview wire when hovering a candidate policy while a rule is pinned.
    if let Some((rule_id, candidate_policy)) = preview_switch {
        state.edges.push(TopoEdge {
            from_key: format!("r:{rule_id}"),
            to_key: format!("rp:{candidate_policy}"),
            tone: TopoEdgeTone::RouteMatch,
            alpha: 0.90,
            width: 2.2,
            dashed: true,
            layer: 3,
            prefer_fg: true,
        });
    }

    // Stage 2 -> Stage 3: Policy Group -> Active Exit
    for slot in &model.policy_slots {
        let is_preview_policy = preview_switch.is_some_and(|(_, target)| target == slot.name);
        if manual_expanded
            && !referenced_policies.contains(slot.name.as_str())
            && !state.hl_policies.contains(&slot.name)
            && !is_preview_policy
        {
            continue;
        }
        let highlighted = is_preview_policy
            || (state.hl_policies.contains(&slot.name) && state.hl_exits.contains(&slot.exit_name));
        let (tone, alpha, width, dashed, layer) = if is_preview_policy {
            (TopoEdgeTone::ActiveExit, 0.88, 2.2, true, 3)
        } else if highlighted {
            if slot.is_direct || slot.is_reject {
                (TopoEdgeTone::NeutralBuiltin, 0.92, 2.4, false, 2)
            } else {
                (TopoEdgeTone::ActiveExit, 1.0, 2.6, false, 2)
            }
        } else if state.has_focus {
            (TopoEdgeTone::Dimmed, 0.06, 1.0, false, 0)
        } else {
            (TopoEdgeTone::ActiveExit, 0.34, 1.5, false, 1)
        };
        state.edges.push(TopoEdge {
            from_key: format!("rp:{}", slot.name),
            to_key: format!("re:{}", slot.exit_name),
            tone,
            alpha,
            width,
            dashed,
            layer,
            prefer_fg: false,
        });
    }

    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control_api::protocol::{
        ConfigSummaryData, LocalRuleGroupData, ManualRuleData, PoliciesData, PolicyCandidateData,
        PolicyGroupData, RemoteRuleSourceData, RulesData, StatusData,
    };
    use crate::node_sources::{ManagedPolicySummaryData, NodeSourceGroupData, SourceNodeData};
    use crate::service::StartupPreferencesData;

    #[allow(clippy::too_many_lines)]
    fn sample_snapshot() -> ServiceWorkspaceSnapshot {
        ServiceWorkspaceSnapshot {
            revision: 1,
            language: "zh".to_owned(),
            startup: StartupPreferencesData::default(),
            status: StatusData {
                app_version: "3.0.0".to_owned(),
                core_version: Some("v1.19.0".to_owned()),
                controller_state: "connected".to_owned(),
                proxy_mode: "system".to_owned(),
                routing_mode: "rule".to_owned(),
                active_connections: 0,
                upload_total_bytes: 0,
                download_total_bytes: 0,
                ui_memory_bytes: None,
                kernel_memory_bytes: None,
                policy_group_count: 3,
                custom_doh_enabled_count: 0,
                custom_doh_total_count: 0,
            },
            policies: PoliciesData {
                routing_mode: "rule".to_owned(),
                global_target: Some("HK-01".to_owned()),
                groups: vec![
                    PolicyGroupData {
                        name: "Final".to_owned(),
                        strategy: "manual".to_owned(),
                        allows_manual_selection: true,
                        current: Some("Proxy".to_owned()),
                        saved_target: Some("Proxy".to_owned()),
                        latency_ms: Some(42),
                        latency_measured_at_unix_secs: None,
                        exit_ip: None,
                        candidates: vec![
                            PolicyCandidateData {
                                name: "Proxy".to_owned(),
                                kind: "policy_group".to_owned(),
                                latency_ms: Some(42),
                                latency_measured_at_unix_secs: None,
                                exit_ip: None,
                                protocol: None,
                                alive: Some(true),
                            },
                            PolicyCandidateData {
                                name: "DIRECT".to_owned(),
                                kind: "builtin".to_owned(),
                                latency_ms: None,
                                latency_measured_at_unix_secs: None,
                                exit_ip: None,
                                protocol: None,
                                alive: Some(true),
                            },
                        ],
                    },
                    PolicyGroupData {
                        name: "Proxy".to_owned(),
                        strategy: "manual".to_owned(),
                        allows_manual_selection: true,
                        current: Some("HK-01".to_owned()),
                        saved_target: Some("HK-01".to_owned()),
                        latency_ms: Some(42),
                        latency_measured_at_unix_secs: None,
                        exit_ip: None,
                        candidates: vec![
                            PolicyCandidateData {
                                name: "HK-01".to_owned(),
                                kind: "proxy".to_owned(),
                                latency_ms: Some(42),
                                latency_measured_at_unix_secs: None,
                                exit_ip: None,
                                protocol: None,
                                alive: Some(true),
                            },
                            PolicyCandidateData {
                                name: "JP-01".to_owned(),
                                kind: "proxy".to_owned(),
                                latency_ms: Some(65),
                                latency_measured_at_unix_secs: None,
                                exit_ip: None,
                                protocol: None,
                                alive: Some(true),
                            },
                        ],
                    },
                    PolicyGroupData {
                        name: "AutoJP".to_owned(),
                        strategy: "latency".to_owned(),
                        allows_manual_selection: false,
                        current: Some("JP-01".to_owned()),
                        saved_target: None,
                        latency_ms: Some(65),
                        latency_measured_at_unix_secs: None,
                        exit_ip: None,
                        candidates: vec![PolicyCandidateData {
                            name: "JP-01".to_owned(),
                            kind: "proxy".to_owned(),
                            latency_ms: Some(65),
                            latency_measured_at_unix_secs: None,
                            exit_ip: None,
                            protocol: None,
                            alive: Some(true),
                        }],
                    },
                ],
            },
            rules: RulesData {
                routing_mode: "rule".to_owned(),
                group_order: vec![
                    "manual".to_owned(),
                    "local-rule-1".to_owned(),
                    "qx-rule-1".to_owned(),
                ],
                manual_rules: vec![ManualRuleData {
                    index: 0,
                    enabled: true,
                    is_final: false,
                    match_expression: "DOMAIN-SUFFIX,openai.com".to_owned(),
                    target_policy: "Proxy".to_owned(),
                }],
                local_groups: vec![LocalRuleGroupData {
                    id: "local-rule-1".to_owned(),
                    name: "LAN Direct".to_owned(),
                    enabled: true,
                    target_policy: "DIRECT".to_owned(),
                    rule_count: 1,
                    rules: vec![ManualRuleData {
                        index: 0,
                        enabled: true,
                        is_final: false,
                        match_expression: "DOMAIN-SUFFIX,corp.local".to_owned(),
                        target_policy: "DIRECT".to_owned(),
                    }],
                }],
                remote_sources: vec![RemoteRuleSourceData {
                    id: "qx-rule-1".to_owned(),
                    name: "AI Services".to_owned(),
                    enabled: true,
                    target_policy: "AutoJP".to_owned(),
                    rule_count: 12,
                    preview_rules: vec!["claude.ai".to_owned(), "openai.com".to_owned()],
                }],
                final_target: "Final".to_owned(),
            },
            config: ConfigSummaryData {
                redacted: true,
                routing_mode: "rule".to_owned(),
                subscriptions: vec![],
                single_nodes: vec![],
                custom_proxy_dns: vec![],
                tailscale: None,
                policy_groups: vec!["Final".to_owned(), "Proxy".to_owned(), "AutoJP".to_owned()],
                manual_rule_count: 1,
                local_rule_group_count: 1,
                remote_rule_source_count: 1,
            },
            node_sources: vec![NodeSourceGroupData {
                id: "subscription:source-1".to_owned(),
                subscription_id: Some("source-1".to_owned()),
                runtime_provider_name: Some("Sub 1".to_owned()),
                name: "Primary".to_owned(),
                vehicle: "HTTPS".to_owned(),
                detail: "cached".to_owned(),
                last_updated_unix_secs: 0,
                collapsed: false,
                nodes: vec![
                    SourceNodeData {
                        name: "HK-01".to_owned(),
                        source_id: "source-1".to_owned(),
                        runtime_provider_name: Some("Sub 1".to_owned()),
                        region: "HK".to_owned(),
                        protocol: "Hysteria2".to_owned(),
                        latency_ms: Some(42),
                        latency_measured_at_unix_secs: None,
                        exit_ip: Some("1.2.3.4".to_owned()),
                        alive: Some(true),
                        selected_global: true,
                    },
                    SourceNodeData {
                        name: "JP-01".to_owned(),
                        source_id: "source-1".to_owned(),
                        runtime_provider_name: Some("Sub 1".to_owned()),
                        region: "JP".to_owned(),
                        protocol: "VLESS".to_owned(),
                        latency_ms: Some(65),
                        latency_measured_at_unix_secs: None,
                        exit_ip: None,
                        alive: Some(true),
                        selected_global: false,
                    },
                ],
            }],
            managed_policies: vec![
                ManagedPolicySummaryData {
                    id: "policy-final".to_owned(),
                    name: "Final".to_owned(),
                    strategy: "manual".to_owned(),
                    matcher_kind: "explicit".to_owned(),
                    ..ManagedPolicySummaryData::default()
                },
                ManagedPolicySummaryData {
                    id: "policy-proxy".to_owned(),
                    name: "Proxy".to_owned(),
                    strategy: "manual".to_owned(),
                    matcher_kind: "all".to_owned(),
                    ..ManagedPolicySummaryData::default()
                },
                ManagedPolicySummaryData {
                    id: "policy-jp".to_owned(),
                    name: "AutoJP".to_owned(),
                    strategy: "latency".to_owned(),
                    matcher_kind: "name_contains".to_owned(),
                    name_filter: Some("JP".to_owned()),
                    ..ManagedPolicySummaryData::default()
                },
            ],
            subscription_dns: vec![],
            collapsed_groups: vec![],
        }
    }

    #[test]
    fn nodes_dag_layers_composite_policies_left_of_leaf_policies_and_traces_active_chain() {
        let snap = sample_snapshot();
        let model = build_nodes_topology(&snap, None, "");
        assert_eq!(model.graph.layers.len(), 2);
        // Layer 0 contains composite `Final`; Layer 1 contains `Proxy` and `AutoJP`.
        assert_eq!(model.graph.layer_of[0], 0);
        assert_eq!(model.graph.layer_of[1], 1);
        assert_eq!(model.graph.layer_of[2], 1);

        let focus = NodesTopoFocus::Policy("policy-final".to_owned());
        let view = compute_nodes_view_state(&model, Some(&focus), Some("policy-final"), None);
        assert_eq!(
            view.policy_roles.get("policy-final"),
            Some(&PolicyHighlightRole::Focused)
        );
        assert_eq!(
            view.policy_roles.get("policy-proxy"),
            Some(&PolicyHighlightRole::ActiveChild)
        );
        // Active chain follows Final -> Proxy -> HK-01 transitively.
        assert!(view.active_chain_nodes.contains("HK-01"));
        assert_eq!(
            view.node_roles.get("HK-01"),
            Some(&NodeHighlightRole::ActiveExit)
        );
        // Pinned `policy-final` can add `AutoJP` (layer 1 > layer 0) and remove `Proxy`.
        assert_eq!(
            view.member_actions.get("p:policy-jp").map(|a| a.op),
            Some(MemberEditOp::Add)
        );
        assert_eq!(
            view.member_actions.get("p:policy-proxy").map(|a| a.op),
            Some(MemberEditOp::Remove)
        );
    }

    #[test]
    fn rules_topology_highlights_bidirectional_and_previews_retarget() {
        let snap = sample_snapshot();
        let model = build_rules_topology(&snap, false, Some("remote:qx-rule-1"));
        assert_eq!(model.entries.len(), 4); // manual group + local + remote + FINAL
        assert!(model.policy_slots.iter().any(|s| s.name == "AutoJP"));
        assert!(model.exit_slots.iter().any(|e| e.name == "JP-01"));

        let focus = RulesTopoFocus::Rule("remote:qx-rule-1".to_owned());
        let view = compute_rules_view_state(
            &model,
            false,
            Some(&focus),
            Some("remote:qx-rule-1"),
            Some("Proxy"),
        );
        assert!(view.hl_rules.contains("remote:qx-rule-1"));
        assert!(view.hl_policies.contains("AutoJP"));
        assert!(view.hl_exits.contains("JP-01"));
        assert_eq!(view.preview_exit_name.as_deref(), Some("HK-01"));
        assert!(matches!(
            view.policy_pin_roles.get("Proxy"),
            Some(PolicyPinRole::SwitchCandidate { hovered: true, .. })
        ));
    }

    #[test]
    fn rules_topology_manual_expanded_switches_to_manual_wires_only() {
        let snap = sample_snapshot();
        let model = build_rules_topology(&snap, true, None);
        let active = active_rules_in_mode(&model.entries, true);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, "manual:0");
        let view = compute_rules_view_state(&model, true, None, None, None);
        assert!(view.edges.iter().any(|e| e.from_key == "r:manual:0"));
        assert!(
            !view
                .edges
                .iter()
                .any(|e| e.from_key == "r:remote:qx-rule-1")
        );
    }
}
