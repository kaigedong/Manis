use super::compile;

fn config() -> String {
    serde_json::json!({
        "mode": "rule",
        "mixed_port": 7890,
        "subscriptions": [{
            "name": "测试订阅",
            "url": "https://example.com/sub.yaml",
            "enabled": true
        }],
        "nodes": [{
            "link": "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?encryption=none&security=tls&type=ws&path=%2Fmanis#手动节点",
            "enabled": true
        }],
        "groups": [{
            "name": "自动选择",
            "strategy": "urltest",
            "subscription_indexes": [0],
            "node_indexes": [0]
        }],
        "rules": "HOST-SUFFIX,example.com,DIRECT\nHOST-KEYWORD,test,自动选择"
    })
    .to_string()
}

#[test]
fn compiles_the_same_profile_shape_as_desktop() {
    let envelope = compile(&config(), 3).expect("config compiles");
    let value: serde_json::Value = serde_json::from_str(&envelope).expect("envelope is json");
    let yaml = value["yaml"].as_str().expect("yaml is present");

    assert!(yaml.contains("file-descriptor: 3"));
    assert!(yaml.contains("MATCH,__MANIS_GLOBAL__"));
    assert!(yaml.contains("\"自动选择\""));
    assert!(yaml.contains("url-test"));
    assert!(yaml.contains("DOMAIN-SUFFIX,example.com,DIRECT"));
    assert_eq!(value["providers"], 1);
    assert_eq!(value["nodes"], 1);
    assert_eq!(value["groups"], 2); // the user group plus the hidden global selector
}

#[test]
fn reports_a_missing_policy_and_falls_back_to_global() {
    let mut value: serde_json::Value = serde_json::from_str(&config()).expect("fixture parses");
    value["rules"] = serde_json::json!("HOST-SUFFIX,example.com,不存在的组");
    let envelope = compile(&value.to_string(), 3).expect("config compiles");
    let result: serde_json::Value = serde_json::from_str(&envelope).expect("json");
    let warnings = result["warnings"].as_array().expect("warnings");
    assert!(
        warnings
            .iter()
            .any(|warning| warning.as_str().unwrap_or_default().contains("不存在的组"))
    );
}

#[test]
fn a_keyword_group_reaches_the_core_as_a_filter() {
    let mut value: serde_json::Value = serde_json::from_str(&config()).expect("fixture parses");
    value["groups"] = serde_json::json!([{
        "name": "香港",
        "strategy": "select",
        "subscription_indexes": [0],
        "node_indexes": [],
        "filter": "^(HK 01|HK 02)$"
    }]);
    let envelope = compile(&value.to_string(), 3).expect("config compiles");
    let result: serde_json::Value = serde_json::from_str(&envelope).expect("json");
    let yaml = result["yaml"].as_str().expect("yaml");
    assert!(
        yaml.contains("filter:"),
        "the group filter is missing from the rendered profile:\n{yaml}"
    );
    assert!(yaml.contains("HK 01"));
}

#[test]
fn rejects_an_empty_workspace() {
    let error = compile("{}", 3).expect_err("empty workspace fails");
    assert!(error.contains("订阅或节点"));
}

#[test]
fn maps_direct_and_reject_policies() {
    let mut value: serde_json::Value = serde_json::from_str(&config()).expect("fixture parses");
    value["rules"] = serde_json::json!("HOST-SUFFIX,cn,DIRECT\nHOST-SUFFIX,ads.example,REJECT");
    let envelope = compile(&value.to_string(), 3).expect("config compiles");
    let result: serde_json::Value = serde_json::from_str(&envelope).expect("json");
    let yaml = result["yaml"].as_str().expect("yaml");
    assert!(yaml.contains("DOMAIN-SUFFIX,cn,DIRECT"));
    assert!(yaml.contains("DOMAIN-SUFFIX,ads.example,REJECT"));
}

