use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;

use manis_core::RoutingMode;
use manis_profile::{
    QxRule, QxRuleKind, TAILSCALE_IPV4_CIDR, TAILSCALE_IPV6_CIDR, TAILSCALE_MAGIC_DNS_SUFFIX,
    TAILSCALE_PROXY_NAME,
};

use crate::manual_rule::{ManualRule, ManualRuleCondition, ManualRuleKind};
use crate::mihomo::{
    LocalRoutingRuleGroup, MANUAL_ROUTING_RULE_GROUP_ID, StoredQxRuleSource, StoredTailscaleConfig,
    parsed_qx_rules,
};

use super::protocol::{ConnectionData, ExplainData, ExplainParams, LogEntryData};

pub(crate) struct ExplainContext<'a> {
    pub(crate) routing_mode: RoutingMode,
    pub(crate) global_target: Option<&'a str>,
    pub(crate) tailscale: Option<&'a StoredTailscaleConfig>,
    pub(crate) group_order: &'a [String],
    pub(crate) manual_rules: &'a [ManualRule],
    pub(crate) local_groups: &'a [LocalRoutingRuleGroup],
    pub(crate) remote_sources: &'a [StoredQxRuleSource],
    pub(crate) policy_exits: &'a BTreeMap<String, String>,
    pub(crate) resolved_ips: Vec<IpAddr>,
    pub(crate) live_connections: Vec<ConnectionData>,
    pub(crate) recent_logs: Vec<LogEntryData>,
}

struct RuleSearchOutcome {
    matched: Option<(String, String, String)>,
    unexpanded_remote_sources: usize,
    deferred_geo_rules: Vec<String>,
}

pub(crate) fn explain_route(params: &ExplainParams, ctx: &ExplainContext<'_>) -> ExplainData {
    let target = params.target.trim().to_owned();
    let parsed_ip = target.parse::<IpAddr>().ok();
    let host_lower = if parsed_ip.is_none() {
        Some(target.to_ascii_lowercase())
    } else {
        None
    };
    let resolved_ip_strings: Vec<String> =
        ctx.resolved_ips.iter().map(ToString::to_string).collect();

    if ctx.routing_mode == RoutingMode::Direct {
        return ExplainData {
            target,
            process: params.process.clone(),
            routing_mode: ctx.routing_mode.wire_value().to_owned(),
            matched_source: "routing_mode".to_owned(),
            matched_rule: "MODE DIRECT".to_owned(),
            target_policy: "DIRECT".to_owned(),
            policy_chain: vec!["DIRECT".to_owned()],
            resolved_exit: Some("DIRECT".to_owned()),
            resolved_ips: resolved_ip_strings,
            note: None,
            matching_live_connections: ctx.live_connections.clone(),
            matching_recent_logs: ctx.recent_logs.clone(),
        };
    }

    if ctx.routing_mode == RoutingMode::Global {
        let mut chain = vec!["GLOBAL".to_owned()];
        if let Some(exit) = ctx.global_target {
            chain.push(exit.to_owned());
        }
        return ExplainData {
            target,
            process: params.process.clone(),
            routing_mode: ctx.routing_mode.wire_value().to_owned(),
            matched_source: "routing_mode".to_owned(),
            matched_rule: "MODE GLOBAL".to_owned(),
            target_policy: "GLOBAL".to_owned(),
            policy_chain: chain.clone(),
            resolved_exit: chain.last().cloned(),
            resolved_ips: resolved_ip_strings,
            note: None,
            matching_live_connections: ctx.live_connections.clone(),
            matching_recent_logs: ctx.recent_logs.clone(),
        };
    }

    let mut candidate_ips = Vec::new();
    if let Some(ip) = parsed_ip {
        candidate_ips.push(ip);
    }
    for &ip in &ctx.resolved_ips {
        if !candidate_ips.contains(&ip) {
            candidate_ips.push(ip);
        }
    }

    let query = MatchQuery {
        host_lower: host_lower.as_deref(),
        ips: &candidate_ips,
        port: params.port,
        process: params.process.as_deref(),
        process_path: params.process_path.as_deref(),
    };

    let mut outcome = find_first_matching_rule(ctx, &query);
    let (matched_source, matched_rule, target_policy) =
        outcome.matched.take().unwrap_or_else(|| {
            let fallback = ctx
                .manual_rules
                .iter()
                .rev()
                .find(|rule| rule.is_enabled() && rule.is_final())
                .map_or_else(|| "Proxy".to_owned(), |rule| rule.target().to_owned());
            ("final_fallback".to_owned(), "FINAL".to_owned(), fallback)
        });

    let policy_chain = resolve_policy_chain(&target_policy, ctx.policy_exits);
    let resolved_exit = policy_chain.last().cloned();
    let note = build_explain_note(
        &matched_source,
        &outcome,
        &resolved_ip_strings,
        &ctx.live_connections,
        &ctx.recent_logs,
    );

    ExplainData {
        target,
        process: params.process.clone(),
        routing_mode: ctx.routing_mode.wire_value().to_owned(),
        matched_source,
        matched_rule,
        target_policy,
        policy_chain,
        resolved_exit,
        resolved_ips: resolved_ip_strings,
        note,
        matching_live_connections: ctx.live_connections.clone(),
        matching_recent_logs: ctx.recent_logs.clone(),
    }
}

