use gpui::{AppContext as _, Modifiers};
use manis_core::{ManagedPolicyGroup, ManagedPolicyStrategy, PrimaryWorkspace};

use super::{NodesTreeFocus, WorkspaceViewMode};
use crate::{
    app::ManisApp,
    manual_rule::{ManualRule, ManualRuleKind},
    mihomo::{LoadedProvider, LoadedProviderNode, LocalRoutingRuleGroup},
};

fn tree_fixture() -> ManisApp {
    let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:1");
    app.source_providers = vec![LoadedProvider {
        name: "CloudEdge".to_owned(),
        vehicle_type: Some("HTTP".to_owned()),
        nodes: vec![
            LoadedProviderNode {
                name: "香港 HK-01".to_owned(),
                protocol: "Hysteria2".to_owned(),
                latency_label: Some("38 ms".to_owned()),
                alive: Some(true),
            },
            LoadedProviderNode {
                name: "新加坡 SG-02".to_owned(),
                protocol: "VLESS".to_owned(),
                latency_label: Some("54 ms".to_owned()),
                alive: Some(true),
            },
            LoadedProviderNode {
                name: "日本 JP-03".to_owned(),
                protocol: "Trojan".to_owned(),
                latency_label: Some("67 ms".to_owned()),
                alive: Some(true),
            },
        ],
    }];
    let mut g1 = ManagedPolicyGroup::new("ai", "AI 自动选择").expect("policy");
    g1.strategy = ManagedPolicyStrategy::Manual;
    let mut g2 = ManagedPolicyGroup::new("media", "流媒体与视频").expect("policy");
    g2.strategy = ManagedPolicyStrategy::LowestLatency;
    app.managed_policies.groups = vec![g1, g2];
    app.managed_policies
        .node_selections
        .set_policy_target("AI 自动选择", "新加坡 SG-02")
        .expect("selection");
    app.managed_policies
        .node_selections
        .set_policy_target("流媒体与视频", "香港 HK-01")
        .expect("selection");
    app.local_rule_groups = vec![LocalRoutingRuleGroup {
        id: "ai-rules".to_owned(),
        name: "AI 与模型接口".to_owned(),
        target_policy: manis_profile::Name::parse("AI 自动选择").expect("target"),
        enabled: true,
        rules: vec![
            ManualRule::parse(ManualRuleKind::HostSuffix, "openai.com", "AI 自动选择")
                .expect("rule"),
        ],
    }];
    app.manual_rules =
        vec![ManualRule::parse(ManualRuleKind::GeoIp, "CN", "DIRECT").expect("direct rule")];
    app
}

#[gpui::test]
fn nodes_tree_renders_two_tiers_switches_views_and_pins_policy_exit(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    let mut app = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| tree_fixture());
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");
    cx.update(|window, cx| window.draw(cx).clear(cx));

    // Default view is the interactive policy-to-node tree.
    assert!(cx.debug_bounds("workspace-view-switch").is_some());
    let policy_bounds = cx
        .debug_bounds("tree-policy-0")
        .expect("policy card in Column 1");
    let node_bounds = cx
        .debug_bounds("tree-node-0")
        .expect("node card in Column 2");
    assert!(
        policy_bounds.right() + gpui::px(32.0) <= node_bounds.origin.x,
        "unobstructed horizontal Bézier bay separates Policy column from Nodes column"
    );

    // Pin policy 0 ("AI 自动选择"), then click node 0 ("香港 HK-01") to switch its exit.
    cx.simulate_click(policy_bounds.center(), Modifiers::none());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    app.read_with(cx, |app, _| {
        assert_eq!(
            app.topology.pinned_nodes,
            Some(NodesTreeFocus::Policy("ai".to_owned()))
        );
    });
    let node_click_target = cx.debug_bounds("tree-node-0").expect("node 0").center();
    cx.simulate_click(node_click_target, Modifiers::none());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    app.read_with(cx, |app, _| {
        assert_eq!(
            app.managed_policies
                .node_selections
                .policy_target("AI 自动选择"),
            Some("香港 HK-01")
        );
    });

    // One-click icon switches to preserved List view and back to Tree view.
    let list_btn = cx
        .debug_bounds("view-mode-list")
        .expect("list view icon button");
    cx.simulate_click(list_btn.center(), Modifiers::none());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    app.read_with(cx, |app, _| {
        assert_eq!(app.topology.nodes_view, WorkspaceViewMode::List);
    });
    assert!(cx.debug_bounds("node-policies-section").is_some());
    assert!(cx.debug_bounds("nodes-tree-canvas").is_none());

    let tree_btn = cx
        .debug_bounds("view-mode-tree")
        .expect("tree view icon button");
    cx.simulate_click(tree_btn.center(), Modifiers::none());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    app.read_with(cx, |app, _| {
        assert_eq!(app.topology.nodes_view, WorkspaceViewMode::Tree);
    });
    assert!(cx.debug_bounds("nodes-tree-canvas").is_some());
}

#[gpui::test]
fn rules_tree_renders_three_columns_and_toggles_back_to_pipeline(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    let mut app = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut fixture = tree_fixture();
            fixture.primary_workspace = PrimaryWorkspace::RoutingRules;
            fixture
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let rule_bounds = cx
        .debug_bounds("tree-rule-0")
        .expect("rule card in Column 1");
    let policy_bounds = cx
        .debug_bounds("tree-rule-policy-0")
        .expect("policy card in Column 2");
    let exit_bounds = cx
        .debug_bounds("tree-rule-exit-0")
        .expect("active exit card in Column 3");
    assert!(
        rule_bounds.right() < policy_bounds.origin.x
            && policy_bounds.right() < exit_bounds.origin.x,
        "rules flow strictly left-to-right across three columns"
    );

    let list_btn = cx
        .debug_bounds("view-mode-list")
        .expect("list view icon button");
    cx.simulate_click(list_btn.center(), Modifiers::none());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    app.read_with(cx, |app, _| {
        assert_eq!(app.topology.rules_view, WorkspaceViewMode::List);
    });
    assert!(cx.debug_bounds("routing-rule-fallback").is_some());
    assert!(cx.debug_bounds("rules-tree-canvas").is_none());
}

