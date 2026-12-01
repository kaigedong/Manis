//! Agent-facing runtime diagnostics: structured log querying, DNS inspection, and split-routing
//! audit across live connections and recent Mihomo kernel logs.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::IpAddr;

use manis_core::{extract_root_domain, normalize_app_name};
use manis_mihomo::{Connection, DnsQueryResponse};

use crate::app::logs::parse_mihomo_traffic_log;
use crate::diagnostics::UiLogEntry;
use crate::mihomo::KernelLogEntry;

use super::connection_to_data;
use super::protocol::{
    AuditRoutesData, AuditRoutesParams, DnsAnswerData, DnsQueryData, ExitCountData,
    HostRouteAuditData, LogEntryData, LogsData, LogsFilter, ProcessRouteSummaryData,
    SplitRoutingWarningData,
};

const DEFAULT_LOGS_LIMIT: usize = 50;
const MAX_LOGS_LIMIT: usize = 500;
const DEFAULT_AUDIT_LIMIT: usize = 60;
const MAX_AUDIT_LIMIT: usize = 300;

/// Merges kernel and UI diagnostic logs chronologically (newest first), parses Mihomo routing
/// lines into structured fields, and applies optional agent filters.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn filter_logs(
    kernel_logs: &VecDeque<KernelLogEntry>,
    ui_logs: &[UiLogEntry],
    filter: &LogsFilter,
) -> LogsData {
    let source_filter = filter
        .source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let include_kernel = !matches!(source_filter.as_deref(), Some("app" | "ui"));
    let include_ui = !matches!(source_filter.as_deref(), Some("kernel" | "mihomo"));

    let level_needle = normalize_needle(filter.level.as_deref());
    let host_needle = normalize_needle(filter.host.as_deref());
    let process_needle = normalize_needle(filter.process.as_deref());
    let exit_needle = normalize_needle(filter.exit.as_deref());
    let query_needle = normalize_needle(filter.query.as_deref());
    let limit = filter
        .limit
        .unwrap_or(DEFAULT_LOGS_LIMIT)
        .clamp(1, MAX_LOGS_LIMIT);

    let mut merged = Vec::with_capacity(kernel_logs.len() + ui_logs.len());
    if include_kernel {
        for entry in kernel_logs {
            merged.push(kernel_log_to_data(entry));
        }
    }
    if include_ui {
        for entry in ui_logs {
            merged.push(ui_log_to_data(entry));
        }
    }
    let total_buffered = merged.len();

    merged.sort_by(|left, right| {
        right
            .timestamp_ms
            .cmp(&left.timestamp_ms)
            .then_with(|| right.sequence.cmp(&left.sequence))
            .then_with(|| left.source.cmp(&right.source))
    });

    let entries: Vec<LogEntryData> = merged
        .into_iter()
        .filter(|entry| {
            log_matches_filter(
                entry,
                level_needle.as_deref(),
                host_needle.as_deref(),
                process_needle.as_deref(),
                exit_needle.as_deref(),
                query_needle.as_deref(),
            )
        })
        .take(limit)
        .collect();

    LogsData {
        total_buffered,
        returned: entries.len(),
        entries,
    }
}

/// Converts a Mihomo `/dns/query` response into a structured agent payload with Fake-IP detection.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn build_dns_query_data(
    host: &str,
    record_type: &str,
    response: &DnsQueryResponse,
) -> DnsQueryData {
    let ips = response.ip_answers();
    let contains_fake_ip = ips.iter().copied().any(is_fake_ip);
    DnsQueryData {
        host: host.trim().to_owned(),
        record_type: record_type.trim().to_ascii_uppercase(),
        status: response.status,
        ips: ips.into_iter().map(|ip| ip.to_string()).collect(),
        contains_fake_ip,
        answers: response
            .answers
            .iter()
            .map(|answer| DnsAnswerData {
                name: answer.name.clone(),
                record_type: answer.record_type,
                ttl: answer.ttl,
                data: answer.data.clone(),
            })
            .collect(),
    }
}

