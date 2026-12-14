use manis_mihomo::{Connection, ConnectionMetadata};

fn connection(value: serde_json::Value) -> Connection {
    serde_json::from_value(value).expect("connection fixture")
}

#[test]
fn rule_draft_uses_the_sniffed_host_as_a_suffix_rule() {
    let connection = connection(serde_json::json!({
        "metadata": {
            "sniffHost": "cache11-lax2.steamcontent.com",
            "host": "155.133.231.9",
            "destinationIP": "155.133.231.9",
            "destinationPort": "443"
        }
    }));
    let draft = super::rule_draft_from_connection(&connection).expect("draft");
    assert_eq!(draft.kind, crate::manual_rule::ManualRuleKind::HostSuffix);
    assert_eq!(draft.value, "cache11-lax2.steamcontent.com");
}

#[test]
fn rule_draft_falls_back_to_the_destination_address() {
    let v4 = connection(serde_json::json!({"metadata": {"destinationIP": "203.0.113.7"}}));
    let draft = super::rule_draft_from_connection(&v4).expect("draft");
    assert_eq!(draft.kind, crate::manual_rule::ManualRuleKind::IpCidr);
    assert_eq!(draft.value, "203.0.113.7/32");

    let v6 = connection(serde_json::json!({"metadata": {"destinationIP": "2001:db8::1"}}));
    let draft = super::rule_draft_from_connection(&v6).expect("draft");
    assert_eq!(draft.kind, crate::manual_rule::ManualRuleKind::Ip6Cidr);
    assert_eq!(draft.value, "2001:db8::1/128");
}

#[gpui::test]
fn activity_click_opens_the_rule_editor_prefilled(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext as _;
    use gpui_component::WindowExt as _;

    cx.update(crate::init);
    cx.update(|cx| cx.set_reduce_motion(true));
    let mut app = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| super::ManisApp::with_fixture_controller("http://127.0.0.1:9090"));
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");
    cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_manual_rule_editor_for_connection(
                crate::manual_rule::ManualRuleKind::HostSuffix,
                "cache11-lax2.steamcontent.com".to_owned(),
                Some("DIRECT".to_owned()),
                Vec::new(),
                window,
                cx,
            );
        });
        window.draw(cx).clear(cx);
    });

    app.update(cx, |app, cx| {
        assert_eq!(
            app.manual_rule_editor.state,
            crate::app::ManualRuleEditorState::Creating
        );
        assert_eq!(
            app.manual_rule_editor.insert,
            crate::app::ManualRuleInsert::Prepend
        );
        assert_eq!(app.manual_rule_editor.target, "DIRECT");
        let condition = app
            .manual_rule_editor
            .conditions
            .first()
            .expect("condition");
        assert_eq!(
            condition.kind,
            crate::manual_rule::ManualRuleKind::HostSuffix
        );
        assert_eq!(
            condition.input.read(cx).value(),
            "cache11-lax2.steamcontent.com"
        );
    });
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(window.has_active_dialog(cx), "the rule dialog stays open");
    });
}

