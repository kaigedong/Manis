use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, FontWeight, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, ParentElement, StatefulInteractiveElement, Styled, div,
    ease_out_quint, prelude::FluentBuilder as _, px,
};
use gpui_component::{Icon, IconName, tooltip::Tooltip};
use manis_core::NodeIdentity;

use super::super::{
    LayoutRegistry, NodesTreeFocus, PendingPolicyMemberEdit, PolicyMemberEditOp, PortSide,
    TREE_COL_LEFT_PAD, TREE_COL_RIGHT_PAD, card_port_tracker, port_dot, with_alpha,
};
use super::{
    NodesTreeRenderCtx, PolicyMemberAction, TreeNodeData, TreePolicyData,
    graph::{PolicyHighlightRole, policy_member_summary},
};
use crate::{
    app::{ManisApp, PolicySelectionRequest},
    components::{StatusTone, compact_latency_badge, region_code_badge, status_badge},
    localization::{Language, copy},
    theme::{MONO_FAMILY, Theme},
};

impl ManisApp {
    #[expect(
        clippy::too_many_lines,
        reason = "Single GPUI card builder with hover, pin, sub-policy switch, and dual ports"
    )]
    pub(super) fn nodes_tree_policy_card(
        index: usize,
        policy: &TreePolicyData,
        column_key: String,
        registry: LayoutRegistry,
        render_ctx: &NodesTreeRenderCtx<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let language = render_ctx.language;
        let theme = render_ctx.theme;
        let is_pinned = render_ctx.pinned_policy_id == Some(policy.id.as_str());
        let role = render_ctx.highlight.policy_roles.get(&policy.id).copied();
        let highlighted = role.is_some();
        let target_key = format!("p:{}", policy.id);

        let pinned_parent_switch = pinned_parent_switch_for_policy(policy, render_ctx);
        let member_action = policy_member_action_for_policy(index, policy, &target_key, render_ctx);

        let armed_edit =
            matching_armed_edit(render_ctx.pending_member_edit, member_action.as_ref());
        let is_hovered_target = render_ctx.hovered_member_target == Some(target_key.as_str());
        let show_member_control =
            member_action.is_some() && (armed_edit.is_some() || is_hovered_target);
        let dimmed = render_ctx.focus.is_some() && !highlighted && armed_edit.is_none();

        let (card_bg, card_border, port_accent) =
            policy_card_colors(armed_edit, role, show_member_control, theme);

        let role_badge: Option<(&'static str, gpui::Rgba, gpui::Rgba)> = if is_pinned {
            None
        } else {
            match role {
                Some(PolicyHighlightRole::ActiveChild) => Some((
                    language.localized(copy::topology::BADGE_ACTIVE_EXIT),
                    theme.action_on_primary,
                    theme.status_success,
                )),
                Some(PolicyHighlightRole::CandidateChild) if pinned_parent_switch.is_some() => {
                    Some((
                        language.localized(copy::topology::BADGE_SWITCH),
                        theme.action_on_primary,
                        theme.action_primary,
                    ))
                }
                Some(PolicyHighlightRole::Parent) => Some((
                    language.localized(copy::topology::BADGE_PARENT),
                    theme.route_trace,
                    theme.surface_elevated,
                )),
                _ => None,
            }
        };

        let exit_display = policy.current_exit.as_deref().map_or_else(
            || "—".to_owned(),
            |name| Self::policy_candidate_display_name(name).to_owned(),
        );
        let latency_color = theme.latency_color(policy.current_latency_ms);
        let latency_label = policy
            .current_latency_ms
            .map_or_else(|| "—".to_owned(), |ms| format!("{ms}ms"));

        let member_summary =
            policy_member_summary(policy, &render_ctx.policy_graph.name_to_idx, language);
        let show_left_port = render_ctx.policy_graph.has_incoming_policy[index];
        let show_right_port = !policy.members.is_empty();

        let hover_id = policy.id.clone();
        let hover_target_key = target_key.clone();
        let click_id = policy.id.clone();
        let selector = format!("tree-policy-{index}");
        let member_control = member_action.and_then(|action| {
            Self::nodes_tree_member_action_control(
                &format!("policy-{index}"),
                action,
                is_hovered_target,
                armed_edit.map(|pending| pending.animation_nonce),
                language,
                theme,
                cx,
            )
        });

        let card = div()
            .id(format!("tree-policy-card-{index}"))
            .debug_selector(move || selector)
            .relative()
            .w_full()
            .px(px(11.0))
            .py(px(8.5))
            .rounded(px(10.0))
            .bg(card_bg)
            .border_1()
            .border_color(card_border)
            .when(dimmed, |el| {
                el.opacity(if show_member_control { 0.94 } else { 0.28 })
            })
            .cursor_pointer()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if this.topology.pending_member_edit.take().is_some() {
                    this.topology.cancel_auto_scroll();
                    cx.notify();
                    return;
                }
                if let Some(request) = pinned_parent_switch.clone() {
                    this.topology.cancel_auto_scroll();
                    this.select_policy_node(request, cx);
                } else if matches!(
                    this.topology.pinned_nodes.as_ref(),
                    Some(NodesTreeFocus::Policy(current)) if current == &click_id
                ) {
                    this.topology.pinned_nodes = None;
                    this.topology.hovered_member_target = None;
                    this.topology.cancel_auto_scroll();
                    cx.notify();
                } else {
                    this.topology.pinned_nodes = Some(NodesTreeFocus::Policy(click_id.clone()));
                    this.topology.hovered_member_target = None;
                    this.start_nodes_tree_auto_scroll(&click_id, cx);
                    cx.notify();
                }
            }))
            .child(card_port_tracker(registry, target_key, column_key))
            // Left anchor port when referenced by an upstream policy group
            .when(show_left_port && !show_member_control, |el| {
                el.child(port_dot(
                    PortSide::Left,
                    if highlighted {
                        port_accent
                    } else {
                        theme.surface_elevated
                    },
                    port_accent,
                    highlighted,
                ))
            })
            // Title + optional pinned / role badge
            .child({
                let benchmark_group_id = policy.group_id.clone();
                let dblclick_hint = language.localized(copy::topology::DOUBLE_CLICK_TEST_LATENCY);
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id(format!("tree-policy-title-{index}"))
                            .debug_selector(move || format!("tree-policy-title-{index}"))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(13.0))
                            .line_height(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .tooltip(move |window, cx| {
                                Tooltip::new(dblclick_hint).build(window, cx)
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    if event.click_count >= 2 {
                                        cx.stop_propagation();
                                        this.start_policy_group_benchmark(&benchmark_group_id, cx);
                                    }
                                }),
                            )
                            .child(policy.name.clone()),
                    )
                    .when(is_pinned, |row| {
                        row.child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(3.0))
                                .px(px(6.0))
                                .h(px(18.0))
                                .rounded_full()
                                .bg(theme.action_primary)
                                .text_color(theme.action_on_primary)
                                .text_size(px(10.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(
                                    Icon::new(gpui_component_assets::IconName::Pin)
                                        .size(px(10.0))
                                        .text_color(theme.action_on_primary),
                                )
                                .child(language.localized(copy::topology::PINNED)),
                        )
                    })
                    .when_some(role_badge, |row, (label, fg, bg)| {
                        row.child(
                            div()
                                .flex_shrink_0()
                                .px(px(6.0))
                                .h(px(18.0))
                                .rounded_full()
                                .bg(bg)
                                .border_1()
                                .border_color(card_border)
                                .flex()
                                .items_center()
                                .text_size(px(10.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(fg)
                                .child(label),
                        )
                    })
            })
            // Strategy + member count
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(status_badge(
                        policy.strategy.clone(),
                        StatusTone::Neutral,
                        theme,
                    ))
                    .child(
                        div()
                            .font_family(MONO_FAMILY)
                            .text_size(px(11.0))
                            .text_color(theme.text_tertiary)
                            .child(member_summary),
                    ),
            )
            // Current exit chip
            .child(
                div()
                    .mt(px(2.0))
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(8.0))
                    .bg(theme.surface_low)
                    .border_1()
                    .border_color(theme.outline_subtle)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .min_w_0()
                            .flex_1()
                            .child(div().size(px(6.0)).rounded_full().flex_shrink_0().bg(
                                if policy.current_exit.is_some() {
                                    theme.status_success
                                } else {
                                    theme.text_tertiary
                                },
                            ))
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_primary)
                                    .child(exit_display),
                            ),
                    )
                    .child(if policy.is_testing {
                        Self::benchmark_latency_spinner(
                            format!("tree-policy-spinner-{index}"),
                            theme,
                        )
                        .into_any_element()
                    } else {
                        compact_latency_badge(
                            format!("tree-policy-latency-{index}"),
                            policy.current_latency_ms,
                            policy.current_latency_measured_at,
                            latency_label,
                            latency_color,
                            px(11.0),
                            language,
                        )
                        .into_any_element()
                    }),
            )
            // Right anchor port connecting to child policies or physical nodes
            .when(show_right_port, |el| {
                el.child(port_dot(
                    PortSide::Right,
                    if highlighted {
                        port_accent
                    } else {
                        theme.surface_elevated
                    },
                    port_accent,
                    highlighted,
                ))
            })
            // Left-edge hover `+` / `-` button or animated two-step confirm pill
            .when_some(member_control, ParentElement::child);

        div()
            .id(format!("tree-policy-slot-{index}"))
            .w_full()
            .pl(px(TREE_COL_LEFT_PAD))
            .pr(px(TREE_COL_RIGHT_PAD))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if handle_pinned_member_hover(this, &hover_target_key, *hovered, cx) {
                    return;
                }
                if this
                    .topology
                    .update_hovered_nodes(NodesTreeFocus::Policy(hover_id.clone()), *hovered)
                {
                    cx.notify();
                }
            }))
            .child(card)
            .into_any_element()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "Single GPUI node tile builder with highlight roles, switch, and membership +/-"
    )]
    pub(super) fn nodes_tree_node_card(
        index: usize,
        node: &TreeNodeData,
        column_key: String,
        registry: LayoutRegistry,
        render_ctx: &NodesTreeRenderCtx<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let language = render_ctx.language;
        let theme = render_ctx.theme;
        let target_key = format!("n:{}", node.name);
        let active_anywhere = render_ctx
            .policies
            .iter()
            .any(|policy| policy.current_exit.as_deref() == Some(node.name.as_str()));

        let (is_active_hl, is_member_hl, role_label) =
            node_card_highlight_role(node, active_anywhere, render_ctx);
        let member_action = policy_member_action_for_node(node, &target_key, render_ctx);

        let armed_edit =
            matching_armed_edit(render_ctx.pending_member_edit, member_action.as_ref());
        let is_hovered_target = render_ctx.hovered_member_target == Some(target_key.as_str());
        let show_member_control =
            member_action.is_some() && (armed_edit.is_some() || is_hovered_target);
        let dimmed =
            render_ctx.focus.is_some() && !is_active_hl && !is_member_hl && armed_edit.is_none();

        let (card_bg, card_border, port_fill, port_border) = node_card_colors(
            armed_edit,
            is_active_hl,
            is_member_hl,
            show_member_control,
            theme,
        );

        let pinned_switch = pinned_switch_for_node(node, render_ctx);
        let source_dot_color = match node.source_index % 3 {
            0 => theme.action_primary,
            1 => theme.route_trace,
            _ => theme.status_success,
        };
        let latency_color = theme.latency_color(node.latency_ms);
        let latency_label = node
            .latency_ms
            .map_or_else(|| "—".to_owned(), |ms| format!("{ms}ms"));

        let hover_name = node.name.clone();
        let benchmark_node_name = node.name.clone();
        let is_builtin_node =
            node.name.eq_ignore_ascii_case("DIRECT") || node.name.eq_ignore_ascii_case("REJECT");
        let ip_label = if node.name.eq_ignore_ascii_case("DIRECT") {
            language
                .localized(copy::topology::BUILTIN_DIRECT_LABEL)
                .to_owned()
        } else if node.name.eq_ignore_ascii_case("REJECT") {
            language
                .localized(copy::topology::BUILTIN_REJECT_LABEL)
                .to_owned()
        } else {
            node.exit_ip
                .as_deref()
                .map_or_else(|| "IP —".to_owned(), |ip| format!("IP {ip}"))
        };
        let dblclick_node_hint =
            language.localized(copy::topology::DOUBLE_CLICK_TEST_LATENCY_AND_IP);
        let hover_target_key = target_key.clone();
        let fallback_identity = node.identity.clone();
        let selector = format!("tree-node-{index}");
        let display_name = Self::policy_candidate_display_name(&node.name).to_owned();
        let member_control = member_action.and_then(|action| {
            Self::nodes_tree_member_action_control(
                &format!("node-{index}"),
                action,
                is_hovered_target,
                armed_edit.map(|pending| pending.animation_nonce),
                language,
                theme,
                cx,
            )
        });

        let card = div()
            .id(format!("tree-node-card-{index}"))
            .debug_selector(move || selector)
            .relative()
            .w_full()
            .px(px(10.0))
            .py(px(7.0))
            .rounded(px(9.0))
            .bg(card_bg)
            .border_1()
            .border_color(card_border)
            .when(dimmed, |el| {
                el.opacity(if show_member_control { 0.94 } else { 0.26 })
            })
            .cursor_pointer()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.topology.cancel_auto_scroll();
                if this.topology.pending_member_edit.take().is_some() {
                    cx.notify();
                    return;
                }
                if let Some(request) = pinned_switch.clone() {
                    this.select_policy_node(request, cx);
                } else if let Some(identity) = fallback_identity.clone() {
                    this.select_global_node(identity, cx);
                }
            }))
            .child(card_port_tracker(registry, target_key, column_key))
            .when(!show_member_control, |el| {
                el.child(port_dot(
                    PortSide::Left,
                    port_fill,
                    port_border,
                    is_active_hl || is_member_hl,
                ))
            })
            // Row 1: region badge + node name (double-click to benchmark) + optional role pill + active dot
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .min_w_0()
                    .child(region_code_badge(node.region.clone(), theme))
                    .child(
                        div()
                            .id(format!("tree-node-title-{index}"))
                            .debug_selector(move || format!("tree-node-title-{index}"))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .when(!is_builtin_node, |el| {
                                el.tooltip(move |window, cx| {
                                    Tooltip::new(dblclick_node_hint).build(window, cx)
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                        if event.click_count >= 2 {
                                            cx.stop_propagation();
                                            this.start_single_node_benchmark(
                                                &benchmark_node_name,
                                                cx,
                                            );
                                        }
                                    }),
                                )
                            })
                            .child(display_name),
                    )
                    .when_some(role_label, |row, label| {
                        let (fg, bg) = if is_active_hl {
                            (theme.action_on_primary, theme.status_success)
                        } else {
                            (theme.action_primary, theme.surface_elevated)
                        };
                        row.child(
                            div()
                                .flex_shrink_0()
                                .px(px(5.0))
                                .h(px(16.0))
                                .rounded(px(4.0))
                                .bg(bg)
                                .border_1()
                                .border_color(if is_active_hl {
                                    theme.status_success
                                } else {
                                    with_alpha(theme.action_primary, 0.32)
                                })
                                .flex()
                                .items_center()
                                .text_size(px(9.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(fg)
                                .child(label),
                        )
                    })
                    .child(div().size(px(6.0)).rounded_full().flex_shrink_0().bg(
                        if active_anywhere {
                            theme.status_success
                        } else {
                            with_alpha(theme.text_tertiary, 0.30)
                        },
                    )),
            )
            // Row 2: source dot + protocol on left, latency (or spinner) on right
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
                            .gap(px(5.0))
                            .min_w_0()
                            .child(
                                div()
                                    .size(px(5.0))
                                    .rounded_full()
                                    .flex_shrink_0()
                                    .bg(source_dot_color),
                            )
                            .child(
                                div()
                                    .font_family(MONO_FAMILY)
                                    .text_size(px(10.5))
                                    .text_color(theme.text_tertiary)
                                    .child(node.protocol.clone()),
                            ),
                    )
                    .child(if node.is_testing {
                        Self::benchmark_latency_spinner(format!("tree-node-spinner-{index}"), theme)
                            .into_any_element()
                    } else {
                        compact_latency_badge(
                            format!("tree-node-latency-{index}"),
                            node.latency_ms,
                            node.latency_measured_at,
                            latency_label,
                            latency_color,
                            px(11.0),
                            language,
                        )
                        .into_any_element()
                    }),
            )
            // Row 3: exit IP (uniform single line so virtualized uniform_list heights match)
            .child(
                div()
                    .w_full()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .font_family(MONO_FAMILY)
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .text_color(if node.exit_ip.is_some() {
                        theme.text_secondary
                    } else {
                        theme.text_tertiary
                    })
                    .child(ip_label),
            )
            // Left-edge hover `+` / `-` button or animated two-step confirm pill
            .when_some(member_control, ParentElement::child);

        div()
            .id(format!("tree-node-slot-{index}"))
            .w_full()
            .pl(px(TREE_COL_LEFT_PAD))
            .pr(px(TREE_COL_RIGHT_PAD))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if handle_pinned_member_hover(this, &hover_target_key, *hovered, cx) {
                    return;
                }
                if this
                    .topology
                    .update_hovered_nodes(NodesTreeFocus::Node(hover_name.clone()), *hovered)
                {
                    cx.notify();
                }
            }))
            .child(card)
            .into_any_element()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "Renders the left-edge +/- trigger and animated two-step confirmation pill"
    )]
    fn nodes_tree_member_action_control(
        id_suffix: &str,
        action: PolicyMemberAction,
        is_hovered_target: bool,
        armed_nonce: Option<u64>,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !is_hovered_target && armed_nonce.is_none() {
            return None;
        }

        if let Some(nonce) = armed_nonce {
            let (confirm_label, confirm_fill, confirm_hover, confirm_text, border_color) =
                match action.op {
                    PolicyMemberEditOp::Add => (
                        language.localized(copy::topology::CONFIRM_ADD),
                        theme.status_success,
                        with_alpha(theme.status_success, 0.86),
                        theme.action_on_primary,
                        theme.status_success,
                    ),
                    PolicyMemberEditOp::Remove => (
                        language.localized(copy::topology::CONFIRM_REMOVE),
                        theme.danger_fill,
                        theme.danger_hover,
                        theme.danger_on,
                        theme.danger_fill,
                    ),
                };

            let confirm_edit = PendingPolicyMemberEdit {
                parent_policy_id: action.parent_policy_id,
                parent_policy_name: action.parent_policy_name,
                target_key: action.target_key,
                target_label: action.target_label,
                member_identity: action.member_identity,
                op: action.op,
                animation_nonce: nonce,
            };
            let confirm_selector = format!("tree-member-confirm-{id_suffix}");
            let cancel_selector = format!("tree-member-cancel-{id_suffix}");
            let anim_id =
                gpui::SharedString::from(format!("tree-member-confirm-anim-{id_suffix}-{nonce}"));

            let pill = div()
                .id(format!("tree-member-confirm-pill-{id_suffix}"))
                .h(px(26.0))
                .p(px(2.0))
                .rounded_full()
                .bg(theme.surface_elevated)
                .border_1()
                .border_color(border_color)
                .shadow_sm()
                .flex()
                .items_center()
                .gap(px(3.0))
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .id(format!("tree-member-confirm-btn-{id_suffix}"))
                        .debug_selector(move || confirm_selector)
                        .h(px(20.0))
                        .px(px(8.0))
                        .rounded_full()
                        .bg(confirm_fill)
                        .hover(move |style| style.bg(confirm_hover))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(3.0))
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(confirm_text)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.commit_policy_member_edit(confirm_edit.clone(), cx);
                        }))
                        .child(Icon::new(IconName::Check).size(px(10.0)))
                        .child(confirm_label),
                )
                .child(
                    div()
                        .id(format!("tree-member-cancel-btn-{id_suffix}"))
                        .debug_selector(move || cancel_selector)
                        .size(px(20.0))
                        .rounded_full()
                        .bg(theme.surface_low)
                        .hover(move |style| style.bg(theme.surface_high))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(theme.text_secondary)
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.topology.pending_member_edit = None;
                            cx.notify();
                        }))
                        .child(Icon::new(IconName::Close).size(px(9.0))),
                )
                .with_animation(
                    anim_id,
                    Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                    |el, delta| el.opacity(0.25 + 0.75 * delta).ml(px(-8.0 * (1.0 - delta))),
                );

            return Some(
                div()
                    .absolute()
                    .left(px(-10.0))
                    .top(gpui::relative(0.5))
                    .mt(px(-13.0))
                    .child(pill)
                    .into_any_element(),
            );
        }

        let (fill, hover_fill, glyph_color) = match action.op {
            PolicyMemberEditOp::Add => (
                theme.status_success,
                with_alpha(theme.status_success, 0.86),
                theme.action_on_primary,
            ),
            PolicyMemberEditOp::Remove => (theme.danger_fill, theme.danger_hover, theme.danger_on),
        };
        let is_add = action.op == PolicyMemberEditOp::Add;
        let trigger_selector = format!("tree-member-trigger-{id_suffix}");

        let glyph = div()
            .relative()
            .size(px(10.0))
            .flex()
            .items_center()
            .justify_center()
            .child(div().w(px(9.0)).h(px(1.8)).rounded_full().bg(glyph_color))
            .when(is_add, |el| {
                el.child(
                    div()
                        .absolute()
                        .w(px(1.8))
                        .h(px(9.0))
                        .rounded_full()
                        .bg(glyph_color),
                )
            });

        Some(
            div()
                .id(format!("tree-member-trigger-btn-{id_suffix}"))
                .debug_selector(move || trigger_selector)
                .absolute()
                .left(px(-10.0))
                .top(gpui::relative(0.5))
                .mt(px(-10.0))
                .size(px(20.0))
                .rounded_full()
                .bg(fill)
                .hover(move |style| style.bg(hover_fill))
                .border_2()
                .border_color(theme.surface_elevated)
                .shadow_xs()
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.topology.cancel_auto_scroll();
                    this.topology.member_edit_nonce =
                        this.topology.member_edit_nonce.wrapping_add(1);
                    let nonce = this.topology.member_edit_nonce;
                    this.topology.pending_member_edit = Some(PendingPolicyMemberEdit {
                        parent_policy_id: action.parent_policy_id.clone(),
                        parent_policy_name: action.parent_policy_name.clone(),
                        target_key: action.target_key.clone(),
                        target_label: action.target_label.clone(),
                        member_identity: action.member_identity.clone(),
                        op: action.op,
                        animation_nonce: nonce,
                    });
                    cx.notify();
                }))
                .child(glyph)
                .into_any_element(),
        )
    }
}

