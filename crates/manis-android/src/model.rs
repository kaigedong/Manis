//! Mobile workspace model and compiler.
//!
//! The phone stores one JSON document describing subscriptions, single nodes, user policy groups,
//! QX rules and the routing mode. This module turns it into the same [`Profile`] the desktop uses,
//! so rules, group semantics and the rendered Mihomo configuration cannot drift between platforms.

#![forbid(unsafe_code)]

mod rules;
#[cfg(test)]
mod tests;

use manis_profile::{
    MANIS_GLOBAL_GROUP_NAME, Name, PolicyRef, Profile, ProxyDnsServer, Rule, SecretAuthKey,
    SecretUrl, TailscaleProxy, UserPolicyGroup, VlessProxy, parse_profile_mode,
    render_mihomo_yaml_for_android, resolve_policy_group_kind,
};
use rules::{apply_default_rule_target, compile_rules};
use serde::Deserialize;
use serde_json::json;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct MobileConfig {
    pub mode: String,
    pub mixed_port: u16,
    pub subscriptions: Vec<MobileSubscription>,
    pub nodes: Vec<MobileNode>,
    pub groups: Vec<MobileGroup>,
    /// Legacy QX text, still accepted from workspaces written before structured rules existed.
    pub rules: String,
    /// Structured rules written by the current app; takes precedence over [`Self::rules`].
    #[serde(default)]
    pub rule_entries: Vec<MobileRule>,
    /// User rule groups; every rule whose `group_id` names one routes to that group's policy.
    ///
    /// Absent or empty keeps the single-list behaviour of workspaces written before groups.
    #[serde(default)]
    pub rule_groups: Vec<MobileRuleGroup>,
    /// Remote QX/Clash rule sources whose cached contents are compiled into the profile.
    #[serde(default)]
    pub remote_rule_sources: Vec<MobileRemoteRuleSource>,
    /// Unified priority order of local rule group IDs, remote rule source IDs, and `"manual"`.
    #[serde(default)]
    pub rule_group_order: Vec<String>,
    /// Configurable fallback target for `MATCH` when no explicit manual `FINAL` rule exists.
    #[serde(default)]
    pub default_rule_target: Option<String>,
    /// Resolvers of the active Android network or custom `DoH` servers; proxy server hostnames are
    /// resolved with these (up to 8 entries, matching desktop).
    #[serde(default)]
    pub system_dns: Vec<String>,
    /// Optional built-in Tailscale outbound configuration, shared with desktop semantics.
    #[serde(default)]
    pub tailscale: MobileTailscaleConfig,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct MobileTailscaleConfig {
    pub enabled: bool,
    pub auth_key: Option<String>,
    pub hostname: Option<String>,
    pub control_url: Option<String>,
    pub subnet_cidrs: Vec<String>,
    pub exit_node: Option<String>,
}

impl std::fmt::Debug for MobileTailscaleConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MobileTailscaleConfig")
            .field("enabled", &self.enabled)
            .field("auth_key", &self.auth_key.as_ref().map(|_| "<redacted>"))
            .field("hostname", &self.hostname)
            .field("control_url", &self.control_url)
            .field("subnet_cidrs", &self.subnet_cidrs)
            .field("exit_node", &self.exit_node)
            .finish()
    }
}

/// A remote QX/Clash rule list whose cached body is supplied by the Android host at compile time.
#[derive(Debug, Deserialize)]
pub struct MobileRemoteRuleSource {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub target: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub content: String,
}

#[derive(Debug, Deserialize)]
pub struct MobileRule {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub policy: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Id of the [`MobileRuleGroup`] this rule belongs to; unset means the manual list.
    #[serde(default)]
    pub group_id: Option<String>,
}

