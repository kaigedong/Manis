use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::{Name, ProfileError, is_plain_value, is_safe_relative_path};

pub const TAILSCALE_PROXY_NAME: &str = "Tailscale";
pub const TAILSCALE_IPV4_CIDR: &str = "100.64.0.0/10";
pub const TAILSCALE_IPV6_CIDR: &str = "fd7a:115c:a1e0::/48";
pub const TAILSCALE_MAGIC_DNS_SUFFIX: &str = "ts.net";
pub const TAILSCALE_STATE_DIR: &str = "tailscale";
pub const MAX_TAILSCALE_SUBNETS: usize = 32;

const MAX_AUTH_KEY_BYTES: usize = 1024;
const MAX_HOSTNAME_BYTES: usize = 63;
const MAX_EXIT_NODE_BYTES: usize = 128;
const MAX_CONTROL_URL_BYTES: usize = 512;

#[must_use]
pub const fn default_tailscale_hostname() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "manis-mac"
    }
    #[cfg(target_os = "linux")]
    {
        "manis-linux"
    }
    #[cfg(target_os = "windows")]
    {
        "manis-windows"
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        "manis"
    }
}

/// Tailscale auth key kept out of `Debug` and diagnostic output.
#[derive(Clone, Eq, PartialEq)]
pub struct SecretAuthKey(String);

impl SecretAuthKey {
    /// Parses a Tailscale auth key while keeping its value out of error diagnostics.
    ///
    /// # Errors
    /// Returns a redacted validation error when the key is empty, oversized, or contains unsafe
    /// whitespace/control characters.
    pub fn parse(input: &str) -> Result<Self, ProfileError> {
        let trimmed = input.trim();
        if trimmed.is_empty()
            || trimmed.len() > MAX_AUTH_KEY_BYTES
            || trimmed
                .chars()
                .any(|character| character.is_control() || character.is_whitespace())
        {
            return Err(ProfileError::InvalidValue("Tailscale auth key"));
        }
        Ok(Self(trimmed.to_owned()))
    }

    /// Exposes the secret only for the lifetime of a caller-owned closure.
    pub fn expose_to<T>(&self, use_secret: impl FnOnce(&str) -> T) -> T {
        use_secret(&self.0)
    }
}

impl fmt::Debug for SecretAuthKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretAuthKey(<redacted>)")
    }
}

/// Optional Tailscale exit-node target and LAN-access policy.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TailscaleExitNode {
    pub target: String,
    pub allow_lan_access: bool,
}

/// Native Mihomo `type: tailscale` outbound definition.
#[derive(Clone, Eq, PartialEq)]
pub struct TailscaleProxy {
    pub name: Name,
    pub hostname: Option<String>,
    pub auth_key: Option<SecretAuthKey>,
    pub control_url: Option<String>,
    pub state_dir: String,
    pub ephemeral: bool,
    pub udp: bool,
    pub accept_routes: bool,
    pub exit_node: Option<TailscaleExitNode>,
}

impl TailscaleProxy {
    /// Constructs a validated managed Tailscale outbound targeting the default `Tailscale` name.
    ///
    /// # Errors
    /// Returns a redacted validation error if hostname, exit node, or state directory is invalid.
    pub fn managed(
        hostname: Option<&str>,
        auth_key: Option<SecretAuthKey>,
        exit_node: Option<&str>,
    ) -> Result<Self, ProfileError> {
        let name = Name::parse(TAILSCALE_PROXY_NAME)?;
        let hostname = normalize_tailscale_hostname(hostname)?;
        let exit_node = normalize_tailscale_exit_node(exit_node)?.map(|target| TailscaleExitNode {
            target,
            allow_lan_access: true,
        });
        let proxy = Self {
            name,
            hostname: Some(hostname),
            auth_key,
            control_url: None,
            state_dir: TAILSCALE_STATE_DIR.to_owned(),
            ephemeral: false,
            udp: true,
            accept_routes: true,
            exit_node,
        };
        proxy.validate()?;
        Ok(proxy)
    }

    /// Attaches an optional custom control server URL (for example, a self-hosted Headscale
    /// instance).
    ///
    /// # Errors
    /// Returns a redacted validation error when a non-empty URL is malformed.
    pub fn with_control_url(mut self, control_url: Option<&str>) -> Result<Self, ProfileError> {
        self.control_url = normalize_tailscale_control_url(control_url)?;
        self.validate()?;
        Ok(self)
    }

    #[must_use]
    pub fn name(&self) -> &Name {
        &self.name
    }

