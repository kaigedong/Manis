use std::{
    collections::{BTreeMap, BTreeSet},
    net::Ipv4Addr,
    sync::{Arc, Mutex},
};

use manis_core::{KernelKind, RoutingMode};
use manis_engine::EngineManager;

use crate::diagnostics::{LogLevel, record_event};

use super::super::{
    ControllerRuntime, LoadError, ManagedGeneratedProfile, ManagedPolicyRuntimeSnapshot,
    PolicyGroupBenchmarkSnapshot, ProxyDelayTarget, compile_managed_generated_profile,
    fetch_group_delay, fetch_policy_group, fetch_policy_group_targets,
    fetch_proxy_delay_targets_bounded_with_progress, patch_mihomo_tun, reconcile_url_test_baseline,
    reload_mihomo_config, render_generated_profile_with_tun, running_managed_endpoint,
    select_global_node_at_endpoint, select_policy_group_candidate, set_routing_mode,
};
use super::MANAGED_KERNEL_LOCK_POISONED;

#[cfg(target_os = "macos")]
const MACOS_TUN_ROUTE_CONFIRM_ATTEMPTS: usize = 6;
#[cfg(target_os = "macos")]
const MACOS_TUN_ROUTE_CONFIRM_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

impl ControllerRuntime {
    /// Queries the public IPv4 seen by a remote service through each node. This only touches the
    /// dedicated hidden selector and never changes a user-facing policy or the global exit.
    pub fn probe_exit_ip_targets(
        &self,
        targets: &[ProxyDelayTarget],
        on_result: impl FnMut(&str, Option<Ipv4Addr>),
    ) {
        let Self::Managed {
            manager,
            generated_profile: Some(spec),
            ..
        } = self
        else {
            return;
        };
        let Some(port) = spec.exit_ip_probe_port else {
            return;
        };
        let endpoint = match manager.lock() {
            Ok(mut manager) => match manager.running_endpoint() {
                Ok(Some(endpoint)) => endpoint.uri(),
                _ => return,
            },
            Err(_) => return,
        };
        super::super::exit_ip::probe_targets(
            &endpoint,
            port,
            spec.controller_secret.as_deref(),
            targets,
            on_result,
        );
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn set_tun_enabled(&self, enabled: bool) -> Result<(), LoadError> {
        record_event(
            LogLevel::Info,
            "controller.tun.requested",
            format!(
                "enabled={enabled} ownership={}",
                if matches!(self, Self::Managed { .. }) {
                    "managed"
                } else if self.is_fixture() {
                    "fixture"
                } else {
                    "invalid"
                }
            ),
        );
        let (manager, spec) = self.managed_mihomo_tun_parts()?;
        if enabled {
            self.prepare_tun_activation()?;
        }
        let controller_secret = self.controller_secret();
        let endpoint = running_managed_endpoint(manager)?;
        let result = Self::apply_tun_toggle(spec, &endpoint, enabled, controller_secret);
        #[cfg(target_os = "macos")]
        let result = match result {
            Ok(()) if !enabled => self.release_macos_tun_route(),
            result => result,
        };
        match &result {
            Ok(()) => record_event(
                LogLevel::Info,
                "controller.tun.succeeded",
                format!("enabled={enabled} endpoint={endpoint}"),
            ),
            Err(error) => record_event(
                LogLevel::Error,
                "controller.tun.failed",
                format!("enabled={enabled} error={error}"),
            ),
        }
        result
    }

    fn apply_tun_toggle(
        spec: &ManagedGeneratedProfile,
        endpoint: &str,
        enabled: bool,
        controller_secret: Option<&str>,
    ) -> Result<(), LoadError> {
        record_event(
            LogLevel::Info,
            "controller.tun.patch.requested",
            format!("enabled={enabled} method=PATCH endpoint=/configs"),
        );
        match patch_mihomo_tun(endpoint, enabled, controller_secret) {
            Ok(()) => {
                #[cfg(target_os = "macos")]
                if enabled {
                    if Self::confirm_macos_tun_route_after_patch() {
                        return Ok(());
                    }
                } else {
                    record_event(
                        LogLevel::Info,
                        "controller.tun.patch.succeeded",
                        "enabled=false",
                    );
                    return Ok(());
                }
                #[cfg(not(target_os = "macos"))]
                {
                    record_event(
                        LogLevel::Info,
                        "controller.tun.patch.succeeded",
                        format!("enabled={enabled}"),
                    );
                    return Ok(());
                }
            }
            Err(error) => {
                record_event(
                    LogLevel::Warn,
                    "controller.tun.patch.fallback",
                    format!("enabled={enabled} error={error}"),
                );
            }
        }

        let profile = compile_managed_generated_profile(spec)?;
        let payload = render_generated_profile_with_tun(spec, &profile, enabled)?;
        record_event(
            LogLevel::Info,
            "controller.tun.config_reload.requested",
            format!(
                "enabled={enabled} method=PUT endpoint=/configs?force=true bytes={}",
                payload.len()
            ),
        );
        reload_mihomo_config(endpoint, &payload, enabled, controller_secret)?;
        record_event(
            LogLevel::Info,
            "controller.tun.config_reload.succeeded",
            format!("enabled={enabled} rebuild=general,dns,listeners,tun,providers"),
        );
        #[cfg(target_os = "macos")]
        if enabled {
            match crate::macos_privileged::existing_tun_route() {
                Ok(Some(route)) => {
                    record_event(LogLevel::Info, "controller.tun.route_confirmed", route);
                }
                Ok(None) => record_event(
                    LogLevel::Warn,
                    "controller.tun.route_missing",
                    "Mihomo accepted TUN enable but the expected split-default route was not found",
                ),
                Err(error) => record_event(
                    LogLevel::Warn,
                    "controller.tun.route_probe_failed",
                    error.to_string(),
                ),
            }
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn confirm_macos_tun_route_after_patch() -> bool {
        let mut last_route = Ok(None);
        for attempt in 0..MACOS_TUN_ROUTE_CONFIRM_ATTEMPTS {
            if attempt > 0 {
                std::thread::sleep(MACOS_TUN_ROUTE_CONFIRM_INTERVAL);
            }
            last_route = crate::macos_privileged::existing_tun_route();
            if !matches!(last_route, Ok(None)) {
                break;
            }
        }
        match last_route {
            Ok(Some(route)) => {
                record_event(
                    LogLevel::Info,
                    "controller.tun.patch.succeeded",
                    format!("enabled=true {route}"),
                );
                true
            }
            Ok(None) => {
                record_event(
                    LogLevel::Warn,
                    "controller.tun.patch.route_missing",
                    "PATCH /configs succeeded without a macOS split-default route; falling back to full reload",
                );
                false
            }
            Err(error) => {
                record_event(
                    LogLevel::Warn,
                    "controller.tun.route_probe_failed",
                    error.to_string(),
                );
                true
            }
        }
    }

    #[cfg_attr(
        not(any(target_os = "macos", target_os = "linux")),
        allow(clippy::unused_self, clippy::unnecessary_wraps)
    )]
    fn prepare_tun_activation(&self) -> Result<(), LoadError> {
        #[cfg(target_os = "macos")]
        {
            if let Some(conflict) =
                crate::macos_privileged::existing_tun_route().map_err(|error| {
                    LoadError::Runtime(format!("macOS TUN routes could not be inspected: {error}"))
                })?
            {
                record_event(LogLevel::Error, "controller.tun.conflict", conflict.clone());
                return Err(LoadError::Runtime(format!(
                    "another TUN is using the system proxy route ({conflict}); turn off TUN mode in other proxy applications first"
                )));
            }
            if let Err(error) = self.ensure_privileged_mihomo() {
                record_event(
                    LogLevel::Error,
                    "controller.tun.failed",
                    format!("enabled=true phase=privilege_promotion error={error}"),
                );
                return Err(error);
            }
            record_event(
                LogLevel::Info,
                "controller.tun.interface_selection",
                "strategy=auto-detect-interface",
            );
        }
        #[cfg(target_os = "linux")]
        if let Err(error) = self.ensure_linux_tun_capabilities() {
            record_event(
                LogLevel::Error,
                "controller.tun.failed",
                format!("enabled=true phase=capability_promotion error={error}"),
            );
            return Err(error);
        }
        Ok(())
    }

    fn managed_mihomo_tun_parts(
        &self,
    ) -> Result<(&Arc<Mutex<EngineManager>>, &ManagedGeneratedProfile), LoadError> {
        let Self::Managed {
            manager,
            generated_profile: Some(spec),
            ..
        } = self
        else {
            return Err(LoadError::Runtime(match self {
                #[cfg(any(test, feature = "snapshot-fixtures"))]
                Self::Fixture { .. } => "test snapshots cannot enable TUN mode".to_owned(),
                Self::Invalid { message } => message.clone(),
                Self::Managed { .. } => {
                    "TUN mode requires a Mihomo configuration generated from saved Manis sources"
                        .to_owned()
                }
            }));
        };
        if spec.kernel != KernelKind::Mihomo {
            return Err(LoadError::Runtime(
                "the TUN configuration reload path supports only Mihomo".to_owned(),
            ));
        }
        Ok((manager, spec))
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn set_routing_mode(&self, mode: RoutingMode) -> Result<(), LoadError> {
        record_event(
            LogLevel::Info,
            "controller.routing.requested",
            format!("mode={mode:?}"),
        );
        let controller_secret = self.controller_secret();
        let endpoint = match self {
            Self::Managed { manager, .. } => {
                let mut manager = manager.lock().map_err(|_poisoned| {
                    LoadError::Runtime(MANAGED_KERNEL_LOCK_POISONED.to_owned())
                })?;
                manager
                    .running_endpoint()?
                    .ok_or_else(|| {
                        LoadError::Runtime(
                            "Mihomo is not running; connect the kernel first".to_owned(),
                        )
                    })?
                    .uri()
            }
            #[cfg(any(test, feature = "snapshot-fixtures"))]
            Self::Fixture { .. } => {
                return Err(LoadError::Runtime(
                    "test snapshots cannot change routing mode".to_owned(),
                ));
            }
            Self::Invalid { message } => return Err(LoadError::Runtime(message.clone())),
        };
        let result = set_routing_mode(&endpoint, mode, controller_secret);
        match &result {
            Ok(()) => record_event(
                LogLevel::Info,
                "controller.routing.succeeded",
                format!("mode={mode:?} endpoint={endpoint}"),
            ),
            Err(error) => record_event(
                LogLevel::Error,
                "controller.routing.failed",
                format!("mode={mode:?} error={error}"),
            ),
        }
        result.map_err(LoadError::from)
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn select_global_node(
        &self,
        selected_name: &str,
    ) -> Result<ManagedPolicyRuntimeSnapshot, LoadError> {
        let controller_secret = self.controller_secret();
        let Self::Managed {
            manager,
            generated_profile: Some(_),
            ..
        } = self
        else {
            return Err(LoadError::Runtime(
                "the active controller is not managed by Manis; its global exit cannot be changed"
                    .to_owned(),
            ));
        };
        let endpoint = {
            let mut manager = manager
                .lock()
                .map_err(|_poisoned| LoadError::Runtime(MANAGED_KERNEL_LOCK_POISONED.to_owned()))?;
            manager
                .running_endpoint()?
                .ok_or_else(|| {
                    LoadError::Runtime(
                        "Mihomo is not running; start the managed kernel first".to_owned(),
                    )
                })?
                .uri()
        };
        select_global_node_at_endpoint(&endpoint, selected_name, controller_secret)
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn test_proxy_delay_targets_with_progress(
        &self,
        targets: &[ProxyDelayTarget],
        on_result: impl FnMut(&str, Option<u16>),
    ) -> Result<BTreeMap<String, u16>, LoadError> {
        if targets.is_empty() {
            return Err(LoadError::Runtime(
                "the current group has no nodes that can be benchmarked".to_owned(),
            ));
        }
        let controller_secret = self.controller_secret();
        let endpoint = match self {
            #[cfg(any(test, feature = "snapshot-fixtures"))]
            Self::Fixture { endpoint } => endpoint.clone(),
            Self::Managed { manager, .. } => running_managed_endpoint(manager)?,
            Self::Invalid { message } => return Err(LoadError::Runtime(message.clone())),
        };

        fetch_proxy_delay_targets_bounded_with_progress(
            &endpoint,
            targets,
            controller_secret,
            on_result,
        )
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn test_policy_group_delay(
        &self,
        group_name: &str,
        targets: &[ProxyDelayTarget],
    ) -> Result<PolicyGroupBenchmarkSnapshot, LoadError> {
        let controller_secret = self.controller_secret();
        let endpoint = match self {
            #[cfg(any(test, feature = "snapshot-fixtures"))]
            Self::Fixture { endpoint } => endpoint.clone(),
            Self::Managed { manager, .. } => running_managed_endpoint(manager)?,
            Self::Invalid { message } => return Err(LoadError::Runtime(message.clone())),
        };
        let candidates = targets
            .iter()
            .map(ProxyDelayTarget::name)
            .collect::<BTreeSet<_>>();
        let delays = match fetch_group_delay(&endpoint, group_name, controller_secret) {
            Ok(delays) => delays
                .into_iter()
                .filter(|(name, delay)| candidates.contains(name.as_str()) && *delay > 0)
                .collect::<BTreeMap<_, _>>(),
            Err(error) => {
                record_event(
                    LogLevel::Warn,
                    "group.delay.fallback",
                    format!("group={group_name} error={error}"),
                );
                BTreeMap::new()
            }
        };
        let delays = if delays.is_empty() {
            fetch_proxy_delay_targets_bounded_with_progress(
                &endpoint,
                targets,
                controller_secret,
                |_name, _delay| {},
            )?
        } else {
            delays
        };
        let current = fetch_policy_group(&endpoint, group_name, controller_secret)?.current;
        Ok(PolicyGroupBenchmarkSnapshot { delays, current })
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn fetch_policy_group_targets(
        &self,
    ) -> Result<BTreeMap<String, Option<String>>, LoadError> {
        let controller_secret = self.controller_secret();
        let endpoint = match self {
            #[cfg(any(test, feature = "snapshot-fixtures"))]
            Self::Fixture { endpoint } => endpoint.clone(),
            Self::Managed { manager, .. } => running_managed_endpoint(manager)?,
            Self::Invalid { message } => return Err(LoadError::Runtime(message.clone())),
        };
        fetch_policy_group_targets(&endpoint, controller_secret).map_err(LoadError::from)
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn reconcile_url_test_baseline(
        &self,
        group_name: &str,
        selected_name: &str,
    ) -> Result<Option<String>, LoadError> {
        let controller_secret = self.controller_secret();
        let endpoint = match self {
            #[cfg(any(test, feature = "snapshot-fixtures"))]
            Self::Fixture { endpoint } => endpoint.clone(),
            Self::Managed { manager, .. } => running_managed_endpoint(manager)?,
            Self::Invalid { message } => return Err(LoadError::Runtime(message.clone())),
        };
        reconcile_url_test_baseline(&endpoint, group_name, selected_name, controller_secret)
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn select_policy_candidate(
        &self,
        group_name: &str,
        selected_name: &str,
    ) -> Result<ManagedPolicyRuntimeSnapshot, LoadError> {
        let controller_secret = self.controller_secret();
        let Self::Managed {
            manager,
            generated_profile: Some(_),
            ..
        } = self
        else {
            return Err(LoadError::Runtime(
                "the active controller is not managed by Manis; its policy groups cannot be changed"
                    .to_owned(),
            ));
        };
        let endpoint = {
            let mut manager = manager
                .lock()
                .map_err(|_poisoned| LoadError::Runtime(MANAGED_KERNEL_LOCK_POISONED.to_owned()))?;
            manager
                .running_endpoint()?
                .ok_or_else(|| {
                    LoadError::Runtime(
                        "Mihomo is not running; start the managed kernel first".to_owned(),
                    )
                })?
                .uri()
        };
        select_policy_group_candidate(&endpoint, group_name, selected_name, controller_secret)
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn query_dns(
        &self,
        host: &str,
        record_type: &str,
    ) -> Result<manis_mihomo::DnsQueryResponse, LoadError> {
        self.query_dns_with_timeout(host, record_type, std::time::Duration::from_millis(2_000))
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn query_dns_with_timeout(
        &self,
        host: &str,
        record_type: &str,
        read_timeout: std::time::Duration,
    ) -> Result<manis_mihomo::DnsQueryResponse, LoadError> {
        let controller_secret = self.controller_secret();
        let Self::Managed { manager, .. } = self else {
            return Err(LoadError::Runtime(
                "live DNS queries require a Manis-managed Mihomo controller".to_owned(),
            ));
        };
        let endpoint = {
            let mut manager = manager
                .lock()
                .map_err(|_poisoned| LoadError::Runtime(MANAGED_KERNEL_LOCK_POISONED.to_owned()))?;
            manager
                .running_endpoint()?
                .ok_or_else(|| {
                    LoadError::Runtime(
                        "Mihomo is not running; start the managed kernel first".to_owned(),
                    )
                })?
                .uri()
        };
        super::super::controller_io::query_dns_with_timeout(
            &endpoint,
            host,
            record_type,
            controller_secret,
            read_timeout,
        )
        .map_err(LoadError::from)
    }
}