#[test]
fn compiles_structured_rules_with_desktop_kinds() {
    let mut value: serde_json::Value = serde_json::from_str(&config()).expect("fixture parses");
    value["subscriptions"][0]["cache_path"] = serde_json::json!("./proxy_providers/sub-test.yaml");
    value["rule_entries"] = serde_json::json!([
        {"kind": "DOMAIN-SUFFIX", "value": "example.com", "policy": "DIRECT"},
        {"kind": "IP-CIDR", "value": "10.0.0.0/8", "policy": "REJECT"},
        {"kind": "GEOIP", "value": "cn", "policy": "DIRECT"},
        {"kind": "DST-PORT", "value": "443", "policy": "自动选择"},
        {"kind": "FINAL", "value": "", "policy": "DIRECT"}
    ]);
    let envelope = compile(&value.to_string(), 3).expect("config compiles");
    let result: serde_json::Value = serde_json::from_str(&envelope).expect("json");
    let yaml = result["yaml"].as_str().expect("yaml");
    assert!(yaml.contains("path: \"./proxy_providers/sub-test.yaml\""));
    assert!(yaml.contains("DOMAIN-SUFFIX,example.com,DIRECT"));
    assert!(yaml.contains("IP-CIDR,10.0.0.0/8,REJECT,no-resolve"));
    assert!(yaml.contains("GEOIP,CN,DIRECT"));
    assert!(yaml.contains("DST-PORT,443,"));
    assert!(yaml.contains("MATCH,DIRECT"));
}

fn fixture() -> serde_json::Value {
    serde_json::from_str(&config()).expect("fixture parses")
}

/// The rendered config plus its warnings, which is all the app can observe.
fn compiled(value: &serde_json::Value) -> (String, Vec<String>) {
    let envelope = compile(&value.to_string(), 3).expect("config compiles");
    let result: serde_json::Value = serde_json::from_str(&envelope).expect("json");
    let yaml = result["yaml"].as_str().expect("yaml").to_owned();
    let warnings = result["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .map(|warning| warning.as_str().unwrap_or_default().to_owned())
        .collect();
    (yaml, warnings)
}

/// Asserts these fragments appear in this order, which is the order the core evaluates.
fn assert_in_order(yaml: &str, fragments: &[&str]) {
    let mut cursor = 0;
    for fragment in fragments {
        let found = yaml[cursor..]
            .find(fragment)
            .unwrap_or_else(|| panic!("{fragment} is missing from the compiled rules:\n{yaml}"));
        cursor += found + fragment.len();
    }
}

fn desktop_kind_entries() -> serde_json::Value {
    serde_json::json!([
        {"kind": "DOMAIN-SUFFIX", "value": "example.com", "policy": "DIRECT"},
        {"kind": "IP-CIDR", "value": "10.0.0.0/8", "policy": "REJECT"},
        {"kind": "GEOIP", "value": "cn", "policy": "DIRECT"},
        {"kind": "DST-PORT", "value": "443", "policy": "自动选择"},
        {"kind": "FINAL", "value": "", "policy": "DIRECT"}
    ])
}

#[test]
fn a_group_compiles_before_the_manual_list_and_pins_the_group_policy() {
    let mut value = fixture();
    value["rule_groups"] = serde_json::json!([
        {"id": "rg-1", "name": "工作", "policy": "自动选择", "enabled": true}
    ]);
    value["rule_entries"] = serde_json::json!([
        {"kind": "DOMAIN-SUFFIX", "value": "corp.example", "policy": "DIRECT", "group_id": "rg-1"},
        {"kind": "DOMAIN-SUFFIX", "value": "example.com", "policy": "REJECT"},
        {"kind": "DOMAIN-KEYWORD", "value": "intranet", "policy": "REJECT", "group_id": "rg-1"}
    ]);

    let (yaml, warnings) = compiled(&value);

    assert_in_order(
        &yaml,
        &[
            "DOMAIN-SUFFIX,corp.example,自动选择",
            "DOMAIN-KEYWORD,intranet,自动选择",
            "DOMAIN-SUFFIX,example.com,REJECT",
        ],
    );
    assert!(
        !yaml.contains("DOMAIN-SUFFIX,corp.example,DIRECT"),
        "a group rule must ignore its own policy:\n{yaml}"
    );
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
}

#[test]
fn a_disabled_group_contributes_no_rules() {
    let mut value = fixture();
    value["rule_groups"] = serde_json::json!([
        {"id": "rg-1", "name": "工作", "policy": "自动选择", "enabled": false}
    ]);
    value["rule_entries"] = serde_json::json!([
        {"kind": "DOMAIN-SUFFIX", "value": "corp.example", "policy": "DIRECT", "group_id": "rg-1"},
        {"kind": "DOMAIN-SUFFIX", "value": "example.com", "policy": "REJECT"}
    ]);

    let (yaml, warnings) = compiled(&value);

    assert!(
        !yaml.contains("corp.example"),
        "a disabled group must not contribute rules:\n{yaml}"
    );
    assert!(yaml.contains("DOMAIN-SUFFIX,example.com,REJECT"));
    assert_eq!(warnings, Vec::<String>::new());
}

#[test]
fn a_rule_naming_no_group_stays_in_the_manual_list() {
    let mut value = fixture();
    value["rule_groups"] = serde_json::json!([
        {"id": "rg-1", "name": "工作", "policy": "自动选择", "enabled": true}
    ]);
    value["rule_entries"] = serde_json::json!([
        {"kind": "DOMAIN-SUFFIX", "value": "unknown.example", "policy": "DIRECT", "group_id": "rg-gone"},
        {"kind": "DOMAIN-SUFFIX", "value": "empty.example", "policy": "DIRECT", "group_id": ""},
        {"kind": "DOMAIN-SUFFIX", "value": "absent.example", "policy": "DIRECT"},
        {"kind": "DOMAIN-SUFFIX", "value": "corp.example", "policy": "REJECT", "group_id": "rg-1"}
    ]);

    let (yaml, warnings) = compiled(&value);

    assert_in_order(
        &yaml,
        &[
            "DOMAIN-SUFFIX,corp.example,自动选择",
            "DOMAIN-SUFFIX,unknown.example,DIRECT",
            "DOMAIN-SUFFIX,empty.example,DIRECT",
            "DOMAIN-SUFFIX,absent.example,DIRECT",
        ],
    );
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
}

#[test]
fn a_group_target_that_names_no_policy_falls_back_to_the_global_group() {
    let mut value = fixture();
    value["rule_groups"] = serde_json::json!([
        {"id": "rg-1", "name": "工作", "policy": "不存在的组", "enabled": true}
    ]);
    value["rule_entries"] = serde_json::json!([
        {"kind": "DOMAIN-SUFFIX", "value": "corp.example", "policy": "REJECT", "group_id": "rg-1"}
    ]);

    let (yaml, warnings) = compiled(&value);

    assert!(
        yaml.contains("DOMAIN-SUFFIX,corp.example,__MANIS_GLOBAL__"),
        "the group must fall back to the global group:\n{yaml}"
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("规则组 工作：策略 不存在的组 不存在")),
        "missing group policy warning: {warnings:?}"
    );
}

