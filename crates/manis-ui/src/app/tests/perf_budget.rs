//! Heavy-workload 120Hz (8.33ms frame budget) & memory telemetry benchmark harness.
//!
//! Run in release mode with GPUI's native profiler enabled:
//! ```bash
//! cargo test --release -p manis-ui --lib --features perf-profiler \
//!     perf_120hz_frame_budget_report -- --ignored --nocapture
//! ```

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use gpui::AppContext as _;
use manis_core::{
    PolicyCandidateKind, PolicyCatalog, PolicyGroup, PolicyGroupId, PolicyGroupKind, PolicyNode,
    PrimaryWorkspace, ProxyId,
};
use manis_mihomo::{Connection, ConnectionMetadata};

use crate::app::{ControllerState, ManisApp, WorkspaceViewMode};
use crate::manual_rule::{ManualRule, ManualRuleKind};
use crate::mihomo::{
    KernelLogEntry, LoadedProvider, LoadedProviderNode, RemoteSourceRefreshInterval,
    StoredQxRuleSource,
};
use manis_profile::{Name, SecretUrl};

const BUDGET_120HZ_US: u128 = 8_333;
const WARMUP_FRAMES: usize = 3;
const MEASURED_FRAMES: usize = 15;

fn build_heavy_fixture_app(node_count: usize) -> ManisApp {
    let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:1");
    populate_fixture_nodes(&mut app, node_count);
    populate_fixture_rules(&mut app);
    populate_fixture_activity_and_logs(&mut app, node_count);
    app
}

fn populate_fixture_nodes(app: &mut ManisApp, node_count: usize) {
    let mut nodes = Vec::with_capacity(node_count);
    let mut provider_nodes = Vec::with_capacity(node_count);
    for idx in 0..node_count {
        let name = format!("HK-{idx:03} Premium Node");
        nodes.push(PolicyNode {
            id: ProxyId::new(name.clone()),
            name: name.clone(),
            kind: PolicyCandidateKind::Node,
            provider: Some("subscription-0".to_owned()),
            detail: "VLESS".to_owned(),
            latency_ms: Some(u16::try_from(25 + (idx % 120)).unwrap_or(80)),
            alive: Some(true),
        });
        provider_nodes.push(LoadedProviderNode {
            name,
            protocol: "VLESS".to_owned(),
            latency_label: Some(format!("{} ms", 25 + (idx % 120))),
            alive: Some(true),
        });
    }
    let groups = [
        ("Proxy", PolicyGroupKind::Selector),
        ("AI Platforms", PolicyGroupKind::Selector),
        ("Streaming", PolicyGroupKind::UrlTest),
        ("Auto Fast", PolicyGroupKind::UrlTest),
        ("Fallback", PolicyGroupKind::Fallback),
        ("Direct Media", PolicyGroupKind::Selector),
    ]
    .into_iter()
    .map(|(name, kind)| PolicyGroup {
        id: PolicyGroupId::new(name),
        name: name.to_owned(),
        kind,
        target: Some("HK-000 Premium Node".to_owned()),
        nodes: nodes.clone(),
        rules_total: 40,
        rules: Vec::new(),
    })
    .collect();
    app.catalog =
        Some(PolicyCatalog::try_new_with_rules(groups, Vec::new()).expect("fixture catalog"));
    app.source_providers = vec![LoadedProvider {
        name: "subscription-0".to_owned(),
        vehicle_type: Some("HTTP".to_owned()),
        nodes: provider_nodes,
    }];
}

fn populate_fixture_rules(app: &mut ManisApp) {
    let mut rule_sources = Vec::with_capacity(3);
    for source_idx in 0..3 {
        let mut content = String::with_capacity(120_000);
        let count = if source_idx == 2 { 3_334 } else { 3_333 };
        for line_idx in 0..count {
            let _ = writeln!(
                content,
                "HOST-SUFFIX,service-{source_idx}-{line_idx}.example.com,Proxy"
            );
        }
        rule_sources.push(StoredQxRuleSource {
            id: format!("qx-bench-{source_idx}"),
            name: Some(format!("Remote Ruleset #{source_idx}")),
            source: SecretUrl::parse_https(&format!(
                "https://rules.example.invalid/set-{source_idx}.list"
            ))
            .expect("valid https url"),
            enabled: true,
            target_policy: Name::parse("Proxy").expect("valid policy name"),
            content,
            rule_count: count,
            diagnostic_count: 0,
            refresh_interval: RemoteSourceRefreshInterval::default(),
            last_successful_update_unix_secs: 1_760_000_000,
        });
    }
    app.rule_sources.sources = rule_sources;

    app.manual_rules = (0..30)
        .map(|idx| {
            ManualRule::parse(
                ManualRuleKind::HostSuffix,
                &format!("manual-{idx}.example.org"),
                "Proxy",
            )
            .expect("valid manual rule")
        })
        .chain(std::iter::once(
            ManualRule::final_rule("Proxy").expect("final rule"),
        ))
        .collect();
}

