//! Shared structured routing rule model, normalization, and Mihomo profile compiler.
//!
//! Both desktop (`manis-ui`) and mobile (`manis-android`) compile user-authored rules,
//! local rule groups, remote QX/Clash rule lists, and routing modes through this module
//! so rule parsing, CIDR/ASN/GeoIP validation, and Mihomo profile assembly cannot drift
//! between platforms.

use std::fmt;

use manis_core::KernelKind;

use crate::{
    MANIS_GLOBAL_GROUP_NAME, Name, PolicyRef, Profile, ProfileMode, Rule, RuleCondition,
    UserPolicyGroupKind,
};

const MAX_PARAMETER_BYTES: usize = 1_024;
pub const MAX_CONDITIONS: usize = 4;
pub const LEGACY_GENERATED_PROXY_GROUP_NAME: &str = "Proxy";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ManualRuleKind {
    #[default]
    Host,
    HostSuffix,
    HostWildcard,
    HostKeyword,
    UserAgent,
    IpCidr,
    Ip6Cidr,
    GeoIp,
    IpAsn,
    DstPort,
    ProcessName,
    ProcessPath,
    Final,
}

impl ManualRuleKind {
    pub const ALL: [Self; 13] = [
        Self::Host,
        Self::HostSuffix,
        Self::HostWildcard,
        Self::HostKeyword,
        Self::UserAgent,
        Self::IpCidr,
        Self::Ip6Cidr,
        Self::GeoIp,
        Self::IpAsn,
        Self::DstPort,
        Self::ProcessName,
        Self::ProcessPath,
        Self::Final,
    ];

