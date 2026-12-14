use gpui::{
    AnyElement, Context, Div, InteractiveElement, IntoElement, ParentElement, Pixels, Stateful,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use manis_core::{NodeIdentity, PolicyGroupId, ProxyId, WindowSizeClass};

use super::{
    LayoutRegistry, NodesTreeFocus, PendingPolicyMemberEdit, PolicyMemberEditOp,
    ScrollableTreeColumn, TREE_COL_LEFT_PAD, TREE_COL_RIGHT_PAD, build_column_auto_scroll_track,
    col_tag, new_layout_registry, paint_edges_canvas, scrollable_tree_column,
    scrollable_virtual_tree_column,
};
use crate::{
    app::ManisApp,
    components::card_surface,
    localization::{Language, copy},
    theme::{Space, Theme},
};

mod cards;
mod data;
mod graph;
mod inspector;

use graph::{
    NodesTreeHighlight, PolicyGraph, build_nodes_tree_edges, build_policy_graph,
    compute_nodes_tree_highlight,
};
use inspector::{NodesColHeaderView, NodesTreeInspectorView};

const NODES_TREE_VIRTUAL_THRESHOLD: usize = 64;

pub(super) struct TreePolicyData {
    pub(super) id: String,
    pub(super) managed_id: Option<String>,
    pub(super) group_id: PolicyGroupId,
    pub(super) name: String,
    pub(super) strategy: String,
    pub(super) allows_manual_selection: bool,
    pub(super) current_exit: Option<String>,
    pub(super) current_latency_ms: Option<u64>,
    pub(super) current_latency_measured_at: Option<u64>,
    pub(super) is_testing: bool,
    pub(super) members: Vec<(ProxyId, String)>,
}

pub(super) struct TreeNodeData {
    pub(super) name: String,
    pub(super) region: String,
    pub(super) protocol: String,
    pub(super) latency_ms: Option<u64>,
    pub(super) latency_measured_at: Option<u64>,
    pub(super) exit_ip: Option<String>,
    pub(super) is_testing: bool,
    pub(super) source_id: String,
    pub(super) source_index: usize,
    pub(super) identity: Option<NodeIdentity>,
    pub(super) managed_identity: Option<NodeIdentity>,
}

#[derive(Clone)]
pub(super) struct PolicyMemberAction {
    pub(super) parent_policy_id: String,
    pub(super) parent_policy_name: String,
    pub(super) target_key: String,
    pub(super) target_label: String,
    pub(super) member_identity: NodeIdentity,
    pub(super) op: PolicyMemberEditOp,
}

pub(super) struct TreeSourceChip {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) count: usize,
    pub(super) color_index: usize,
}

#[derive(Clone, Copy)]
struct NodesTreeRenderCtx<'a> {
    policies: &'a [TreePolicyData],
    policy_graph: &'a PolicyGraph,
    focus: Option<&'a NodesTreeFocus>,
    highlight: &'a NodesTreeHighlight,
    pinned_policy_id: Option<&'a str>,
    hovered_member_target: Option<&'a str>,
    pending_member_edit: Option<&'a PendingPolicyMemberEdit>,
    editing_enabled: bool,
    language: Language,
    theme: Theme,
}

struct NodesColumnBuild<'a> {
    all_nodes: Vec<TreeNodeData>,
    source_chips: &'a [TreeSourceChip],
    active_filter: Option<&'a str>,
    nodes_col_number: usize,
    col_min_width: Option<Pixels>,
    compact: bool,
    registry: LayoutRegistry,
}

struct OwnedNodesColumnContext {
    policies: Vec<TreePolicyData>,
    policy_graph: PolicyGraph,
    focus: Option<NodesTreeFocus>,
    highlight: NodesTreeHighlight,
    pinned_policy_id: Option<String>,
    editing_enabled: bool,
    language: Language,
    theme: Theme,
}

