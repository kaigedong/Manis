//! Private wire documents: the typed profile remains the validation boundary.
//! Never log these trees or serializer errors: both may contain subscription/node credentials.

mod mihomo;

pub(super) use mihomo::{render as mihomo, render_android as mihomo_android};

use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};
use serde_json::Value;

/// Preserve the existing human-readable double-quoted values without implementing YAML escaping.
/// Keys and indentation are handled by serde-saphyr; object insertion order is deterministic.
struct QuotedYaml<'a>(&'a Value);

impl Serialize for QuotedYaml<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Value::String(value) => serde_saphyr::DoubleQuoted(value).serialize(serializer),
            Value::Array(values) => {
                let mut sequence = serializer.serialize_seq(Some(values.len()))?;
                for value in values {
                    sequence.serialize_element(&Self(value))?;
                }
                sequence.end()
            }
            Value::Object(values) => {
                let mut map = serializer.serialize_map(Some(values.len()))?;
                for (key, value) in values {
                    map.serialize_entry(key, &Self(value))?;
                }
                map.end()
            }
            value => value.serialize(serializer),
        }
    }
}

fn optional(document: &mut Value, key: &str, value: Option<&str>) {
    if let Some(value) = value {
        document[key] = value.into();
    }
}

#[cfg(test)]
mod tests {
    use crate::{Profile, SecretUrl, VlessProxy, VlessTransport, render_mihomo_yaml};
    use serde_json::{Value, json};

    fn proxy() -> VlessProxy {
        VlessProxy::parse_share_link("vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?security=tls&type=tcp&sni=cdn.example.invalid#Fixture").unwrap()
    }

    #[test]
    fn yaml_scalar_style_preserves_unicode_escapes_and_ambiguous_strings() {
        let value = json!({"true": ["null", "true", "001", "1e3", "港澳😀", "quote\" slash\\", "line\n\t\r", "\u{0085}\u{2028}\u{2029}"]});
        let yaml = serde_saphyr::to_string(&super::QuotedYaml(&value)).unwrap();
        let decoded: Value = serde_saphyr::from_str(&yaml).unwrap();
        assert_eq!(decoded, value);
    }

    #[test]
    fn mihomo_preserves_each_transport_options_shape() {
        let path = Some("/socket?query=\"quoted\"\\path".to_owned());
        let host = Some("cdn.example.invalid".to_owned());
        let scalar = json!({"path": path, "headers": {"Host": host}});
        let lists = json!({"path": [path], "headers": {"Host": [host]}});
        for (transport, network, key, expected) in [
            (VlessTransport::Tcp, "tcp", "tcp-opts", Value::Null),
            (
                VlessTransport::Ws {
                    path: path.clone(),
                    host: host.clone(),
                },
                "ws",
                "ws-opts",
                scalar.clone(),
            ),
            (
                VlessTransport::Http {
                    path: path.clone(),
                    host: host.clone(),
                },
                "http",
                "http-opts",
                lists.clone(),
            ),
            (
                VlessTransport::H2 {
                    path: path.clone(),
                    host: host.clone(),
                },
                "h2",
                "h2-opts",
                lists,
            ),
            (
                VlessTransport::Grpc {
                    service_name: Some("service".into()),
                },
                "grpc",
                "grpc-opts",
                json!({"grpc-service-name": "service"}),
            ),
            (
                VlessTransport::Xhttp {
                    path,
                    host,
                    mode: Some("auto".into()),
                },
                "xhttp",
                "xhttp-opts",
                json!({"path": scalar["path"], "headers": scalar["headers"], "mode": "auto"}),
            ),
        ] {
            let mut proxy = proxy();
            proxy.transport = transport;
            let profile = Profile::qx_sources(vec![], vec![proxy], 17890).unwrap();
            let yaml = render_mihomo_yaml(&profile).unwrap();
            assert_eq!(yaml, render_mihomo_yaml(&profile).unwrap());
            let document: Value = serde_saphyr::from_str(&yaml).unwrap();
            assert_eq!(document["proxies"][0]["network"], network);
            assert_eq!(document["proxies"][0][key], expected);
            assert_eq!(document["proxies"][0]["port"], 443);
            assert_eq!(document["proxies"][0]["tls"], true);
        }
    }

