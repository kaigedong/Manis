use super::{
    Context, ControllerState, Duration, LiveRuntimeSession, LiveStreamPhase, LiveStreamStatus,
    LogLevel, ManagedRuntimeHealth, ManisApp, ProxyMode, Task, begin_operation, copy, mihomo,
    record_event, record_operation,
};

const POLICY_CATALOG_RETRY_ATTEMPTS: u8 = 15;
const POLICY_CATALOG_RETRY_INTERVAL: Duration = Duration::from_secs(2);
/// Polls Mihomo `/proxies` every ~3.2 seconds (8 * 400ms) so automatic groups (`UrlTest` /
/// `Fallback`) always reflect the kernel's actual `now` exit instead of stale cached targets.
const POLICY_TARGET_SYNC_POLL_TICKS: u8 = 8;

fn log_stream_recovered(previous: &LiveStreamPhase, next: &LiveStreamPhase) -> bool {
    matches!(
        previous,
        LiveStreamPhase::Reconnecting(_)
            | LiveStreamPhase::ControllerUnavailable
            | LiveStreamPhase::Retrying
            | LiveStreamPhase::InterruptedHttp(_)
            | LiveStreamPhase::Unavailable
    ) && *next == LiveStreamPhase::Live
}

impl ManisApp {
    pub(in crate::app) fn start_live_runtime(
        &mut self,
        endpoint: &str,
        controller_secret: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.live.generation = self.live.generation.wrapping_add(1);
        let generation = self.live.generation;
        self.live.managed_health_tick = 0;
        self.live.policy_target_sync = crate::app::PolicyTargetSyncState::default();
        self.managed_policies.settled_url_test_groups.clear();
        self.managed_policies.live_session_started_at_secs = super::benchmark_timestamp();
        self.live.runtime = match LiveRuntimeSession::start(
            endpoint,
            controller_secret,
            Some(self.activity.collector.clone()),
        ) {
            Ok(session) => Some(session),
            Err(error) => {
                self.live.status = LiveStreamStatus {
                    activity: LiveStreamPhase::StartFailed(error.to_string()),
                    logs: LiveStreamPhase::StartFailed(error.to_string()),
                };
                None
            }
        };
        if self.live.runtime.is_some() {
            self.poll_live_runtime(generation, cx);
        }
        if self.tailscale.config.enabled {
            self.tailscale.status.reset_for_config(true);
            self.schedule_tailscale_status_probe(cx);
        }
        self.retry_incomplete_policy_catalog(
            generation,
            endpoint.to_owned(),
            controller_secret.map(str::to_owned),
            POLICY_CATALOG_RETRY_ATTEMPTS,
            cx,
        );
        Self::schedule_automatic_policy_benchmarks(generation, cx);
    }

