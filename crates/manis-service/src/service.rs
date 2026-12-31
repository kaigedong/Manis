//! Unified headless Manis service facade shared by native desktop, mobile, and CLI frontends.
//!
//! `ManisService` owns the authoritative in-memory projection of portable configuration
//! (`config.jsonc`), per-device local state (`cache/local-state.json`), live runtime telemetry,
//! and reactive change notifications so platform UIs remain thin presentation shells.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use manis_core::{
    ManagedPolicyGroup, ManagedPolicyIcon, ManagedPolicyStrategy, NodeIdentity,
    PolicyCandidateKind, PolicyCandidateMatcher, PolicyCatalog, PolicyGroupKind,
    PolicyWorkspaceState, ProxyId, ProxyMode, RoutingMode,
};
use manis_mihomo::{Connection, ConnectionsState, MihomoClient, to_policy_catalog};
use manis_profile::{
    ManualRule, ManualRuleKind, ProxyDnsServer, SecretAuthKey, render_mihomo_yaml_for_android,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config_backup;
use crate::config_jsonc;
use crate::control_api::{
    ConfigSummaryInput, ConnectionsFilter, ControlRequest, ControlResponse, DnsQueryParams,
    ExplainContext, ExplainParams, LogsFilter, PoliciesData, PolicyCandidateData, PolicyGroupData,
    RedactedSubscriptionData, ReloadData, ResponseSource, SelectPolicyData, SelectPolicyParams,
    SetRoutingModeData, SetRoutingModeParams, StatusData, audit_routes, build_config_summary,
    build_dns_query_data, build_rules_data, build_traffic_data, connection_to_data, explain_route,
    filter_connections, filter_logs, parse_routing_mode, redact_proxy_dns_hosts, redact_url_host,
    strategy_wire_name, validate_config,
};
use crate::diagnostics::recent_ui_logs;
use crate::localization::{
    LanguagePreference, load_language_preference_in, save_language_preference_in,
};
use crate::manual_rule::{load_manual_rules_in, save_manual_rules_in};
use crate::mihomo::{
    self, KernelLogEntry, LoadedProvider, LocalRoutingRuleGroup, NodeSelectionPreferences,
    QxRuleSourceDefinitionUpdate, RemoteSourceRefreshInterval, StoredProxyDnsEntry,
    StoredQxRuleSource, StoredSingleNode, StoredSubscription, StoredTailscaleConfig,
};
use crate::node_sources::{
    CachedBenchmarks, NodeSourceBuildContext, OfflineNodePool, build_node_sources_and_pool,
    current_unix_secs, load_cached_benchmarks, make_node_identity,
    offline_policy_candidates_from_pool, save_cached_benchmarks,
};
pub use crate::node_sources::{
    ManagedPolicySummaryData, NodeSourceGroupData, PolicyMemberInput, SourceNodeData,
};
use crate::rule_source::download_qx_rule_document_secret;
use crate::telemetry::TrafficCollector;

/// Errors returned when initializing or mutating [`ManisService`].
#[derive(Debug, Error)]
pub enum ServiceError {
    /// Store directory path was relative, symlinked, or could not be initialized.
    #[error("service store directory is unavailable: {0}")]
    InvalidStoreDir(String),
    /// Portable configuration file (`config.jsonc`) could not be loaded or saved.
    #[error("portable configuration error: {0}")]
    Config(String),
    /// Per-device local state (`cache/local-state.json`) could not be loaded or saved.
    #[error("local device state error: {0}")]
    LocalState(String),
}

/// One typed condition entry in a [`ServiceCommand::UpsertManualRule`] payload.
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ManualRuleConditionInput {
    /// Storage key (`host`, `host-suffix`, `ip-cidr`, `process-name`, `dst-port`, `final`, etc.).
    pub kind: String,
    /// Match value (empty for `final`).
    #[serde(default)]
    pub parameter: String,
}

/// One rule item inside [`ServiceCommand::UpsertLocalRuleGroup`].
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LocalRuleItemInput {
    /// One to four `AND`-combined conditions.
    pub conditions: Vec<ManualRuleConditionInput>,
    /// Whether this rule is enabled.
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// Rendered Android Mihomo YAML payload returned by [`ServiceCommand::RenderAndroidConfig`].
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AndroidRenderedConfigData {
    /// Rendered Mihomo YAML configuration ready for Android `VpnService`.
    pub yaml: String,
    /// Non-fatal warnings (never containing subscription credentials).
    pub warnings: Vec<String>,
    /// Number of active subscription providers.
    pub providers: usize,
    /// Number of active direct single nodes.
    pub nodes: usize,
    /// Number of compiled policy groups.
    pub groups: usize,
    /// Number of compiled routing rules.
    pub rules: usize,
    /// Configured mixed proxy listener port.
    pub mixed_port: u16,
}

/// Summary returned by [`ServiceCommand::RefreshRemoteRuleSources`].
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRefreshSummaryData {
    /// Number of remote rule sources refreshed successfully.
    pub refreshed: usize,
    /// Non-fatal redacted error summaries for failed sources.
    pub errors: Vec<String>,
}

/// Unified command envelope accepted by [`ManisService::dispatch_command`] and
/// [`ManisService::dispatch_json`] across native UI frontends and FFI bridges.
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(tag = "command", content = "params", rename_all = "snake_case")]
pub enum ServiceCommand {
    /// Returns a complete redacted [`ServiceWorkspaceSnapshot`] for rendering all 5 workspaces.
    GetSnapshot,
    /// Dispatches any standard Control API request (`status`, `policies`, `explain`, `audit`, etc.).
    Control(ControlRequest),
    /// Updates UI language preference in per-device `cache/local-state.json`.
    SetLanguage {
        /// `"system"`, `"en"`, or `"zh"`.
        preference: String,
    },
    /// Exports raw portable `config.jsonc` text (for explicit user file backup/transfer).
    ExportPortableConfig,
    /// Validates and replaces portable `config.jsonc` atomically, reloading memory state.
    ImportPortableConfig {
        /// Full `manis-config-v2` JSONC content.
        content: String,
    },
    /// Enables or disables a remote rule source or local rule group block in `config.jsonc`.
    ToggleRuleBlock {
        /// Rule block identifier (`qx-rule-*` or `local-rule-*`).
        block_id: String,
        /// Target enabled state.
        enabled: bool,
    },
    /// Reorders the unified rules evaluation pipeline in `config.jsonc`.
    ReorderRulePipeline {
        /// Ordered list of rule block IDs (`manual`, `qx-rule-*`, `local-rule-*`).
        order: Vec<String>,
    },
    /// Reorders managed policy groups in `config.jsonc` for user-preferred visual layout.
    ReorderPolicyGroups {
        /// Ordered list of managed policy group IDs (`policy-*` / `group-*`).
        order: Vec<String>,
    },
    /// Creates or replaces a manual (optionally compound `AND`) rule in `config.jsonc`.
    UpsertManualRule {
        /// Optional existing rule index to replace; `None` prepends before `FINAL`.
        #[serde(default)]
        index: Option<usize>,
        /// One to four `AND`-combined conditions.
        conditions: Vec<ManualRuleConditionInput>,
        /// Target policy group name, `DIRECT`, or `REJECT`.
        target: String,
        /// Whether the rule is enabled.
        #[serde(default = "default_true")]
        enabled: bool,
    },
    /// Removes a manual rule by index from `config.jsonc`.
    RemoveManualRule {
        /// Zero-based manual rule index.
        index: usize,
    },
    /// Updates per-device Tailscale outbound configuration in `cache/local-state.json`.
    SetTailscale {
        /// Whether built-in Tailscale outbound is enabled.
        enabled: bool,
        /// Optional replacement auth key (omitted keeps existing stored key; empty clears).
        #[serde(default)]
        auth_key: Option<String>,
        /// Optional device hostname override.
        #[serde(default)]
        hostname: Option<String>,
        /// Optional custom Headscale/Tailscale control URL.
        #[serde(default)]
        control_url: Option<String>,
        /// Optional Tailscale exit node name or IP.
        #[serde(default)]
        exit_node: Option<String>,
        /// Additional advertised/routed subnet CIDRs.
        #[serde(default)]
        subnet_cidrs: Vec<String>,
    },
    /// Replaces custom proxy DNS (`DoH`) servers in `config.jsonc`.
    SetProxyDns {
        /// Ordered HTTPS `DoH` URLs.
        urls: Vec<String>,
    },
    /// Creates or updates a subscription source in `config.jsonc`.
    UpsertSubscription {
        /// Existing subscription ID to edit, or `None` to create a new source.
        #[serde(default)]
        id: Option<String>,
        /// Human-readable subscription label.
        name: String,
        /// Full HTTPS subscription URL, or empty when editing an existing subscription without
        /// changing its URL (never echoed back in redacted snapshots).
        #[serde(default)]
        url: String,
        /// Whether this subscription is enabled.
        #[serde(default = "default_true")]
        enabled: bool,
        /// Optional per-subscription node-resolution `DoH` mode (`"auto"` or `"custom"`).
        /// When `None`, existing `DoH` settings on this subscription are preserved.
        #[serde(default)]
        proxy_dns_mode: Option<String>,
        /// Explicit HTTPS `DoH` URLs for this subscription when `proxy_dns_mode == Some("custom")`.
        #[serde(default)]
        proxy_dns_urls: Vec<String>,
    },
    /// Removes a subscription source by ID from `config.jsonc`.
    RemoveSubscription {
        /// Subscription identifier (`source-*`).
        id: String,
    },
    /// Creates or updates a single VLESS node source in `config.jsonc`.
    UpsertSingleNode {
        /// Existing single-node ID to edit, or `None` to create a new node.
        #[serde(default)]
        id: Option<String>,
        /// Display name for the node.
        name: String,
        /// Full VLESS share link.
        link: String,
        /// Whether this single node is enabled.
        #[serde(default = "default_true")]
        enabled: bool,
    },
    /// Removes a single node by ID from `config.jsonc`.
    RemoveSingleNode {
        /// Single-node identifier (`saved-*`).
        id: String,
    },
    /// Creates or updates a managed policy group in `config.jsonc`.
    UpsertPolicyGroup {
        /// Existing policy group ID (`policy-*`) or `None` to create a new group.
        #[serde(default)]
        id: Option<String>,
        /// Policy group display name.
        name: String,
        /// `"manual"` or `"latency"`.
        #[serde(default)]
        strategy: String,
        /// Optional icon key (`"none"`, `"bolt"`, `"globe"`, `"shield"`, `"compass"`).
        #[serde(default)]
        icon: Option<String>,
        /// Optional automatic latency test interval in seconds (`60..=86400`).
        #[serde(default)]
        test_interval_secs: Option<u32>,
        /// Optional required latency improvement in milliseconds (`0..=5000`).
        #[serde(default)]
        switch_tolerance_ms: Option<u16>,
        /// `"all"`, `"name_contains"`, or `"explicit"`.
        #[serde(default)]
        matcher_kind: String,
        /// Substring filter when `matcher_kind == "name_contains"`.
        #[serde(default)]
        name_filter: Option<String>,
        /// Explicit member identities when `matcher_kind == "explicit"`.
        #[serde(default)]
        members: Vec<PolicyMemberInput>,
    },
    /// Removes a managed policy group by ID from `config.jsonc`.
    RemovePolicyGroup {
        /// Policy group identifier (`policy-*`).
        id: String,
    },
    /// Creates or updates a remote QX/Clash rule source in `config.jsonc`.
    UpsertRemoteRuleSource {
        /// Existing remote rule source ID (`qx-rule-*`) or `None` to create a new source.
        #[serde(default)]
        id: Option<String>,
        /// Display label for the rule source.
        name: String,
        /// HTTPS URL to the rule list.
        url: String,
        /// Target policy name (`DIRECT`, `REJECT`, or managed group name).
        target_policy: String,
        /// Whether the rule source is enabled.
        #[serde(default = "default_true")]
        enabled: bool,
        /// Optional pre-fetched rule list text; when omitted, downloads via HTTPS.
        #[serde(default)]
        content: Option<String>,
    },
    /// Removes a remote rule source by ID from `config.jsonc`.
    RemoveRemoteRuleSource {
        /// Remote rule source identifier (`qx-rule-*`).
        id: String,
    },
    /// Downloads and caches fresh rule lists for all enabled remote rule sources.
    RefreshRemoteRuleSources,
    /// Creates or updates a local routing rule group in `config.jsonc`.
    UpsertLocalRuleGroup {
        /// Existing local rule group ID (`local-rule-*`) or `None` to create a new group.
        #[serde(default)]
        id: Option<String>,
        /// Display name for the local rule group.
        name: String,
        /// Target policy name for every rule in this group.
        target_policy: String,
        /// Whether the local rule group is enabled.
        #[serde(default = "default_true")]
        enabled: bool,
        /// Ordered rules owned by this group.
        #[serde(default)]
        rules: Vec<LocalRuleItemInput>,
    },
    /// Removes a local routing rule group by ID from `config.jsonc`.
    RemoveLocalRuleGroup {
        /// Local rule group identifier (`local-rule-*`).
        id: String,
    },
    /// Updates the fallback (`FINAL` / `MATCH`) policy target in `config.jsonc`.
    SetFallbackPolicy {
        /// Target policy name (`DIRECT`, `REJECT`, or policy group name).
        target: String,
    },
    /// Attaches a live Mihomo controller endpoint for real-time telemetry, DNS, and policy switches.
    AttachLiveController {
        /// Loopback HTTP (`http://127.0.0.1:9090`) or Unix socket (`unix:///path`) endpoint.
        endpoint: String,
        /// Optional bearer secret for HTTP controllers.
        #[serde(default)]
        secret: Option<String>,
        /// Optional active proxy mode (`"off"`, `"system"`, or `"tun"`).
        #[serde(default)]
        proxy_mode: Option<String>,
    },
    /// Detaches any live Mihomo controller and clears live session telemetry.
    DetachLiveController,
    /// Polls the attached Mihomo controller for fresh policies, connections, and optional core logs.
    SyncLiveRuntime {
        /// Optional absolute path to Mihomo's `core.log` for incremental log tailing.
        #[serde(default)]
        core_log_path: Option<String>,
    },
    /// Records fresh per-node benchmark latencies and/or exit IPs, propagates them across all
    /// policy groups and node sources, persists `cache/benchmarks.state`, and re-evaluates
    /// affected automatic (`latency` / `url-test`) policy groups.
    RecordBenchmarkResults {
        /// Measured node delays (`node_name -> Some(ms)` for reachable, `None` for timed out).
        #[serde(default)]
        latencies: BTreeMap<String, Option<u64>>,
        /// Discovered public exit IPv4 literals (`node_name -> ipv4`).
        #[serde(default)]
        exit_ips: BTreeMap<String, String>,
        /// Measurement Unix timestamp in seconds (`0` uses the current wall clock).
        #[serde(default)]
        measured_at_unix_secs: u64,
    },
    /// Selects the Global routing exit node, persisting to `local-state.json` and applying live.
    SelectGlobalNode {
        /// Parent source ID (`source-*`, `saved-*`, or `mihomo:*`).
        source_id: String,
        /// Target proxy node display name.
        node_name: String,
    },
    /// Persists expand/collapse state for a node source card in `cache/ui-state.json`.
    SetGroupCollapsed {
        /// Stable source group ID (e.g. `"subscription:source-..."` or `"saved"`).
        group_id: String,
        /// Whether the source card is collapsed.
        collapsed: bool,
    },
    /// Downloads and previews a fresh node list for a stored subscription source.
    RefreshSubscription {
        /// Stored subscription identifier (`source-*`).
        id: String,
    },
    /// Updates per-device launch-at-login and auto-connect startup preferences.
    SetStartupPreferences {
        /// Optional new launch-at-login toggle state.
        #[serde(default)]
        launch_at_login: Option<bool>,
        /// Optional new auto-connect-on-startup toggle state.
        #[serde(default)]
        auto_connect: Option<bool>,
    },
    /// Enables or disables a stored subscription source by ID.
    ToggleSubscription {
        /// Subscription identifier (`source-*`).
        id: String,
        /// Whether this subscription is enabled.
        enabled: bool,
    },
    /// Enables or disables a stored single-node source by ID.
    ToggleSingleNode {
        /// Single-node identifier (`saved-*`).
        id: String,
        /// Whether this single node is enabled.
        enabled: bool,
    },
    /// Enables or disables one manual routing rule by index.
    ToggleManualRule {
        /// Zero-based index inside the manual rules list.
        index: usize,
        /// Whether this manual rule is enabled.
        enabled: bool,
    },
    /// Changes the target policy of a local rule group or remote rule source.
    RetargetRuleBlock {
        /// Rule block identifier (`local-rule-*` or `qx-rule-*`).
        block_id: String,
        /// Target policy name (`DIRECT`, `REJECT`, or managed group name).
        target_policy: String,
    },
    /// Adds or removes a candidate member (node, builtin, or child policy group) on a managed
    /// policy group, materializing `all` / `name_contains` matchers to `explicit` when needed and
    /// enforcing acyclic policy references.
    EditPolicyGroupMember {
        /// Managed policy group ID (`policy-*`).
        policy_id: String,
        /// `"add"` or `"remove"`.
        action: String,
        /// Member source ID (`source-*`, `saved-*`, `policy:<id>`, or `builtin`).
        source_id: String,
        /// Member node or child policy group display name.
        node_name: String,
    },
    /// Changes the target policy of a non-final manual (or compound `AND`) rule by index.
    RetargetManualRule {
        /// Zero-based index inside the manual rules list.
        index: usize,
        /// Target policy name (`DIRECT`, `REJECT`, or managed group name).
        target_policy: String,
    },
    /// Compiles portable `config.jsonc` + `local-state.json` into Android TUN Mihomo YAML.
    RenderAndroidConfig {
        /// App-private Mihomo runtime directory where `single_nodes/` are synchronized.
        data_dir: String,
        /// Inherited Android `VpnService` TUN file descriptor (typically `3`).
        tun_fd: i32,
        /// Optional Android active-network resolvers used when no custom/subscription `DoH` exists.
        #[serde(default)]
        system_dns: Vec<String>,
    },
}

const fn default_true() -> bool {
    true
}

/// Per-device startup and autostart preferences stored in `cache/local-state.json`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StartupPreferencesData {
    /// Whether Manis launches automatically at OS login.
    pub launch_at_login: bool,
    /// Whether opening Manis automatically starts the managed routing core.
    pub auto_connect: bool,
    /// Whether the host platform supports managing login startup items.
    pub autostart_supported: bool,
}

/// Per-subscription node-resolution `DoH` summary exposed to in-process native GUI editors.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionDnsInfoData {
    /// Subscription identifier (`source-*`).
    pub id: String,
    /// `true` when manually overridden on this subscription; `false` when following subscription YAML.
    pub custom: bool,
    /// Active `DoH` URLs belonging to this subscription (discovered or manually configured).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub urls: Vec<String>,
}

/// Complete redacted workspace projection consumed by native UI shells.
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServiceWorkspaceSnapshot {
    /// Monotonic revision incremented on every state mutation.
    pub revision: u64,
    /// Per-device language preference key (`system`, `en`, `zh`).
    pub language: String,
    /// Per-device startup preferences (`launchAtLogin`, `autoConnect`).
    #[serde(default)]
    pub startup: StartupPreferencesData,
    /// Runtime status summary.
    pub status: StatusData,
    /// Authoritative policy groups and selections.
    pub policies: PoliciesData,
    /// Ordered rule pipeline (manual, local groups, remote rule sources, fallback).
    pub rules: crate::control_api::RulesData,
    /// Redacted configuration overview (subscriptions, single nodes, DNS, Tailscale).
    pub config: crate::control_api::protocol::ConfigSummaryData,
    /// Redacted node source groups (subscriptions and saved single nodes) with all nodes.
    #[serde(default)]
    pub node_sources: Vec<NodeSourceGroupData>,
    /// Editable managed policy group definitions stored in `config.jsonc`.
    #[serde(default)]
    pub managed_policies: Vec<ManagedPolicySummaryData>,
    /// Per-subscription node-resolution `DoH` entries for local desktop editors.
    #[serde(default)]
    pub subscription_dns: Vec<SubscriptionDnsInfoData>,
    /// Persisted collapsed source group identifiers (`cache/ui-state.json`).
    #[serde(default)]
    pub collapsed_groups: Vec<String>,
}

/// Portable configuration export payload returned by [`ServiceCommand::ExportPortableConfig`].
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PortableConfigExportData {
    /// Portable `config.jsonc` format identifier (`manis-config-v2`).
    pub format: String,
    /// Raw JSONC configuration document (contains no per-device secrets or sync timestamps).
    pub content: String,
}

struct PolicyGroupUpsertArgs<'a> {
    id: Option<&'a str>,
    name: &'a str,
    strategy: &'a str,
    icon: Option<&'a str>,
    test_interval_secs: Option<u32>,
    switch_tolerance_ms: Option<u16>,
    matcher_kind: &'a str,
    name_filter: Option<&'a str>,
    members: Vec<PolicyMemberInput>,
}

/// Headless, UI-framework-agnostic Manis workspace and control service.
pub struct ManisService {
    store_dir: PathBuf,
    revision: u64,
    language: LanguagePreference,
    proxy_mode: ProxyMode,
    routing_mode: RoutingMode,
    subscriptions: Vec<StoredSubscription>,
    single_nodes: Vec<StoredSingleNode>,
    policy_groups: Vec<ManagedPolicyGroup>,
    manual_rules: Vec<ManualRule>,
    local_rule_groups: Vec<LocalRoutingRuleGroup>,
    rule_sources: Vec<StoredQxRuleSource>,
    rule_group_order: Vec<String>,
    proxy_dns: Vec<StoredProxyDnsEntry>,
    tailscale: StoredTailscaleConfig,
    node_selections: NodeSelectionPreferences,
    collapsed_groups: Vec<String>,
    live_providers: Vec<LoadedProvider>,
    preview_providers: BTreeMap<String, Vec<LoadedProvider>>,
    catalog: Option<PolicyCatalog>,
    workspace: PolicyWorkspaceState,
    connections: Vec<Connection>,
    upload_total_bytes: u64,
    download_total_bytes: u64,
    kernel_logs: VecDeque<KernelLogEntry>,
    collector: TrafficCollector,
    live_client: Option<MihomoClient<mihomo::AnyControllerTransport>>,
    benchmark_cache: CachedBenchmarks,
    settled_url_test_groups: BTreeSet<String>,
    core_log_offset: u64,
    next_log_sequence: u64,
    subscribers: Vec<async_channel::Sender<u64>>,
    snapshot_cache: Mutex<Option<(SnapshotCacheKey, Arc<ServiceWorkspaceSnapshot>)>>,
    config_signature: Option<(SystemTime, u64)>,
}