fn handle_pinned_member_hover(
    this: &mut ManisApp,
    target_key: &str,
    hovered: bool,
    cx: &mut Context<ManisApp>,
) -> bool {
    if this.topology.pinned_nodes.is_none() {
        return false;
    }
    if hovered {
        if this.topology.hovered_member_target.as_deref() != Some(target_key) {
            this.topology.hovered_member_target = Some(target_key.to_owned());
            cx.notify();
        }
    } else if this.topology.hovered_member_target.as_deref() == Some(target_key) {
        this.topology.hovered_member_target = None;
        cx.notify();
    }
    true
}

fn matching_armed_edit<'a>(
    pending_member_edit: Option<&'a PendingPolicyMemberEdit>,
    member_action: Option<&PolicyMemberAction>,
) -> Option<&'a PendingPolicyMemberEdit> {
    pending_member_edit.filter(|pending| {
        member_action.is_some_and(|action| {
            pending.parent_policy_id == action.parent_policy_id
                && pending.target_key == action.target_key
        })
    })
}

fn pinned_parent_switch_for_policy(
    policy: &TreePolicyData,
    render_ctx: &NodesTreeRenderCtx<'_>,
) -> Option<PolicySelectionRequest> {
    let pid = render_ctx.pinned_policy_id?;
    if pid == policy.id {
        return None;
    }
    let parent = render_ctx.policies.iter().find(|p| p.id == pid)?;
    if !parent.allows_manual_selection {
        return None;
    }
    let (proxy_id, _) = parent
        .members
        .iter()
        .find(|(_, name)| name == &policy.name)?;
    Some(PolicySelectionRequest {
        group_id: parent.group_id.clone(),
        group_name: parent.name.clone(),
        node_id: proxy_id.clone(),
        node_name: policy.name.clone(),
    })
}

