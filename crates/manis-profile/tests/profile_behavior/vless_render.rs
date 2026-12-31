use super::*;

#[test]
fn vless_share_link_compiles_into_a_direct_proxy_and_policy_reference() {
    let vless = VlessProxy::parse_share_link(
        "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?encryption=none&security=reality&type=grpc&sni=cdn.example.invalid&fp=chrome&pbk=fixture-public-key&sid=0123456789abcdef&serviceName=manis#Tokyo%20Edge",
    )
    .expect("supported fixture VLESS link should parse");
    let proxy_name = vless.name().clone();
    let mut profile = Profile::qx_default(fixture_secret()).expect("default profile is valid");
    profile.proxies.push(OutboundProxy::Vless(vless));
    let PolicyGroupKind::Select { proxies, .. } = &mut profile.groups[0].kind else {
        panic!("the hidden global exit is a select group");
    };
    proxies.insert(0, PolicyRef::Proxy(proxy_name));

    let yaml = render_mihomo_yaml(&profile).expect("profile with VLESS renders");

    assert!(yaml.contains("proxies:\n  - name: \"Tokyo Edge\""));
    assert!(yaml.contains("type: \"vless\""));
    assert!(yaml.contains("server: \"edge.example.invalid\""));
    assert!(yaml.contains("port: 443"));
    assert!(yaml.contains("uuid: \"00000000-0000-4000-8000-000000000000\""));
    assert!(yaml.contains("network: \"grpc\""));
    assert!(yaml.contains("tls: true"));
    assert!(yaml.contains("servername: \"cdn.example.invalid\""));
    assert!(yaml.contains("client-fingerprint: \"chrome\""));
    assert!(yaml.contains("public-key: \"fixture-public-key\""));
    assert!(yaml.contains("short-id: \"0123456789abcdef\""));
    assert!(yaml.contains("support-x25519mlkem768: true"));
    assert!(yaml.contains("grpc-service-name: \"manis\""));
    assert!(yaml.contains("- \"Tokyo Edge\""));
    assert!(
        yaml.find("proxies:").expect("direct proxies section")
            < yaml.find("proxy-providers:").expect("providers section")
    );
}

#[test]
fn vless_reality_tcp_accepts_an_empty_optional_header_type() {
    let vless = VlessProxy::parse_share_link(
        "vless://00000000-0000-4000-8000-000000000000@198.51.100.7:443?security=reality&encryption=none&pbk=fixture_reality-public-key&headerType=&fp=chrome&type=tcp&flow=xtls-rprx-vision&sni=cdn.example.invalid#Reality%20TCP",
    )
    .expect("an empty optional headerType should behave like an omitted field");
    let yaml = render_mihomo_yaml(
        &Profile::qx_sources(Vec::new(), vec![vless], 17_890)
            .expect("Reality TCP fixture should build a profile"),
    )
    .expect("Reality TCP fixture should render");

    assert!(yaml.contains("name: \"Reality TCP\""));
    assert!(yaml.contains("network: \"tcp\""));
    assert!(yaml.contains("flow: \"xtls-rprx-vision\""));
    assert!(yaml.contains("servername: \"cdn.example.invalid\""));
    assert!(yaml.contains("public-key: \"fixture_reality-public-key\""));
    assert!(yaml.contains("support-x25519mlkem768: true"));
}