/// A user rule group: one policy for every rule whose `group_id` names this group.
///
/// The name labels the group in warnings only, so it never reaches the rendered config.
#[derive(Debug, Deserialize)]
pub struct MobileRuleGroup {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub policy: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
pub struct MobileSubscription {
    #[serde(default)]
    pub name: String,
    pub url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Relative provider cache path written by the app before connecting.
    #[serde(default)]
    pub cache_path: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct MobileNode {
    pub link: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
pub struct MobileGroup {
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub strategy: String,
    #[serde(default)]
    pub subscription_indexes: Vec<usize>,
    #[serde(default)]
    pub node_indexes: Vec<usize>,
    /// Nested policy group names or built-ins (`DIRECT`, `REJECT`) included in this group.
    #[serde(default)]
    pub direct_policies: Vec<String>,
    #[serde(default)]
    pub filter: Option<String>,
    #[serde(default)]
    pub tolerance: Option<u16>,
    #[serde(default)]
    pub interval_secs: Option<u32>,
}

const fn default_true() -> bool {
    true
}

const DEFAULT_MIXED_PORT: u16 = 7890;
const DEFAULT_ANDROID_TAILSCALE_HOSTNAME: &str = "manis-android";
const MAX_PROXY_DNS_SERVERS: usize = 8;
const MANUAL_BLOCK_KEY: &str = "manual";

/// Compiles the mobile document and returns a JSON envelope:
/// `{"yaml": "...", "warnings": [...], "providers": n, "nodes": n, "groups": n, "rules": n}`.
///
/// # Errors
/// Returns a localized error message when the workspace JSON, sources, groups, rules, Tailscale
/// configuration, or rendered Mihomo YAML is invalid.
pub fn compile(config_json: &str, file_descriptor: i32) -> Result<String, String> {
    let config: MobileConfig =
        serde_json::from_str(config_json).map_err(|error| format!("配置格式无效：{error}"))?;
    let mut warnings = Vec::new();

    let subscriptions = compile_subscriptions(&config.subscriptions, &mut warnings);
    let nodes = compile_nodes(&config.nodes, &mut warnings);
    let standalone_tailscale =
        subscriptions.is_empty() && nodes.is_empty() && config.tailscale.enabled;
    if subscriptions.is_empty() && nodes.is_empty() && !standalone_tailscale {
        return Err("至少需要一个启用的订阅或节点".to_owned());
    }

    let mixed_port = if config.mixed_port == 0 {
        DEFAULT_MIXED_PORT
    } else {
        config.mixed_port
    };
    let mut profile = if standalone_tailscale {
        let mut empty =
            Profile::managed_empty(mixed_port).map_err(|error| format!("生成配置失败：{error}"))?;
        empty.rules.clear();
        empty
    } else {
        build_sources_profile(&config, subscriptions, nodes, mixed_port, &mut warnings)?
    };

    profile.mode = parse_profile_mode(&config.mode);
    apply_system_dns(&mut profile, &config.system_dns, &mut warnings);

    let group_names = profile
        .groups
        .iter()
        .map(|group| group.name.as_str().to_owned())
        .collect::<Vec<_>>();
    profile.rules = compile_rules(&config, &group_names, &mut warnings)?;
    if standalone_tailscale {
        if !profile
            .rules
            .iter()
            .any(|rule| matches!(rule, Rule::Match { .. }))
        {
            profile.rules.push(Rule::Match {
                policy: PolicyRef::Direct,
            });
        }
    } else {
        apply_default_rule_target(
            &mut profile,
            config.default_rule_target.as_deref(),
            &group_names,
            &mut warnings,
        );
        profile
            .ensure_global_match()
            .map_err(|error| format!("生成默认规则失败：{error}"))?;
    }
    if config.tailscale.enabled {
        attach_mobile_tailscale(&mut profile, &config.tailscale)?;
    }

    let yaml = render_mihomo_yaml_for_android(&profile, file_descriptor)
        .map_err(|error| format!("渲染配置失败：{error}"))?;

    Ok(json!({
        "yaml": yaml,
        "warnings": warnings,
        "providers": profile.providers.len(),
        "nodes": profile.proxies.len(),
        "groups": profile.groups.len(),
        "rules": profile.rules.len(),
    })
    .to_string())
}

fn build_sources_profile(
    config: &MobileConfig,
    subscriptions: Vec<SecretUrl>,
    nodes: Vec<VlessProxy>,
    mixed_port: u16,
    warnings: &mut Vec<String>,
) -> Result<Profile, String> {
    let enabled_subscription_indexes = config
        .subscriptions
        .iter()
        .enumerate()
        .filter_map(|(index, subscription)| subscription.enabled.then_some(index))
        .collect::<Vec<_>>();
    let enabled_node_indexes = config
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(index, node)| node.enabled.then_some(index))
        .collect::<Vec<_>>();
    let node_names = nodes
        .iter()
        .map(|node| node.name().as_str().to_owned())
        .collect::<Vec<_>>();

    let groups = compile_groups(
        &config.groups,
        &enabled_subscription_indexes,
        &enabled_node_indexes,
        &node_names,
        warnings,
    )?;
    let mut built = Profile::qx_sources_with_groups(subscriptions, nodes, groups, mixed_port)
        .map_err(|error| format!("生成配置失败：{error}"))?;
    apply_subscription_cache_paths(&mut built, &config.subscriptions);
    Ok(built)
}

fn apply_system_dns(profile: &mut Profile, system_dns: &[String], warnings: &mut Vec<String>) {
    if system_dns.is_empty() {
        return;
    }
    let resolvers = system_dns
        .iter()
        .filter_map(|value| match ProxyDnsServer::parse_any(value) {
            Ok(server) => Some(server),
            Err(_error) => {
                warnings.push(format!("系统 DNS {value} 无效，已忽略"));
                None
            }
        })
        .take(MAX_PROXY_DNS_SERVERS)
        .collect::<Vec<_>>();
    if !resolvers.is_empty() {
        profile.set_proxy_server_nameservers(resolvers);
    }
}

fn attach_mobile_tailscale(
    profile: &mut Profile,
    config: &MobileTailscaleConfig,
) -> Result<(), String> {
    let auth_key = match config.auth_key.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => Some(
            SecretAuthKey::parse(raw)
                .map_err(|_| "Tailscale Auth Key 格式无效，不能包含空格或控制字符".to_owned())?,
        ),
    };
    let hostname = config
        .hostname
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_ANDROID_TAILSCALE_HOSTNAME);
    let proxy = TailscaleProxy::managed(Some(hostname), auth_key, config.exit_node.as_deref())
        .and_then(|proxy| proxy.with_control_url(config.control_url.as_deref()))
        .map_err(|error| format!("Tailscale 配置无效：{error}"))?;
    profile
        .attach_tailscale(proxy, &config.subnet_cidrs)
        .map_err(|error| format!("Tailscale 规则或子网无效：{error}"))
}