type SnapshotCacheKey = (
    u64,
    Option<SystemTime>,
    Option<SystemTime>,
    Option<SystemTime>,
);

impl ManisService {
    /// Opens a Manis workspace rooted at `store_dir`, loading portable `config.jsonc` and
    /// per-device `cache/local-state.json` without modifying system proxies or starting kernels.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceError`] if `store_dir` is invalid or cannot be created/loaded safely.
    pub fn open(store_dir: PathBuf) -> Result<Self, ServiceError> {
        if !store_dir.is_absolute() {
            return Err(ServiceError::InvalidStoreDir(
                "store directory must be an absolute path".to_owned(),
            ));
        }
        std::fs::create_dir_all(&store_dir)
            .map_err(|error| ServiceError::InvalidStoreDir(error.to_string()))?;

        let collector = TrafficCollector::open(Some(store_dir.clone()));
        let benchmark_cache = load_cached_benchmarks(&store_dir);
        let mut service = Self {
            store_dir,
            revision: 1,
            language: LanguagePreference::FollowSystem,
            proxy_mode: ProxyMode::Off,
            routing_mode: RoutingMode::Rule,
            subscriptions: Vec::new(),
            single_nodes: Vec::new(),
            policy_groups: Vec::new(),
            manual_rules: Vec::new(),
            local_rule_groups: Vec::new(),
            rule_sources: Vec::new(),
            rule_group_order: Vec::new(),
            proxy_dns: Vec::new(),
            tailscale: StoredTailscaleConfig::default(),
            node_selections: NodeSelectionPreferences::default(),
            collapsed_groups: Vec::new(),
            live_providers: Vec::new(),
            preview_providers: BTreeMap::new(),
            catalog: None,
            workspace: PolicyWorkspaceState::default(),
            connections: Vec::new(),
            upload_total_bytes: 0,
            download_total_bytes: 0,
            kernel_logs: VecDeque::new(),
            collector,
            live_client: None,
            benchmark_cache,
            settled_url_test_groups: BTreeSet::new(),
            core_log_offset: 0,
            next_log_sequence: 1,
            subscribers: Vec::new(),
            snapshot_cache: Mutex::new(None),
            config_signature: None,
        };
        service.reload_from_disk()?;
        Ok(service)
    }

    /// Returns the absolute directory backing this service's configuration and cache files.
    #[must_use]
    pub fn store_dir(&self) -> &Path {
        &self.store_dir
    }

    /// Returns the current monotonic state revision counter.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Returns the active routing mode (`rule`, `global`, or `direct`).
    #[must_use]
    pub const fn routing_mode(&self) -> RoutingMode {
        self.routing_mode
    }

    /// Returns the active proxy mode (`off`, `system`, or `tun`).
    #[must_use]
    pub const fn proxy_mode(&self) -> ProxyMode {
        self.proxy_mode
    }

    /// Subscribes to monotonic state revision notifications emitted after every mutation.
    #[must_use]
    pub fn subscribe(&mut self) -> async_channel::Receiver<u64> {
        let (tx, rx) = async_channel::bounded(64);
        self.subscribers.push(tx);
        rx
    }

    /// Reloads portable `config.jsonc` and per-device `cache/local-state.json` from disk.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceError`] if either persisted document is malformed or unreadable.
    pub fn reload_from_disk(&mut self) -> Result<(), ServiceError> {
        let _ = config_jsonc::load(&self.store_dir)
            .map_err(|error| ServiceError::Config(error.to_string()))?;
        let _ = crate::local_state::load(&self.store_dir)
            .map_err(|error| ServiceError::LocalState(error.to_string()))?;

        self.language = load_language_preference_in(&self.store_dir)
            .map_err(|error| ServiceError::LocalState(error.to_string()))?;
        self.routing_mode = mihomo::load_routing_mode_in(&self.store_dir)
            .map_err(|error| ServiceError::Config(error.to_string()))?;
        self.subscriptions = mihomo::load_subscription_sources_in(&self.store_dir)
            .map_err(|error| ServiceError::Config(error.to_string()))?;
        self.single_nodes = mihomo::load_single_node_sources_in(&self.store_dir)
            .map_err(|error| ServiceError::Config(error.to_string()))?;
        self.policy_groups = mihomo::load_managed_policy_groups_in(&self.store_dir)
            .map_err(|error| ServiceError::Config(error.to_string()))?;
        self.manual_rules = load_manual_rules_in(&self.store_dir)
            .map_err(|error| ServiceError::Config(error.to_string()))?;
        self.local_rule_groups = mihomo::load_local_routing_rule_groups_in(&self.store_dir)
            .map_err(|error| ServiceError::Config(error.to_string()))?;
        self.rule_sources = mihomo::load_qx_rule_sources_in(&self.store_dir)
            .map_err(|error| ServiceError::Config(error.to_string()))?;
        self.rule_group_order = mihomo::load_routing_rule_group_order_in(&self.store_dir)
            .map_err(|error| ServiceError::Config(error.to_string()))?;
        self.proxy_dns = mihomo::load_custom_proxy_dns_entries_in(&self.store_dir)
            .map_err(|error| ServiceError::Config(error.to_string()))?;
        self.tailscale = mihomo::load_tailscale_config_in(&self.store_dir)
            .map_err(|error| ServiceError::LocalState(error.to_string()))?;
        self.node_selections = mihomo::load_node_selection_preferences_in(&self.store_dir)
            .map_err(|error| ServiceError::LocalState(error.to_string()))?;
        self.collapsed_groups =
            mihomo::load_collapsed_groups_in(&self.store_dir).unwrap_or_default();
        self.sync_workspace_selections();
        self.config_signature = read_config_signature(&self.store_dir);
        Ok(())
    }

    /// Reloads portable `config.jsonc` and per-device state if `config.jsonc`'s `(mtime, len)`
    /// changed on disk since this service last loaded or wrote it.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceError`] if the modified configuration on disk cannot be parsed.
    pub fn reload_store_if_changed_on_disk(&mut self) -> Result<bool, ServiceError> {
        let current = read_config_signature(&self.store_dir);
        if current == self.config_signature {
            return Ok(false);
        }
        self.reload_from_disk()?;
        self.bump_revision();
        Ok(true)
    }

    /// Validates `config.jsonc` on disk (including JSONC syntax and rule/policy references)
    /// before reloading this service's in-memory state.
    ///
    /// If validation fails, the existing in-memory workspace remains completely untouched.
    ///
    /// # Errors
    ///
    /// Returns a machine-readable `(error_code, message)` pair when `config.jsonc` cannot be
    /// read, fails validation, or fails to reload.
    pub fn validate_and_reload_store(&mut self) -> Result<ReloadData, (&'static str, String)> {
        let config_path = self.store_dir.join("config.jsonc");
        if config_path.exists() {
            let content = std::fs::read_to_string(&config_path).map_err(|error| {
                (
                    "reload_failed",
                    format!("failed to read config.jsonc: {error}"),
                )
            })?;
            config_backup::prepare_import(&content)
                .map_err(|error| ("invalid_configuration", error.to_string()))?;
        }
        self.reload_from_disk()
            .map_err(|error| ("reload_failed", error.to_string()))?;
        self.bump_revision();
        let proxy_mode = match self.proxy_mode {
            ProxyMode::Off => "off",
            ProxyMode::System => "system",
            ProxyMode::Tun => "tun",
        };
        Ok(ReloadData {
            reloaded_store: true,
            applied_kernel: false,
            proxy_mode: proxy_mode.to_owned(),
            subscriptions: self.subscriptions.len(),
            single_nodes: self.single_nodes.len(),
            policy_groups: self.policy_groups.len(),
        })
    }

    /// Installs or refreshes a live [`PolicyCatalog`] snapshot while re-applying authoritative
    /// per-device selections from `local-state.json`, pushing mismatched manual targets to the
    /// live Mihomo controller, and pruning stale saved targets that are no longer valid candidates.
    pub fn apply_catalog_snapshot(&mut self, mut catalog: PolicyCatalog) {
        let mut selections_dirty = false;

        let global_sync = self
            .node_selections
            .global()
            .map(|identity| identity.node_name.clone())
            .and_then(|global_name| {
                let global_group = catalog
                    .iter()
                    .find(|group| group.name == manis_profile::MANIS_GLOBAL_GROUP_NAME)?;
                global_group
                    .nodes
                    .iter()
                    .any(|node| node.name == global_name)
                    .then(|| {
                        let needs_push =
                            global_group.target.as_deref() != Some(global_name.as_str());
                        (global_name, needs_push)
                    })
            });
        if let Some((global_name, needs_push)) = global_sync {
            if needs_push && let Some(client) = self.live_client.as_ref() {
                let _ = client
                    .select_policy_group_node(manis_profile::MANIS_GLOBAL_GROUP_NAME, &global_name);
            }
            let _ =
                catalog.apply_selector_target(manis_profile::MANIS_GLOBAL_GROUP_NAME, &global_name);
        }

        let group_meta: Vec<(String, bool, Option<String>, Vec<String>)> = catalog
            .iter()
            .filter(|group| {
                group.name != manis_profile::MANIS_GLOBAL_GROUP_NAME
                    && group.name != manis_profile::MANIS_EXIT_IP_PROBE_GROUP_NAME
            })
            .map(|group| {
                (
                    group.name.clone(),
                    group.kind.allows_manual_selection(),
                    group.target.clone(),
                    group.nodes.iter().map(|node| node.name.clone()).collect(),
                )
            })
            .collect();

        for (name, allows_manual, current_target, node_names) in group_meta {
            let Some(saved_target) = self.node_selections.policy_target(&name).map(str::to_owned)
            else {
                continue;
            };
            if !allows_manual {
                self.node_selections.remove_policy_target(&name);
                selections_dirty = true;
                continue;
            }
            if node_names
                .iter()
                .any(|candidate| candidate == &saved_target)
            {
                if current_target.as_deref() != Some(saved_target.as_str())
                    && let Some(client) = self.live_client.as_ref()
                {
                    let _ = client.select_policy_group_node(&name, &saved_target);
                }
                let _ = catalog.apply_selector_target(&name, &saved_target);
            } else if !node_names.is_empty() {
                self.node_selections.remove_policy_target(&name);
                selections_dirty = true;
            }
        }

        if selections_dirty {
            let _ =
                mihomo::save_node_selection_preferences_in(&self.store_dir, &self.node_selections);
        }

        self.catalog = Some(catalog);
        self.sync_workspace_selections();
        self.bump_revision();
    }

    /// Updates observed live connections and records them into the traffic collector.
    pub fn update_live_connections(
        &mut self,
        connections: Vec<Connection>,
        upload_total: u64,
        download_total: u64,
    ) {
        let state = ConnectionsState {
            upload_total,
            download_total,
            connections: connections.clone(),
        };
        self.collector.ingest_mihomo(&state);
        self.connections = connections;
        self.upload_total_bytes = upload_total;
        self.download_total_bytes = download_total;
        self.bump_revision();
    }

    /// Appends one parsed kernel diagnostic log entry.
    pub fn push_kernel_log(&mut self, entry: KernelLogEntry) {
        const MAX_LOGS: usize = 2_000;
        if self.kernel_logs.len() >= MAX_LOGS {
            let _ = self.kernel_logs.pop_front();
        }
        self.kernel_logs.push_back(entry);
    }

    /// Returns a cached `Arc` to the redacted [`ServiceWorkspaceSnapshot`] for the current
    /// revision, avoiding repeated YAML/JSON/QX disk parsing and `Vec` cloning across UI frames.
    #[must_use]
    pub fn snapshot_arc(&self) -> Arc<ServiceWorkspaceSnapshot> {
        let key = self.snapshot_cache_key();
        {
            let guard = self
                .snapshot_cache
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some((cached_key, snap)) = guard.as_ref()
                && *cached_key == key
            {
                return Arc::clone(snap);
            }
        }
        let built = Arc::new(self.build_uncached_snapshot());
        let mut guard = self
            .snapshot_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *guard = Some((key, Arc::clone(&built)));
        built
    }

    fn snapshot_cache_key(&self) -> SnapshotCacheKey {
        let providers_mtime = std::fs::metadata(
            crate::brand::data_subdir_for_config(&self.store_dir, "mihomo").join("proxy_providers"),
        )
        .and_then(|m| m.modified())
        .ok();
        let benchmarks_mtime = std::fs::metadata(
            crate::brand::data_subdir_for_config(&self.store_dir, "cache").join("benchmarks.state"),
        )
        .and_then(|m| m.modified())
        .ok();
        let qx_mtime = std::fs::metadata(crate::brand::data_subdir_for_config(
            &self.store_dir,
            "qx-rule-cache",
        ))
        .and_then(|m| m.modified())
        .ok();
        (self.revision, providers_mtime, benchmarks_mtime, qx_mtime)
    }

    /// Builds a complete redacted [`ServiceWorkspaceSnapshot`] for native UI rendering.
    #[must_use]
    pub fn snapshot(&self) -> ServiceWorkspaceSnapshot {
        (*self.snapshot_arc()).clone()
    }

    fn build_uncached_snapshot(&self) -> ServiceWorkspaceSnapshot {
        let (node_sources, offline_pool) = self.node_sources_and_pool();
        ServiceWorkspaceSnapshot {
            revision: self.revision,
            language: self.language.persistence_key().to_owned(),
            startup: StartupPreferencesData {
                launch_at_login: crate::autostart::load_preference(Some(&self.store_dir)),
                auto_connect: crate::auto_connect::load_preference(Some(&self.store_dir)),
                autostart_supported: crate::autostart::supported(),
            },
            status: self.status_data(),
            policies: self.policies_data_with_pool(&offline_pool),
            rules: self.rules_data(),
            config: self.config_summary_data(),
            node_sources,
            managed_policies: self.managed_policies_summary(),
            subscription_dns: self.subscription_dns_summary(),
            collapsed_groups: self.collapsed_groups.clone(),
        }
    }

    /// Handles a standard [`ControlRequest`] against the live in-memory workspace state.
    #[must_use]
    pub fn handle_control_request(&mut self, request: ControlRequest) -> ControlResponse {
        if matches!(
            request,
            ControlRequest::Status
                | ControlRequest::Policies
                | ControlRequest::Connections(_)
                | ControlRequest::Rules
                | ControlRequest::Explain(_)
                | ControlRequest::AuditRoutes(_)
                | ControlRequest::ConfigSummary
        ) {
            let _ = self.reload_store_if_changed_on_disk();
        }
        if self.live_client.is_some()
            && matches!(
                request,
                ControlRequest::Status
                    | ControlRequest::Policies
                    | ControlRequest::Connections(_)
                    | ControlRequest::Explain(_)
                    | ControlRequest::AuditRoutes(_)
            )
        {
            let _ = self.handle_sync_live_runtime(None);
        }
        match request {
            ControlRequest::Status => {
                ControlResponse::ok(ResponseSource::LiveDaemon, &self.status_data())
            }
            ControlRequest::Policies => {
                let (_, pool) = self.node_sources_and_pool();
                ControlResponse::ok(
                    ResponseSource::LiveDaemon,
                    &self.policies_data_with_pool(&pool),
                )
            }
            ControlRequest::Connections(filter) => self.handle_connections(&filter),
            ControlRequest::Logs(filter) => self.handle_logs(&filter),
            ControlRequest::DnsQuery(params) => self.handle_dns_query(&params),
            ControlRequest::AuditRoutes(params) => ControlResponse::ok(
                ResponseSource::LiveDaemon,
                &audit_routes(&self.connections, &self.kernel_logs, &params),
            ),
            ControlRequest::Traffic(params) => {
                match build_traffic_data(&self.collector, &params, true) {
                    Ok(data) => ControlResponse::ok(ResponseSource::LiveDaemon, &data),
                    Err((code, message)) => {
                        ControlResponse::err(ResponseSource::LiveDaemon, code, message)
                    }
                }
            }
            ControlRequest::Rules => {
                ControlResponse::ok(ResponseSource::LiveDaemon, &self.rules_data())
            }
            ControlRequest::Explain(params) => self.handle_explain(&params),
            ControlRequest::SelectPolicy(params) => self.handle_select_policy(&params),
            ControlRequest::SetRoutingMode(params) => self.handle_set_routing_mode(&params),
            ControlRequest::ConfigSummary => {
                ControlResponse::ok(ResponseSource::LiveDaemon, &self.config_summary_data())
            }
            ControlRequest::ValidateConfig(params) => validate_config(&params.content),
            ControlRequest::Reload => match self.validate_and_reload_store() {
                Ok(data) => ControlResponse::ok(ResponseSource::LiveDaemon, &data),
                Err((code, message)) => {
                    ControlResponse::err(ResponseSource::LiveDaemon, code, message)
                }
            },
        }
    }

    /// Dispatches a typed [`ServiceCommand`] and returns a JSON-ready [`ControlResponse`].
    #[must_use]
    pub fn dispatch_command(&mut self, command: ServiceCommand) -> ControlResponse {
        match command {
            ServiceCommand::GetSnapshot => {
                ControlResponse::ok(ResponseSource::LiveDaemon, &self.snapshot())
            }
            ServiceCommand::Control(request) => self.handle_control_request(request),
            ServiceCommand::SetLanguage { preference } => self.handle_set_language(&preference),
            ServiceCommand::ExportPortableConfig => self.handle_export_portable_config(),
            ServiceCommand::ImportPortableConfig { content } => {
                self.handle_import_portable_config(&content)
            }
            ServiceCommand::ToggleRuleBlock { block_id, enabled } => {
                self.handle_toggle_rule_block(&block_id, enabled)
            }
            ServiceCommand::ReorderRulePipeline { order } => self.handle_reorder_pipeline(order),
            ServiceCommand::ReorderPolicyGroups { order } => {
                self.handle_reorder_policy_groups(&order)
            }
            ServiceCommand::UpsertManualRule {
                index,
                conditions,
                target,
                enabled,
            } => self.handle_upsert_manual_rule(index, conditions, &target, enabled),
            ServiceCommand::RemoveManualRule { index } => self.handle_remove_manual_rule(index),
            ServiceCommand::SetTailscale {
                enabled,
                auth_key,
                hostname,
                control_url,
                exit_node,
                subnet_cidrs,
            } => self.handle_set_tailscale(
                enabled,
                auth_key,
                hostname,
                control_url,
                exit_node,
                subnet_cidrs,
            ),
            ServiceCommand::SetProxyDns { urls } => self.handle_set_proxy_dns(urls),
            other => self.dispatch_extended_command(other),
        }
    }

    fn dispatch_extended_command(&mut self, command: ServiceCommand) -> ControlResponse {
        match command {
            ServiceCommand::UpsertSubscription {
                id,
                name,
                url,
                enabled,
                proxy_dns_mode,
                proxy_dns_urls,
            } => self.handle_upsert_subscription(
                id.as_deref(),
                &name,
                &url,
                enabled,
                proxy_dns_mode.as_deref(),
                &proxy_dns_urls,
            ),
            ServiceCommand::RemoveSubscription { id } => self.handle_remove_subscription(&id),
            ServiceCommand::UpsertSingleNode {
                id,
                name,
                link,
                enabled,
            } => self.handle_upsert_single_node(id.as_deref(), &name, &link, enabled),
            ServiceCommand::RemoveSingleNode { id } => self.handle_remove_single_node(&id),
            ServiceCommand::UpsertPolicyGroup {
                id,
                name,
                strategy,
                icon,
                test_interval_secs,
                switch_tolerance_ms,
                matcher_kind,
                name_filter,
                members,
            } => self.handle_upsert_policy_group(&PolicyGroupUpsertArgs {
                id: id.as_deref(),
                name: &name,
                strategy: &strategy,
                icon: icon.as_deref(),
                test_interval_secs,
                switch_tolerance_ms,
                matcher_kind: &matcher_kind,
                name_filter: name_filter.as_deref(),
                members,
            }),
            ServiceCommand::RemovePolicyGroup { id } => self.handle_remove_policy_group(&id),
            ServiceCommand::UpsertRemoteRuleSource {
                id,
                name,
                url,
                target_policy,
                enabled,
                content,
            } => self.handle_upsert_remote_rule_source(
                id.as_deref(),
                &name,
                &url,
                &target_policy,
                enabled,
                content.as_deref(),
            ),
            ServiceCommand::RemoveRemoteRuleSource { id } => {
                self.handle_remove_remote_rule_source(&id)
            }
            ServiceCommand::RefreshRemoteRuleSources => self.handle_refresh_remote_rule_sources(),
            ServiceCommand::UpsertLocalRuleGroup {
                id,
                name,
                target_policy,
                enabled,
                rules,
            } => self.handle_upsert_local_rule_group(
                id.as_deref(),
                &name,
                &target_policy,
                enabled,
                rules,
            ),
            ServiceCommand::RemoveLocalRuleGroup { id } => self.handle_remove_local_rule_group(&id),
            ServiceCommand::SetFallbackPolicy { target } => {
                self.handle_set_fallback_policy(&target)
            }
            other => self.dispatch_runtime_and_toggle_command(other),
        }
    }