/// Audits observed routing across live connections and recent kernel logs, detecting split-routing
/// across multiple exits (e.g., `DIRECT` + proxy nodes) within the same process and domain family.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn audit_routes(
    connections: &[Connection],
    kernel_logs: &VecDeque<KernelLogEntry>,
    params: &AuditRoutesParams,
) -> AuditRoutesData {
    let process_needle = normalize_needle(params.process.as_deref());
    let domain_needle = normalize_needle(params.domain.as_deref());
    let limit = params
        .limit
        .unwrap_or(DEFAULT_AUDIT_LIMIT)
        .clamp(1, MAX_AUDIT_LIMIT);

    let mut observations = Vec::new();
    collect_live_observations(connections, &mut observations);
    collect_log_observations(kernel_logs, &mut observations);

    observations.retain(|obs| {
        let proc_ok = process_needle.as_deref().is_none_or(|needle| {
            obs.process.to_ascii_lowercase().contains(needle)
                || obs
                    .raw_process
                    .as_deref()
                    .is_some_and(|raw| raw.to_ascii_lowercase().contains(needle))
        });
        let domain_ok = domain_needle.as_deref().is_none_or(|needle| {
            obs.host.to_ascii_lowercase().contains(needle)
                || obs.domain_family.to_ascii_lowercase().contains(needle)
        });
        proc_ok && domain_ok
    });

    let total_observations = observations.len();
    let process_summaries = build_process_summaries(&observations);
    let warnings = detect_split_routing_warnings(&observations);
    let hosts = aggregate_host_rows(&observations, limit);

    AuditRoutesData {
        process_filter: params
            .process
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        domain_filter: params
            .domain
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        total_observations,
        warnings,
        process_summaries,
        hosts,
    }
}

#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn kernel_log_to_data(entry: &KernelLogEntry) -> LogEntryData {
    let parsed = parse_mihomo_traffic_log(&entry.payload);
    LogEntryData {
        source: "kernel".to_owned(),
        sequence: entry.sequence,
        timestamp_ms: u64::try_from(entry.timestamp_ms).unwrap_or(u64::MAX),
        level: entry.level.clone(),
        message: entry.payload.clone(),
        protocol: parsed.as_ref().map(|p| p.protocol.to_owned()),
        process: parsed.as_ref().and_then(|p| p.process.map(str::to_owned)),
        target_host: parsed.as_ref().map(|p| p.target_host.to_owned()),
        target_port: parsed
            .as_ref()
            .and_then(|p| p.target_port.map(str::to_owned)),
        rule_kind: parsed.as_ref().and_then(|p| p.rule_kind.map(str::to_owned)),
        rule_payload: parsed
            .as_ref()
            .and_then(|p| p.rule_payload.map(str::to_owned)),
        policy_group: parsed.as_ref().and_then(|p| p.group.map(str::to_owned)),
        exit: parsed.as_ref().map(|p| p.exit.to_owned()),
    }
}

fn ui_log_to_data(entry: &UiLogEntry) -> LogEntryData {
    let message = match entry.detail.as_deref() {
        Some(detail) if !detail.trim().is_empty() => format!("{} · {detail}", entry.event),
        _ => entry.event.clone(),
    };
    LogEntryData {
        source: "app".to_owned(),
        sequence: entry.sequence,
        timestamp_ms: u64::try_from(entry.timestamp_ms).unwrap_or(u64::MAX),
        level: entry.level.clone(),
        message,
        protocol: None,
        process: None,
        target_host: None,
        target_port: None,
        rule_kind: None,
        rule_payload: None,
        policy_group: None,
        exit: None,
    }
}