impl ManisApp {
    /// Horizontal policy-to-nodes tree workspace: policy hierarchy columns on the left,
    /// unobstructed cubic Bézier bays between tiers, and all physical nodes on the right.
    /// Every column scrolls vertically on its own so dense tiers scroll without moving peers.
    pub(in crate::app) fn nodes_tree_workspace(
        &self,
        theme: Theme,
        size_class: WindowSizeClass,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let compact = size_class == WindowSizeClass::Compact;
        let language = self.language();
        let (policies, all_nodes, source_chips) = self.collect_nodes_tree_data(language);

        let focus = self.topology.active_nodes_focus().cloned();
        let pinned_policy_id = match self.topology.pinned_nodes.as_ref() {
            Some(NodesTreeFocus::Policy(id)) => Some(id.clone()),
            _ => None,
        };

        let inspector = self.nodes_tree_inspector(
            NodesTreeInspectorView {
                policies: &policies,
                all_nodes: &all_nodes,
                focus: focus.as_ref(),
                pinned_policy_id: pinned_policy_id.as_deref(),
            },
            language,
            theme,
            cx,
        );

        if policies.is_empty() && all_nodes.is_empty() {
            return self.nodes_tree_empty_shell(inspector, compact, language, theme, cx);
        }

        let active_filter = self
            .topology
            .node_source_filter
            .as_deref()
            .filter(|id| source_chips.iter().any(|chip| chip.id == *id));
        let visible_nodes: Vec<&TreeNodeData> = match active_filter {
            Some(filter_id) => all_nodes
                .iter()
                .filter(|node| node.source_id == filter_id)
                .collect(),
            None => all_nodes.iter().collect(),
        };

        let registry = new_layout_registry();
        self.topology.replace_nodes_layout(registry.clone());
        let policy_graph = build_policy_graph(&policies);
        let highlight = compute_nodes_tree_highlight(&policies, &policy_graph, focus.as_ref());
        let dense_mode = visible_nodes.len() > 10;
        let editing_enabled =
            !self.configuration_transfer.active && !self.managed_policies.mutation_state.is_busy();
        let render_ctx = NodesTreeRenderCtx {
            policies: &policies,
            policy_graph: &policy_graph,
            focus: focus.as_ref(),
            highlight: &highlight,
            pinned_policy_id: pinned_policy_id.as_deref(),
            hovered_member_target: self.topology.hovered_member_target.as_deref(),
            pending_member_edit: self.topology.pending_member_edit.as_ref(),
            editing_enabled,
            language,
            theme,
        };
        let (bg_edges, fg_edges) = build_nodes_tree_edges(&visible_nodes, dense_mode, &render_ctx);
        drop(visible_nodes);

        let policy_layer_count = policy_graph.layers.len().max(1);
        let total_cols = policy_layer_count + 1;
        let bay_width = nodes_bay_width(compact, total_cols);
        let col_min_width = (total_cols >= 4).then_some(px(210.0));

        let mut flow_inner =
            build_nodes_flow_container(total_cols, paint_edges_canvas(registry.clone(), bg_edges));
        flow_inner = self.append_policy_columns(
            flow_inner,
            bay_width,
            col_min_width,
            &registry,
            &render_ctx,
            cx,
        );
        flow_inner = flow_inner.child(div().w(bay_width).flex_shrink_0());

        let nodes_column = self.build_nodes_column(
            NodesColumnBuild {
                all_nodes,
                source_chips: &source_chips,
                active_filter,
                nodes_col_number: policy_layer_count + 1,
                col_min_width,
                compact,
                registry: registry.clone(),
            },
            OwnedNodesColumnContext {
                policies,
                policy_graph,
                focus,
                highlight,
                pinned_policy_id,
                editing_enabled,
                language,
                theme,
            },
            cx,
        );

        flow_inner = flow_inner
            .child(nodes_column)
            .when(!fg_edges.is_empty(), |inner| {
                inner.child(paint_edges_canvas(registry, fg_edges))
            });

        self.nodes_tree_workspace_shell(inspector, flow_inner, total_cols, compact, theme, cx)
    }