    fn dispatch_runtime_and_toggle_command(&mut self, command: ServiceCommand) -> ControlResponse {
        match command {
            ServiceCommand::AttachLiveController {
                endpoint,
                secret,
                proxy_mode,
            } => self.handle_attach_live_controller(
                &endpoint,
                secret.as_deref(),
                proxy_mode.as_deref(),
            ),
            ServiceCommand::DetachLiveController => self.handle_detach_live_controller(),
            ServiceCommand::SyncLiveRuntime { core_log_path } => {
                self.handle_sync_live_runtime(core_log_path.as_deref())
            }
            ServiceCommand::RecordBenchmarkResults {
                latencies,
                exit_ips,
                measured_at_unix_secs,
            } => self.handle_record_benchmark_results(latencies, exit_ips, measured_at_unix_secs),
            ServiceCommand::SelectGlobalNode {
                source_id,
                node_name,
            } => self.handle_select_global_node(&source_id, &node_name),
            ServiceCommand::SetGroupCollapsed {
                group_id,
                collapsed,
            } => self.handle_set_group_collapsed(&group_id, collapsed),
            ServiceCommand::RefreshSubscription { id } => self.handle_refresh_subscription(&id),
            ServiceCommand::SetStartupPreferences {
                launch_at_login,
                auto_connect,
            } => self.handle_set_startup_preferences(launch_at_login, auto_connect),
            ServiceCommand::ToggleSubscription { id, enabled } => {
                self.handle_toggle_subscription(&id, enabled)
            }
            ServiceCommand::ToggleSingleNode { id, enabled } => {
                self.handle_toggle_single_node(&id, enabled)
            }
            ServiceCommand::ToggleManualRule { index, enabled } => {
                self.handle_toggle_manual_rule(index, enabled)
            }
            ServiceCommand::RetargetRuleBlock {
                block_id,
                target_policy,
            } => self.handle_retarget_rule_block(&block_id, &target_policy),
            ServiceCommand::EditPolicyGroupMember {
                policy_id,
                action,
                source_id,
                node_name,
            } => self.handle_edit_policy_group_member(&policy_id, &action, &source_id, &node_name),
            ServiceCommand::RetargetManualRule {
                index,
                target_policy,
            } => self.handle_retarget_manual_rule(index, &target_policy),
            ServiceCommand::RenderAndroidConfig {
                data_dir,
                tun_fd,
                system_dns,
            } => self.handle_render_android_config(&data_dir, tun_fd, &system_dns),
            _ => unreachable!("core commands handled in dispatch_command"),
        }
    }

    /// Dispatches a raw JSON-encoded [`ServiceCommand`] and returns a JSON-encoded
    /// [`ControlResponse`] suitable for FFI bridges (Swift / Kotlin).
    #[must_use]
    pub fn dispatch_json(&mut self, raw_json: &str) -> String {
        let response = match serde_json::from_str::<ServiceCommand>(raw_json) {
            Ok(command) => self.dispatch_command(command),
            Err(error) => ControlResponse::err(
                ResponseSource::LiveDaemon,
                "invalid_command",
                error.to_string(),
            ),
        };
        serde_json::to_string(&response).unwrap_or_else(|_| {
            "{\"ok\":false,\"source\":\"live_daemon\",\"error\":{\"code\":\"encode_failed\",\"message\":\"failed to encode service response\"}}".to_owned()
        })
    }

    fn bump_revision(&mut self) {
        self.revision = self.revision.saturating_add(1);
        self.config_signature = read_config_signature(&self.store_dir);
        *self
            .snapshot_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        let rev = self.revision;
        self.subscribers
            .retain(|subscriber| subscriber.try_send(rev).is_ok() || !subscriber.is_closed());
    }

    fn sync_workspace_selections(&mut self) {
        if let Some(catalog) = self.catalog.as_ref() {
            for group in catalog.iter() {
                if let Some(target_name) = group.target.as_deref() {
                    let proxy_id = group
                        .nodes
                        .iter()
                        .find(|node| node.name == target_name)
                        .map_or_else(|| ProxyId::new(target_name), |node| node.id.clone());
                    self.workspace.set_selection_for(group.id.clone(), proxy_id);
                }
            }
        }
    }

    fn status_data(&self) -> StatusData {
        let proxy_mode = match self.proxy_mode {
            ProxyMode::Off => "off",
            ProxyMode::System => "system",
            ProxyMode::Tun => "tun",
        };
        let policy_group_count = self.catalog.as_ref().map_or(self.policy_groups.len(), |c| {
            c.iter()
                .filter(|group| {
                    group.name != manis_profile::MANIS_GLOBAL_GROUP_NAME
                        && group.name != manis_profile::MANIS_EXIT_IP_PROBE_GROUP_NAME
                })
                .count()
        });
        let custom_doh_enabled_count = self.proxy_dns.iter().filter(|entry| entry.enabled).count();

        StatusData {
            app_version: crate::app_update::current_version().to_owned(),
            core_version: crate::core_update::probe_installed_core_version(),
            controller_state: if self.live_client.is_some() || self.catalog.is_some() {
                "connected".to_owned()
            } else {
                "offline".to_owned()
            },
            proxy_mode: proxy_mode.to_owned(),
            routing_mode: self.routing_mode.wire_value().to_owned(),
            active_connections: self.connections.len(),
            upload_total_bytes: self.upload_total_bytes,
            download_total_bytes: self.download_total_bytes,
            ui_memory_bytes: None,
            kernel_memory_bytes: None,
            policy_group_count,
            custom_doh_enabled_count,
            custom_doh_total_count: self.proxy_dns.len(),
        }
    }

    fn policies_data_with_pool(&self, pool: &OfflineNodePool) -> PoliciesData {
        let now = current_unix_secs();
        let global_target = self
            .catalog
            .as_ref()
            .and_then(|catalog| {
                catalog
                    .iter()
                    .find(|group| group.name == manis_profile::MANIS_GLOBAL_GROUP_NAME)
                    .and_then(|group| group.target.clone())
            })
            .or_else(|| {
                self.node_selections
                    .global()
                    .map(|identity| identity.node_name.clone())
            });
        let mut groups = if let Some(catalog) = self.catalog.as_ref() {
            self.build_live_policy_groups(catalog, pool, now)
        } else {
            self.resolve_offline_policy_groups(pool)
        };
        enrich_policy_groups_multihop(
            &mut groups,
            global_target.as_deref(),
            &self.benchmark_cache,
            now,
        );

        PoliciesData {
            routing_mode: self.routing_mode.wire_value().to_owned(),
            global_target: self
                .node_selections
                .global()
                .map(|identity| identity.node_name.clone())
                .or(global_target),
            groups,
        }
    }

    fn build_live_policy_groups(
        &self,
        catalog: &PolicyCatalog,
        pool: &OfflineNodePool,
        now: u64,
    ) -> Vec<PolicyGroupData> {
        let mut live_groups: Vec<PolicyGroupData> = catalog
            .iter()
            .filter(|group| {
                group.name != manis_profile::MANIS_GLOBAL_GROUP_NAME
                    && group.name != manis_profile::MANIS_EXIT_IP_PROBE_GROUP_NAME
            })
            .map(|group| {
                let selected_node = group
                    .target
                    .as_deref()
                    .and_then(|target| group.nodes.iter().find(|node| node.name == target))
                    .or_else(|| {
                        self.workspace
                            .selection_for(&group.id)
                            .and_then(|id| group.nodes.iter().find(|node| &node.id == id))
                    });
                let strategy = match group.kind {
                    PolicyGroupKind::Selector => "manual",
                    PolicyGroupKind::UrlTest => "latency",
                    PolicyGroupKind::Fallback => "fallback",
                    PolicyGroupKind::LoadBalance => "load_balance",
                    PolicyGroupKind::Direct => "direct",
                };
                let candidates: Vec<PolicyCandidateData> = group
                    .nodes
                    .iter()
                    .map(|node| {
                        let is_group = node.kind == PolicyCandidateKind::PolicyGroup;
                        let is_builtin = matches!(node.name.as_str(), "DIRECT" | "REJECT");
                        let (cached_ms, measured_at) = if is_group || is_builtin {
                            (None, None)
                        } else {
                            self.benchmark_cache.latency_of(&node.name)
                        };
                        let latency_ms = if is_group || is_builtin {
                            None
                        } else {
                            cached_ms.or_else(|| node.latency_ms.map(u64::from))
                        };
                        let exit_ip = if is_group || is_builtin {
                            None
                        } else {
                            self.benchmark_cache.fresh_exit_ip(&node.name, now)
                        };
                        let protocol = if is_group || is_builtin {
                            None
                        } else {
                            pool.node_protocols.get(&node.name).cloned()
                        };
                        PolicyCandidateData {
                            name: node.name.clone(),
                            kind: if is_builtin {
                                "builtin".to_owned()
                            } else if is_group {
                                "policy_group".to_owned()
                            } else {
                                "node".to_owned()
                            },
                            latency_ms,
                            latency_measured_at_unix_secs: measured_at,
                            exit_ip,
                            protocol,
                            alive: node.alive,
                        }
                    })
                    .collect();
                let current_name = selected_node
                    .map(|node| node.name.clone())
                    .or_else(|| group.target.clone());
                let current_cand = current_name
                    .as_deref()
                    .and_then(|target| candidates.iter().find(|c| c.name == target));
                PolicyGroupData {
                    name: group.name.clone(),
                    strategy: strategy.to_owned(),
                    allows_manual_selection: group.kind.allows_manual_selection(),
                    current: current_name,
                    saved_target: self
                        .node_selections
                        .policy_target(&group.name)
                        .map(str::to_owned),
                    latency_ms: current_cand
                        .and_then(|c| c.latency_ms)
                        .or_else(|| selected_node.and_then(|n| n.latency_ms.map(u64::from))),
                    latency_measured_at_unix_secs: current_cand
                        .and_then(|c| c.latency_measured_at_unix_secs),
                    exit_ip: current_cand.and_then(|c| c.exit_ip.clone()),
                    candidates,
                }
            })
            .collect();
        live_groups.sort_by_key(|group| {
            self.policy_groups
                .iter()
                .position(|managed| managed.name == group.name)
                .unwrap_or(usize::MAX)
        });
        live_groups
    }

    fn resolve_offline_policy_groups(&self, pool: &OfflineNodePool) -> Vec<PolicyGroupData> {
        self.policy_groups
            .iter()
            .map(|group| {
                let candidates =
                    offline_policy_candidates_from_pool(&group.matcher, &self.policy_groups, pool);
                let saved = self
                    .node_selections
                    .policy_target(&group.name)
                    .map(str::to_owned);
                let selected = saved
                    .as_deref()
                    .and_then(|target| candidates.iter().find(|c| c.name == target))
                    .or_else(|| {
                        if group.strategy == manis_core::ManagedPolicyStrategy::LowestLatency {
                            candidates
                                .iter()
                                .filter(|c| c.latency_ms.is_some())
                                .min_by_key(|c| c.latency_ms)
                                .or_else(|| candidates.first())
                        } else {
                            candidates.first()
                        }
                    });
                let current = selected.map(|c| c.name.clone()).or_else(|| saved.clone());
                let latency_ms = selected.and_then(|c| c.latency_ms);
                let latency_measured_at_unix_secs =
                    selected.and_then(|c| c.latency_measured_at_unix_secs);
                let exit_ip = selected.and_then(|c| c.exit_ip.clone());
                PolicyGroupData {
                    name: group.name.clone(),
                    strategy: strategy_wire_name(group.strategy).to_owned(),
                    allows_manual_selection: group.strategy
                        == manis_core::ManagedPolicyStrategy::Manual,
                    current,
                    saved_target: saved,
                    latency_ms,
                    latency_measured_at_unix_secs,
                    exit_ip,
                    candidates,
                }
            })
            .collect()
    }

    fn managed_policies_summary(&self) -> Vec<ManagedPolicySummaryData> {
        self.policy_groups
            .iter()
            .map(|group| {
                let (matcher_kind, name_filter, members) = match &group.matcher {
                    PolicyCandidateMatcher::All => ("all".to_owned(), None, Vec::new()),
                    PolicyCandidateMatcher::NameContains(filter) => {
                        ("name_contains".to_owned(), Some(filter.clone()), Vec::new())
                    }
                    PolicyCandidateMatcher::Explicit(items) => (
                        "explicit".to_owned(),
                        None,
                        items
                            .iter()
                            .map(|item| {
                                let node_name = item
                                    .source_id
                                    .strip_prefix("policy:")
                                    .and_then(|target_id| {
                                        self.policy_groups
                                            .iter()
                                            .find(|candidate| candidate.id == target_id)
                                            .map(|candidate| candidate.name.clone())
                                    })
                                    .unwrap_or_else(|| item.node_name.clone());
                                PolicyMemberInput {
                                    source_id: item.source_id.clone(),
                                    node_name,
                                }
                            })
                            .collect(),
                    ),
                };
                let icon = match group.icon {
                    ManagedPolicyIcon::None => "none",
                    ManagedPolicyIcon::Bolt => "bolt",
                    ManagedPolicyIcon::Globe => "globe",
                    ManagedPolicyIcon::Shield => "shield",
                    ManagedPolicyIcon::Compass => "compass",
                }
                .to_owned();
                ManagedPolicySummaryData {
                    id: group.id.clone(),
                    name: group.name.clone(),
                    strategy: strategy_wire_name(group.strategy).to_owned(),
                    icon,
                    test_interval_secs: group.test_interval_secs,
                    switch_tolerance_ms: group.switch_tolerance_ms,
                    matcher_kind,
                    name_filter,
                    members,
                }
            })
            .collect()
    }

    fn node_sources_and_pool(&self) -> (Vec<NodeSourceGroupData>, OfflineNodePool) {
        let live_global_target = self.catalog.as_ref().and_then(|catalog| {
            catalog
                .iter()
                .find(|group| group.name == manis_profile::MANIS_GLOBAL_GROUP_NAME)
                .and_then(|group| group.target.as_deref())
        });
        let in_memory_benchmarks = (!self.benchmark_cache.latencies.is_empty()
            || !self.benchmark_cache.exit_ips.is_empty())
        .then_some(&self.benchmark_cache);
        build_node_sources_and_pool(&NodeSourceBuildContext {
            store_dir: &self.store_dir,
            subscriptions: &self.subscriptions,
            single_nodes: &self.single_nodes,
            live_providers: &self.live_providers,
            preview_providers: &self.preview_providers,
            collapsed_groups: &self.collapsed_groups,
            node_selections: &self.node_selections,
            live_global_target,
            cached_benchmarks: in_memory_benchmarks,
        })
    }

    fn rules_data(&self) -> crate::control_api::RulesData {
        build_rules_data(
            self.routing_mode,
            &self.rule_group_order,
            &self.manual_rules,
            &self.local_rule_groups,
            &self.rule_sources,
        )
    }

    fn config_summary_data(&self) -> crate::control_api::protocol::ConfigSummaryData {
        let subscriptions = self
            .subscriptions
            .iter()
            .map(|sub| RedactedSubscriptionData {
                id: sub.id.clone(),
                name: sub.name.clone(),
                enabled: sub.enabled,
                url_host: sub.source.expose_to(redact_url_host),
                proxy_dns_count: sub.proxy_server_nameservers.len(),
                custom_proxy_dns: sub.custom_proxy_dns,
                proxy_dns_hosts: redact_proxy_dns_hosts(&sub.proxy_server_nameservers),
            })
            .collect();
        build_config_summary(ConfigSummaryInput {
            routing_mode: self.routing_mode,
            subscriptions,
            single_nodes: &self.single_nodes,
            custom_doh: &self.proxy_dns,
            tailscale: &self.tailscale,
            policy_groups: &self.policy_groups,
            manual_rule_count: self.manual_rules.len(),
            local_rule_group_count: self.local_rule_groups.len(),
            remote_rule_source_count: self.rule_sources.len(),
        })
    }

    fn handle_connections(&self, filter: &ConnectionsFilter) -> ControlResponse {
        let data = filter_connections(&self.connections, filter);
        ControlResponse::ok(ResponseSource::LiveDaemon, &data)
    }

    fn handle_logs(&self, filter: &LogsFilter) -> ControlResponse {
        let ui_logs = recent_ui_logs();
        ControlResponse::ok(
            ResponseSource::LiveDaemon,
            &filter_logs(&self.kernel_logs, &ui_logs, filter),
        )
    }

    fn handle_explain(&self, params: &ExplainParams) -> ControlResponse {
        let mut policy_exits = BTreeMap::new();
        for group in &self.policy_groups {
            if let Some(target) = self.node_selections.policy_target(&group.name) {
                policy_exits.insert(group.name.clone(), target.to_owned());
            }
        }
        if let Some(catalog) = self.catalog.as_ref() {
            for group in catalog.iter() {
                if let Some(target) = group.target.as_deref() {
                    policy_exits.insert(group.name.clone(), target.to_owned());
                }
            }
        }
        let global_target = self
            .node_selections
            .global()
            .map(|identity| identity.node_name.as_str());
        let live_connections = self.connections.iter().map(connection_to_data).collect();
        let recent_logs = filter_logs(
            &self.kernel_logs,
            &recent_ui_logs(),
            &LogsFilter {
                host: Some(params.target.clone()),
                process: params.process.clone(),
                limit: Some(10),
                ..LogsFilter::default()
            },
        )
        .entries;

        let resolved_ips = self
            .live_client
            .as_ref()
            .and_then(|client| client.query_dns(&params.target, "A").ok())
            .map(|resp| resp.ip_answers())
            .unwrap_or_default();

        let has_regular_manual_rules = self.manual_rules.iter().any(|rule| !rule.is_final());
        let normalized_order = mihomo::normalized_routing_rule_group_order(
            &self.rule_group_order,
            has_regular_manual_rules,
            &self.rule_sources,
            &self.local_rule_groups,
        );

        let data = explain_route(
            params,
            &ExplainContext {
                routing_mode: self.routing_mode,
                global_target,
                tailscale: Some(&self.tailscale),
                group_order: &normalized_order,
                manual_rules: &self.manual_rules,
                local_groups: &self.local_rule_groups,
                remote_sources: &self.rule_sources,
                policy_exits: &policy_exits,
                resolved_ips,
                live_connections,
                recent_logs,
            },
        );
        ControlResponse::ok(ResponseSource::LiveDaemon, &data)
    }