fn policy_member_action_for_policy(
    index: usize,
    policy: &TreePolicyData,
    target_key: &str,
    render_ctx: &NodesTreeRenderCtx<'_>,
) -> Option<PolicyMemberAction> {
    if !render_ctx.editing_enabled {
        return None;
    }
    let pid = render_ctx.pinned_policy_id?;
    let parent_idx = render_ctx.policies.iter().position(|p| p.id == pid)?;
    if render_ctx.policy_graph.layer_of[index] <= render_ctx.policy_graph.layer_of[parent_idx] {
        return None;
    }
    if render_ctx.policy_graph.ancestors_of[parent_idx].contains(&index) {
        return None;
    }
    let parent = &render_ctx.policies[parent_idx];
    let parent_managed_id = parent.managed_id.as_deref()?;
    let target_managed_id = policy.managed_id.as_deref()?;
    let member_identity =
        NodeIdentity::new(&format!("policy:{target_managed_id}"), &policy.name).ok()?;
    let is_direct_member = parent.members.iter().any(|(_, name)| name == &policy.name);
    let op = if is_direct_member {
        if parent.members.len() <= 1 {
            return None;
        }
        PolicyMemberEditOp::Remove
    } else {
        PolicyMemberEditOp::Add
    };
    Some(PolicyMemberAction {
        parent_policy_id: parent_managed_id.to_owned(),
        parent_policy_name: parent.name.clone(),
        target_key: target_key.to_owned(),
        target_label: policy.name.clone(),
        member_identity,
        op,
    })
}