    fn nodes_tree_workspace_shell(
        &self,
        inspector: Stateful<Div>,
        flow_inner: Div,
        total_cols: usize,
        compact: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let canvas_body: AnyElement = if total_cols >= 4 {
            div()
                .id("nodes-tree-hscroll")
                .size_full()
                .min_h_0()
                .overflow_x_scroll()
                .track_scroll(&self.topology.nodes_horizontal_scroll)
                .child(flow_inner)
                .into_any_element()
        } else {
            flow_inner.into_any_element()
        };

        let canvas_card = card_surface(theme)
            .id("nodes-tree-canvas")
            .debug_selector(|| "nodes-tree-canvas".to_owned())
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .p(px(14.0))
            .flex()
            .flex_col()
            .on_click(cx.listener(|this, _, _, cx| {
                this.topology.cancel_auto_scroll();
                let cleared_pending = this.topology.pending_member_edit.take().is_some();
                let cleared_pin = if cleared_pending {
                    false
                } else {
                    this.topology.pinned_nodes.take().is_some()
                };
                if cleared_pin {
                    this.topology.hovered_member_target = None;
                }
                if cleared_pending || cleared_pin {
                    cx.notify();
                }
            }))
            .child(canvas_body);

        let horizontal_pad = if compact { px(12.0) } else { px(24.0) };
        div()
            .id("nodes-tree-workspace")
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

    fn nodes_tree_empty_shell(
        &self,
        inspector: Stateful<Div>,
        compact: bool,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id("nodes-tree-empty-shell")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                crate::smooth_scroll::smooth_vertical_scroll(
                    "nodes-tree-empty-viewport",
                    div()
                        .id("nodes-tree-empty")
                        .size_full()
                        .px(if compact { px(12.0) } else { px(24.0) })
                        .py(Space::Lg.px())
                        .flex()
                        .flex_col()
                        .gap(Space::Lg.px())
                        .child(inspector)
                        .child(self.empty_policy_content(language, theme))
                        .child(Self::node_empty_state(compact, language, theme, cx)),
                )
                .scrollbar(false)
                .flex_1()
                .min_h_0()
                .w_full(),
            )
    }

