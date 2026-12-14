use super::*;

fn sample_conn(
    id: &str,
    upload: u64,
    download: u64,
    exit_node: &str,
    route_category: RouteCategory,
    app_name: &str,
    domain: Option<&str>,
) -> ConnectionSample {
    ConnectionSample {
        id: id.to_owned(),
        upload,
        download,
        exit_node: exit_node.to_owned(),
        route_category,
        app_name: app_name.to_owned(),
        rule: "MATCH".to_owned(),
        domain: domain.map(str::to_owned),
    }
}

#[test]
fn delta_accounting_reconciles_unattributed_short_lived_traffic() {
    let mut ledger = TrafficLedger::default();
    let base_ms = 1_764_500_000_000_u64;

    // Initial snapshot establishes baseline (does not count pre-existing bytes).
    let c1 = sample_conn(
        "conn-1",
        100,
        500,
        "HK-01",
        RouteCategory::Proxy,
        "Chrome",
        Some("github.com"),
    );
    assert!(
        ledger
            .ingest_snapshot(base_ms, 10_000, 2_000, &[c1])
            .is_none()
    );

    // Second snapshot: conn-1 grew (+50 up, +300 down), conn-2 appeared (+20 up, +100 down),
    // while global grew (+100 up, +600 down) -> residual (+30 up, +200 down) unattributed.
    let c1_next = sample_conn(
        "conn-1",
        150,
        800,
        "HK-01",
        RouteCategory::Proxy,
        "Chrome",
        Some("github.com"),
    );
    let c2_new = sample_conn(
        "conn-2",
        20,
        100,
        "DIRECT",
        RouteCategory::Direct,
        "Cursor",
        Some("apple.com"),
    );
    assert!(
        ledger
            .ingest_snapshot(base_ms + 1_000, 10_600, 2_100, &[c1_next, c2_new])
            .is_some()
    );

    let report = ledger.query(&TrafficQuery {
        range: TrafficTimeRange::Last24Hours,
        dimension: TrafficDimension::Node,
        now_secs: (base_ms + 1_000) / 1_000,
        tz_offset_secs: 0,
        selected_slot: None,
        selected_key: Some("HK-01".to_owned()),
        include_direct: true,
    });

    assert_eq!(report.total_upload, 100);
    assert_eq!(report.total_download, 600);
    assert_eq!(report.proxy_upload, 50);
    assert_eq!(report.proxy_download, 300);
    assert_eq!(report.direct_upload, 20);
    assert_eq!(report.direct_download, 100);
    assert_eq!(report.unattributed_upload, 30);
    assert_eq!(report.unattributed_download, 200);
    assert_eq!(report.rankings.len(), 2);
    assert_eq!(report.rankings[0].key, "HK-01");
    assert_eq!(report.rankings[0].total(), 350);
    assert_eq!(report.cross_breakdown.len(), 1);
    assert_eq!(report.cross_breakdown[0].key, "Chrome");
    assert_eq!(report.cross_breakdown[0].total(), 350);
}

#[test]
fn kernel_restart_epoch_reset_and_clear_history_do_not_double_count() {
    let mut ledger = TrafficLedger::default();
    let base_ms = 1_764_500_000_000_u64;

    let c1 = sample_conn(
        "c1",
        100,
        400,
        "JP-01",
        RouteCategory::Proxy,
        "Safari",
        Some("example.com"),
    );
    ledger.ingest_snapshot(base_ms, 400, 100, &[c1]);

    let c1_grow = sample_conn(
        "c1",
        200,
        900,
        "JP-01",
        RouteCategory::Proxy,
        "Safari",
        Some("example.com"),
    );
    ledger.ingest_snapshot(base_ms + 1_000, 900, 200, &[c1_grow]);

    // Clearing history must preserve active watermarks so in-flight connections don't replay.
    ledger.clear_history();
    let c1_after_clear = sample_conn(
        "c1",
        250,
        1_000,
        "JP-01",
        RouteCategory::Proxy,
        "Safari",
        Some("example.com"),
    );
    ledger.ingest_snapshot(base_ms + 2_000, 1_000, 250, &[c1_after_clear]);

    let after_clear = ledger.query(&TrafficQuery {
        range: TrafficTimeRange::All,
        dimension: TrafficDimension::App,
        now_secs: (base_ms + 2_000) / 1_000,
        tz_offset_secs: 0,
        selected_slot: None,
        selected_key: Some("Safari".to_owned()),
        include_direct: true,
    });
    assert_eq!(after_clear.total_upload, 50);
    assert_eq!(after_clear.total_download, 100);
    assert_eq!(after_clear.cross_breakdown[0].key, "JP-01");

    // Kernel restarts: totals drop below previous values.
    let c_fresh = sample_conn(
        "c2",
        10,
        40,
        "US-01",
        RouteCategory::Proxy,
        "curl",
        Some("rust-lang.org"),
    );
    ledger.ingest_snapshot(base_ms + 3_000, 40, 10, &[c_fresh]);

    let after_restart = ledger.query(&TrafficQuery {
        range: TrafficTimeRange::All,
        dimension: TrafficDimension::Node,
        now_secs: (base_ms + 3_000) / 1_000,
        tz_offset_secs: 0,
        selected_slot: None,
        selected_key: None,
        include_direct: true,
    });
    assert_eq!(after_restart.total_upload, 60);
    assert_eq!(after_restart.total_download, 140);
}