fn policy_card_colors(
    armed_edit: Option<&PendingPolicyMemberEdit>,
    role: Option<PolicyHighlightRole>,
    show_member_control: bool,
    theme: Theme,
) -> (gpui::Rgba, gpui::Rgba, gpui::Rgba) {
    if let Some(armed) = armed_edit {
        return match armed.op {
            PolicyMemberEditOp::Add => (
                theme.status_success_soft,
                theme.status_success,
                theme.status_success,
            ),
            PolicyMemberEditOp::Remove => (
                theme.status_error_soft,
                theme.danger_fill,
                theme.danger_fill,
            ),
        };
    }
    match role {
        Some(PolicyHighlightRole::ActiveChild | PolicyHighlightRole::ActiveDescendant) => (
            theme.status_success_soft,
            theme.status_success,
            theme.status_success,
        ),
        Some(PolicyHighlightRole::Parent) => {
            (theme.route_soft, theme.route_trace, theme.route_trace)
        }
        Some(PolicyHighlightRole::Focused | PolicyHighlightRole::CandidateChild) => (
            theme.action_soft,
            theme.action_primary,
            theme.action_primary,
        ),
        None => (
            theme.surface_elevated,
            if show_member_control {
                theme.outline_strong
            } else {
                theme.outline_subtle
            },
            theme.outline_strong,
        ),
    }
}