#[gpui::test]
#[expect(
    clippy::too_many_lines,
    reason = "Verifies horizontal fit, canvas containment, and vertical scrolling for both dense nodes and tall rules trees"
)]
fn dense_54_nodes_and_15_manual_rules_fit_without_horizontal_overflow(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(crate::init);
    let mut app = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut fixture = ManisApp::with_fixture_controller("http://127.0.0.1:1");
            fixture.source_providers = vec![LoadedProvider {
                name: "CloudEdge".to_owned(),
                vehicle_type: Some("HTTP".to_owned()),
                nodes: (1..=54)
                    .map(|index| LoadedProviderNode {
                        name: format!("HK {index:02}"),
                        protocol: "Trojan".to_owned(),
                        latency_label: Some(format!("{} ms", 40 + (index % 80))),
                        alive: Some(true),
                    })
                    .collect(),
            }];
            fixture.managed_policies.groups = ["Sozenth", "机场专线", "香港", "JP", "US"]
                .into_iter()
                .enumerate()
                .map(|(idx, name)| {
                    ManagedPolicyGroup::new(&format!("p{idx}"), name).expect("policy")
                })
                .collect();
            fixture.manual_rules = (0..15)
                .map(|index| {
                    let target = match index % 3 {
                        0 => "DIRECT",
                        1 => "香港",
                        _ => "JP",
                    };
                    ManualRule::parse(
                        ManualRuleKind::HostSuffix,
                        &format!("service-{index}.example.com"),
                        target,
                    )
                    .expect("manual rule")
                })
                .collect();
            fixture
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let canvas = cx
        .debug_bounds("nodes-tree-canvas")
        .expect("nodes tree canvas");
    let policy0_before = cx
        .debug_bounds("tree-policy-0")
        .expect("1st policy card visible");
    let last_policy = cx
        .debug_bounds("tree-policy-4")
        .expect("5th policy card visible");
    let node0_before = cx
        .debug_bounds("tree-node-0")
        .expect("1st node card visible");
    let last_node = cx
        .debug_bounds("tree-node-53")
        .expect("54th node card laid out");
    assert!(
        last_policy.right() <= canvas.right(),
        "all 5 policy groups fit within the canvas width"
    );
    assert!(
        last_policy.right() < node0_before.origin.x,
        "policies column sits to the left of the nodes column"
    );
    assert!(
        last_node.right() <= canvas.right(),
        "all 54 node cards fit within the nodes column width"
    );
    let nodes_col_max = app.read_with(cx, |app, _| app.topology.nodes_leaf_col_scroll.max_offset());
    assert!(
        nodes_col_max.y > gpui::px(0.0),
        "54-node column must scroll vertically on its own"
    );
    // Mouse-wheel scrolling over the nodes column must move only node cards and leave the
    // policy column completely stationary.
    cx.simulate_event(gpui::ScrollEvent {
        position: node0_before.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.0), gpui::px(-180.0))),
        ..Default::default()
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let policy0_after = cx
        .debug_bounds("tree-policy-0")
        .expect("1st policy card after nodes scroll");
    let node0_after = cx
        .debug_bounds("tree-node-0")
        .expect("1st node card after nodes scroll");
    assert!(
        node0_after.origin.y < policy0_before.origin.y
            && node0_after.origin.y < node0_before.origin.y,
        "scrolling the nodes column moves node cards vertically"
    );
    assert_eq!(
        policy0_after.origin.y, policy0_before.origin.y,
        "scrolling the nodes column must not move the policy column"
    );

    // Switch to RoutingRules: 15 manual rules collapse by default into 1 Manual Rules group
    // + FINAL = 2 top-level cards.
    cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.primary_workspace = PrimaryWorkspace::RoutingRules;
            cx.notify();
        });
        window.draw(cx).clear(cx);
    });
    assert!(cx.debug_bounds("tree-rule-0").is_some());
    assert!(cx.debug_bounds("tree-rule-manual-toggle").is_some());
    assert!(
        cx.debug_bounds("tree-manual-rule-0").is_none(),
        "Manual Rules group starts collapsed by default"
    );
    let final_rule = cx.debug_bounds("tree-rule-1").expect("FINAL rule visible");
    let rules_canvas = cx
        .debug_bounds("rules-tree-canvas")
        .expect("rules tree canvas");
    assert!(
        final_rule.bottom() <= rules_canvas.bottom(),
        "collapsed manual group + FINAL fit comfortably inside rules-tree-canvas"
    );
    assert!(
        cx.debug_bounds("tree-rule-2").is_none(),
        "15 manual rules collapse into 1 group card plus FINAL"
    );

    // Add 12 local rule groups so Column 1 exceeds viewport height and verify scrolling
    // Column 1 moves only rule cards while Columns 2 and 3 remain stationary.
    cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.local_rule_groups = (0..12)
                .map(|idx| LocalRoutingRuleGroup {
                    id: format!("local-{idx}"),
                    name: format!("Rule Group {idx:02}"),
                    target_policy: manis_profile::Name::parse("香港").expect("target"),
                    enabled: true,
                    rules: vec![
                        ManualRule::parse(
                            ManualRuleKind::HostSuffix,
                            &format!("group-{idx}.example.com"),
                            "香港",
                        )
                        .expect("local group rule"),
                    ],
                })
                .collect();
            cx.notify();
        });
        window.draw(cx).clear(cx);
    });
    let rule0_before = cx
        .debug_bounds("tree-rule-0")
        .expect("rule 0 before scroll");
    let rule_policy0_before = cx
        .debug_bounds("tree-rule-policy-0")
        .expect("rule policy 0 before scroll");
    let rule_exit0_before = cx
        .debug_bounds("tree-rule-exit-0")
        .expect("rule exit 0 before scroll");
    assert!(
        cx.debug_bounds("tree-rule-13").is_some(),
        "FINAL card after 1 collapsed manual group + 12 local groups is laid out"
    );
    let rules_col0_max = app.read_with(cx, |app, _| app.topology.rules_col_scrolls[0].max_offset());
    assert!(
        rules_col0_max.y > gpui::px(0.0),
        "rules column must be independently scrollable when rule cards exceed viewport height"
    );
    cx.simulate_event(gpui::ScrollEvent {
        position: rule0_before.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.0), gpui::px(-160.0))),
        ..Default::default()
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let rule0_after = cx.debug_bounds("tree-rule-0").expect("rule 0 after scroll");
    let rule_policy0_after = cx
        .debug_bounds("tree-rule-policy-0")
        .expect("rule policy 0 after scroll");
    let rule_exit0_after = cx
        .debug_bounds("tree-rule-exit-0")
        .expect("rule exit 0 after scroll");
    assert!(
        rule0_after.origin.y < rule0_before.origin.y,
        "scrolling the rules column moves rule cards vertically"
    );
    assert_eq!(
        rule_policy0_after.origin.y, rule_policy0_before.origin.y,
        "scrolling the rules column must not move the policy groups column"
    );
    assert_eq!(
        rule_exit0_after.origin.y, rule_exit0_before.origin.y,
        "scrolling the rules column must not move the active exits column"
    );
}