#[test]
fn rollup_expired_archives_old_hours_and_prunes_past_retention() {
    let mut ledger = TrafficLedger::default();
    let now_day = 20_500_u64;
    let recent_hour = now_day * 24;
    let archivable_hour = (now_day - HOURLY_RETENTION_DAYS - 5) * 24 + 3;
    let ancient_hour = (now_day - DAILY_ARCHIVE_RETENTION_DAYS - 10) * 24 + 1;

    for (hour, bytes) in [
        (recent_hour, 100),
        (archivable_hour, 250),
        (ancient_hour, 999),
    ] {
        let mut bucket = HourlyTrafficBucket::new(hour);
        bucket.total_download = bytes;
        bucket.proxy_download = bytes;
        bucket.node_app.insert(
            ("HK-01".to_owned(), "Chrome".to_owned()),
            TrafficCounters {
                upload: 0,
                download: bytes,
                connections: 1,
            },
        );
        ledger.load_hourly_buckets([bucket]);
    }

    let expired_days = ledger.rollup_expired(now_day * SECS_PER_DAY);
    assert_eq!(expired_days.len(), 2);
    assert!(ledger.hourly_buckets().contains_key(&recent_hour));
    assert!(!ledger.hourly_buckets().contains_key(&archivable_hour));
    assert!(ledger.daily_archive().contains_key(&(archivable_hour / 24)));
    assert!(!ledger.daily_archive().contains_key(&(ancient_hour / 24)));
}

#[test]
fn normalizers_clean_app_bundles_helpers_lan_and_root_domains() {
    assert_eq!(
        normalize_app_name(
            Some("Google Chrome Helper (Renderer)"),
            Some(
                "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Helpers/Google Chrome Helper (Renderer).app/Contents/MacOS/Google Chrome Helper (Renderer)"
            ),
            None,
        ),
        "Google Chrome"
    );
    assert_eq!(normalize_app_name(Some("Code.exe"), None, None), "Code");
    assert_eq!(
        normalize_app_name(None, None, Some("192.168.1.42")),
        "LAN (192.168.1.42)"
    );
    assert_eq!(
        normalize_app_name(None, None, Some("198.18.0.1")),
        UNKNOWN_APP_KEY
    );

    assert_eq!(
        extract_root_domain("api.github.com:443").as_deref(),
        Some("github.com")
    );
    assert_eq!(
        extract_root_domain("sub.example.co.uk.").as_deref(),
        Some("example.co.uk")
    );
    assert_eq!(
        extract_root_domain("cdn.service.com.cn").as_deref(),
        Some("service.com.cn")
    );
    assert_eq!(extract_root_domain("198.18.0.1:443"), None);
    assert_eq!(extract_root_domain("[2001:db8::1]:443"), None);
}

#[test]
fn billing_cycle_handles_mid_month_year_wrap_and_february_clamping() {
    // Round-trip sanity on epoch and leap day.
    assert_eq!(civil_from_days(days_from_civil(1970, 1, 1)), (1970, 1, 1));
    assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
    assert_eq!(
        civil_from_days(days_from_civil(2026, 11, 30)),
        (2026, 11, 30)
    );

    // On 2026-11-30 with reset day 15 -> cycle began 2026-11-15.
    let nov_30 = days_from_civil(2026, 11, 30);
    assert_eq!(
        civil_from_days(billing_cycle_start_day(nov_30, 15)),
        (2026, 11, 15)
    );
    // On 2026-01-10 with reset day 15 -> wraps to 2025-12-15.
    let jan_10 = days_from_civil(2026, 1, 10);
    assert_eq!(
        civil_from_days(billing_cycle_start_day(jan_10, 15)),
        (2025, 12, 15)
    );
    // On 2026-03-30 with reset day 31 -> clamps previous month to 2026-02-28.
    let mar_30_2026 = days_from_civil(2026, 3, 30);
    assert_eq!(
        civil_from_days(billing_cycle_start_day(mar_30_2026, 31)),
        (2026, 2, 28)
    );
    // On 2024-03-30 (leap year) with reset day 31 -> clamps previous month to 2024-02-29.
    let mar_30_2024 = days_from_civil(2024, 3, 30);
    assert_eq!(
        civil_from_days(billing_cycle_start_day(mar_30_2024, 31)),
        (2024, 2, 29)
    );
    // On 2026-02-28 with reset day 31 -> cycle resets today (2026-02-28).
    let feb_28_2026 = days_from_civil(2026, 2, 28);
    assert_eq!(
        civil_from_days(billing_cycle_start_day(feb_28_2026, 31)),
        (2026, 2, 28)
    );

    // Query filtering honors billing cycle start boundary.
    let mut ledger = TrafficLedger::default();
    let before_cycle_day = u64::try_from(days_from_civil(2026, 11, 14)).expect("day");
    let in_cycle_day = u64::try_from(days_from_civil(2026, 11, 16)).expect("day");
    let mut old_bucket = HourlyTrafficBucket::new(before_cycle_day * 24 + 12);
    old_bucket.total_download = 9_000;
    let mut current_bucket = HourlyTrafficBucket::new(in_cycle_day * 24 + 12);
    current_bucket.total_download = 2_500;
    ledger.load_hourly_buckets([old_bucket, current_bucket]);

    let now_secs = u64::try_from(days_from_civil(2026, 11, 30)).expect("day") * SECS_PER_DAY
        + 12 * SECS_PER_HOUR;
    let report = ledger.query(&TrafficQuery {
        range: TrafficTimeRange::BillingCycle { reset_day: 15 },
        dimension: TrafficDimension::Node,
        now_secs,
        tz_offset_secs: 0,
        selected_slot: None,
        selected_key: None,
        include_direct: true,
    });
    assert!(!report.hourly_granularity);
    assert_eq!(report.total_download, 2_500);
    assert_eq!(report.series.len(), 16); // Nov 15..=Nov 30
}