    fn handle_dns_query(&self, params: &DnsQueryParams) -> ControlResponse {
        let Some(client) = self.live_client.as_ref() else {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "kernel_not_connected",
                "live DNS query requires an active Mihomo runtime controller",
            );
        };
        let record_type = params
            .record_type
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("A");
        match client.query_dns(&params.host, record_type) {
            Ok(response) => ControlResponse::ok(
                ResponseSource::LiveDaemon,
                &build_dns_query_data(&params.host, record_type, &response),
            ),
            Err(error) => ControlResponse::err(
                ResponseSource::LiveDaemon,
                "dns_query_failed",
                error.to_string(),
            ),
        }
    }

    fn handle_select_policy(&mut self, params: &SelectPolicyParams) -> ControlResponse {
        let group_name = params.group.trim();
        let node_name = params.node.trim();
        if group_name.is_empty() || node_name.is_empty() {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "invalid_argument",
                "policy group and node names must not be empty",
            );
        }

        let exists_in_managed = self.policy_groups.iter().any(|g| g.name == group_name);
        let exists_in_catalog = self
            .catalog
            .as_ref()
            .is_some_and(|c| c.iter().any(|g| g.name == group_name));
        if !exists_in_managed && !exists_in_catalog {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "policy_not_found",
                format!("policy group `{group_name}` was not found"),
            );
        }

        if let Err(error) = self
            .node_selections
            .set_policy_target(group_name, node_name)
        {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "invalid_selection",
                error.to_string(),
            );
        }
        if let Err(error) =
            mihomo::save_node_selection_preferences_in(&self.store_dir, &self.node_selections)
        {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }

        let mut applied_live = false;
        if let Some(client) = self.live_client.as_ref()
            && client
                .select_policy_group_node(group_name, node_name)
                .is_ok()
        {
            applied_live = true;
        }
        if let Some(catalog) = self.catalog.as_mut()
            && catalog.apply_selector_target(group_name, node_name)
        {
            self.sync_workspace_selections();
            applied_live = true;
        }

        self.bump_revision();
        ControlResponse::ok(
            ResponseSource::LiveDaemon,
            &SelectPolicyData {
                group: group_name.to_owned(),
                node: node_name.to_owned(),
                persisted: true,
                applied_live,
            },
        )
    }

    fn handle_set_routing_mode(&mut self, params: &SetRoutingModeParams) -> ControlResponse {
        let Some(mode) = parse_routing_mode(&params.mode) else {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "invalid_routing_mode",
                format!(
                    "unsupported routing mode `{}` (expected rule, global, or direct)",
                    params.mode
                ),
            );
        };
        if let Err(error) = mihomo::save_routing_mode_in(&self.store_dir, mode) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.routing_mode = mode;
        let applied_live = self
            .live_client
            .as_ref()
            .map_or(self.catalog.is_some(), |client| {
                client.set_routing_mode(mode).is_ok()
            });
        self.bump_revision();
        ControlResponse::ok(
            ResponseSource::LiveDaemon,
            &SetRoutingModeData {
                mode: mode.wire_value().to_owned(),
                persisted: true,
                applied_live,
            },
        )
    }

    fn handle_set_language(&mut self, preference: &str) -> ControlResponse {
        let parsed = match preference.trim().to_ascii_lowercase().as_str() {
            "system" => LanguagePreference::FollowSystem,
            "en" | "english" => LanguagePreference::English,
            "zh" | "zh-cn" | "chinese" => LanguagePreference::SimplifiedChinese,
            _ => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_language",
                    format!("unsupported language preference `{preference}`"),
                );
            }
        };
        if let Err(error) = save_language_preference_in(&self.store_dir, parsed) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.language = parsed;
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.snapshot())
    }

    fn handle_export_portable_config(&self) -> ControlResponse {
        match config_backup::read_configuration_for_editing(&self.store_dir) {
            Ok(content) => ControlResponse::ok(
                ResponseSource::LiveDaemon,
                &PortableConfigExportData {
                    format: config_jsonc::CONFIG_FORMAT.to_owned(),
                    content,
                },
            ),
            Err(error) => ControlResponse::err(
                ResponseSource::LiveDaemon,
                "export_failed",
                error.to_string(),
            ),
        }
    }

    fn handle_import_portable_config(&mut self, content: &str) -> ControlResponse {
        let prepared = match config_backup::prepare_import(content) {
            Ok(prepared) => prepared,
            Err(error) => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_configuration",
                    error.to_string(),
                );
            }
        };
        if let Err(error) = config_backup::restore(&self.store_dir, &prepared) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "import_failed",
                error.to_string(),
            );
        }
        if let Err(error) = self.reload_from_disk() {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "reload_failed",
                error.to_string(),
            );
        }
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.snapshot())
    }

    fn handle_toggle_rule_block(&mut self, block_id: &str, enabled: bool) -> ControlResponse {
        if let Some(group) = self
            .local_rule_groups
            .iter_mut()
            .find(|group| group.id == block_id)
        {
            group.enabled = enabled;
            if let Err(error) =
                mihomo::save_local_routing_rule_groups_in(&self.store_dir, &self.local_rule_groups)
            {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "persistence_failed",
                    error.to_string(),
                );
            }
            self.bump_revision();
            return ControlResponse::ok(ResponseSource::LiveDaemon, &self.rules_data());
        }

        if let Some(source) = self.rule_sources.iter_mut().find(|src| src.id == block_id) {
            source.enabled = enabled;
            if let Err(error) =
                mihomo::update_qx_rule_source_enabled_in(&self.store_dir, &source.id, enabled)
            {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "persistence_failed",
                    error.to_string(),
                );
            }
            self.bump_revision();
            return ControlResponse::ok(ResponseSource::LiveDaemon, &self.rules_data());
        }

        ControlResponse::err(
            ResponseSource::LiveDaemon,
            "rule_block_not_found",
            format!("rule block `{block_id}` was not found"),
        )
    }

    fn handle_reorder_pipeline(&mut self, order: Vec<String>) -> ControlResponse {
        if let Err(error) = mihomo::save_routing_rule_group_order_in(&self.store_dir, &order) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.rule_group_order = order;
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.rules_data())
    }

    fn handle_reorder_policy_groups(&mut self, order: &[String]) -> ControlResponse {
        if let Err(error) = mihomo::reorder_managed_policies_in(&self.store_dir, order) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.reload_and_snapshot()
    }

    fn handle_upsert_manual_rule(
        &mut self,
        index: Option<usize>,
        conditions: Vec<ManualRuleConditionInput>,
        target: &str,
        enabled: bool,
    ) -> ControlResponse {
        let mut parsed_conditions = Vec::with_capacity(conditions.len());
        for condition in conditions {
            let Some(kind) = ManualRuleKind::from_storage_key(condition.kind.trim()) else {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_rule_kind",
                    format!("unsupported manual rule kind `{}`", condition.kind),
                );
            };
            parsed_conditions.push((kind, condition.parameter));
        }
        let mut rule = match ManualRule::parse_conditions(parsed_conditions, target) {
            Ok(rule) => rule,
            Err(error) => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_manual_rule",
                    error.to_string(),
                );
            }
        };
        rule.set_enabled(enabled);

        let mut updated = self.manual_rules.clone();
        match index {
            Some(idx) if idx < updated.len() => {
                updated[idx] = rule;
            }
            Some(idx) => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "index_out_of_bounds",
                    format!("manual rule index {idx} is out of bounds"),
                );
            }
            None => {
                if rule.is_final() {
                    if let Some(pos) = updated.iter().position(ManualRule::is_final) {
                        updated[pos] = rule;
                    } else {
                        updated.push(rule);
                    }
                } else {
                    updated.insert(0, rule);
                }
            }
        }

        if let Err(error) = save_manual_rules_in(&self.store_dir, &updated) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.manual_rules = updated;
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.rules_data())
    }

    fn handle_remove_manual_rule(&mut self, index: usize) -> ControlResponse {
        if index >= self.manual_rules.len() {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "index_out_of_bounds",
                format!("manual rule index {index} is out of bounds"),
            );
        }
        let mut updated = self.manual_rules.clone();
        updated.remove(index);
        if let Err(error) = save_manual_rules_in(&self.store_dir, &updated) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.manual_rules = updated;
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.rules_data())
    }

    fn handle_set_tailscale(
        &mut self,
        enabled: bool,
        auth_key: Option<String>,
        hostname: Option<String>,
        control_url: Option<String>,
        exit_node: Option<String>,
        subnet_cidrs: Vec<String>,
    ) -> ControlResponse {
        let resolved_auth_key = match auth_key {
            None => self.tailscale.auth_key.clone(),
            Some(raw) if raw.trim().is_empty() => None,
            Some(raw) => match SecretAuthKey::parse(&raw) {
                Ok(parsed) => Some(parsed),
                Err(error) => {
                    return ControlResponse::err(
                        ResponseSource::LiveDaemon,
                        "invalid_tailscale_config",
                        error.to_string(),
                    );
                }
            },
        };
        let candidate = StoredTailscaleConfig {
            enabled,
            auth_key: resolved_auth_key,
            hostname,
            control_url,
            subnet_cidrs,
            exit_node,
        };
        let normalized = match candidate.normalized() {
            Ok(config) => config,
            Err(error) => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_tailscale_config",
                    error.to_string(),
                );
            }
        };
        if let Err(error) = mihomo::save_tailscale_config_in(&self.store_dir, &normalized) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.tailscale = normalized;
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.config_summary_data())
    }

    fn handle_set_proxy_dns(&mut self, urls: Vec<String>) -> ControlResponse {
        let mut entries = Vec::with_capacity(urls.len());
        for raw in urls {
            let server = match ProxyDnsServer::parse_https(&raw) {
                Ok(server) => server,
                Err(error) => {
                    return ControlResponse::err(
                        ResponseSource::LiveDaemon,
                        "invalid_proxy_dns",
                        error.to_string(),
                    );
                }
            };
            entries.push(StoredProxyDnsEntry {
                server,
                enabled: true,
            });
        }
        if let Err(error) = mihomo::save_custom_proxy_dns_entries_in(&self.store_dir, &entries) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.proxy_dns = entries;
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.config_summary_data())
    }

    fn subscription_dns_summary(&self) -> Vec<SubscriptionDnsInfoData> {
        self.subscriptions
            .iter()
            .map(|sub| SubscriptionDnsInfoData {
                id: sub.id.clone(),
                custom: sub.custom_proxy_dns,
                urls: sub
                    .proxy_server_nameservers
                    .iter()
                    .map(|server| server.as_str().to_owned())
                    .collect(),
            })
            .collect()
    }

    fn handle_upsert_subscription(
        &mut self,
        id: Option<&str>,
        name: &str,
        url: &str,
        enabled: bool,
        proxy_dns_mode: Option<&str>,
        proxy_dns_urls: &[String],
    ) -> ControlResponse {
        let dns_update = match parse_subscription_proxy_dns_update(proxy_dns_mode, proxy_dns_urls) {
            Ok(update) => update,
            Err(message) => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_proxy_dns",
                    message,
                );
            }
        };
        let existing_id = id.map(str::trim).filter(|value| !value.is_empty());
        let trimmed_url = url.trim();
        let saved = match (existing_id, trimmed_url.is_empty()) {
            (Some(sub_id), true) => mihomo::update_subscription_name_and_enabled_in(
                &self.store_dir,
                sub_id,
                name.trim(),
                enabled,
            ),
            (Some(sub_id), false) => mihomo::update_subscription_source_in(
                &self.store_dir,
                sub_id,
                trimmed_url,
                name.trim(),
                RemoteSourceRefreshInterval::Manual,
                enabled,
            ),
            (None, _) => mihomo::save_subscription_source_with_options_in(
                &self.store_dir,
                trimmed_url,
                name.trim(),
                RemoteSourceRefreshInterval::Manual,
                enabled,
            ),
        };
        let saved = match saved {
            Ok(sub) => sub,
            Err(error) => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_subscription",
                    error.to_string(),
                );
            }
        };
        match dns_update {
            SubscriptionProxyDnsUpdate::Unchanged => {}
            SubscriptionProxyDnsUpdate::ResetAuto => {
                if let Err(error) = mihomo::set_subscription_custom_proxy_nameservers_in(
                    &self.store_dir,
                    &saved.id,
                    None,
                ) {
                    return ControlResponse::err(
                        ResponseSource::LiveDaemon,
                        "invalid_proxy_dns",
                        error.to_string(),
                    );
                }
                if !self.proxy_dns.is_empty() {
                    let _ = mihomo::save_custom_proxy_dns_entries_in(&self.store_dir, &[]);
                    self.proxy_dns.clear();
                }
            }
            SubscriptionProxyDnsUpdate::SetCustom(custom_servers) => {
                if let Err(error) = mihomo::set_subscription_custom_proxy_nameservers_in(
                    &self.store_dir,
                    &saved.id,
                    Some(&custom_servers),
                ) {
                    return ControlResponse::err(
                        ResponseSource::LiveDaemon,
                        "invalid_proxy_dns",
                        error.to_string(),
                    );
                }
                if !self.proxy_dns.is_empty() {
                    let _ = mihomo::save_custom_proxy_dns_entries_in(&self.store_dir, &[]);
                    self.proxy_dns.clear();
                }
            }
        }
        self.reload_and_snapshot()
    }

    fn handle_remove_subscription(&mut self, id: &str) -> ControlResponse {
        if let Err(error) = mihomo::remove_subscription_source_in(&self.store_dir, id.trim()) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "remove_subscription_failed",
                error.to_string(),
            );
        }
        self.reload_and_snapshot()
    }

    fn handle_upsert_single_node(
        &mut self,
        id: Option<&str>,
        name: &str,
        link: &str,
        enabled: bool,
    ) -> ControlResponse {
        let trimmed_existing_id = id.map(str::trim).filter(|value| !value.is_empty());
        let previous_name = trimmed_existing_id.and_then(|existing_id| {
            self.single_nodes
                .iter()
                .find(|stored| stored.id == existing_id)
                .map(|stored| stored.name.clone())
        });
        let result = if let Some(existing_id) = trimmed_existing_id {
            mihomo::update_single_node_source_in(
                &self.store_dir,
                existing_id,
                link.trim(),
                name.trim(),
                enabled,
            )
        } else {
            mihomo::save_single_node_source_with_options_in(
                &self.store_dir,
                link.trim(),
                name.trim(),
                enabled,
            )
        };
        let stored = match result {
            Ok(stored) => stored,
            Err(error) => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_single_node",
                    error.to_string(),
                );
            }
        };
        if let Some(existing_id) = trimmed_existing_id
            && let Some(prev_name) = previous_name
            && prev_name != stored.name
        {
            self.sync_renamed_single_node_references(existing_id, &prev_name, &stored.name);
        }
        self.reload_and_snapshot()
    }

    fn sync_renamed_single_node_references(
        &mut self,
        single_node_id: &str,
        old_name: &str,
        new_name: &str,
    ) {
        for group in &self.policy_groups {
            let PolicyCandidateMatcher::Explicit(members) = &group.matcher else {
                continue;
            };
            let matches_renamed = members.iter().any(|member| {
                (member.source_id == "saved" || member.source_id == single_node_id)
                    && member.node_name == old_name
            });
            if !matches_renamed {
                continue;
            }
            let updated_members: BTreeSet<NodeIdentity> = members
                .iter()
                .map(|member| {
                    if (member.source_id == "saved" || member.source_id == single_node_id)
                        && member.node_name == old_name
                    {
                        NodeIdentity {
                            source_id: "saved".to_owned(),
                            node_name: new_name.to_owned(),
                        }
                    } else {
                        member.clone()
                    }
                })
                .collect();
            let mut updated = group.clone();
            if updated
                .set_matcher(PolicyCandidateMatcher::Explicit(updated_members))
                .is_ok()
            {
                let _ = mihomo::save_managed_policy_in(&self.store_dir, &updated);
            }
        }

        let mut selections_changed = false;
        if let Some(global) = self.node_selections.global()
            && (global.source_id == "saved" || global.source_id == single_node_id)
            && global.node_name == old_name
            && let Ok(updated_global) = NodeIdentity::new("saved", new_name)
        {
            self.node_selections.set_global(updated_global);
            selections_changed = true;
        }
        let matching_policies: Vec<String> = self
            .node_selections
            .iter_policy_targets()
            .filter(|(_, target)| *target == old_name)
            .map(|(policy, _)| policy.to_owned())
            .collect();
        for policy in matching_policies {
            if self
                .node_selections
                .set_policy_target(&policy, new_name)
                .is_ok()
            {
                selections_changed = true;
            }
        }
        if selections_changed {
            let _ =
                mihomo::save_node_selection_preferences_in(&self.store_dir, &self.node_selections);
        }
    }

    fn handle_remove_single_node(&mut self, id: &str) -> ControlResponse {
        if let Err(error) = mihomo::remove_single_node_source_in(&self.store_dir, id.trim()) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "remove_single_node_failed",
                error.to_string(),
            );
        }
        self.reload_and_snapshot()
    }

    fn handle_upsert_policy_group(&mut self, args: &PolicyGroupUpsertArgs<'_>) -> ControlResponse {
        let policy_id = args
            .id
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map_or_else(mihomo::new_managed_policy_id, str::to_owned);
        let existing_group = self
            .policy_groups
            .iter()
            .find(|existing| existing.id == policy_id)
            .cloned();

        let group = match build_managed_policy_group(
            &policy_id,
            args,
            existing_group.as_ref(),
            &self.policy_groups,
        ) {
            Ok(group) => group,
            Err((code, msg)) => {
                return ControlResponse::err(ResponseSource::LiveDaemon, code, msg);
            }
        };

        let mut proposed = self.policy_groups.clone();
        if let Some(slot) = proposed.iter_mut().find(|item| item.id == group.id) {
            slot.clone_from(&group);
        } else {
            proposed.push(group.clone());
        }
        if let Err(error) = mihomo::validate_managed_policy_references(&proposed) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "cyclic_policy_reference",
                error.to_string(),
            );
        }
        if let Err(error) = mihomo::save_managed_policy_in(&self.store_dir, &group) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "invalid_policy_group",
                error.to_string(),
            );
        }
        let old_name = existing_group.as_ref().map(|old| old.name.clone());
        if let Some(ref prev) = old_name
            && prev != &group.name
        {
            self.sync_renamed_policy_member_labels(&group.id, &group.name);
        }
        self.reconcile_policy_selection_after_group_edit(old_name.as_deref(), &group, &proposed);
        self.reload_and_snapshot()
    }

    fn reconcile_policy_selection_after_group_edit(
        &mut self,
        old_name: Option<&str>,
        group: &ManagedPolicyGroup,
        all_groups: &[ManagedPolicyGroup],
    ) {
        let mut dirty = false;
        if let Some(prev_name) = old_name
            && prev_name != group.name
            && let Some(prev_target) = self.node_selections.remove_policy_target(prev_name)
        {
            dirty = true;
            if group.strategy == ManagedPolicyStrategy::Manual {
                let _ = self
                    .node_selections
                    .set_policy_target(&group.name, &prev_target);
            }
        }
        if group.strategy == ManagedPolicyStrategy::Manual {
            let (_, pool) = self.node_sources_and_pool();
            let candidates = offline_policy_candidates_from_pool(&group.matcher, all_groups, &pool);
            if !candidates.is_empty()
                && let Some(saved_target) = self
                    .node_selections
                    .policy_target(&group.name)
                    .map(str::to_owned)
                && !candidates.iter().any(|cand| cand.name == saved_target)
            {
                self.node_selections.remove_policy_target(&group.name);
                if candidates.len() == 1 {
                    let _ = self
                        .node_selections
                        .set_policy_target(&group.name, &candidates[0].name);
                }
                dirty = true;
            }
        } else if self
            .node_selections
            .remove_policy_target(&group.name)
            .is_some()
        {
            dirty = true;
        }
        if dirty {
            let _ =
                mihomo::save_node_selection_preferences_in(&self.store_dir, &self.node_selections);
        }
    }

    fn sync_renamed_policy_member_labels(&self, renamed_id: &str, new_name: &str) {
        let ref_source = format!("policy:{renamed_id}");
        for sibling in &self.policy_groups {
            if sibling.id == renamed_id {
                continue;
            }
            let PolicyCandidateMatcher::Explicit(members) = &sibling.matcher else {
                continue;
            };
            if !members.iter().any(|m| m.source_id == ref_source) {
                continue;
            }
            let updated_members: BTreeSet<NodeIdentity> = members
                .iter()
                .map(|m| {
                    if m.source_id == ref_source {
                        NodeIdentity {
                            source_id: m.source_id.clone(),
                            node_name: new_name.to_owned(),
                        }
                    } else {
                        m.clone()
                    }
                })
                .collect();
            let mut updated = sibling.clone();
            if updated
                .set_matcher(PolicyCandidateMatcher::Explicit(updated_members))
                .is_ok()
            {
                let _ = mihomo::save_managed_policy_in(&self.store_dir, &updated);
            }
        }
    }

    fn handle_remove_policy_group(&mut self, id: &str) -> ControlResponse {
        if let Err(error) = mihomo::remove_managed_policy_in(&self.store_dir, id.trim()) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "remove_policy_group_failed",
                error.to_string(),
            );
        }
        self.reload_and_snapshot()
    }

    fn handle_upsert_remote_rule_source(
        &mut self,
        id: Option<&str>,
        name: &str,
        url: &str,
        target_policy: &str,
        enabled: bool,
        content: Option<&str>,
    ) -> ControlResponse {
        let fetched_content;
        let rule_text = if let Some(text) = content.filter(|value| !value.trim().is_empty()) {
            text
        } else {
            match crate::rule_source::download_qx_rule_document(url.trim()) {
                Ok(text) => {
                    fetched_content = text;
                    &fetched_content
                }
                Err(error) => {
                    return ControlResponse::err(
                        ResponseSource::LiveDaemon,
                        "rule_download_failed",
                        error.to_string(),
                    );
                }
            }
        };

        if let Some(existing_id) = id.filter(|value| !value.trim().is_empty()) {
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            if let Err(error) = mihomo::replace_qx_rule_source_definition_in(
                &self.store_dir,
                existing_id.trim(),
                QxRuleSourceDefinitionUpdate {
                    url_input: url.trim(),
                    name: name.trim(),
                    target_policy: target_policy.trim(),
                    content: rule_text,
                    refresh_interval: RemoteSourceRefreshInterval::Manual,
                    last_successful_update_unix_secs: now_secs,
                },
            ) {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_remote_rule_source",
                    error.to_string(),
                );
            }
            let _ = mihomo::update_qx_rule_source_enabled_in(
                &self.store_dir,
                existing_id.trim(),
                enabled,
            );
        } else {
            let outcome = match mihomo::save_named_qx_rule_source_in(
                &self.store_dir,
                url.trim(),
                name.trim(),
                target_policy.trim(),
                rule_text,
            ) {
                Ok(outcome) => outcome,
                Err(error) => {
                    return ControlResponse::err(
                        ResponseSource::LiveDaemon,
                        "invalid_remote_rule_source",
                        error.to_string(),
                    );
                }
            };
            if !enabled {
                let saved_id = match outcome {
                    mihomo::SaveQxRuleSourceOutcome::Created(src)
                    | mihomo::SaveQxRuleSourceOutcome::Existing(src) => src.id,
                };
                let _ = mihomo::update_qx_rule_source_enabled_in(&self.store_dir, &saved_id, false);
            }
        }
        self.reload_and_snapshot()
    }

    fn handle_remove_remote_rule_source(&mut self, id: &str) -> ControlResponse {
        if let Err(error) = mihomo::remove_qx_rule_source_in(&self.store_dir, id.trim()) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "remove_remote_rule_source_failed",
                error.to_string(),
            );
        }
        self.reload_and_snapshot()
    }

    fn handle_refresh_remote_rule_sources(&mut self) -> ControlResponse {
        let mut refreshed = 0usize;
        let mut errors = Vec::new();
        let sources = self.rule_sources.clone();
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        for source in sources.into_iter().filter(|item| item.enabled) {
            match download_qx_rule_document_secret(&source.source) {
                Ok(content) => {
                    if let Err(error) = mihomo::replace_qx_rule_source_content_in(
                        &self.store_dir,
                        &source.id,
                        &content,
                        now_secs,
                    ) {
                        errors.push(format!("{}: {error}", source.id));
                    } else {
                        refreshed = refreshed.saturating_add(1);
                    }
                }
                Err(error) => {
                    errors.push(format!("{}: {error}", source.id));
                }
            }
        }
        if refreshed > 0 {
            let _ = self.reload_from_disk();
            self.bump_revision();
        }
        ControlResponse::ok(
            ResponseSource::LiveDaemon,
            &RemoteRefreshSummaryData { refreshed, errors },
        )
    }

    fn handle_upsert_local_rule_group(
        &mut self,
        id: Option<&str>,
        name: &str,
        target_policy: &str,
        enabled: bool,
        rules: Vec<LocalRuleItemInput>,
    ) -> ControlResponse {
        let mut parsed_rules = Vec::with_capacity(rules.len());
        for item in rules {
            let mut conditions = Vec::with_capacity(item.conditions.len());
            for condition in item.conditions {
                let Some(kind) = ManualRuleKind::from_storage_key(condition.kind.trim()) else {
                    return ControlResponse::err(
                        ResponseSource::LiveDaemon,
                        "invalid_rule_kind",
                        format!("unsupported rule kind `{}`", condition.kind),
                    );
                };
                conditions.push((kind, condition.parameter));
            }
            let mut rule = match ManualRule::parse_conditions(conditions, target_policy.trim()) {
                Ok(rule) => rule,
                Err(error) => {
                    return ControlResponse::err(
                        ResponseSource::LiveDaemon,
                        "invalid_local_rule",
                        error.to_string(),
                    );
                }
            };
            rule.set_enabled(item.enabled);
            parsed_rules.push(rule);
        }

        let mut updated = self.local_rule_groups.clone();
        if let Some(existing_id) = id.filter(|value| !value.trim().is_empty()) {
            let Some(group) = updated
                .iter_mut()
                .find(|group| group.id == existing_id.trim())
            else {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "local_rule_group_not_found",
                    format!("local rule group `{existing_id}` was not found"),
                );
            };
            if let Err(error) = group.rename(name.trim()) {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_local_rule_group",
                    error.to_string(),
                );
            }
            if let Err(error) = group.retarget(target_policy.trim()) {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_local_rule_group",
                    error.to_string(),
                );
            }
            group.enabled = enabled;
            group.rules = parsed_rules;
        } else {
            let mut group = match LocalRoutingRuleGroup::new(name.trim(), target_policy.trim()) {
                Ok(group) => group,
                Err(error) => {
                    return ControlResponse::err(
                        ResponseSource::LiveDaemon,
                        "invalid_local_rule_group",
                        error.to_string(),
                    );
                }
            };
            group.enabled = enabled;
            group.rules = parsed_rules;
            updated.push(group);
        }

        if let Err(error) = mihomo::save_local_routing_rule_groups_in(&self.store_dir, &updated) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.local_rule_groups = updated;
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.rules_data())
    }

    fn handle_remove_local_rule_group(&mut self, id: &str) -> ControlResponse {
        let trimmed = id.trim();
        let before = self.local_rule_groups.len();
        let mut updated = self.local_rule_groups.clone();
        updated.retain(|group| group.id != trimmed);
        if updated.len() == before {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "local_rule_group_not_found",
                format!("local rule group `{trimmed}` was not found"),
            );
        }
        if let Err(error) = mihomo::save_local_routing_rule_groups_in(&self.store_dir, &updated) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.local_rule_groups = updated;
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.rules_data())
    }

    fn handle_set_fallback_policy(&mut self, target: &str) -> ControlResponse {
        let final_rule = match ManualRule::parse(ManualRuleKind::Final, "", target.trim()) {
            Ok(rule) => rule,
            Err(error) => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_fallback_policy",
                    error.to_string(),
                );
            }
        };
        let mut updated = self.manual_rules.clone();
        if let Some(existing) = updated.iter_mut().find(|rule| rule.is_final()) {
            *existing = final_rule;
        } else {
            updated.push(final_rule);
        }
        if let Err(error) = save_manual_rules_in(&self.store_dir, &updated) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.manual_rules = updated;
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.rules_data())
    }

    fn handle_attach_live_controller(
        &mut self,
        endpoint: &str,
        secret: Option<&str>,
        proxy_mode: Option<&str>,
    ) -> ControlResponse {
        let client = match mihomo::controller_client(endpoint.trim(), secret, |cfg| cfg) {
            Ok(client) => client,
            Err(error) => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_controller_endpoint",
                    error.to_string(),
                );
            }
        };
        let was_disconnected = self.live_client.is_none();
        self.live_client = Some(client);
        if was_disconnected {
            self.settled_url_test_groups.clear();
        }
        self.core_log_offset = 0;
        self.proxy_mode = match proxy_mode
            .map_or("tun", str::trim)
            .to_ascii_lowercase()
            .as_str()
        {
            "off" => ProxyMode::Off,
            "system" => ProxyMode::System,
            _ => ProxyMode::Tun,
        };
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.snapshot())
    }

    fn handle_detach_live_controller(&mut self) -> ControlResponse {
        self.live_client = None;
        self.catalog = None;
        self.settled_url_test_groups.clear();
        self.live_providers.clear();
        self.connections.clear();
        self.upload_total_bytes = 0;
        self.download_total_bytes = 0;
        self.proxy_mode = ProxyMode::Off;
        self.core_log_offset = 0;
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.snapshot())
    }

    fn handle_sync_live_runtime(&mut self, core_log_path: Option<&str>) -> ControlResponse {
        if let Some(log_path) = core_log_path.filter(|path| !path.trim().is_empty()) {
            self.ingest_core_log_file(Path::new(log_path));
        }
        let Some(client) = self.live_client.as_ref() else {
            return ControlResponse::ok(ResponseSource::LiveDaemon, &self.snapshot());
        };
        match client.fetch_snapshot() {
            Ok(snapshot) => {
                let live_records = mihomo::extract_node_latency_records(&snapshot);
                let updated_nodes = self.merge_mihomo_latency_records(&live_records);
                self.live_providers = mihomo::load_providers(&snapshot.providers);
                self.apply_shared_latencies_to_live_providers();
                if let Ok(mut catalog) = to_policy_catalog(&snapshot) {
                    self.apply_shared_latencies_to_catalog(&mut catalog);
                    self.apply_catalog_snapshot(catalog);
                }
                if !updated_nodes.is_empty() {
                    save_cached_benchmarks(&self.store_dir, &self.benchmark_cache);
                    self.reconcile_affected_auto_policy_groups(&updated_nodes);
                }
                self.update_live_connections(
                    snapshot.connections.connections,
                    snapshot.connections.upload_total,
                    snapshot.connections.download_total,
                );
                ControlResponse::ok(ResponseSource::LiveDaemon, &self.snapshot())
            }
            Err(error) => ControlResponse::err(
                ResponseSource::LiveDaemon,
                "live_sync_failed",
                error.to_string(),
            ),
        }
    }

    fn handle_record_benchmark_results(
        &mut self,
        latencies: BTreeMap<String, Option<u64>>,
        exit_ips: BTreeMap<String, String>,
        measured_at_unix_secs: u64,
    ) -> ControlResponse {
        let now = if measured_at_unix_secs > 0 {
            measured_at_unix_secs
        } else {
            current_unix_secs()
        };
        let mut updated_nodes = BTreeSet::new();
        let mut changed = false;

        for (name, delay) in latencies {
            let trimmed = name.trim();
            if trimmed.is_empty() || matches!(trimmed, "DIRECT" | "REJECT") {
                continue;
            }
            let normalized = delay.filter(|ms| *ms > 0);
            self.benchmark_cache
                .latencies
                .insert(trimmed.to_owned(), (normalized, now));
            updated_nodes.insert(trimmed.to_owned());
            changed = true;
        }

        for (name, ip) in exit_ips {
            let trimmed_name = name.trim();
            let trimmed_ip = ip.trim();
            if trimmed_name.is_empty() || trimmed_ip.is_empty() {
                continue;
            }
            self.benchmark_cache
                .exit_ips
                .insert(trimmed_name.to_owned(), (trimmed_ip.to_owned(), now));
            changed = true;
        }

        if !changed {
            return ControlResponse::ok(ResponseSource::LiveDaemon, &self.snapshot());
        }

        if !updated_nodes.is_empty() {
            if let Some(mut catalog) = self.catalog.take() {
                self.apply_shared_latencies_to_catalog(&mut catalog);
                self.catalog = Some(catalog);
            }
            self.apply_shared_latencies_to_live_providers();
            self.reconcile_affected_auto_policy_groups(&updated_nodes);
        }
        save_cached_benchmarks(&self.store_dir, &self.benchmark_cache);
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.snapshot())
    }

    fn merge_mihomo_latency_records(
        &mut self,
        records: &BTreeMap<String, (Option<u16>, u64)>,
    ) -> BTreeSet<String> {
        let mut updated = BTreeSet::new();
        for (name, (delay_ms, measured_at)) in records {
            let incoming_delay = delay_ms.map(u64::from).filter(|ms| *ms > 0);
            let incoming_ts = *measured_at;
            if incoming_delay.is_none() && incoming_ts == 0 {
                continue;
            }
            let should_take = match self.benchmark_cache.latencies.get(name).copied() {
                None => true,
                Some((existing_delay, existing_ts)) => match incoming_ts.cmp(&existing_ts) {
                    std::cmp::Ordering::Greater => true,
                    std::cmp::Ordering::Equal => {
                        existing_delay.is_none() && incoming_delay.is_some()
                    }
                    std::cmp::Ordering::Less => false,
                },
            };
            if should_take {
                self.benchmark_cache
                    .latencies
                    .insert(name.clone(), (incoming_delay, incoming_ts));
                updated.insert(name.clone());
            }
        }
        updated
    }

    fn apply_shared_latencies_to_catalog(&self, catalog: &mut PolicyCatalog) {
        if self.benchmark_cache.latencies.is_empty() {
            return;
        }
        let updates: BTreeMap<String, Option<u16>> = self
            .benchmark_cache
            .latencies
            .iter()
            .map(|(name, (delay, _))| {
                let capped = delay
                    .filter(|ms| *ms > 0)
                    .map(|ms| u16::try_from(ms).unwrap_or(u16::MAX));
                (name.clone(), capped)
            })
            .collect();
        let _ = catalog.apply_node_latencies(&updates);
    }

    fn apply_shared_latencies_to_live_providers(&mut self) {
        if self.benchmark_cache.latencies.is_empty() {
            return;
        }
        for provider in &mut self.live_providers {
            for node in &mut provider.nodes {
                let Some((delay, _)) = self.benchmark_cache.latencies.get(&node.name).copied()
                else {
                    continue;
                };
                if let Some(ms) = delay.filter(|v| *v > 0) {
                    node.latency_label = Some(format!("{ms} ms"));
                    node.alive = Some(true);
                } else {
                    node.latency_label = None;
                    node.alive = Some(false);
                }
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn reconcile_affected_auto_policy_groups(&mut self, updated_nodes: &BTreeSet<String>) {
        if updated_nodes.is_empty() {
            return;
        }
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let mut decisions: Vec<(String, String, bool)> = Vec::new();
        for group in catalog.iter() {
            if group.kind != PolicyGroupKind::UrlTest {
                continue;
            }
            let touches = group
                .nodes
                .iter()
                .any(|node| updated_nodes.contains(&node.name));
            if !touches {
                continue;
            }
            let physical_nodes: Vec<&manis_core::PolicyNode> = group
                .nodes
                .iter()
                .filter(|node| node.kind == PolicyCandidateKind::Node)
                .collect();
            if physical_nodes.is_empty() {
                continue;
            }
            let Some((best_ms, best_name)) = physical_nodes
                .iter()
                .filter_map(|node| {
                    let ms = self
                        .benchmark_cache
                        .latency_of(&node.name)
                        .0
                        .or_else(|| node.latency_ms.map(u64::from))
                        .filter(|v| *v > 0)?;
                    Some((ms, node.name.as_str()))
                })
                .min_by_key(|(ms, _)| *ms)
            else {
                continue;
            };

            let all_measured = physical_nodes
                .iter()
                .all(|node| self.benchmark_cache.latencies.contains_key(&node.name));
            let unsettled = !self.settled_url_test_groups.contains(&group.name);
            let tolerance_ms = self
                .policy_groups
                .iter()
                .find(|managed| managed.name == group.name)
                .map_or(
                    u64::from(ManagedPolicyGroup::DEFAULT_SWITCH_TOLERANCE_MS),
                    |managed| u64::from(managed.switch_tolerance_ms),
                );
            let current_ms = group.target.as_deref().and_then(|target| {
                self.benchmark_cache.latency_of(target).0.or_else(|| {
                    if self.benchmark_cache.latencies.contains_key(target) {
                        None
                    } else {
                        group
                            .nodes
                            .iter()
                            .find(|node| node.name == target)
                            .and_then(|node| node.latency_ms)
                            .map(u64::from)
                    }
                })
            });

            let should_switch = if unsettled && all_measured {
                group.target.as_deref() != Some(best_name)
            } else {
                match current_ms {
                    None => group.target.as_deref() != Some(best_name),
                    Some(curr) => {
                        group.target.as_deref() != Some(best_name)
                            && best_ms.saturating_add(tolerance_ms) < curr
                    }
                }
            };
            decisions.push((
                group.name.clone(),
                best_name.to_owned(),
                should_switch || (unsettled && all_measured),
            ));
        }

        for (group_name, best_name, mark_or_switch) in decisions {
            if !mark_or_switch {
                continue;
            }
            self.settled_url_test_groups.insert(group_name.clone());
            let already_selected = self
                .catalog
                .as_ref()
                .and_then(|c| c.iter().find(|g| g.name == group_name))
                .and_then(|g| g.target.as_deref())
                == Some(best_name.as_str());
            if already_selected {
                continue;
            }
            if let Some(client) = self.live_client.as_ref()
                && client
                    .select_policy_group_node(&group_name, &best_name)
                    .is_ok()
            {
                let _ = client.clear_policy_group_fixed(&group_name);
            }
            if let Some(catalog) = self.catalog.as_mut() {
                let targets = BTreeMap::from([(group_name, Some(best_name))]);
                let _ = catalog.sync_automatic_targets(&targets);
            }
            self.sync_workspace_selections();
        }
    }

    fn ingest_core_log_file(&mut self, path: &Path) {
        const MAX_TAIL_BYTES: u64 = 128 * 1024;
        let Ok(mut file) = std::fs::File::open(path) else {
            return;
        };
        let Ok(metadata) = file.metadata() else {
            return;
        };
        let len = metadata.len();
        if len < self.core_log_offset {
            self.core_log_offset = 0;
        }
        if self.core_log_offset == 0 && len > MAX_TAIL_BYTES {
            self.core_log_offset = len.saturating_sub(MAX_TAIL_BYTES);
        }
        if file.seek(SeekFrom::Start(self.core_log_offset)).is_err() {
            return;
        }
        let mut chunk = String::new();
        if file.read_to_string(&mut chunk).is_err() {
            return;
        }
        self.core_log_offset = len;
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        for raw_line in chunk.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            let level = if line.contains("level=error") || line.contains("[ERR]") {
                "error"
            } else if line.contains("level=warning") || line.contains("[WRN]") {
                "warning"
            } else if line.contains("level=debug") {
                "debug"
            } else {
                "info"
            };
            let payload = line
                .split_once("msg=\"")
                .map_or(line, |(_, rest)| rest.trim_end_matches('"'));
            let seq = self.next_log_sequence;
            self.next_log_sequence = self.next_log_sequence.saturating_add(1);
            self.push_kernel_log(KernelLogEntry {
                sequence: seq,
                level: level.to_owned(),
                payload: payload.to_owned(),
                timestamp_ms: now_ms,
            });
        }
    }

    fn handle_select_global_node(&mut self, source_id: &str, node_name: &str) -> ControlResponse {
        let identity = match make_node_identity(source_id, node_name) {
            Ok(identity) => identity,
            Err(message) => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_node_identity",
                    message,
                );
            }
        };
        self.node_selections.set_global(identity);
        if let Err(error) =
            mihomo::save_node_selection_preferences_in(&self.store_dir, &self.node_selections)
        {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        if let Some(client) = self.live_client.as_ref() {
            let _ = client
                .select_policy_group_node(manis_profile::MANIS_GLOBAL_GROUP_NAME, node_name.trim());
        }
        if let Some(catalog) = self.catalog.as_mut() {
            let _ = catalog
                .apply_selector_target(manis_profile::MANIS_GLOBAL_GROUP_NAME, node_name.trim());
            self.sync_workspace_selections();
        }
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.snapshot())
    }

    fn handle_set_group_collapsed(&mut self, group_id: &str, collapsed: bool) -> ControlResponse {
        let trimmed = group_id.trim();
        if trimmed.is_empty() {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "invalid_group_id",
                "group ID cannot be empty",
            );
        }
        if collapsed {
            if !self.collapsed_groups.iter().any(|id| id == trimmed) {
                self.collapsed_groups.push(trimmed.to_owned());
            }
        } else {
            self.collapsed_groups.retain(|id| id != trimmed);
        }
        let refs: Vec<&str> = self.collapsed_groups.iter().map(String::as_str).collect();
        if let Err(error) = mihomo::save_collapsed_groups_in(&self.store_dir, refs) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.snapshot())
    }

    fn handle_refresh_subscription(&mut self, id: &str) -> ControlResponse {
        let trimmed = id.trim();
        let Some(sub) = self
            .subscriptions
            .iter()
            .find(|item| item.id == trimmed && item.enabled)
            .cloned()
        else {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "subscription_not_found",
                format!("enabled subscription `{trimmed}` was not found"),
            );
        };
        let proxy_nameservers = if sub.custom_proxy_dns {
            Vec::new()
        } else {
            mihomo::discover_subscription_proxy_nameservers(&sub.source)
        };
        let providers = match mihomo::preview_imported_subscription(&sub.source) {
            Ok(providers) => providers,
            Err(error) => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "subscription_refresh_failed",
                    error.to_string(),
                );
            }
        };
        if let Err(error) = mihomo::mark_subscription_source_update_success_in(
            &self.store_dir,
            trimmed,
            mihomo::current_unix_secs(),
        ) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        if !sub.custom_proxy_dns && !proxy_nameservers.is_empty() {
            let _ = mihomo::update_subscription_source_proxy_nameservers_in(
                &self.store_dir,
                trimmed,
                &proxy_nameservers,
            );
        }
        self.preview_providers.insert(trimmed.to_owned(), providers);
        self.reload_and_snapshot()
    }

    fn handle_set_startup_preferences(
        &mut self,
        launch_at_login: Option<bool>,
        auto_connect: Option<bool>,
    ) -> ControlResponse {
        if let Some(enabled) = launch_at_login {
            if let Err(error) = crate::autostart::save_preference_in(&self.store_dir, enabled) {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "persistence_failed",
                    error.to_string(),
                );
            }
            if crate::brand::config_dir().as_deref() == Some(self.store_dir.as_path())
                && crate::autostart::supported()
            {
                let _ = crate::autostart::set_enabled(enabled);
            }
        }
        if let Some(enabled) = auto_connect
            && let Err(error) = crate::auto_connect::save_preference_in(&self.store_dir, enabled)
        {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.snapshot())
    }

    fn handle_toggle_subscription(&mut self, id: &str, enabled: bool) -> ControlResponse {
        if let Err(error) =
            mihomo::update_subscription_source_enabled_in(&self.store_dir, id.trim(), enabled)
        {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "toggle_subscription_failed",
                error.to_string(),
            );
        }
        self.reload_and_snapshot()
    }

    fn handle_toggle_single_node(&mut self, id: &str, enabled: bool) -> ControlResponse {
        if let Err(error) =
            mihomo::update_single_node_source_enabled_in(&self.store_dir, id.trim(), enabled)
        {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "toggle_single_node_failed",
                error.to_string(),
            );
        }
        self.reload_and_snapshot()
    }

    fn handle_toggle_manual_rule(&mut self, index: usize, enabled: bool) -> ControlResponse {
        let mut updated = self.manual_rules.clone();
        let Some(rule) = updated.get_mut(index) else {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "manual_rule_not_found",
                format!("manual rule index `{index}` out of bounds"),
            );
        };
        if rule.is_final() {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "invalid_manual_rule",
                "fallback rule cannot be toggled with ToggleManualRule",
            );
        }
        rule.set_enabled(enabled);
        if let Err(error) = save_manual_rules_in(&self.store_dir, &updated) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.manual_rules = updated;
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.rules_data())
    }

    fn handle_edit_policy_group_member(
        &mut self,
        policy_id: &str,
        action: &str,
        source_id: &str,
        node_name: &str,
    ) -> ControlResponse {
        let trimmed_id = policy_id.trim();
        let Some(mut group) = self
            .policy_groups
            .iter()
            .find(|existing| existing.id == trimmed_id)
            .cloned()
        else {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "policy_group_not_found",
                format!("policy group `{trimmed_id}` was not found"),
            );
        };

        let mut members: BTreeSet<NodeIdentity> = match &group.matcher {
            PolicyCandidateMatcher::Explicit(existing) => existing.clone(),
            PolicyCandidateMatcher::All | PolicyCandidateMatcher::NameContains(_) => {
                let snap = self.snapshot();
                snap.node_sources
                    .iter()
                    .flat_map(|src| src.nodes.iter())
                    .filter(|node| {
                        !node.source_id.is_empty() && group.matches(&node.source_id, &node.name)
                    })
                    .filter_map(|node| {
                        let normalized_source = normalize_member_source_id(&node.source_id);
                        NodeIdentity::new(&normalized_source, &node.name).ok()
                    })
                    .collect()
            }
        };

        let normalized_source_id = normalize_member_source_id(source_id.trim());
        let target_identity = match NodeIdentity::new(&normalized_source_id, node_name.trim()) {
            Ok(identity) => identity,
            Err(error) => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_member_identity",
                    error.to_string(),
                );
            }
        };

        match action.trim().to_ascii_lowercase().as_str() {
            "add" => {
                members.insert(target_identity);
            }
            "remove" => {
                let policy_src = target_identity
                    .source_id
                    .starts_with("policy:")
                    .then_some(target_identity.source_id.as_str());
                members.retain(|member| {
                    member != &target_identity
                        && policy_src.is_none_or(|src| member.source_id != src)
                });
                if members.is_empty() {
                    return ControlResponse::err(
                        ResponseSource::LiveDaemon,
                        "policy_group_empty",
                        "policy group must keep at least one member",
                    );
                }
            }
            other => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_member_action",
                    format!("unsupported member edit action `{other}`: expected `add` or `remove`"),
                );
            }
        }

        if let Err(error) = group.set_matcher(PolicyCandidateMatcher::Explicit(members)) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "invalid_policy_group",
                error.to_string(),
            );
        }

        let mut proposed = self.policy_groups.clone();
        if let Some(slot) = proposed.iter_mut().find(|item| item.id == group.id) {
            slot.clone_from(&group);
        }
        if let Err(error) = mihomo::validate_managed_policy_references(&proposed) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "cyclic_policy_reference",
                error.to_string(),
            );
        }

        if let Err(error) = mihomo::save_managed_policy_in(&self.store_dir, &group) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "invalid_policy_group",
                error.to_string(),
            );
        }
        self.reconcile_policy_selection_after_group_edit(None, &group, &proposed);
        self.reload_and_snapshot()
    }

    fn handle_retarget_manual_rule(
        &mut self,
        index: usize,
        target_policy: &str,
    ) -> ControlResponse {
        let mut updated = self.manual_rules.clone();
        let Some(rule) = updated.get_mut(index) else {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "manual_rule_not_found",
                format!("manual rule index `{index}` out of bounds"),
            );
        };
        if rule.is_final() {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "invalid_manual_rule",
                "fallback rule cannot be retargeted with RetargetManualRule",
            );
        }
        if let Err(error) = rule.retarget(target_policy.trim()) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "invalid_target_policy",
                error.to_string(),
            );
        }
        if let Err(error) = save_manual_rules_in(&self.store_dir, &updated) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "persistence_failed",
                error.to_string(),
            );
        }
        self.manual_rules = updated;
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.rules_data())
    }

    fn handle_retarget_rule_block(
        &mut self,
        block_id: &str,
        target_policy: &str,
    ) -> ControlResponse {
        let trimmed_id = block_id.trim();
        let trimmed_target = target_policy.trim();
        if let Some(local) = self
            .local_rule_groups
            .iter_mut()
            .find(|g| g.id == trimmed_id)
        {
            if let Err(error) = local.retarget(trimmed_target) {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_target_policy",
                    error.to_string(),
                );
            }
            if let Err(error) =
                mihomo::save_local_routing_rule_groups_in(&self.store_dir, &self.local_rule_groups)
            {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "persistence_failed",
                    error.to_string(),
                );
            }
            self.bump_revision();
            return ControlResponse::ok(ResponseSource::LiveDaemon, &self.rules_data());
        }
        if self.rule_sources.iter().any(|s| s.id == trimmed_id) {
            let parsed_target = match manis_profile::Name::parse(trimmed_target) {
                Ok(name) => name,
                Err(error) => {
                    return ControlResponse::err(
                        ResponseSource::LiveDaemon,
                        "invalid_target_policy",
                        error.to_string(),
                    );
                }
            };
            if let Err(error) = mihomo::update_qx_rule_source_target_in(
                &self.store_dir,
                trimmed_id,
                parsed_target.as_str(),
            ) {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "persistence_failed",
                    error.to_string(),
                );
            }
            if let Err(error) = self.reload_from_disk() {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "reload_failed",
                    error.to_string(),
                );
            }
            self.bump_revision();
            return ControlResponse::ok(ResponseSource::LiveDaemon, &self.rules_data());
        }
        ControlResponse::err(
            ResponseSource::LiveDaemon,
            "rule_block_not_found",
            format!("rule block `{trimmed_id}` was not found"),
        )
    }

    fn handle_render_android_config(
        &self,
        data_dir: &str,
        tun_fd: i32,
        system_dns: &[String],
    ) -> ControlResponse {
        let data_path = Path::new(data_dir);
        if let Err(error) = mihomo::sync_single_node_provider_files(&self.store_dir, data_path) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "android_render_failed",
                error.to_string(),
            );
        }
        let mut profile = match mihomo::compile_saved_profile(&self.store_dir, None) {
            Ok(profile) => profile,
            Err(error) => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "android_render_failed",
                    error.to_string(),
                );
            }
        };
        let mut warnings = Vec::new();
        let has_custom_dns = self.proxy_dns.iter().any(|entry| entry.enabled);
        let has_sub_dns = self
            .subscriptions
            .iter()
            .any(|sub| sub.enabled && !sub.proxy_server_nameservers.is_empty());
        if !has_custom_dns && !has_sub_dns && !system_dns.is_empty() {
            let mut parsed_dns = Vec::new();
            for raw in system_dns.iter().take(8) {
                match ProxyDnsServer::parse_any(raw) {
                    Ok(server) => {
                        if !parsed_dns.contains(&server) {
                            parsed_dns.push(server);
                        }
                    }
                    Err(_) => warnings.push(format!("ignored invalid system DNS `{raw}`")),
                }
            }
            if !parsed_dns.is_empty() {
                profile.set_proxy_server_nameservers(parsed_dns);
            }
        }
        let yaml = match render_mihomo_yaml_for_android(&profile, tun_fd) {
            Ok(yaml) => yaml,
            Err(error) => {
                return ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "android_render_failed",
                    error.to_string(),
                );
            }
        };
        ControlResponse::ok(
            ResponseSource::LiveDaemon,
            &AndroidRenderedConfigData {
                yaml,
                warnings,
                providers: profile.providers.len(),
                nodes: profile.proxies.len(),
                groups: profile.groups.len(),
                rules: profile.rules.len(),
                mixed_port: profile.mixed_port,
            },
        )
    }

    fn reload_and_snapshot(&mut self) -> ControlResponse {
        if let Err(error) = self.reload_from_disk() {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "reload_failed",
                error.to_string(),
            );
        }
        self.bump_revision();
        ControlResponse::ok(ResponseSource::LiveDaemon, &self.snapshot())
    }
}