#[test]
fn rule_draft_offers_the_process_name_then_the_process_path() {
    let connection = connection(serde_json::json!({
        "metadata": {
            "sniffHost": "cache11-lax2.steamcontent.com",
            "process": " magpie ",
            "processPath": "/Applications/magpie.app/Contents/MacOS/magpie"
        }
    }));

    let draft = super::rule_draft_from_connection(&connection).expect("draft");

    assert_eq!(
        draft
            .prefills
            .iter()
            .map(|prefill| (prefill.kind, prefill.value.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (crate::manual_rule::ManualRuleKind::ProcessName, "magpie"),
            (
                crate::manual_rule::ManualRuleKind::ProcessPath,
                "/Applications/magpie.app/Contents/MacOS/magpie"
            ),
        ]
    );
}

#[test]
fn rule_draft_skips_prefills_that_repeat_its_own_value_or_each_other() {
    let repeated = connection(serde_json::json!({
        "metadata": { "sniffHost": "magpie", "process": "magpie" }
    }));
    assert!(
        super::rule_draft_from_connection(&repeated)
            .expect("draft")
            .prefills
            .is_empty()
    );

    let duplicated = connection(serde_json::json!({
        "metadata": {
            "destinationIP": "203.0.113.7",
            "process": "magpie",
            "processPath": "magpie"
        }
    }));
    let draft = super::rule_draft_from_connection(&duplicated).expect("draft");
    assert_eq!(
        draft
            .prefills
            .iter()
            .map(|prefill| (prefill.kind, prefill.value.as_str()))
            .collect::<Vec<_>>(),
        vec![(crate::manual_rule::ManualRuleKind::ProcessName, "magpie")]
    );
}

#[test]
fn rule_draft_has_no_prefills_without_process_metadata() {
    let connection = connection(serde_json::json!({"metadata": {"destinationIP": "203.0.113.7"}}));

    assert!(
        super::rule_draft_from_connection(&connection)
            .expect("draft")
            .prefills
            .is_empty()
    );
}

#[test]
fn rule_draft_skips_connections_without_a_target() {
    let empty = connection(serde_json::json!({"metadata": {}}));
    assert!(super::rule_draft_from_connection(&empty).is_none());
}

/// A rendered connection row is the whole click-to-prefill path: it must exist in the list,
/// take the click, and open the editor on the host's suffix rule.
#[gpui::test]
fn a_rendered_connection_row_opens_the_rule_editor_prefilled(cx: &mut gpui::TestAppContext) {
    use gpui::{AppContext as _, Modifiers};

    cx.update(crate::init);
    let mut app = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut app = super::ManisApp::with_fixture_controller("http://127.0.0.1:1");
            app.primary_workspace = manis_core::PrimaryWorkspace::Activity;
            app.activity.connections = vec![connection(serde_json::json!({
                "metadata": {
                    "sniffHost": "chat.openai.com",
                    "process": "Safari",
                    "destinationPort": "443",
                    "destinationIP": "203.0.113.10"
                },
                "chains": ["SG-02", "AI 自动选择", "__MANIS_GLOBAL__", "GLOBAL"],
                "rule": "DOMAIN-SUFFIX",
                "rulePayload": "openai.com",
                "download": 14_200_000,
                "upload": 3_100_000
            }))];
            app
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let bounds = cx
        .debug_bounds("activity-connection-0")
        .expect("the connection row renders");
    cx.simulate_click(bounds.center(), Modifiers::none());

    app.read_with(cx, |app, cx| {
        assert_eq!(
            app.manual_rule_editor.state,
            crate::app::ManualRuleEditorState::Creating
        );
        let condition = app
            .manual_rule_editor
            .conditions
            .first()
            .expect("condition");
        assert_eq!(
            condition.kind,
            crate::manual_rule::ManualRuleKind::HostSuffix
        );
        assert_eq!(condition.input.read(cx).value(), "chat.openai.com");
        // The exit the chain reports becomes the draft's target; this fixture has no
        // catalog, so the editor falls back to DIRECT.
        assert!(!app.manual_rule_editor.target.is_empty());
    });
}

/// The chain reads rule, then policy group, then exit, and never shows a runtime group.
#[test]
fn observed_route_reads_from_the_matched_group_to_the_exit_node() {
    let mut connection = connection(serde_json::json!({
        "metadata": {"host": "www.example.com"},
        "rule": "DomainSuffix",
        "rulePayload": "example.com",
        "chains": ["HK05", "__MANIS_GLOBAL__", "GLOBAL"]
    }));
    let chain = super::observed_route(
        &connection,
        Some("Manual rules"),
        crate::localization::Language::SimplifiedChinese,
    );
    assert_eq!(chain.rule, "DomainSuffix example.com");
    assert_eq!(chain.group.as_deref(), Some("Manual rules"));
    assert_eq!(chain.exit.as_deref(), Some("HK05"));

    connection.chains = vec![
        "HK05".to_owned(),
        "Hong Kong".to_owned(),
        "Streaming".to_owned(),
    ];
    let chain = super::observed_route(
        &connection,
        Some("Streaming rules"),
        crate::localization::Language::English,
    );
    assert_eq!(chain.group.as_deref(), Some("Streaming rules"));
    assert_eq!(chain.exit.as_deref(), Some("HK05"));

    // Without a matched rule group the chain falls back to the exit's own policy group.
    let chain = super::observed_route(&connection, None, crate::localization::Language::English);
    assert_eq!(chain.group.as_deref(), Some("Hong Kong"));
}

#[test]
fn observed_route_names_direct_connections_and_missing_rules() {
    let connection = connection(serde_json::json!({
        "metadata": {"host": "www.example.com"},
        "chains": ["DIRECT"]
    }));
    let chain = super::observed_route(
        &connection,
        None,
        crate::localization::Language::SimplifiedChinese,
    );
    assert_eq!(chain.rule, "未匹配规则");
    assert_eq!(chain.group, None);
    assert_eq!(chain.exit.as_deref(), Some("DIRECT"));
}

#[test]
fn activity_target_skips_blank_hosts_and_uses_every_mihomo_fallback() {
    let mut connection = Connection {
        id: Some("fixture".to_owned()),
        metadata: ConnectionMetadata {
            host: Some(String::new()),
            destination_ip: Some("93.184.216.34".to_owned()),
            destination_port: Some("443".to_owned()),
            ..ConnectionMetadata::default()
        },
        upload: 0,
        download: 0,
        start: None,
        chains: Vec::new(),
        provider_chains: Vec::new(),
        rule: None,
        rule_payload: None,
    };

    assert_eq!(
        super::connection_target(&connection, crate::localization::Language::English),
        "93.184.216.34:443"
    );

    connection.metadata.sniff_host = Some("www.example.com".to_owned());
    connection.metadata.remote_destination = Some("203.0.113.10".to_owned());
    assert_eq!(
        super::connection_target(&connection, crate::localization::Language::English),
        "www.example.com:443"
    );

    connection.metadata.sniff_host = None;
    connection.metadata.destination_ip = Some("2001:db8::1".to_owned());
    assert_eq!(
        super::connection_target(&connection, crate::localization::Language::English),
        "[2001:db8::1]:443"
    );

    connection.metadata.destination_ip = None;
    connection.metadata.remote_destination = None;
    assert_eq!(
        super::connection_target(
            &connection,
            crate::localization::Language::SimplifiedChinese
        ),
        "未知目标 · 端口 443"
    );
}

#[test]
fn activity_helpers_humanize_process_names_rules_and_route_filters() {
    assert_eq!(
        super::humanize_process_name("Google Chrome Helper (Aperitif)"),
        "Google Chrome"
    );
    assert_eq!(super::humanize_process_name("Arc Helper"), "Arc");
    assert_eq!(
        super::humanize_process_name("/Applications/Telegram.app/Contents/MacOS/Telegram"),
        "Telegram"
    );
    assert_eq!(
        super::format_rule_kind(
            "DomainSuffix",
            crate::localization::Language::SimplifiedChinese
        ),
        "域名"
    );
    assert_eq!(
        super::format_rule_kind(
            "ProcessName",
            crate::localization::Language::SimplifiedChinese
        ),
        "进程"
    );
    assert_eq!(
        super::format_rule_kind("GeoIP", crate::localization::Language::SimplifiedChinese),
        "地区"
    );
    assert_eq!(
        super::format_rule_kind("Match", crate::localization::Language::SimplifiedChinese),
        "兜底"
    );

    let proxied = connection(serde_json::json!({
        "chains": ["JP 01", "默认兜底", "__MANIS_GLOBAL__", "GLOBAL"]
    }));
    let direct = connection(serde_json::json!({ "chains": ["DIRECT"] }));
    let rejected = connection(serde_json::json!({ "chains": ["REJECT"] }));
    assert_eq!(
        super::classify_connection_route(&proxied),
        super::ActivityRouteFilter::Proxied
    );
    assert_eq!(
        super::classify_connection_route(&direct),
        super::ActivityRouteFilter::Direct
    );
    assert_eq!(
        super::classify_connection_route(&rejected),
        super::ActivityRouteFilter::Rejected
    );
}