#[test]
fn exclude_direct_filters_nodes_apps_rules_domains_and_cross_breakdown() {
    let mut ledger = TrafficLedger::default();
    let base_ms = 1_764_500_000_000_u64;

    // Baseline seed.
    ledger.ingest_snapshot(base_ms, 0, 0, &[]);

    let mut proxy_conn = sample_conn(
        "p1",
        100,
        400,
        "US-03",
        RouteCategory::Proxy,
        "Chrome",
        Some("github.com"),
    );
    proxy_conn.rule = "DOMAIN-SUFFIX(github.com)".to_owned();
    let mut direct_conn = sample_conn(
        "d1",
        2_000,
        8_000,
        "DIRECT",
        RouteCategory::Direct,
        "Chrome",
        Some("bilibili.com"),
    );
    direct_conn.rule = "GEOIP(cn)".to_owned();
    let mut direct_only_app = sample_conn(
        "d2",
        500,
        500,
        "DIRECT",
        RouteCategory::Direct,
        "WeChat",
        Some("qq.com"),
    );
    direct_only_app.rule = "GEOIP(cn)".to_owned();

    ledger.ingest_snapshot(
        base_ms + 1_000,
        8_900,
        2_600,
        &[proxy_conn, direct_conn, direct_only_app],
    );

    let now_secs = (base_ms + 1_000) / 1_000;

    // Nodes without direct: only US-03 with 100% share.
    let nodes = ledger.query(&TrafficQuery {
        range: TrafficTimeRange::Last24Hours,
        dimension: TrafficDimension::Node,
        now_secs,
        tz_offset_secs: 0,
        selected_slot: None,
        selected_key: None,
        include_direct: false,
    });
    assert_eq!(nodes.rankings.len(), 1);
    assert_eq!(nodes.rankings[0].key, "US-03");
    assert_eq!(nodes.rankings[0].total(), 500);
    assert_eq!(nodes.rankings[0].share_bps, 10_000);
    assert_eq!(nodes.direct_bytes(), 11_000);
    assert_eq!(nodes.proxy_bytes(), 500);
    let active_slot = nodes
        .series
        .iter()
        .find(|point| point.proxy_bytes > 0)
        .expect("active slot");
    assert_eq!(active_slot.proxy_upload, 100);
    assert_eq!(active_slot.proxy_download, 400);

    // Apps without direct: WeChat disappears, Chrome only counts its 500 B proxied bytes,
    // and Chrome's node cross-breakdown only lists US-03.
    let apps = ledger.query(&TrafficQuery {
        range: TrafficTimeRange::Last24Hours,
        dimension: TrafficDimension::App,
        now_secs,
        tz_offset_secs: 0,
        selected_slot: None,
        selected_key: Some("Chrome".to_owned()),
        include_direct: false,
    });
    assert_eq!(apps.rankings.len(), 1);
    assert_eq!(apps.rankings[0].key, "Chrome");
    assert_eq!(apps.rankings[0].total(), 500);
    assert_eq!(apps.cross_breakdown.len(), 1);
    assert_eq!(apps.cross_breakdown[0].key, "US-03");

    // Rules without direct: GEOIP(cn) excluded.
    let rules = ledger.query(&TrafficQuery {
        range: TrafficTimeRange::Last24Hours,
        dimension: TrafficDimension::Rule,
        now_secs,
        tz_offset_secs: 0,
        selected_slot: None,
        selected_key: None,
        include_direct: false,
    });
    assert_eq!(rules.rankings.len(), 1);
    assert_eq!(rules.rankings[0].key, "DOMAIN-SUFFIX(github.com)");

    // Domains without direct: bilibili.com and qq.com excluded.
    let domains = ledger.query(&TrafficQuery {
        range: TrafficTimeRange::Last24Hours,
        dimension: TrafficDimension::Domain,
        now_secs,
        tz_offset_secs: 0,
        selected_slot: None,
        selected_key: None,
        include_direct: false,
    });
    assert_eq!(domains.rankings.len(), 1);
    assert_eq!(domains.rankings[0].key, "github.com");
}
