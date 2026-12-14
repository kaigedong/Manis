use std::collections::{BTreeMap, BTreeSet};

use super::super::{BezierEdge, EdgeOrientation, NodesTreeFocus, PolicyMemberEditOp, with_alpha};
use super::{NodesTreeRenderCtx, TreeNodeData, TreePolicyData};
use crate::localization::{Language, copy};

pub(super) struct PolicyGraph {
    pub(super) name_to_idx: BTreeMap<String, usize>,
    /// Directed acyclic policy -> policy edges `(from_idx, to_idx)`.
    pub(super) policy_edges: Vec<(usize, usize)>,
    pub(super) layer_of: Vec<usize>,
    pub(super) layers: Vec<Vec<usize>>,
    pub(super) has_incoming_policy: Vec<bool>,
    pub(super) ancestors_of: Vec<BTreeSet<usize>>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum PolicyHighlightRole {
    Focused,
    ActiveChild,
    CandidateChild,
    ActiveDescendant,
    Parent,
}

#[derive(Default)]
pub(super) struct NodesTreeHighlight {
    pub(super) policy_roles: BTreeMap<String, PolicyHighlightRole>,
    pub(super) active_chain_policy_edges: BTreeSet<(usize, usize)>,
    pub(super) active_chain_node_edges: BTreeSet<(usize, String)>,
    pub(super) active_chain_nodes: BTreeSet<String>,
    pub(super) highlighted_policy_edges: BTreeSet<(usize, usize)>,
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

pub(super) fn build_policy_graph(policies: &[TreePolicyData]) -> PolicyGraph {
    let n = policies.len();
    let mut name_to_idx = BTreeMap::new();
    for (idx, policy) in policies.iter().enumerate() {
        name_to_idx.entry(policy.name.clone()).or_insert(idx);
    }

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut parents: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut policy_edges = Vec::new();
    let mut has_incoming_policy = vec![false; n];

    // Policy hierarchy is strictly acyclic (DAG): reject self-edges and any back-edge that
    // would form a cycle so every policy link flows strictly left-to-right across tiers.
    for (from_idx, policy) in policies.iter().enumerate() {
        let mut seen_children = BTreeSet::new();
        for (_, member_name) in &policy.members {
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

    // Bottom-up longest path height on the strict DAG: leaf policies get height 0, composite
    // policies that wrap them get height 1+, guaranteeing layer_of[from] < layer_of[to].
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
    // Drop any empty intermediate layer while keeping layer_of consistent.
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

    PolicyGraph {
        name_to_idx,
        policy_edges,
        layer_of: normalized_layer_of,
        layers: non_empty_layers,
        has_incoming_policy,
        ancestors_of,
    }
}

pub(super) fn compute_nodes_tree_highlight(
    policies: &[TreePolicyData],
    graph: &PolicyGraph,
    focus: Option<&NodesTreeFocus>,
) -> NodesTreeHighlight {
    let mut hl = NodesTreeHighlight::default();
    match focus {
        None => {}
        Some(NodesTreeFocus::Policy(focused_id)) => {
            highlight_policy_focus(policies, graph, focused_id, &mut hl);
        }
        Some(NodesTreeFocus::Node(focused_node)) => {
            highlight_node_focus(policies, graph, focused_node, &mut hl);
        }
    }
    hl
}

fn highlight_policy_focus(
    policies: &[TreePolicyData],
    graph: &PolicyGraph,
    focused_id: &str,
    hl: &mut NodesTreeHighlight,
) {
    let Some(focused_idx) = policies.iter().position(|p| p.id == focused_id) else {
        return;
    };
    let focused = &policies[focused_idx];
    hl.policy_roles
        .insert(focused.id.clone(), PolicyHighlightRole::Focused);

    for &(from_idx, to_idx) in &graph.policy_edges {
        if from_idx == focused_idx {
            let child = &policies[to_idx];
            let is_active = focused.current_exit.as_deref() == Some(child.name.as_str());
            hl.highlighted_policy_edges.insert((from_idx, to_idx));
            if is_active {
                hl.policy_roles
                    .insert(child.id.clone(), PolicyHighlightRole::ActiveChild);
                hl.active_chain_policy_edges.insert((from_idx, to_idx));
            } else {
                hl.policy_roles
                    .entry(child.id.clone())
                    .or_insert(PolicyHighlightRole::CandidateChild);
            }
        } else if to_idx == focused_idx {
            let parent = &policies[from_idx];
            hl.policy_roles
                .entry(parent.id.clone())
                .or_insert(PolicyHighlightRole::Parent);
            hl.highlighted_policy_edges.insert((from_idx, to_idx));
        }
    }

    // Follow active exit chain transitively down to the final physical node (cycle-safe).
    let mut visited = BTreeSet::from([focused_idx]);
    let mut curr_idx = focused_idx;
    while let Some(exit_name) = policies[curr_idx].current_exit.as_deref() {
        if let Some(&next_idx) = graph.name_to_idx.get(exit_name) {
            hl.active_chain_policy_edges.insert((curr_idx, next_idx));
            hl.highlighted_policy_edges.insert((curr_idx, next_idx));
            if !visited.insert(next_idx) {
                break;
            }
            hl.policy_roles
                .entry(policies[next_idx].id.clone())
                .or_insert(PolicyHighlightRole::ActiveDescendant);
            curr_idx = next_idx;
        } else {
            hl.active_chain_node_edges
                .insert((curr_idx, exit_name.to_owned()));
            hl.active_chain_nodes.insert(exit_name.to_owned());
            break;
        }
    }
}

fn highlight_node_focus(
    policies: &[TreePolicyData],
    graph: &PolicyGraph,
    focused_node: &str,
    hl: &mut NodesTreeHighlight,
) {
    let mut active_owners = BTreeSet::new();
    let mut queue = Vec::new();
    let mut visited = BTreeSet::new();

    for (idx, policy) in policies.iter().enumerate() {
        if policy.members.iter().any(|(_, name)| name == focused_node) {
            let is_active = policy.current_exit.as_deref() == Some(focused_node);
            hl.policy_roles.insert(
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

    // Walk upstream through policy-to-policy edges so composite groups are highlighted too.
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
            hl.highlighted_policy_edges.insert((parent_idx, child_idx));
            let parent_points_here =
                policies[parent_idx].current_exit.as_deref() == Some(child_name);
            if child_is_active && parent_points_here {
                hl.active_chain_policy_edges.insert((parent_idx, child_idx));
                active_owners.insert(parent_idx);
                hl.policy_roles.insert(
                    policies[parent_idx].id.clone(),
                    PolicyHighlightRole::ActiveDescendant,
                );
            } else {
                hl.policy_roles
                    .entry(policies[parent_idx].id.clone())
                    .or_insert(PolicyHighlightRole::Parent);
            }
            if visited.insert(parent_idx) {
                queue.push(parent_idx);
            }
        }
    }
}

pub(super) fn policy_member_summary(
    policy: &TreePolicyData,
    policy_names: &BTreeMap<String, usize>,
    language: Language,
) -> String {
    let sub_groups = policy
        .members
        .iter()
        .filter(|(_, name)| policy_names.contains_key(name))
        .count();
    let leaf_nodes = policy.members.len().saturating_sub(sub_groups);
    copy::topology::policy_member_summary(language, sub_groups, leaf_nodes)
}

pub(super) fn build_nodes_tree_edges(
    visible_nodes: &[&TreeNodeData],
    dense_mode: bool,
    ctx: &NodesTreeRenderCtx<'_>,
) -> (Vec<BezierEdge>, Vec<BezierEdge>) {
    let mut bg_edges = Vec::new();
    let mut fg_edges = Vec::new();
    let pending_remove = ctx.pending_member_edit.and_then(|pending| {
        (pending.op == PolicyMemberEditOp::Remove).then_some((
            pending.parent_policy_id.as_str(),
            pending.target_key.as_str(),
        ))
    });

    append_policy_to_policy_edges(ctx, pending_remove, &mut bg_edges, &mut fg_edges);
    append_policy_to_node_edges(
        visible_nodes,
        dense_mode,
        ctx,
        pending_remove,
        &mut bg_edges,
        &mut fg_edges,
    );

    if let Some(pending) = ctx.pending_member_edit {
        let (color, width) = match pending.op {
            PolicyMemberEditOp::Add => (ctx.theme.status_success, 2.4),
            PolicyMemberEditOp::Remove => (ctx.theme.danger_fill, 2.5),
        };
        fg_edges.push(BezierEdge {
            from_key: format!("p:{}", pending.parent_policy_id),
            to_key: pending.target_key.clone(),
            orientation: EdgeOrientation::Horizontal,
            color,
            width,
            dashed: true,
            layer: 4,
        });
    }

    (bg_edges, fg_edges)
}

fn append_policy_to_policy_edges(
    ctx: &NodesTreeRenderCtx<'_>,
    pending_remove: Option<(&str, &str)>,
    bg_edges: &mut Vec<BezierEdge>,
    fg_edges: &mut Vec<BezierEdge>,
) {
    for &(from_idx, to_idx) in &ctx.policy_graph.policy_edges {
        let from_policy = &ctx.policies[from_idx];
        let to_policy = &ctx.policies[to_idx];
        let to_key = format!("p:{}", to_policy.id);
        if pending_remove == Some((from_policy.id.as_str(), to_key.as_str())) {
            continue;
        }
        let crosses_columns =
            ctx.policy_graph.layer_of[to_idx] > ctx.policy_graph.layer_of[from_idx] + 1;
        let (edge, prefer_fg) =
            build_policy_to_policy_edge(ctx, from_idx, to_idx, from_policy, to_policy, to_key);
        if prefer_fg && crosses_columns {
            fg_edges.push(edge);
        } else {
            bg_edges.push(edge);
        }
    }
}

fn build_policy_to_policy_edge(
    ctx: &NodesTreeRenderCtx<'_>,
    from_idx: usize,
    to_idx: usize,
    from_policy: &TreePolicyData,
    to_policy: &TreePolicyData,
    to_key: String,
) -> (BezierEdge, bool) {
    let theme = ctx.theme;
    let is_active_exit = from_policy.current_exit.as_deref() == Some(to_policy.name.as_str());
    let on_active_chain = ctx
        .highlight
        .active_chain_policy_edges
        .contains(&(from_idx, to_idx));
    let is_highlighted = ctx
        .highlight
        .highlighted_policy_edges
        .contains(&(from_idx, to_idx));

    let (color, width, dashed, layer, prefer_fg) = if on_active_chain {
        (theme.status_success, 2.75, false, 3, true)
    } else if is_highlighted {
        let is_parent_incoming = matches!(
            ctx.highlight.policy_roles.get(&from_policy.id),
            Some(PolicyHighlightRole::Parent)
        );
        let color = if is_parent_incoming {
            with_alpha(theme.route_trace, 0.85)
        } else {
            with_alpha(theme.action_primary, 0.90)
        };
        (color, 2.0, is_parent_incoming, 2, true)
    } else if ctx.focus.is_some() {
        (with_alpha(theme.outline_strong, 0.06), 1.0, false, 0, false)
    } else if is_active_exit {
        (with_alpha(theme.status_success, 0.62), 1.9, false, 2, true)
    } else {
        (
            with_alpha(theme.action_primary, 0.24),
            1.25,
            false,
            1,
            false,
        )
    };
    (
        BezierEdge {
            from_key: format!("p:{}", from_policy.id),
            to_key,
            orientation: EdgeOrientation::Horizontal,
            color,
            width,
            dashed,
            layer,
        },
        prefer_fg,
    )
}

fn append_policy_to_node_edges(
    visible_nodes: &[&TreeNodeData],
    dense_mode: bool,
    ctx: &NodesTreeRenderCtx<'_>,
    pending_remove: Option<(&str, &str)>,
    bg_edges: &mut Vec<BezierEdge>,
    fg_edges: &mut Vec<BezierEdge>,
) {
    let theme = ctx.theme;
    let visible_names: BTreeSet<&str> = visible_nodes.iter().map(|n| n.name.as_str()).collect();
    let policy_layer_count = ctx.policy_graph.layers.len().max(1);

    for (policy_idx, policy) in ctx.policies.iter().enumerate() {
        let spans_intermediate = ctx.policy_graph.layer_of[policy_idx] + 1 < policy_layer_count;
        let visible_member_count = policy
            .members
            .iter()
            .filter(|(_, name)| {
                !ctx.policy_graph.name_to_idx.contains_key(name)
                    && visible_names.contains(name.as_str())
            })
            .count();

        for (_, member_name) in &policy.members {
            if ctx.policy_graph.name_to_idx.contains_key(member_name)
                || !visible_names.contains(member_name.as_str())
            {
                continue;
            }
            let target_key = format!("n:{member_name}");
            if pending_remove == Some((policy.id.as_str(), target_key.as_str())) {
                continue;
            }
            let is_active_exit = policy.current_exit.as_deref() == Some(member_name.as_str());
            let on_active_chain = ctx
                .highlight
                .active_chain_node_edges
                .contains(&(policy_idx, member_name.clone()));
            let highlighted = match ctx.focus {
                Some(NodesTreeFocus::Policy(id)) => *id == policy.id,
                Some(NodesTreeFocus::Node(name)) => name == member_name,
                None => false,
            };

            if highlighted || on_active_chain {
                // Calibrate candidate stroke opacity when a policy fans out to many nodes so
                // dense constellations stay crisp while the active exit stays unmistakable.
                let (color, width, dashed, layer) = if is_active_exit || on_active_chain {
                    (theme.status_success, 2.75, !highlighted, 2)
                } else if visible_member_count > 16 {
                    (with_alpha(theme.action_primary, 0.42), 1.35, false, 1)
                } else if visible_member_count > 8 {
                    (with_alpha(theme.action_primary, 0.68), 1.7, false, 1)
                } else {
                    (with_alpha(theme.action_primary, 0.92), 2.1, false, 1)
                };
                let edge = BezierEdge {
                    from_key: format!("p:{}", policy.id),
                    to_key: target_key,
                    orientation: EdgeOrientation::Horizontal,
                    color,
                    width,
                    dashed,
                    layer,
                };
                if spans_intermediate {
                    fg_edges.push(edge);
                } else {
                    bg_edges.push(edge);
                }
            } else if ctx.focus.is_some() {
                if !dense_mode || is_active_exit {
                    bg_edges.push(BezierEdge {
                        from_key: format!("p:{}", policy.id),
                        to_key: target_key,
                        orientation: EdgeOrientation::Horizontal,
                        color: with_alpha(theme.outline_strong, 0.06),
                        width: 1.0,
                        dashed: false,
                        layer: 0,
                    });
                }
            } else if is_active_exit {
                let edge = BezierEdge {
                    from_key: format!("p:{}", policy.id),
                    to_key: target_key,
                    orientation: EdgeOrientation::Horizontal,
                    color: with_alpha(theme.status_success, if dense_mode { 0.44 } else { 0.36 }),
                    width: 1.6,
                    dashed: false,
                    layer: 1,
                };
                if spans_intermediate {
                    fg_edges.push(edge);
                } else {
                    bg_edges.push(edge);
                }
            } else if !dense_mode {
                bg_edges.push(BezierEdge {
                    from_key: format!("p:{}", policy.id),
                    to_key: target_key,
                    orientation: EdgeOrientation::Horizontal,
                    color: with_alpha(theme.outline_strong, 0.11),
                    width: 1.0,
                    dashed: false,
                    layer: 0,
                });
            }
        }
    }
}
