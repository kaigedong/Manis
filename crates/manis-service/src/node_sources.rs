//! Node source projection, cached Mihomo provider YAML parsing, persisted benchmark latency
//! restoration, and deterministic 2-letter region code extraction shared by all native UI shells.
//!
//! Security invariant: server hostnames, ports, passwords, UUIDs, and subscription tokens are never
//! retained or emitted in [`NodeSourceGroupData`] / [`SourceNodeData`].

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use manis_core::{ManagedPolicyGroup, NodeIdentity, PolicyCandidateMatcher};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::brand;
use crate::control_api::PolicyCandidateData;
use crate::mihomo::{
    LoadedProvider, NodeSelectionPreferences, StoredSingleNode, StoredSubscription,
};

const MAX_PROVIDER_YAML_BYTES: u64 = 16 * 1024 * 1024;
const MAX_BENCHMARK_STATE_BYTES: u64 = 4 * 1024 * 1024;
const EXIT_IP_TTL_SECS: u64 = 30 * 60;

/// One explicit candidate member for a managed policy group.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PolicyMemberInput {
    /// Source identifier (`source-*`, `saved-*`, `policy:*`, or `builtin`).
    pub source_id: String,
    /// Candidate node or policy display name.
    pub node_name: String,
}

/// Editable metadata summary for a managed policy group stored in `config.jsonc`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ManagedPolicySummaryData {
    /// Stored policy group ID (`policy-*`).
    pub id: String,
    /// Display name of the policy group.
    pub name: String,
    /// Strategy wire value (`"manual"` or `"latency"`).
    pub strategy: String,
    /// Icon key (`"none"`, `"bolt"`, `"globe"`, `"shield"`, `"compass"`).
    #[serde(default)]
    pub icon: String,
    /// Automatic latency test interval in seconds (`strategy == "latency"`).
    #[serde(default)]
    pub test_interval_secs: u32,
    /// Required latency improvement in milliseconds before switching an automatic exit.
    #[serde(default)]
    pub switch_tolerance_ms: u16,
    /// Candidate matcher kind (`"all"`, `"name_contains"`, or `"explicit"`).
    pub matcher_kind: String,
    /// Keyword filter when `matcher_kind == "name_contains"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_filter: Option<String>,
    /// Explicit member identities when `matcher_kind == "explicit"`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<PolicyMemberInput>,
}

/// Redacted node source group rendered in the Nodes workspace (`Node Sources` section).
#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NodeSourceGroupData {
    /// Stable group identifier (`"subscription:<sub_id>"`, `"saved"`, or `"mihomo:<idx>"`).
    pub id: String,
    /// Stored subscription ID when this source can be refreshed remotely.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscription_id: Option<String>,
    /// Mihomo runtime provider name (e.g. `"Subscription 1"`) used for provider-scoped benchmarks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_provider_name: Option<String>,
    /// User-facing source name.
    pub name: String,
    /// Transport badge (`"HTTPS"`, `"HTTP"`, or `"URI"`).
    pub vehicle: String,
    /// Source origin state key (`"live"`, `"cached"`, `"local"`, or `"pending"`).
    pub detail: String,
    /// Last successful update Unix timestamp in seconds (`0` if unknown).
    #[serde(default)]
    pub last_updated_unix_secs: u64,
    /// Whether this source card is collapsed in `cache/ui-state.json`.
    #[serde(default)]
    pub collapsed: bool,
    /// Ordered redacted nodes belonging to this source.
    #[serde(default)]
    pub nodes: Vec<SourceNodeData>,
}

/// One redacted node row inside a [`NodeSourceGroupData`].
#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourceNodeData {
    /// Display name of the proxy node.
    pub name: String,
    /// Parent source identifier (`source-*` or `saved-*`) matching [`NodeIdentity::source_id`].
    pub source_id: String,
    /// Runtime Mihomo provider name for provider-scoped latency probes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_provider_name: Option<String>,
    /// Deterministic 2-letter ISO region badge (e.g. `"HK"`, `"JP"`, `"SG"`, `"US"`, `"--"`).
    pub region: String,
    /// Normalized protocol label (e.g. `"Trojan"`, `"VLESS"`, `"SS"`, `"VMess"`, `"Hysteria2"`).
    pub protocol: String,
    /// Most recent measured latency in milliseconds, if available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u64>,
    /// Unix timestamp in seconds when `latency_ms` was measured, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_measured_at_unix_secs: Option<u64>,
    /// Fresh cached exit IP address if observed within the TTL window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_ip: Option<String>,
    /// Last known liveness flag from Mihomo, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alive: Option<bool>,
    /// Whether this node is currently selected as the Global routing exit.
    #[serde(default)]
    pub selected_global: bool,
}