    #[test]
    fn file_provider_does_not_gain_http_fields_and_dns_keeps_types() {
        let mut profile = Profile::qx_default(
            SecretUrl::parse_https("https://example.invalid/sub?token=fixture").unwrap(),
        )
        .unwrap();
        profile.providers[0].source = crate::ProxyProviderSource::File;
        let name = profile.providers[0].name.as_str();
        let document: Value =
            serde_saphyr::from_str(&render_mihomo_yaml(&profile).unwrap()).unwrap();
        let provider = &document["proxy-providers"][name];
        assert_eq!(provider["type"], "file");
        assert!(provider.get("url").is_none());
        assert!(provider.get("interval").is_none());
        assert_eq!(provider["proxy"], "DIRECT");
        assert_eq!(provider["health-check"]["timeout"], 5000);
        assert_eq!(provider["health-check"]["expected-status"], 204);
        assert_eq!(document["tun"]["strict-route"], cfg!(target_os = "linux"));
        assert_eq!(document["dns"]["enhanced-mode"], "fake-ip");
        assert_eq!(document["profile"]["store-fake-ip"], true);
        assert_eq!(document["dns"]["ipv6"], false);
        assert_eq!(
            document["dns"]["default-nameserver"],
            json!(["223.5.5.5", "1.12.12.12"])
        );
    }

    #[test]
    fn exit_ip_probe_has_its_own_loopback_listener_and_selector() {
        let mut profile = Profile::qx_default(
            SecretUrl::parse_https("https://example.invalid/sub?token=fixture").unwrap(),
        )
        .unwrap();
        profile.set_exit_ip_probe_port(Some(18_791));
        let document: Value =
            serde_saphyr::from_str(&render_mihomo_yaml(&profile).unwrap()).unwrap();
        let listener = &document["listeners"][0];
        assert_eq!(listener["listen"], "127.0.0.1");
        assert_eq!(listener["port"], 18_791);
        assert_eq!(listener["proxy"], crate::MANIS_EXIT_IP_PROBE_GROUP_NAME);
        let probe = document["proxy-groups"]
            .as_array()
            .unwrap()
            .iter()
            .find(|group| group["name"] == crate::MANIS_EXIT_IP_PROBE_GROUP_NAME)
            .unwrap();
        assert_eq!(probe["hidden"], true);
        assert_eq!(probe["use"], serde_json::json!(["Subscription 1"]));
    }

    #[test]
    fn tailscale_disabled_leaves_dns_tun_and_rules_unchanged() {
        let mut profile = Profile::qx_default(
            SecretUrl::parse_https("https://example.invalid/sub?token=fixture").unwrap(),
        )
        .unwrap();
        profile.rules.push(crate::Rule::GeoIp {
            country: "LAN".to_owned(),
            policy: crate::PolicyRef::Direct,
            no_resolve: true,
        });
        profile.ensure_global_match().unwrap();

        let document: Value =
            serde_saphyr::from_str(&crate::render_mihomo_yaml_with_tun(&profile, true).unwrap())
                .unwrap();
        assert!(document["dns"].get("fake-ip-filter").is_none());
        assert!(document["dns"].get("nameserver-policy").is_none());
        assert_eq!(
            document["tun"]["route-exclude-address"],
            json!(["224.0.0.0/4", "255.255.255.255/32", "ff00::/8"])
        );
        assert_eq!(document["proxies"], json!([]));
        assert_eq!(
            document["rules"],
            json!(["GEOIP,LAN,DIRECT,no-resolve", "MATCH,__MANIS_GLOBAL__"])
        );
    }