fn build_managed_policy_group(
    policy_id: &str,
    args: &PolicyGroupUpsertArgs<'_>,
    existing_group: Option<&ManagedPolicyGroup>,
    existing_groups: &[ManagedPolicyGroup],
) -> Result<ManagedPolicyGroup, (&'static str, String)> {
    let trimmed_name = args.name.trim();
    if matches!(
        trimmed_name,
        manis_profile::MANIS_GLOBAL_GROUP_NAME | "GLOBAL" | "DIRECT" | "REJECT"
    ) {
        return Err((
            "reserved_policy_name",
            format!("policy group name `{trimmed_name}` is reserved"),
        ));
    }
    if existing_groups
        .iter()
        .any(|existing| existing.id != policy_id && existing.name == trimmed_name)
    {
        return Err((
            "duplicate_policy_name",
            format!("policy group `{trimmed_name}` already exists"),
        ));
    }

    let mut group = ManagedPolicyGroup::new(policy_id, trimmed_name)
        .map_err(|error| ("invalid_policy_group", error.to_string()))?;
    group.strategy = match args.strategy.trim().to_ascii_lowercase().as_str() {
        "" | "manual" | "select" => ManagedPolicyStrategy::Manual,
        "latency" | "url-test" | "urltest" | "lowest_latency" => {
            ManagedPolicyStrategy::LowestLatency
        }
        other => {
            return Err((
                "invalid_policy_strategy",
                format!("unsupported policy strategy `{other}`"),
            ));
        }
    };
    group.icon = match args.icon.map(str::trim) {
        None => existing_group.map_or(ManagedPolicyIcon::None, |existing| existing.icon),
        Some("" | "none") => ManagedPolicyIcon::None,
        Some("bolt") => ManagedPolicyIcon::Bolt,
        Some("globe") => ManagedPolicyIcon::Globe,
        Some("shield") => ManagedPolicyIcon::Shield,
        Some("compass") => ManagedPolicyIcon::Compass,
        Some(other) => {
            return Err((
                "invalid_policy_icon",
                format!("unsupported policy icon `{other}`"),
            ));
        }
    };
    group.switch_tolerance_ms = args.switch_tolerance_ms.unwrap_or_else(|| {
        existing_group.map_or(
            ManagedPolicyGroup::DEFAULT_SWITCH_TOLERANCE_MS,
            |existing| existing.switch_tolerance_ms,
        )
    });
    let interval = args
        .test_interval_secs
        .unwrap_or_else(|| existing_group.map_or(600, |existing| existing.test_interval_secs));
    group
        .set_test_interval_secs(interval)
        .map_err(|error| ("invalid_policy_interval", error.to_string()))?;
    let matcher = build_policy_matcher(
        args.matcher_kind,
        args.name_filter,
        &args.members,
        existing_groups,
    )?;
    group
        .set_matcher(matcher)
        .map_err(|error| ("invalid_policy_matcher", error.to_string()))?;
    Ok(group)
}

