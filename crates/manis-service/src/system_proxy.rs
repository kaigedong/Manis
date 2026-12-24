use std::fmt;

use crate::localization::{Language, copy};

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows", test))]
mod recovery;
mod session;

pub use session::{SystemProxySession, TunDnsSession};

#[cfg(test)]
use recovery::LEGACY_RELAY_RECOVERY_VERSION;
#[cfg(all(
    any(target_os = "macos", target_os = "linux", target_os = "windows"),
    any(not(windows), not(test))
))]
use recovery::decode_string;
#[cfg(any(
    all(target_os = "linux", not(test)),
    all(target_os = "windows", not(test)),
    all(target_os = "macos", not(test)),
))]
use recovery::read_recovery_snapshot;
#[cfg(all(test, unix))]
use recovery::read_recovery_snapshot_at;
#[cfg(all(any(target_os = "macos", target_os = "linux"), not(test)))]
use recovery::read_tun_dns_recovery_snapshot;
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows", test))]
use recovery::{
    RECOVERY_VERSION, delete_recovery_snapshot, encode_string, recovery_version_supported,
    rollback_failed_message, write_recovery_snapshot,
};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use recovery::{
    TUN_DNS_RECOVERY_VERSION, delete_tun_dns_recovery_snapshot, write_tun_dns_recovery_snapshot,
};
#[cfg(target_os = "macos")]
use recovery::{delete_recovery_snapshot_at, write_recovery_snapshot_at};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProxyPorts {
    pub http: Option<u16>,
    pub socks: Option<u16>,
}

impl ProxyPorts {
    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn usable_with_language(self, language: Language) -> Result<Self, SystemProxyError> {
        if self.http.is_none() && self.socks.is_none() {
            Err(SystemProxyError::Unavailable(
                language
                    .localized(copy::system_proxy::MIHOMO_HAS_NO_OPEN_HTTP_MIXED_OR_SOCKS_LISTENER)
                    .to_owned(),
            ))
        } else {
            Ok(self)
        }
    }
}

#[derive(Debug)]
pub enum SystemProxyError {
    Unavailable(String),
    CommandFailed(String),
}

impl fmt::Display for SystemProxyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(message) | Self::CommandFailed(message) => {
                formatter.write_str(message)
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "windows")]
mod windows;

#[cfg(test)]
mod tests {
    use crate::localization::Language;

    #[cfg(unix)]
    use super::read_recovery_snapshot_at;
    use super::{ProxyPorts, SystemProxyError};

    #[test]
    fn legacy_relay_recovery_version_remains_readable() {
        assert!(super::recovery_version_supported(
            super::LEGACY_RELAY_RECOVERY_VERSION
        ));
        assert!(super::recovery_version_supported(super::RECOVERY_VERSION));
    }

    #[test]
    fn proxy_ports_require_at_least_one_listener() {
        let error = ProxyPorts {
            http: None,
            socks: None,
        }
        .usable_with_language(Language::SimplifiedChinese)
        .expect_err("empty ports must fail closed");

        assert!(matches!(error, SystemProxyError::Unavailable(_)));
    }

    #[cfg(unix)]
    #[test]
    fn recovery_reader_rejects_symbolic_links() {
        use std::os::unix::fs::symlink;
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should follow Unix epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "manis-system-proxy-symlink-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).expect("create fixture directory");
        let target = root.join("target");
        let link = root.join("system-proxy.recovery");
        std::fs::write(&target, "manis-system-proxy-v1\nplatform=macos\n")
            .expect("write fixture target");
        symlink(&target, &link).expect("create fixture symlink");

        assert!(read_recovery_snapshot_at(&link, Language::English).is_err());

        std::fs::remove_dir_all(root).expect("remove fixture directory");
    }
}