fn log_matches_filter(
    entry: &LogEntryData,
    level: Option<&str>,
    host: Option<&str>,
    process: Option<&str>,
    exit: Option<&str>,
    query: Option<&str>,
) -> bool {
    if let Some(level) = level
        && !level_matches(&entry.level, level)
    {
        return false;
    }
    if let Some(host) = host {
        let matched = entry
            .target_host
            .as_deref()
            .is_some_and(|h| h.to_ascii_lowercase().contains(host))
            || entry.message.to_ascii_lowercase().contains(host);
        if !matched {
            return false;
        }
    }
    if let Some(process) = process {
        let matched = entry
            .process
            .as_deref()
            .is_some_and(|p| p.to_ascii_lowercase().contains(process))
            || entry.message.to_ascii_lowercase().contains(process);
        if !matched {
            return false;
        }
    }
    if let Some(exit) = exit {
        let matched = entry
            .exit
            .as_deref()
            .is_some_and(|e| e.to_ascii_lowercase().contains(exit))
            || entry
                .policy_group
                .as_deref()
                .is_some_and(|g| g.to_ascii_lowercase().contains(exit));
        if !matched {
            return false;
        }
    }
    if let Some(query) = query {
        let matched = entry.message.to_ascii_lowercase().contains(query)
            || entry
                .target_host
                .as_deref()
                .is_some_and(|h| h.to_ascii_lowercase().contains(query))
            || entry
                .process
                .as_deref()
                .is_some_and(|p| p.to_ascii_lowercase().contains(query));
        if !matched {
            return false;
        }
    }
    true
}

fn level_matches(entry_level: &str, filter_level: &str) -> bool {
    let norm = |raw: &str| {
        let lower = raw.trim().to_ascii_lowercase();
        match lower.as_str() {
            "err" | "error" => "error".to_owned(),
            "warn" | "warning" => "warn".to_owned(),
            "info" => "info".to_owned(),
            "debug" => "debug".to_owned(),
            "trace" => "trace".to_owned(),
            _ => lower,
        }
    };
    norm(entry_level) == norm(filter_level)
}

fn normalize_needle(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_lowercase)
}

const fn is_fake_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            octets[0] == 198 && (octets[1] == 18 || octets[1] == 19)
        }
        IpAddr::V6(_) => false,
    }
}

struct RouteObservation {
    process: String,
    raw_process: Option<String>,
    host: String,
    domain_family: String,
    rule: Option<String>,
    policy_group: Option<String>,
    exit: String,
    source: &'static str,
}

fn collect_live_observations(connections: &[Connection], out: &mut Vec<RouteObservation>) {
    for conn in connections {
        let data = connection_to_data(conn);
        let host = data
            .host
            .as_deref()
            .or(data.destination_ip.as_deref())
            .unwrap_or("unknown")
            .to_owned();
        let exit = data.exit.clone().unwrap_or_else(|| "DIRECT".to_owned());
        let policy_group = data.chains.get(1).cloned();
        let process = normalize_app_name(
            data.process.as_deref(),
            data.process_path.as_deref(),
            conn.metadata.source_ip.as_deref(),
        );
        let rule = format_rule_display(data.rule.as_deref(), data.rule_payload.as_deref());
        let domain_family = classify_domain_family(&host);
        out.push(RouteObservation {
            process,
            raw_process: data.process,
            host,
            domain_family,
            rule,
            policy_group,
            exit,
            source: "live",
        });
    }
}

fn collect_log_observations(
    kernel_logs: &VecDeque<KernelLogEntry>,
    out: &mut Vec<RouteObservation>,
) {
    for entry in kernel_logs {
        let Some(parsed) = parse_mihomo_traffic_log(&entry.payload) else {
            continue;
        };
        let host = parsed.target_host.to_owned();
        let process = normalize_app_name(parsed.process, None, None);
        let rule = format_rule_display(parsed.rule_kind, parsed.rule_payload);
        let domain_family = classify_domain_family(&host);
        out.push(RouteObservation {
            process,
            raw_process: parsed.process.map(str::to_owned),
            host,
            domain_family,
            rule,
            policy_group: parsed.group.map(str::to_owned),
            exit: parsed.exit.to_owned(),
            source: "log",
        });
    }
}

fn format_rule_display(kind: Option<&str>, payload: Option<&str>) -> Option<String> {
    let kind = kind.map(str::trim).filter(|s| !s.is_empty())?;
    match payload.map(str::trim).filter(|s| !s.is_empty()) {
        Some(payload) => Some(format!("{kind}({payload})")),
        None => Some(kind.to_owned()),
    }
}

