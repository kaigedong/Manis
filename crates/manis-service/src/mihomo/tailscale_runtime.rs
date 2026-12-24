use std::fs;
use std::net::IpAddr;
use std::path::Path;
use std::time::Duration;

use manis_profile::TAILSCALE_STATE_DIR;

use super::ControllerRuntime;

/// Read timeout for Tailscale `MagicDNS` wake/probe requests. Mihomo starts its embedded `tsnet`
/// lazily on the first DNS query, so initial enrollment can take several seconds.
const TAILSCALE_DNS_PROBE_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TailscaleConnectionPhase {
    #[default]
    Disabled,
    Connecting,
    Connected,
    NeedsAuth,
    Error,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TailscaleRuntimeStatus {
    pub phase: TailscaleConnectionPhase,
    pub tailscale_ip: Option<String>,
    pub detail: Option<String>,
}

impl TailscaleRuntimeStatus {
    pub fn reset_for_config(&mut self, enabled: bool) {
        if enabled {
            self.phase = TailscaleConnectionPhase::Connecting;
            self.tailscale_ip = None;
            self.detail = None;
        } else {
            *self = Self::default();
        }
    }

    pub fn observe_kernel_log(&mut self, payload: &str) -> bool {
        let previous = self.clone();
        if is_tailscale_reload_log(payload) && self.phase != TailscaleConnectionPhase::Disabled {
            self.phase = TailscaleConnectionPhase::Connecting;
            self.tailscale_ip = None;
            self.detail = None;
            return *self != previous;
        }
        if !payload.contains("[Tailscale]") {
            return false;
        }
        if payload.contains("AuthLoop: state is Running") {
            self.phase = TailscaleConnectionPhase::Connected;
            self.detail = None;
        } else if payload.contains("To start this tsnet server")
            || payload.contains("NeedsMachineAuth")
            || payload.contains("AuthLoop: state is NeedsLogin")
        {
            self.phase = TailscaleConnectionPhase::NeedsAuth;
            self.tailscale_ip = None;
            self.detail = Some(
                "Authentication required: enter a valid Tailscale Auth Key and save, or reset device state."
                    .to_owned(),
            );
        } else if let Some((_, detail)) = payload.split_once("set exit node failed:") {
            self.phase = TailscaleConnectionPhase::Error;
            let trimmed = detail.trim();
            self.detail = Some(if trimmed.is_empty() {
                "Exit node configuration failed".to_owned()
            } else {
                format!("Exit node failed: {trimmed}")
            });
        } else if payload.contains("tsnet starting with hostname") {
            if self.phase != TailscaleConnectionPhase::Connected {
                self.phase = TailscaleConnectionPhase::Connecting;
            }
            if self.phase != TailscaleConnectionPhase::Error {
                self.detail = None;
            }
        }
        *self != previous
    }

    pub fn apply_dns_probe(&mut self, ips: &[IpAddr]) -> bool {
        let Some(ip) = select_tailscale_ip(ips) else {
            return false;
        };
        let ip_text = ip.to_string();
        let changed = self.phase != TailscaleConnectionPhase::Connected
            || self.tailscale_ip.as_deref() != Some(ip_text.as_str())
            || self.detail.is_some();
        self.phase = TailscaleConnectionPhase::Connected;
        self.tailscale_ip = Some(ip_text);
        self.detail = None;
        changed
    }

    pub fn mark_probe_retrying(&mut self) -> bool {
        if self.phase != TailscaleConnectionPhase::Connected {
            return false;
        }
        self.phase = TailscaleConnectionPhase::Connecting;
        self.tailscale_ip = None;
        self.detail = None;
        true
    }

    pub fn mark_probe_timed_out(&mut self) -> bool {
        if matches!(
            self.phase,
            TailscaleConnectionPhase::Disabled
                | TailscaleConnectionPhase::NeedsAuth
                | TailscaleConnectionPhase::Error
        ) {
            return false;
        }
        self.phase = TailscaleConnectionPhase::Error;
        self.tailscale_ip = None;
        self.detail = Some(
            "Tailscale did not respond to status probe; check kernel logs or retry.".to_owned(),
        );
        true
    }
}

#[must_use]
pub fn is_tailscale_outbound_closed_log(payload: &str) -> bool {
    payload.contains("[Tailscale]") && payload.contains("tailscale outbound closed")
}

#[must_use]
pub fn is_tailscale_reload_log(payload: &str) -> bool {
    is_tailscale_outbound_closed_log(payload)
        || payload.contains("Start initial configuration in progress")
}

#[must_use]
pub fn select_tailscale_ip(ips: &[IpAddr]) -> Option<IpAddr> {
    ips.iter()
        .copied()
        .find(|ip| is_tailscale_ipv4(*ip))
        .or_else(|| ips.iter().copied().find(|ip| is_tailscale_ipv6(*ip)))
}

fn is_tailscale_ipv4(ip: IpAddr) -> bool {
    let IpAddr::V4(v4) = ip else {
        return false;
    };
    let octets = v4.octets();
    octets[0] == 100 && (octets[1] & 0b1100_0000) == 64
}

fn is_tailscale_ipv6(ip: IpAddr) -> bool {
    let IpAddr::V6(v6) = ip else {
        return false;
    };
    let segments = v6.segments();
    segments[0] == 0xfd7a && segments[1] == 0x115c && segments[2] == 0xa1e0
}

/// Wakes Mihomo's lazy native `tailscale` outbound and resolves the node's assigned `100.x.y.z`
/// Tailscale IP via `tailscale://Tailscale` `MagicDNS`.
///
/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn probe_tailscale_ip(
    runtime: &ControllerRuntime,
    hostname: &str,
) -> Result<Option<String>, String> {
    let response = runtime
        .query_dns_with_timeout(hostname, "A", TAILSCALE_DNS_PROBE_TIMEOUT)
        .map_err(|error| error.to_string())?;
    let ips = response.ip_answers();
    if let Some(ip) = select_tailscale_ip(&ips) {
        return Ok(Some(ip.to_string()));
    }
    let response_v6 = runtime
        .query_dns_with_timeout(hostname, "AAAA", TAILSCALE_DNS_PROBE_TIMEOUT)
        .map_err(|error| error.to_string())?;
    let ips_v6 = response_v6.ip_answers();
    Ok(select_tailscale_ip(&ips_v6).map(|ip| ip.to_string()))
}

/// Removes persisted `tailscaled.state` files so the next connect enrolls fresh credentials.
///
/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn reset_tailscale_device_state(runtime: &ControllerRuntime) -> Result<(), String> {
    if let Some(data_dir) = runtime.managed_data_dir() {
        remove_tailscale_state_dir(&data_dir.join(TAILSCALE_STATE_DIR))?;
    }
    #[cfg(target_os = "macos")]
    {
        crate::macos_privileged::MacosPrivilegedProcessSpawner::clear_tailscale_state_if_available(
        )
        .map_err(|error| {
            format!("macOS privileged Tailscale state could not be cleared: {error}")
        })?;
    }
    Ok(())
}

fn remove_tailscale_state_dir(path: &Path) -> Result<(), String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "Tailscale state directory could not be inspected: {error}"
            ));
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("Tailscale state path is unsafe".to_owned());
    }
    fs::remove_dir_all(path)
        .map_err(|error| format!("Tailscale state directory could not be removed: {error}"))
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    use super::{
        TailscaleConnectionPhase, TailscaleRuntimeStatus, is_tailscale_outbound_closed_log,
        select_tailscale_ip,
    };

    #[test]
    fn selects_cgnat_tailscale_ipv4_ahead_of_ipv6_and_ignores_fake_ip() {
        let fake = IpAddr::V4(Ipv4Addr::new(198, 18, 0, 5));
        let lan = IpAddr::V4(Ipv4Addr::new(192, 168, 3, 10));
        let ts4 = IpAddr::V4(Ipv4Addr::new(100, 101, 22, 33));
        let ts6 = IpAddr::V6("fd7a:115c:a1e0::1234".parse::<Ipv6Addr>().expect("v6"));

        assert_eq!(select_tailscale_ip(&[fake, lan]), None);
        assert_eq!(select_tailscale_ip(&[fake, ts6, ts4]), Some(ts4));
        assert_eq!(select_tailscale_ip(&[fake, ts6]), Some(ts6));
    }

    #[test]
    fn parses_mihomo_tailscale_logs_and_dns_probe_updates() {
        let mut status = TailscaleRuntimeStatus::default();
        status.reset_for_config(true);
        assert_eq!(status.phase, TailscaleConnectionPhase::Connecting);

        assert!(status.observe_kernel_log(
            "[Tailscale](Tailscale) To start this tsnet server, restart with TS_AUTHKEY set, or go to: <redacted-url>"
        ));
        assert_eq!(status.phase, TailscaleConnectionPhase::NeedsAuth);
        assert!(status.detail.is_some());

        assert!(
            status.observe_kernel_log("[Tailscale](Tailscale) AuthLoop: state is Running; done")
        );
        assert_eq!(status.phase, TailscaleConnectionPhase::Connected);
        assert!(status.detail.is_none());

        assert!(status.apply_dns_probe(&[IpAddr::V4(Ipv4Addr::new(100, 88, 1, 2))]));
        assert_eq!(status.tailscale_ip.as_deref(), Some("100.88.1.2"));

        assert!(
            status
                .observe_kernel_log("[Tailscale](Tailscale) set exit node failed: peer not found")
        );
        assert_eq!(status.phase, TailscaleConnectionPhase::Error);
        assert_eq!(
            status.detail.as_deref(),
            Some("Exit node failed: peer not found")
        );
    }

    #[test]
    fn ignores_transient_boot_needs_login_and_clears_stale_detail_on_outbound_close() {
        let mut status = TailscaleRuntimeStatus::default();
        status.reset_for_config(true);

        // Normal tsnet boot transitions through NoState -> NeedsLogin before loading persisted
        // tailscaled.state; this must not falsely latch NeedsAuth.
        assert!(!status.observe_kernel_log(
            "[Tailscale](Tailscale) Switching ipn state NoState -> NeedsLogin (WantRunning=true, nm=false)"
        ));
        assert_eq!(status.phase, TailscaleConnectionPhase::Connecting);
        assert!(status.detail.is_none());

        // Control-plane AuthLoop NeedsLogin and NeedsMachineAuth still surface NeedsAuth.
        assert!(
            status.observe_kernel_log("[Tailscale](Tailscale) AuthLoop: state is NeedsLogin; done")
        );
        assert_eq!(status.phase, TailscaleConnectionPhase::NeedsAuth);
        assert!(status.detail.is_some());

        // Reloading config closes the lazy outbound, clearing stale IP and detail so wake probes
        // can re-establish the connection cleanly.
        let closed_log = "[Tailscale](Tailscale) tailscale outbound closed";
        assert!(is_tailscale_outbound_closed_log(closed_log));
        assert!(!is_tailscale_outbound_closed_log(
            "[TCP] tailscale outbound closed"
        ));
        assert!(status.observe_kernel_log(closed_log));
        assert_eq!(status.phase, TailscaleConnectionPhase::Connecting);
        assert!(status.tailscale_ip.is_none());
        assert!(status.detail.is_none());
    }

    #[test]
    fn kernel_config_reload_and_probe_timeout_clear_stale_connected_state() {
        let mut status = TailscaleRuntimeStatus::default();
        status.reset_for_config(true);
        assert!(status.apply_dns_probe(&[IpAddr::V4(Ipv4Addr::new(100, 119, 0, 84))]));
        assert_eq!(status.phase, TailscaleConnectionPhase::Connected);

        let reload_log = "Start initial configuration in progress";
        assert!(super::is_tailscale_reload_log(reload_log));
        assert!(status.observe_kernel_log(reload_log));
        assert_eq!(status.phase, TailscaleConnectionPhase::Connecting);
        assert!(status.tailscale_ip.is_none());

        assert!(status.apply_dns_probe(&[IpAddr::V4(Ipv4Addr::new(100, 119, 0, 84))]));
        assert!(status.mark_probe_retrying());
        assert_eq!(status.phase, TailscaleConnectionPhase::Connecting);
        assert!(status.tailscale_ip.is_none());

        assert!(status.mark_probe_timed_out());
        assert_eq!(status.phase, TailscaleConnectionPhase::Error);
        assert!(status.detail.is_some());
        assert!(!status.mark_probe_timed_out());
    }
}