#[derive(Clone, Debug)]
struct CachedYamlNode {
    name: String,
    protocol: String,
    is_loopback: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CachedBenchmarks {
    /// `node_name -> (delay_ms, measured_at_unix_secs)` (`delay_ms == None` when last probe failed).
    pub latencies: BTreeMap<String, (Option<u64>, u64)>,
    /// `node_name -> (public_ipv4, checked_at_unix_secs)`.
    pub exit_ips: BTreeMap<String, (String, u64)>,
}

impl CachedBenchmarks {
    #[must_use]
    pub(crate) fn latency_of(&self, name: &str) -> (Option<u64>, Option<u64>) {
        let Some((delay, ts)) = self.latencies.get(name).copied() else {
            return (None, None);
        };
        let valid_delay = delay.filter(|ms| *ms > 0);
        let valid_ts = (ts > 0).then_some(ts);
        (valid_delay, valid_ts)
    }

    #[must_use]
    pub(crate) fn fresh_exit_ip(&self, name: &str, now_secs: u64) -> Option<String> {
        let (ip, ts) = self.exit_ips.get(name)?;
        (*ts > 0 && now_secs.saturating_sub(*ts) < EXIT_IP_TTL_SECS).then(|| ip.clone())
    }
}

/// Inputs required to assemble [`NodeSourceGroupData`] and offline policy candidates.
pub(crate) struct NodeSourceBuildContext<'a> {
    pub store_dir: &'a Path,
    pub subscriptions: &'a [StoredSubscription],
    pub single_nodes: &'a [StoredSingleNode],
    pub live_providers: &'a [LoadedProvider],
    pub preview_providers: &'a BTreeMap<String, Vec<LoadedProvider>>,
    pub collapsed_groups: &'a [String],
    pub node_selections: &'a NodeSelectionPreferences,
    pub live_global_target: Option<&'a str>,
    pub cached_benchmarks: Option<&'a CachedBenchmarks>,
}

/// Deterministic two-letter region codes matching the Manis design system.
const REGIONS: &[(&str, &[&str])] = &[
    ("HK", &["🇭🇰", "香港", "HONG KONG", "HK"]),
    ("SG", &["🇸🇬", "新加坡", "狮城", "SINGAPORE", "SG"]),
    (
        "JP",
        &[
            "🇯🇵", "日本", "东京", "大阪", "JAPAN", "TOKYO", "OSAKA", "JP",
        ],
    ),
    (
        "US",
        &[
            "🇺🇸",
            "美国",
            "圣何塞",
            "洛杉矶",
            "西雅图",
            "硅谷",
            "纽约",
            "UNITED STATES",
            "USA",
            "US",
        ],
    ),
    ("TW", &["🇹🇼", "台湾", "台灣", "台北", "TAIWAN", "TW"]),
    (
        "KR",
        &["🇰🇷", "韩国", "韓國", "首尔", "SOUTH KOREA", "KOREA", "KR"],
    ),
    (
        "GB",
        &[
            "🇬🇧",
            "英国",
            "英國",
            "伦敦",
            "UNITED KINGDOM",
            "GREAT BRITAIN",
            "GB",
            "UK",
        ],
    ),
    ("DE", &["🇩🇪", "德国", "德國", "法兰克福", "GERMANY", "DE"]),
    (
        "NL",
        &["🇳🇱", "荷兰", "荷蘭", "阿姆斯特丹", "NETHERLANDS", "NL"],
    ),
    ("FR", &["🇫🇷", "法国", "法國", "巴黎", "FRANCE", "FR"]),
    ("CA", &["🇨🇦", "加拿大", "多伦多", "温哥华", "CANADA", "CA"]),
    ("AU", &["🇦🇺", "澳大利亚", "澳洲", "悉尼", "AUSTRALIA", "AU"]),
    ("IN", &["🇮🇳", "印度", "INDIA", "IN"]),
    ("TR", &["🇹🇷", "土耳其", "TURKEY", "TR"]),
    ("BR", &["🇧🇷", "巴西", "BRAZIL", "BR"]),
    ("RU", &["🇷🇺", "俄罗斯", "俄羅斯", "RUSSIA", "RU"]),
];