/// Groups closely coupled multi-domain ecosystems (such as Google + `googleapis.com` + `gstatic.com`)
/// so split-routing detection catches region-mismatch leaks across sibling domains.
fn classify_domain_family(host: &str) -> String {
    let Some(root) = extract_root_domain(host) else {
        return host.to_ascii_lowercase();
    };
    match root.as_str() {
        "google.com"
        | "googleapis.com"
        | "gstatic.com"
        | "googleusercontent.com"
        | "googlevideo.com"
        | "google.dev"
        | "deepmind.google"
        | "generativeai.google"
        | "youtube.com"
        | "ytimg.com"
        | "ggpht.com"
        | "gvt1.com"
        | "gvt2.com" => "google".to_owned(),
        "openai.com" | "chatgpt.com" | "oaistatic.com" | "oaiusercontent.com" => {
            "openai".to_owned()
        }
        "anthropic.com" | "claude.ai" | "claude.com" => "anthropic".to_owned(),
        "apple.com" | "icloud.com" | "icloud.com.cn" | "mzstatic.com" | "cdn-apple.com" => {
            "apple".to_owned()
        }
        "x.com" | "twitter.com" | "twimg.com" | "t.co" => "x".to_owned(),
        "github.com" | "githubusercontent.com" | "githubassets.com" => "github".to_owned(),
        _ => root,
    }
}

fn build_process_summaries(observations: &[RouteObservation]) -> Vec<ProcessRouteSummaryData> {
    let mut by_proc: BTreeMap<&str, BTreeMap<&str, usize>> = BTreeMap::new();
    for obs in observations {
        *by_proc
            .entry(obs.process.as_str())
            .or_default()
            .entry(obs.exit.as_str())
            .or_insert(0) += 1;
    }
    let mut summaries: Vec<ProcessRouteSummaryData> = by_proc
        .into_iter()
        .map(|(process, exits_map)| {
            let total_observations = exits_map.values().sum();
            let mut exits: Vec<ExitCountData> = exits_map
                .into_iter()
                .map(|(exit, count)| ExitCountData {
                    exit: exit.to_owned(),
                    count,
                })
                .collect();
            exits.sort_by(|left, right| {
                right
                    .count
                    .cmp(&left.count)
                    .then_with(|| left.exit.cmp(&right.exit))
            });
            ProcessRouteSummaryData {
                process: process.to_owned(),
                total_observations,
                exits,
            }
        })
        .collect();
    summaries.sort_by(|left, right| {
        right
            .total_observations
            .cmp(&left.total_observations)
            .then_with(|| left.process.cmp(&right.process))
    });
    summaries
}

fn detect_split_routing_warnings(
    observations: &[RouteObservation],
) -> Vec<SplitRoutingWarningData> {
    #[derive(Default)]
    struct FamilyExits<'a> {
        exits: BTreeSet<&'a str>,
        hosts: BTreeSet<&'a str>,
    }

    let mut groups: BTreeMap<(&str, &str), FamilyExits<'_>> = BTreeMap::new();
    for obs in observations {
        if obs.exit.eq_ignore_ascii_case("REJECT") || obs.exit.eq_ignore_ascii_case("REJECT-DROP") {
            continue;
        }
        let entry = groups
            .entry((obs.process.as_str(), obs.domain_family.as_str()))
            .or_default();
        entry.exits.insert(obs.exit.as_str());
        entry.hosts.insert(obs.host.as_str());
    }

    let mut warnings = Vec::new();
    for ((process, family), group) in groups {
        let FamilyExits { exits, hosts } = group;
        if exits.len() < 2 {
            continue;
        }
        let exit_list: Vec<String> = exits.iter().map(|s| (*s).to_owned()).collect();
        let has_direct = exits.iter().any(|e| e.eq_ignore_ascii_case("DIRECT"));
        let detail = if has_direct {
            format!(
                "'{process}' routes '{family}' domains across DIRECT and proxy exits ({}); region-gated services may fail or lock to the direct country",
                exit_list.join(", ")
            )
        } else {
            format!(
                "'{process}' routes '{family}' domains across multiple distinct proxy exits ({})",
                exit_list.join(", ")
            )
        };
        warnings.push(SplitRoutingWarningData {
            process: process.to_owned(),
            domain_family: family.to_owned(),
            exits: exit_list,
            sample_hosts: hosts.into_iter().take(6).map(str::to_owned).collect(),
            detail,
        });
    }
    warnings.sort_by(|left, right| {
        right
            .exits
            .len()
            .cmp(&left.exits.len())
            .then_with(|| left.process.cmp(&right.process))
            .then_with(|| left.domain_family.cmp(&right.domain_family))
    });
    warnings
}