#[gpui::test]
#[expect(
    clippy::too_many_lines,
    reason = "Constructs a realistic nested and cyclic policy catalog fixture"
)]
fn nested_and_mesh_policy_groups_layer_without_duplicating_into_nodes_tier(
    cx: &mut gpui::TestAppContext,
) {
    use manis_core::{
        PolicyCandidateKind, PolicyCatalog, PolicyGroup, PolicyGroupId, PolicyGroupKind,
        PolicyNode, ProxyId,
    };

    cx.update(crate::init);
    let (_, cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut fixture = ManisApp::with_fixture_controller("http://127.0.0.1:1");
            fixture.source_providers = vec![LoadedProvider {
                name: "CloudEdge".to_owned(),
                vehicle_type: Some("HTTP".to_owned()),
                nodes: vec![
                    LoadedProviderNode {
                        name: "HK 01".to_owned(),
                        protocol: "Trojan".to_owned(),
                        latency_label: Some("42 ms".to_owned()),
                        alive: Some(true),
                    },
                    LoadedProviderNode {
                        name: "JP 01".to_owned(),
                        protocol: "Trojan".to_owned(),
                        latency_label: Some("68 ms".to_owned()),
                        alive: Some(true),
                    },
                ],
            }];
            let make_node =
                |id: &str, name: &str, kind: PolicyCandidateKind, detail: &str, ms: u16| {
                    PolicyNode {
                        id: ProxyId::new(id),
                        name: name.to_owned(),
                        kind,
                        provider: None,
                        detail: detail.to_owned(),
                        latency_ms: Some(ms),
                        alive: Some(true),
                    }
                };
            let groups = vec![
                PolicyGroup {
                    id: PolicyGroupId::new("airport"),
                    name: "机场专线".to_owned(),
                    kind: PolicyGroupKind::Selector,
                    target: Some("香港".to_owned()),
                    nodes: vec![
                        make_node(
                            "hk",
                            "香港",
                            PolicyCandidateKind::PolicyGroup,
                            "Selector",
                            42,
                        ),
                        make_node("jp", "JP", PolicyCandidateKind::PolicyGroup, "URLTest", 68),
                        make_node("DIRECT", "DIRECT", PolicyCandidateKind::Node, "Direct", 0),
                    ],
                    rules: Vec::new(),
                    rules_total: 0,
                },
                PolicyGroup {
                    id: PolicyGroupId::new("hk"),
                    name: "香港".to_owned(),
                    kind: PolicyGroupKind::Selector,
                    target: Some("HK 01".to_owned()),
                    nodes: vec![
                        make_node("HK 01", "HK 01", PolicyCandidateKind::Node, "Trojan", 42),
                        make_node("jp", "JP", PolicyCandidateKind::PolicyGroup, "URLTest", 68),
                    ],
                    rules: Vec::new(),
                    rules_total: 0,
                },
                PolicyGroup {
                    id: PolicyGroupId::new("jp"),
                    name: "JP".to_owned(),
                    kind: PolicyGroupKind::UrlTest,
                    target: Some("JP 01".to_owned()),
                    nodes: vec![
                        make_node("JP 01", "JP 01", PolicyCandidateKind::Node, "Trojan", 68),
                        make_node(
                            "hk",
                            "香港",
                            PolicyCandidateKind::PolicyGroup,
                            "Selector",
                            42,
                        ),
                    ],
                    rules: Vec::new(),
                    rules_total: 0,
                },
            ];
            fixture.catalog = Some(PolicyCatalog::try_new(groups).expect("nested catalog"));
            fixture
        });
        crate::root(entity, window, cx)
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let airport = cx
        .debug_bounds("tree-policy-0")
        .expect("composite policy 机场专线 renders");
    let hk_policy = cx
        .debug_bounds("tree-policy-1")
        .expect("child policy 香港 renders");
    let jp_policy = cx
        .debug_bounds("tree-policy-2")
        .expect("child policy JP renders");
    let node0 = cx
        .debug_bounds("tree-node-0")
        .expect("leaf node renders in rightmost column");
    assert!(
        airport.right() < hk_policy.left() && airport.right() < jp_policy.left(),
        "composite policy group sits in a column to the left of its child policy groups"
    );
    assert!(
        hk_policy.right() < node0.left() && jp_policy.right() < node0.left(),
        "child policy groups sit to the left of the physical nodes column"
    );
    // Only physical/leaf exits (HK 01, JP 01, DIRECT) appear in the nodes tier — never 香港 or JP.
    assert!(cx.debug_bounds("tree-node-1").is_some());
    assert!(cx.debug_bounds("tree-node-2").is_some());
    assert!(
        cx.debug_bounds("tree-node-3").is_none(),
        "referenced policy groups must not be duplicated into the nodes tier"
    );
}