fn build_policy_matcher(
    matcher_kind: &str,
    name_filter: Option<&str>,
    members: &[PolicyMemberInput],
    existing_groups: &[ManagedPolicyGroup],
) -> Result<PolicyCandidateMatcher, (&'static str, String)> {
    match matcher_kind.trim().to_ascii_lowercase().as_str() {
        "" | "all" => Ok(PolicyCandidateMatcher::All),
        "name_contains" | "name" | "filter" => {
            let needle = name_filter.unwrap_or_default().trim();
            if needle.is_empty() {
                return Err((
                    "invalid_policy_matcher",
                    "enter a node name keyword filter".to_owned(),
                ));
            }
            PolicyCandidateMatcher::name_contains(needle)
                .map_err(|error| ("invalid_policy_matcher", error.to_string()))
        }
        "explicit" => {
            let mut set = BTreeSet::new();
            for item in members {
                if let Some(identity) = normalize_policy_member(item, existing_groups)? {
                    set.insert(identity);
                }
            }
            if set.is_empty() {
                return Err((
                    "empty_policy_members",
                    "select at least one node, policy group, or built-in exit".to_owned(),
                ));
            }
            Ok(PolicyCandidateMatcher::Explicit(set))
        }
        other => Err((
            "invalid_policy_matcher",
            format!("unsupported policy matcher `{other}`"),
        )),
    }
}