fn populate_fixture_activity_and_logs(app: &mut ManisApp, node_count: usize) {
    let denom = node_count.max(1);
    app.activity.connections = (0..200)
        .map(|idx| Connection {
            id: Some(format!("conn-{idx}")),
            metadata: ConnectionMetadata {
                network: Some("tcp".to_owned()),
                host: Some(format!("api-{idx}.service-1-{}.example.com", idx * 10)),
                sniff_host: Some(format!("api-{idx}.service-1-{}.example.com", idx * 10)),
                destination_ip: Some(format!("198.51.100.{}", (idx % 250) + 1)),
                destination_port: Some("443".to_owned()),
                process: Some("Google Chrome Helper".to_owned()),
                ..ConnectionMetadata::default()
            },
            upload: u64::try_from(idx * 1024 + 512).unwrap_or(0),
            download: u64::try_from(idx * 4096 + 2048).unwrap_or(0),
            start: Some("2026-11-30T10:00:00Z".to_owned()),
            chains: vec![
                format!("HK-{:03} Premium Node", idx % denom),
                "Proxy".to_owned(),
                "__MANIS_GLOBAL__".to_owned(),
            ],
            provider_chains: Vec::new(),
            rule: Some("DomainSuffix".to_owned()),
            rule_payload: Some(format!("service-1-{}.example.com", idx * 10)),
        })
        .collect();

    app.telemetry.kernel_logs.clear();
    let denom_u64 = u64::try_from(denom).unwrap_or(1);
    for idx in 0..500_u64 {
        app.telemetry.kernel_logs.push_back(KernelLogEntry {
            sequence: idx + 1,
            level: if idx % 10 == 0 { "warning" } else { "info" }.to_owned(),
            payload: format!(
                "[TCP] 198.18.0.1:{} --> api-{idx}.example.com:443 match DomainSuffix using Proxy[HK-{:03} Premium Node]",
                50_000 + (idx % 10_000),
                idx % denom_u64
            ),
            timestamp_ms: 1_760_000_000_000 + u128::from(idx) * 100,
        });
    }

    app.controller = ControllerState::Connected {
        endpoint: "http://127.0.0.1:1".to_owned(),
        version: "v1.19.34".to_owned(),
        active_connections: app.activity.connections.len(),
        download_total: 256 * 1024 * 1024,
        upload_total: 42 * 1024 * 1024,
    };
}

fn measure_workspace_draws(
    cx: &mut gpui::VisualTestContext,
    app: &gpui::Entity<ManisApp>,
    workspace: PrimaryWorkspace,
    nodes_view: WorkspaceViewMode,
    rules_view: WorkspaceViewMode,
) -> Vec<Duration> {
    app.update(cx, |app, cx| {
        app.primary_workspace = workspace;
        app.topology.nodes_view = nodes_view;
        app.topology.rules_view = rules_view;
        cx.notify();
    });
    for _ in 0..WARMUP_FRAMES {
        cx.update(|window, cx| {
            app.update(cx, |_app, cx| cx.notify());
            window.draw(cx).clear(cx);
        });
    }
    let mut samples = Vec::with_capacity(MEASURED_FRAMES);
    for _ in 0..MEASURED_FRAMES {
        let elapsed = cx.update(|window, cx| {
            app.update(cx, |_app, cx| cx.notify());
            let start = Instant::now();
            window.draw(cx).clear(cx);
            start.elapsed()
        });
        samples.push(elapsed);
    }
    samples.sort_unstable();
    samples
}

fn format_ms(duration: Duration) -> String {
    let micros = duration.as_micros();
    format!("{}.{:02} ms", micros / 1_000, (micros % 1_000) / 10)
}