fn node_card_highlight_role(
    node: &TreeNodeData,
    active_anywhere: bool,
    render_ctx: &NodesTreeRenderCtx<'_>,
) -> (bool, bool, Option<&'static str>) {
    let language = render_ctx.language;
    match render_ctx.focus {
        Some(NodesTreeFocus::Policy(policy_id)) => {
            let Some(policy) = render_ctx.policies.iter().find(|p| p.id == *policy_id) else {
                return (false, false, None);
            };
            if policy.current_exit.as_deref() == Some(node.name.as_str())
                || render_ctx.highlight.active_chain_nodes.contains(&node.name)
            {
                (
                    true,
                    false,
                    Some(language.localized(copy::topology::BADGE_ACTIVE_EXIT)),
                )
            } else if policy.members.iter().any(|(_, name)| name == &node.name) {
                let can_click_switch = render_ctx.pinned_policy_id == Some(policy.id.as_str())
                    && policy.allows_manual_selection;
                (
                    false,
                    true,
                    Some(language.localized(if can_click_switch {
                        copy::topology::BADGE_SWITCH
                    } else {
                        copy::topology::BADGE_CANDIDATE
                    })),
                )
            } else {
                (false, false, None)
            }
        }
        Some(NodesTreeFocus::Node(focused_name)) => {
            if focused_name == &node.name {
                (
                    active_anywhere,
                    !active_anywhere,
                    Some(language.localized(if active_anywhere {
                        copy::topology::BADGE_ACTIVE_NODE
                    } else {
                        copy::topology::BADGE_STANDBY
                    })),
                )
            } else {
                (false, false, None)
            }
        }
        None => (false, false, None),
    }
}