/// Returns whether evaluating `ctx.group_order` for `params` without live DNS could benefit from
/// resolving `target` through Mihomo's `/dns/query` (i.e. target is a hostname and no earlier
/// domain/process rule already matched before an IP/GeoIP/ASN rule).
pub(crate) fn needs_dns_resolution(params: &ExplainParams, ctx: &ExplainContext<'_>) -> bool {
    if ctx.routing_mode != RoutingMode::Rule {
        return false;
    }
    let target = params.target.trim();
    if target.is_empty() || target.parse::<IpAddr>().is_ok() {
        return false;
    }
    let host_lower = target.to_ascii_lowercase();
    let query = MatchQuery {
        host_lower: Some(&host_lower),
        ips: &[],
        port: params.port,
        process: params.process.as_deref(),
        process_path: params.process_path.as_deref(),
    };
    let outcome = find_first_matching_rule(ctx, &query);
    outcome.matched.is_none()
}

fn find_first_matching_rule(ctx: &ExplainContext<'_>, query: &MatchQuery<'_>) -> RuleSearchOutcome {
    let mut unexpanded_remote_sources = 0usize;
    let mut deferred_geo_rules = Vec::new();

    if let Some(tailscale) = ctx.tailscale.filter(|config| config.enabled)
        && let Some(found) = match_tailscale_rules(tailscale, query)
    {
        return RuleSearchOutcome {
            matched: Some(found),
            unexpanded_remote_sources,
            deferred_geo_rules,
        };
    }

    for group_id in ctx.group_order {
        if group_id == MANUAL_ROUTING_RULE_GROUP_ID {
            if let Some(found) = match_manual_rule_slice(
                ctx.manual_rules,
                "manual_rule",
                None,
                query,
                ctx,
                &mut deferred_geo_rules,
            ) {
                return RuleSearchOutcome {
                    matched: Some(found),
                    unexpanded_remote_sources,
                    deferred_geo_rules,
                };
            }
        } else if let Some(group) = ctx
            .local_groups
            .iter()
            .find(|group| group.id == *group_id && group.enabled)
        {
            let source_label = format!("local_group:{}", group.name);
            if let Some(found) = match_manual_rule_slice(
                &group.rules,
                &source_label,
                Some(group.target_policy.as_str()),
                query,
                ctx,
                &mut deferred_geo_rules,
            ) {
                return RuleSearchOutcome {
                    matched: Some(found),
                    unexpanded_remote_sources,
                    deferred_geo_rules,
                };
            }
        } else if let Some(source) = ctx
            .remote_sources
            .iter()
            .find(|source| source.id == *group_id && source.enabled)
        {
            if source.content.trim().is_empty() {
                if source.rule_count > 0 {
                    unexpanded_remote_sources += 1;
                }
                continue;
            }
            if let Some(found) = match_remote_source(source, query) {
                return RuleSearchOutcome {
                    matched: Some(found),
                    unexpanded_remote_sources,
                    deferred_geo_rules,
                };
            }
        }
    }

    RuleSearchOutcome {
        matched: None,
        unexpanded_remote_sources,
        deferred_geo_rules,
    }
}