/// Returns a deterministic 2-letter region badge for `name` (`HK`, `JP`, `US`, ...), or `"--"`
/// when `name` does not match any recognized geographic region.
#[must_use]
pub fn region_code(name: &str) -> String {
    let upper = name.to_uppercase();
    let tokens = ascii_tokens(&upper);
    let mut best: Option<(usize, &'static str)> = None;
    for (code, needles) in REGIONS {
        let index = needles
            .iter()
            .filter_map(|needle| needle_index(&upper, &tokens, needle))
            .min();
        if let Some(index) = index
            && best.is_none_or(|(current, _)| index < current)
        {
            best = Some((index, code));
        }
    }
    best.map_or_else(|| "--".to_owned(), |(_, code)| code.to_owned())
}

fn needle_index(upper: &str, tokens: &[(usize, &str)], needle: &str) -> Option<usize> {
    let bytes = needle.as_bytes();
    if bytes.len() == 2 && bytes.iter().all(u8::is_ascii_alphabetic) {
        return tokens
            .iter()
            .find(|(_, token)| token.eq_ignore_ascii_case(needle))
            .map(|(index, _)| *index);
    }
    upper.find(needle)
}

fn ascii_tokens(value: &str) -> Vec<(usize, &str)> {
    let mut tokens = Vec::new();
    let mut start = None;
    for (index, character) in value.char_indices() {
        if character.is_ascii_alphanumeric() {
            start.get_or_insert(index);
        } else if let Some(start) = start.take() {
            tokens.push((start, &value[start..index]));
        }
    }
    if let Some(start) = start {
        tokens.push((start, &value[start..]));
    }
    tokens
}

/// Normalizes a Mihomo or share-link proxy protocol string into a compact display label.
#[must_use]
pub fn normalize_protocol(raw: &str) -> String {
    let trimmed = raw.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "" => "Proxy".to_owned(),
        "vless" => "VLESS".to_owned(),
        "vmess" => "VMess".to_owned(),
        "trojan" => "Trojan".to_owned(),
        "ss" | "shadowsocks" => "SS".to_owned(),
        "ssr" | "shadowsocksr" => "SSR".to_owned(),
        "hysteria2" | "hy2" => "Hysteria2".to_owned(),
        "hysteria" => "Hysteria".to_owned(),
        "tuic" => "TUIC".to_owned(),
        "wireguard" | "wg" => "WireGuard".to_owned(),
        "socks5" | "socks" => "SOCKS5".to_owned(),
        "http" => "HTTP".to_owned(),
        "https" => "HTTPS".to_owned(),
        "anytls" => "AnyTLS".to_owned(),
        "snell" => "Snell".to_owned(),
        _ => trimmed.to_owned(),
    }
}

/// Loads persisted latencies and fresh exit IPs from `benchmarks.state`, if present.
#[must_use]
pub(crate) fn load_cached_benchmarks(store_dir: &Path) -> CachedBenchmarks {
    let candidates = [
        brand::data_subdir_for_config(store_dir, "cache").join("benchmarks.state"),
        store_dir.join("cache").join("benchmarks.state"),
        store_dir.join("benchmarks.state"),
    ];
    let Some(contents) = candidates.iter().find_map(|path| {
        let meta = fs::metadata(path).ok()?;
        if !meta.is_file() || meta.len() > MAX_BENCHMARK_STATE_BYTES {
            return None;
        }
        fs::read_to_string(path).ok()
    }) else {
        return CachedBenchmarks::default();
    };
    parse_benchmarks_state_json(&contents)
}

