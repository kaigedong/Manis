use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum ControlRequest {
    Status,
    Policies,
    Connections(ConnectionsFilter),
    Logs(LogsFilter),
    DnsQuery(DnsQueryParams),
    AuditRoutes(AuditRoutesParams),
    Traffic(TrafficParams),
    Rules,
    Explain(ExplainParams),
    SelectPolicy(SelectPolicyParams),
    SetRoutingMode(SetRoutingModeParams),
    ConfigSummary,
    ValidateConfig(ValidateConfigParams),
    Reload,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EmptyToolParams {}

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LogsFilter {
    /// Log origin filter: `"all"`, `"kernel"`, or `"app"` (default `"all"`).
    #[serde(default)]
    pub source: Option<String>,
    /// Severity filter: `"error"`, `"warn"`, `"info"`, or `"debug"`.
    #[serde(default)]
    pub level: Option<String>,
    /// Case-insensitive substring match against target host or message.
    #[serde(default)]
    pub host: Option<String>,
    /// Case-insensitive substring match against process name or message.
    #[serde(default)]
    pub process: Option<String>,
    /// Case-insensitive substring match against policy group or exit node.
    #[serde(default)]
    pub exit: Option<String>,
    /// General case-insensitive substring match.
    #[serde(default)]
    pub query: Option<String>,
    /// Maximum log entries to return (1..=500, default 50).
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DnsQueryParams {
    /// Domain name to resolve (e.g. `clientservices.googleapis.com`).
    pub host: String,
    /// DNS record type (`A`, `AAAA`, `TXT`, `CNAME`, `HTTPS`; default `A`).
    #[serde(default)]
    pub record_type: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AuditRoutesParams {
    /// Optional case-insensitive process name substring filter (e.g. `Chrome`).
    #[serde(default)]
    pub process: Option<String>,
    /// Optional case-insensitive host or domain family filter (e.g. `google`).
    #[serde(default)]
    pub domain: Option<String>,
    /// Maximum host route rows to return (1..=300, default 60).
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrafficParams {
    /// Time window to aggregate: `today`, `24h`, `7d`, `30d`, `cycle`, or `all` (default `24h`).
    #[serde(default)]
    pub range: Option<String>,
    /// Primary ranking dimension: `node`, `app`, `rule`, or `domain` (default `node`).
    #[serde(default)]
    pub group_by: Option<String>,
    /// Optional exit node name to return its app cross-breakdown.
    #[serde(default)]
    pub node: Option<String>,
    /// Optional application name to return its exit-node cross-breakdown.
    #[serde(default)]
    pub app: Option<String>,
    /// Optional monthly billing reset day override (`1..=31`) when `range="cycle"`.
    #[serde(default)]
    pub reset_day: Option<u8>,
    /// Maximum ranking rows to return (1..=200, default 20).
    #[serde(default)]
    pub limit: Option<usize>,
    /// Whether to include hourly/daily time-series buckets (default `true`).
    #[serde(default)]
    pub include_series: Option<bool>,
    /// Whether to include `DIRECT` traffic in rankings and cross-breakdowns (default `true`).
    #[serde(default)]
    pub include_direct: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConnectionsFilter {
    /// Case-insensitive substring match against host or destination IP.
    #[serde(default)]
    pub host: Option<String>,
    /// Case-insensitive substring match against process name or path.
    #[serde(default)]
    pub process: Option<String>,
    /// Case-insensitive substring match against policy/exit chain.
    #[serde(default)]
    pub policy: Option<String>,
    /// Maximum connections to return (1..=500, default 50).
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExplainParams {
    /// Hostname (e.g. `api.openai.com`) or IP address (e.g. `8.133.123.137`).
    pub target: String,
    /// Optional process name (e.g. `agy`).
    #[serde(default)]
    pub process: Option<String>,
    /// Optional full executable path.
    #[serde(default)]
    pub process_path: Option<String>,
    /// Optional destination port (`1..=65535`).
    #[serde(default)]
    pub port: Option<u16>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectPolicyParams {
    /// Exact policy group name (e.g. `Proxy` or `🤖 AI Platforms`).
    pub group: String,
    /// Exact candidate node or sub-group name.
    pub node: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetRoutingModeParams {
    /// Target routing mode: `rule`, `global`, or `direct`.
    pub mode: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ValidateConfigParams {
    /// Full Manis JSONC configuration text to validate.
    pub content: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct ControlResponse {
    pub protocol_version: u32,
    pub ok: bool,
    pub source: ResponseSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ControlError>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ResponseSource {
    LiveDaemon,
    OfflineStore,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct ControlError {
    pub code: String,
    pub message: String,
}

impl ControlResponse {
    pub fn ok<T: Serialize>(source: ResponseSource, data: &T) -> Self {
        match serde_json::to_value(data) {
            Ok(value) => Self {
                protocol_version: PROTOCOL_VERSION,
                ok: true,
                source,
                data: Some(value),
                error: None,
            },
            Err(error) => Self::err(source, "serialization_failed", error.to_string()),
        }
    }

    pub fn err(
        source: ResponseSource,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            ok: false,
            source,
            data: None,
            error: Some(ControlError {
                code: code.into(),
                message: message.into(),
            }),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct StatusData {
    pub app_version: String,
    pub core_version: Option<String>,
    pub controller_state: String,
    pub proxy_mode: String,
    pub routing_mode: String,
    pub active_connections: usize,
    pub upload_total_bytes: u64,
    pub download_total_bytes: u64,
    pub ui_memory_bytes: Option<u64>,
    pub kernel_memory_bytes: Option<u64>,
    pub policy_group_count: usize,
    pub custom_doh_enabled_count: usize,
    pub custom_doh_total_count: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct PoliciesData {
    pub routing_mode: String,
    pub global_target: Option<String>,
    pub groups: Vec<PolicyGroupData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct PolicyGroupData {
    pub name: String,
    pub strategy: String,
    pub allows_manual_selection: bool,
    pub current: Option<String>,
    pub saved_target: Option<String>,
    pub latency_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_measured_at_unix_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_ip: Option<String>,
    pub candidates: Vec<PolicyCandidateData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct PolicyCandidateData {
    pub name: String,
    pub kind: String,
    pub latency_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_measured_at_unix_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    pub alive: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct ConnectionsData {
    pub total_active: usize,
    pub returned: usize,
    pub connections: Vec<ConnectionData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct ConnectionData {
    pub target: String,
    pub host: Option<String>,
    pub destination_ip: Option<String>,
    pub destination_port: Option<String>,
    pub network: Option<String>,
    pub process: Option<String>,
    pub process_path: Option<String>,
    pub rule: Option<String>,
    pub rule_payload: Option<String>,
    pub chains: Vec<String>,
    pub exit: Option<String>,
    pub upload_bytes: u64,
    pub download_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct RulesData {
    pub routing_mode: String,
    pub group_order: Vec<String>,
    pub manual_rules: Vec<ManualRuleData>,
    pub local_groups: Vec<LocalRuleGroupData>,
    pub remote_sources: Vec<RemoteRuleSourceData>,
    pub final_target: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct ManualRuleData {
    pub index: usize,
    pub enabled: bool,
    pub is_final: bool,
    pub match_expression: String,
    pub target_policy: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct LocalRuleGroupData {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub target_policy: String,
    pub rule_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<ManualRuleData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct RemoteRuleSourceData {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub target_policy: String,
    pub rule_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preview_rules: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct ExplainData {
    pub target: String,
    pub process: Option<String>,
    pub routing_mode: String,
    pub matched_source: String,
    pub matched_rule: String,
    pub target_policy: String,
    pub policy_chain: Vec<String>,
    pub resolved_exit: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resolved_ips: Vec<String>,
    pub note: Option<String>,
    pub matching_live_connections: Vec<ConnectionData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matching_recent_logs: Vec<LogEntryData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct SelectPolicyData {
    pub group: String,
    pub node: String,
    pub persisted: bool,
    pub applied_live: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct SetRoutingModeData {
    pub mode: String,
    pub persisted: bool,
    pub applied_live: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct ConfigSummaryData {
    pub redacted: bool,
    pub routing_mode: String,
    pub subscriptions: Vec<RedactedSubscriptionData>,
    pub single_nodes: Vec<RedactedSingleNodeData>,
    pub custom_proxy_dns: Vec<ProxyDnsEntryData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tailscale: Option<RedactedTailscaleData>,
    pub policy_groups: Vec<String>,
    pub manual_rule_count: usize,
    pub local_rule_group_count: usize,
    pub remote_rule_source_count: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct RedactedTailscaleData {
    pub enabled: bool,
    pub hostname: String,
    pub has_auth_key: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_url: Option<String>,
    pub subnet_cidrs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_node: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct RedactedSubscriptionData {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub url_host: Option<String>,
    pub proxy_dns_count: usize,
    #[serde(default)]
    pub custom_proxy_dns: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proxy_dns_hosts: Vec<String>,
}

const fn default_enabled_true() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct RedactedSingleNodeData {
    pub id: String,
    pub name: String,
    #[serde(default = "default_enabled_true")]
    pub enabled: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct ProxyDnsEntryData {
    pub url: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct ValidateConfigData {
    pub valid: bool,
    pub subscriptions: usize,
    pub single_nodes: usize,
    pub policy_groups: usize,
    pub rule_sources: usize,
    pub manual_rules: usize,
    pub local_rule_groups: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct TrafficData {
    pub range: String,
    pub group_by: String,
    pub hourly_granularity: bool,
    pub record_domains: bool,
    pub include_direct: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub billing_reset_day: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cycle_start_date: Option<String>,
    pub totals: TrafficTotalsData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_rate: Option<TrafficRateData>,
    pub rankings: Vec<TrafficRankingRowData>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cross_dimension: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cross_target: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cross_breakdown: Vec<TrafficRankingRowData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub series: Vec<TrafficSeriesPointData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct TrafficTotalsData {
    pub total_bytes: u64,
    pub download_bytes: u64,
    pub upload_bytes: u64,
    pub proxy_bytes: u64,
    pub proxy_download_bytes: u64,
    pub proxy_upload_bytes: u64,
    pub direct_bytes: u64,
    pub direct_download_bytes: u64,
    pub direct_upload_bytes: u64,
    pub unattributed_bytes: u64,
    pub attribution_bps: u16,
    pub connections: u64,
    pub rejected_connections: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct TrafficRateData {
    pub upload_bps: u64,
    pub download_bps: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct TrafficRankingRowData {
    pub key: String,
    pub total_bytes: u64,
    pub download_bytes: u64,
    pub upload_bytes: u64,
    pub connections: u64,
    pub share_bps: u16,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct TrafficSeriesPointData {
    pub slot_key: i64,
    pub label: String,
    pub total_bytes: u64,
    pub download_bytes: u64,
    pub upload_bytes: u64,
    pub proxy_bytes: u64,
    pub direct_bytes: u64,
    pub unattributed_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct LogsData {
    pub total_buffered: usize,
    pub returned: usize,
    pub entries: Vec<LogEntryData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct LogEntryData {
    pub source: String,
    pub sequence: u64,
    pub timestamp_ms: u64,
    pub level: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_port: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_payload: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct DnsQueryData {
    pub host: String,
    pub record_type: String,
    pub status: u16,
    pub ips: Vec<String>,
    pub contains_fake_ip: bool,
    pub answers: Vec<DnsAnswerData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct DnsAnswerData {
    pub name: String,
    pub record_type: u16,
    pub ttl: u32,
    pub data: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct AuditRoutesData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_filter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain_filter: Option<String>,
    pub total_observations: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<SplitRoutingWarningData>,
    pub process_summaries: Vec<ProcessRouteSummaryData>,
    pub hosts: Vec<HostRouteAuditData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct SplitRoutingWarningData {
    pub process: String,
    pub domain_family: String,
    pub exits: Vec<String>,
    pub sample_hosts: Vec<String>,
    pub detail: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct ProcessRouteSummaryData {
    pub process: String,
    pub total_observations: usize,
    pub exits: Vec<ExitCountData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct ExitCountData {
    pub exit: String,
    pub count: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct HostRouteAuditData {
    pub process: String,
    pub host: String,
    pub domain_family: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_group: Option<String>,
    pub exit: String,
    pub observations: usize,
    pub sources: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct ReloadData {
    pub reloaded_store: bool,
    pub applied_kernel: bool,
    pub proxy_mode: String,
    pub subscriptions: usize,
    pub single_nodes: usize,
    pub policy_groups: usize,
}