    pub(crate) fn validate(&self) -> Result<(), ProfileError> {
        if !is_safe_relative_path(&self.state_dir) {
            return Err(ProfileError::InvalidValue("Tailscale state directory"));
        }
        if let Some(hostname) = self.hostname.as_deref()
            && !is_valid_tailscale_hostname(hostname)
        {
            return Err(ProfileError::InvalidValue("Tailscale hostname"));
        }
        if let Some(control_url) = self.control_url.as_deref()
            && !is_valid_tailscale_control_url(control_url)
        {
            return Err(ProfileError::InvalidValue("Tailscale control URL"));
        }
        if let Some(exit_node) = self.exit_node.as_ref()
            && !is_valid_tailscale_exit_node(&exit_node.target)
        {
            return Err(ProfileError::InvalidValue("Tailscale exit node"));
        }
        Ok(())
    }
}

impl fmt::Debug for TailscaleProxy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TailscaleProxy")
            .field("name", &self.name)
            .field("hostname", &self.hostname)
            .field("auth_key", &self.auth_key.as_ref().map(|_| "<redacted>"))
            .field("control_url", &self.control_url)
            .field("state_dir", &self.state_dir)
            .field("ephemeral", &self.ephemeral)
            .field("udp", &self.udp)
            .field("accept_routes", &self.accept_routes)
            .field("exit_node", &self.exit_node)
            .finish()
    }
}

/// Validates and normalizes an optional Tailscale hostname, falling back to the platform default.
///
/// # Errors
/// Returns a redacted validation error if a non-empty hostname is not a valid DNS label.
pub fn normalize_tailscale_hostname(input: Option<&str>) -> Result<String, ProfileError> {
    let Some(trimmed) = input.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(default_tailscale_hostname().to_owned());
    };
    let lowered = trimmed.to_ascii_lowercase();
    if !is_valid_tailscale_hostname(&lowered) {
        return Err(ProfileError::InvalidValue("Tailscale hostname"));
    }
    Ok(lowered)
}

/// Validates and normalizes an optional Tailscale exit node (IP or node name).
///
/// # Errors
/// Returns a redacted validation error if a non-empty value contains unsafe characters.
pub fn normalize_tailscale_exit_node(input: Option<&str>) -> Result<Option<String>, ProfileError> {
    let Some(trimmed) = input.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if !is_valid_tailscale_exit_node(trimmed) {
        return Err(ProfileError::InvalidValue("Tailscale exit node"));
    }
    Ok(Some(trimmed.to_owned()))
}

/// Validates and normalizes an optional custom Tailscale control server URL (e.g. Headscale).
///
/// # Errors
/// Returns a redacted validation error if a non-empty URL is not a valid `https://` or `http://`
/// origin/endpoint.
pub fn normalize_tailscale_control_url(
    input: Option<&str>,
) -> Result<Option<String>, ProfileError> {
    let Some(trimmed) = input
        .map(str::trim)
        .map(|value| value.trim_end_matches('/'))
        .filter(|value| !value.is_empty())
    else {
        return Ok(None);
    };
    if !is_valid_tailscale_control_url(trimmed) {
        return Err(ProfileError::InvalidValue("Tailscale control URL"));
    }
    Ok(Some(trimmed.to_owned()))
}

/// Validates and normalizes an IPv4 or IPv6 CIDR string, masking host bits to the network address.
///
/// # Errors
/// Returns a redacted validation error when the CIDR is malformed or its prefix length is out of
/// range.
pub fn normalize_ip_cidr(input: &str) -> Result<String, ProfileError> {
    let trimmed = input.trim();
    let Some((address, prefix)) = trimmed.split_once('/') else {
        return Err(ProfileError::InvalidValue("Tailscale subnet CIDR"));
    };
    if trimmed.matches('/').count() != 1 || prefix.is_empty() || prefix.starts_with('+') {
        return Err(ProfileError::InvalidValue("Tailscale subnet CIDR"));
    }
    let ip = address
        .parse::<IpAddr>()
        .map_err(|_| ProfileError::InvalidValue("Tailscale subnet CIDR"))?;
    let prefix = prefix
        .parse::<u8>()
        .map_err(|_| ProfileError::InvalidValue("Tailscale subnet CIDR"))?;
    let normalized = match ip {
        IpAddr::V4(v4) => {
            if prefix > 32 {
                return Err(ProfileError::InvalidValue("Tailscale subnet CIDR"));
            }
            let mask = if prefix == 0 {
                0_u32
            } else {
                !0_u32 << (32 - prefix)
            };
            IpAddr::V4(Ipv4Addr::from(u32::from(v4) & mask))
        }
        IpAddr::V6(v6) => {
            if prefix > 128 {
                return Err(ProfileError::InvalidValue("Tailscale subnet CIDR"));
            }
            let mask = if prefix == 0 {
                0_u128
            } else {
                !0_u128 << (128 - prefix)
            };
            IpAddr::V6(Ipv6Addr::from(u128::from(v6) & mask))
        }
    };
    Ok(format!("{normalized}/{prefix}"))
}