fn parse_benchmarks_state_json(contents: &str) -> CachedBenchmarks {
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(contents) else {
        return CachedBenchmarks::default();
    };
    let mut out = CachedBenchmarks::default();
    if let Some(Value::Object(latencies)) = root.get("node_latencies") {
        for (name, rec) in latencies {
            let ms = rec
                .get("delay_ms")
                .and_then(Value::as_u64)
                .filter(|v| *v > 0);
            let ts = rec
                .get("measured_at_epoch_secs")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if ms.is_some() || ts > 0 {
                out.latencies.insert(name.clone(), (ms, ts));
            }
        }
    }
    if out.latencies.is_empty()
        && let Some(Value::Object(groups)) = root.get("benchmarks")
    {
        for state in groups.values() {
            let ts = state
                .get("finished_at_epoch_secs")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if let Some(Value::Object(delays)) = state.get("delays") {
                for (name, val) in delays {
                    if let Some(ms) = val.as_u64()
                        && ms > 0
                    {
                        match out.latencies.get(name).copied() {
                            Some((_, existing_ts)) if existing_ts > ts => {}
                            _ => {
                                out.latencies.insert(name.clone(), (Some(ms), ts));
                            }
                        }
                    }
                }
            }
        }
    }
    let now = current_unix_secs();
    if let Some(Value::Object(ips)) = root.get("exit_ips") {
        for (name, pair) in ips {
            if let Some(arr) = pair.as_array()
                && let (Some(ip), Some(ts)) = (
                    arr.first().and_then(Value::as_str),
                    arr.get(1).and_then(Value::as_u64),
                )
                && ts > 0
                && now.saturating_sub(ts) < EXIT_IP_TTL_SECS
            {
                out.exit_ips.insert(name.clone(), (ip.to_owned(), ts));
            }
        }
    }
    out
}

/// Persists shared node latencies (with measurement timestamps) and exit IPs atomically to
/// `cache/benchmarks.state` (`0o600`).
pub(crate) fn save_cached_benchmarks(store_dir: &Path, benchmarks: &CachedBenchmarks) {
    let mut node_latencies = serde_json::Map::new();
    for (name, (delay_ms, ts)) in &benchmarks.latencies {
        let mut entry = serde_json::Map::new();
        entry.insert(
            "delay_ms".to_owned(),
            delay_ms.map_or(Value::Null, Value::from),
        );
        entry.insert("measured_at_epoch_secs".to_owned(), Value::from(*ts));
        node_latencies.insert(name.clone(), Value::Object(entry));
    }

    let mut exit_ips = serde_json::Map::new();
    for (name, (ip, ts)) in &benchmarks.exit_ips {
        exit_ips.insert(
            name.clone(),
            Value::Array(vec![Value::String(ip.clone()), Value::from(*ts)]),
        );
    }

    let mut root = serde_json::Map::new();
    root.insert("node_latencies".to_owned(), Value::Object(node_latencies));
    root.insert("exit_ips".to_owned(), Value::Object(exit_ips));

    let Ok(bytes) = serde_json::to_vec(&Value::Object(root)) else {
        return;
    };
    let cache_dir = brand::data_subdir_for_config(store_dir, "cache");
    let _ = manis_profile::write_private_atomic(&cache_dir, "benchmarks.state", &bytes);
}

pub(crate) fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Pre-loaded offline node pool and cached latencies shared across all offline policy groups in a
/// single snapshot pass so provider YAML files and `benchmarks.state` are parsed at most once.
#[derive(Clone, Debug, Default)]
pub(crate) struct OfflineNodePool {
    pub benchmarks: CachedBenchmarks,
    pub non_loopback_names: Vec<String>,
    pub node_protocols: BTreeMap<String, String>,
}