    #[test]
    fn tailscale_rules_precede_lan_direct_and_never_exclude_tun_routes() {
        let mut profile = Profile::qx_default(
            SecretUrl::parse_https("https://example.invalid/sub?token=fixture").unwrap(),
        )
        .unwrap();
        profile.rules.push(crate::Rule::IpCidr {
            value: "192.168.0.0/16".to_owned(),
            policy: crate::PolicyRef::Direct,
            no_resolve: true,
        });
        profile.rules.push(crate::Rule::GeoIp {
            country: "LAN".to_owned(),
            policy: crate::PolicyRef::Direct,
            no_resolve: true,
        });
        profile.ensure_global_match().unwrap();

        let ts = crate::TailscaleProxy::managed(
            Some("Manis-Mac"),
            Some(crate::SecretAuthKey::parse("tskey-auth-fixture").unwrap()),
            Some("100.64.0.9"),
        )
        .unwrap()
        .with_control_url(Some("https://headscale.example.com/"))
        .unwrap();
        profile
            .attach_tailscale(
                ts,
                &[
                    "192.168.3.10/24".to_owned(),
                    "100.64.0.0/10".to_owned(),
                    "192.168.3.0/24".to_owned(),
                ],
            )
            .unwrap();

        let yaml = crate::render_mihomo_yaml_with_tun(&profile, true).unwrap();
        let document: Value = serde_saphyr::from_str(&yaml).unwrap();

        let rules = document["rules"].as_array().unwrap();
        assert_eq!(
            rules,
            &vec![
                json!("PROCESS-NAME,mihomo,DIRECT"),
                json!("PROCESS-NAME,mihomo.exe,DIRECT"),
                json!("IP-CIDR,100.64.0.0/10,Tailscale,no-resolve"),
                json!("IP-CIDR6,fd7a:115c:a1e0::/48,Tailscale,no-resolve"),
                json!("AND,((DOMAIN-SUFFIX,ts.net),(IP-CIDR,100.64.0.0/10)),Tailscale"),
                json!("AND,((DOMAIN-SUFFIX,ts.net),(IP-CIDR6,fd7a:115c:a1e0::/48)),Tailscale"),
                json!("IP-CIDR,192.168.3.0/24,Tailscale,no-resolve"),
                json!("IP-CIDR,192.168.0.0/16,DIRECT,no-resolve"),
                json!("GEOIP,LAN,DIRECT,no-resolve"),
                json!("MATCH,__MANIS_GLOBAL__"),
            ]
        );
        assert!(!rules.contains(&json!("DOMAIN-SUFFIX,ts.net,Tailscale")));

        let proxy = &document["proxies"][0];
        assert_eq!(proxy["name"], "Tailscale");
        assert_eq!(proxy["type"], "tailscale");
        assert_eq!(proxy["hostname"], "manis-mac");
        assert_eq!(proxy["control-url"], "https://headscale.example.com");
        assert_eq!(proxy["auth-key"], "tskey-auth-fixture");
        assert_eq!(proxy["state-dir"], "tailscale");
        assert_eq!(proxy["ephemeral"], false);
        assert_eq!(proxy["udp"], true);
        assert_eq!(proxy["accept-routes"], true);
        assert_eq!(proxy["exit-node"], "100.64.0.9");
        assert_eq!(proxy["exit-node-allow-lan-access"], true);

        assert_eq!(
            document["dns"]["nameserver-policy"]["+.ts.net"],
            json!(["tailscale://Tailscale"])
        );
        assert_eq!(
            document["dns"]["nameserver-policy"]["manis-mac"],
            json!(["tailscale://Tailscale"])
        );
        let filter = document["dns"]["fake-ip-filter"].as_array().unwrap();
        assert!(filter.contains(&json!("+.ts.net")));
        assert!(filter.contains(&json!("manis-mac")));

        // TUN excludes LAN multicast/broadcast by default, but must never exclude Tailscale
        // 100.64.0.0/10 or home subnet CIDRs when built-in Tailscale is on.
        assert_eq!(
            document["tun"]["route-exclude-address"],
            json!(["224.0.0.0/4", "255.255.255.255/32", "ff00::/8"])
        );
        assert!(document["tun"].get("inet4-route-exclude-address").is_none());
    }

    #[test]
    fn custom_tun_route_exclude_addresses_append_after_multicast_defaults() {
        let mut profile = Profile::managed_empty(17_890).unwrap();
        profile
            .set_tun_route_exclude_addresses(vec![
                "224.0.0.0/4".to_owned(),
                "192.168.50.12/24".to_owned(),
                "fd00::1/64".to_owned(),
            ])
            .unwrap();
        let document: Value =
            serde_saphyr::from_str(&crate::render_mihomo_yaml_with_tun(&profile, true).unwrap())
                .unwrap();
        assert_eq!(
            document["tun"]["route-exclude-address"],
            json!([
                "224.0.0.0/4",
                "255.255.255.255/32",
                "ff00::/8",
                "192.168.50.0/24",
                "fd00::/64",
            ])
        );
        assert!(
            profile
                .set_tun_route_exclude_addresses(vec!["not-a-cidr".to_owned()])
                .is_err()
        );
    }

    #[test]
    fn standalone_empty_profile_supports_tailscale_without_subscriptions() {
        let mut profile = Profile::managed_empty(17_890).unwrap();
        let ts = crate::TailscaleProxy::managed(None, None, None).unwrap();
        profile
            .attach_tailscale(ts, &["192.168.50.0/24".to_owned()])
            .unwrap();

        let document: Value =
            serde_saphyr::from_str(&render_mihomo_yaml(&profile).unwrap()).unwrap();
        assert_eq!(document["proxies"][0]["type"], "tailscale");
        assert!(document["proxies"][0].get("auth-key").is_none());
        assert!(document["proxies"][0].get("exit-node").is_none());
        assert_eq!(
            document["rules"],
            json!([
                "PROCESS-NAME,mihomo,DIRECT",
                "PROCESS-NAME,mihomo.exe,DIRECT",
                "IP-CIDR,100.64.0.0/10,Tailscale,no-resolve",
                "IP-CIDR6,fd7a:115c:a1e0::/48,Tailscale,no-resolve",
                "AND,((DOMAIN-SUFFIX,ts.net),(IP-CIDR,100.64.0.0/10)),Tailscale",
                "AND,((DOMAIN-SUFFIX,ts.net),(IP-CIDR6,fd7a:115c:a1e0::/48)),Tailscale",
                "IP-CIDR,192.168.50.0/24,Tailscale,no-resolve",
                "MATCH,DIRECT",
            ])
        );
    }
}
