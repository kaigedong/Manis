use serde_json::{Map, Value, json};

use super::{QuotedYaml, optional};
use crate::{
    LogLevel, MANIS_EXIT_IP_PROBE_GROUP_NAME, MANIS_GLOBAL_GROUP_NAME, Name, OutboundProxy,
    PolicyGroup, PolicyGroupKind, Profile, ProfileError, ProxyDnsServer, ProxyProviderSource,
    TAILSCALE_MAGIC_DNS_SUFFIX, TailscaleProxy, VlessProxy, VlessSecurity, VlessTransport,
    policy_name, render_rule,
};

const ANDROID_TUN_MTU: u16 = 1500;
/// Addresses assigned to the Android `VpnService` interface. The DNS server handed to Android lives
/// inside the same /30 so `dns-hijack` sees every query that leaves an application.
const ANDROID_TUN_INET4_ADDRESS: &str = "172.19.0.1/30";
const ANDROID_TUN_INET6_ADDRESS: &str = "fd00:1::1/126";

pub(crate) fn render(profile: &Profile, tun_enabled: bool) -> Result<String, ProfileError> {
    render_with_android_tun(profile, tun_enabled, None)
}

pub(crate) fn render_android(
    profile: &Profile,
    file_descriptor: i32,
) -> Result<String, ProfileError> {
    if file_descriptor < 0 {
        return Err(ProfileError::InvalidValue("TUN file descriptor"));
    }
    render_with_android_tun(profile, true, Some(file_descriptor))
}

fn render_with_android_tun(
    profile: &Profile,
    tun_enabled: bool,
    android_tun_file_descriptor: Option<i32>,
) -> Result<String, ProfileError> {
    let mut providers = Map::new();
    for provider in &profile.providers {
        let mut value = match &provider.source {
            ProxyProviderSource::Http(url) => json!({"type": "http", "url": url.0}),
            ProxyProviderSource::File => json!({"type": "file"}),
        };
        value["path"] = json!(provider.path);
        if matches!(provider.source, ProxyProviderSource::Http(_)) {
            value["interval"] = json!(provider.interval_secs);
        }
        value["proxy"] = json!("DIRECT");
        value["health-check"] = json!({
            "enable": provider.health_check.enabled,
            "url": provider.health_check.url,
            "interval": provider.health_check.interval_secs,
            "timeout": 5000, "lazy": true, "expected-status": 204,
        });
        providers.insert(provider.name.as_str().to_owned(), value);
    }
    let mut tun = json!({"enable": tun_enabled, "stack": "gvisor", "auto-route": true});
    #[cfg(target_os = "linux")]
    {
        tun["device"] = json!(crate::LINUX_TUN_DEVICE);
    }
    // systemd-resolved's loopback stub must not bypass Mihomo's DNS hijack on Linux.
    tun["strict-route"] = json!(cfg!(target_os = "linux"));
    tun["auto-detect-interface"] = json!(true);
    tun["dns-hijack"] = json!(["any:53", "tcp://any:53"]);
    if let Some(file_descriptor) = android_tun_file_descriptor {
        // Android VpnService owns the interface, its addresses and its routes; Mihomo only reads
        // packets from the inherited descriptor, so it must not try to configure routing itself.
        tun["file-descriptor"] = json!(file_descriptor);
        tun["auto-route"] = json!(false);
        tun["auto-detect-interface"] = json!(false);
        tun["mtu"] = json!(ANDROID_TUN_MTU);
        tun["inet4-address"] = json!([ANDROID_TUN_INET4_ADDRESS]);
        tun["inet6-address"] = json!([ANDROID_TUN_INET6_ADDRESS]);
    } else {
        // Exclude LAN multicast (mDNS, LocalSend, SSDP/DLNA) and limited broadcast from desktop
        // TUN auto-route so discovery packets leave directly via the physical interface.
        tun["route-exclude-address"] = json!(profile.effective_tun_route_exclude_addresses());
    }
    let mut groups = profile.groups.iter().map(group).collect::<Vec<_>>();
    let mut listeners = Vec::new();
    if let Some(port) = profile.exit_ip_probe_port
        && let Some(global) = profile
            .groups
            .iter()
            .find(|group| group.name.as_str() == MANIS_GLOBAL_GROUP_NAME)
    {
        let mut probe = group(global);
        probe["name"] = json!(MANIS_EXIT_IP_PROBE_GROUP_NAME);
        probe["hidden"] = json!(true);
        groups.push(probe);
        listeners.push(json!({
            "name": "manis-exit-ip-probe", "type": "http", "port": port,
            "listen": "127.0.0.1", "proxy": MANIS_EXIT_IP_PROBE_GROUP_NAME,
            "users": [],
        }));
    }
    let mut dns = json!({
        "enable": true, "ipv6": false, "enhanced-mode": "fake-ip",
        "fake-ip-range": "198.18.0.1/16",
        "default-nameserver": ["223.5.5.5", "1.12.12.12"],
        "nameserver": ["https://223.5.5.5/dns-query", "https://1.12.12.12/dns-query"],
        "proxy-server-nameserver": profile.proxy_server_nameservers.iter().map(ProxyDnsServer::as_str).collect::<Vec<_>>(),
    });
    if let Some(tailscale_proxy) = profile.proxies.iter().find_map(|proxy| match proxy {
        OutboundProxy::Tailscale(proxy) => Some(proxy),
        OutboundProxy::Vless(_) => None,
    }) {
        apply_tailscale_dns(&mut dns, tailscale_proxy);
    }
    let document = json!({
        "mode": profile.mode.as_mihomo_mode(),
        "unified-delay": true, "find-process-mode": "always", "allow-lan": false,
        "bind-address": "127.0.0.1", "ipv6": false, "mixed-port": profile.mixed_port,
        "log-level": match profile.log_level { LogLevel::Silent => "silent", LogLevel::Warning => "warning", LogLevel::Info => "info" },
        "profile": {"store-selected": profile.store_selected, "store-fake-ip": true},
        "tun": tun,
        "dns": dns,
        "proxies": profile.proxies.iter().map(|proxy| match proxy {
            OutboundProxy::Vless(proxy) => vless(proxy),
            OutboundProxy::Tailscale(proxy) => tailscale(proxy),
        }).collect::<Vec<_>>(),
        "proxy-providers": providers,
        "proxy-groups": groups,
        "listeners": listeners,
        "rules": profile.rules.iter().map(render_rule).collect::<Vec<_>>(),
    });
    let options =
        serde_saphyr::ser_options! { compact_list_indent: false, prefer_block_scalars: false };
    serde_saphyr::to_string_with_options(&QuotedYaml(&document), options)
        .map_err(|_| ProfileError::Serialization("Mihomo YAML"))
}

