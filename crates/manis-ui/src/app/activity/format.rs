use std::net::IpAddr;

use manis_mihomo::Connection;

use super::{ActivityRouteFilter, search::user_route_stages};
use crate::{
    app::ManualRulePrefill,
    localization::{Language, copy},
    manual_rule::ManualRuleKind,
};

/// What the rule editor should be prefilled with when a connection row is clicked.
pub(super) struct RuleDraft {
    pub(super) kind: ManualRuleKind,
    pub(super) value: String,
    /// The process name and executable path this connection reported, offered as chips.
    pub(super) prefills: Vec<ManualRulePrefill>,
}

/// The route the kernel observed for one connection, in the order a user reads it.
///
/// `exit` keeps the raw stage so the view can decide whether it is a node with a measured
/// delay, a direct connection or a rejection.
pub(super) struct RouteChain {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) rule: String,
    pub(super) group: Option<String>,
    pub(super) exit: Option<String>,
}

pub(super) fn classify_connection_route(connection: &Connection) -> ActivityRouteFilter {
    match user_route_stages(&connection.chains).next() {
        Some("DIRECT") | None => ActivityRouteFilter::Direct,
        Some("REJECT") => ActivityRouteFilter::Rejected,
        Some(_) => ActivityRouteFilter::Proxied,
    }
}

pub(super) fn matches_route_filter(connection: &Connection, filter: ActivityRouteFilter) -> bool {
    filter == ActivityRouteFilter::All || classify_connection_route(connection) == filter
}

pub(super) fn connection_network(connection: &Connection) -> Option<&'static str> {
    let raw = connection.metadata.network.as_deref()?.trim();
    if raw.eq_ignore_ascii_case("tcp") {
        Some("TCP")
    } else if raw.eq_ignore_ascii_case("udp") {
        Some("UDP")
    } else {
        None
    }
}

pub(super) fn split_target_host_port(
    connection: &Connection,
    language: Language,
) -> (String, Option<String>) {
    let host = connection.metadata.target_host();
    let port = connection
        .metadata
        .destination_port
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    match (host, port) {
        (Some(host), Some(port)) if host.contains(':') && !host.starts_with('[') => {
            (format!("[{host}]"), Some(port.to_owned()))
        }
        (Some(host), Some(port)) => (host.to_owned(), Some(port.to_owned())),
        (Some(host), None) => (host.to_owned(), None),
        (None, Some(port)) => (copy::activity::unknown_target_port(language, port), None),
        (None, None) => (
            language
                .localized(copy::activity::UNKNOWN_TARGET)
                .to_owned(),
            None,
        ),
    }
}

/// Simplifies noisy macOS Chromium/Electron helper names (e.g. `Google Chrome Helper (Aperitif)`
/// -> `Google Chrome`) while keeping full process metadata intact for search and rule creation.
pub(in crate::app) fn humanize_process_name(raw: &str) -> &str {
    let trimmed = raw.trim();
    let basename = trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|part| !part.is_empty())
        .unwrap_or(trimmed);
    if let Some((prefix, suffix)) = basename.split_once(" Helper")
        && !prefix.is_empty()
        && (suffix.is_empty() || suffix.starts_with(" ("))
    {
        return prefix;
    }
    basename
}

pub(super) fn display_process_name(connection: &Connection) -> Option<&str> {
    connection
        .metadata
        .process
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            connection
                .metadata
                .process_path
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
        .map(humanize_process_name)
        .filter(|value| !value.is_empty())
}

pub(super) fn display_rule_parts(
    connection: &Connection,
    language: Language,
) -> (String, Option<String>) {
    let Some(kind) = connection
        .rule
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return (
            language
                .localized(copy::activity::NO_MATCHED_RULE)
                .to_owned(),
            None,
        );
    };
    let label = format_rule_kind(kind, language);
    let payload = connection
        .rule_payload
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    (label, payload)
}

