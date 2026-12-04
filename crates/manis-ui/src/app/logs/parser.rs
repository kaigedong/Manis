use std::net::IpAddr;

pub(crate) use manis_mihomo::{ParsedTrafficLog, parse_mihomo_traffic_log};

use crate::app::ManualRulePrefill;
use crate::manual_rule::ManualRuleKind;

pub(super) struct LogRuleDraft {
    pub(super) kind: ManualRuleKind,
    pub(super) value: String,
    pub(super) policy_hint: Option<String>,
    pub(super) prefills: Vec<ManualRulePrefill>,
}

pub(super) fn rule_draft_from_traffic_log(parsed: &ParsedTrafficLog<'_>) -> LogRuleDraft {
    let host = parsed
        .target_host
        .trim_start_matches('[')
        .trim_end_matches(']');
    let (kind, value) = match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(address)) => (ManualRuleKind::IpCidr, format!("{address}/32")),
        Ok(IpAddr::V6(address)) => (ManualRuleKind::Ip6Cidr, format!("{address}/128")),
        Err(_) => (ManualRuleKind::HostSuffix, host.to_owned()),
    };
    let mut prefills = Vec::new();
    if let Some(process) = parsed.process.map(str::trim).filter(|p| !p.is_empty())
        && process != value
    {
        prefills.push(ManualRulePrefill {
            kind: ManualRuleKind::ProcessName,
            value: process.to_owned(),
        });
    }
    let policy_hint = Some(parsed.group.unwrap_or(parsed.exit).to_owned());
    LogRuleDraft {
        kind,
        value,
        policy_hint,
        prefills,
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_mihomo_traffic_log, rule_draft_from_traffic_log};
    use crate::manual_rule::ManualRuleKind;

    #[test]
    fn builds_rule_draft_from_direct_ip_traffic_log() {
        let direct =
            "[TCP] 198.18.0.1:51765(WeChat) --> 36.155.182.16:80 match GeoIP(cn) using DIRECT";
        let parsed = parse_mihomo_traffic_log(direct).expect("direct log");
        let draft = rule_draft_from_traffic_log(&parsed);
        assert_eq!(draft.kind, ManualRuleKind::IpCidr);
        assert_eq!(draft.value, "36.155.182.16/32");
        assert_eq!(draft.prefills.len(), 1);
        assert_eq!(draft.prefills[0].value, "WeChat");
    }
}