fn apply_tailscale_dns(dns: &mut Value, proxy: &TailscaleProxy) {
    let resolver = format!("tailscale://{}", proxy.name.as_str());
    let suffix_pattern = format!("+.{TAILSCALE_MAGIC_DNS_SUFFIX}");
    let mut fake_ip_filter = vec![
        "*.lan".to_owned(),
        "*.local".to_owned(),
        "localhost.ptlogin2.qq.com".to_owned(),
        suffix_pattern.clone(),
    ];
    let mut nameserver_policy = Map::new();
    nameserver_policy.insert(suffix_pattern, json!([resolver.clone()]));
    if let Some(hostname) = proxy.hostname.as_deref() {
        fake_ip_filter.push(hostname.to_owned());
        nameserver_policy.insert(hostname.to_owned(), json!([resolver]));
    }
    dns["fake-ip-filter"] = json!(fake_ip_filter);
    dns["nameserver-policy"] = Value::Object(nameserver_policy);
}

fn tailscale(proxy: &TailscaleProxy) -> Value {
    let mut value = json!({
        "name": proxy.name.as_str(),
        "type": "tailscale",
        "state-dir": proxy.state_dir,
        "ephemeral": proxy.ephemeral,
        "udp": proxy.udp,
        "accept-routes": proxy.accept_routes,
    });
    optional(&mut value, "hostname", proxy.hostname.as_deref());
    optional(&mut value, "control-url", proxy.control_url.as_deref());
    if let Some(auth_key) = proxy.auth_key.as_ref() {
        auth_key.expose_to(|secret| {
            value["auth-key"] = json!(secret);
        });
    }
    if let Some(exit_node) = proxy.exit_node.as_ref() {
        value["exit-node"] = json!(exit_node.target);
        value["exit-node-allow-lan-access"] = json!(exit_node.allow_lan_access);
    }
    value
}