#[test]
fn a_final_rule_inside_a_group_is_skipped() {
    let mut value = fixture();
    value["rule_groups"] = serde_json::json!([
        {"id": "rg-1", "name": "工作", "policy": "自动选择", "enabled": true}
    ]);
    value["rule_entries"] = serde_json::json!([
        {"kind": "FINAL", "value": "", "policy": "自动选择", "group_id": "rg-1"},
        {"kind": "DOMAIN-SUFFIX", "value": "corp.example", "policy": "REJECT", "group_id": "rg-1"},
        {"kind": "FINAL", "value": "", "policy": "DIRECT"}
    ]);

    let (yaml, warnings) = compiled(&value);

    assert!(
        warnings
            .iter()
            .any(|warning| warning == "规则组 工作 内的最终规则已忽略"),
        "missing skipped-final warning: {warnings:?}"
    );
    assert!(yaml.contains("DOMAIN-SUFFIX,corp.example,自动选择"));
    assert_eq!(
        yaml.matches("MATCH,").count(),
        1,
        "only the manual final rule may anchor the list:\n{yaml}"
    );
    assert!(yaml.contains("MATCH,DIRECT"));
}

#[test]
fn a_workspace_without_rule_groups_compiles_the_same_rules() {
    let mut value = fixture();
    value["rule_entries"] = desktop_kind_entries();
    let mut explicit_empty = value.clone();
    explicit_empty["rule_groups"] = serde_json::json!([]);

    let (yaml, warnings) = compiled(&value);
    let (empty_yaml, empty_warnings) = compiled(&explicit_empty);

    assert_eq!(
        yaml, empty_yaml,
        "an absent or empty group list must not change the config"
    );
    assert_eq!(warnings, empty_warnings);
    assert!(yaml.contains("DOMAIN-SUFFIX,example.com,DIRECT"));
    assert!(yaml.contains("IP-CIDR,10.0.0.0/8,REJECT,no-resolve"));
    assert!(yaml.contains("GEOIP,CN,DIRECT"));
    assert!(yaml.contains("DST-PORT,443,"));
    assert!(yaml.contains("MATCH,DIRECT"));
}