/// Uses the app-downloaded provider cache when the workspace supplies a safe relative path.
///
/// The app names each cache after a hash of the subscription URL, so a replaced or reordered
/// subscription can never load another airport's cached nodes.
fn apply_subscription_cache_paths(profile: &mut Profile, values: &[MobileSubscription]) {
    let paths = values
        .iter()
        .filter(|subscription| subscription.enabled)
        .filter(|subscription| SecretUrl::parse_subscription(&subscription.url).is_ok())
        .map(|subscription| subscription.cache_path.as_deref())
        .collect::<Vec<_>>();
    for (provider, path) in profile.providers.iter_mut().zip(paths) {
        if let Some(path) = path.filter(|path| is_safe_cache_path(path)) {
            path.clone_into(&mut provider.path);
        }
    }
}

fn is_safe_cache_path(path: &str) -> bool {
    path.starts_with("./proxy_providers/")
        && std::path::Path::new(path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("yaml"))
        && path.len() <= 256
        && !path.contains("..")
        && !path.contains('\\')
}

fn compile_subscriptions(
    values: &[MobileSubscription],
    warnings: &mut Vec<String>,
) -> Vec<SecretUrl> {
    let mut parsed = Vec::new();
    for (index, subscription) in values.iter().enumerate() {
        if !subscription.enabled {
            continue;
        }
        let label = if subscription.name.trim().is_empty() {
            format!("订阅 {}", index + 1)
        } else {
            subscription.name.trim().to_owned()
        };
        match SecretUrl::parse_subscription(&subscription.url) {
            Ok(secret) => parsed.push(secret),
            Err(_error) => warnings.push(format!("{label}：订阅地址无效，已跳过")),
        }
    }
    parsed
}