    fn retry_incomplete_policy_catalog(
        &mut self,
        generation: u64,
        endpoint: String,
        secret: Option<String>,
        remaining: u8,
        cx: &mut Context<Self>,
    ) {
        if generation != self.live.generation
            || !matches!(self.controller, ControllerState::Connected { .. })
            || !self.policy_catalog_is_incomplete()
            || remaining == 0
        {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(POLICY_CATALOG_RETRY_INTERVAL)
                .await;
            let fetch_endpoint = endpoint.clone();
            let fetch_secret = secret.clone();
            let snapshot = cx
                .background_executor()
                .spawn(async move { mihomo::load(&fetch_endpoint, fetch_secret.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                if generation != this.live.generation
                    || !matches!(this.controller, ControllerState::Connected { .. })
                    || !this.policy_catalog_is_incomplete()
                {
                    return;
                }
                if let Ok(snapshot) = snapshot {
                    this.apply_refreshed_policy_snapshot(snapshot);
                    if !this.policy_catalog_is_incomplete() {
                        record_event(
                            LogLevel::Info,
                            "policy.catalog.ready",
                            "provider candidates became available after initial connection",
                        );
                        this.sync_saved_node_selections(cx);
                    }
                    cx.notify();
                }
                if remaining == 1 && this.policy_catalog_is_incomplete() {
                    record_event(
                        LogLevel::Warn,
                        "policy.catalog.still_loading",
                        "provider candidates did not become available after retries",
                    );
                }
                this.retry_incomplete_policy_catalog(
                    generation,
                    endpoint,
                    secret,
                    remaining - 1,
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    fn ingest_live_kernel_logs(
        &mut self,
        logs: Vec<mihomo::KernelLogEntry>,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut changed = self.primary_workspace == manis_core::PrimaryWorkspace::Logs;
        let mut probe_tailscale = false;
        let mut wake_after_reload = false;
        for entry in logs {
            if self.tailscale.config.enabled {
                if mihomo::is_tailscale_reload_log(&entry.payload) {
                    wake_after_reload = true;
                }
                if self.tailscale.status.observe_kernel_log(&entry.payload) {
                    changed = true;
                    if self.tailscale.status.phase == mihomo::TailscaleConnectionPhase::Connected
                        && self.tailscale.status.tailscale_ip.is_none()
                    {
                        probe_tailscale = true;
                    }
                }
            }
            if self.telemetry.kernel_logs.len() == 500 {
                self.telemetry.kernel_logs.pop_front();
            }
            self.telemetry.kernel_logs.push_back(entry);
        }
        let should_wake_after_reload = wake_after_reload
            && !matches!(
                self.tailscale.status.phase,
                mihomo::TailscaleConnectionPhase::NeedsAuth
                    | mihomo::TailscaleConnectionPhase::Error
            );
        if probe_tailscale || should_wake_after_reload {
            self.schedule_tailscale_status_probe(cx);
        }
        changed
    }

    pub(in crate::app) fn poll_live_runtime(&mut self, generation: u64, cx: &mut Context<Self>) {
        if generation != self.live.generation {
            return;
        }
        self.live.managed_health_tick = self.live.managed_health_tick.wrapping_add(1);
        if self.live.managed_health_tick >= 10 && !self.configuration_transfer.is_replacing() {
            self.live.managed_health_tick = 0;
            if self.fail_safe_stopped_managed_kernel(cx) {
                return;
            }
        }
        if let crate::app::PolicyTargetSyncState::Idle { tick } = &mut self.live.policy_target_sync
        {
            *tick = tick.wrapping_add(1);
            if *tick >= POLICY_TARGET_SYNC_POLL_TICKS {
                *tick = 0;
                self.sync_live_policy_targets(cx);
            }
        }
        let Some(session) = self.live.runtime.as_ref() else {
            return;
        };
        let update = session.drain();
        let logs_recovered = log_stream_recovered(&self.live.status.logs, &update.status.logs);
        let mut changed = self.live.status != update.status;
        self.live.status = update.status;
        if logs_recovered && self.tailscale.config.enabled {
            self.tailscale.status.reset_for_config(true);
            self.schedule_tailscale_status_probe(cx);
            changed = true;
        }
        if !update.logs.is_empty() && self.ingest_live_kernel_logs(update.logs, cx) {
            changed = true;
        }
        if let Some(memory) = update.memory {
            let next = crate::memory::MemorySnapshot {
                ui_bytes: self.telemetry.memory_usage.ui_bytes,
                kernel_bytes: (memory.inuse > 0).then_some(memory.inuse),
            };
            if self.telemetry.memory_usage.changed_visibly(next) {
                changed = true;
            }
            self.telemetry.memory_usage = next;
        }
        if let Some(connections) = update.connections {
            let previous_snapshot = match &self.controller {
                ControllerState::Connected {
                    active_connections,
                    download_total,
                    upload_total,
                    ..
                } => Some((*active_connections, *download_total, *upload_total)),
                _ => None,
            };
            let next_count = connections.connections.len();
            let visible_summary_changed =
                previous_snapshot.is_none_or(|(prev_count, prev_download, prev_upload)| {
                    prev_count != next_count
                        || crate::app::format_bytes(prev_download)
                            != crate::app::format_bytes(connections.download_total)
                        || crate::app::format_bytes(prev_upload)
                            != crate::app::format_bytes(connections.upload_total)
                });
            let activity_visible_changed = self.primary_workspace
                == manis_core::PrimaryWorkspace::Activity
                && (self.activity.tab == crate::app::activity::ActivityWorkspaceTab::Traffic
                    || self.activity.connections != connections.connections);
            if visible_summary_changed || activity_visible_changed {
                changed = true;
            }
            self.activity.connections = connections.connections;
            self.activity.connections_generation =
                self.activity.connections_generation.wrapping_add(1);
            if let ControllerState::Connected {
                active_connections,
                download_total,
                upload_total,
                ..
            } = &mut self.controller
            {
                *active_connections = next_count;
                *download_total = connections.download_total;
                *upload_total = connections.upload_total;
            }
        }
        if changed {
            cx.notify();
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| this.poll_live_runtime(generation, cx));
            }
        })
        .detach();
    }

    /// Synchronizes live `now` targets for automatic policy groups from Mihomo `/proxies`
    /// without blocking the UI thread or overwriting in-flight manual selections.
    pub(in crate::app) fn sync_live_policy_targets(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.live.policy_target_sync,
            crate::app::PolicyTargetSyncState::InFlight
        ) || self.configuration_transfer.active
            || self.busy.proxy_mode.is_some()
            || !matches!(self.controller, ControllerState::Connected { .. })
            || self.catalog.is_none()
        {
            return;
        }
        self.live.policy_target_sync = crate::app::PolicyTargetSyncState::InFlight;
        let generation = self.live.generation;
        let runtime = self.runtime.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let result = executor
                .spawn(async move { runtime.fetch_policy_group_targets() })
                .await;
            this.update(cx, |this, cx| {
                this.live.policy_target_sync = crate::app::PolicyTargetSyncState::default();
                if generation != this.live.generation
                    || !matches!(this.controller, ControllerState::Connected { .. })
                {
                    return;
                }
                if let Ok(targets) = result
                    && this.apply_live_policy_targets(&targets)
                {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(in crate::app) fn apply_live_policy_targets(
        &mut self,
        targets: &std::collections::BTreeMap<String, Option<String>>,
    ) -> bool {
        let Some(catalog) = self.catalog.as_mut() else {
            return false;
        };
        let updated = catalog.sync_automatic_targets(targets);
        for (group_id, node_id) in &updated {
            self.workspace
                .set_selection_for(group_id.clone(), node_id.clone());
        }
        !updated.is_empty()
    }

    /// Periodically samples the Manis UI process's physical memory footprint every 3 seconds.
    ///
    /// Runs only for non-fixture sessions so deterministic GPUI tests do not spawn unbounded
    /// background timers, and only notifies GPUI when displayed memory changes visibly.
    pub(in crate::app) fn ensure_memory_sampler(&mut self, cx: &mut Context<Self>) {
        if self.telemetry.memory_sampler.is_some() || self.runtime.is_fixture() {
            return;
        }
        self.telemetry.memory_sampler = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let ui_bytes = cx
                    .background_executor()
                    .spawn(async move { crate::memory::sample_ui_memory_bytes() })
                    .await;
                let Some(this) = this.upgrade() else {
                    break;
                };
                this.update(cx, |this, cx| {
                    let kernel_bytes =
                        if matches!(this.controller, ControllerState::Connected { .. }) {
                            this.telemetry.memory_usage.kernel_bytes
                        } else {
                            None
                        };
                    let next = crate::memory::MemorySnapshot {
                        ui_bytes,
                        kernel_bytes,
                    };
                    if this.telemetry.memory_usage.changed_visibly(next) {
                        this.telemetry.memory_usage = next;
                        cx.notify();
                    } else {
                        this.telemetry.memory_usage = next;
                    }
                });
            }
        }));
    }

    pub(in crate::app) fn fail_safe_stopped_managed_kernel(
        &mut self,
        cx: &mut Context<Self>,
    ) -> bool {
        let failure = match self.runtime.managed_health() {
            #[cfg(any(test, feature = "snapshot-fixtures"))]
            Ok(ManagedRuntimeHealth::NotManaged) => return false,
            Ok(ManagedRuntimeHealth::Running) => return false,
            Ok(ManagedRuntimeHealth::Stopped) => self
                .language()
                .localized(copy::app::THE_MANIS_MANAGED_KERNEL_STOPPED_UNEXPECTEDLY)
                .to_owned(),
            Err(error) => error.to_string(),
        };

        let language = self.language();
        let mut recovery_error = None;
        let was_system_proxy = self.proxy_mode == ProxyMode::System;
        if was_system_proxy {
            match self.system_proxy.lock() {
                Ok(mut system) => {
                    if let Err(error) = system.disable_with_language(language) {
                        recovery_error = Some(error.to_string());
                    } else {
                        self.proxy_mode = ProxyMode::Off;
                    }
                }
                Err(_poisoned) => {
                    recovery_error = Some(
                        language
                            .localized(copy::app::SYSTEM_PROXY_STATE_LOCK_WAS_DAMAGED)
                            .to_owned(),
                    );
                }
            }
        } else if self.proxy_mode == ProxyMode::Tun {
            match self.tun_dns.lock() {
                Ok(mut dns) => match dns.disable_with_language(language) {
                    Ok(()) => self.proxy_mode = ProxyMode::Off,
                    Err(error) => recovery_error = Some(error.to_string()),
                },
                Err(_poisoned) => {
                    recovery_error = Some(
                        language
                            .localized(copy::app::TUN_DNS_STATE_LOCK_WAS_DAMAGED)
                            .to_owned(),
                    );
                }
            }
        }

        self.live.generation = self.live.generation.wrapping_add(1);
        self.live.runtime = None;
        let endpoint = self.runtime.endpoint_label();
        self.controller = ControllerState::Failed {
            endpoint,
            message: failure.clone(),
        };
        self.status = match recovery_error {
            None if was_system_proxy => {
                format!(
                    "{}{}",
                    failure,
                    language.localized(
                        copy::app::SYSTEM_PROXY_WAS_RESTORED_RECONNECT_TO_RESTART_THE_KERNEL
                    )
                )
            }
            None => format!(
                "{}{}",
                failure,
                language.localized(copy::app::RECONNECT_TO_RESTART_THE_KERNEL)
            ),
            Some(recovery_error) => {
                format!(
                    "{}{}{}",
                    failure,
                    language.localized(copy::app::AUTOMATIC_SYSTEM_PROXY_RECOVERY_FAILED),
                    recovery_error
                )
            }
        };
        cx.notify();
        true
    }
    pub(in crate::app) fn shutdown_for_quit(&mut self, _cx: &mut Context<Self>) -> Task<()> {
        self.activity.collector.flush();
        let language = self.language();
        let operation = begin_operation(
            "app.shutdown.requested",
            format!("proxy_mode={:?}", self.proxy_mode),
        );
        if let Ok(mut dns) = self.tun_dns.lock()
            && let Err(error) = dns.shutdown_with_language(language)
        {
            record_operation(
                operation,
                LogLevel::Error,
                "tun_dns.shutdown.failed",
                error.to_string(),
            );
        }
        if self.proxy_mode == ProxyMode::Tun {
            match self.runtime.set_tun_enabled(false) {
                Ok(()) => record_operation(
                    operation,
                    LogLevel::Info,
                    "tun.shutdown.succeeded",
                    "controller accepted disable request",
                ),
                Err(error) => record_operation(
                    operation,
                    LogLevel::Error,
                    "tun.shutdown.failed",
                    error.to_string(),
                ),
            }
        }
        if let Ok(mut system) = self.system_proxy.lock()
            && let Err(error) = system.shutdown_with_language(language)
        {
            record_operation(
                operation,
                LogLevel::Error,
                "system_proxy.shutdown.failed",
                error.to_string(),
            );
        }
        match self.runtime.stop_managed() {
            Ok(()) => record_operation(
                operation,
                LogLevel::Info,
                "kernel.shutdown.succeeded",
                "managed kernel stop completed",
            ),
            Err(error) => {
                record_operation(operation, LogLevel::Error, "kernel.shutdown.failed", error);
            }
        }
        Task::ready(())
    }

    #[cfg(not(test))]
    pub(in crate::app) fn recover_stale_system_proxy(&mut self) {
        let language = self.language();
        match self.system_proxy.lock() {
            Ok(mut system) => {
                if let Err(error) = system.recover_stale_with_language(language) {
                    self.status = format!(
                        "{}{error}",
                        language.localized(copy::app::SYSTEM_PROXY_RECOVERY_NEEDS_ATTENTION)
                    );
                }
            }
            Err(_poisoned) => {
                language
                    .localized(copy::app::SYSTEM_PROXY_RECOVERY_STATE_IS_UNAVAILABLE)
                    .clone_into(&mut self.status);
            }
        }
        match self.tun_dns.lock() {
            Ok(mut dns) => {
                if let Err(error) = dns.recover_stale_with_language(language) {
                    self.status = format!(
                        "{}{error}",
                        language.localized(copy::app::TUN_DNS_RECOVERY_NEEDS_ATTENTION)
                    );
                }
            }
            Err(_poisoned) => {
                language
                    .localized(copy::app::TUN_DNS_RECOVERY_STATE_IS_UNAVAILABLE)
                    .clone_into(&mut self.status);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::AppContext as _;

    use crate::app::ManisApp;
    use crate::mihomo::{KernelLogEntry, TailscaleConnectionPhase};

    #[gpui::test]
    fn outbound_closed_log_and_manual_reprobe_clear_stale_tailscale_state(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(crate::init);
        let app = cx.new(|_| {
            let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:9090");
            app.tailscale.config.enabled = true;
            app.tailscale.status.phase = TailscaleConnectionPhase::Connected;
            app.tailscale.status.tailscale_ip = Some("100.88.1.2".to_owned());
            app
        });

        let changed = app.update(cx, |app, cx| {
            app.ingest_live_kernel_logs(
                vec![KernelLogEntry {
                    sequence: 1,
                    level: "info".to_owned(),
                    payload: "[Tailscale](Tailscale) tailscale outbound closed".to_owned(),
                    timestamp_ms: 1,
                }],
                cx,
            )
        });
        assert!(changed);
        app.read_with(cx, |app, _| {
            assert_eq!(
                app.tailscale.status.phase,
                TailscaleConnectionPhase::Connecting
            );
            assert!(app.tailscale.status.tailscale_ip.is_none());
            assert!(app.tailscale.status.detail.is_none());
        });

        app.update(cx, |app, cx| {
            app.tailscale.status.phase = TailscaleConnectionPhase::NeedsAuth;
            app.tailscale.status.detail = Some("stale auth prompt".to_owned());
            app.maybe_probe_tailscale_status(cx);
        });
        app.read_with(cx, |app, _| {
            assert_eq!(
                app.tailscale.status.phase,
                TailscaleConnectionPhase::Connecting
            );
            assert!(app.tailscale.status.detail.is_none());
        });

        app.update(cx, |app, cx| {
            app.tailscale.status.phase = TailscaleConnectionPhase::Connected;
            app.tailscale.status.tailscale_ip = Some("100.119.0.84".to_owned());
            assert!(app.ingest_live_kernel_logs(
                vec![KernelLogEntry {
                    sequence: 2,
                    level: "info".to_owned(),
                    payload: "Start initial configuration in progress".to_owned(),
                    timestamp_ms: 2,
                }],
                cx,
            ));
        });
        app.read_with(cx, |app, _| {
            assert_eq!(
                app.tailscale.status.phase,
                TailscaleConnectionPhase::Connecting
            );
            assert!(app.tailscale.status.tailscale_ip.is_none());
        });
    }
}