    fn append_policy_columns(
        &self,
        mut flow_inner: Div,
        bay_width: Pixels,
        col_min_width: Option<Pixels>,
        registry: &LayoutRegistry,
        render_ctx: &NodesTreeRenderCtx<'_>,
        cx: &mut Context<Self>,
    ) -> Div {
        let language = render_ctx.language;
        let theme = render_ctx.theme;
        if render_ctx.policies.is_empty() {
            let empty_policy_col = div()
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_shrink_0()
                        .pl(px(12.0))
                        .pr(px(8.0))
                        .pb(px(8.0))
                        .border_b_1()
                        .border_color(theme.outline_subtle)
                        .child(col_tag(
                            copy::topology::policy_groups_column(language, 1, 0),
                            theme.action_primary,
                            theme.action_soft,
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .pt(Space::Md.px())
                        .child(self.empty_policy_content(language, theme)),
                );
            return flow_inner.child(empty_policy_col);
        }

        let policy_layer_count = render_ctx.policy_graph.layers.len().max(1);
        for (layer_idx, policy_indices) in render_ctx.policy_graph.layers.iter().enumerate() {
            if layer_idx > 0 {
                flow_inner = flow_inner.child(div().w(bay_width).flex_shrink_0());
            }
            let col_number = layer_idx + 1;
            let (col_label, tag_text, tag_fill) = if policy_layer_count == 1 {
                (
                    copy::topology::policy_groups_column(language, 1, render_ctx.policies.len()),
                    theme.action_primary,
                    theme.action_soft,
                )
            } else if layer_idx + 1 < policy_layer_count {
                (
                    copy::topology::composite_policies_column(
                        language,
                        col_number,
                        policy_indices.len(),
                    ),
                    theme.route_trace,
                    theme.route_soft,
                )
            } else {
                (
                    copy::topology::policy_groups_column(
                        language,
                        col_number,
                        policy_indices.len(),
                    ),
                    theme.action_primary,
                    theme.action_soft,
                )
            };

            let col_key = format!("col:policy:{layer_idx}");
            let layer_cards = policy_indices
                .iter()
                .map(|&policy_idx| {
                    Self::nodes_tree_policy_card(
                        policy_idx,
                        &render_ctx.policies[policy_idx],
                        col_key.clone(),
                        registry.clone(),
                        render_ctx,
                        cx,
                    )
                })
                .collect::<Vec<_>>();

            let scroll_handle = self.topology.nodes_policy_col_scroll(layer_idx);
            flow_inner = flow_inner.child(scrollable_tree_column(
                ScrollableTreeColumn {
                    scroll_id: format!("nodes-tree-col-policy-{layer_idx}-scroll").into(),
                    column_key: col_key,
                    header: col_tag(col_label, tag_text, tag_fill).into_any_element(),
                    cards: layer_cards,
                    card_gap: px(6.0),
                    scroll_handle: &scroll_handle,
                    registry: registry.clone(),
                    min_width: col_min_width,
                    card_horizontal_padding: false,
                },
                theme,
            ));
        }
        flow_inner
    }

    fn build_nodes_column(
        &self,
        build: NodesColumnBuild<'_>,
        owned_ctx: OwnedNodesColumnContext,
        cx: &mut Context<Self>,
    ) -> Div {
        let NodesColumnBuild {
            all_nodes,
            source_chips,
            active_filter,
            nodes_col_number,
            col_min_width,
            compact,
            registry,
        } = build;
        let total_count = all_nodes.len();
        let owned_visible_nodes: Vec<TreeNodeData> = match active_filter {
            Some(filter_id) => all_nodes
                .into_iter()
                .filter(|node| node.source_id == filter_id)
                .collect(),
            None => all_nodes,
        };
        let visible_count = owned_visible_nodes.len();
        let nodes_col_key = "col:nodes".to_owned();
        let nodes_col_header = Self::nodes_tree_nodes_col_header(
            NodesColHeaderView {
                col_number: nodes_col_number,
                visible_count,
                total_count,
                source_chips,
                active_filter,
            },
            owned_ctx.language,
            owned_ctx.theme,
            cx,
        )
        .into_any_element();

        if visible_count > NODES_TREE_VIRTUAL_THRESHOLD {
            return self.build_virtual_nodes_column(
                owned_visible_nodes,
                (nodes_col_key, nodes_col_header, col_min_width),
                registry,
                owned_ctx,
                cx,
            );
        }

        let render_ctx = NodesTreeRenderCtx {
            policies: &owned_ctx.policies,
            policy_graph: &owned_ctx.policy_graph,
            focus: owned_ctx.focus.as_ref(),
            highlight: &owned_ctx.highlight,
            pinned_policy_id: owned_ctx.pinned_policy_id.as_deref(),
            hovered_member_target: self.topology.hovered_member_target.as_deref(),
            pending_member_edit: self.topology.pending_member_edit.as_ref(),
            editing_enabled: owned_ctx.editing_enabled,
            language: owned_ctx.language,
            theme: owned_ctx.theme,
        };
        let node_cards: Vec<AnyElement> = if owned_visible_nodes.is_empty() {
            vec![
                div()
                    .pl(px(TREE_COL_LEFT_PAD))
                    .pr(px(TREE_COL_RIGHT_PAD))
                    .py(Space::Lg.px())
                    .child(Self::node_empty_state(
                        compact,
                        owned_ctx.language,
                        owned_ctx.theme,
                        cx,
                    ))
                    .into_any_element(),
            ]
        } else {
            owned_visible_nodes
                .iter()
                .enumerate()
                .map(|(index, node)| {
                    Self::nodes_tree_node_card(
                        index,
                        node,
                        nodes_col_key.clone(),
                        registry.clone(),
                        &render_ctx,
                        cx,
                    )
                })
                .collect()
        };
        scrollable_tree_column(
            ScrollableTreeColumn {
                scroll_id: "nodes-tree-col-nodes-scroll".into(),
                column_key: nodes_col_key,
                header: nodes_col_header,
                cards: node_cards,
                card_gap: px(5.0),
                scroll_handle: &self.topology.nodes_leaf_col_scroll,
                registry,
                min_width: col_min_width,
                card_horizontal_padding: false,
            },
            owned_ctx.theme,
        )
    }

    fn build_virtual_nodes_column(
        &self,
        owned_visible_nodes: Vec<TreeNodeData>,
        (nodes_col_key, nodes_col_header, col_min_width): (String, AnyElement, Option<Pixels>),
        registry: LayoutRegistry,
        owned_ctx: OwnedNodesColumnContext,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = owned_ctx.theme;
        let nodes_col_key_for_list = nodes_col_key.clone();
        let registry_for_list = registry.clone();
        let virtual_list = gpui::uniform_list(
            "nodes-tree-col-nodes-scroll",
            owned_visible_nodes.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let render_ctx = NodesTreeRenderCtx {
                    policies: &owned_ctx.policies,
                    policy_graph: &owned_ctx.policy_graph,
                    focus: owned_ctx.focus.as_ref(),
                    highlight: &owned_ctx.highlight,
                    pinned_policy_id: owned_ctx.pinned_policy_id.as_deref(),
                    hovered_member_target: this.topology.hovered_member_target.as_deref(),
                    pending_member_edit: this.topology.pending_member_edit.as_ref(),
                    editing_enabled: owned_ctx.editing_enabled,
                    language: owned_ctx.language,
                    theme: owned_ctx.theme,
                };
                let mut items = Vec::with_capacity(range.len());
                for index in range {
                    let Some(node) = owned_visible_nodes.get(index) else {
                        continue;
                    };
                    items.push(div().w_full().pb(px(5.0)).child(Self::nodes_tree_node_card(
                        index,
                        node,
                        nodes_col_key_for_list.clone(),
                        registry_for_list.clone(),
                        &render_ctx,
                        cx,
                    )));
                }
                items
            }),
        )
        .debug_selector(|| "nodes-tree-col-nodes-scroll".to_owned());
        let virtual_body = crate::smooth_scroll::smooth_uniform_list_viewport(
            "nodes-tree-col-nodes-viewport",
            &self.topology.nodes_leaf_uniform_scroll,
            virtual_list,
        )
        .bounce(false)
        .scrollbar(false)
        .size_full()
        .into_any_element();
        scrollable_virtual_tree_column(
            nodes_col_key,
            nodes_col_header,
            virtual_body,
            registry,
            col_min_width,
            theme,
        )
    }

    pub(super) fn start_nodes_tree_auto_scroll(&mut self, policy_id: &str, cx: &mut Context<Self>) {
        let layout_registry = self.topology.nodes_layout();
        let layout = layout_registry.borrow();
        let language = self.language();
        let (policies, all_nodes, source_chips) = self.collect_nodes_tree_data(language);
        let Some(focused_idx) = policies.iter().position(|policy| policy.id == policy_id) else {
            drop(layout);
            self.topology.cancel_auto_scroll();
            return;
        };

        let policy_graph = build_policy_graph(&policies);
        let focused_layer = policy_graph.layer_of[focused_idx];
        let focus = NodesTreeFocus::Policy(policy_id.to_owned());
        let highlight = compute_nodes_tree_highlight(&policies, &policy_graph, Some(&focus));
        let focused_policy = &policies[focused_idx];

        let mut tracks = Vec::new();
        for (layer_idx, policy_indices) in policy_graph.layers.iter().enumerate() {
            if layer_idx == focused_layer {
                continue;
            }
            let col_key = format!("col:policy:{layer_idx}");
            let Some(viewport) = layout.viewport(&col_key) else {
                continue;
            };
            let active_bounds: Vec<_> = policy_indices
                .iter()
                .filter_map(|&p_idx| {
                    let candidate = &policies[p_idx];
                    highlight
                        .policy_roles
                        .contains_key(&candidate.id)
                        .then(|| layout.port_bounds(&format!("p:{}", candidate.id)))
                        .flatten()
                })
                .collect();
            if let Some(track) = build_column_auto_scroll_track(
                self.topology.nodes_policy_col_scroll(layer_idx),
                viewport,
                &active_bounds,
            ) {
                tracks.push(track);
            }
        }

        if let Some(viewport) = layout.viewport("col:nodes") {
            let active_filter = self
                .topology
                .node_source_filter
                .as_deref()
                .filter(|id| source_chips.iter().any(|chip| chip.id == *id));
            let active_bounds: Vec<_> = all_nodes
                .iter()
                .filter(|node| active_filter.is_none_or(|filter_id| node.source_id == filter_id))
                .filter(|node| {
                    focused_policy
                        .members
                        .iter()
                        .any(|(_, name)| name == &node.name)
                        || highlight.active_chain_nodes.contains(&node.name)
                })
                .filter_map(|node| layout.port_bounds(&format!("n:{}", node.name)))
                .collect();
            if let Some(track) = build_column_auto_scroll_track(
                self.topology.nodes_leaf_col_scroll.clone(),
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

fn nodes_bay_width(compact: bool, total_cols: usize) -> Pixels {
    if compact {
        px(28.0)
    } else if total_cols >= 3 {
        px(40.0)
    } else {
        px(52.0)
    }
}

fn build_nodes_flow_container(total_cols: usize, bg_canvas: AnyElement) -> Div {
    let flow = div()
        .relative()
        .h_full()
        .min_h_0()
        .flex()
        .items_stretch()
        .child(bg_canvas);
    if total_cols >= 4 {
        let cols = f32::from(u16::try_from(total_cols).unwrap_or(u16::MAX));
        let min_total = cols * 220.0 + (cols - 1.0) * 40.0;
        flow.w_full().min_w(px(min_total))
    } else {
        flow.w_full()
    }
}