fn group(group: &PolicyGroup) -> Value {
    let mut value = json!({"name": group.name.as_str()});
    optional(&mut value, "icon", group.icon.as_deref());
    let (proxies, providers, filter) = match &group.kind {
        PolicyGroupKind::Select {
            proxies,
            use_providers,
            filter,
        } => {
            value["type"] = json!("select");
            (proxies, use_providers, filter)
        }
        PolicyGroupKind::UrlTest {
            proxies,
            use_providers,
            filter,
            ..
        } => {
            value["type"] = json!("url-test");
            (proxies, use_providers, filter)
        }
    };
    if !proxies.is_empty() {
        value["proxies"] = json!(proxies.iter().map(policy_name).collect::<Vec<_>>());
    }
    optional(&mut value, "filter", filter.as_deref());
    optional(
        &mut value,
        "exclude-filter",
        group.exclude_filter.as_deref(),
    );
    if !providers.is_empty() {
        value["use"] = json!(providers.iter().map(Name::as_str).collect::<Vec<_>>());
    }
    if let PolicyGroupKind::UrlTest {
        url,
        interval_secs,
        tolerance,
        ..
    } = &group.kind
    {
        value["url"] = json!(url);
        value["interval"] = json!(interval_secs);
        if let Some(tolerance) = tolerance {
            value["tolerance"] = json!(tolerance);
        }
        value["lazy"] = json!(true);
    }
    value
}

fn vless(proxy: &VlessProxy) -> Value {
    let mut value = json!({
        "name": proxy.name.as_str(), "type": "vless", "server": proxy.server,
        "port": proxy.port, "uuid": proxy.uuid, "udp": true,
    });
    optional(&mut value, "flow", proxy.flow.as_deref());
    optional(
        &mut value,
        "packet-encoding",
        proxy.packet_encoding.as_deref(),
    );
    value["network"] = json!(match proxy.transport {
        VlessTransport::Tcp => "tcp",
        VlessTransport::Ws { .. } => "ws",
        VlessTransport::Http { .. } => "http",
        VlessTransport::H2 { .. } => "h2",
        VlessTransport::Grpc { .. } => "grpc",
        VlessTransport::Xhttp { .. } => "xhttp",
    });
    value["tls"] = json!(proxy.security != VlessSecurity::None);
    optional(&mut value, "servername", proxy.servername.as_deref());
    if !proxy.alpn.is_empty() {
        value["alpn"] = json!(proxy.alpn);
    }
    optional(
        &mut value,
        "client-fingerprint",
        proxy.client_fingerprint.as_deref(),
    );
    if proxy.skip_cert_verify {
        value["skip-cert-verify"] = json!(true);
    }
    if proxy.security == VlessSecurity::Reality {
        let mut reality = json!({});
        optional(
            &mut reality,
            "public-key",
            proxy.reality_public_key.as_deref(),
        );
        optional(&mut reality, "short-id", proxy.reality_short_id.as_deref());
        reality["support-x25519mlkem768"] =
            json!(proxy.reality_support_x25519mlkem768.unwrap_or(true));
        value["reality-opts"] = reality;
    }
    match &proxy.transport {
        VlessTransport::Tcp => {}
        VlessTransport::Ws { path, host } => {
            transport(
                &mut value,
                "ws-opts",
                path.as_deref(),
                host.as_deref(),
                false,
                None,
            );
        }
        VlessTransport::Http { path, host } => {
            transport(
                &mut value,
                "http-opts",
                path.as_deref(),
                host.as_deref(),
                true,
                None,
            );
        }
        VlessTransport::H2 { path, host } => {
            transport(
                &mut value,
                "h2-opts",
                path.as_deref(),
                host.as_deref(),
                true,
                None,
            );
        }
        VlessTransport::Grpc { service_name } => {
            if let Some(name) = service_name {
                value["grpc-opts"] = json!({"grpc-service-name": name});
            }
        }
        VlessTransport::Xhttp { path, host, mode } => {
            transport(
                &mut value,
                "xhttp-opts",
                path.as_deref(),
                host.as_deref(),
                false,
                mode.as_deref(),
            );
        }
    }
    value
}

fn transport(
    document: &mut Value,
    key: &str,
    path: Option<&str>,
    host: Option<&str>,
    lists: bool,
    mode: Option<&str>,
) {
    if path.is_none() && host.is_none() && mode.is_none() {
        return;
    }
    let mut options = json!({});
    if let Some(path) = path {
        options["path"] = if lists { json!([path]) } else { json!(path) };
    }
    if let Some(host) = host {
        options["headers"] = json!({"Host": if lists { json!([host]) } else { json!(host) }});
    }
    optional(&mut options, "mode", mode);
    document[key] = options;
}