const DEFAULT_SCENARIOS: [(
    &str,
    PrimaryWorkspace,
    WorkspaceViewMode,
    WorkspaceViewMode,
    bool,
); 8] = [
    (
        "Nodes (Tree, 100 nodes / 6 groups)",
        PrimaryWorkspace::Nodes,
        WorkspaceViewMode::Tree,
        WorkspaceViewMode::Tree,
        false,
    ),
    (
        "Nodes (List, 100 nodes / 6 groups)",
        PrimaryWorkspace::Nodes,
        WorkspaceViewMode::List,
        WorkspaceViewMode::Tree,
        false,
    ),
    (
        "Rules (Tree, 10k remote + 30 manual)",
        PrimaryWorkspace::RoutingRules,
        WorkspaceViewMode::Tree,
        WorkspaceViewMode::Tree,
        false,
    ),
    (
        "Rules (List, 10k remote collapsed)",
        PrimaryWorkspace::RoutingRules,
        WorkspaceViewMode::Tree,
        WorkspaceViewMode::List,
        false,
    ),
    (
        "Rules (List, 10k remote EXPANDED)",
        PrimaryWorkspace::RoutingRules,
        WorkspaceViewMode::Tree,
        WorkspaceViewMode::List,
        true,
    ),
    (
        "Activity (200 conns + 10k remote rules)",
        PrimaryWorkspace::Activity,
        WorkspaceViewMode::Tree,
        WorkspaceViewMode::Tree,
        false,
    ),
    (
        "Logs (500 kernel + UI logs)",
        PrimaryWorkspace::Logs,
        WorkspaceViewMode::Tree,
        WorkspaceViewMode::Tree,
        false,
    ),
    (
        "Configuration (Settings page)",
        PrimaryWorkspace::Configuration,
        WorkspaceViewMode::Tree,
        WorkspaceViewMode::Tree,
        false,
    ),
];

#[gpui::test]
#[ignore = "performance benchmark; run explicitly in --release with --ignored --nocapture"]
fn perf_120hz_frame_budget_report(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    let mem_before = crate::memory::sample_ui_memory_bytes();

    let mut app = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| build_heavy_fixture_app(100));
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("heavy fixture app");

    println!("\n=== Manis 120Hz Frame Budget Report (target: <= 8.33 ms / frame) ===");
    println!(
        "{:<42} | {:>9} | {:>9} | {:>9} | {:>10}",
        "Scenario", "P50", "P95", "Max", "Late (>8.33ms)"
    );
    println!("{}", "-".repeat(90));

    for (label, workspace, nodes_view, rules_view, expand_remote) in DEFAULT_SCENARIOS {
        if expand_remote {
            app.update(cx, |app, _cx| {
                let key = "routing-rule-source:qx-bench-0";
                if app.node_workspace.is_group_collapsed(key) {
                    app.node_workspace.toggle_group(key);
                }
            });
        }
        let samples = measure_workspace_draws(cx, &app, workspace, nodes_view, rules_view);
        print_scenario_row(label, &samples);
    }

    app.update(cx, |app, cx| {
        populate_fixture_nodes(app, 300);
        cx.notify();
    });
    for (label, nodes_view) in [
        (
            "Stress: Nodes Tree (300 nodes / 6 grps)",
            WorkspaceViewMode::Tree,
        ),
        (
            "Stress: Nodes List (300 nodes / 6 grps)",
            WorkspaceViewMode::List,
        ),
    ] {
        let samples = measure_workspace_draws(
            cx,
            &app,
            PrimaryWorkspace::Nodes,
            nodes_view,
            WorkspaceViewMode::Tree,
        );
        print_scenario_row(label, &samples);
    }

    let mem_after = crate::memory::sample_ui_memory_bytes();
    let fmt_mib = |bytes: Option<u64>| {
        bytes.map_or_else(
            || "n/a".to_owned(),
            |b| {
                format!(
                    "{}.{} MiB",
                    b / (1024 * 1024),
                    (b % (1024 * 1024)) * 10 / (1024 * 1024)
                )
            },
        )
    };
    println!(
        "\nProcess physical footprint: before={}  after={}",
        fmt_mib(mem_before),
        fmt_mib(mem_after),
    );
}

fn print_scenario_row(label: &str, samples: &[Duration]) {
    let p50 = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95) / 100];
    let max = *samples.last().expect("non-empty samples");
    let late = samples
        .iter()
        .filter(|d| d.as_micros() > BUDGET_120HZ_US)
        .count();
    println!(
        "{label:<42} | {:>9} | {:>9} | {:>9} | {:>4}/{:<5}",
        format_ms(p50),
        format_ms(p95),
        format_ms(max),
        late,
        samples.len(),
    );
}