/// Builds both the redacted [`NodeSourceGroupData`] list and the [`OfflineNodePool`] in a single
/// pass over cached provider YAML files and `benchmarks.state`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub(crate) fn build_node_sources_and_pool(
    ctx: &NodeSourceBuildContext<'_>,
) -> (Vec<NodeSourceGroupData>, OfflineNodePool) {
    let benchmarks = ctx
        .cached_benchmarks
        .cloned()
        .unwrap_or_else(|| load_cached_benchmarks(ctx.store_dir));
    let now = current_unix_secs();
    let collapsed: BTreeSet<&str> = ctx.collapsed_groups.iter().map(String::as_str).collect();
    let mut groups = Vec::new();
    let mut seen_pool = BTreeSet::new();
    let mut non_loopback_names = Vec::new();
    let mut node_protocols = BTreeMap::new();

    let enabled_subs: Vec<&StoredSubscription> =
        ctx.subscriptions.iter().filter(|s| s.enabled).collect();
    let provider_indices = deduplicated_provider_indices(&enabled_subs);

    for (sub, provider_idx) in enabled_subs.iter().zip(provider_indices.iter().copied()) {
        let group_id = format!("subscription:{}", sub.id);
        let runtime_provider = format!("Subscription {}", provider_idx + 1);
        let (detail, nodes, non_loopback) = resolve_subscription_nodes(
            ctx,
            sub,
            &runtime_provider,
            provider_idx + 1,
            &benchmarks,
            now,
        );
        for node in &nodes {
            node_protocols
                .entry(node.name.clone())
                .or_insert_with(|| node.protocol.clone());
        }
        for name in non_loopback {
            if seen_pool.insert(name.clone()) {
                non_loopback_names.push(name);
            }
        }
        groups.push(NodeSourceGroupData {
            collapsed: collapsed.contains(group_id.as_str()),
            id: group_id,
            subscription_id: Some(sub.id.clone()),
            runtime_provider_name: Some(runtime_provider),
            name: sub.name.clone(),
            vehicle: if sub.source.is_https() {
                "HTTPS".to_owned()
            } else {
                "HTTP".to_owned()
            },
            detail,
            last_updated_unix_secs: sub.last_successful_update_unix_secs,
            nodes,
        });
    }

    if let Some(saved_group) = build_saved_single_nodes_group(ctx, &benchmarks, &collapsed, now) {
        for node in &saved_group.nodes {
            node_protocols
                .entry(node.name.clone())
                .or_insert_with(|| node.protocol.clone());
            if seen_pool.insert(node.name.clone()) {
                non_loopback_names.push(node.name.clone());
            }
        }
        groups.push(saved_group);
    }

    if groups.is_empty() && !ctx.live_providers.is_empty() {
        for (idx, provider) in ctx.live_providers.iter().enumerate() {
            let group_id = format!("mihomo:{idx}");
            let nodes: Vec<SourceNodeData> = provider
                .nodes
                .iter()
                .map(|node| {
                    let (cached_ms, measured_at) = benchmarks.latency_of(&node.name);
                    let latency =
                        cached_ms.or_else(|| parse_latency_ms(node.latency_label.as_deref()));
                    let protocol = normalize_protocol(&node.protocol);
                    node_protocols
                        .entry(node.name.clone())
                        .or_insert_with(|| protocol.clone());
                    SourceNodeData {
                        selected_global: is_global_selected(ctx, &group_id, &node.name),
                        name: node.name.clone(),
                        source_id: group_id.clone(),
                        runtime_provider_name: Some(provider.name.clone()),
                        region: region_code(&node.name),
                        protocol,
                        latency_ms: latency,
                        latency_measured_at_unix_secs: measured_at,
                        exit_ip: benchmarks.fresh_exit_ip(&node.name, now),
                        alive: node.alive,
                    }
                })
                .collect();
            groups.push(NodeSourceGroupData {
                collapsed: collapsed.contains(group_id.as_str()),
                id: group_id,
                subscription_id: None,
                runtime_provider_name: Some(provider.name.clone()),
                name: provider.name.clone(),
                vehicle: provider
                    .vehicle_type
                    .clone()
                    .unwrap_or_else(|| "Mihomo".to_owned()),
                detail: "live".to_owned(),
                last_updated_unix_secs: 0,
                nodes,
            });
        }
    }

    (
        groups,
        OfflineNodePool {
            benchmarks,
            non_loopback_names,
            node_protocols,
        },
    )
}

