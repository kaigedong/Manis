use std::fmt;
use std::path::Path;

use manis_profile::{
    MAX_TAILSCALE_SUBNETS, ProfileError, SecretAuthKey, TAILSCALE_IPV4_CIDR, TAILSCALE_IPV6_CIDR,
    TailscaleProxy, default_tailscale_hostname, normalize_ip_cidr, normalize_tailscale_control_url,
    normalize_tailscale_exit_node, normalize_tailscale_hostname,
};

use crate::local_state::TailscaleRecord;

use super::SubscriptionStoreError;

#[derive(Clone, Default, Eq, PartialEq)]
pub struct StoredTailscaleConfig {
    pub enabled: bool,
    pub auth_key: Option<SecretAuthKey>,
    pub hostname: Option<String>,
    pub control_url: Option<String>,
    pub subnet_cidrs: Vec<String>,
    pub exit_node: Option<String>,
}

impl StoredTailscaleConfig {
    #[must_use]
    pub fn effective_hostname(&self) -> String {
        self.hostname
            .clone()
            .unwrap_or_else(|| default_tailscale_hostname().to_owned())
    }

    #[must_use]
    pub fn is_empty_default(&self) -> bool {
        !self.enabled
            && self.auth_key.is_none()
            && self.hostname.is_none()
            && self.control_url.is_none()
            && self.subnet_cidrs.is_empty()
            && self.exit_node.is_none()
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn to_proxy(&self) -> Result<TailscaleProxy, ProfileError> {
        TailscaleProxy::managed(
            self.hostname.as_deref(),
            self.auth_key.clone(),
            self.exit_node.as_deref(),
        )?
        .with_control_url(self.control_url.as_deref())
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn normalized(self) -> Result<Self, ProfileError> {
        let hostname = match self.hostname.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(value) => Some(normalize_tailscale_hostname(Some(value))?),
        };
        let control_url = normalize_tailscale_control_url(self.control_url.as_deref())?;
        let exit_node = normalize_tailscale_exit_node(self.exit_node.as_deref())?;
        if self.subnet_cidrs.len() > MAX_TAILSCALE_SUBNETS {
            return Err(ProfileError::InvalidValue("Tailscale subnet CIDR"));
        }
        let mut subnet_cidrs = Vec::with_capacity(self.subnet_cidrs.len());
        for raw in self.subnet_cidrs {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let normalized = normalize_ip_cidr(trimmed)?;
            if normalized == TAILSCALE_IPV4_CIDR
                || normalized == TAILSCALE_IPV6_CIDR
                || subnet_cidrs.contains(&normalized)
            {
                continue;
            }
            subnet_cidrs.push(normalized);
        }
        Ok(Self {
            enabled: self.enabled,
            auth_key: self.auth_key,
            hostname,
            control_url,
            subnet_cidrs,
            exit_node,
        })
    }
}

impl fmt::Debug for StoredTailscaleConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StoredTailscaleConfig")
            .field("enabled", &self.enabled)
            .field("auth_key", &self.auth_key.as_ref().map(|_| "<redacted>"))
            .field("hostname", &self.hostname)
            .field("control_url", &self.control_url)
            .field("subnet_cidrs", &self.subnet_cidrs)
            .field("exit_node", &self.exit_node)
            .finish()
    }
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn save_tailscale_config_in(
    directory: &Path,
    config: &StoredTailscaleConfig,
) -> Result<(), SubscriptionStoreError> {
    let normalized = config
        .clone()
        .normalized()
        .map_err(|_| SubscriptionStoreError::InvalidSource)?;
    let record = if normalized.is_empty_default() {
        None
    } else {
        Some(TailscaleRecord {
            enabled: normalized.enabled,
            auth_key: normalized
                .auth_key
                .as_ref()
                .map(|secret| secret.expose_to(str::to_owned)),
            hostname: normalized.hostname,
            control_url: normalized.control_url,
            exit_node: normalized.exit_node,
            subnets: normalized.subnet_cidrs,
        })
    };
    crate::local_state::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            doc.tailscale = record;
            Ok(())
        },
    )
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn load_tailscale_config_in(
    directory: &Path,
) -> Result<StoredTailscaleConfig, SubscriptionStoreError> {
    let doc = crate::local_state::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let Some(record) = doc.tailscale else {
        return Ok(StoredTailscaleConfig::default());
    };
    let auth_key = record
        .auth_key
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(SecretAuthKey::parse)
        .transpose()
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    StoredTailscaleConfig {
        enabled: record.enabled,
        auth_key,
        hostname: record.hostname,
        control_url: record.control_url,
        subnet_cidrs: record.subnets,
        exit_node: record.exit_node,
    }
    .normalized()
    .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use manis_profile::SecretAuthKey;

    use super::{StoredTailscaleConfig, load_tailscale_config_in, save_tailscale_config_in};

    fn test_dir(prefix: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{nanos}"));
        fs::create_dir_all(&dir).expect("dir");
        dir
    }

    #[test]
    fn tailscale_config_roundtrips_through_config_jsonc_and_redacts_debug() {
        let dir = test_dir("manis-tailscale-store");
        assert_eq!(
            load_tailscale_config_in(&dir).expect("default"),
            StoredTailscaleConfig::default()
        );

        let config = StoredTailscaleConfig {
            enabled: true,
            auth_key: Some(SecretAuthKey::parse("tskey-auth-secret-123").expect("key")),
            hostname: Some("My-Mac".to_owned()),
            control_url: Some("https://headscale.example.com/".to_owned()),
            subnet_cidrs: vec![
                "192.168.3.99/24".to_owned(),
                "100.64.0.0/10".to_owned(),
                "192.168.3.0/24".to_owned(),
            ],
            exit_node: Some("100.64.0.10".to_owned()),
        };
        save_tailscale_config_in(&dir, &config).expect("saves");

        let loaded = load_tailscale_config_in(&dir).expect("loads");
        assert!(loaded.enabled);
        assert_eq!(loaded.hostname.as_deref(), Some("my-mac"));
        assert_eq!(
            loaded.control_url.as_deref(),
            Some("https://headscale.example.com")
        );
        assert_eq!(loaded.subnet_cidrs, vec!["192.168.3.0/24"]);
        assert_eq!(loaded.exit_node.as_deref(), Some("100.64.0.10"));
        assert_eq!(
            loaded.auth_key.as_ref().map(|k| k.expose_to(str::to_owned)),
            Some("tskey-auth-secret-123".to_owned())
        );
        let debug = format!("{loaded:?}");
        assert!(!debug.contains("tskey-auth-secret-123"));
        assert!(debug.contains("<redacted>"));

        save_tailscale_config_in(&dir, &StoredTailscaleConfig::default()).expect("clears");
        assert_eq!(
            load_tailscale_config_in(&dir).expect("empty again"),
            StoredTailscaleConfig::default()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compiled_profile_stays_unchanged_when_disabled_and_prepends_tailscale_ahead_of_lan_when_enabled()
     {
        use crate::manual_rule::{ManualRule, ManualRuleKind, save_manual_rules_in};
        use crate::mihomo::profile_compiler::compile_saved_profile;
        use manis_profile::render_mihomo_yaml_with_tun;

        let dir = test_dir("manis-tailscale-compile");
        let lan_rules = vec![
            ManualRule::parse(ManualRuleKind::IpCidr, "192.168.0.0/16", "DIRECT").expect("lan"),
            ManualRule::parse(ManualRuleKind::GeoIp, "CN", "DIRECT").expect("geoip"),
        ];
        save_manual_rules_in(&dir, &lan_rules).expect("save rules");

        let baseline_profile = compile_saved_profile(&dir, None).expect("baseline");
        let baseline_yaml = render_mihomo_yaml_with_tun(&baseline_profile, true).expect("yaml");

        // Saving a disabled Tailscale config must leave rendered YAML byte-for-byte identical.
        save_tailscale_config_in(
            &dir,
            &StoredTailscaleConfig {
                enabled: false,
                auth_key: Some(SecretAuthKey::parse("tskey-auth-disabled").expect("key")),
                hostname: Some("manis-mac".to_owned()),
                control_url: None,
                subnet_cidrs: vec!["192.168.3.0/24".to_owned()],
                exit_node: None,
            },
        )
        .expect("save disabled");
        let disabled_profile = compile_saved_profile(&dir, None).expect("disabled");
        let disabled_yaml = render_mihomo_yaml_with_tun(&disabled_profile, true).expect("yaml");
        assert_eq!(disabled_yaml, baseline_yaml);

        // Enabling Tailscale without subscriptions works standalone and places Tailscale rules
        // strictly ahead of 192.168.0.0/16 and GEOIP,LAN.
        let enabled_cfg = StoredTailscaleConfig {
            enabled: true,
            auth_key: Some(SecretAuthKey::parse("tskey-auth-live-secret").expect("key")),
            hostname: Some("fnos-mac".to_owned()),
            control_url: Some("https://hs.example.com".to_owned()),
            subnet_cidrs: vec!["192.168.3.0/24".to_owned()],
            exit_node: Some("100.64.0.8".to_owned()),
        };
        save_tailscale_config_in(&dir, &enabled_cfg).expect("save enabled");
        let enabled_profile = compile_saved_profile(&dir, None).expect("enabled");
        let enabled_yaml = render_mihomo_yaml_with_tun(&enabled_profile, true).expect("yaml");

        let idx_ts_v4 = enabled_yaml
            .find("IP-CIDR,100.64.0.0/10,Tailscale,no-resolve")
            .expect("ts v4 rule");
        let idx_ts_v6 = enabled_yaml
            .find("IP-CIDR6,fd7a:115c:a1e0::/48,Tailscale,no-resolve")
            .expect("ts v6 rule");
        let idx_ts_dns_v4 = enabled_yaml
            .find("AND,((DOMAIN-SUFFIX,ts.net),(IP-CIDR,100.64.0.0/10)),Tailscale")
            .expect("ts.net ipv4 rule");
        let idx_ts_dns_v6 = enabled_yaml
            .find("AND,((DOMAIN-SUFFIX,ts.net),(IP-CIDR6,fd7a:115c:a1e0::/48)),Tailscale")
            .expect("ts.net ipv6 rule");
        let idx_home = enabled_yaml
            .find("IP-CIDR,192.168.3.0/24,Tailscale,no-resolve")
            .expect("home subnet rule");
        let idx_lan_cidr = enabled_yaml
            .find("IP-CIDR,192.168.0.0/16,DIRECT,no-resolve")
            .expect("lan cidr rule");
        let idx_lan_geo = enabled_yaml.find("GEOIP,CN,DIRECT").expect("geoip cn rule");
        let idx_match = enabled_yaml.find("MATCH,DIRECT").expect("match direct");
        assert!(!enabled_yaml.contains("DOMAIN-SUFFIX,ts.net,Tailscale"));
        assert!(idx_ts_v4 < idx_ts_v6);
        assert!(idx_ts_v6 < idx_ts_dns_v4);
        assert!(idx_ts_dns_v4 < idx_ts_dns_v6);
        assert!(idx_ts_dns_v6 < idx_home);
        assert!(idx_home < idx_lan_cidr);
        assert!(idx_lan_cidr < idx_lan_geo);
        assert!(idx_lan_geo < idx_match);

        let enabled_doc: serde_json::Value =
            serde_saphyr::from_str(&enabled_yaml).expect("parse enabled yaml");
        assert_eq!(
            enabled_doc["tun"]["route-exclude-address"],
            serde_json::json!(["224.0.0.0/4", "255.255.255.255/32", "ff00::/8"])
        );
        assert!(enabled_yaml.contains("tailscale://Tailscale"));
        assert!(enabled_yaml.contains("accept-routes: true"));
        assert!(enabled_yaml.contains("ephemeral: false"));
        assert!(enabled_yaml.contains("exit-node: \"100.64.0.8\""));

        // Control API config summary must never expose the auth key.
        let summary =
            crate::control_api::build_config_summary(crate::control_api::ConfigSummaryInput {
                routing_mode: manis_core::RoutingMode::Rule,
                subscriptions: Vec::new(),
                single_nodes: &[],
                custom_doh: &[],
                tailscale: &enabled_cfg,
                policy_groups: &[],
                manual_rule_count: 2,
                local_rule_group_count: 0,
                remote_rule_source_count: 0,
            });
        let summary_json = serde_json::to_string(&summary).expect("serialize");
        assert!(!summary_json.contains("tskey-auth-live-secret"));
        assert!(summary_json.contains("\"has_auth_key\":true"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn kernel_log_sanitizer_redacts_tailscale_auth_keys() {
        let sanitized = crate::mihomo::live_runtime::sanitize_kernel_log(
            "[Tailscale](Tailscale) failed with key tskey-auth-k123456-abcdef and https://login.tailscale.com/a/secret",
        );
        assert!(!sanitized.contains("tskey-auth-k123456-abcdef"));
        assert!(sanitized.contains("<redacted-key>"));
        assert!(!sanitized.contains("login.tailscale.com"));
        assert!(sanitized.contains("<redacted-url>"));
    }
}