fn normalize_member_source_id(raw_source: &str) -> String {
    let trimmed = raw_source.trim();
    if trimmed.starts_with("source-") {
        format!("subscription:{trimmed}")
    } else if trimmed == "saved" || trimmed.starts_with("saved-") {
        "saved".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn normalize_policy_member(
    item: &PolicyMemberInput,
    existing_groups: &[ManagedPolicyGroup],
) -> Result<Option<NodeIdentity>, (&'static str, String)> {
    let raw_source = item.source_id.trim();
    let raw_name = item.node_name.trim();
    if raw_source.is_empty() || raw_name.is_empty() {
        return Ok(None);
    }
    let normalized_source = normalize_member_source_id(raw_source);
    let normalized_name = normalized_source
        .strip_prefix("policy:")
        .and_then(|target_id| {
            existing_groups
                .iter()
                .find(|group| group.id == target_id)
                .map(|group| group.name.clone())
        })
        .unwrap_or_else(|| raw_name.to_owned());
    NodeIdentity::new(&normalized_source, &normalized_name)
        .map(Some)
        .map_err(|error| ("invalid_policy_member", error.to_string()))
}

enum SubscriptionProxyDnsUpdate {
    Unchanged,
    ResetAuto,
    SetCustom(Vec<ProxyDnsServer>),
}

fn parse_subscription_proxy_dns_update(
    mode: Option<&str>,
    urls: &[String],
) -> Result<SubscriptionProxyDnsUpdate, String> {
    let Some(raw_mode) = mode.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(SubscriptionProxyDnsUpdate::Unchanged);
    };
    match raw_mode.to_ascii_lowercase().as_str() {
        "auto" => Ok(SubscriptionProxyDnsUpdate::ResetAuto),
        "custom" => {
            let mut servers = Vec::new();
            for raw in urls {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let server =
                    ProxyDnsServer::parse_https(trimmed).map_err(|error| error.to_string())?;
                if !servers.contains(&server) {
                    servers.push(server);
                }
            }
            if servers.is_empty() {
                return Err(
                    "enter at least one https:// DoH URL or switch to automatic mode".to_owned(),
                );
            }
            if servers.len() > mihomo::MAX_SUBSCRIPTION_PROXY_DNS_SERVERS {
                return Err(format!(
                    "at most {} DoH servers are allowed per subscription",
                    mihomo::MAX_SUBSCRIPTION_PROXY_DNS_SERVERS
                ));
            }
            Ok(SubscriptionProxyDnsUpdate::SetCustom(servers))
        }
        other => Err(format!("unknown proxy_dns_mode `{other}`")),
    }
}

fn enrich_policy_groups_multihop(
    groups: &mut [PolicyGroupData],
    global_target: Option<&str>,
    benchmarks: &CachedBenchmarks,
    now: u64,
) {
    let group_targets: BTreeMap<String, Option<String>> = groups
        .iter()
        .map(|g| (g.name.clone(), g.current.clone()))
        .collect();
    let resolve_target = |start: &str| -> (Option<u64>, Option<u64>, Option<String>) {
        let mut current = start;
        let mut visited = BTreeSet::new();
        while visited.insert(current.to_owned()) {
            if current == manis_profile::MANIS_GLOBAL_GROUP_NAME || current == "PROXY" {
                if let Some(target) = global_target {
                    current = target;
                    continue;
                }
                break;
            }
            if let Some(Some(next)) = group_targets.get(current) {
                current = next.as_str();
                continue;
            }
            break;
        }
        if matches!(current, "DIRECT" | "REJECT") {
            return (None, None, None);
        }
        let (ms, ts) = benchmarks.latency_of(current);
        let ip = benchmarks.fresh_exit_ip(current, now);
        (ms, ts, ip)
    };

    for group in groups.iter_mut() {
        for cand in &mut group.candidates {
            if cand.kind == "policy_group" {
                let (ms, ts, ip) = resolve_target(&cand.name);
                if cand.latency_ms.is_none() {
                    cand.latency_ms = ms;
                }
                if cand.latency_measured_at_unix_secs.is_none() {
                    cand.latency_measured_at_unix_secs = ts;
                }
                if cand.exit_ip.is_none() {
                    cand.exit_ip = ip;
                }
            }
        }
        if let Some(target) = group.current.as_deref() {
            let (ms, ts, ip) = resolve_target(target);
            if group.latency_ms.is_none() {
                group.latency_ms = ms;
            }
            if group.latency_measured_at_unix_secs.is_none() {
                group.latency_measured_at_unix_secs = ts;
            }
            if group.exit_ip.is_none() {
                group.exit_ip = ip;
            }
        }
    }
}

/// Returns `(mtime, byte_len)` for `store_dir/config.jsonc` when present on disk.
#[must_use]
pub fn config_file_signature(store_dir: &Path) -> Option<(SystemTime, u64)> {
    read_config_signature(store_dir)
}

fn read_config_signature(store_dir: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(store_dir.join("config.jsonc")).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use manis_core::RoutingMode;

    use super::{
        ManisService, ManualRuleConditionInput, PortableConfigExportData, ServiceCommand,
        ServiceWorkspaceSnapshot,
    };
    use crate::config_jsonc;
    use crate::control_api::{ControlRequest, ExplainParams, SelectPolicyParams, protocol};
    use crate::local_state;

    fn temp_store(label: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "manis-service-test-{label}-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp store");
        dir
    }

    const PORTABLE_FIXTURE: &str = r#"{
  "format": "manis-config-v2",
  "routing": { "mode": "rule" },
  "groups": [
    { "id": "policy-1", "name": "AI Platforms", "strategy": "manual" }
  ],
  "rules": [
    {
      "type": "local",
      "id": "local-rule-1",
      "name": "Dev Hosts",
      "target": "AI Platforms",
      "enabled": true,
      "items": [
        { "conditions": [{ "kind": "host-suffix", "parameter": "openai.com" }] }
      ]
    },
    {
      "type": "manual",
      "items": [
        { "target": "DIRECT", "conditions": [{ "kind": "host-suffix", "parameter": "example.org" }] }
      ]
    }
  ],
  "final": "AI Platforms"
}"#;

    #[test]
    fn service_persists_portable_config_and_device_state_separately_and_notifies() {
        let dir = temp_store("roundtrip");
        let mut service = ManisService::open(dir.clone()).expect("open empty service");
        let revisions = service.subscribe();
        assert_eq!(service.revision(), 1);

        // 1. Import portable config.
        let imported = service.dispatch_command(ServiceCommand::ImportPortableConfig {
            content: PORTABLE_FIXTURE.to_owned(),
        });
        assert!(imported.ok, "{imported:?}");
        let rev1 = revisions.try_recv().expect("import revision");
        assert!(rev1 > 1);

        // 2. Select policy node -> must persist to local-state.json and NOT pollute config.jsonc.
        let selected =
            service.handle_control_request(ControlRequest::SelectPolicy(SelectPolicyParams {
                group: "AI Platforms".to_owned(),
                node: "US-01".to_owned(),
            }));
        assert!(selected.ok, "{selected:?}");
        let rev2 = revisions.try_recv().expect("select revision");
        assert!(rev2 > rev1);

        let raw_config = config_jsonc::read_source(&dir).expect("read config.jsonc");
        assert!(
            !raw_config.contains("nodeSelections"),
            "portable config.jsonc must not contain device-local nodeSelections"
        );
        let local_doc = local_state::load(&dir).expect("load local-state.json");
        assert_eq!(
            local_doc
                .node_selections
                .policies
                .get("AI Platforms")
                .map(String::as_str),
            Some("US-01")
        );

        // 3. Upsert compound AND manual rule and reorder pipeline.
        let upserted = service.dispatch_command(ServiceCommand::UpsertManualRule {
            index: None,
            conditions: vec![
                ManualRuleConditionInput {
                    kind: "process-name".to_owned(),
                    parameter: "claude".to_owned(),
                },
                ManualRuleConditionInput {
                    kind: "host-suffix".to_owned(),
                    parameter: "anthropic.com".to_owned(),
                },
            ],
            target: "AI Platforms".to_owned(),
            enabled: true,
        });
        assert!(upserted.ok, "{upserted:?}");

        let reordered = service.dispatch_command(ServiceCommand::ReorderRulePipeline {
            order: vec!["manual".to_owned(), "local-rule-1".to_owned()],
        });
        assert!(reordered.ok, "{reordered:?}");

        // 4. Explain route traces through compound rule -> AI Platforms -> US-01.
        let explained = service.handle_control_request(ControlRequest::Explain(ExplainParams {
            target: "api.anthropic.com".to_owned(),
            process: Some("claude".to_owned()),
            process_path: None,
            port: Some(443),
        }));
        assert!(explained.ok, "{explained:?}");
        let explain_data: protocol::ExplainData =
            serde_json::from_value(explained.data.expect("explain data")).expect("decode");
        assert_eq!(explain_data.target_policy, "AI Platforms");
        assert_eq!(explain_data.resolved_exit.as_deref(), Some("US-01"));

        // 5. Switch routing mode & export portable config via JSON dispatcher.
        let mode_json = service.dispatch_json(
            r#"{"command":"control","params":{"method":"set_routing_mode","params":{"mode":"global"}}}"#,
        );
        let mode_resp: crate::control_api::ControlResponse =
            serde_json::from_str(&mode_json).expect("decode mode response");
        assert!(mode_resp.ok, "{mode_resp:?}");

        let exported = service.dispatch_command(ServiceCommand::ExportPortableConfig);
        assert!(exported.ok, "{exported:?}");
        let export_data: PortableConfigExportData =
            serde_json::from_value(exported.data.expect("export data")).expect("decode export");
        assert_eq!(export_data.format, config_jsonc::CONFIG_FORMAT);
        assert!(export_data.content.contains("anthropic.com"));

        // 6. Re-open from disk and verify full restoration.
        let reopened = ManisService::open(dir.clone()).expect("reopen service");
        assert_eq!(reopened.routing_mode(), RoutingMode::Global);
        let snap: ServiceWorkspaceSnapshot = reopened.snapshot();
        assert_eq!(snap.status.routing_mode, "global");
        assert_eq!(snap.policies.groups.len(), 1);
        assert_eq!(snap.policies.groups[0].current.as_deref(), Some("US-01"));

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }

    #[test]
    fn service_crud_and_android_render_round_trip() {
        let dir = temp_store("crud-android");
        let data_dir = dir.join("mihomo-runtime");
        fs::create_dir_all(&data_dir).expect("create runtime dir");
        let mut service = ManisService::open(dir.clone()).expect("open service");

        let sub = service.dispatch_command(ServiceCommand::UpsertSubscription {
            id: None,
            name: "Primary".to_owned(),
            url: "https://sub.example.invalid/feed?token=secret-token".to_owned(),
            enabled: true,
            proxy_dns_mode: None,
            proxy_dns_urls: Vec::new(),
        });
        assert!(sub.ok, "{sub:?}");
        let snap: ServiceWorkspaceSnapshot =
            serde_json::from_value(sub.data.expect("sub snapshot")).expect("decode snapshot");
        assert_eq!(snap.config.subscriptions.len(), 1);
        assert!(
            snap.config.subscriptions[0]
                .url_host
                .as_deref()
                .is_none_or(|host| !host.contains("secret-token")),
            "redacted snapshot must never leak subscription tokens"
        );

        let group = service.dispatch_command(ServiceCommand::UpsertPolicyGroup {
            id: None,
            name: "Streaming".to_owned(),
            strategy: "manual".to_owned(),
            icon: Some("globe".to_owned()),
            test_interval_secs: None,
            switch_tolerance_ms: None,
            matcher_kind: "all".to_owned(),
            name_filter: None,
            members: Vec::new(),
        });
        assert!(group.ok, "{group:?}");

        let local = service.dispatch_command(ServiceCommand::UpsertLocalRuleGroup {
            id: None,
            name: "Video".to_owned(),
            target_policy: "Streaming".to_owned(),
            enabled: true,
            rules: vec![super::LocalRuleItemInput {
                conditions: vec![ManualRuleConditionInput {
                    kind: "host-suffix".to_owned(),
                    parameter: "netflix.com".to_owned(),
                }],
                enabled: true,
            }],
        });
        assert!(local.ok, "{local:?}");

        let fallback = service.dispatch_command(ServiceCommand::SetFallbackPolicy {
            target: "Streaming".to_owned(),
        });
        assert!(fallback.ok, "{fallback:?}");

        let rendered = service.dispatch_command(ServiceCommand::RenderAndroidConfig {
            data_dir: data_dir.to_string_lossy().into_owned(),
            tun_fd: 3,
            system_dns: vec!["1.1.1.1".to_owned()],
        });
        assert!(rendered.ok, "{rendered:?}");
        let android: super::AndroidRenderedConfigData =
            serde_json::from_value(rendered.data.expect("android render data")).expect("decode");
        assert!(android.yaml.contains("file-descriptor: 3"));
        assert!(android.yaml.contains("Streaming"));
        assert!(android.yaml.contains("netflix.com"));
        assert_eq!(android.providers, 1);

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }

    #[test]
    fn offline_policies_populate_enabled_single_node_candidates() {
        let dir = temp_store("offline-candidates");
        let mut service = ManisService::open(dir.clone()).expect("open service");

        let jp = service.dispatch_command(ServiceCommand::UpsertSingleNode {
            id: None,
            name: "Tokyo-01".to_owned(),
            link: "vless://11111111-1111-1111-1111-111111111111@jp.example.invalid:443?security=tls&sni=jp.example.invalid#Tokyo-01".to_owned(),
            enabled: true,
        });
        assert!(jp.ok, "{jp:?}");

        let us = service.dispatch_command(ServiceCommand::UpsertSingleNode {
            id: None,
            name: "US-West".to_owned(),
            link: "vless://22222222-2222-2222-2222-222222222222@us.example.invalid:443?security=tls&sni=us.example.invalid#US-West".to_owned(),
            enabled: true,
        });
        assert!(us.ok, "{us:?}");

        let disabled = service.dispatch_command(ServiceCommand::UpsertSingleNode {
            id: None,
            name: "Tokyo-Disabled".to_owned(),
            link: "vless://33333333-3333-3333-3333-333333333333@jp2.example.invalid:443?security=tls&sni=jp2.example.invalid#Tokyo-Disabled".to_owned(),
            enabled: false,
        });
        assert!(disabled.ok, "{disabled:?}");

        let all_group = service.dispatch_command(ServiceCommand::UpsertPolicyGroup {
            id: None,
            name: "All Nodes".to_owned(),
            strategy: "manual".to_owned(),
            icon: None,
            test_interval_secs: None,
            switch_tolerance_ms: None,
            matcher_kind: "all".to_owned(),
            name_filter: None,
            members: Vec::new(),
        });
        assert!(all_group.ok, "{all_group:?}");

        let jp_group = service.dispatch_command(ServiceCommand::UpsertPolicyGroup {
            id: None,
            name: "Japan".to_owned(),
            strategy: "manual".to_owned(),
            icon: None,
            test_interval_secs: None,
            switch_tolerance_ms: None,
            matcher_kind: "name_contains".to_owned(),
            name_filter: Some("tokyo".to_owned()),
            members: Vec::new(),
        });
        assert!(jp_group.ok, "{jp_group:?}");

        let snap = service.snapshot();
        let all = snap
            .policies
            .groups
            .iter()
            .find(|g| g.name == "All Nodes")
            .expect("All Nodes group");
        let all_names: Vec<&str> = all.candidates.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(all_names, vec!["Tokyo-01", "US-West"]);

        let japan = snap
            .policies
            .groups
            .iter()
            .find(|g| g.name == "Japan")
            .expect("Japan group");
        let japan_names: Vec<&str> = japan.candidates.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(japan_names, vec!["Tokyo-01"]);

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }

    #[test]
    fn cached_subscription_provider_and_benchmarks_populate_node_sources_and_global_exit() {
        let dir = temp_store("cached-sub-sources");
        let mut service = ManisService::open(dir.clone()).expect("open service");

        let sub = service.dispatch_command(ServiceCommand::UpsertSubscription {
            id: None,
            name: "Main Relay".to_owned(),
            url: "https://sub.example.invalid/feed?token=topsecret".to_owned(),
            enabled: true,
            proxy_dns_mode: None,
            proxy_dns_urls: Vec::new(),
        });
        assert!(sub.ok, "{sub:?}");

        let group = service.dispatch_command(ServiceCommand::UpsertPolicyGroup {
            id: None,
            name: "Hong Kong".to_owned(),
            strategy: "manual".to_owned(),
            icon: None,
            test_interval_secs: None,
            switch_tolerance_ms: None,
            matcher_kind: "name_contains".to_owned(),
            name_filter: Some("香港".to_owned()),
            members: Vec::new(),
        });
        assert!(group.ok, "{group:?}");

        let providers_dir = dir.join("mihomo").join("proxy_providers");
        fs::create_dir_all(&providers_dir).expect("create proxy_providers");
        fs::write(
            providers_dir.join("subscription-1.yaml"),
            "proxies:\n  - name: '剩余流量: 99 GB'\n    type: ss\n    server: 127.0.0.1\n    port: 80\n    password: hidden\n  - name: '香港 IEPL 01'\n    type: trojan\n    server: hk.example.invalid\n    port: 443\n    password: hidden\n  - name: '日本东京 01'\n    type: vless\n    server: jp.example.invalid\n    port: 443\n",
        )
        .expect("write cached provider");

        let cache_dir = dir.join("cache");
        fs::create_dir_all(&cache_dir).expect("create cache dir");
        fs::write(
            cache_dir.join("benchmarks.state"),
            r#"{"version":1,"benchmarks":{},"node_latencies":{"香港 IEPL 01":{"delay_ms":42,"measured_at_epoch_secs":1700000000}}}"#,
        )
        .expect("write benchmarks state");

        let snap = service.snapshot();
        assert_eq!(snap.node_sources.len(), 1);
        assert_eq!(snap.node_sources[0].name, "Main Relay");
        assert_eq!(snap.node_sources[0].nodes.len(), 3);
        let hk_node = snap.node_sources[0]
            .nodes
            .iter()
            .find(|n| n.name == "香港 IEPL 01")
            .expect("hk node");
        assert_eq!(hk_node.region, "HK");
        assert_eq!(hk_node.protocol, "Trojan");
        assert_eq!(hk_node.latency_ms, Some(42));
        let sub_id = hk_node.source_id.clone();

        // Offline policy group matches cached subscription nodes (excluding loopback placeholders).
        let hk_group = snap
            .policies
            .groups
            .iter()
            .find(|g| g.name == "Hong Kong")
            .expect("Hong Kong group");
        assert_eq!(hk_group.candidates.len(), 1);
        assert_eq!(hk_group.candidates[0].name, "香港 IEPL 01");
        assert_eq!(hk_group.candidates[0].latency_ms, Some(42));

        // Selecting global exit persists to local-state.json without polluting config.jsonc.
        let sel = service.dispatch_command(ServiceCommand::SelectGlobalNode {
            source_id: sub_id,
            node_name: "香港 IEPL 01".to_owned(),
        });
        assert!(sel.ok, "{sel:?}");
        let snap_after = service.snapshot();
        assert_eq!(
            snap_after.policies.global_target.as_deref(),
            Some("香港 IEPL 01")
        );
        assert!(
            snap_after.node_sources[0]
                .nodes
                .iter()
                .find(|n| n.name == "香港 IEPL 01")
                .expect("hk node")
                .selected_global
        );
        let raw_cfg = config_jsonc::read_source(&dir).expect("read config.jsonc");
        assert!(!raw_cfg.contains("nodeSelections"));

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }

    #[test]
    fn startup_prefs_source_toggles_and_in_place_rule_details_work() {
        let dir = temp_store("parity-commands");
        let mut service = ManisService::open(dir.clone()).expect("open service");

        let startup = service.dispatch_command(ServiceCommand::SetStartupPreferences {
            launch_at_login: Some(false),
            auto_connect: Some(false),
        });
        assert!(startup.ok, "{startup:?}");
        let snap = service.snapshot();
        assert!(!snap.startup.launch_at_login);
        assert!(!snap.startup.auto_connect);

        let sub = service.dispatch_command(ServiceCommand::UpsertSubscription {
            id: None,
            name: "ToggleSub".to_owned(),
            url: "https://sub.example.invalid/feed".to_owned(),
            enabled: true,
            proxy_dns_mode: None,
            proxy_dns_urls: Vec::new(),
        });
        assert!(sub.ok, "{sub:?}");
        let sub_id = service.snapshot().config.subscriptions[0].id.clone();
        let toggled = service.dispatch_command(ServiceCommand::ToggleSubscription {
            id: sub_id,
            enabled: false,
        });
        assert!(toggled.ok, "{toggled:?}");
        assert!(!service.snapshot().config.subscriptions[0].enabled);

        let rule = service.dispatch_command(ServiceCommand::UpsertManualRule {
            index: None,
            conditions: vec![ManualRuleConditionInput {
                kind: "host-suffix".to_owned(),
                parameter: "example.com".to_owned(),
            }],
            target: "DIRECT".to_owned(),
            enabled: true,
        });
        assert!(rule.ok, "{rule:?}");
        let rule_idx = service.snapshot().rules.manual_rules[0].index;
        let rtoggled = service.dispatch_command(ServiceCommand::ToggleManualRule {
            index: rule_idx,
            enabled: false,
        });
        assert!(rtoggled.ok, "{rtoggled:?}");
        assert!(!service.snapshot().rules.manual_rules[0].enabled);

        let local = service.dispatch_command(ServiceCommand::UpsertLocalRuleGroup {
            id: None,
            name: "Corp".to_owned(),
            target_policy: "DIRECT".to_owned(),
            enabled: true,
            rules: vec![super::LocalRuleItemInput {
                conditions: vec![ManualRuleConditionInput {
                    kind: "host-suffix".to_owned(),
                    parameter: "corp.internal".to_owned(),
                }],
                enabled: true,
            }],
        });
        assert!(local.ok, "{local:?}");
        let snap2 = service.snapshot();
        assert_eq!(snap2.rules.local_groups.len(), 1);
        assert_eq!(snap2.rules.local_groups[0].rules.len(), 1);
        assert!(
            snap2.rules.local_groups[0].rules[0]
                .match_expression
                .contains("corp.internal")
        );

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }

    #[test]
    fn subscription_per_source_proxy_dns_persists_redacts_and_resets() {
        let dir = temp_store("sub-proxy-dns");
        let mut service = ManisService::open(dir.clone()).expect("open service");

        let created = service.dispatch_command(ServiceCommand::UpsertSubscription {
            id: None,
            name: "Airport A".to_owned(),
            url: "https://sub.example.invalid/feed?token=topsecret".to_owned(),
            enabled: true,
            proxy_dns_mode: None,
            proxy_dns_urls: Vec::new(),
        });
        assert!(created.ok, "{created:?}");
        let sub_id = service.snapshot().config.subscriptions[0].id.clone();

        // Update name and set manual per-subscription DoH without re-entering the secret URL.
        let updated = service.dispatch_command(ServiceCommand::UpsertSubscription {
            id: Some(sub_id.clone()),
            name: "Airport A Renamed".to_owned(),
            url: String::new(),
            enabled: true,
            proxy_dns_mode: Some("custom".to_owned()),
            proxy_dns_urls: vec![
                "https://20.247.42.211:36290/dns-query/clash?site=secret-site".to_owned(),
                "https://223.5.5.5/dns-query".to_owned(),
            ],
        });
        assert!(updated.ok, "{updated:?}");

        let snap = service.snapshot();
        assert_eq!(snap.config.subscriptions[0].name, "Airport A Renamed");
        assert!(snap.config.subscriptions[0].custom_proxy_dns);
        assert_eq!(snap.config.subscriptions[0].proxy_dns_count, 2);
        assert_eq!(
            snap.config.subscriptions[0].proxy_dns_hosts,
            vec!["20.247.42.211".to_owned(), "223.5.5.5".to_owned()]
        );
        assert_eq!(snap.subscription_dns.len(), 1);
        assert!(snap.subscription_dns[0].custom);
        assert_eq!(snap.subscription_dns[0].urls.len(), 2);

        // Agent-facing ConfigSummary MUST redact query tokens in both subscription URL & DoH hosts.
        let cfg_resp = service.handle_control_request(ControlRequest::ConfigSummary);
        assert!(cfg_resp.ok, "{cfg_resp:?}");
        let cfg_json = serde_json::to_string(&cfg_resp.data).expect("serialize config show");
        assert!(!cfg_json.contains("topsecret"));
        assert!(!cfg_json.contains("secret-site"));

        // Portable config.jsonc persists customProxyDns + proxyDns on the subscription record.
        let raw_cfg = config_jsonc::read_source(&dir).expect("read config.jsonc");
        assert!(raw_cfg.contains("\"customProxyDns\": true"));
        assert!(raw_cfg.contains("https://223.5.5.5/dns-query"));

        // Resetting back to automatic clears customProxyDns & omits it from config.jsonc.
        let reset = service.dispatch_command(ServiceCommand::UpsertSubscription {
            id: Some(sub_id),
            name: "Airport A Renamed".to_owned(),
            url: String::new(),
            enabled: true,
            proxy_dns_mode: Some("auto".to_owned()),
            proxy_dns_urls: Vec::new(),
        });
        assert!(reset.ok, "{reset:?}");
        let snap_auto = service.snapshot();
        assert!(!snap_auto.config.subscriptions[0].custom_proxy_dns);
        assert_eq!(snap_auto.config.subscriptions[0].proxy_dns_count, 0);
        let raw_auto = config_jsonc::read_source(&dir).expect("read config.jsonc after reset");
        assert!(!raw_auto.contains("customProxyDns"));

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }

    fn upsert_explicit(
        service: &mut ManisService,
        id: Option<String>,
        name: &str,
        strategy: &str,
        icon: Option<&str>,
        latency_tuning: Option<(u32, u16)>,
        members: &[(&str, &str)],
    ) -> super::ControlResponse {
        service.dispatch_command(ServiceCommand::UpsertPolicyGroup {
            id,
            name: name.to_owned(),
            strategy: strategy.to_owned(),
            icon: icon.map(str::to_owned),
            test_interval_secs: latency_tuning.map(|(interval, _)| interval),
            switch_tolerance_ms: latency_tuning.map(|(_, tolerance)| tolerance),
            matcher_kind: "explicit".to_owned(),
            name_filter: None,
            members: members
                .iter()
                .map(|(source_id, node_name)| super::PolicyMemberInput {
                    source_id: (*source_id).to_owned(),
                    node_name: (*node_name).to_owned(),
                })
                .collect(),
        })
    }

    #[test]
    fn managed_policy_summary_preserves_icon_and_explicit_members() {
        let dir = temp_store("policy-summary");
        let mut service = ManisService::open(dir.clone()).expect("open service");

        let saved = upsert_explicit(
            &mut service,
            None,
            "AI Platforms",
            "manual",
            Some("bolt"),
            None,
            &[("source-1", "US-01"), ("builtin", "DIRECT")],
        );
        assert!(saved.ok, "{saved:?}");
        let group = service
            .snapshot()
            .managed_policies
            .into_iter()
            .find(|g| g.name == "AI Platforms")
            .expect("managed policy present");
        assert_eq!(group.icon, "bolt");
        assert_eq!(group.matcher_kind, "explicit");
        assert!(
            group
                .members
                .iter()
                .any(|m| m.source_id == "subscription:source-1" && m.node_name == "US-01")
        );

        let policy_ref = format!("policy:{}", group.id);
        let final_group = upsert_explicit(
            &mut service,
            None,
            "Final",
            "latency",
            None,
            Some((300, 80)),
            &[
                (&policy_ref, "AI Platforms"),
                ("builtin", "DIRECT"),
                ("builtin", "PROXY"),
            ],
        );
        assert!(final_group.ok, "{final_group:?}");
        let final_summary = service
            .snapshot()
            .managed_policies
            .into_iter()
            .find(|g| g.name == "Final")
            .expect("Final policy present");
        assert_eq!(
            (
                final_summary.test_interval_secs,
                final_summary.switch_tolerance_ms
            ),
            (300, 80)
        );
        assert_eq!(final_summary.members.len(), 3);

        let renamed = upsert_explicit(
            &mut service,
            Some(group.id.clone()),
            "AI Renamed",
            "manual",
            None,
            None,
            &[("builtin", "DIRECT")],
        );
        assert!(renamed.ok, "{renamed:?}");
        let snap3 = service.snapshot();
        let renamed_summary = snap3
            .managed_policies
            .iter()
            .find(|g| g.id == group.id)
            .expect("renamed");
        assert_eq!(renamed_summary.icon, "bolt");
        let final_after = snap3
            .managed_policies
            .iter()
            .find(|g| g.id == final_summary.id)
            .expect("Final");
        assert!(
            final_after
                .members
                .iter()
                .any(|m| m.source_id == policy_ref && m.node_name == "AI Renamed")
        );

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }

    #[test]
    fn upsert_policy_group_rejects_cycles_and_invalid_inputs() {
        let dir = temp_store("policy-validation");
        let mut service = ManisService::open(dir.clone()).expect("open service");

        let a = service.dispatch_command(ServiceCommand::UpsertPolicyGroup {
            id: None,
            name: "Group A".to_owned(),
            strategy: "manual".to_owned(),
            icon: None,
            test_interval_secs: None,
            switch_tolerance_ms: None,
            matcher_kind: "explicit".to_owned(),
            name_filter: None,
            members: vec![super::PolicyMemberInput {
                source_id: "builtin".to_owned(),
                node_name: "DIRECT".to_owned(),
            }],
        });
        assert!(a.ok, "{a:?}");
        let a_id = service.snapshot().managed_policies[0].id.clone();

        let b = service.dispatch_command(ServiceCommand::UpsertPolicyGroup {
            id: None,
            name: "Group B".to_owned(),
            strategy: "manual".to_owned(),
            icon: None,
            test_interval_secs: None,
            switch_tolerance_ms: None,
            matcher_kind: "explicit".to_owned(),
            name_filter: None,
            members: vec![super::PolicyMemberInput {
                source_id: format!("policy:{a_id}"),
                node_name: "Group A".to_owned(),
            }],
        });
        assert!(b.ok, "{b:?}");
        let b_id = service
            .snapshot()
            .managed_policies
            .iter()
            .find(|g| g.name == "Group B")
            .expect("Group B")
            .id
            .clone();

        let cyclic = service.dispatch_command(ServiceCommand::UpsertPolicyGroup {
            id: Some(a_id),
            name: "Group A".to_owned(),
            strategy: "manual".to_owned(),
            icon: None,
            test_interval_secs: None,
            switch_tolerance_ms: None,
            matcher_kind: "explicit".to_owned(),
            name_filter: None,
            members: vec![super::PolicyMemberInput {
                source_id: format!("policy:{b_id}"),
                node_name: "Group B".to_owned(),
            }],
        });
        assert_eq!(
            cyclic.error.as_ref().map(|e| e.code.as_str()),
            Some("cyclic_policy_reference")
        );

        for (name, matcher_kind, filter) in [
            ("Empty", "explicit", None),
            ("NoKw", "name_contains", Some("   ".to_owned())),
            ("Group B", "all", None),
            ("DIRECT", "all", None),
        ] {
            let resp = service.dispatch_command(ServiceCommand::UpsertPolicyGroup {
                id: None,
                name: name.to_owned(),
                strategy: "manual".to_owned(),
                icon: None,
                test_interval_secs: None,
                switch_tolerance_ms: None,
                matcher_kind: matcher_kind.to_owned(),
                name_filter: filter,
                members: Vec::new(),
            });
            assert!(!resp.ok, "expected failure for {name}/{matcher_kind}");
        }

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }

    #[test]
    fn edit_policy_group_member_and_retarget_manual_rule_work_and_guard_cycles() {
        let dir = temp_store("topo-member-retarget");
        let mut service = ManisService::open(dir.clone()).expect("open service");

        // Create two explicit groups: A (DIRECT) and B (DIRECT).
        let a_resp = service.dispatch_command(ServiceCommand::UpsertPolicyGroup {
            id: None,
            name: "Group A".to_owned(),
            strategy: "manual".to_owned(),
            icon: None,
            test_interval_secs: None,
            switch_tolerance_ms: None,
            matcher_kind: "explicit".to_owned(),
            name_filter: None,
            members: vec![super::PolicyMemberInput {
                source_id: "builtin".to_owned(),
                node_name: "DIRECT".to_owned(),
            }],
        });
        assert!(a_resp.ok);
        let b_resp = service.dispatch_command(ServiceCommand::UpsertPolicyGroup {
            id: None,
            name: "Group B".to_owned(),
            strategy: "manual".to_owned(),
            icon: None,
            test_interval_secs: None,
            switch_tolerance_ms: None,
            matcher_kind: "explicit".to_owned(),
            name_filter: None,
            members: vec![super::PolicyMemberInput {
                source_id: "builtin".to_owned(),
                node_name: "DIRECT".to_owned(),
            }],
        });
        assert!(b_resp.ok);

        let snap = service.snapshot();
        let a_id = snap
            .managed_policies
            .iter()
            .find(|g| g.name == "Group A")
            .expect("Group A")
            .id
            .clone();
        let b_id = snap
            .managed_policies
            .iter()
            .find(|g| g.name == "Group B")
            .expect("Group B")
            .id
            .clone();

        // Removing the sole member of Group A must fail cleanly.
        let remove_last = service.dispatch_command(ServiceCommand::EditPolicyGroupMember {
            policy_id: a_id.clone(),
            action: "remove".to_owned(),
            source_id: "builtin".to_owned(),
            node_name: "DIRECT".to_owned(),
        });
        assert_eq!(
            remove_last.error.as_ref().map(|e| e.code.as_str()),
            Some("policy_group_empty")
        );

        // Add Group B as a nested child of Group A.
        let add_b = service.dispatch_command(ServiceCommand::EditPolicyGroupMember {
            policy_id: a_id.clone(),
            action: "add".to_owned(),
            source_id: format!("policy:{b_id}"),
            node_name: "Group B".to_owned(),
        });
        assert!(add_b.ok, "add child policy failed: {:?}", add_b.error);

        // Adding Group A inside Group B must be rejected as cyclic.
        let cycle = service.dispatch_command(ServiceCommand::EditPolicyGroupMember {
            policy_id: b_id.clone(),
            action: "add".to_owned(),
            source_id: format!("policy:{a_id}"),
            node_name: "Group A".to_owned(),
        });
        assert_eq!(
            cycle.error.as_ref().map(|e| e.code.as_str()),
            Some("cyclic_policy_reference")
        );

        // Now remove Group B from Group A.
        let remove_b = service.dispatch_command(ServiceCommand::EditPolicyGroupMember {
            policy_id: a_id,
            action: "remove".to_owned(),
            source_id: format!("policy:{b_id}"),
            node_name: "Group B".to_owned(),
        });
        assert!(remove_b.ok);

        // Add a manual rule targeting Group A, then retarget it to Group B.
        let add_rule = service.dispatch_command(ServiceCommand::UpsertManualRule {
            index: None,
            conditions: vec![ManualRuleConditionInput {
                kind: "host-suffix".to_owned(),
                parameter: "openai.com".to_owned(),
            }],
            target: "Group A".to_owned(),
            enabled: true,
        });
        assert!(add_rule.ok);

        let retarget = service.dispatch_command(ServiceCommand::RetargetManualRule {
            index: 0,
            target_policy: "Group B".to_owned(),
        });
        assert!(retarget.ok, "retarget failed: {:?}", retarget.error);
        let updated_rules = service.snapshot().rules;
        assert_eq!(updated_rules.manual_rules[0].target_policy, "Group B");

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn record_benchmark_propagates_across_groups_and_reselects_auto_group() {
        let dir = temp_store("benchmark_propagation_and_auto_reselect");
        let mut service = ManisService::open(dir.clone()).expect("open service");

        // Configure an automatic (LowestLatency) group with 50ms switch tolerance.
        let mut auto_cfg = manis_core::ManagedPolicyGroup::new("policy-auto", "Auto Fast")
            .expect("managed policy");
        auto_cfg.strategy = manis_core::ManagedPolicyStrategy::LowestLatency;
        auto_cfg.matcher = manis_core::PolicyCandidateMatcher::All;
        auto_cfg.switch_tolerance_ms = 50;
        service.policy_groups = vec![auto_cfg];

        // Seed a live catalog with two policy groups sharing nodes Alpha and Beta, plus nested Final.
        let alpha = |ms: Option<u16>| manis_core::PolicyNode {
            id: manis_core::ProxyId::new("Alpha"),
            name: "Alpha".to_owned(),
            detail: "VLESS".to_owned(),
            kind: manis_core::PolicyCandidateKind::Node,
            provider: Some("Subscription 1".to_owned()),
            latency_ms: ms,
            alive: Some(true),
        };
        let beta = |ms: Option<u16>| manis_core::PolicyNode {
            id: manis_core::ProxyId::new("Beta"),
            name: "Beta".to_owned(),
            detail: "Trojan".to_owned(),
            kind: manis_core::PolicyCandidateKind::Node,
            provider: Some("Subscription 1".to_owned()),
            latency_ms: ms,
            alive: Some(true),
        };
        let catalog = manis_core::PolicyCatalog::try_new(vec![
            manis_core::PolicyGroup {
                id: manis_core::PolicyGroupId::new("Proxy"),
                name: "Proxy".to_owned(),
                kind: manis_core::PolicyGroupKind::Selector,
                target: Some("Alpha".to_owned()),
                nodes: vec![alpha(Some(200)), beta(Some(220))],
                rules: Vec::new(),
                rules_total: 0,
            },
            manis_core::PolicyGroup {
                id: manis_core::PolicyGroupId::new("Auto Fast"),
                name: "Auto Fast".to_owned(),
                kind: manis_core::PolicyGroupKind::UrlTest,
                target: Some("Alpha".to_owned()),
                nodes: vec![alpha(Some(200)), beta(Some(220))],
                rules: Vec::new(),
                rules_total: 0,
            },
            manis_core::PolicyGroup {
                id: manis_core::PolicyGroupId::new("Final"),
                name: "Final".to_owned(),
                kind: manis_core::PolicyGroupKind::Selector,
                target: Some("Proxy".to_owned()),
                nodes: vec![manis_core::PolicyNode {
                    id: manis_core::ProxyId::new("Proxy"),
                    name: "Proxy".to_owned(),
                    detail: "Selector".to_owned(),
                    kind: manis_core::PolicyCandidateKind::PolicyGroup,
                    provider: None,
                    latency_ms: None,
                    alive: None,
                }],
                rules: Vec::new(),
                rules_total: 0,
            },
        ])
        .expect("catalog");
        service.apply_catalog_snapshot(catalog);

        let ts = crate::node_sources::current_unix_secs();
        let res = service.dispatch_command(ServiceCommand::RecordBenchmarkResults {
            latencies: std::collections::BTreeMap::from([
                ("Alpha".to_owned(), Some(200)),
                ("Beta".to_owned(), Some(80)),
            ]),
            exit_ips: std::collections::BTreeMap::from([
                ("Alpha".to_owned(), "1.1.1.1".to_owned()),
                ("Beta".to_owned(), "8.8.8.8".to_owned()),
            ]),
            measured_at_unix_secs: ts,
        });
        assert!(res.ok);

        let snap = service.snapshot();
        // Both Proxy and Auto Fast reflect Beta = 80ms + timestamp + exit IP.
        let proxy = snap
            .policies
            .groups
            .iter()
            .find(|g| g.name == "Proxy")
            .expect("Proxy");
        let proxy_beta = proxy
            .candidates
            .iter()
            .find(|c| c.name == "Beta")
            .expect("Beta in Proxy");
        assert_eq!(proxy_beta.latency_ms, Some(80));
        assert_eq!(proxy_beta.latency_measured_at_unix_secs, Some(ts));
        assert_eq!(proxy_beta.exit_ip.as_deref(), Some("8.8.8.8"));

        // Auto Fast automatically switched from Alpha (200ms) to Beta (80ms) since 80 + 50 < 200.
        let auto_fast = snap
            .policies
            .groups
            .iter()
            .find(|g| g.name == "Auto Fast")
            .expect("Auto Fast");
        assert_eq!(auto_fast.current.as_deref(), Some("Beta"));
        assert_eq!(auto_fast.latency_ms, Some(80));
        assert_eq!(auto_fast.latency_measured_at_unix_secs, Some(ts));
        assert_eq!(auto_fast.exit_ip.as_deref(), Some("8.8.8.8"));

        // Nested Final -> Proxy -> Alpha inherits Alpha's latency, timestamp, and exit IP.
        let final_group = snap
            .policies
            .groups
            .iter()
            .find(|g| g.name == "Final")
            .expect("Final");
        assert_eq!(final_group.latency_ms, Some(200));
        assert_eq!(final_group.latency_measured_at_unix_secs, Some(ts));
        assert_eq!(final_group.exit_ip.as_deref(), Some("1.1.1.1"));

        // Updating Alpha to 60ms (within 50ms tolerance of Beta 80ms: 60 + 50 >= 80) keeps Beta.
        let res2 = service.dispatch_command(ServiceCommand::RecordBenchmarkResults {
            latencies: std::collections::BTreeMap::from([("Alpha".to_owned(), Some(60))]),
            exit_ips: std::collections::BTreeMap::new(),
            measured_at_unix_secs: ts + 5,
        });
        assert!(res2.ok);
        let auto_after_tol = service
            .snapshot()
            .policies
            .groups
            .into_iter()
            .find(|g| g.name == "Auto Fast")
            .expect("Auto Fast");
        assert_eq!(auto_after_tol.current.as_deref(), Some("Beta"));

        // Reloading a fresh ManisService restores persisted timestamps and exit IPs.
        let reopened = ManisService::open(dir.clone()).expect("reopen service");
        assert_eq!(
            reopened.benchmark_cache.latency_of("Beta"),
            (Some(80), Some(ts))
        );
        assert_eq!(
            reopened
                .benchmark_cache
                .fresh_exit_ip("Beta", ts + 10)
                .as_deref(),
            Some("8.8.8.8")
        );

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }

    #[test]
    fn reorder_policy_groups_persists_visual_order_offline_and_live() {
        let dir = temp_store("reorder-policy-groups");
        let g1 = manis_core::ManagedPolicyGroup::new("policy-1", "Proxy").expect("g1");
        let g2 = manis_core::ManagedPolicyGroup::new("policy-2", "Japan").expect("g2");
        let g3 = manis_core::ManagedPolicyGroup::new("policy-3", "USA").expect("g3");
        for g in [&g1, &g2, &g3] {
            crate::mihomo::save_managed_policy_in(&dir, g).expect("save policy");
        }
        let mut service = ManisService::open(dir.clone()).expect("open service");

        let initial_names: Vec<String> = service
            .snapshot()
            .policies
            .groups
            .into_iter()
            .map(|g| g.name)
            .collect();
        assert_eq!(initial_names, vec!["Proxy", "Japan", "USA"]);

        // Reorder to USA -> Proxy -> Japan.
        let resp = service.dispatch_command(ServiceCommand::ReorderPolicyGroups {
            order: vec![
                "policy-3".to_owned(),
                "policy-1".to_owned(),
                "policy-2".to_owned(),
            ],
        });
        assert!(resp.ok, "{resp:?}");

        let reordered_names: Vec<String> = service
            .snapshot()
            .policies
            .groups
            .into_iter()
            .map(|g| g.name)
            .collect();
        assert_eq!(reordered_names, vec!["USA", "Proxy", "Japan"]);

        // Even when a live catalog arrives in alphabetical/Mihomo order, build_live_policy_groups
        // preserves the user's visual policy group ordering.
        let make_live_group = |name: &str| manis_core::PolicyGroup {
            id: manis_core::PolicyGroupId::new(name),
            name: name.to_owned(),
            kind: manis_core::PolicyGroupKind::Selector,
            target: Some("DIRECT".to_owned()),
            nodes: vec![manis_core::PolicyNode {
                id: manis_core::ProxyId::new("DIRECT"),
                name: "DIRECT".to_owned(),
                detail: "DIRECT".to_owned(),
                kind: manis_core::PolicyCandidateKind::Node,
                provider: None,
                latency_ms: None,
                alive: Some(true),
            }],
            rules: Vec::new(),
            rules_total: 0,
        };
        let catalog = manis_core::PolicyCatalog::try_new(vec![
            make_live_group("Japan"),
            make_live_group("Proxy"),
            make_live_group("USA"),
            make_live_group("Unmanaged Extra"),
        ])
        .expect("catalog");
        service.apply_catalog_snapshot(catalog);

        let live_names: Vec<String> = service
            .snapshot()
            .policies
            .groups
            .into_iter()
            .map(|g| g.name)
            .collect();
        assert_eq!(live_names, vec!["USA", "Proxy", "Japan", "Unmanaged Extra"]);

        // Editing an existing policy group preserves its custom slot without re-sorting by ID.
        let mut g1_renamed = g1;
        g1_renamed.rename("Main Proxy").expect("rename");
        crate::mihomo::save_managed_policy_in(&dir, &g1_renamed).expect("save renamed");

        let reopened = ManisService::open(dir.clone()).expect("reopen service");
        let reopened_names: Vec<String> = reopened
            .snapshot()
            .policies
            .groups
            .into_iter()
            .map(|g| g.name)
            .collect();
        assert_eq!(reopened_names, vec!["USA", "Main Proxy", "Japan"]);

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn renamed_saved_single_node_compiles_for_explicit_policy_and_prunes_stale_selection() {
        let dir = temp_store("renamed-saved-single-node");
        let data_dir = dir.join("mihomo-runtime");
        fs::create_dir_all(&data_dir).expect("create runtime data dir");

        // Write a legacy config.jsonc where the single node has custom display name "东京GCP"
        // while its raw VLESS URL still has "#GCP-Tokyo-Reality".
        config_jsonc::update(&dir, |e| e.to_string(), |doc| {
            doc.nodes.push(config_jsonc::SingleNodeRecord {
                id: "saved-1".to_owned(),
                name: Some("233boy-tcp-66.98.118.202".to_owned()),
                url: "vless://00000000-0000-4000-8000-000000000001@66.98.118.202:443?security=tls#233boy-tcp-66.98.118.202".to_owned(),
                enabled: true,
            });
            doc.nodes.push(config_jsonc::SingleNodeRecord {
                id: "saved-2".to_owned(),
                name: Some("东京GCP".to_owned()),
                url: "vless://00000000-0000-4000-8000-000000000002@34.84.1.1:443?security=tls#GCP-Tokyo-Reality".to_owned(),
                enabled: true,
            });
            doc.groups.push(config_jsonc::PolicyGroupRecord {
                id: "policy-a1".to_owned(),
                name: "🤖 AI Platforms".to_owned(),
                strategy: "manual".to_owned(),
                icon: None,
                matcher: None,
                filter: None,
                members: vec![config_jsonc::PolicyMemberRecord {
                    from: "saved".to_owned(),
                    node: "233boy-tcp-66.98.118.202".to_owned(),
                }],
                interval: None,
                tolerance_ms: None,
            });
            Ok(())
        })
        .expect("seed legacy config.jsonc");

        let mut service = ManisService::open(dir.clone()).expect("open service");
        let select_old =
            service.handle_control_request(ControlRequest::SelectPolicy(SelectPolicyParams {
                group: "🤖 AI Platforms".to_owned(),
                node: "233boy-tcp-66.98.118.202".to_owned(),
            }));
        assert!(select_old.ok, "{select_old:?}");

        // Edit "🤖 AI Platforms" to select only "东京GCP" (custom name, mismatched legacy #fragment).
        let upsert_resp = service.dispatch_command(ServiceCommand::UpsertPolicyGroup {
            id: Some("policy-a1".to_owned()),
            name: "🤖 AI Platforms".to_owned(),
            strategy: "manual".to_owned(),
            icon: None,
            matcher_kind: "explicit".to_owned(),
            name_filter: None,
            members: vec![crate::node_sources::PolicyMemberInput {
                source_id: "saved".to_owned(),
                node_name: "东京GCP".to_owned(),
            }],
            test_interval_secs: None,
            switch_tolerance_ms: None,
        });
        assert!(upsert_resp.ok, "{upsert_resp:?}");

        // 1. Stale saved_target ("233boy-tcp-66.98.118.202") was reconciled to "东京GCP".
        assert_eq!(
            service.node_selections.policy_target("🤖 AI Platforms"),
            Some("东京GCP")
        );

        // 2. sync_single_node_provider_files rewrites the #fragment to "东京GCP".
        crate::mihomo::sync_single_node_provider_files(&dir, &data_dir)
            .expect("sync single node provider files");
        let provider_txt =
            fs::read_to_string(data_dir.join("single_nodes/saved-2.txt")).expect("read saved-2");
        let parsed = crate::subscription::SingleNodeSource::parse(provider_txt.trim())
            .expect("parse rewritten single node");
        assert_eq!(parsed.preview().name, "东京GCP");

        // 3. compile_saved_profile succeeds and binds "🤖 AI Platforms" to Single node 2.
        let compiled =
            crate::mihomo::compile_saved_profile(&dir, None).expect("compile saved profile");
        let ai_group = compiled
            .groups
            .iter()
            .find(|group| group.name.as_str() == "🤖 AI Platforms")
            .expect("compiled AI Platforms group");
        let manis_profile::PolicyGroupKind::Select { use_providers, .. } = &ai_group.kind else {
            panic!("expected Select policy group");
        };
        let provider_names: Vec<&str> = use_providers
            .iter()
            .map(manis_profile::Name::as_str)
            .collect();
        assert_eq!(provider_names, vec!["Single node 2"]);

        // 4. Stale saved_target is also pruned if a live catalog no longer contains it.
        service
            .node_selections
            .set_policy_target("🤖 AI Platforms", "233boy-tcp-66.98.118.202")
            .expect("seed stale target");
        let live_catalog = manis_core::PolicyCatalog::try_new(vec![manis_core::PolicyGroup {
            id: manis_core::PolicyGroupId::new("🤖 AI Platforms"),
            name: "🤖 AI Platforms".to_owned(),
            kind: manis_core::PolicyGroupKind::Selector,
            target: Some("东京GCP".to_owned()),
            nodes: vec![manis_core::PolicyNode {
                id: manis_core::ProxyId::new("东京GCP"),
                name: "东京GCP".to_owned(),
                detail: "VLESS".to_owned(),
                kind: manis_core::PolicyCandidateKind::Node,
                provider: Some("Single node 2".to_owned()),
                latency_ms: Some(80),
                alive: Some(true),
            }],
            rules: Vec::new(),
            rules_total: 0,
        }])
        .expect("live catalog");
        service.apply_catalog_snapshot(live_catalog);
        assert_eq!(
            service.node_selections.policy_target("🤖 AI Platforms"),
            None
        );

        // 5. Renaming "东京GCP" -> "东京直连" via UpsertSingleNode propagates to explicit groups.
        let rename_resp = service.dispatch_command(ServiceCommand::UpsertSingleNode {
            id: Some("saved-2".to_owned()),
            name: "东京直连".to_owned(),
            link: "vless://00000000-0000-4000-8000-000000000002@34.84.1.1:443?security=tls#GCP-Tokyo-Reality".to_owned(),
            enabled: true,
        });
        assert!(rename_resp.ok, "{rename_resp:?}");
        let ai_summary = service
            .snapshot()
            .managed_policies
            .into_iter()
            .find(|g| g.id == "policy-a1")
            .expect("ai policy summary");
        assert_eq!(ai_summary.members.len(), 1);
        assert_eq!(ai_summary.members[0].source_id, "saved");
        assert_eq!(ai_summary.members[0].node_name, "东京直连");

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }

    #[test]
    fn control_reload_reloads_valid_external_edit_and_rejects_malformed_jsonc_without_mutating() {
        let dir = temp_store("control-reload");
        let write_external = |content: &str| {
            let path = dir.join("config.jsonc");
            fs::write(&path, content).expect("write external config");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("chmod 0o600");
            }
        };

        let mut service = ManisService::open(dir.clone()).expect("open service");
        assert_eq!(service.routing_mode(), RoutingMode::Rule);
        let initial_rev = service.revision();

        // Simulate an external editor modifying config.jsonc on disk (mode -> global + single node).
        let updated_jsonc = r#"{
  // externally edited config
  "format": "manis-config-v2",
  "routing": { "mode": "global" },
  "nodes": [
    {
      "id": "saved-9",
      "name": "ExternalNode",
      "url": "vless://00000000-0000-4000-8000-000000000009@203.0.113.9:443?security=tls#ExternalNode",
      "enabled": true
    }
  ],
  "groups": [
    {
      "id": "policy-1",
      "name": "Proxy",
      "strategy": "manual"
    }
  ],
  "rules": [],
  "final": "Proxy"
}"#;
        write_external(updated_jsonc);

        let reload_resp = service.handle_control_request(ControlRequest::Reload);
        assert!(reload_resp.ok, "{reload_resp:?}");
        let reload_data: protocol::ReloadData =
            serde_json::from_value(reload_resp.data.expect("reload data")).expect("decode reload");
        assert!(reload_data.reloaded_store);
        assert_eq!(reload_data.single_nodes, 1);
        assert_eq!(reload_data.policy_groups, 1);
        assert_eq!(service.routing_mode(), RoutingMode::Global);
        assert!(service.revision() > initial_rev);

        // Corrupt config.jsonc on disk: Reload must fail with invalid_configuration and keep state.
        let rev_before_bad = service.revision();
        write_external("{ not valid jsonc !!!");
        let bad_resp = service.handle_control_request(ControlRequest::Reload);
        assert!(!bad_resp.ok);
        assert_eq!(
            bad_resp.error.as_ref().map(|e| e.code.as_str()),
            Some("invalid_configuration")
        );
        assert_eq!(service.routing_mode(), RoutingMode::Global);
        assert_eq!(service.revision(), rev_before_bad);

        // Writing a new valid external edit is also picked up automatically by ControlRequest::Policies.
        let second_edit = updated_jsonc.replace("\"global\"", "\"direct\"");
        write_external(&second_edit);
        let policies_resp = service.handle_control_request(ControlRequest::Policies);
        assert!(policies_resp.ok, "{policies_resp:?}");
        let policies_data: protocol::PoliciesData =
            serde_json::from_value(policies_resp.data.expect("policies data"))
                .expect("decode policies");
        assert_eq!(policies_data.routing_mode, "direct");

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }

    #[test]
    fn config_validate_and_single_node_sync_accept_reality_mlkem768() {
        let dir = temp_store("reality-mlkem768");
        let jsonc = r#"{
  "format": "manis-config-v2",
  "routing": { "mode": "rule" },
  "nodes": [
    {
      "id": "saved-1",
      "name": "Bandwagon",
      "url": "vless://00000000-0000-4000-8000-000000000001@198.51.100.7:443?encryption=none&flow=xtls-rprx-vision&security=reality&sni=cdn.example.invalid&fp=chrome&pbk=Qs24XU-ibEZ3LWDjGBITKdQvualLy0pi_PI0qoF79A8&sid=0123456789abcdef&type=tcp&support-x25519mlkem768=true#Bandwagon",
      "enabled": true
    },
    {
      "id": "saved-2",
      "name": "DefaultReality",
      "url": "vless://00000000-0000-4000-8000-000000000002@198.51.100.8:443?encryption=none&flow=xtls-rprx-vision&security=reality&sni=cdn.example.invalid&fp=chrome&pbk=Qs24XU-ibEZ3LWDjGBITKdQvualLy0pi_PI0qoF79A8&type=tcp#DefaultReality",
      "enabled": true
    },
    {
      "id": "saved-3",
      "name": "LegacyReality",
      "url": "vless://00000000-0000-4000-8000-000000000003@198.51.100.9:443?encryption=none&security=reality&sni=cdn.example.invalid&fp=chrome&pbk=Qs24XU-ibEZ3LWDjGBITKdQvualLy0pi_PI0qoF79A8&type=tcp&support-x25519mlkem768=false#LegacyReality",
      "enabled": true
    }
  ],
  "groups": [
    { "id": "policy-1", "name": "Proxy", "strategy": "manual" }
  ],
  "rules": [],
  "final": "Proxy"
}"#;
        let validate_resp = crate::control_api::validate_config(jsonc);
        assert!(validate_resp.ok, "{validate_resp:?}");
        let validated: protocol::ValidateConfigData =
            serde_json::from_value(validate_resp.data.expect("validate data"))
                .expect("decode validate");
        assert!(validated.valid);
        assert_eq!(validated.single_nodes, 3);

        let config_path = dir.join("config.jsonc");
        fs::write(&config_path, jsonc).expect("write config.jsonc");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&config_path, fs::Permissions::from_mode(0o600))
                .expect("chmod 0o600");
        }
        let service = ManisService::open(dir.clone()).expect("service opens mlkem768 config");
        assert_eq!(service.snapshot().config.single_nodes.len(), 3);

        let data_dir = dir.join("mihomo-runtime");
        fs::create_dir_all(&data_dir).expect("create runtime dir");
        crate::mihomo::sync_single_node_provider_files(&dir, &data_dir).expect("sync single nodes");
        let saved_1 =
            fs::read_to_string(data_dir.join("single_nodes/saved-1.txt")).expect("read saved-1");
        let saved_2 =
            fs::read_to_string(data_dir.join("single_nodes/saved-2.txt")).expect("read saved-2");
        let saved_3 =
            fs::read_to_string(data_dir.join("single_nodes/saved-3.txt")).expect("read saved-3");
        assert_eq!(saved_1.matches("support-x25519mlkem768").count(), 1);
        assert!(saved_1.contains("support-x25519mlkem768=true#Bandwagon"));
        assert!(saved_2.contains("support-x25519mlkem768=true#DefaultReality"));
        assert!(saved_3.contains("support-x25519mlkem768=false#LegacyReality"));

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }
}