fn aggregate_host_rows(observations: &[RouteObservation], limit: usize) -> Vec<HostRouteAuditData> {
    type RowKey<'a> = (&'a str, &'a str, &'a str);
    struct RowAcc<'a> {
        domain_family: &'a str,
        rule: Option<&'a str>,
        policy_group: Option<&'a str>,
        count: usize,
        sources: BTreeSet<&'static str>,
    }

    let mut map: BTreeMap<RowKey<'_>, RowAcc<'_>> = BTreeMap::new();
    for obs in observations {
        let entry = map
            .entry((obs.process.as_str(), obs.host.as_str(), obs.exit.as_str()))
            .or_insert_with(|| RowAcc {
                domain_family: obs.domain_family.as_str(),
                rule: obs.rule.as_deref(),
                policy_group: obs.policy_group.as_deref(),
                count: 0,
                sources: BTreeSet::new(),
            });
        entry.count += 1;
        entry.sources.insert(obs.source);
        if entry.rule.is_none() {
            entry.rule = obs.rule.as_deref();
        }
        if entry.policy_group.is_none() {
            entry.policy_group = obs.policy_group.as_deref();
        }
    }

    let mut rows: Vec<HostRouteAuditData> = map
        .into_iter()
        .map(|((process, host, exit), acc)| HostRouteAuditData {
            process: process.to_owned(),
            host: host.to_owned(),
            domain_family: acc.domain_family.to_owned(),
            rule: acc.rule.map(str::to_owned),
            policy_group: acc.policy_group.map(str::to_owned),
            exit: exit.to_owned(),
            observations: acc.count,
            sources: acc.sources.into_iter().map(str::to_owned).collect(),
        })
        .collect();
    rows.sort_by(|left, right| {
        right
            .observations
            .cmp(&left.observations)
            .then_with(|| left.process.cmp(&right.process))
            .then_with(|| left.host.cmp(&right.host))
    });
    rows.truncate(limit);
    rows
}

#[cfg(test)]
mod tests {
    use manis_mihomo::{ConnectionMetadata, DnsAnswer};

    use super::*;

    fn kernel_entry(seq: u64, ts: u128, level: &str, payload: &str) -> KernelLogEntry {
        KernelLogEntry {
            sequence: seq,
            level: level.to_owned(),
            payload: payload.to_owned(),
            timestamp_ms: ts,
        }
    }