#[test]
fn duplicate_group_names_warn_and_each_group_keeps_its_own_policy() {
    let mut value = fixture();
    value["rule_groups"] = serde_json::json!([
        {"id": "rg-1", "name": "工作", "policy": "DIRECT", "enabled": true},
        {"id": "rg-2", "name": "工作", "policy": "REJECT", "enabled": true}
    ]);
    value["rule_entries"] = serde_json::json!([
        {"kind": "DOMAIN-SUFFIX", "value": "direct.example", "policy": "自动选择", "group_id": "rg-1"},
        {"kind": "DOMAIN-SUFFIX", "value": "reject.example", "policy": "自动选择", "group_id": "rg-2"}
    ]);

    let (yaml, warnings) = compiled(&value);

    assert_in_order(
        &yaml,
        &[
            "DOMAIN-SUFFIX,direct.example,DIRECT",
            "DOMAIN-SUFFIX,reject.example,REJECT",
        ],
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("规则组 工作：名称重复")),
        "missing duplicate name warning: {warnings:?}"
    );
}

#[test]
fn a_group_with_a_blank_name_policy_or_id_is_skipped_with_a_warning() {
    let mut value = fixture();
    value["rule_groups"] = serde_json::json!([
        {"id": "rg-1", "name": "  ", "policy": "DIRECT", "enabled": true},
        {"id": "rg-2", "name": "工作", "policy": "", "enabled": true},
        {"id": "rg-3", "name": "出差", "policy": "DIRECT", "enabled": true}
    ]);
    value["rule_entries"] = serde_json::json!([
        {"kind": "DOMAIN-SUFFIX", "value": "corp.example", "policy": "REJECT", "group_id": "rg-3"}
    ]);

    let (yaml, warnings) = compiled(&value);

    assert!(yaml.contains("DOMAIN-SUFFIX,corp.example,DIRECT"));
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("规则组 1：名称、ID 或策略为空")),
        "missing blank group warning: {warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("规则组 2：名称、ID 或策略为空")),
        "missing blank policy warning: {warnings:?}"
    );
}

#[test]
fn warnings_keep_the_rule_entry_number_for_group_and_manual_rows() {
    let mut value = fixture();
    value["rule_groups"] = serde_json::json!([
        {"id": "rg-1", "name": "工作", "policy": "DIRECT", "enabled": true}
    ]);
    value["rule_entries"] = serde_json::json!([
        {"kind": "DOMAIN-SUFFIX", "value": "corp.example", "policy": "自动选择", "group_id": "rg-1"},
        {"kind": "DOMAIN-SUFFIX", "value": "bad,value", "policy": "自动选择", "group_id": "rg-1"},
        {"kind": "NOPE", "value": "anything", "policy": "DIRECT"}
    ]);

    let (_, warnings) = compiled(&value);

    assert!(
        warnings
            .iter()
            .any(|warning| warning == "规则 2：匹配内容无效，已忽略"),
        "a group row keeps its index in rule_entries: {warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning == "规则 3：不支持的类型 NOPE"),
        "a manual row keeps its index in rule_entries: {warnings:?}"
    );
}

