use gpui::AppContext as _;
use manis_core::{TrafficDimension, TrafficQuery, TrafficTimeRange};
use manis_mihomo::{Connection, ConnectionMetadata, ConnectionsState};

use super::super::ActivityWorkspaceTab;
use crate::{app::ManisApp, telemetry::now_unix_secs};

fn fixture_connection(
    id: &str,
    upload: u64,
    download: u64,
    exit: &str,
    process: &str,
    host: &str,
) -> Connection {
    Connection {
        id: Some(id.to_owned()),
        metadata: ConnectionMetadata {
            host: Some(host.to_owned()),
            process: Some(process.to_owned()),
            ..ConnectionMetadata::default()
        },
        upload,
        download,
        start: None,
        chains: vec![exit.to_owned(), "Proxy".to_owned()],
        provider_chains: Vec::new(),
        rule: Some("DOMAIN-SUFFIX".to_owned()),
        rule_payload: Some("github.com".to_owned()),
    }
}

#[gpui::test]
fn traffic_tab_renders_rankings_and_node_app_cross_breakdown(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    let mut app = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:9090");
            let now_ms = now_unix_secs() * 1_000;
            app.activity.collector.ingest_mihomo_at(
                now_ms,
                &ConnectionsState {
                    download_total: 1_000,
                    upload_total: 200,
                    connections: vec![fixture_connection(
                        "c1",
                        200,
                        1_000,
                        "HK-01",
                        "Cursor",
                        "api.github.com",
                    )],
                },
            );
            app.activity.collector.ingest_mihomo_at(
                now_ms + 1_000,
                &ConnectionsState {
                    download_total: 5_000,
                    upload_total: 900,
                    connections: vec![fixture_connection(
                        "c1",
                        900,
                        5_000,
                        "HK-01",
                        "Cursor",
                        "api.github.com",
                    )],
                },
            );
            app.primary_workspace = manis_core::PrimaryWorkspace::Activity;
            app.activity.tab = ActivityWorkspaceTab::Traffic;
            app
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");

    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    assert!(cx.debug_bounds("traffic-kpi-total").is_some());
    let first_row = cx
        .debug_bounds("traffic-rank-row-0")
        .expect("first node ranking row");
    cx.simulate_click(first_row.center(), gpui::Modifiers::none());
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    assert!(
        cx.debug_bounds("traffic-cross-drawer").is_some(),
        "clicking a node row should open its app cross-breakdown drawer"
    );

    let domain_toggle = cx
        .debug_bounds("traffic-toggle-domains")
        .expect("domain toggle");
    cx.simulate_click(domain_toggle.center(), gpui::Modifiers::none());
    app.read_with(cx, |app, _| {
        assert!(!app.activity.collector.record_domains());
    });

    let cycle_tab = cx
        .debug_bounds("traffic-range-cycle")
        .expect("billing cycle tab");
    cx.simulate_click(cycle_tab.center(), gpui::Modifiers::none());
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    let inc_day = cx
        .debug_bounds("traffic-cycle-day-inc")
        .expect("billing reset day increment button");
    cx.simulate_click(inc_day.center(), gpui::Modifiers::none());
    app.read_with(cx, |app, _| {
        assert_eq!(app.activity.collector.billing_reset_day(), Some(2));
    });

    let clear = cx
        .debug_bounds("traffic-clear-history")
        .expect("clear button");
    cx.simulate_click(clear.center(), gpui::Modifiers::none());
    app.read_with(cx, |app, _| assert!(app.activity.traffic.confirm_clear));
    cx.simulate_click(clear.center(), gpui::Modifiers::none());
    app.read_with(cx, |app, _| {
        assert!(!app.activity.traffic.confirm_clear);
        let report = app.activity.collector.query(&TrafficQuery {
            range: TrafficTimeRange::All,
            dimension: TrafficDimension::Node,
            now_secs: now_unix_secs(),
            tz_offset_secs: 0,
            selected_slot: None,
            selected_key: None,
            include_direct: true,
        });
        assert_eq!(report.total_bytes(), 0);
    });
}

#[gpui::test]
fn traffic_tab_toggles_direct_visibility_via_toolbar_and_kpi_card(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    let mut app = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:9090");
            let now_ms = now_unix_secs() * 1_000;
            app.activity.collector.ingest_mihomo_at(
                now_ms,
                &ConnectionsState {
                    download_total: 0,
                    upload_total: 0,
                    connections: Vec::new(),
                },
            );
            app.activity.collector.ingest_mihomo_at(
                now_ms + 1_000,
                &ConnectionsState {
                    download_total: 100_000,
                    upload_total: 10_000,
                    connections: vec![
                        fixture_connection("d1", 9_000, 90_000, "DIRECT", "Chrome", "bilibili.com"),
                        fixture_connection(
                            "p1",
                            1_000,
                            10_000,
                            "US-03",
                            "Cursor",
                            "api.github.com",
                        ),
                    ],
                },
            );
            app.primary_workspace = manis_core::PrimaryWorkspace::Activity;
            app.activity.tab = ActivityWorkspaceTab::Traffic;
            app.activity.traffic.selected_key = Some("DIRECT".to_owned());
            app
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");

    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    assert!(cx.debug_bounds("traffic-rank-row-0").is_some());
    assert!(cx.debug_bounds("traffic-rank-row-1").is_some());

    // Toggle direct OFF from toolbar pill -> DIRECT disappears and its selection clears.
    let toggle = cx
        .debug_bounds("traffic-toggle-direct")
        .expect("show direct toggle");
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    app.read_with(cx, |app, _| {
        assert!(!app.activity.collector.show_direct());
        assert_eq!(app.activity.traffic.selected_key, None);
    });
    assert!(cx.debug_bounds("traffic-rank-row-0").is_some());
    assert!(cx.debug_bounds("traffic-rank-row-1").is_none());

    // Clicking the muted Direct KPI card restores direct traffic.
    let direct_kpi = cx
        .debug_bounds("traffic-kpi-direct")
        .expect("direct KPI card");
    cx.simulate_click(direct_kpi.center(), gpui::Modifiers::none());
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    app.read_with(cx, |app, _| {
        assert!(app.activity.collector.show_direct());
    });
    assert!(cx.debug_bounds("traffic-rank-row-1").is_some());
}
