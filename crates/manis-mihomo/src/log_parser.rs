//! Parser for Mihomo connection routing log lines.

/// Structured view of a standard Mihomo routing log line such as:
/// `[TCP] 198.18.0.1:51702(agy) --> daily-cloudcode-pa.googleapis.com:443 match ProcessName(agy) using 🤖 AI Platforms[node-01]`
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParsedTrafficLog<'a> {
    pub protocol: &'a str,
    pub source_addr: &'a str,
    pub process: Option<&'a str>,
    pub target_host: &'a str,
    pub target_port: Option<&'a str>,
    pub rule_kind: Option<&'a str>,
    pub rule_payload: Option<&'a str>,
    pub group: Option<&'a str>,
    pub exit: &'a str,
}

/// Parses a Mihomo connection routing log line when it matches the standard
/// `[PROTO] <src>[(<proc>)] --> <dst> [match <rule>] using <route>` syntax.
#[must_use]
pub fn parse_mihomo_traffic_log(payload: &str) -> Option<ParsedTrafficLog<'_>> {
    let rest = payload.trim().strip_prefix('[')?;
    let close_proto = rest.find(']')?;
    let protocol = rest[..close_proto].trim();
    if !matches!(protocol, "TCP" | "UDP") {
        return None;
    }
    let after_proto = rest[close_proto + 1..].trim_start();
    let (src_part, after_arrow) = after_arrow_parts(after_proto)?;
    let (source_addr, process) = split_source_and_process(src_part.trim());
    if source_addr.is_empty() {
        return None;
    }
    let (target_and_rule, using_part) = after_arrow.rsplit_once(" using ")?;
    let using_part = using_part.trim();
    if using_part.is_empty() {
        return None;
    }
    let (target_raw, rule_part) = match target_and_rule.split_once(" match ") {
        Some((target, rule)) => (target.trim(), Some(rule.trim())),
        None => (target_and_rule.trim(), None),
    };
    if target_raw.is_empty() {
        return None;
    }
    let (target_host, target_port) = split_host_and_port(target_raw);
    if target_host.is_empty() {
        return None;
    }
    let (rule_kind, rule_payload) = rule_part.map_or((None, None), parse_rule_expression);
    let (group, exit) = split_group_and_exit(using_part);
    if exit.is_empty() {
        return None;
    }

    Some(ParsedTrafficLog {
        protocol,
        source_addr,
        process,
        target_host,
        target_port,
        rule_kind,
        rule_payload,
        group,
        exit,
    })
}

fn after_arrow_parts(input: &str) -> Option<(&str, &str)> {
    input
        .split_once(" --> ")
        .or_else(|| input.split_once(" -> "))
}

fn split_source_and_process(src: &str) -> (&str, Option<&str>) {
    if src.ends_with(')')
        && let Some(open) = src.find('(')
    {
        let addr = src[..open].trim();
        let proc_name = src[open + 1..src.len() - 1].trim();
        if !addr.is_empty() && !proc_name.is_empty() {
            return (addr, Some(proc_name));
        }
    }
    (src, None)
}

fn split_host_and_port(target: &str) -> (&str, Option<&str>) {
    if let Some(rest) = target.strip_prefix('[')
        && let Some((host, after)) = rest.split_once(']')
    {
        let port = after.strip_prefix(':').filter(|p| !p.is_empty());
        return (host, port);
    }
    if let Some((host, port)) = target.rsplit_once(':')
        && !host.is_empty()
        && !port.is_empty()
        && port.bytes().all(|b| b.is_ascii_digit())
    {
        return (host, Some(port));
    }
    (target, None)
}

fn parse_rule_expression(expr: &str) -> (Option<&str>, Option<&str>) {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return (None, None);
    }
    if trimmed.ends_with(')')
        && let Some(open) = trimmed.find('(')
    {
        let kind = trimmed[..open].trim();
        let payload = trimmed[open + 1..trimmed.len() - 1].trim();
        let payload = (!payload.is_empty()).then_some(payload);
        if !kind.is_empty() {
            return (Some(kind), payload);
        }
    }
    (Some(trimmed), None)
}

fn split_group_and_exit(using_part: &str) -> (Option<&str>, &str) {
    if using_part.ends_with(']')
        && let Some(open) = using_part.rfind('[')
    {
        let group = using_part[..open].trim();
        let exit = using_part[open + 1..using_part.len() - 1].trim();
        if !exit.is_empty() {
            return ((!group.is_empty()).then_some(group), exit);
        }
    }
    (None, using_part)
}

#[cfg(test)]
mod tests {
    use super::{ParsedTrafficLog, parse_mihomo_traffic_log};

    #[test]
    fn parses_standard_mihomo_traffic_logs_including_nested_parens() {
        let chrome = "[UDP] 198.18.0.1:61394(Google Chrome Helper (Aperitif)) --> www.youtube.com:443 match Match using 🐟 Final[TW 01]";
        assert_eq!(
            parse_mihomo_traffic_log(chrome),
            Some(ParsedTrafficLog {
                protocol: "UDP",
                source_addr: "198.18.0.1:61394",
                process: Some("Google Chrome Helper (Aperitif)"),
                target_host: "www.youtube.com",
                target_port: Some("443"),
                rule_kind: Some("Match"),
                rule_payload: None,
                group: Some("🐟 Final"),
                exit: "TW 01",
            })
        );

        let probe = "[TCP] 127.0.0.1:60626 --> api.ipify.org:443 using 出口探测[AU 01]";
        assert_eq!(
            parse_mihomo_traffic_log(probe),
            Some(ParsedTrafficLog {
                protocol: "TCP",
                source_addr: "127.0.0.1:60626",
                process: None,
                target_host: "api.ipify.org",
                target_port: Some("443"),
                rule_kind: None,
                rule_payload: None,
                group: Some("出口探测"),
                exit: "AU 01",
            })
        );

        assert_eq!(parse_mihomo_traffic_log("[TCP] connection timed out"), None);
        assert_eq!(
            parse_mihomo_traffic_log("[DNS] cache lookup complete"),
            None
        );
    }
}