#[gpui::test]
#[expect(
    clippy::too_many_lines,
    reason = "Verifies pinned tier-1 hover +/-, two-step confirmation, cancel, commit, and acyclic guard"
)]
fn pinned_policy_offers_two_step_confirmed_add_and_remove_without_cycles(
    cx: &mut gpui::TestAppContext,
) {
    use std::collections::BTreeSet;

    use manis_core::{NodeIdentity, PolicyCandidateMatcher};

    cx.update(crate::init);
    let root = std::env::temp_dir().join(format!(
        "manis-tree-member-edit-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    let store = root.join("subscriptions");
    let mut final_group = ManagedPolicyGroup::new("p-final", "Final").expect("final policy");
    final_group
        .set_matcher(PolicyCandidateMatcher::Explicit(BTreeSet::from([
            NodeIdentity::new("policy:p-proxy", "Proxy").expect("proxy ref"),
            NodeIdentity::new("builtin", "DIRECT").expect("direct ref"),
        ])))
        .expect("set final matcher");
    let mut proxy_group = ManagedPolicyGroup::new("p-proxy", "Proxy").expect("proxy policy");
    proxy_group
        .set_matcher(PolicyCandidateMatcher::Explicit(BTreeSet::from([
            NodeIdentity::new("mihomo:0", "HK 01").expect("hk ref"),
        ])))
        .expect("set proxy matcher");
    let mut jp_group = ManagedPolicyGroup::new("p-jp", "日本").expect("jp policy");
    jp_group
        .set_matcher(PolicyCandidateMatcher::Explicit(BTreeSet::from([
            NodeIdentity::new("mihomo:0", "JP 01").expect("jp ref"),
        ])))
        .expect("set jp matcher");

    let mut app = None;
    let (_, window) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut fixture = ManisApp::with_fixture_controller_and_subscription_store(
                "http://127.0.0.1:1",
                store.clone(),
            );
            fixture.source_providers = vec![LoadedProvider {
                name: "CloudEdge".to_owned(),
                vehicle_type: Some("HTTP".to_owned()),
                nodes: vec![
                    LoadedProviderNode {
                        name: "HK 01".to_owned(),
                        protocol: "Trojan".to_owned(),
                        latency_label: Some("42 ms".to_owned()),
                        alive: Some(true),
                    },
                    LoadedProviderNode {
                        name: "JP 01".to_owned(),
                        protocol: "Trojan".to_owned(),
                        latency_label: Some("68 ms".to_owned()),
                        alive: Some(true),
                    },
                ],
            }];
            fixture.managed_policies.groups =
                vec![final_group.clone(), proxy_group.clone(), jp_group.clone()];
            fixture
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");
    window.update(|window, cx| window.draw(cx).clear(cx));

    // Tier 1: Final (policy 0); Tier 2: Proxy (policy 1), 日本 (policy 2); Tier 3: nodes.
    let final_bounds = window
        .debug_bounds("tree-policy-0")
        .expect("tier-1 Final renders");
    let proxy_bounds = window
        .debug_bounds("tree-policy-1")
        .expect("tier-2 Proxy renders");
    let jp_bounds = window
        .debug_bounds("tree-policy-2")
        .expect("tier-2 日本 renders");
    let jp_node_bounds = window
        .debug_bounds("tree-node-1")
        .expect("tier-3 JP 01 renders");
    let direct_bounds = window
        .debug_bounds("tree-node-2")
        .expect("tier-3 DIRECT renders");
    assert!(
        final_bounds.right() < proxy_bounds.left() && final_bounds.right() < jp_bounds.left(),
        "Final sits in column 1 to the left of tier-2 policies"
    );

    // Pin Final.
    window.simulate_click(final_bounds.center(), Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(
        app.read_with(window, |app, _| app.topology.pinned_nodes.clone()),
        Some(NodesTreeFocus::Policy("p-final".to_owned()))
    );

    // Hover tier-2 日本 (not in Final) -> left-edge `+` trigger appears; no mutation yet.
    window.simulate_mouse_move(jp_bounds.center(), None, Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    let add_trigger = window
        .debug_bounds("tree-member-trigger-policy-2")
        .expect("hovering unincluded tier-2 policy shows left-edge + button");
    assert!(
        add_trigger.center().x <= jp_bounds.left() + gpui::px(4.0),
        "+ button sits on the left edge of the card"
    );
    assert!(
        app.read_with(window, |app, _| app.topology.pending_member_edit.is_none()),
        "hover alone does not arm confirmation"
    );

    // First click on `+` arms two-step confirmation without mutating Final yet.
    window.simulate_click(add_trigger.center(), Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    let armed = app
        .read_with(window, |app, _| app.topology.pending_member_edit.clone())
        .expect("first click arms two-step confirmation");
    assert_eq!(armed.op, super::PolicyMemberEditOp::Add);
    assert_eq!(armed.parent_policy_id, "p-final");
    assert_eq!(armed.target_key, "p:p-jp");
    let cancel_btn = window
        .debug_bounds("tree-member-cancel-policy-2")
        .expect("two-step cancel button appears");
    let _confirm_btn = window
        .debug_bounds("tree-member-confirm-policy-2")
        .expect("two-step confirm button appears");

    // Cancel clears armed confirmation without mutating.
    window.simulate_click(cancel_btn.center(), Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        app.read_with(window, |app, _| app.topology.pending_member_edit.is_none()),
        "cancel disarms pending member edit"
    );

    // Hover tier-2 Proxy (already in Final) -> left-edge `-` trigger arms removal.
    window.simulate_mouse_move(proxy_bounds.center(), None, Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    let remove_trigger = window
        .debug_bounds("tree-member-trigger-policy-1")
        .expect("hovering existing tier-2 member shows left-edge - button");
    window.simulate_click(remove_trigger.center(), Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    let armed_remove = app
        .read_with(window, |app, _| app.topology.pending_member_edit.clone())
        .expect("first click on - arms removal confirmation");
    assert_eq!(armed_remove.op, super::PolicyMemberEditOp::Remove);
    assert_eq!(armed_remove.target_key, "p:p-proxy");

    // Hover tier-3 JP 01 (not in Final) and DIRECT (in Final) -> both offer +/- triggers.
    window.simulate_mouse_move(jp_node_bounds.center(), None, Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    let node_add_trigger = window
        .debug_bounds("tree-member-trigger-node-1")
        .expect("hovering unincluded node shows left-edge + button");
    window.simulate_click(node_add_trigger.center(), Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(
        app.read_with(window, |app, _| app
            .topology
            .pending_member_edit
            .as_ref()
            .map(|p| (p.op, p.target_key.clone()))),
        Some((super::PolicyMemberEditOp::Add, "n:JP 01".to_owned()))
    );
    let node_confirm_btn = window
        .debug_bounds("tree-member-confirm-node-1")
        .expect("confirm button renders for armed node addition");
    window.simulate_click(node_confirm_btn.center(), Modifiers::none());
    window.run_until_parked();
    assert!(
        app.read_with(window, |app, _| app.topology.pending_member_edit.is_none()),
        "second click consumes confirmation and triggers persistence"
    );
    assert!(
        app.read_with(window, |app, _| !app.status.is_empty()),
        "confirmed edit ran through the persistence transaction"
    );

    window.simulate_mouse_move(direct_bounds.center(), None, Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    let direct_remove_trigger = window
        .debug_bounds("tree-member-trigger-node-2")
        .expect("hovering included DIRECT node shows left-edge - button");
    window.simulate_click(direct_remove_trigger.center(), Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(
        app.read_with(window, |app, _| app
            .topology
            .pending_member_edit
            .as_ref()
            .map(|p| (p.op, p.target_key.clone()))),
        Some((super::PolicyMemberEditOp::Remove, "n:DIRECT".to_owned()))
    );

    // Acyclic guard: pin tier-2 日本 and hover tier-1 Final -> no + / - trigger allowed.
    app.update(window, |app, cx| {
        app.topology.pending_member_edit = None;
        app.topology.pinned_nodes = Some(NodesTreeFocus::Policy("p-jp".to_owned()));
        app.topology.hovered_member_target = None;
        cx.notify();
    });
    window.update(|window, cx| window.draw(cx).clear(cx));
    window.simulate_mouse_move(final_bounds.center(), None, Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        window
            .debug_bounds("tree-member-trigger-policy-0")
            .is_none(),
        "upstream tier-1 policy must never offer + when a downstream tier-2 policy is pinned"
    );

    let _ = std::fs::remove_dir_all(root);
}

#[gpui::test]
#[expect(
    clippy::too_many_lines,
    reason = "Verifies off-screen reveal, multi-screen first-to-last sweep, manual scroll yield, and rules-tree auto-scroll"
)]
fn pinning_policy_auto_scrolls_overflowing_columns_and_yields_to_manual_scroll(
    cx: &mut gpui::TestAppContext,
) {
    use std::collections::BTreeSet;
    use std::time::Duration;

    use manis_core::{NodeIdentity, PolicyCandidateMatcher};

    cx.update(crate::init);
    let mut app = None;
    let (_, window) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut fixture = ManisApp::with_fixture_controller("http://127.0.0.1:1");
            fixture
                .localizer
                .set_preference(crate::localization::LanguagePreference::English);
            fixture.source_providers = vec![LoadedProvider {
                name: "BigAirport".to_owned(),
                vehicle_type: Some("HTTP".to_owned()),
                nodes: (0..54)
                    .map(|idx| LoadedProviderNode {
                        name: format!("Node-{idx:02}"),
                        protocol: "VLESS".to_owned(),
                        latency_label: Some(format!("{} ms", 30 + idx)),
                        alive: Some(true),
                    })
                    .collect(),
            }];

            let mut far_policy = ManagedPolicyGroup::new("p-far", "Far Nodes").expect("far");
            far_policy
                .set_matcher(PolicyCandidateMatcher::Explicit(BTreeSet::from([
                    NodeIdentity::new("mihomo:0", "Node-40").expect("node 40"),
                    NodeIdentity::new("mihomo:0", "Node-41").expect("node 41"),
                    NodeIdentity::new("mihomo:0", "Node-42").expect("node 42"),
                ])))
                .expect("far matcher");

            let all_policy = ManagedPolicyGroup::new("p-all", "All Nodes").expect("all");

            fixture.managed_policies.groups = vec![far_policy, all_policy];
            fixture.local_rule_groups = (0..18)
                .map(|idx| {
                    let target = if idx == 15 { "Far Nodes" } else { "All Nodes" };
                    LocalRoutingRuleGroup {
                        id: format!("rule-group-{idx:02}"),
                        name: format!("Rule Group {idx:02}"),
                        target_policy: manis_profile::Name::parse(target).expect("target"),
                        enabled: true,
                        rules: vec![
                            ManualRule::parse(
                                ManualRuleKind::HostSuffix,
                                &format!("r{idx}.example.com"),
                                target,
                            )
                            .expect("rule"),
                        ],
                    }
                })
                .collect();
            fixture
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");
    window.update(|window, cx| window.draw(cx).clear(cx));

    let policy_viewport = window
        .debug_bounds("nodes-tree-col-policy-0-scroll")
        .expect("policy column viewport");
    let nodes_viewport = window
        .debug_bounds("nodes-tree-col-nodes-scroll")
        .expect("nodes column viewport");
    let policy_far = window
        .debug_bounds("tree-policy-0")
        .expect("Far Nodes policy card");
    let node40_initial = window
        .debug_bounds("tree-node-40")
        .expect("Node-40 laid out below fold");
    assert!(
        node40_initial.top() > nodes_viewport.bottom(),
        "Node-40 starts off-screen below the nodes viewport"
    );

    // 1. Pin "Far Nodes" (contains only off-screen Node-40..42): nodes column must auto-scroll
    // smoothly to bring Node-40..42 inside the viewport while the policy column stays fixed.
    window.simulate_click(policy_far.center(), Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    for _ in 0..60 {
        window.executor().advance_clock(Duration::from_millis(16));
    }
    window.update(|window, cx| window.draw(cx).clear(cx));
    let policy_viewport_after = window
        .debug_bounds("nodes-tree-col-policy-0-scroll")
        .expect("policy column viewport after scroll");
    let nodes_viewport = window
        .debug_bounds("nodes-tree-col-nodes-scroll")
        .expect("nodes column viewport after pin");
    let policy_far_after = window
        .debug_bounds("tree-policy-0")
        .expect("Far Nodes policy card after scroll");
    let node40_after = window
        .debug_bounds("tree-node-40")
        .expect("Node-40 after auto-scroll");
    let node42_after = window
        .debug_bounds("tree-node-42")
        .expect("Node-42 after auto-scroll");
    assert_eq!(
        app.read_with(window, |app, _| {
            app.topology.nodes_policy_col_scrolls.borrow()[0].offset().y
        }),
        gpui::px(0.0),
        "pinning a policy must not scroll its own column"
    );
    assert_eq!(
        policy_far_after.origin.y - policy_viewport_after.top(),
        policy_far.origin.y - policy_viewport.top(),
        "pinning a policy must preserve its vertical position inside its own column"
    );
    assert!(
        node40_after.top() >= nodes_viewport.top()
            && node42_after.bottom() <= nodes_viewport.bottom(),
        "off-screen active nodes (Node-40..42) auto-scroll cleanly inside the viewport"
    );

    // 2. Pin "All Nodes" (spans Node-00..Node-53, exceeding viewport height): column sweeps
    // from the first active node down to the last active node (Node-53).
    let policy_all = window
        .debug_bounds("tree-policy-1")
        .expect("All Nodes policy card");
    window.simulate_click(policy_all.center(), Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    // Advance through approach back toward Node-00 (first active node).
    for _ in 0..38 {
        window.executor().advance_clock(Duration::from_millis(16));
    }
    window.update(|window, cx| window.draw(cx).clear(cx));
    let nodes_viewport = window
        .debug_bounds("nodes-tree-col-nodes-scroll")
        .expect("nodes column viewport during sweep");
    let node0_during = window
        .debug_bounds("tree-node-0")
        .expect("Node-00 at start of sweep");
    assert!(
        node0_during.top() >= nodes_viewport.top() - gpui::px(2.0)
            && node0_during.bottom() <= nodes_viewport.bottom(),
        "sweep visits the first active node (Node-00) before panning to the last"
    );
    // Advance through dwell + full sweep to the last active node (Node-53).
    for _ in 0..190 {
        window.executor().advance_clock(Duration::from_millis(16));
    }
    window.update(|window, cx| window.draw(cx).clear(cx));
    let node53_after = window
        .debug_bounds("tree-node-53")
        .expect("Node-53 at end of sweep");
    assert!(
        node53_after.top() >= nodes_viewport.top()
            && node53_after.bottom() <= nodes_viewport.bottom(),
        "multi-screen sweep finishes with the last active node (Node-53) inside the viewport"
    );

    // 3. Manual scroll interruption: re-pin "Far Nodes" then scroll manually mid-flight;
    // auto-scroll must yield immediately and leave the manual scroll offset intact.
    let policy_far = window
        .debug_bounds("tree-policy-0")
        .expect("Far Nodes policy card before manual interruption");
    window.simulate_click(policy_far.center(), Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    let nodes_viewport = window
        .debug_bounds("nodes-tree-col-nodes-scroll")
        .expect("nodes column viewport before manual scroll");
    for _ in 0..5 {
        window.executor().advance_clock(Duration::from_millis(16));
    }
    window.simulate_event(gpui::ScrollEvent {
        position: nodes_viewport.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.0), gpui::px(220.0))),
        ..Default::default()
    });
    window.update(|window, cx| window.draw(cx).clear(cx));
    let manual_offset = app.read_with(window, |app, _| {
        app.topology.nodes_leaf_col_scroll.offset().y
    });
    for _ in 0..60 {
        window.executor().advance_clock(Duration::from_millis(16));
    }
    window.update(|window, cx| window.draw(cx).clear(cx));
    let offset_after_wait = app.read_with(window, |app, _| {
        app.topology.nodes_leaf_col_scroll.offset().y
    });
    assert_eq!(
        offset_after_wait, manual_offset,
        "manual scroll wheel must immediately cancel column auto-scroll"
    );

    // 4. Rules tree: pinning "Far Nodes" in Column 2 must auto-scroll overflowing Column 1
    // so its matching rule (Rule Group 15) glides into view.
    window.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.primary_workspace = PrimaryWorkspace::RoutingRules;
            cx.notify();
        });
        window.draw(cx).clear(cx);
    });
    let rules_viewport = window
        .debug_bounds("rules-tree-col-rules-scroll")
        .expect("rules column viewport");
    let rule15_before = window
        .debug_bounds("tree-rule-15")
        .expect("Rule Group 15 laid out below fold");
    assert!(
        rule15_before.top() > rules_viewport.bottom(),
        "Rule Group 15 starts off-screen below the rules column viewport"
    );
    let far_policy_in_rules = window
        .debug_bounds("tree-rule-policy-0")
        .expect("Far Nodes policy card in rules tree");
    window.simulate_click(far_policy_in_rules.center(), Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    for _ in 0..60 {
        window.executor().advance_clock(Duration::from_millis(16));
    }
    window.update(|window, cx| window.draw(cx).clear(cx));
    let rules_viewport = window
        .debug_bounds("rules-tree-col-rules-scroll")
        .expect("rules column viewport after pin");
    let rule15_after = window
        .debug_bounds("tree-rule-15")
        .expect("Rule Group 15 after auto-scroll");
    assert!(
        rule15_after.top() >= rules_viewport.top()
            && rule15_after.bottom() <= rules_viewport.bottom(),
        "pinning a policy in rules tree auto-scrolls its off-screen rules into view"
    );
}

#[gpui::test]
#[expect(
    clippy::too_many_lines,
    reason = "Verifies collapsible Manual Rules group, pin-to-retarget in Column 2, and up/down group reordering in rules tree"
)]
fn rules_tree_supports_collapsible_manual_group_pin_retarget_and_reordering(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(crate::init);
    let root = std::env::temp_dir().join(format!(
        "manis-rules-tree-ops-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    let store = root.join("subscriptions");
    std::fs::create_dir_all(&store).expect("create fixture store");
    crate::manual_rule::save_manual_rules_in(
        &store,
        &[
            ManualRule::parse(ManualRuleKind::HostSuffix, "alpha.example", "AI 自动选择")
                .expect("manual rule 1"),
            ManualRule::parse(ManualRuleKind::HostSuffix, "beta.example", "DIRECT")
                .expect("manual rule 2"),
        ],
    )
    .expect("seed manual rules");

    let mut app = None;
    let (_, window) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut fixture = ManisApp::with_fixture_controller_and_subscription_store(
                "http://127.0.0.1:1",
                store.clone(),
            );
            fixture.primary_workspace = PrimaryWorkspace::RoutingRules;
            let mut g1 = ManagedPolicyGroup::new("ai", "AI 自动选择").expect("policy");
            g1.strategy = ManagedPolicyStrategy::Manual;
            let mut g2 = ManagedPolicyGroup::new("media", "流媒体与视频").expect("policy");
            g2.strategy = ManagedPolicyStrategy::LowestLatency;
            fixture.managed_policies.groups = vec![g1, g2];
            fixture.local_rule_groups = vec![LocalRoutingRuleGroup {
                id: "local-ai".to_owned(),
                name: "AI 规则组".to_owned(),
                target_policy: manis_profile::Name::parse("AI 自动选择").expect("target"),
                enabled: true,
                rules: vec![
                    ManualRule::parse(ManualRuleKind::HostSuffix, "openai.com", "AI 自动选择")
                        .expect("local rule"),
                ],
            }];
            fixture
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");
    window.update(|window, cx| window.draw(cx).clear(cx));
    window.update(|window, cx| window.draw(cx).clear(cx));

    // 1. Manual Rules group starts collapsed by default.
    assert!(
        window.debug_bounds("tree-rule-manual-toggle").is_some(),
        "Manual Rules collapsible group renders"
    );
    assert!(
        window.debug_bounds("tree-manual-rule-0").is_none(),
        "Manual sub-rules stay hidden while Manual Rules is collapsed"
    );

    // 2. Pin local rule group (index 1, after Manual Rules) and click policy 1 ("流媒体与视频")
    // in Column 2 to switch its target policy.
    let local_group_card = window
        .debug_bounds("tree-rule-1")
        .expect("local rule group card in Column 1");
    window.simulate_click(local_group_card.center(), Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(
        app.read_with(window, |app, _| app.topology.pinned_rules.clone()),
        Some(super::RulesTreeFocus::Rule("local:local-ai".to_owned()))
    );
    let media_policy = window
        .debug_bounds("tree-rule-policy-1")
        .expect("second policy card in Column 2");
    window.simulate_click(media_policy.center(), Modifiers::none());
    window.run_until_parked();
    assert!(
        app.read_with(window, |app, _| !app.status.is_empty()),
        "clicking a policy in Column 2 while a rule is pinned persists retargeting"
    );

    // 3. Reorder: no up/down buttons render; dragging Manual Rules below the local group
    // live-reorders the tree column and commits on drop without toggling Manual Rules open.
    assert!(
        window.debug_bounds("tree-rule-move-down-manual").is_none()
            && window.debug_bounds("tree-rule-move-up-manual").is_none(),
        "rules tree uses drag-and-drop handles instead of up/down buttons"
    );
    let from = window
        .debug_bounds("drag-rule-group-manual")
        .expect("Manual Rules group drag handle renders")
        .center();
    let target = window
        .debug_bounds("rule-group-drop-local-ai")
        .expect("local rule group drop target renders");
    let to = gpui::point(target.center().x, target.bottom() - gpui::px(4.0));
    window.simulate_mouse_down(from, gpui::MouseButton::Left, Modifiers::none());
    window.simulate_mouse_move(
        from + gpui::point(gpui::px(10.0), gpui::px(10.0)),
        gpui::MouseButton::Left,
        Modifiers::none(),
    );
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        window.update(|_, cx| cx.has_active_drag()),
        "dragging a rule group handle in tree view starts a GPUI drag"
    );
    window.simulate_mouse_move(to, gpui::MouseButton::Left, Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(
        app.read_with(window, |app, _| {
            app.topology
                .rule_group_drag_preview
                .as_ref()
                .map(|preview| preview.order.clone())
        }),
        Some(vec!["local-ai".to_owned(), "manual".to_owned()]),
        "dragging over the local rule group live-reorders the tree preview"
    );
    window.simulate_mouse_up(to, gpui::MouseButton::Left, Modifiers::none());
    window.run_until_parked();
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        app.read_with(window, |app, _| !app.topology.rules_manual_group_expanded),
        "dragging Manual Rules header does not toggle it open"
    );
    assert!(
        app.read_with(window, |app, _| !app.status.is_empty()),
        "dropping the dragged rule group persists the reordered priority"
    );

    // 4. Expand Manual Rules group -> indented manual sub-rules appear, and pinning
    // sub-rule #0 then clicking a policy in Column 2 retargets that individual manual rule.
    let toggle = window
        .debug_bounds("tree-rule-manual-toggle")
        .expect("manual toggle button");
    window.simulate_click(toggle.center(), Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    let manual_child0 = window
        .debug_bounds("tree-manual-rule-0")
        .expect("first manual sub-rule renders after expanding Manual Rules");
    assert!(
        window.debug_bounds("tree-manual-rule-1").is_some(),
        "second manual sub-rule renders after expanding Manual Rules"
    );
    window.simulate_click(manual_child0.center(), Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(
        app.read_with(window, |app, _| app.topology.pinned_rules.clone()),
        Some(super::RulesTreeFocus::Rule("manual:0".to_owned()))
    );
    let media_policy = window
        .debug_bounds("tree-rule-policy-1")
        .expect("policy card in Column 2 while manual rule pinned");
    window.simulate_click(media_policy.center(), Modifiers::none());
    window.run_until_parked();
    assert!(
        app.read_with(window, |app, _| !app.status.is_empty()),
        "clicking Column 2 policy retargets pinned individual manual rule"
    );

    // Collapse Manual Rules again -> sub-rules hide cleanly.
    let toggle = window
        .debug_bounds("tree-rule-manual-toggle")
        .expect("manual toggle button to collapse");
    window.simulate_click(toggle.center(), Modifiers::none());
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        window.debug_bounds("tree-manual-rule-0").is_none(),
        "collapsing Manual Rules hides manual sub-rules again"
    );

    let _ = std::fs::remove_dir_all(root);
}

#[gpui::test]
fn tree_double_click_titles_trigger_benchmark_and_nodes_expose_exit_ip(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{Modifiers, MouseButton, MouseDownEvent};

    cx.update(crate::init);
    let mut app = None;
    let (_, window) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut app = tree_fixture();
            app.exit_ip_probe.cached.insert(
                "HK 01".to_owned(),
                (
                    Some("203.0.113.10".to_owned()),
                    crate::app::nodes::benchmark_timestamp(),
                ),
            );
            app.primary_workspace = PrimaryWorkspace::Nodes;
            app.topology.nodes_view = WorkspaceViewMode::Tree;
            app
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");

    window.update(|window, cx| window.draw(cx).clear(cx));

    // 1. Cached exit IP is surfaced via tree_node_exit_ip for node cards.
    assert_eq!(
        app.read_with(window, |app, _| app.tree_node_exit_ip("HK 01")),
        Some("203.0.113.10".to_owned())
    );

    // 2. Double-clicking a node title in Nodes tree view triggers benchmark (without toggling pin).
    let node_title = window
        .debug_bounds("tree-node-title-0")
        .expect("node card title bounds");
    app.update(window, |app, _| app.status.clear());
    window.simulate_event(MouseDownEvent {
        position: node_title.center(),
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    window.run_until_parked();
    assert!(
        app.read_with(window, |app, _| !app.status.is_empty()),
        "double-clicking node title should invoke node benchmark"
    );

    // 3. Double-clicking a policy title in Nodes tree view triggers policy group benchmark.
    let policy_title = window
        .debug_bounds("tree-policy-title-0")
        .expect("policy card title bounds");
    app.update(window, |app, _| app.status.clear());
    window.simulate_event(MouseDownEvent {
        position: policy_title.center(),
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    window.run_until_parked();
    assert!(
        app.read_with(window, |app, _| !app.status.is_empty()),
        "double-clicking policy title should invoke policy benchmark"
    );

    // 4. Switch to Routing Rules tree view and double-click policy & exit titles.
    app.update(window, |app, cx| {
        app.primary_workspace = PrimaryWorkspace::RoutingRules;
        app.topology.rules_view = WorkspaceViewMode::Tree;
        app.status.clear();
        cx.notify();
    });
    window.update(|window, cx| window.draw(cx).clear(cx));

    let rule_policy_title = window
        .debug_bounds("tree-rule-policy-title-0")
        .expect("rules tree policy title bounds");
    window.simulate_event(MouseDownEvent {
        position: rule_policy_title.center(),
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    window.run_until_parked();
    assert!(
        app.read_with(window, |app, _| !app.status.is_empty()),
        "double-clicking rules tree policy title should invoke benchmark"
    );

    let rule_exit_title = window
        .debug_bounds("tree-rule-exit-title-0")
        .expect("rules tree exit title bounds");
    app.update(window, |app, _| app.status.clear());
    window.simulate_event(MouseDownEvent {
        position: rule_exit_title.center(),
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    window.run_until_parked();
    assert!(
        app.read_with(window, |app, _| !app.status.is_empty()),
        "double-clicking rules tree exit title should invoke single-node benchmark"
    );
}