fn is_tailscale_magic_dns_host(host: &str) -> bool {
    host == TAILSCALE_MAGIC_DNS_SUFFIX
        || host
            .strip_suffix(TAILSCALE_MAGIC_DNS_SUFFIX)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

fn match_tailscale_rules(
    tailscale: &StoredTailscaleConfig,
    query: &MatchQuery<'_>,
) -> Option<(String, String, String)> {
    let is_ts_net = query.host_lower.is_some_and(is_tailscale_magic_dns_host);
    let matches_v4 = query
        .ips
        .iter()
        .any(|ip| matches_ipv4_cidr(*ip, TAILSCALE_IPV4_CIDR));
    let matches_v6 = query
        .ips
        .iter()
        .any(|ip| matches_ipv6_cidr(*ip, TAILSCALE_IPV6_CIDR));

    if is_ts_net && matches_v4 {
        return Some((
            "tailscale".to_owned(),
            format!(
                "AND,((DOMAIN-SUFFIX,{TAILSCALE_MAGIC_DNS_SUFFIX}),(IP-CIDR,{TAILSCALE_IPV4_CIDR}))"
            ),
            TAILSCALE_PROXY_NAME.to_owned(),
        ));
    }
    if is_ts_net && matches_v6 {
        return Some((
            "tailscale".to_owned(),
            format!(
                "AND,((DOMAIN-SUFFIX,{TAILSCALE_MAGIC_DNS_SUFFIX}),(IP-CIDR6,{TAILSCALE_IPV6_CIDR}))"
            ),
            TAILSCALE_PROXY_NAME.to_owned(),
        ));
    }
    if matches_v4 {
        return Some((
            "tailscale".to_owned(),
            format!("IP-CIDR,{TAILSCALE_IPV4_CIDR},no-resolve"),
            TAILSCALE_PROXY_NAME.to_owned(),
        ));
    }
    if matches_v6 {
        return Some((
            "tailscale".to_owned(),
            format!("IP-CIDR6,{TAILSCALE_IPV6_CIDR},no-resolve"),
            TAILSCALE_PROXY_NAME.to_owned(),
        ));
    }
    for cidr in &tailscale.subnet_cidrs {
        let is_v6 = cidr.contains(':');
        let matched = if is_v6 {
            query.ips.iter().any(|ip| matches_ipv6_cidr(*ip, cidr))
        } else {
            query.ips.iter().any(|ip| matches_ipv4_cidr(*ip, cidr))
        };
        if matched {
            let kind = if is_v6 { "IP-CIDR6" } else { "IP-CIDR" };
            return Some((
                "tailscale".to_owned(),
                format!("{kind},{cidr},no-resolve"),
                TAILSCALE_PROXY_NAME.to_owned(),
            ));
        }
    }
    None
}

fn match_manual_rule_slice(
    rules: &[ManualRule],
    source_label: &str,
    override_target: Option<&str>,
    query: &MatchQuery<'_>,
    ctx: &ExplainContext<'_>,
    deferred_geo_rules: &mut Vec<String>,
) -> Option<(String, String, String)> {
    for rule in rules
        .iter()
        .filter(|rule| rule.is_enabled() && !rule.is_final())
    {
        let target = override_target.unwrap_or_else(|| rule.target());
        if rule_matches(rule, query) {
            return Some((
                source_label.to_owned(),
                format_manual_rule_match(rule),
                target.to_owned(),
            ));
        }
        if rule_requires_geo_or_asn(rule) {
            if observed_matches_geo_rule(rule, query, ctx) {
                return Some((
                    format!("{source_label} (observed_runtime)"),
                    format_manual_rule_match(rule),
                    target.to_owned(),
                ));
            }
            deferred_geo_rules.push(format!("{} -> {target}", format_manual_rule_match(rule)));
        }
    }
    None
}

fn match_remote_source(
    source: &StoredQxRuleSource,
    query: &MatchQuery<'_>,
) -> Option<(String, String, String)> {
    let host_lower = query.host_lower?;
    let parsed = parsed_qx_rules(source);
    for rule in &parsed.rules {
        if qx_rule_matches(rule, host_lower) {
            let display_name = source.name.as_deref().unwrap_or(&source.id);
            return Some((
                format!("remote_source:{display_name}"),
                format_qx_rule_match(rule),
                source.target_policy.as_str().to_owned(),
            ));
        }
    }
    None
}

fn qx_rule_matches(rule: &QxRule, host_lower: &str) -> bool {
    let needle = rule.value.to_ascii_lowercase();
    match rule.kind {
        QxRuleKind::Domain => host_lower == needle,
        QxRuleKind::DomainSuffix => {
            host_lower == needle
                || host_lower
                    .strip_suffix(&needle)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        }
        QxRuleKind::DomainKeyword => host_lower.contains(&needle),
    }
}

fn format_qx_rule_match(rule: &QxRule) -> String {
    let label = match rule.kind {
        QxRuleKind::Domain => "DOMAIN",
        QxRuleKind::DomainSuffix => "DOMAIN-SUFFIX",
        QxRuleKind::DomainKeyword => "DOMAIN-KEYWORD",
    };
    format!("{label},{}", rule.value)
}

fn rule_requires_geo_or_asn(rule: &ManualRule) -> bool {
    !rule.conditions().is_empty()
        && rule
            .conditions()
            .iter()
            .any(|c| matches!(c.kind(), ManualRuleKind::GeoIp | ManualRuleKind::IpAsn))
}

fn observed_matches_geo_rule(
    rule: &ManualRule,
    query: &MatchQuery<'_>,
    ctx: &ExplainContext<'_>,
) -> bool {
    // All non-GeoIP/ASN conditions in a compound rule must still match.
    let non_geo_ok = rule
        .conditions()
        .iter()
        .filter(|c| !matches!(c.kind(), ManualRuleKind::GeoIp | ManualRuleKind::IpAsn))
        .all(|c| condition_matches(c, query));
    if !non_geo_ok {
        return false;
    }
    let geo_conditions: Vec<&ManualRuleCondition> = rule
        .conditions()
        .iter()
        .filter(|c| matches!(c.kind(), ManualRuleKind::GeoIp | ManualRuleKind::IpAsn))
        .collect();
    if geo_conditions.len() != 1 {
        return false;
    }
    let cond = geo_conditions[0];
    let (expected_kind, expected_param) = match cond.kind() {
        ManualRuleKind::GeoIp => ("geoip", cond.parameter().trim()),
        ManualRuleKind::IpAsn => ("ipasn", cond.parameter().trim()),
        _ => return false,
    };

    let conn_matches = ctx.live_connections.iter().any(|conn| {
        rule_kind_matches(conn.rule.as_deref(), expected_kind)
            && conn
                .rule_payload
                .as_deref()
                .is_some_and(|payload| payload.trim().eq_ignore_ascii_case(expected_param))
    });
    if conn_matches {
        return true;
    }
    ctx.recent_logs.iter().any(|entry| {
        rule_kind_matches(entry.rule_kind.as_deref(), expected_kind)
            && entry
                .rule_payload
                .as_deref()
                .is_some_and(|payload| payload.trim().eq_ignore_ascii_case(expected_param))
    })
}

fn rule_kind_matches(raw: Option<&str>, expected_normalized: &str) -> bool {
    let Some(raw) = raw else {
        return false;
    };
    let normalized: String = raw
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    normalized == expected_normalized
}

fn build_explain_note(
    matched_source: &str,
    outcome: &RuleSearchOutcome,
    resolved_ips: &[String],
    live_connections: &[ConnectionData],
    recent_logs: &[LogEntryData],
) -> Option<String> {
    if matched_source != "final_fallback" {
        return None;
    }
    let mut parts = Vec::new();
    if outcome.unexpanded_remote_sources > 0 {
        parts.push(format!(
            "{} enabled remote rule source(s) have no cached rules locally",
            outcome.unexpanded_remote_sources
        ));
    }
    if !outcome.deferred_geo_rules.is_empty() {
        let rules = outcome.deferred_geo_rules.join(", ");
        if resolved_ips.is_empty() {
            parts.push(format!(
                "GeoIP/ASN rule(s) ({rules}) require runtime IP lookup by Mihomo"
            ));
        } else {
            parts.push(format!(
                "Mihomo resolved target to [{}]; GeoIP/ASN rule(s) ({rules}) are evaluated against those IPs at runtime",
                resolved_ips.join(", ")
            ));
        }
    }
    if let Some(observed) = summarize_observed_override(live_connections, recent_logs) {
        parts.push(observed);
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

fn summarize_observed_override(
    live_connections: &[ConnectionData],
    recent_logs: &[LogEntryData],
) -> Option<String> {
    if let Some(conn) = live_connections.first() {
        let rule = conn.rule.as_deref().unwrap_or("unknown");
        let exit = conn.exit.as_deref().unwrap_or("unknown");
        return Some(format!("live connection observed: rule={rule} exit={exit}"));
    }
    if let Some(log) = recent_logs.first()
        && let Some(exit) = log.exit.as_deref()
    {
        let rule = log.rule_kind.as_deref().unwrap_or("unknown");
        return Some(format!(
            "recent kernel log observed: rule={rule} exit={exit}"
        ));
    }
    None
}

pub(super) fn format_manual_rule_match(rule: &ManualRule) -> String {
    if rule.is_final() {
        return "FINAL".to_owned();
    }
    rule.conditions()
        .iter()
        .map(|condition| {
            format!(
                "{},{}",
                condition.kind().display_label(),
                condition.parameter()
            )
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

struct MatchQuery<'a> {
    host_lower: Option<&'a str>,
    ips: &'a [IpAddr],
    port: Option<u16>,
    process: Option<&'a str>,
    process_path: Option<&'a str>,
}

fn rule_matches(rule: &ManualRule, query: &MatchQuery<'_>) -> bool {
    !rule.conditions().is_empty()
        && rule
            .conditions()
            .iter()
            .all(|condition| condition_matches(condition, query))
}

fn condition_matches(condition: &ManualRuleCondition, query: &MatchQuery<'_>) -> bool {
    let param = condition.parameter();
    match condition.kind() {
        ManualRuleKind::Host => query
            .host_lower
            .is_some_and(|host| host == param.to_ascii_lowercase()),
        ManualRuleKind::HostSuffix => query.host_lower.is_some_and(|host| {
            let suffix = param.to_ascii_lowercase();
            host == suffix
                || host
                    .strip_suffix(&suffix)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        }),
        ManualRuleKind::HostWildcard => query
            .host_lower
            .is_some_and(|host| wildcard_matches(&param.to_ascii_lowercase(), host)),
        ManualRuleKind::HostKeyword => query
            .host_lower
            .is_some_and(|host| host.contains(&param.to_ascii_lowercase())),
        ManualRuleKind::IpCidr => query.ips.iter().any(|ip| matches_ipv4_cidr(*ip, param)),
        ManualRuleKind::Ip6Cidr => query.ips.iter().any(|ip| matches_ipv6_cidr(*ip, param)),
        ManualRuleKind::DstPort => query
            .port
            .is_some_and(|port| param.parse::<u16>().ok() == Some(port)),
        ManualRuleKind::ProcessName => query
            .process
            .is_some_and(|process| process.eq_ignore_ascii_case(param)),
        ManualRuleKind::ProcessPath => query
            .process_path
            .is_some_and(|path| path.eq_ignore_ascii_case(param)),
        ManualRuleKind::GeoIp
        | ManualRuleKind::IpAsn
        | ManualRuleKind::UserAgent
        | ManualRuleKind::Final => false,
    }
}

fn matches_ipv4_cidr(ip: IpAddr, cidr: &str) -> bool {
    let IpAddr::V4(addr) = ip else {
        return false;
    };
    cidr.parse::<ipnet::Ipv4Net>()
        .is_ok_and(|net| net.contains(&addr))
}

fn matches_ipv6_cidr(ip: IpAddr, cidr: &str) -> bool {
    let IpAddr::V6(addr) = ip else {
        return false;
    };
    cidr.parse::<ipnet::Ipv6Net>()
        .is_ok_and(|net| net.contains(&addr))
}

/// Matches a Mihomo `DOMAIN-WILDCARD` pattern against a lowercased domain name.
///
/// - `*` matches zero or more characters within a **single** DNS label (never crosses `.`).
/// - `+` matches one or more DNS labels (may cross `.`); a leading `+.` also matches the apex
///   domain (for example, `+.example.com` matches `example.com`, `a.example.com`, and
///   `a.b.example.com`).
/// - `?` matches any single non-`.` character.
fn wildcard_matches(pattern: &str, text: &str) -> bool {
    if let Some(rest) = pattern.strip_prefix("+.")
        && text == rest
    {
        return true;
    }
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let mut dp = vec![vec![false; t.len() + 1]; p.len() + 1];
    dp[p.len()][t.len()] = true;
    for pi in (0..p.len()).rev() {
        for ti in (0..=t.len()).rev() {
            dp[pi][ti] = match p[pi] {
                '*' => dp[pi + 1][ti] || (ti < t.len() && t[ti] != '.' && dp[pi][ti + 1]),
                '+' => ti < t.len() && (dp[pi + 1][ti + 1] || dp[pi][ti + 1]),
                '?' => ti < t.len() && t[ti] != '.' && dp[pi + 1][ti + 1],
                ch => ti < t.len() && t[ti] == ch && dp[pi + 1][ti + 1],
            };
        }
    }
    dp[0][0]
}

pub(super) fn resolve_policy_chain(
    start: &str,
    policy_exits: &BTreeMap<String, String>,
) -> Vec<String> {
    let mut chain = vec![start.to_owned()];
    let mut visited = BTreeSet::from([start.to_owned()]);
    let mut current = start.to_owned();
    while let Some(next) = policy_exits.get(&current) {
        if !visited.insert(next.clone()) {
            break;
        }
        chain.push(next.clone());
        current = next.clone();
    }
    chain
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use manis_profile::{Name, SecretUrl};

    use super::*;
    use crate::mihomo::RemoteSourceRefreshInterval;

    fn sample_remote_source(
        id: &str,
        name: &str,
        target: &str,
        content: &str,
    ) -> StoredQxRuleSource {
        StoredQxRuleSource {
            id: id.to_owned(),
            name: Some(name.to_owned()),
            source: SecretUrl::parse_https("https://rules.example.invalid/ai.list")
                .expect("valid url"),
            enabled: true,
            target_policy: Name::parse(target).expect("valid policy"),
            content: content.to_owned(),
            rule_count: content.lines().count(),
            diagnostic_count: 0,
            refresh_interval: RemoteSourceRefreshInterval::default(),
            last_successful_update_unix_secs: 0,
        }
    }

    fn sample_geoip_log(host: &str, country: &str, exit: &str) -> LogEntryData {
        LogEntryData {
            source: "kernel".to_owned(),
            sequence: 1,
            timestamp_ms: 1_000,
            level: "info".to_owned(),
            message: format!(
                "[TCP] 198.18.0.1:50000(Chrome) --> {host}:443 match GeoIP({country}) using {exit}"
            ),
            protocol: Some("TCP".to_owned()),
            process: Some("Chrome".to_owned()),
            target_host: Some(host.to_owned()),
            target_port: Some("443".to_owned()),
            rule_kind: Some("GeoIP".to_owned()),
            rule_payload: Some(country.to_owned()),
            policy_group: None,
            exit: Some(exit.to_owned()),
        }
    }

    #[test]
    fn explain_expands_cached_remote_sources_and_reconciles_observed_geoip() {
        let remote = sample_remote_source(
            "qx-ai",
            "AI Platforms",
            "AI Group",
            "host-suffix, google.com, proxy\nhost, ai.google.dev, proxy\n",
        );
        let mut cn_group = LocalRoutingRuleGroup::new("CN & LAN", "DIRECT").expect("local group");
        cn_group
            .rules
            .push(ManualRule::parse(ManualRuleKind::GeoIp, "cn", "DIRECT").expect("geoip rule"));
        cn_group.rules.push(
            ManualRule::parse(ManualRuleKind::IpCidr, "10.0.0.0/8", "DIRECT").expect("cidr rule"),
        );
        let order = vec![
            MANUAL_ROUTING_RULE_GROUP_ID.to_owned(),
            remote.id.clone(),
            cn_group.id.clone(),
        ];
        let mut policy_exits = BTreeMap::new();
        policy_exits.insert("AI Group".to_owned(), "US-Node".to_owned());

        // 1. Remote source domain-suffix match works deterministically.
        let ctx_google = ExplainContext {
            routing_mode: RoutingMode::Rule,
            global_target: None,
            tailscale: None,
            group_order: &order,
            manual_rules: &[],
            local_groups: std::slice::from_ref(&cn_group),
            remote_sources: std::slice::from_ref(&remote),
            policy_exits: &policy_exits,
            resolved_ips: Vec::new(),
            live_connections: Vec::new(),
            recent_logs: Vec::new(),
        };
        let res = explain_route(
            &ExplainParams {
                target: "www.google.com".to_owned(),
                process: None,
                process_path: None,
                port: None,
            },
            &ctx_google,
        );
        assert_eq!(res.matched_source, "remote_source:AI Platforms");
        assert_eq!(res.matched_rule, "DOMAIN-SUFFIX,google.com");
        assert_eq!(res.resolved_exit.as_deref(), Some("US-Node"));

        // 2. Resolved IP matches private IP-CIDR rule.
        let ctx_private = ExplainContext {
            resolved_ips: vec![IpAddr::V4(Ipv4Addr::new(10, 0, 1, 5))],
            ..ctx_google
        };
        let res_priv = explain_route(
            &ExplainParams {
                target: "internal.corp".to_owned(),
                process: None,
                process_path: None,
                port: None,
            },
            &ctx_private,
        );
        assert_eq!(res_priv.matched_source, "local_group:CN & LAN");
        assert_eq!(res_priv.target_policy, "DIRECT");

        // 3. Observed GeoIP(cn) verdict in recent kernel logs resolves GEOIP,cn accurately.
        let ctx_geo = ExplainContext {
            routing_mode: RoutingMode::Rule,
            global_target: None,
            tailscale: None,
            group_order: &order,
            manual_rules: &[],
            local_groups: std::slice::from_ref(&cn_group),
            remote_sources: std::slice::from_ref(&remote),
            policy_exits: &policy_exits,
            resolved_ips: vec![IpAddr::V4(Ipv4Addr::new(120, 253, 253, 161))],
            live_connections: Vec::new(),
            recent_logs: vec![sample_geoip_log(
                "clientservices.googleapis.com",
                "cn",
                "DIRECT",
            )],
        };
        let res_geo = explain_route(
            &ExplainParams {
                target: "clientservices.googleapis.com".to_owned(),
                process: Some("Chrome".to_owned()),
                process_path: None,
                port: None,
            },
            &ctx_geo,
        );
        assert_eq!(
            res_geo.matched_source,
            "local_group:CN & LAN (observed_runtime)"
        );
        assert_eq!(res_geo.matched_rule, "GEOIP,CN");
        assert_eq!(res_geo.target_policy, "DIRECT");
        assert_eq!(res_geo.resolved_ips, vec!["120.253.253.161"]);
    }

    #[test]
    fn explain_route_prioritizes_tailscale_ahead_of_lan_direct() {
        let lan_rules = vec![
            ManualRule::parse(ManualRuleKind::IpCidr, "192.168.0.0/16", "DIRECT").expect("lan"),
            ManualRule::parse(ManualRuleKind::GeoIp, "CN", "DIRECT").expect("geoip cn"),
        ];
        let order = vec![MANUAL_ROUTING_RULE_GROUP_ID.to_owned()];
        let policy_exits = BTreeMap::new();
        let tailscale = StoredTailscaleConfig {
            enabled: true,
            auth_key: None,
            hostname: Some("manis-mac".to_owned()),
            control_url: None,
            subnet_cidrs: vec!["192.168.3.0/24".to_owned()],
            exit_node: None,
        };
        let ctx = ExplainContext {
            routing_mode: RoutingMode::Rule,
            global_target: None,
            tailscale: Some(&tailscale),
            group_order: &order,
            manual_rules: &lan_rules,
            local_groups: &[],
            remote_sources: &[],
            policy_exits: &policy_exits,
            resolved_ips: Vec::new(),
            live_connections: Vec::new(),
            recent_logs: Vec::new(),
        };

        for (target, expected_policy, expected_rule) in [
            (
                "100.64.0.5",
                "Tailscale",
                "IP-CIDR,100.64.0.0/10,no-resolve",
            ),
            (
                "192.168.3.12",
                "Tailscale",
                "IP-CIDR,192.168.3.0/24,no-resolve",
            ),
            ("192.168.50.1", "DIRECT", "IP-CIDR,192.168.0.0/16"),
        ] {
            let res = explain_route(
                &ExplainParams {
                    target: target.to_owned(),
                    process: None,
                    process_path: None,
                    port: None,
                },
                &ctx,
            );
            assert_eq!(res.target_policy, expected_policy, "target={target}");
            assert_eq!(res.matched_rule, expected_rule, "target={target}");
        }

        // *.ts.net requires DNS resolution so own-tailnet hosts route to Tailscale while external
        // public Tailscale Funnel hosts fall through to normal routing rules.
        let ts_params = ExplainParams {
            target: "fnos.tail1234.ts.net".to_owned(),
            process: None,
            process_path: None,
            port: None,
        };
        assert!(
            needs_dns_resolution(&ts_params, &ctx),
            "*.ts.net must request DNS resolution instead of blindly matching Tailscale"
        );

        let own_v4_ctx = ExplainContext {
            resolved_ips: vec!["100.64.0.12".parse().expect("ipv4")],
            ..ctx
        };
        let own_v4 = explain_route(&ts_params, &own_v4_ctx);
        assert_eq!(own_v4.target_policy, "Tailscale");
        assert_eq!(
            own_v4.matched_rule,
            "AND,((DOMAIN-SUFFIX,ts.net),(IP-CIDR,100.64.0.0/10))"
        );

        let own_v6_ctx = ExplainContext {
            resolved_ips: vec!["fd7a:115c:a1e0::12".parse().expect("ipv6")],
            ..own_v4_ctx
        };
        let own_v6 = explain_route(&ts_params, &own_v6_ctx);
        assert_eq!(own_v6.target_policy, "Tailscale");
        assert_eq!(
            own_v6.matched_rule,
            "AND,((DOMAIN-SUFFIX,ts.net),(IP-CIDR6,fd7a:115c:a1e0::/48))"
        );

        let funnel_params = ExplainParams {
            target: "public-app.tail9999.ts.net".to_owned(),
            process: None,
            process_path: None,
            port: Some(10000),
        };
        let funnel_ctx = ExplainContext {
            resolved_ips: vec!["198.51.100.42".parse().expect("public funnel ipv4")],
            ..own_v6_ctx
        };
        let funnel = explain_route(&funnel_params, &funnel_ctx);
        assert_eq!(funnel.target_policy, "Proxy");
        assert_eq!(funnel.matched_source, "final_fallback");
    }

    #[test]
    fn domain_wildcard_matches_single_label_star_and_multi_label_plus() {
        assert!(wildcard_matches("*.example.com", "api.example.com"));
        assert!(!wildcard_matches("*.example.com", "a.b.example.com"));
        assert!(!wildcard_matches("*.example.com", "example.com"));
        assert!(wildcard_matches("+.example.com", "example.com"));
        assert!(wildcard_matches("+.example.com", "api.example.com"));
        assert!(wildcard_matches("+.example.com", "a.b.example.com"));
        assert!(wildcard_matches("a?.example.com", "ab.example.com"));
        assert!(!wildcard_matches("a?.example.com", "a..example.com"));
    }
}