/// Computes offline policy group candidates from a pre-built [`OfflineNodePool`] with zero
/// additional disk reads or YAML parses.
#[must_use]
pub(crate) fn offline_policy_candidates_from_pool(
    matcher: &PolicyCandidateMatcher,
    policy_groups: &[ManagedPolicyGroup],
    pool: &OfflineNodePool,
) -> Vec<PolicyCandidateData> {
    let now = current_unix_secs();
    let make_node_candidate = |name: String| {
        let (latency_ms, latency_measured_at_unix_secs) = pool.benchmarks.latency_of(&name);
        let exit_ip = pool.benchmarks.fresh_exit_ip(&name, now);
        let protocol = pool.node_protocols.get(&name).cloned();
        PolicyCandidateData {
            name,
            kind: "node".to_owned(),
            latency_ms,
            latency_measured_at_unix_secs,
            exit_ip,
            protocol,
            alive: None,
        }
    };
    match matcher {
        PolicyCandidateMatcher::Explicit(members) => members
            .iter()
            .map(|member| {
                if member.source_id == "builtin" {
                    let is_proxy = member.node_name == "PROXY";
                    let name = if is_proxy {
                        manis_profile::MANIS_GLOBAL_GROUP_NAME.to_owned()
                    } else {
                        member.node_name.clone()
                    };
                    return PolicyCandidateData {
                        name,
                        kind: if is_proxy {
                            "policy_group".to_owned()
                        } else {
                            "builtin".to_owned()
                        },
                        latency_ms: None,
                        latency_measured_at_unix_secs: None,
                        exit_ip: None,
                        protocol: None,
                        alive: None,
                    };
                }
                if let Some(target_id) = member.source_id.strip_prefix("policy:") {
                    let name = policy_groups
                        .iter()
                        .find(|group| group.id == target_id)
                        .map_or_else(|| member.node_name.clone(), |group| group.name.clone());
                    return PolicyCandidateData {
                        name,
                        kind: "policy_group".to_owned(),
                        latency_ms: None,
                        latency_measured_at_unix_secs: None,
                        exit_ip: None,
                        protocol: None,
                        alive: None,
                    };
                }
                make_node_candidate(member.node_name.clone())
            })
            .collect(),
        PolicyCandidateMatcher::All => pool
            .non_loopback_names
            .iter()
            .cloned()
            .map(make_node_candidate)
            .collect(),
        PolicyCandidateMatcher::NameContains(pattern) => {
            let needle = pattern.to_lowercase();
            pool.non_loopback_names
                .iter()
                .filter(|name| name.to_lowercase().contains(&needle))
                .cloned()
                .map(make_node_candidate)
                .collect()
        }
    }
}

fn resolve_subscription_nodes(
    ctx: &NodeSourceBuildContext<'_>,
    sub: &StoredSubscription,
    runtime_provider_name: &str,
    display_index: usize,
    benchmarks: &CachedBenchmarks,
    now: u64,
) -> (String, Vec<SourceNodeData>, Vec<String>) {
    let live_matches: Vec<&LoadedProvider> = ctx
        .live_providers
        .iter()
        .filter(|provider| provider.name == runtime_provider_name)
        .collect();
    if !live_matches.is_empty() {
        let mut non_loopback = Vec::new();
        let nodes = live_matches
            .into_iter()
            .flat_map(|p| p.nodes.iter())
            .map(|node| {
                non_loopback.push(node.name.clone());
                let (cached_ms, measured_at) = benchmarks.latency_of(&node.name);
                let latency = cached_ms.or_else(|| parse_latency_ms(node.latency_label.as_deref()));
                SourceNodeData {
                    selected_global: is_global_selected(ctx, &sub.id, &node.name),
                    name: node.name.clone(),
                    source_id: sub.id.clone(),
                    runtime_provider_name: Some(runtime_provider_name.to_owned()),
                    region: region_code(&node.name),
                    protocol: normalize_protocol(&node.protocol),
                    latency_ms: latency,
                    latency_measured_at_unix_secs: measured_at,
                    exit_ip: benchmarks.fresh_exit_ip(&node.name, now),
                    alive: node.alive,
                }
            })
            .collect();
        return ("live".to_owned(), nodes, non_loopback);
    }

    if let Some(previewed) = ctx.preview_providers.get(&sub.id) {
        let mut non_loopback = Vec::new();
        let nodes = previewed
            .iter()
            .flat_map(|p| p.nodes.iter())
            .map(|node| {
                non_loopback.push(node.name.clone());
                let (cached_ms, measured_at) = benchmarks.latency_of(&node.name);
                SourceNodeData {
                    selected_global: is_global_selected(ctx, &sub.id, &node.name),
                    name: node.name.clone(),
                    source_id: sub.id.clone(),
                    runtime_provider_name: Some(runtime_provider_name.to_owned()),
                    region: region_code(&node.name),
                    protocol: normalize_protocol(&node.protocol),
                    latency_ms: cached_ms
                        .or_else(|| parse_latency_ms(node.latency_label.as_deref())),
                    latency_measured_at_unix_secs: measured_at,
                    exit_ip: benchmarks.fresh_exit_ip(&node.name, now),
                    alive: node.alive,
                }
            })
            .collect();
        return ("cached".to_owned(), nodes, non_loopback);
    }

    let cached = load_cached_provider_yaml(ctx.store_dir, display_index);
    if !cached.is_empty() {
        let non_loopback: Vec<String> = cached
            .iter()
            .filter(|n| !n.is_loopback)
            .map(|n| n.name.clone())
            .collect();
        let nodes = cached
            .into_iter()
            .map(|node| {
                let (latency_ms, latency_measured_at_unix_secs) = benchmarks.latency_of(&node.name);
                SourceNodeData {
                    selected_global: is_global_selected(ctx, &sub.id, &node.name),
                    latency_ms,
                    latency_measured_at_unix_secs,
                    exit_ip: benchmarks.fresh_exit_ip(&node.name, now),
                    region: region_code(&node.name),
                    protocol: normalize_protocol(&node.protocol),
                    name: node.name,
                    source_id: sub.id.clone(),
                    runtime_provider_name: Some(runtime_provider_name.to_owned()),
                    alive: None,
                }
            })
            .collect();
        return ("cached".to_owned(), nodes, non_loopback);
    }
    ("pending".to_owned(), Vec::new(), Vec::new())
}