#[test]
fn compiles_remote_rule_sources_in_unified_order_with_default_target_and_eight_dns() {
    let mut value = fixture();
    value["system_dns"] = serde_json::json!([
        "https://1.1.1.1/dns-query",
        "https://8.8.8.8/dns-query",
        "https://9.9.9.9/dns-query",
        "https://223.5.5.5/dns-query",
        "https://223.6.6.6/dns-query",
        "https://1.0.0.1/dns-query",
        "https://8.8.4.4/dns-query",
        "https://119.29.29.29/dns-query"
    ]);
    value["groups"] = serde_json::json!([
        {
            "name": "自动选择",
            "icon": "bolt",
            "strategy": "url-test",
            "tolerance": 80,
            "interval_secs": 180,
            "subscription_indexes": [0],
            "node_indexes": [0]
        },
        {
            "name": "AI 平台",
            "icon": "shield",
            "strategy": "select",
            "direct_policies": ["自动选择", "DIRECT"]
        }
    ]);
    value["rule_groups"] = serde_json::json!([
        {"id": "rg-1", "name": "工作", "policy": "DIRECT", "enabled": true}
    ]);
    value["remote_rule_sources"] = serde_json::json!([
        {
            "id": "qx-ai",
            "name": "AI 规则集",
            "target": "AI 平台",
            "enabled": true,
            "content": "HOST-SUFFIX,openai.com,Proxy\npayload:\n  - '+.anthropic.com'\n  - 'DOMAIN,claude.ai'\n"
        }
    ]);
    value["rule_entries"] = serde_json::json!([
        {"kind": "DOMAIN-SUFFIX", "value": "corp.example", "policy": "REJECT", "group_id": "rg-1"},
        {"kind": "DOMAIN", "value": "manual.example", "policy": "自动选择"}
    ]);
    value["rule_group_order"] = serde_json::json!(["qx-ai", "manual", "rg-1"]);
    value["default_rule_target"] = serde_json::json!("DIRECT");

    let (yaml, warnings) = compiled(&value);
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    assert!(yaml.contains("https://119.29.29.29/dns-query"), "{yaml}");
    assert!(yaml.contains("DOMAIN-SUFFIX,openai.com,AI 平台"), "{yaml}");
    assert!(
        yaml.contains("DOMAIN-SUFFIX,anthropic.com,AI 平台"),
        "{yaml}"
    );
    assert!(yaml.contains("DOMAIN,claude.ai,AI 平台"), "{yaml}");
    assert!(yaml.contains("MATCH,DIRECT"), "{yaml}");

    let ai_pos = yaml.find("DOMAIN-SUFFIX,openai.com,AI 平台").unwrap();
    let manual_pos = yaml.find("DOMAIN,manual.example,自动选择").unwrap();
    let work_pos = yaml.find("DOMAIN-SUFFIX,corp.example,DIRECT").unwrap();
    assert!(
        ai_pos < manual_pos && manual_pos < work_pos,
        "order mismatch:\n{yaml}"
    );
}

#[test]
fn tailscale_disabled_keeps_android_yaml_identical_and_enabled_precedes_lan_direct() {
    let mut baseline = fixture();
    baseline["rule_entries"] = serde_json::json!([
        {"kind": "IP-CIDR", "value": "192.168.0.0/16", "policy": "DIRECT"},
        {"kind": "GEOIP", "value": "CN", "policy": "DIRECT"}
    ]);
    let (baseline_yaml, _) = compiled(&baseline);

    let mut disabled = baseline.clone();
    disabled["tailscale"] = serde_json::json!({
        "enabled": false,
        "auth_key": "tskey-auth-unused",
        "hostname": "pixel-9",
        "subnet_cidrs": ["192.168.3.0/24"],
        "exit_node": "100.64.0.9"
    });
    let (disabled_yaml, _) = compiled(&disabled);
    assert_eq!(disabled_yaml, baseline_yaml);

    let mut enabled = baseline;
    enabled["tailscale"] = serde_json::json!({
        "enabled": true,
        "auth_key": "tskey-auth-mobile",
        "hostname": "Pixel-9",
        "subnet_cidrs": ["192.168.3.42/24", "100.64.0.0/10"],
        "exit_node": "100.64.0.9"
    });
    let (yaml, warnings) = compiled(&enabled);
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    assert!(yaml.contains("type: \"tailscale\""), "{yaml}");
    assert!(yaml.contains("hostname: \"pixel-9\""), "{yaml}");
    assert!(yaml.contains("accept-routes: true"), "{yaml}");
    assert!(yaml.contains("ephemeral: false"), "{yaml}");
    assert!(yaml.contains("exit-node: \"100.64.0.9\""), "{yaml}");
    assert!(yaml.contains("tailscale://Tailscale"), "{yaml}");
    assert!(yaml.contains("+.ts.net"), "{yaml}");
    assert!(!yaml.contains("route-exclude-address"), "{yaml}");

    let ts_v4 = yaml
        .find("IP-CIDR,100.64.0.0/10,Tailscale,no-resolve")
        .unwrap();
    let ts_v6 = yaml
        .find("IP-CIDR6,fd7a:115c:a1e0::/48,Tailscale,no-resolve")
        .unwrap();
    let ts_dns_v4 = yaml
        .find("AND,((DOMAIN-SUFFIX,ts.net),(IP-CIDR,100.64.0.0/10)),Tailscale")
        .unwrap();
    let ts_dns_v6 = yaml
        .find("AND,((DOMAIN-SUFFIX,ts.net),(IP-CIDR6,fd7a:115c:a1e0::/48)),Tailscale")
        .unwrap();
    let home = yaml
        .find("IP-CIDR,192.168.3.0/24,Tailscale,no-resolve")
        .unwrap();
    let lan = yaml
        .find("IP-CIDR,192.168.0.0/16,DIRECT,no-resolve")
        .unwrap();
    assert!(!yaml.contains("DOMAIN-SUFFIX,ts.net,Tailscale"));
    assert!(
        ts_v4 < ts_v6
            && ts_v6 < ts_dns_v4
            && ts_dns_v4 < ts_dns_v6
            && ts_dns_v6 < home
            && home < lan
    );
}