fn compile_nodes(values: &[MobileNode], warnings: &mut Vec<String>) -> Vec<VlessProxy> {
    let mut parsed: Vec<VlessProxy> = Vec::new();
    for (index, node) in values.iter().enumerate() {
        if !node.enabled {
            continue;
        }
        match VlessProxy::parse_share_link(&node.link) {
            Ok(proxy) => {
                if parsed
                    .iter()
                    .any(|existing| existing.name() == proxy.name())
                {
                    warnings.push(format!("节点 {}：名称重复，已跳过", proxy.name().as_str()));
                    continue;
                }
                parsed.push(proxy);
            }
            Err(_error) => warnings.push(format!("节点 {}：分享链接无效，已跳过", index + 1)),
        }
    }
    parsed
}

fn compile_groups(
    values: &[MobileGroup],
    enabled_subscription_indexes: &[usize],
    enabled_node_indexes: &[usize],
    node_names: &[String],
    warnings: &mut Vec<String>,
) -> Result<Vec<UserPolicyGroup>, String> {
    let mut groups: Vec<UserPolicyGroup> = Vec::new();
    let declared_group_names = values
        .iter()
        .map(|group| group.name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>();
    for (position, group) in values.iter().enumerate() {
        let name = Name::parse(group.name.trim())
            .map_err(|_error| format!("策略组 {} 的名称无效", position + 1))?;
        if name.as_str() == MANIS_GLOBAL_GROUP_NAME
            || groups.iter().any(|existing| existing.name == name)
        {
            return Err(format!("策略组 {} 的名称重复或保留", position + 1));
        }

        let mut providers = Vec::new();
        for index in &group.subscription_indexes {
            match enabled_subscription_indexes
                .iter()
                .position(|value| value == index)
            {
                Some(provider) => providers.push(provider),
                None => warnings.push(format!(
                    "策略组 {}：订阅 {} 未启用，已忽略",
                    name.as_str(),
                    index + 1
                )),
            }
        }

        let mut proxies = Vec::new();
        for index in &group.node_indexes {
            match enabled_node_indexes.iter().position(|value| value == index) {
                Some(node_index) => proxies.push(
                    Name::parse(&node_names[node_index])
                        .map_err(|_error| format!("策略组 {}：节点名称无效", name.as_str()))?,
                ),
                None => warnings.push(format!(
                    "策略组 {}：节点 {} 未启用，已忽略",
                    name.as_str(),
                    index + 1
                )),
            }
        }

        let direct_policies = compile_direct_policies(
            &group.direct_policies,
            name.as_str(),
            &declared_group_names,
            warnings,
        );

        if providers.is_empty() && proxies.is_empty() && direct_policies.is_empty() {
            warnings.push(format!("策略组 {}：没有可用成员", name.as_str()));
            continue;
        }

        let icon = group
            .icon
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("none"))
            .map(str::to_owned);
        groups.push(UserPolicyGroup {
            name,
            icon,
            kind: resolve_policy_group_kind(&group.strategy, group.tolerance, group.interval_secs),
            provider_indexes: providers,
            direct_proxies: proxies,
            direct_policies,
            filter: group
                .filter
                .clone()
                .filter(|value| !value.trim().is_empty()),
        });
    }
    Ok(groups)
}

fn compile_direct_policies(
    values: &[String],
    owner_name: &str,
    declared_group_names: &[String],
    warnings: &mut Vec<String>,
) -> Vec<PolicyRef> {
    let mut policies = Vec::new();
    for raw in values {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.eq_ignore_ascii_case(owner_name) {
            warnings.push(format!("策略组 {owner_name}：不能引用自身，已忽略"));
            continue;
        }
        let resolved = if trimmed.eq_ignore_ascii_case("DIRECT") {
            Some(PolicyRef::Direct)
        } else if trimmed.eq_ignore_ascii_case("REJECT") {
            Some(PolicyRef::Reject)
        } else {
            declared_group_names
                .iter()
                .find(|candidate| candidate.eq_ignore_ascii_case(trimmed))
                .and_then(|candidate| Name::parse(candidate).ok())
                .map(PolicyRef::Group)
        };
        match resolved {
            Some(policy) if !policies.contains(&policy) => policies.push(policy),
            Some(_) => {}
            None => warnings.push(format!(
                "策略组 {owner_name}：子策略 {trimmed} 不存在，已忽略"
            )),
        }
    }
    policies
}
