use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub(crate) const PROTOCOL_VERSION: u32 = 1;

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub(crate) enum ControlRequest {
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
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct EmptyToolParams {}

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct LogsFilter {
    /// Log origin filter: `"all"`, `"kernel"`, or `"app"` (default `"all"`).
    #[serde(default)]
    pub(crate) source: Option<String>,
    /// Severity filter: `"error"`, `"warn"`, `"info"`, or `"debug"`.
    #[serde(default)]
    pub(crate) level: Option<String>,
    /// Case-insensitive substring match against target host or message.
    #[serde(default)]
    pub(crate) host: Option<String>,
    /// Case-insensitive substring match against process name or message.
    #[serde(default)]
    pub(crate) process: Option<String>,
    /// Case-insensitive substring match against policy group or exit node.
    #[serde(default)]
    pub(crate) exit: Option<String>,
    /// General case-insensitive substring match.
    #[serde(default)]
    pub(crate) query: Option<String>,
    /// Maximum log entries to return (1..=500, default 50).
    #[serde(default)]
    pub(crate) limit: Option<usize>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct DnsQueryParams {
    /// Domain name to resolve (e.g. `clientservices.googleapis.com`).
    pub(crate) host: String,
    /// DNS record type (`A`, `AAAA`, `TXT`, `CNAME`, `HTTPS`; default `A`).
    #[serde(default)]
    pub(crate) record_type: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AuditRoutesParams {
    /// Optional case-insensitive process name substring filter (e.g. `Chrome`).
    #[serde(default)]
    pub(crate) process: Option<String>,
    /// Optional case-insensitive host or domain family filter (e.g. `google`).
    #[serde(default)]
    pub(crate) domain: Option<String>,
    /// Maximum host route rows to return (1..=300, default 60).
    #[serde(default)]
    pub(crate) limit: Option<usize>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrafficParams {
    /// Time window to aggregate: `today`, `24h`, `7d`, `30d`, `cycle`, or `all` (default `24h`).
    #[serde(default)]
    pub(crate) range: Option<String>,
    /// Primary ranking dimension: `node`, `app`, `rule`, or `domain` (default `node`).
    #[serde(default)]
    pub(crate) group_by: Option<String>,
    /// Optional exit node name to return its app cross-breakdown.
    #[serde(default)]
    pub(crate) node: Option<String>,
    /// Optional application name to return its exit-node cross-breakdown.
    #[serde(default)]
    pub(crate) app: Option<String>,
    /// Optional monthly billing reset day override (`1..=31`) when `range="cycle"`.
    #[serde(default)]
    pub(crate) reset_day: Option<u8>,
    /// Maximum ranking rows to return (1..=200, default 20).
    #[serde(default)]
    pub(crate) limit: Option<usize>,
    /// Whether to include hourly/daily time-series buckets (default `true`).
    #[serde(default)]
    pub(crate) include_series: Option<bool>,
    /// Whether to include `DIRECT` traffic in rankings and cross-breakdowns (default `true`).
    #[serde(default)]
    pub(crate) include_direct: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConnectionsFilter {
    /// Case-insensitive substring match against host or destination IP.
    #[serde(default)]
    pub(crate) host: Option<String>,
    /// Case-insensitive substring match against process name or path.
    #[serde(default)]
    pub(crate) process: Option<String>,
    /// Case-insensitive substring match against policy/exit chain.
    #[serde(default)]
    pub(crate) policy: Option<String>,
    /// Maximum connections to return (1..=500, default 50).
    #[serde(default)]
    pub(crate) limit: Option<usize>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExplainParams {
    /// Hostname (e.g. `api.openai.com`) or IP address (e.g. `8.133.123.137`).
    pub(crate) target: String,
    /// Optional process name (e.g. `agy`).
    #[serde(default)]
    pub(crate) process: Option<String>,
    /// Optional full executable path.
    #[serde(default)]
    pub(crate) process_path: Option<String>,
    /// Optional destination port (`1..=65535`).
    #[serde(default)]
    pub(crate) port: Option<u16>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SelectPolicyParams {
    /// Exact policy group name (e.g. `Proxy` or `🤖 AI Platforms`).
    pub(crate) group: String,
    /// Exact candidate node or sub-group name.
    pub(crate) node: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetRoutingModeParams {
    /// Target routing mode: `rule`, `global`, or `direct`.
    pub(crate) mode: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ValidateConfigParams {
    /// Full Manis JSONC configuration text to validate.
    pub(crate) content: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct ControlResponse {
    pub(crate) protocol_version: u32,
    pub(crate) ok: bool,
    pub(crate) source: ResponseSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) data: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<ControlError>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ResponseSource {
    LiveDaemon,
    OfflineStore,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct ControlError {
    pub(crate) code: String,
    pub(crate) message: String,
}

impl ControlResponse {
    pub(crate) fn ok<T: Serialize>(source: ResponseSource, data: &T) -> Self {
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

    pub(crate) fn err(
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
pub(crate) struct StatusData {
    pub(crate) app_version: String,
    pub(crate) core_version: Option<String>,
    pub(crate) controller_state: String,
    pub(crate) proxy_mode: String,
    pub(crate) routing_mode: String,
    pub(crate) active_connections: usize,
    pub(crate) upload_total_bytes: u64,
    pub(crate) download_total_bytes: u64,
    pub(crate) ui_memory_bytes: Option<u64>,
    pub(crate) kernel_memory_bytes: Option<u64>,
    pub(crate) policy_group_count: usize,
    pub(crate) custom_doh_enabled_count: usize,
    pub(crate) custom_doh_total_count: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct PoliciesData {
    pub(crate) routing_mode: String,
    pub(crate) global_target: Option<String>,
    pub(crate) groups: Vec<PolicyGroupData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct PolicyGroupData {
    pub(crate) name: String,
    pub(crate) strategy: String,
    pub(crate) allows_manual_selection: bool,
    pub(crate) current: Option<String>,
    pub(crate) saved_target: Option<String>,
    pub(crate) latency_ms: Option<u64>,
    pub(crate) candidates: Vec<PolicyCandidateData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct PolicyCandidateData {
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) latency_ms: Option<u64>,
    pub(crate) alive: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct ConnectionsData {
    pub(crate) total_active: usize,
    pub(crate) returned: usize,
    pub(crate) connections: Vec<ConnectionData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct ConnectionData {
    pub(crate) target: String,
    pub(crate) host: Option<String>,
    pub(crate) destination_ip: Option<String>,
    pub(crate) destination_port: Option<String>,
    pub(crate) network: Option<String>,
    pub(crate) process: Option<String>,
    pub(crate) process_path: Option<String>,
    pub(crate) rule: Option<String>,
    pub(crate) rule_payload: Option<String>,
    pub(crate) chains: Vec<String>,
    pub(crate) exit: Option<String>,
    pub(crate) upload_bytes: u64,
    pub(crate) download_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct RulesData {
    pub(crate) routing_mode: String,
    pub(crate) group_order: Vec<String>,
    pub(crate) manual_rules: Vec<ManualRuleData>,
    pub(crate) local_groups: Vec<LocalRuleGroupData>,
    pub(crate) remote_sources: Vec<RemoteRuleSourceData>,
    pub(crate) final_target: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct ManualRuleData {
    pub(crate) index: usize,
    pub(crate) enabled: bool,
    pub(crate) is_final: bool,
    pub(crate) match_expression: String,
    pub(crate) target_policy: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct LocalRuleGroupData {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) enabled: bool,
    pub(crate) target_policy: String,
    pub(crate) rule_count: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct RemoteRuleSourceData {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) enabled: bool,
    pub(crate) target_policy: String,
    pub(crate) rule_count: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct ExplainData {
    pub(crate) target: String,
    pub(crate) process: Option<String>,
    pub(crate) routing_mode: String,
    pub(crate) matched_source: String,
    pub(crate) matched_rule: String,
    pub(crate) target_policy: String,
    pub(crate) policy_chain: Vec<String>,
    pub(crate) resolved_exit: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) resolved_ips: Vec<String>,
    pub(crate) note: Option<String>,
    pub(crate) matching_live_connections: Vec<ConnectionData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) matching_recent_logs: Vec<LogEntryData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct SelectPolicyData {
    pub(crate) group: String,
    pub(crate) node: String,
    pub(crate) persisted: bool,
    pub(crate) applied_live: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct SetRoutingModeData {
    pub(crate) mode: String,
    pub(crate) persisted: bool,
    pub(crate) applied_live: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct ConfigSummaryData {
    pub(crate) redacted: bool,
    pub(crate) routing_mode: String,
    pub(crate) subscriptions: Vec<RedactedSubscriptionData>,
    pub(crate) single_nodes: Vec<RedactedSingleNodeData>,
    pub(crate) custom_proxy_dns: Vec<ProxyDnsEntryData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) tailscale: Option<RedactedTailscaleData>,
    pub(crate) policy_groups: Vec<String>,
    pub(crate) manual_rule_count: usize,
    pub(crate) local_rule_group_count: usize,
    pub(crate) remote_rule_source_count: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct RedactedTailscaleData {
    pub(crate) enabled: bool,
    pub(crate) hostname: String,
    pub(crate) has_auth_key: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) control_url: Option<String>,
    pub(crate) subnet_cidrs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) exit_node: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct RedactedSubscriptionData {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) enabled: bool,
    pub(crate) url_host: Option<String>,
    pub(crate) proxy_dns_count: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct RedactedSingleNodeData {
    pub(crate) id: String,
    pub(crate) name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct ProxyDnsEntryData {
    pub(crate) url: String,
    pub(crate) enabled: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct ValidateConfigData {
    pub(crate) valid: bool,
    pub(crate) subscriptions: usize,
    pub(crate) single_nodes: usize,
    pub(crate) policy_groups: usize,
    pub(crate) rule_sources: usize,
    pub(crate) manual_rules: usize,
    pub(crate) local_rule_groups: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct TrafficData {
    pub(crate) range: String,
    pub(crate) group_by: String,
    pub(crate) hourly_granularity: bool,
    pub(crate) record_domains: bool,
    pub(crate) include_direct: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) billing_reset_day: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cycle_start_date: Option<String>,
    pub(crate) totals: TrafficTotalsData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) current_rate: Option<TrafficRateData>,
    pub(crate) rankings: Vec<TrafficRankingRowData>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cross_dimension: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cross_target: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) cross_breakdown: Vec<TrafficRankingRowData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) series: Vec<TrafficSeriesPointData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct TrafficTotalsData {
    pub(crate) total_bytes: u64,
    pub(crate) download_bytes: u64,
    pub(crate) upload_bytes: u64,
    pub(crate) proxy_bytes: u64,
    pub(crate) proxy_download_bytes: u64,
    pub(crate) proxy_upload_bytes: u64,
    pub(crate) direct_bytes: u64,
    pub(crate) direct_download_bytes: u64,
    pub(crate) direct_upload_bytes: u64,
    pub(crate) unattributed_bytes: u64,
    pub(crate) attribution_bps: u16,
    pub(crate) connections: u64,
    pub(crate) rejected_connections: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct TrafficRateData {
    pub(crate) upload_bps: u64,
    pub(crate) download_bps: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct TrafficRankingRowData {
    pub(crate) key: String,
    pub(crate) total_bytes: u64,
    pub(crate) download_bytes: u64,
    pub(crate) upload_bytes: u64,
    pub(crate) connections: u64,
    pub(crate) share_bps: u16,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct TrafficSeriesPointData {
    pub(crate) slot_key: i64,
    pub(crate) label: String,
    pub(crate) total_bytes: u64,
    pub(crate) download_bytes: u64,
    pub(crate) upload_bytes: u64,
    pub(crate) proxy_bytes: u64,
    pub(crate) direct_bytes: u64,
    pub(crate) unattributed_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct LogsData {
    pub(crate) total_buffered: usize,
    pub(crate) returned: usize,
    pub(crate) entries: Vec<LogEntryData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct LogEntryData {
    pub(crate) source: String,
    pub(crate) sequence: u64,
    pub(crate) timestamp_ms: u64,
    pub(crate) level: String,
    pub(crate) message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) protocol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) process: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) target_host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) target_port: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) rule_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) rule_payload: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) policy_group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) exit: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct DnsQueryData {
    pub(crate) host: String,
    pub(crate) record_type: String,
    pub(crate) status: u16,
    pub(crate) ips: Vec<String>,
    pub(crate) contains_fake_ip: bool,
    pub(crate) answers: Vec<DnsAnswerData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct DnsAnswerData {
    pub(crate) name: String,
    pub(crate) record_type: u16,
    pub(crate) ttl: u32,
    pub(crate) data: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct AuditRoutesData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) process_filter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) domain_filter: Option<String>,
    pub(crate) total_observations: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) warnings: Vec<SplitRoutingWarningData>,
    pub(crate) process_summaries: Vec<ProcessRouteSummaryData>,
    pub(crate) hosts: Vec<HostRouteAuditData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct SplitRoutingWarningData {
    pub(crate) process: String,
    pub(crate) domain_family: String,
    pub(crate) exits: Vec<String>,
    pub(crate) sample_hosts: Vec<String>,
    pub(crate) detail: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct ProcessRouteSummaryData {
    pub(crate) process: String,
    pub(crate) total_observations: usize,
    pub(crate) exits: Vec<ExitCountData>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct ExitCountData {
    pub(crate) exit: String,
    pub(crate) count: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub(crate) struct HostRouteAuditData {
    pub(crate) process: String,
    pub(crate) host: String,
    pub(crate) domain_family: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) policy_group: Option<String>,
    pub(crate) exit: String,
    pub(crate) observations: usize,
    pub(crate) sources: Vec<String>,
}