fn policy_member_action_for_node(
    node: &TreeNodeData,
    target_key: &str,
    render_ctx: &NodesTreeRenderCtx<'_>,
) -> Option<PolicyMemberAction> {
    if !render_ctx.editing_enabled {
        return None;
    }
    let pid = render_ctx.pinned_policy_id?;
    let parent = render_ctx.policies.iter().find(|p| p.id == pid)?;
    let parent_managed_id = parent.managed_id.as_deref()?;
    let member_identity = node.managed_identity.clone()?;
    let is_direct_member = parent.members.iter().any(|(_, name)| name == &node.name);
    let op = if is_direct_member {
        if parent.members.len() <= 1 {
            return None;
        }
        PolicyMemberEditOp::Remove
    } else {
        PolicyMemberEditOp::Add
    };
    Some(PolicyMemberAction {
        parent_policy_id: parent_managed_id.to_owned(),
        parent_policy_name: parent.name.clone(),
        target_key: target_key.to_owned(),
        target_label: ManisApp::policy_candidate_display_name(&node.name).to_owned(),
        member_identity,
        op,
    })
}

fn pinned_switch_for_node(
    node: &TreeNodeData,
    render_ctx: &NodesTreeRenderCtx<'_>,
) -> Option<PolicySelectionRequest> {
    let pid = render_ctx.pinned_policy_id?;
    let policy = render_ctx.policies.iter().find(|p| p.id == pid)?;
    if !policy.allows_manual_selection {
        return None;
    }
    let (proxy_id, _) = policy.members.iter().find(|(_, name)| name == &node.name)?;
    Some(PolicySelectionRequest {
        group_id: policy.group_id.clone(),
        group_name: policy.name.clone(),
        node_id: proxy_id.clone(),
        node_name: node.name.clone(),
    })
}

fn node_card_colors(
    armed_edit: Option<&PendingPolicyMemberEdit>,
    is_active_hl: bool,
    is_member_hl: bool,
    show_member_control: bool,
    theme: Theme,
) -> (gpui::Rgba, gpui::Rgba, gpui::Rgba, gpui::Rgba) {
    if let Some(armed) = armed_edit {
        return match armed.op {
            PolicyMemberEditOp::Add => (
                theme.status_success_soft,
                theme.status_success,
                theme.status_success,
                theme.status_success,
            ),
            PolicyMemberEditOp::Remove => (
                theme.status_error_soft,
                theme.danger_fill,
                theme.danger_fill,
                theme.danger_fill,
            ),
        };
    }
    if is_active_hl {
        (
            theme.status_success_soft,
            theme.status_success,
            theme.status_success,
            theme.status_success,
        )
    } else if is_member_hl {
        (
            theme.action_soft,
            theme.action_primary,
            theme.action_primary,
            theme.action_primary,
        )
    } else {
        (
            theme.surface_elevated,
            if show_member_control {
                theme.outline_strong
            } else {
                theme.outline_subtle
            },
            theme.surface_elevated,
            theme.outline_strong,
        )
    }
}