fn build_saved_single_nodes_group(
    ctx: &NodeSourceBuildContext<'_>,
    benchmarks: &CachedBenchmarks,
    collapsed: &BTreeSet<&str>,
    now: u64,
) -> Option<NodeSourceGroupData> {
    let enabled: Vec<&StoredSingleNode> = ctx.single_nodes.iter().filter(|n| n.enabled).collect();
    if enabled.is_empty() {
        return None;
    }
    let nodes = enabled
        .into_iter()
        .enumerate()
        .map(|(offset, node)| {
            let provider_name = format!("Single node {}", offset + 1);
            let live_node = ctx
                .live_providers
                .iter()
                .find(|p| p.name == provider_name)
                .and_then(|p| p.nodes.iter().find(|n| n.name == node.name));
            let (cached_ms, measured_at) = benchmarks.latency_of(&node.name);
            let latency = cached_ms
                .or_else(|| live_node.and_then(|n| parse_latency_ms(n.latency_label.as_deref())));
            SourceNodeData {
                selected_global: is_global_selected(ctx, &node.id, &node.name),
                name: node.name.clone(),
                source_id: node.id.clone(),
                runtime_provider_name: Some(provider_name),
                region: region_code(&node.name),
                protocol: normalize_protocol(node.source.preview().protocol),
                latency_ms: latency,
                latency_measured_at_unix_secs: measured_at,
                exit_ip: benchmarks.fresh_exit_ip(&node.name, now),
                alive: live_node.and_then(|n| n.alive),
            }
        })
        .collect();
    Some(NodeSourceGroupData {
        id: "saved".to_owned(),
        subscription_id: None,
        runtime_provider_name: None,
        name: "Saved Nodes".to_owned(),
        vehicle: "URI".to_owned(),
        detail: "local".to_owned(),
        last_updated_unix_secs: 0,
        collapsed: collapsed.contains("saved"),
        nodes,
    })
}

fn is_global_selected(ctx: &NodeSourceBuildContext<'_>, source_id: &str, node_name: &str) -> bool {
    if let Some(saved) = ctx.node_selections.global() {
        return saved.node_name == node_name
            && (saved.source_id == source_id
                || saved.source_id == format!("subscription:{source_id}")
                || saved.source_id == "saved");
    }
    ctx.live_global_target == Some(node_name)
}

fn deduplicated_provider_indices(enabled_subs: &[&StoredSubscription]) -> Vec<usize> {
    let mut unique_sources = Vec::new();
    let mut indices = Vec::with_capacity(enabled_subs.len());
    for sub in enabled_subs {
        let idx = unique_sources
            .iter()
            .position(|existing| existing == &sub.source)
            .unwrap_or_else(|| {
                unique_sources.push(sub.source.clone());
                unique_sources.len() - 1
            });
        indices.push(idx);
    }
    indices
}