    #[must_use]
    pub const fn qx_label(self) -> &'static str {
        match self {
            Self::Host => "HOST",
            Self::HostSuffix => "HOST-SUFFIX",
            Self::HostWildcard => "HOST-WILDCARD",
            Self::HostKeyword => "HOST-KEYWORD",
            Self::UserAgent => "USER-AGENT",
            Self::IpCidr => "IP-CIDR",
            Self::Ip6Cidr => "IP6-CIDR",
            Self::GeoIp => "GEOIP",
            Self::IpAsn => "IP-ASN",
            Self::DstPort => "DST-PORT",
            Self::ProcessName => "PROCESS-NAME",
            Self::ProcessPath => "PROCESS-PATH",
            Self::Final => "FINAL",
        }
    }

    #[must_use]
    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Host => "DOMAIN",
            Self::HostSuffix => "DOMAIN-SUFFIX",
            Self::HostWildcard => "DOMAIN-WILDCARD",
            Self::HostKeyword => "DOMAIN-KEYWORD",
            Self::UserAgent => "USER-AGENT",
            Self::IpCidr => "IP-CIDR",
            Self::Ip6Cidr => "IP6-CIDR",
            Self::GeoIp => "GEOIP",
            Self::IpAsn => "IP-ASN",
            Self::DstPort => "DST-PORT",
            Self::ProcessName => "PROCESS-NAME",
            Self::ProcessPath => "PROCESS-PATH",
            Self::Final => "FINAL",
        }
    }

    #[must_use]
    pub const fn storage_key(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::HostSuffix => "host-suffix",
            Self::HostWildcard => "host-wildcard",
            Self::HostKeyword => "host-keyword",
            Self::UserAgent => "user-agent",
            Self::IpCidr => "ip-cidr",
            Self::Ip6Cidr => "ip6-cidr",
            Self::GeoIp => "geoip",
            Self::IpAsn => "ip-asn",
            Self::DstPort => "dst-port",
            Self::ProcessName => "process-name",
            Self::ProcessPath => "process-path",
            Self::Final => "final",
        }
    }

    #[must_use]
    pub fn from_storage_key(value: &str) -> Option<Self> {
        Some(match value {
            "host" => Self::Host,
            "host-suffix" => Self::HostSuffix,
            "host-wildcard" => Self::HostWildcard,
            "host-keyword" => Self::HostKeyword,
            "user-agent" => Self::UserAgent,
            "ip-cidr" => Self::IpCidr,
            "ip6-cidr" => Self::Ip6Cidr,
            "geoip" => Self::GeoIp,
            "ip-asn" => Self::IpAsn,
            "dst-port" => Self::DstPort,
            "process-name" => Self::ProcessName,
            "process-path" => Self::ProcessPath,
            "final" => Self::Final,
            _ => return None,
        })
    }

    #[must_use]
    pub const fn supported_by(self, kernel: KernelKind) -> bool {
        match self {
            Self::UserAgent => false,
            Self::IpAsn | Self::ProcessName | Self::ProcessPath => {
                matches!(kernel, KernelKind::Mihomo)
            }
            _ => true,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManualRuleCondition {
    kind: ManualRuleKind,
    parameter: String,
}

impl ManualRuleCondition {
    #[must_use]
    pub const fn kind(&self) -> ManualRuleKind {
        self.kind
    }

    #[must_use]
    pub fn parameter(&self) -> &str {
        &self.parameter
    }

    fn to_profile_condition(&self) -> Result<RuleCondition, ManualRuleCompileError> {
        Ok(match self.kind {
            ManualRuleKind::Host => RuleCondition::Domain(self.parameter.clone()),
            ManualRuleKind::HostSuffix => RuleCondition::DomainSuffix(self.parameter.clone()),
            ManualRuleKind::HostWildcard => RuleCondition::DomainWildcard(self.parameter.clone()),
            ManualRuleKind::HostKeyword => RuleCondition::DomainKeyword(self.parameter.clone()),
            ManualRuleKind::UserAgent => {
                return Err(ManualRuleCompileError::UnsupportedType(self.kind));
            }
            ManualRuleKind::IpCidr | ManualRuleKind::Ip6Cidr => RuleCondition::IpCidr {
                value: self.parameter.clone(),
                no_resolve: true,
            },
            ManualRuleKind::GeoIp => RuleCondition::GeoIp {
                country: self.parameter.clone(),
                no_resolve: false,
            },
            ManualRuleKind::IpAsn => RuleCondition::IpAsn {
                asn: self
                    .parameter
                    .parse()
                    .map_err(|_error| ManualRuleCompileError::CorruptValue)?,
                no_resolve: true,
            },
            ManualRuleKind::DstPort => RuleCondition::DstPort(
                self.parameter
                    .parse()
                    .map_err(|_error| ManualRuleCompileError::CorruptValue)?,
            ),
            ManualRuleKind::ProcessName => RuleCondition::ProcessName(self.parameter.clone()),
            ManualRuleKind::ProcessPath => RuleCondition::ProcessPath(self.parameter.clone()),
            ManualRuleKind::Final => return Err(ManualRuleCompileError::CorruptValue),
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ManualRuleMatcher {
    Conditions(Vec<ManualRuleCondition>),
    Final,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManualRule {
    matcher: ManualRuleMatcher,
    target: Name,
    enabled: bool,
}

impl ManualRule {
    /// Parses a single-condition manual rule.
    ///
    /// # Errors
    /// Returns [`ManualRuleError`] if the condition parameter or policy target is invalid.
    pub fn parse(
        kind: ManualRuleKind,
        parameter: &str,
        target: &str,
    ) -> Result<Self, ManualRuleError> {
        Self::parse_conditions(vec![(kind, parameter.to_owned())], target)
    }

    /// Parses a manual rule with 1..=[`MAX_CONDITIONS`] `AND`-combined conditions (or `FINAL`).
    ///
    /// # Errors
    /// Returns [`ManualRuleError`] if any condition, combination, or policy target is invalid.
    pub fn parse_conditions(
        conditions: Vec<(ManualRuleKind, String)>,
        target: &str,
    ) -> Result<Self, ManualRuleError> {
        if conditions.is_empty() {
            return Err(ManualRuleError::Empty);
        }
        if conditions.len() > MAX_CONDITIONS {
            return Err(ManualRuleError::TooManyConditions);
        }
        if conditions
            .iter()
            .any(|(kind, _parameter)| *kind == ManualRuleKind::Final)
        {
            if conditions.len() != 1 {
                return Err(ManualRuleError::FinalMustStandAlone);
            }
            if !conditions[0].1.trim().is_empty() {
                return Err(ManualRuleError::FinalHasNoParameter);
            }
            return Self::final_rule(target);
        }
        let conditions = conditions
            .into_iter()
            .map(|(kind, parameter)| {
                normalize_parameter(kind, &parameter)
                    .map(|parameter| ManualRuleCondition { kind, parameter })
            })
            .collect::<Result<Vec<_>, _>>()?;
        for (index, condition) in conditions.iter().enumerate() {
            if conditions[..index].contains(condition) {
                return Err(ManualRuleError::DuplicateCondition);
            }
        }
        let target = Name::parse(target).map_err(|_error| ManualRuleError::InvalidPolicy)?;
        Ok(Self {
            matcher: ManualRuleMatcher::Conditions(conditions),
            target,
            enabled: true,
        })
    }

    /// Constructs a parameterless terminal (`FINAL` / `MATCH`) rule.
    ///
    /// # Errors
    /// Returns [`ManualRuleError::InvalidPolicy`] when `target` is not a valid policy name.
    pub fn final_rule(target: &str) -> Result<Self, ManualRuleError> {
        let target = Name::parse(target).map_err(|_error| ManualRuleError::InvalidPolicy)?;
        Ok(Self {
            matcher: ManualRuleMatcher::Final,
            target,
            enabled: true,
        })
    }

    #[must_use]
    pub fn conditions(&self) -> &[ManualRuleCondition] {
        match &self.matcher {
            ManualRuleMatcher::Conditions(conditions) => conditions,
            ManualRuleMatcher::Final => &[],
        }
    }

    #[must_use]
    pub const fn is_final(&self) -> bool {
        matches!(&self.matcher, ManualRuleMatcher::Final)
    }

    #[must_use]
    pub fn target(&self) -> &str {
        self.target.as_str()
    }

    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Re-points the rule, used when its enclosing group changes target policy.
    ///
    /// # Errors
    /// Returns [`ManualRuleError::InvalidPolicy`] when `target` is not a valid policy name.
    pub fn retarget(&mut self, target: &str) -> Result<(), ManualRuleError> {
        self.target = Name::parse(target).map_err(|_error| ManualRuleError::InvalidPolicy)?;
        Ok(())
    }

    #[must_use]
    pub fn same_definition(&self, other: &Self) -> bool {
        self.matcher == other.matcher && self.target == other.target
    }

    fn to_profile_rule(
        &self,
        legacy_proxy_target: Option<&PolicyRef>,
    ) -> Result<Rule, ManualRuleCompileError> {
        self.to_profile_rule_for(policy_ref(&self.target, legacy_proxy_target))
    }

    /// Compiles with a caller-chosen policy, so a local group decides where its rules go.
    fn to_profile_rule_for(&self, policy: PolicyRef) -> Result<Rule, ManualRuleCompileError> {
        if self.is_final() {
            return Ok(Rule::Match { policy });
        }
        let conditions = self.conditions();
        if conditions.len() > 1 {
            return Ok(Rule::All {
                conditions: conditions
                    .iter()
                    .map(ManualRuleCondition::to_profile_condition)
                    .collect::<Result<Vec<_>, _>>()?,
                policy,
            });
        }
        let condition = conditions[0].to_profile_condition()?;
        Ok(match condition {
            RuleCondition::Domain(value) => Rule::Domain { value, policy },
            RuleCondition::DomainKeyword(value) => Rule::DomainKeyword { value, policy },
            RuleCondition::DomainSuffix(value) => Rule::DomainSuffix { value, policy },
            RuleCondition::DomainWildcard(value) => Rule::DomainWildcard { value, policy },
            RuleCondition::IpCidr { value, no_resolve } => Rule::IpCidr {
                value,
                policy,
                no_resolve,
            },
            RuleCondition::IpAsn { asn, no_resolve } => Rule::IpAsn {
                asn,
                policy,
                no_resolve,
            },
            RuleCondition::GeoIp {
                country,
                no_resolve,
            } => Rule::GeoIp {
                country,
                policy,
                no_resolve,
            },
            RuleCondition::DstPort(port) => Rule::DstPort { port, policy },
            RuleCondition::ProcessName(value) => Rule::ProcessName { value, policy },
            RuleCondition::ProcessPath(value) => Rule::ProcessPath { value, policy },
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManualRuleError {
    Empty,
    InvalidDomain,
    InvalidWildcard,
    InvalidKeyword,
    InvalidIpv4Cidr,
    InvalidIpv6Cidr,
    InvalidGeoIp,
    InvalidAsn,
    InvalidDestinationPort,
    InvalidProcessName,
    InvalidProcessPath,
    InvalidPolicy,
    UnsupportedByKernel,
    Duplicate,
    DuplicateCondition,
    TooManyConditions,
    FinalMustStandAlone,
    FinalHasNoParameter,
    FinalAlreadyExists,
    FinalOnlyInManualList,
}

impl fmt::Display for ManualRuleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl std::error::Error for ManualRuleError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManualRuleEditError {
    Missing,
    Duplicate,
    FinalAlreadyExists,
}

/// Replaces the rule at `index`, preserving its enabled flag and enforcing uniqueness.
///
/// # Errors
/// Returns [`ManualRuleEditError`] if `index` is out of bounds, the replacement duplicates
/// another rule, or a second `FINAL` rule would be introduced.
pub fn replace_manual_rule(
    rules: &mut [ManualRule],
    index: usize,
    mut replacement: ManualRule,
) -> Result<ManualRule, ManualRuleEditError> {
    if index >= rules.len() {
        return Err(ManualRuleEditError::Missing);
    }
    if rules
        .iter()
        .enumerate()
        .any(|(candidate_index, candidate)| {
            candidate_index != index && candidate.same_definition(&replacement)
        })
    {
        return Err(ManualRuleEditError::Duplicate);
    }
    if replacement.is_final()
        && rules
            .iter()
            .enumerate()
            .any(|(candidate_index, candidate)| candidate_index != index && candidate.is_final())
    {
        return Err(ManualRuleEditError::FinalAlreadyExists);
    }
    replacement.enabled = rules[index].enabled;
    Ok(std::mem::replace(&mut rules[index], replacement))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManualRuleCompileError {
    UnsupportedType(ManualRuleKind),
    CorruptValue,
    MultipleFinalRules,
}

impl fmt::Display for ManualRuleCompileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedType(kind) => write!(
                formatter,
                "the active kernel cannot represent a {} manual routing rule exactly",
                kind.qx_label()
            ),
            Self::CorruptValue => formatter.write_str("manual routing rule value is invalid"),
            Self::MultipleFinalRules => {
                formatter.write_str("only one FINAL routing rule may be configured")
            }
        }
    }
}

impl std::error::Error for ManualRuleCompileError {}

/// Resolves the implicit fallback target for legacy `"Proxy"` rules when the profile has no
/// user-defined group literally named `"Proxy"`.
#[must_use]
pub fn legacy_proxy_target(profile: &Profile) -> Option<PolicyRef> {
    let has_user_named_proxy = profile
        .groups
        .iter()
        .any(|group| group.name.as_str() == LEGACY_GENERATED_PROXY_GROUP_NAME);
    (!has_user_named_proxy)
        .then(|| {
            profile
                .groups
                .iter()
                .find(|group| group.name.as_str() != MANIS_GLOBAL_GROUP_NAME)
                .or_else(|| profile.groups.first())
                .map(|group| PolicyRef::Group(group.name.clone()))
        })
        .flatten()
}

/// Inserts compiled rules right before the first terminal `MATCH` rule (or at the end).
pub fn insert_rules_before_match(profile: &mut Profile, compiled: Vec<Rule>) {
    let insert_at = profile
        .rules
        .iter()
        .position(|rule| matches!(rule, Rule::Match { .. }))
        .unwrap_or(profile.rules.len());
    profile.rules.splice(insert_at..insert_at, compiled);
}

fn policy_ref(target: &Name, legacy_proxy_target: Option<&PolicyRef>) -> PolicyRef {
    match target.as_str() {
        "DIRECT" => PolicyRef::Direct,
        "REJECT" => PolicyRef::Reject,
        LEGACY_GENERATED_PROXY_GROUP_NAME => legacy_proxy_target
            .cloned()
            .unwrap_or_else(|| PolicyRef::Group(target.clone())),
        _ => PolicyRef::Group(target.clone()),
    }
}

fn reject_unsupported_types(
    rules: &[ManualRule],
    kernel: KernelKind,
) -> Result<(), ManualRuleCompileError> {
    for rule in rules.iter().filter(|rule| rule.enabled && !rule.is_final()) {
        if let Some(condition) = rule
            .conditions()
            .iter()
            .find(|condition| !condition.kind.supported_by(kernel))
        {
            return Err(ManualRuleCompileError::UnsupportedType(condition.kind));
        }
    }
    Ok(())
}

/// Appends enabled non-final manual rules before any terminal `MATCH` rule.
///
/// # Errors
/// Returns [`ManualRuleCompileError`] if a rule uses a type unsupported by `kernel`.
pub fn append_manual_non_final_rules(
    profile: &mut Profile,
    rules: &[ManualRule],
    kernel: KernelKind,
) -> Result<(), ManualRuleCompileError> {
    reject_unsupported_types(rules, kernel)?;
    let legacy_proxy_target = legacy_proxy_target(profile);
    let compiled = rules
        .iter()
        .filter(|rule| rule.enabled && !rule.is_final())
        .map(|rule| rule.to_profile_rule(legacy_proxy_target.as_ref()))
        .collect::<Result<Vec<_>, _>>()?;
    insert_rules_before_match(profile, compiled);
    Ok(())
}

/// Replaces any existing terminal `MATCH` rule when an enabled manual `FINAL` rule is present.
///
/// # Errors
/// Returns [`ManualRuleCompileError::MultipleFinalRules`] if more than one enabled `FINAL` exists.
pub fn apply_manual_final_rule(
    profile: &mut Profile,
    rules: &[ManualRule],
) -> Result<(), ManualRuleCompileError> {
    let legacy_proxy_target = legacy_proxy_target(profile);
    let mut final_rules = rules.iter().filter(|rule| rule.enabled && rule.is_final());
    let terminal = final_rules.next();
    if final_rules.next().is_some() {
        return Err(ManualRuleCompileError::MultipleFinalRules);
    }
    let terminal = terminal
        .map(|terminal| terminal.to_profile_rule(legacy_proxy_target.as_ref()))
        .transpose()?;

    if let Some(terminal) = terminal {
        profile
            .rules
            .retain(|rule| !matches!(rule, Rule::Match { .. }));
        profile.rules.push(terminal);
    }
    Ok(())
}

/// Appends both non-final and terminal manual rules onto `profile`.
///
/// # Errors
/// Returns [`ManualRuleCompileError`] on unsupported rule kinds or duplicate `FINAL` rules.
pub fn append_manual_rules(
    profile: &mut Profile,
    rules: &[ManualRule],
    kernel: KernelKind,
) -> Result<(), ManualRuleCompileError> {
    reject_unsupported_types(rules, kernel)?;
    let legacy_proxy_target = legacy_proxy_target(profile);
    let compiled = rules
        .iter()
        .filter(|rule| rule.enabled && !rule.is_final())
        .map(|rule| rule.to_profile_rule(legacy_proxy_target.as_ref()))
        .collect::<Result<Vec<_>, _>>()?;

    let mut final_rules = rules.iter().filter(|rule| rule.enabled && rule.is_final());
    let terminal = final_rules.next();
    if final_rules.next().is_some() {
        return Err(ManualRuleCompileError::MultipleFinalRules);
    }
    let terminal = terminal
        .map(|terminal| terminal.to_profile_rule(legacy_proxy_target.as_ref()))
        .transpose()?;

    insert_rules_before_match(profile, compiled);

    if let Some(terminal) = terminal {
        profile
            .rules
            .retain(|rule| !matches!(rule, Rule::Match { .. }));
        profile.rules.push(terminal);
    }
    Ok(())
}

/// Appends one local group's rules with the group's target policy pinned for every rule.
///
/// `FINAL` is manual-only, so any stored `FINAL` rule inside a local group is skipped instead
/// of compiled. Returns how many rules were skipped that way.
///
/// # Errors
/// Returns [`ManualRuleCompileError`] if a rule uses a type unsupported by `kernel`.
pub fn append_local_routing_group_rules(
    profile: &mut Profile,
    rules: &[ManualRule],
    target_policy: &Name,
    kernel: KernelKind,
) -> Result<usize, ManualRuleCompileError> {
    reject_unsupported_types(rules, kernel)?;
    let policy = policy_ref(target_policy, legacy_proxy_target(profile).as_ref());
    let mut skipped_final = 0;
    let compiled = rules
        .iter()
        .filter(|rule| rule.enabled)
        .filter_map(|rule| {
            if rule.is_final() {
                skipped_final += 1;
                return None;
            }
            Some(rule.to_profile_rule_for(policy.clone()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    insert_rules_before_match(profile, compiled);
    Ok(skipped_final)
}

/// Resolves a case-insensitive policy target (`DIRECT`, `REJECT`, `PROXY`/`GLOBAL`, or a
/// declared policy group name) against `group_names`.
#[must_use]
pub fn resolve_policy_ref(
    raw: &str,
    group_names: &[String],
    global_group: &str,
) -> Option<PolicyRef> {
    let raw = raw.trim();
    if raw.eq_ignore_ascii_case("DIRECT") {
        return Some(PolicyRef::Direct);
    }
    if raw.eq_ignore_ascii_case("REJECT") {
        return Some(PolicyRef::Reject);
    }
    if raw.eq_ignore_ascii_case("PROXY") || raw.eq_ignore_ascii_case("GLOBAL") {
        return Name::parse(global_group).ok().map(PolicyRef::Group);
    }
    group_names
        .iter()
        .find(|name| name.eq_ignore_ascii_case(raw))
        .and_then(|name| Name::parse(name).ok())
        .map(PolicyRef::Group)
}

/// Parses a routing mode string (`"rule"`, `"global"`, `"direct"`), defaulting to `Rule`.
#[must_use]
pub fn parse_profile_mode(value: &str) -> ProfileMode {
    match value.trim().to_ascii_lowercase().as_str() {
        "global" => ProfileMode::Global,
        "direct" => ProfileMode::Direct,
        _ => ProfileMode::Rule,
    }
}

/// Resolves a strategy string (`"select"`, `"urltest"`, `"url-test"`, `"lowest-latency"`,
/// `"url-latency-benchmark"`) into a [`UserPolicyGroupKind`].
#[must_use]
pub fn resolve_policy_group_kind(
    strategy: &str,
    tolerance: Option<u16>,
    interval_secs: Option<u32>,
) -> UserPolicyGroupKind {
    let strategy = strategy.trim();
    if strategy.eq_ignore_ascii_case("urltest")
        || strategy.eq_ignore_ascii_case("url-test")
        || strategy.eq_ignore_ascii_case("lowest-latency")
        || strategy.eq_ignore_ascii_case("url-latency-benchmark")
    {
        UserPolicyGroupKind::UrlTest {
            tolerance: tolerance.unwrap_or(50),
            interval_secs: interval_secs.unwrap_or(300),
        }
    } else {
        UserPolicyGroupKind::Select
    }
}

/// Error returned when a single structured rule entry (`kind`, `value`) cannot be converted to a
/// Mihomo [`Rule`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StructuredRuleError {
    InvalidValue,
    InvalidCidr,
    InvalidCountryCode,
    InvalidAsn,
    InvalidPort,
    InvalidProcessPath,
    UnsupportedKind(String),
}

/// Converts a single structured rule entry (`kind`, `value`, resolved `policy`) into a [`Rule`],
/// sharing validation with desktop manual rules (`ipnet` CIDR parsing, 2-letter ISO country code,
/// non-zero ASN/port, and path-separator process path check).
///
/// # Errors
/// Returns [`StructuredRuleError`] explaining why the entry was rejected.
pub fn parse_structured_rule_entry(
    kind: &str,
    value: &str,
    policy: PolicyRef,
) -> Result<Rule, StructuredRuleError> {
    let normalized_kind = kind.trim().to_ascii_uppercase();
    let value = value.trim();
    if value.is_empty()
        || value.len() > MAX_PARAMETER_BYTES
        || value.contains(',')
        || value.chars().any(char::is_control)
    {
        return Err(StructuredRuleError::InvalidValue);
    }
    Ok(match normalized_kind.as_str() {
        "DOMAIN" | "HOST" => Rule::Domain {
            value: value.to_owned(),
            policy,
        },
        "DOMAIN-SUFFIX" | "HOST-SUFFIX" => Rule::DomainSuffix {
            value: value.to_owned(),
            policy,
        },
        "DOMAIN-KEYWORD" | "HOST-KEYWORD" => Rule::DomainKeyword {
            value: value.to_owned(),
            policy,
        },
        "DOMAIN-WILDCARD" | "HOST-WILDCARD" => Rule::DomainWildcard {
            value: value.to_owned(),
            policy,
        },
        "IP-CIDR" | "IP6-CIDR" => {
            if !is_valid_ip_cidr(value) {
                return Err(StructuredRuleError::InvalidCidr);
            }
            Rule::IpCidr {
                value: value.to_owned(),
                policy,
                no_resolve: true,
            }
        }
        "GEOIP" => {
            if !is_country_code(value) {
                return Err(StructuredRuleError::InvalidCountryCode);
            }
            Rule::GeoIp {
                country: value.to_ascii_uppercase(),
                policy,
                no_resolve: false,
            }
        }
        "IP-ASN" => {
            let asn = parse_asn(value).ok_or(StructuredRuleError::InvalidAsn)?;
            Rule::IpAsn {
                asn,
                policy,
                no_resolve: true,
            }
        }
        "DST-PORT" => {
            let port = value
                .parse::<u16>()
                .ok()
                .filter(|&port| port != 0)
                .ok_or(StructuredRuleError::InvalidPort)?;
            Rule::DstPort { port, policy }
        }
        "PROCESS-NAME" => Rule::ProcessName {
            value: value.to_owned(),
            policy,
        },
        "PROCESS-PATH" => {
            if !is_process_path(value) {
                return Err(StructuredRuleError::InvalidProcessPath);
            }
            Rule::ProcessPath {
                value: value.to_owned(),
                policy,
            }
        }
        _ => return Err(StructuredRuleError::UnsupportedKind(kind.to_owned())),
    })
}

/// Normalizes both Quantumult X (`HOST-SUFFIX,example.com,Policy`) and Clash rule-provider
/// payload (`- DOMAIN-SUFFIX,example.com`, `- '+.example.com'`, `- 192.0.2.0/24`) lines into
/// 3-field QX lines whose policy column is replaced with `"TARGET"`.
#[must_use]
pub fn normalize_remote_rule_content(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    for raw_line in content.lines() {
        let mut line = raw_line.trim();
        if line.is_empty()
            || line.starts_with('#')
            || line.starts_with("//")
            || line.starts_with(';')
            || line.eq_ignore_ascii_case("payload:")
        {
            continue;
        }
        if let Some(rest) = line.strip_prefix('-') {
            line = rest.trim();
        }
        if let Some(unquoted) = line
            .strip_prefix('\'')
            .and_then(|rest| rest.strip_suffix('\''))
            .or_else(|| {
                line.strip_prefix('"')
                    .and_then(|rest| rest.strip_suffix('"'))
            })
        {
            line = unquoted.trim();
        }
        if line.is_empty() {
            continue;
        }
        let fields = line.split(',').map(str::trim).collect::<Vec<_>>();
        match fields.as_slice() {
            [] => {}
            [single] => {
                if let Some(suffix) = single.strip_prefix("+.") {
                    if !suffix.is_empty() {
                        out.push_str("DOMAIN-SUFFIX,");
                        out.push_str(suffix);
                        out.push_str(",TARGET\n");
                    }
                } else if single.contains('/') {
                    let kind = if single.contains(':') {
                        "IP6-CIDR"
                    } else {
                        "IP-CIDR"
                    };
                    out.push_str(kind);
                    out.push(',');
                    out.push_str(single);
                    out.push_str(",TARGET\n");
                } else {
                    out.push_str("DOMAIN,");
                    out.push_str(single);
                    out.push_str(",TARGET\n");
                }
            }
            [kind, value, ..] => {
                if !kind.eq_ignore_ascii_case("FINAL") && !kind.eq_ignore_ascii_case("MATCH") {
                    out.push_str(kind);
                    out.push(',');
                    out.push_str(value);
                    out.push_str(",TARGET\n");
                }
            }
        }
    }
    out
}

fn normalize_parameter(kind: ManualRuleKind, parameter: &str) -> Result<String, ManualRuleError> {
    let value = parameter.trim();
    if value.is_empty() {
        return Err(ManualRuleError::Empty);
    }
    if value.len() > MAX_PARAMETER_BYTES
        || value.contains([',', '\t', '\n', '\r'])
        || value.chars().any(char::is_control)
    {
        return Err(match kind {
            ManualRuleKind::Host | ManualRuleKind::HostSuffix => ManualRuleError::InvalidDomain,
            ManualRuleKind::HostWildcard => ManualRuleError::InvalidWildcard,
            ManualRuleKind::IpCidr => ManualRuleError::InvalidIpv4Cidr,
            ManualRuleKind::Ip6Cidr => ManualRuleError::InvalidIpv6Cidr,
            ManualRuleKind::GeoIp => ManualRuleError::InvalidGeoIp,
            ManualRuleKind::IpAsn => ManualRuleError::InvalidAsn,
            ManualRuleKind::DstPort => ManualRuleError::InvalidDestinationPort,
            ManualRuleKind::ProcessName => ManualRuleError::InvalidProcessName,
            ManualRuleKind::ProcessPath => ManualRuleError::InvalidProcessPath,
            _ => ManualRuleError::InvalidKeyword,
        });
    }
    match kind {
        ManualRuleKind::Host | ManualRuleKind::HostSuffix => {
            let value = value.to_ascii_lowercase();
            is_domain(&value)
                .then_some(value)
                .ok_or(ManualRuleError::InvalidDomain)
        }
        ManualRuleKind::HostWildcard => {
            let value = value.to_ascii_lowercase();
            is_domain_wildcard(&value)
                .then_some(value)
                .ok_or(ManualRuleError::InvalidWildcard)
        }
        ManualRuleKind::HostKeyword | ManualRuleKind::UserAgent | ManualRuleKind::ProcessName => {
            Ok(value.to_owned())
        }
        ManualRuleKind::ProcessPath => is_process_path(value)
            .then(|| value.to_owned())
            .ok_or(ManualRuleError::InvalidProcessPath),
        ManualRuleKind::IpCidr => normalize_cidr(value, false),
        ManualRuleKind::Ip6Cidr => normalize_cidr(value, true),
        ManualRuleKind::GeoIp => {
            let value = value.to_ascii_uppercase();
            is_country_code(&value)
                .then_some(value)
                .ok_or(ManualRuleError::InvalidGeoIp)
        }
        ManualRuleKind::IpAsn => value
            .parse::<u32>()
            .ok()
            .filter(|asn| *asn > 0)
            .map(|asn| asn.to_string())
            .ok_or(ManualRuleError::InvalidAsn),
        ManualRuleKind::DstPort => value
            .parse::<u16>()
            .ok()
            .filter(|port| *port > 0)
            .map(|port| port.to_string())
            .ok_or(ManualRuleError::InvalidDestinationPort),
        ManualRuleKind::Final => Err(ManualRuleError::FinalHasNoParameter),
    }
}

fn is_domain(value: &str) -> bool {
    value.len() <= 253
        && value.contains('.')
        && value.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn is_domain_wildcard(value: &str) -> bool {
    value.len() <= 253
        && value.contains('.')
        && !value.starts_with('.')
        && !value.ends_with('.')
        && !value.contains("..")
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'*' | b'?')
        })
}

fn is_valid_ip_cidr(value: &str) -> bool {
    if value
        .split_once('/')
        .is_none_or(|(_, prefix)| prefix.is_empty() || !prefix.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    value.parse::<ipnet::IpNet>().is_ok()
}

fn is_country_code(value: &str) -> bool {
    value.len() == 2 && value.bytes().all(|byte| byte.is_ascii_alphabetic())
}

fn is_process_path(value: &str) -> bool {
    value.contains('/') || value.contains('\\')
}

fn parse_asn(value: &str) -> Option<u32> {
    value
        .strip_prefix("AS")
        .or_else(|| value.strip_prefix("as"))
        .unwrap_or(value)
        .parse::<u32>()
        .ok()
        .filter(|&asn| asn != 0)
}

fn normalize_cidr(value: &str, ipv6: bool) -> Result<String, ManualRuleError> {
    let error = if ipv6 {
        ManualRuleError::InvalidIpv6Cidr
    } else {
        ManualRuleError::InvalidIpv4Cidr
    };
    if value
        .split_once('/')
        .is_none_or(|(_, prefix)| prefix.starts_with('+'))
    {
        return Err(error);
    }
    if ipv6 {
        value
            .parse::<ipnet::Ipv6Net>()
            .map(|net| net.to_string())
            .map_err(|_| error)
    } else {
        value
            .parse::<ipnet::Ipv4Net>()
            .map(|net| net.to_string())
            .map_err(|_| error)
    }
}