    #[test]
    fn filter_logs_merges_chronologically_parses_routing_and_filters() {
        let mut kernel = VecDeque::new();
        kernel.push_back(kernel_entry(
            1,
            1_000,
            "info",
            "[TCP] 198.18.0.1:50001(Google Chrome Helper (Aperitif)) --> clientservices.googleapis.com:443 match GeoIP(cn) using DIRECT",
        ));
        kernel.push_back(kernel_entry(
            2,
            3_000,
            "warning",
            "[TCP] 198.18.0.1:50002(agy) --> aicode.googleapis.com:443 match ProcessName(agy) using AI[US-01]",
        ));
        let ui = vec![UiLogEntry {
            sequence: 10,
            timestamp_ms: 2_000,
            level: "warn".to_owned(),
            operation_id: None,
            event: "controller.reconnected".to_owned(),
            detail: Some("ok".to_owned()),
        }];

        let all = filter_logs(&kernel, &ui, &LogsFilter::default());
        assert_eq!(all.total_buffered, 3);
        assert_eq!(all.entries[0].timestamp_ms, 3_000);
        assert_eq!(all.entries[1].timestamp_ms, 2_000);
        assert_eq!(all.entries[1].source, "app");
        assert_eq!(
            all.entries[2].target_host.as_deref(),
            Some("clientservices.googleapis.com")
        );
        assert_eq!(all.entries[2].rule_kind.as_deref(), Some("GeoIP"));
        assert_eq!(all.entries[2].exit.as_deref(), Some("DIRECT"));

        let filtered = filter_logs(
            &kernel,
            &ui,
            &LogsFilter {
                level: Some("warn".to_owned()),
                host: Some("aicode".to_owned()),
                ..LogsFilter::default()
            },
        );
        assert_eq!(filtered.returned, 1);
        assert_eq!(filtered.entries[0].exit.as_deref(), Some("US-01"));
    }

    #[test]
    fn build_dns_query_data_detects_fake_ip_and_extracts_ips() {
        let resp = DnsQueryResponse {
            status: 0,
            answers: vec![
                DnsAnswer {
                    name: "www.google.com.".to_owned(),
                    record_type: 1,
                    ttl: 60,
                    data: "198.18.0.28".to_owned(),
                },
                DnsAnswer {
                    name: "clientservices.googleapis.com.".to_owned(),
                    record_type: 1,
                    ttl: 60,
                    data: "120.253.253.161".to_owned(),
                },
            ],
        };
        let data = build_dns_query_data("www.google.com", "a", &resp);
        assert_eq!(data.record_type, "A");
        assert!(data.contains_fake_ip);
        assert_eq!(data.ips, vec!["198.18.0.28", "120.253.253.161"]);
    }

    #[test]
    fn audit_routes_detects_google_ecosystem_split_routing_across_live_and_logs() {
        let connections = vec![
            Connection {
                id: Some("1".to_owned()),
                metadata: ConnectionMetadata {
                    host: Some("www.google.com".to_owned()),
                    process: Some("Google Chrome Helper (Aperitif)".to_owned()),
                    ..ConnectionMetadata::default()
                },
                upload: 100,
                download: 200,
                start: None,
                chains: vec!["US-VPS".to_owned(), "AI Platforms".to_owned()],
                provider_chains: Vec::new(),
                rule: Some("DomainSuffix".to_owned()),
                rule_payload: Some("google.com".to_owned()),
            },
            Connection {
                id: Some("2".to_owned()),
                metadata: ConnectionMetadata {
                    host: Some("optimizationguide-pa.googleapis.com".to_owned()),
                    process: Some("Google Chrome Helper (Aperitif)".to_owned()),
                    ..ConnectionMetadata::default()
                },
                upload: 100,
                download: 200,
                start: None,
                chains: vec!["JP-02".to_owned(), "Final".to_owned()],
                provider_chains: Vec::new(),
                rule: Some("Match".to_owned()),
                rule_payload: Some(String::new()),
            },
        ];
        let mut logs = VecDeque::new();
        logs.push_back(kernel_entry(
            1,
            1_000,
            "info",
            "[TCP] 198.18.0.1:51000(Google Chrome Helper (Aperitif)) --> clientservices.googleapis.com:443 match GeoIP(cn) using DIRECT",
        ));

        let audit = audit_routes(
            &connections,
            &logs,
            &AuditRoutesParams {
                process: Some("Chrome".to_owned()),
                domain: None,
                limit: None,
            },
        );
        assert_eq!(audit.total_observations, 3);
        assert_eq!(audit.warnings.len(), 1);
        let warning = &audit.warnings[0];
        assert_eq!(warning.process, "Google Chrome");
        assert_eq!(warning.domain_family, "google");
        assert_eq!(warning.exits, vec!["DIRECT", "JP-02", "US-VPS"]);
        assert!(warning.detail.contains("DIRECT"));
    }
}