fn load_cached_provider_yaml(store_dir: &Path, display_index: usize) -> Vec<CachedYamlNode> {
    let file_name = format!("subscription-{display_index}.yaml");
    let candidates: [PathBuf; 2] = [
        brand::data_subdir_for_config(store_dir, "mihomo")
            .join("proxy_providers")
            .join(&file_name),
        store_dir
            .join("mihomo")
            .join("proxy_providers")
            .join(&file_name),
    ];
    let Some(contents) = candidates.iter().find_map(|path| {
        let meta = fs::metadata(path).ok()?;
        if !meta.is_file() || meta.len() > MAX_PROVIDER_YAML_BYTES {
            return None;
        }
        fs::read_to_string(path).ok()
    }) else {
        return Vec::new();
    };
    parse_provider_yaml_nodes(&contents)
}

fn parse_provider_yaml_nodes(yaml: &str) -> Vec<CachedYamlNode> {
    let Ok(Value::Object(root)) = serde_saphyr::from_str::<Value>(yaml) else {
        return Vec::new();
    };
    let Some(Value::Array(proxies)) = root.get("proxies") else {
        return Vec::new();
    };
    let mut nodes = Vec::with_capacity(proxies.len());
    for entry in proxies {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let Some(name) = obj
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty() && !v.chars().any(char::is_control))
        else {
            continue;
        };
        let protocol = obj
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("Proxy")
            .to_owned();
        let is_loopback = obj
            .get("server")
            .and_then(Value::as_str)
            .is_some_and(is_loopback_or_unspecified_server);
        nodes.push(CachedYamlNode {
            name: name.to_owned(),
            protocol,
            is_loopback,
        });
    }
    nodes
}

fn is_loopback_or_unspecified_server(server: &str) -> bool {
    let trimmed = server.trim();
    let host = trimmed
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .unwrap_or(trimmed);
    if host.eq_ignore_ascii_case("localhost") || host.eq_ignore_ascii_case("localhost.") {
        return true;
    }
    host.parse::<IpAddr>()
        .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
}

fn parse_latency_ms(label: Option<&str>) -> Option<u64> {
    let number = label?.split_whitespace().next()?;
    let integer = number.split('.').next()?;
    integer.parse::<u64>().ok().filter(|ms| *ms > 0)
}

/// Helper to construct a [`NodeIdentity`] safely from `(source_id, node_name)`.
pub(crate) fn make_node_identity(source_id: &str, node_name: &str) -> Result<NodeIdentity, String> {
    NodeIdentity::new(source_id.trim(), node_name.trim()).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{normalize_protocol, parse_provider_yaml_nodes, region_code};

    #[test]
    fn region_codes_match_english_chinese_and_fallback() {
        assert_eq!(region_code("香港 IEPL 01"), "HK");
        assert_eq!(region_code("日本东京 02"), "JP");
        assert_eq!(region_code("Singapore 01"), "SG");
        assert_eq!(region_code("US-West-01"), "US");
        assert_eq!(region_code("台湾台北 01"), "TW");
        assert_eq!(region_code("Australia 01"), "AU");
        assert_eq!(region_code("日本🇯🇵"), "JP");
        assert_eq!(region_code("233boy-tcp-66.98.118.202"), "--");
        assert_eq!(region_code("Proxy"), "--");
        assert_eq!(region_code("DIRECT"), "--");
        assert_eq!(region_code("01"), "--");
    }

    #[test]
    fn provider_yaml_extracts_names_protocols_and_marks_loopback_placeholders() {
        let yaml = r"
proxies:
  - name: '剩余流量: 120 GB'
    type: ss
    server: 127.0.0.1
    port: 80
    password: secret-should-never-leak
  - name: '香港 IEPL 01'
    type: trojan
    server: hk.example.invalid
    port: 443
    password: secret-should-never-leak
  - name: '日本 01'
    type: hysteria2
    server: jp.example.invalid
    port: 443
";
        let nodes = parse_provider_yaml_nodes(yaml);
        assert_eq!(nodes.len(), 3);
        assert!(nodes[0].is_loopback);
        assert!(!nodes[1].is_loopback);
        assert_eq!(normalize_protocol(&nodes[1].protocol), "Trojan");
        assert_eq!(normalize_protocol(&nodes[2].protocol), "Hysteria2");
    }
}