#[test]
fn android_allows_standalone_tailscale_without_subscriptions_or_nodes() {
    let value = serde_json::json!({
        "mode": "rule",
        "mixed_port": 7890,
        "subscriptions": [],
        "nodes": [],
        "tailscale": {
            "enabled": true,
            "subnet_cidrs": ["192.168.3.0/24"]
        }
    });
    let (yaml, warnings) = compiled(&value);
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    assert!(yaml.contains("hostname: \"manis-android\""), "{yaml}");
    assert!(yaml.contains("IP-CIDR,192.168.3.0/24,Tailscale,no-resolve"));
    assert!(yaml.contains("MATCH,DIRECT"));
}

#[test]
fn invalid_cidr_process_path_asn_and_port_warn_without_failing_compile() {
    let mut value = fixture();
    value["rule_entries"] = serde_json::json!([
        {"kind": "IP-CIDR", "value": "10.0.0.0", "policy": "DIRECT"},
        {"kind": "IP-CIDR", "value": "not-an-ip/24", "policy": "DIRECT"},
        {"kind": "IP-CIDR", "value": "10.0.0.0/33", "policy": "DIRECT"},
        {"kind": "IP6-CIDR", "value": "2001:db8::/129", "policy": "DIRECT"},
        {"kind": "IP-CIDR", "value": "10.0.0.0/24/8", "policy": "DIRECT"},
        {"kind": "IP-CIDR", "value": "10.0.0.0/8", "policy": "DIRECT"},
        {"kind": "IP6-CIDR", "value": "2001:db8::/32", "policy": "DIRECT"},
        {"kind": "PROCESS-PATH", "value": "curl", "policy": "DIRECT"},
        {"kind": "PROCESS-PATH", "value": "/usr/bin/curl", "policy": "DIRECT"},
        {"kind": "IP-ASN", "value": "AS0", "policy": "DIRECT"},
        {"kind": "IP-ASN", "value": "AS13335", "policy": "DIRECT"},
        {"kind": "DST-PORT", "value": "0", "policy": "DIRECT"},
        {"kind": "DST-PORT", "value": "443", "policy": "DIRECT"}
    ]);

    let (yaml, warnings) = compiled(&value);
    assert!(yaml.contains("IP-CIDR,10.0.0.0/8,DIRECT,no-resolve"));
    assert!(yaml.contains("IP-CIDR6,2001:db8::/32,DIRECT,no-resolve"));
    assert!(yaml.contains("PROCESS-PATH,/usr/bin/curl,DIRECT"));
    assert!(yaml.contains("IP-ASN,13335,DIRECT,no-resolve"));
    assert!(yaml.contains("DST-PORT,443,DIRECT"));
    assert!(!yaml.contains("not-an-ip"));
    assert!(!yaml.contains("10.0.0.0/33"));
    assert!(!yaml.contains("2001:db8::/129"));
    assert!(!yaml.contains("PROCESS-PATH,curl,"));
    assert_eq!(warnings.len(), 8, "unexpected warnings: {warnings:?}");
    assert!(
        warnings
            .iter()
            .any(|warning| warning == "规则 1：CIDR 格式无效，已忽略")
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning == "规则 2：CIDR 格式无效，已忽略")
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning == "规则 3：CIDR 格式无效，已忽略")
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning == "规则 4：CIDR 格式无效，已忽略")
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning == "规则 5：CIDR 格式无效，已忽略")
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning == "规则 8：进程路径缺少路径分隔符，已忽略")
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning == "规则 10：ASN 无效，已忽略")
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning == "规则 12：端口无效，已忽略")
    );
}