fn is_valid_tailscale_hostname(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_HOSTNAME_BYTES
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn is_valid_tailscale_exit_node(value: &str) -> bool {
    is_plain_value(value, MAX_EXIT_NODE_BYTES)
        && !value.contains(',')
        && !value.chars().any(char::is_whitespace)
}

fn is_valid_tailscale_control_url(value: &str) -> bool {
    if value.is_empty()
        || value.len() > MAX_CONTROL_URL_BYTES
        || value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return false;
    }
    let Some(rest) = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or_default();
    !authority.is_empty()
        && !authority.starts_with(':')
        && !authority.contains('@')
        && !authority.contains('?')
        && !authority.contains('#')
}

#[cfg(test)]
mod tests {
    use super::{
        SecretAuthKey, TailscaleProxy, default_tailscale_hostname, normalize_ip_cidr,
        normalize_tailscale_control_url, normalize_tailscale_exit_node,
        normalize_tailscale_hostname,
    };

    #[test]
    fn secret_auth_key_redacts_debug_and_rejects_whitespace() {
        let key = SecretAuthKey::parse("  tskey-auth-secret-token  ").expect("parses");
        assert_eq!(format!("{key:?}"), "SecretAuthKey(<redacted>)");
        assert_eq!(key.expose_to(str::to_owned), "tskey-auth-secret-token");
        assert!(SecretAuthKey::parse("").is_err());
        assert!(SecretAuthKey::parse("tskey with space").is_err());
        assert!(SecretAuthKey::parse("tskey\nnewline").is_err());
    }

    #[test]
    fn normalizes_ipv4_and_ipv6_cidrs_and_rejects_invalid_ones() {
        assert_eq!(
            normalize_ip_cidr("192.168.3.0/24").expect("v4"),
            "192.168.3.0/24"
        );
        assert_eq!(
            normalize_ip_cidr(" 192.168.3.55/24 ").expect("masks host bits"),
            "192.168.3.0/24"
        );
        assert_eq!(
            normalize_ip_cidr("10.0.0.5/32").expect("host route"),
            "10.0.0.5/32"
        );
        assert_eq!(
            normalize_ip_cidr("FD7A:115C:A1E0::1/48").expect("v6"),
            "fd7a:115c:a1e0::/48"
        );
        for invalid in [
            "",
            "192.168.3.0",
            "192.168.3.0/33",
            "192.168.3.0/-1",
            "192.168.3.0/+24",
            "not-an-ip/24",
            "fd7a::/129",
            "192.168.3.0/24/8",
        ] {
            assert!(normalize_ip_cidr(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn hostname_and_exit_node_validation_enforces_safe_values() {
        assert_eq!(
            normalize_tailscale_hostname(None).expect("default"),
            default_tailscale_hostname()
        );
        assert_eq!(
            normalize_tailscale_hostname(Some("  My-Mac-01  ")).expect("lowered"),
            "my-mac-01"
        );
        for invalid in [
            "-leading",
            "trailing-",
            "has space",
            "dot.name",
            "under_score",
        ] {
            assert!(
                normalize_tailscale_hostname(Some(invalid)).is_err(),
                "{invalid}"
            );
        }
        assert_eq!(
            normalize_tailscale_exit_node(Some("  ")).expect("empty"),
            None
        );
        assert_eq!(
            normalize_tailscale_exit_node(Some("100.64.0.10")).expect("ip"),
            Some("100.64.0.10".to_owned())
        );
        assert!(normalize_tailscale_exit_node(Some("bad,node")).is_err());
        assert!(normalize_tailscale_exit_node(Some("bad node")).is_err());

        assert_eq!(
            normalize_tailscale_control_url(Some("  ")).expect("empty"),
            None
        );
        assert_eq!(
            normalize_tailscale_control_url(Some("https://headscale.example.com/")).expect("https"),
            Some("https://headscale.example.com".to_owned())
        );
        assert_eq!(
            normalize_tailscale_control_url(Some("http://192.168.1.10:8080/")).expect("http"),
            Some("http://192.168.1.10:8080".to_owned())
        );
        for invalid in [
            "ftp://headscale.example.com",
            "headscale.example.com",
            "https://user:pass@headscale.example.com",
            "https://headscale.example.com/has space",
            "https://:8080",
        ] {
            assert!(
                normalize_tailscale_control_url(Some(invalid)).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn tailscale_proxy_debug_never_exposes_auth_key() {
        let proxy = TailscaleProxy::managed(
            Some("macbook"),
            Some(SecretAuthKey::parse("tskey-auth-topsecret").expect("key")),
            Some("100.100.1.2"),
        )
        .expect("proxy");
        let debug = format!("{proxy:?}");
        assert!(!debug.contains("tskey-auth-topsecret"));
        assert!(debug.contains("<redacted>"));
    }
}