pub(in crate::app) fn format_rule_kind(kind: &str, language: Language) -> String {
    let normalized = kind.to_ascii_lowercase();
    let compact = normalized.replace(['-', '_'], "");
    copy::activity::rule_kind_label(language, &compact)
        .unwrap_or(kind)
        .to_owned()
}

/// Reads the observed chain in display order, hiding the runtime groups the kernel adds.
pub(super) fn observed_route(
    connection: &Connection,
    rule_group: Option<&str>,
    language: Language,
) -> RouteChain {
    let rule_kind = connection
        .rule
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let rule = match rule_kind {
        Some(kind) => match connection
            .rule_payload
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(payload) => format!("{kind} {payload}"),
            None => kind.to_owned(),
        },
        None => language
            .localized(copy::activity::NO_MATCHED_RULE)
            .to_owned(),
    };
    let stages = user_route_stages(&connection.chains).collect::<Vec<_>>();
    let group = rule_group
        .map(str::trim)
        .filter(|group| !group.is_empty())
        .map(str::to_owned)
        .or_else(|| stages.get(1).map(|stage| (*stage).to_owned()));
    RouteChain {
        rule,
        group,
        exit: stages.first().map(|stage| (*stage).to_owned()),
    }
}

/// Picks the rule a click on this connection should create: its domain as a suffix rule, or the
/// destination address as a CIDR rule when no hostname was sniffed.
pub(super) fn rule_draft_from_connection(connection: &Connection) -> Option<RuleDraft> {
    let host = [
        connection.metadata.sniff_host.as_deref(),
        connection.metadata.host.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .find(|value| !value.is_empty());
    let mut draft = if let Some(host) = host {
        ip_or_suffix_draft(host)
    } else {
        let destination = connection.metadata.destination_ip.as_deref()?.trim();
        if destination.parse::<IpAddr>().is_err() {
            return None;
        }
        ip_or_suffix_draft(destination)
    };
    draft.prefills = process_prefills(connection, &draft.value);
    Some(draft)
}

/// The process name first and the executable path second, both trimmed, without repeats and
/// without a value the draft already holds.
fn process_prefills(connection: &Connection, draft_value: &str) -> Vec<ManualRulePrefill> {
    let mut prefills: Vec<ManualRulePrefill> = Vec::new();
    for (kind, observed) in [
        (
            ManualRuleKind::ProcessName,
            connection.metadata.process.as_deref(),
        ),
        (
            ManualRuleKind::ProcessPath,
            connection.metadata.process_path.as_deref(),
        ),
    ] {
        let Some(value) = observed.map(str::trim).filter(|value| !value.is_empty()) else {
            continue;
        };
        if value == draft_value || prefills.iter().any(|prefill| prefill.value == value) {
            continue;
        }
        prefills.push(ManualRulePrefill {
            kind,
            value: value.to_owned(),
        });
    }
    prefills
}

fn ip_or_suffix_draft(value: &str) -> RuleDraft {
    let (kind, value) = match value.parse::<IpAddr>() {
        Ok(IpAddr::V4(address)) => (ManualRuleKind::IpCidr, format!("{address}/32")),
        Ok(IpAddr::V6(address)) => (ManualRuleKind::Ip6Cidr, format!("{address}/128")),
        Err(_) => (ManualRuleKind::HostSuffix, value.to_owned()),
    };
    RuleDraft {
        kind,
        value,
        prefills: Vec::new(),
    }
}

pub(super) fn route_stage_label(stage: &str, language: Language) -> &str {
    match stage {
        "DIRECT" => language.localized(copy::common::DIRECT),
        _ => stage,
    }
}

#[cfg(test)]
pub(super) fn connection_target(connection: &Connection, language: Language) -> String {
    let (host, port) = split_target_host_port(connection, language);
    match port {
        Some(port) => format!("{host}:{port}"),
        None => host,
    }
}
