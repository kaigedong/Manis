#![forbid(unsafe_code)]

mod dns;
mod error;
mod loopback_filter;
mod manual_rule;
mod parsing;
mod policy;
mod profile;
mod render;
mod render_api;
mod render_support;
mod rules;
mod source;
mod storage;
mod tailscale;
mod validation;
mod vless;

pub use dns::ProxyDnsServer;
#[cfg(target_os = "linux")]
pub use dns::{LINUX_TUN_DEVICE, LINUX_TUN_DNS_SERVER};
pub use error::{ProfileError, WriteError};
pub use loopback_filter::{
    loopback_proxy_exclude_filter_from_provider_files, loopback_proxy_exclude_filter_from_yamls,
};
pub use manual_rule::{
    LEGACY_GENERATED_PROXY_GROUP_NAME, MAX_CONDITIONS, ManualRule, ManualRuleCompileError,
    ManualRuleCondition, ManualRuleEditError, ManualRuleError, ManualRuleKind, StructuredRuleError,
    append_local_routing_group_rules, append_manual_non_final_rules, append_manual_rules,
    apply_manual_final_rule, insert_rules_before_match, legacy_proxy_target,
    normalize_remote_rule_content, parse_profile_mode, parse_structured_rule_entry,
    replace_manual_rule, resolve_policy_group_kind, resolve_policy_ref,
};
pub use parsing::{
    QxRule, QxRuleDiagnostic, QxRuleDiagnosticKind, QxRuleImportError, QxRuleKind, QxRuleList,
};
pub use policy::{
    MANIS_EXIT_IP_PROBE_GROUP_NAME, MANIS_GLOBAL_GROUP_NAME, PolicyGroup, PolicyGroupKind,
    PolicyRef, UserPolicyGroup, UserPolicyGroupKind,
};
pub use profile::{DEFAULT_TUN_ROUTE_EXCLUDE_ADDRESSES, LogLevel, Profile, ProfileMode};
pub use render_api::{
    render_mihomo_yaml, render_mihomo_yaml_for_android, render_mihomo_yaml_with_tun,
};
pub use rules::{Rule, RuleCondition};
pub use source::{HealthCheck, Name, ProxyProvider, ProxyProviderSource, SecretUrl};
pub use storage::{replace_private_if_unchanged, write_private_atomic};
pub use tailscale::{
    MAX_TAILSCALE_SUBNETS, SecretAuthKey, TAILSCALE_IPV4_CIDR, TAILSCALE_IPV6_CIDR,
    TAILSCALE_MAGIC_DNS_SUFFIX, TAILSCALE_PROXY_NAME, TAILSCALE_STATE_DIR, TailscaleExitNode,
    TailscaleProxy, default_tailscale_hostname, normalize_ip_cidr, normalize_tailscale_control_url,
    normalize_tailscale_exit_node, normalize_tailscale_hostname,
};
pub use validation::default_proxy_dns_servers;
pub use vless::{OutboundProxy, VlessProxy};

pub(crate) use parsing::{
    decode_percent_strict, decode_query_value, is_https_url, is_plain_value, is_subscription_url,
    is_uuid, is_vless_host, optional_vless_value, parse_vless_query, parse_vless_security,
    parse_vless_server, parse_vless_transport, require_vless_encryption,
};
pub(crate) use render_support::{policy_name, render_rule};
pub(crate) use source::MAX_SECRET_URL_BYTES;
pub(crate) use validation::{
    compile_user_groups, is_rule_value, is_safe_relative_path, validate_group_filter,
    validate_groups, validate_rule,
};
pub(crate) use vless::{
    MAX_VLESS_FIELD_BYTES, VlessSecurity, VlessSecurityOptions, VlessTransport,
};

const GROUP_TEST_URL: &str = "https://www.gstatic.com/generate_204";