#[test]
fn vless_reality_support_x25519mlkem768_parses_defaults_and_validates_strictly() {
    let explicit_true = VlessProxy::parse_share_link(
        "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?encryption=none&security=reality&type=tcp&flow=xtls-rprx-vision&sni=cdn.example.invalid&fp=chrome&pbk=fixture-public-key&sid=0123456789abcdef&support-x25519mlkem768=true#MLKEM%20True",
    )
    .expect("support-x25519mlkem768=true should parse");
    assert_eq!(explicit_true.reality_support_x25519mlkem768(), Some(true));
    let yaml_true = render_mihomo_yaml(
        &Profile::qx_sources(Vec::new(), vec![explicit_true], 17_890).expect("valid profile"),
    )
    .expect("renders yaml");
    assert!(yaml_true.contains("support-x25519mlkem768: true"));

    let explicit_one = VlessProxy::parse_share_link(
        "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?security=reality&pbk=fixture-public-key&support-x25519mlkem768=1#MLKEM%20One",
    )
    .expect("support-x25519mlkem768=1 should parse");
    assert_eq!(explicit_one.reality_support_x25519mlkem768(), Some(true));

    let explicit_false = VlessProxy::parse_share_link(
        "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?security=reality&pbk=fixture-public-key&support-x25519mlkem768=false#MLKEM%20False",
    )
    .expect("support-x25519mlkem768=false should parse");
    assert_eq!(explicit_false.reality_support_x25519mlkem768(), Some(false));
    let yaml_false = render_mihomo_yaml(
        &Profile::qx_sources(Vec::new(), vec![explicit_false], 17_890).expect("valid profile"),
    )
    .expect("renders yaml");
    assert!(yaml_false.contains("support-x25519mlkem768: false"));

    let explicit_zero = VlessProxy::parse_share_link(
        "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?security=reality&pbk=fixture-public-key&support-x25519mlkem768=0#MLKEM%20Zero",
    )
    .expect("support-x25519mlkem768=0 should parse");
    assert_eq!(explicit_zero.reality_support_x25519mlkem768(), Some(false));

    let empty_value = VlessProxy::parse_share_link(
        "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?security=reality&pbk=fixture-public-key&support-x25519mlkem768=#MLKEM%20Empty",
    )
    .expect("empty support-x25519mlkem768 should behave like omitted");
    assert_eq!(empty_value.reality_support_x25519mlkem768(), None);
    let yaml_empty = render_mihomo_yaml(
        &Profile::qx_sources(Vec::new(), vec![empty_value], 17_890).expect("valid profile"),
    )
    .expect("renders yaml");
    assert!(yaml_empty.contains("support-x25519mlkem768: true"));

    assert_eq!(
        VlessProxy::parse_share_link(
            "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?security=reality&pbk=fixture-public-key&support-x25519mlkem768=invalid#Bad",
        ),
        Err(ProfileError::InvalidVless)
    );
    assert_eq!(
        VlessProxy::parse_share_link(
            "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?security=tls&sni=cdn.example.invalid&support-x25519mlkem768=true#BadTls",
        ),
        Err(ProfileError::UnsupportedVless)
    );
    assert_eq!(
        VlessProxy::parse_share_link(
            "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?security=none&support-x25519mlkem768=false#BadNone",
        ),
        Err(ProfileError::UnsupportedVless)
    );
}

#[test]
fn vless_parser_is_fail_closed_and_redacts_credentials() {
    let input = "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?encryption=none&security=tls&type=ws&path=%2Fmanis&host=cdn.example.invalid#Saved";
    let vless = VlessProxy::parse_share_link(input).expect("supported fixture should parse");
    let debug = format!("{vless:?}");

    assert_eq!(debug, "VlessProxy(<redacted>)");
    assert!(!debug.contains("00000000"));
    assert!(!debug.contains("cdn.example.invalid"));
    assert!(VlessProxy::parse_share_link(
        "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?encryption=none&security=tls&type=ws&unsupported=secret-value#Saved",
    )
    .is_err());
    assert!(VlessProxy::parse_share_link(
        "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?encryption=none&type=ws&type=grpc#Saved",
    )
    .is_err());
    assert!(VlessProxy::parse_share_link(
        "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?encryption=auto#Bad",
    )
    .is_err());
    assert!(VlessProxy::parse_share_link(
        "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?security=none&sni=cdn.example.invalid#Bad",
    )
    .is_err());
    assert!(VlessProxy::parse_share_link(
        "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?security=reality&pbk=&type=tcp#Bad",
    )
    .is_err());
}
