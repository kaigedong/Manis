//! Linux desktop runtime bridge owning [`ManisService`], managed Mihomo lifecycle, unprivileged
//! system-proxy / Polkit TUN DNS sessions, live config hot-reload, async latency benchmarking,
//! and live telemetry sampling.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use manis_core::{ProxyMode, RoutingMode};
use manis_service::control_api::{
    ControlRequest, ControlResponse, ResponseSource, SetRoutingModeParams,
};
use manis_service::localization::Language;
use manis_service::mihomo::{self, ControllerRuntime, ManagedRuntimeHealth, ProxyDelayTarget};
use manis_service::service::{
    ManisService, ServiceCommand, ServiceWorkspaceSnapshot, config_file_signature,
};
use manis_service::system_proxy::{ProxyPorts, SystemProxySession, TunDnsSession};

use crate::model::{is_chinese_language, tr};

const PROXY_MODE_OFF: u8 = 0;
const PROXY_MODE_SYSTEM: u8 = 1;
const PROXY_MODE_TUN: u8 = 2;
const DEFAULT_MIXED_PORT: u16 = 17_890;

const fn encode_proxy_mode(mode: ProxyMode) -> u8 {
    match mode {
        ProxyMode::Off => PROXY_MODE_OFF,
        ProxyMode::System => PROXY_MODE_SYSTEM,
        ProxyMode::Tun => PROXY_MODE_TUN,
    }
}

const fn decode_proxy_mode(raw: u8) -> ProxyMode {
    match raw {
        PROXY_MODE_SYSTEM => ProxyMode::System,
        PROXY_MODE_TUN => ProxyMode::Tun,
        _ => ProxyMode::Off,
    }
}

const fn wire_proxy_mode(mode: ProxyMode) -> &'static str {
    match mode {
        ProxyMode::Off => "off",
        ProxyMode::System => "system",
        ProxyMode::Tun => "tun",
    }
}

struct ProxyTransportState {
    controller: Option<ControllerRuntime>,
    endpoint_info: Option<(String, Option<String>)>,
    mixed_port: u16,
    system_proxy: SystemProxySession,
    tun_dns: TunDnsSession,
    proxy_mode: ProxyMode,
}

impl Default for ProxyTransportState {
    fn default() -> Self {
        Self {
            controller: None,
            endpoint_info: None,
            mixed_port: DEFAULT_MIXED_PORT,
            system_proxy: SystemProxySession::default(),
            tun_dns: TunDnsSession::default(),
            proxy_mode: ProxyMode::Off,
        }
    }
}

type ConfigSignature = Option<(SystemTime, u64)>;

const EXTERNAL_CONFIG_DEBOUNCE: Duration = Duration::from_secs(1);

/// Rolling telemetry and runtime state shared across GTK views on the main thread.
pub struct LinuxRuntime {
    service: Arc<Mutex<ManisService>>,
    store_dir: PathBuf,
    proxy: Arc<Mutex<ProxyTransportState>>,
    proxy_mode_atomic: Arc<AtomicU8>,
    switching_proxy: Arc<AtomicBool>,
    prev_download: u64,
    prev_upload: u64,
    download_bps: u64,
    upload_bps: u64,
    cached_snapshot: RefCell<Option<Arc<ServiceWorkspaceSnapshot>>>,
    poll_in_flight: Arc<AtomicBool>,
    ui_refresh_needed: Arc<AtomicBool>,
    observed_config_sig: Arc<Mutex<ConfigSignature>>,
    pending_config_sig: Arc<Mutex<Option<(ConfigSignature, Instant)>>>,
}

impl LinuxRuntime {
    /// Opens a [`ManisService`] rooted at `store_dir`, recovers any stale system-proxy/DNS state
    /// from an earlier abnormal exit, and pre-warms the standby Mihomo core in the background when
    /// `startup.auto_connect` is enabled and proxy sources exist.
    ///
    /// # Errors
    ///
    /// Returns an error message if the configuration store cannot be opened.
    pub fn open(store_dir: PathBuf) -> Result<Self, String> {
        let _ = thread::Builder::new()
            .name("manis-gtk-warm-core".to_owned())
            .spawn(|| {
                let _ = manis_service::core_update::probe_installed_core_version();
            });
        let service = ManisService::open(store_dir.clone()).map_err(|error| error.to_string())?;
        let snap = service.snapshot_arc();
        let lang = language_from_code(&snap.language);
        let isolated = std::env::var_os("MANIS_PREVIEW_READONLY_PROXY").is_some()
            || std::env::var_os("MANIS_STORE_DIR").is_some();

        let mut transport = ProxyTransportState::default();
        if !isolated {
            let _ = transport.system_proxy.recover_stale_with_language(lang);
            let _ = transport.tun_dns.recover_stale_with_language(lang);
        }

        let should_prewarm = !isolated
            && snap.startup.auto_connect
            && (!snap.config.subscriptions.is_empty() || !snap.config.single_nodes.is_empty());

        let service_arc = Arc::new(Mutex::new(service));
        let proxy_arc = Arc::new(Mutex::new(transport));

        if should_prewarm {
            spawn_standby_prewarm(
                Arc::clone(&service_arc),
                Arc::clone(&proxy_arc),
                store_dir.clone(),
            );
        }

        let initial_config_sig = config_file_signature(&store_dir);

        Ok(Self {
            service: service_arc,
            store_dir,
            proxy: proxy_arc,
            proxy_mode_atomic: Arc::new(AtomicU8::new(PROXY_MODE_OFF)),
            switching_proxy: Arc::new(AtomicBool::new(false)),
            prev_download: 0,
            prev_upload: 0,
            download_bps: 0,
            upload_bps: 0,
            cached_snapshot: RefCell::new(None),
            poll_in_flight: Arc::new(AtomicBool::new(false)),
            ui_refresh_needed: Arc::new(AtomicBool::new(false)),
            observed_config_sig: Arc::new(Mutex::new(initial_config_sig)),
            pending_config_sig: Arc::new(Mutex::new(None)),
        })
    }

    /// Returns the store directory backing this runtime.
    #[must_use]
    pub fn store_dir(&self) -> &Path {
        &self.store_dir
    }

    /// Returns a handler closure for the local Unix-domain Control API server that executes
    /// [`ControlRequest::Reload`] end-to-end (store validation + Mihomo hot-reload + UI refresh)
    /// and forwards all other requests to [`ManisService::handle_control_request`].
    pub fn control_handler(
        &self,
    ) -> impl Fn(ControlRequest) -> ControlResponse + Send + Sync + 'static {
        let service = Arc::clone(&self.service);
        let proxy = Arc::clone(&self.proxy);
        let store_dir = self.store_dir.clone();
        let ui_refresh = Arc::clone(&self.ui_refresh_needed);
        let observed_sig = Arc::clone(&self.observed_config_sig);
        let pending_sig = Arc::clone(&self.pending_config_sig);
        move |request| match request {
            ControlRequest::Reload => reload_config_and_apply_kernel(
                &service,
                &proxy,
                &store_dir,
                &ui_refresh,
                &observed_sig,
                &pending_sig,
            ),
            other => {
                let mutates_ui = matches!(
                    other,
                    ControlRequest::SelectPolicy(_) | ControlRequest::SetRoutingMode(_)
                );
                let resp = {
                    let mut guard = service.lock().unwrap_or_else(PoisonError::into_inner);
                    guard.handle_control_request(other)
                };
                if resp.ok && mutates_ui {
                    *observed_sig.lock().unwrap_or_else(PoisonError::into_inner) =
                        config_file_signature(&store_dir);
                    *pending_sig.lock().unwrap_or_else(PoisonError::into_inner) = None;
                    ui_refresh.store(true, Ordering::Release);
                }
                resp
            }
        }
    }

    /// Consumes and returns whether an external Control API call or external `config.jsonc` edit
    /// changed workspace state and requires a full UI refresh.
    #[must_use]
    pub fn take_ui_refresh_needed(&self) -> bool {
        self.ui_refresh_needed.swap(false, Ordering::AcqRel)
    }

    /// Returns the active desktop proxy mode without blocking on background transitions.
    #[must_use]
    pub fn proxy_mode(&self) -> ProxyMode {
        decode_proxy_mode(self.proxy_mode_atomic.load(Ordering::Acquire))
    }

    /// Returns whether a proxy mode transition is currently running on a worker thread.
    #[must_use]
    pub fn is_switching_proxy(&self) -> bool {
        self.switching_proxy.load(Ordering::Acquire)
    }

    /// Drops the main-thread cached snapshot so the next read fetches the latest service state.
    pub fn invalidate_snapshot_cache(&self) {
        *self.cached_snapshot.borrow_mut() = None;
    }

    /// Returns a zero-copy `Arc` to the current redacted [`ServiceWorkspaceSnapshot`].
    #[must_use]
    pub fn snapshot(&self) -> Arc<ServiceWorkspaceSnapshot> {
        let snap = {
            let guard = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            guard.snapshot_arc()
        };
        *self.cached_snapshot.borrow_mut() = Some(Arc::clone(&snap));
        snap
    }

    /// Returns whether the active interface language is Simplified Chinese.
    #[must_use]
    pub fn is_chinese(&self) -> bool {
        if let Some(cached) = self.cached_snapshot.borrow().as_ref() {
            return is_chinese_language(&cached.language);
        }
        is_chinese_language(&self.snapshot().language)
    }

    /// Returns the latest observed `(download_bps, upload_bps)` rates.
    #[must_use]
    pub const fn live_rates(&self) -> (u64, u64) {
        (self.download_bps, self.upload_bps)
    }

    fn current_controller_clone(&self) -> Option<ControllerRuntime> {
        self.proxy
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .controller
            .clone()
    }

    /// Dispatches a typed [`ServiceCommand`] against [`ManisService`], hot-reloading the live
    /// managed Mihomo daemon whenever a routing or source mutation succeeds while connected.
    pub fn dispatch(&self, command: ServiceCommand) -> ControlResponse {
        let should_reload = command_mutates_profile(&command);
        let selected_node_hint = match &command {
            ServiceCommand::SelectGlobalNode { node_name, .. } => Some(node_name.clone()),
            ServiceCommand::Control(ControlRequest::SelectPolicy(params)) => {
                Some(params.node.clone())
            }
            _ => None,
        };
        let resp = {
            let mut guard = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            guard.dispatch_command(command)
        };
        if resp.ok
            && should_reload
            && let Some(controller) = self.current_controller_clone()
        {
            match controller.apply_saved_sources(&self.store_dir) {
                Ok(_) => {
                    let mut guard = self.service.lock().unwrap_or_else(PoisonError::into_inner);
                    let _ = guard.dispatch_command(ServiceCommand::SyncLiveRuntime {
                        core_log_path: None,
                    });
                }
                Err(error) => {
                    *self.cached_snapshot.borrow_mut() = None;
                    return ControlResponse::err(
                        manis_service::control_api::ResponseSource::LiveDaemon,
                        "kernel_reload_failed",
                        error.to_string(),
                    );
                }
            }
        }
        if resp.ok
            && let Some(node_name) = selected_node_hint
            && let Some(controller) = self.current_controller_clone()
        {
            spawn_exit_ip_probe_worker(
                Arc::clone(&self.service),
                controller,
                vec![ProxyDelayTarget::direct(node_name)],
                false,
            );
        }
        if resp.ok {
            *self
                .observed_config_sig
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = config_file_signature(&self.store_dir);
            *self
                .pending_config_sig
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = None;
        }
        *self.cached_snapshot.borrow_mut() = None;
        resp
    }

    /// Switches routing mode (`rule`, `global`, `direct`) and persists to `config.jsonc`.
    pub fn set_routing_mode(&self, mode: RoutingMode) -> ControlResponse {
        self.dispatch(ServiceCommand::Control(ControlRequest::SetRoutingMode(
            SetRoutingModeParams {
                mode: mode.wire_value().to_owned(),
            },
        )))
    }

    /// Spawns a non-blocking latency benchmark for `group_name` on a worker thread and returns a
    /// channel delivering the number of measured nodes (or an error message).
    #[must_use]
    pub fn spawn_group_benchmark(
        &self,
        group_name: String,
        candidates: Vec<String>,
    ) -> async_channel::Receiver<Result<usize, String>> {
        let (tx, rx) = async_channel::bounded(1);
        let service = Arc::clone(&self.service);
        let controller = self.current_controller_clone();
        let snap = self.snapshot();
        let policy_names: BTreeSet<String> = snap
            .policies
            .groups
            .iter()
            .map(|g| g.name.clone())
            .collect();
        let provider_by_node: HashMap<String, String> = snap
            .node_sources
            .iter()
            .flat_map(|src| src.nodes.iter())
            .filter_map(|node| {
                let provider = node.runtime_provider_name.as_deref()?.trim();
                (!provider.is_empty()).then(|| (node.name.clone(), provider.to_owned()))
            })
            .collect();

        let _ = thread::Builder::new()
            .name("manis-gtk-bench".to_owned())
            .spawn(move || {
                let Some(runtime) = controller else {
                    let _ = tx.send_blocking(Err(
                        "Connect System Proxy or TUN first to run live latency tests".to_owned(),
                    ));
                    return;
                };
                let targets: Vec<ProxyDelayTarget> = candidates
                    .into_iter()
                    .filter(|n| {
                        !matches!(
                            n.as_str(),
                            "DIRECT" | "REJECT" | manis_profile::MANIS_GLOBAL_GROUP_NAME
                        ) && !policy_names.contains(n)
                    })
                    .map(|name| match provider_by_node.get(&name) {
                        Some(provider) => ProxyDelayTarget::provider(provider.clone(), name),
                        None => ProxyDelayTarget::direct(name),
                    })
                    .collect();
                let tested_names: Vec<String> =
                    targets.iter().map(|t| t.name().to_owned()).collect();
                let result = runtime
                    .test_policy_group_delay(&group_name, &targets)
                    .map(|snap| snap.delays)
                    .map_err(|err| err.to_string());
                match result {
                    Ok(delays) => {
                        let count = delays.len();
                        let alive_targets: Vec<ProxyDelayTarget> = targets
                            .into_iter()
                            .filter(|t| delays.contains_key(t.name()))
                            .collect();
                        record_benchmark_delays_and_sync(&service, &tested_names, &delays);
                        if !alive_targets.is_empty() {
                            spawn_exit_ip_probe_worker(
                                Arc::clone(&service),
                                runtime,
                                alive_targets,
                                true,
                            );
                        }
                        let _ = tx.send_blocking(Ok(count));
                    }
                    Err(err) => {
                        let _ = tx.send_blocking(Err(err));
                    }
                }
            });
        rx
    }

    /// Spawns a non-blocking latency benchmark for all nodes in a subscription or single-node
    /// source using provider-scoped `ProxyDelayTarget`s without touching `__MANIS_GLOBAL__` or
    /// any active TUN session.
    #[must_use]
    pub fn spawn_source_benchmark(
        &self,
        targets: Vec<(Option<String>, String)>,
    ) -> async_channel::Receiver<Result<usize, String>> {
        let (tx, rx) = async_channel::bounded(1);
        let service = Arc::clone(&self.service);
        let controller = self.current_controller_clone();

        let _ = thread::Builder::new()
            .name("manis-gtk-source-bench".to_owned())
            .spawn(move || {
                let Some(runtime) = controller else {
                    let _ = tx.send_blocking(Err(
                        "Connect System Proxy or TUN first to run live latency tests".to_owned(),
                    ));
                    return;
                };
                let delay_targets: Vec<ProxyDelayTarget> = targets
                    .into_iter()
                    .filter(|(_, name)| !matches!(name.as_str(), "DIRECT" | "REJECT"))
                    .map(|(provider, name)| match provider {
                        Some(p) if !p.is_empty() => ProxyDelayTarget::provider(p, name),
                        _ => ProxyDelayTarget::direct(name),
                    })
                    .collect();
                let tested_names: Vec<String> =
                    delay_targets.iter().map(|t| t.name().to_owned()).collect();
                let result = runtime
                    .test_proxy_delay_targets_with_progress(&delay_targets, |_name, _delay| {})
                    .map_err(|err| err.to_string());
                match result {
                    Ok(delays) => {
                        let count = delays.len();
                        let alive_targets: Vec<ProxyDelayTarget> = delay_targets
                            .into_iter()
                            .filter(|t| delays.contains_key(t.name()))
                            .collect();
                        record_benchmark_delays_and_sync(&service, &tested_names, &delays);
                        if !alive_targets.is_empty() {
                            spawn_exit_ip_probe_worker(
                                Arc::clone(&service),
                                runtime,
                                alive_targets,
                                true,
                            );
                        }
                        let _ = tx.send_blocking(Ok(count));
                    }
                    Err(err) => {
                        let _ = tx.send_blocking(Err(err));
                    }
                }
            });
        rx
    }

    /// Downloads and previews a fresh node list for `subscription_id` on a background thread.
    #[must_use]
    pub fn spawn_subscription_refresh(
        &self,
        subscription_id: String,
    ) -> async_channel::Receiver<ControlResponse> {
        let (tx, rx) = async_channel::bounded(1);
        let service = Arc::clone(&self.service);
        let store_dir = self.store_dir.clone();
        let controller = self.current_controller_clone();
        let _ = thread::Builder::new()
            .name("manis-gtk-sub-refresh".to_owned())
            .spawn(move || {
                let resp = {
                    let mut guard = service.lock().unwrap_or_else(PoisonError::into_inner);
                    guard.dispatch_command(ServiceCommand::RefreshSubscription {
                        id: subscription_id,
                    })
                };
                if resp.ok
                    && let Some(runtime) = controller
                    && runtime.apply_saved_sources(&store_dir).is_ok()
                {
                    let mut guard = service.lock().unwrap_or_else(PoisonError::into_inner);
                    let _ = guard.dispatch_command(ServiceCommand::SyncLiveRuntime {
                        core_log_path: None,
                    });
                }
                let _ = tx.send_blocking(resp);
            });
        rx
    }

    /// Resets the device-local Tailscale state directory so this machine can re-authenticate cleanly.
    ///
    /// # Errors
    ///
    /// Returns an error message if the state directory cannot be cleared.
    pub fn reset_tailscale_state(&self) -> Result<(), String> {
        let runtime = self
            .current_controller_clone()
            .unwrap_or_else(|| mihomo::configured_runtime(Some(&self.store_dir)));
        mihomo::reset_tailscale_device_state(&runtime)
    }

    /// Checks upstream Mihomo Meta releases on a background thread and reports a localized status
    /// message via channel.
    #[must_use]
    pub fn spawn_core_update_check(
        current_version: Option<String>,
        zh: bool,
    ) -> async_channel::Receiver<Result<String, String>> {
        let (tx, rx) = async_channel::bounded(1);
        let _ = thread::Builder::new()
            .name("manis-gtk-core-update".to_owned())
            .spawn(move || {
                let res =
                    manis_service::core_update::check_for_core_update(current_version.as_deref())
                        .map(|check| match check {
                            manis_service::core_update::CoreUpdateCheck::Current { version } => {
                                if zh {
                                    format!("Mihomo 内核已是最新（{version}）")
                                } else {
                                    format!("Mihomo core is up to date ({version})")
                                }
                            }
                            manis_service::core_update::CoreUpdateCheck::Available(asset) => {
                                if zh {
                                    format!("发现新版本内核：{}（{}）", asset.version, asset.name)
                                } else {
                                    format!(
                                        "New Mihomo core available: {} ({})",
                                        asset.version, asset.name
                                    )
                                }
                            }
                        })
                        .map_err(|err| err.to_string());
                let _ = tx.send_blocking(res);
            });
        rx
    }

    /// Checks upstream Manis application releases on a background thread.
    #[must_use]
    pub fn spawn_app_update_check(zh: bool) -> async_channel::Receiver<Result<String, String>> {
        let (tx, rx) = async_channel::bounded(1);
        let _ = thread::Builder::new()
            .name("manis-gtk-app-update".to_owned())
            .spawn(move || {
                let res = manis_service::app_update::check_for_update()
                    .map(|opt| match opt {
                        Some(update) => {
                            if zh {
                                format!("发现 Manis 新版本：{}", update.version)
                            } else {
                                format!("New Manis release available: {}", update.version)
                            }
                        }
                        None => tr(zh, "当前已是最新 Manis 版本", "Manis is already up to date")
                            .to_owned(),
                    })
                    .map_err(|err| format!("{err:?}"));
                let _ = tx.send_blocking(res);
            });
        rx
    }

    /// Spawns a non-blocking proxy mode transition (`Off`, `System`, or `Tun`) on a worker thread
    /// so GTK4 never freezes while Mihomo starts or Polkit authorizes TUN DNS.
    ///
    /// Returns `None` if a transition is already in flight or the requested mode is already active.
    #[must_use]
    pub fn spawn_set_proxy_mode(
        &self,
        target: ProxyMode,
    ) -> Option<async_channel::Receiver<Result<String, String>>> {
        if target == self.proxy_mode() {
            return None;
        }
        if self.switching_proxy.swap(true, Ordering::AcqRel) {
            return None;
        }

        let (tx, rx) = async_channel::bounded(1);
        let service = Arc::clone(&self.service);
        let proxy = Arc::clone(&self.proxy);
        let proxy_mode_atomic = Arc::clone(&self.proxy_mode_atomic);
        let switching_proxy = Arc::clone(&self.switching_proxy);
        let store_dir = self.store_dir.clone();

        let spawned = thread::Builder::new()
            .name("manis-gtk-proxy-mode".to_owned())
            .spawn(move || {
                let result = apply_proxy_mode_worker(
                    &service,
                    &proxy,
                    &proxy_mode_atomic,
                    &store_dir,
                    target,
                );
                switching_proxy.store(false, Ordering::Release);
                let _ = tx.send_blocking(result);
            });
        if spawned.is_err() {
            self.switching_proxy.store(false, Ordering::Release);
            return None;
        }
        Some(rx)
    }

    /// Resets per-second throughput counters after a proxy mode switch completes.
    pub fn reset_rate_counters(&mut self) {
        *self.cached_snapshot.borrow_mut() = None;
        self.prev_download = 0;
        self.prev_upload = 0;
        self.download_bps = 0;
        self.upload_bps = 0;
    }

    /// Spawns a non-blocking live runtime sync (plus debounced external `config.jsonc` reload) on
    /// a worker thread so 120Hz GTK frames never wait on filesystem or Mihomo RPCs. Returns
    /// `None` when disconnected with no external config edits pending, or if a poll is in flight.
    #[must_use]
    pub fn spawn_live_poll(&self) -> Option<async_channel::Receiver<(u64, u64)>> {
        let connected =
            self.proxy_mode() != ProxyMode::Off || self.current_controller_clone().is_some();
        let config_changed = {
            let current = config_file_signature(&self.store_dir);
            let observed = *self
                .observed_config_sig
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            current != observed
        };
        if !connected && !config_changed {
            return None;
        }
        if self.poll_in_flight.swap(true, Ordering::AcqRel) {
            return None;
        }
        let (tx, rx) = async_channel::bounded(1);
        let service = Arc::clone(&self.service);
        let proxy = Arc::clone(&self.proxy);
        let store_dir = self.store_dir.clone();
        let ui_refresh = Arc::clone(&self.ui_refresh_needed);
        let observed_sig = Arc::clone(&self.observed_config_sig);
        let pending_sig = Arc::clone(&self.pending_config_sig);
        let in_flight = Arc::clone(&self.poll_in_flight);
        let spawned = thread::Builder::new()
            .name("manis-gtk-live-poll".to_owned())
            .spawn(move || {
                maybe_reload_external_config(
                    &service,
                    &proxy,
                    &store_dir,
                    &ui_refresh,
                    &observed_sig,
                    &pending_sig,
                );
                let totals = if connected {
                    let mut guard = service.lock().unwrap_or_else(PoisonError::into_inner);
                    let resp = guard.dispatch_command(ServiceCommand::SyncLiveRuntime {
                        core_log_path: None,
                    });
                    if resp.ok {
                        let snap = guard.snapshot_arc();
                        Some((
                            snap.status.download_total_bytes,
                            snap.status.upload_total_bytes,
                        ))
                    } else {
                        None
                    }
                } else {
                    Some((0, 0))
                };
                in_flight.store(false, Ordering::Release);
                if let Some(pair) = totals {
                    let _ = tx.send_blocking(pair);
                }
            });
        if spawned.is_err() {
            self.poll_in_flight.store(false, Ordering::Release);
            return None;
        }
        Some(rx)
    }

    /// Applies `(download_total_bytes, upload_total_bytes)` delivered by [`Self::spawn_live_poll`]
    /// on the main thread and updates rolling per-second throughput estimates.
    pub fn apply_polled_totals(&mut self, down_total: u64, up_total: u64) {
        *self.cached_snapshot.borrow_mut() = None;
        if self.proxy_mode() == ProxyMode::Off {
            self.download_bps = 0;
            self.upload_bps = 0;
            return;
        }
        let down_delta = if self.prev_download > 0 {
            down_total.saturating_sub(self.prev_download)
        } else {
            0
        };
        let up_delta = if self.prev_upload > 0 {
            up_total.saturating_sub(self.prev_upload)
        } else {
            0
        };
        self.prev_download = down_total;
        self.prev_upload = up_total;
        // Timer polls every 2 seconds.
        self.download_bps = down_delta / 2;
        self.upload_bps = up_delta / 2;
    }

    /// Safely restores system proxy / TUN DNS and stops the managed kernel on application exit.
    pub fn shutdown(&mut self) {
        let lang = language_from_code(&self.snapshot().language);
        let mut state = self.proxy.lock().unwrap_or_else(PoisonError::into_inner);
        let was_tun = state.proxy_mode == ProxyMode::Tun;
        let _ = state.system_proxy.shutdown_with_language(lang);
        let _ = state.tun_dns.shutdown_with_language(lang);
        if let Some(controller) = state.controller.take() {
            if was_tun {
                let _ = controller.set_tun_enabled(false);
            }
            let _ = controller.stop_managed();
        }
        state.endpoint_info = None;
        state.proxy_mode = ProxyMode::Off;
        drop(state);

        self.proxy_mode_atomic
            .store(PROXY_MODE_OFF, Ordering::Release);
        {
            let mut guard = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = guard.dispatch_command(ServiceCommand::DetachLiveController);
        }
        self.reset_rate_counters();
    }
}

fn language_from_code(code: &str) -> Language {
    if is_chinese_language(code) {
        Language::SimplifiedChinese
    } else {
        Language::English
    }
}

fn spawn_standby_prewarm(
    service: Arc<Mutex<ManisService>>,
    proxy: Arc<Mutex<ProxyTransportState>>,
    store_dir: PathBuf,
) {
    let _ = thread::Builder::new()
        .name("manis-gtk-prewarm".to_owned())
        .spawn(move || {
            let mut state = proxy.lock().unwrap_or_else(PoisonError::into_inner);
            if state.controller.is_some() {
                return;
            }
            if let Ok((endpoint, secret, _port)) =
                ensure_connected_controller(&mut state, &store_dir)
            {
                let wire = wire_proxy_mode(state.proxy_mode).to_owned();
                let controller = state.controller.clone();
                drop(state);
                {
                    let mut guard = service.lock().unwrap_or_else(PoisonError::into_inner);
                    let _ = guard.dispatch_command(ServiceCommand::AttachLiveController {
                        endpoint,
                        secret,
                        proxy_mode: Some(wire),
                    });
                    let _ = guard.dispatch_command(ServiceCommand::SyncLiveRuntime {
                        core_log_path: None,
                    });
                }
                if let Some(ctrl) = controller {
                    spawn_active_exits_ip_probe(Arc::clone(&service), ctrl);
                }
            }
        });
}

fn record_benchmark_delays_and_sync(
    service: &Arc<Mutex<ManisService>>,
    tested_names: &[String],
    delays: &BTreeMap<String, u16>,
) {
    let mut latencies = BTreeMap::new();
    for name in tested_names {
        latencies.insert(name.clone(), None);
    }
    for (name, delay) in delays {
        if *delay > 0 {
            latencies.insert(name.clone(), Some(u64::from(*delay)));
        }
    }
    let mut guard = service.lock().unwrap_or_else(PoisonError::into_inner);
    let _ = guard.dispatch_command(ServiceCommand::RecordBenchmarkResults {
        latencies,
        exit_ips: BTreeMap::new(),
        measured_at_unix_secs: 0,
    });
    let _ = guard.dispatch_command(ServiceCommand::SyncLiveRuntime {
        core_log_path: None,
    });
}

fn spawn_active_exits_ip_probe(service: Arc<Mutex<ManisService>>, controller: ControllerRuntime) {
    let snap = {
        let guard = service.lock().unwrap_or_else(PoisonError::into_inner);
        guard.snapshot_arc()
    };
    let policy_names: BTreeSet<&str> = snap
        .policies
        .groups
        .iter()
        .map(|g| g.name.as_str())
        .collect();
    let mut ordered = Vec::new();
    let mut seen = BTreeSet::new();
    let mut push_name = |name: &str| {
        if !name.is_empty()
            && !matches!(
                name,
                "DIRECT" | "REJECT" | manis_profile::MANIS_GLOBAL_GROUP_NAME
            )
            && !policy_names.contains(name)
            && seen.insert(name.to_owned())
        {
            ordered.push(ProxyDelayTarget::direct(name.to_owned()));
        }
    };
    if let Some(global) = snap.policies.global_target.as_deref() {
        push_name(global);
    }
    for group in &snap.policies.groups {
        if let Some(cur) = group.current.as_deref() {
            push_name(cur);
        }
    }
    if !ordered.is_empty() {
        spawn_exit_ip_probe_worker(service, controller, ordered, false);
    }
}

fn spawn_exit_ip_probe_worker(
    service: Arc<Mutex<ManisService>>,
    controller: ControllerRuntime,
    targets: Vec<ProxyDelayTarget>,
    force_refresh: bool,
) {
    let snap = {
        let guard = service.lock().unwrap_or_else(PoisonError::into_inner);
        guard.snapshot_arc()
    };
    let policy_names: BTreeSet<String> = snap
        .policies
        .groups
        .iter()
        .map(|g| g.name.clone())
        .collect();
    let cached_ips: BTreeSet<String> = snap
        .node_sources
        .iter()
        .flat_map(|src| src.nodes.iter())
        .filter(|node| node.exit_ip.is_some())
        .map(|node| node.name.clone())
        .collect();
    let mut seen = BTreeSet::new();
    let filtered: Vec<ProxyDelayTarget> = targets
        .into_iter()
        .filter(|target| {
            let name = target.name();
            !name.is_empty()
                && !matches!(
                    name,
                    "DIRECT" | "REJECT" | manis_profile::MANIS_GLOBAL_GROUP_NAME
                )
                && !policy_names.contains(name)
                && (force_refresh || !cached_ips.contains(name))
                && seen.insert(name.to_owned())
        })
        .collect();
    if filtered.is_empty() {
        return;
    }

    let _ = thread::Builder::new()
        .name("manis-gtk-exit-ip".to_owned())
        .spawn(move || {
            controller.probe_exit_ip_targets(&filtered, |name, ip| {
                if let Some(ipv4) = ip {
                    let mut guard = service.lock().unwrap_or_else(PoisonError::into_inner);
                    let _ = guard.dispatch_command(ServiceCommand::RecordBenchmarkResults {
                        latencies: BTreeMap::new(),
                        exit_ips: BTreeMap::from([(name.to_owned(), ipv4.to_string())]),
                        measured_at_unix_secs: 0,
                    });
                }
            });
        });
}

fn ensure_connected_controller(
    state: &mut ProxyTransportState,
    store_dir: &Path,
) -> Result<(String, Option<String>, u16), String> {
    if let Some(existing) = state.controller.as_ref()
        && existing.managed_health().ok() == Some(ManagedRuntimeHealth::Running)
        && let Some((endpoint, secret)) = state.endpoint_info.as_ref()
    {
        return Ok((endpoint.clone(), secret.clone(), state.mixed_port));
    }

    if let Some(stale) = state.controller.take() {
        let _ = stale.stop_managed();
    }
    state.endpoint_info = None;

    let runtime = mihomo::configured_runtime(Some(store_dir));
    let connected = runtime.connect().map_err(|error| error.to_string())?;
    let mixed_port = connected
        .snapshot
        .runtime
        .mixed_port
        .unwrap_or(DEFAULT_MIXED_PORT);
    let endpoint = connected.controller_endpoint;
    let secret = connected.controller_secret;
    state.controller = Some(runtime);
    state.endpoint_info = Some((endpoint.clone(), secret.clone()));
    state.mixed_port = mixed_port;
    Ok((endpoint, secret, mixed_port))
}

fn enable_tun_with_dns(
    controller: &ControllerRuntime,
    tun_dns: &mut TunDnsSession,
    lang: Language,
) -> Result<(), String> {
    tun_dns
        .prepare_with_language(lang)
        .map_err(|error| error.to_string())?;
    if let Err(error) = controller.set_tun_enabled(true) {
        let _ = tun_dns.disable_with_language(lang);
        return Err(error.to_string());
    }
    if let Err(error) = tun_dns.activate_with_language(lang) {
        let _ = tun_dns.disable_with_language(lang);
        let _ = controller.set_tun_enabled(false);
        return Err(error.to_string());
    }
    Ok(())
}

fn disable_tun_with_dns(
    controller: &ControllerRuntime,
    tun_dns: &mut TunDnsSession,
    lang: Language,
) -> Result<(), String> {
    tun_dns
        .disable_with_language(lang)
        .map_err(|error| error.to_string())?;
    if let Err(error) = controller.set_tun_enabled(false) {
        let _ = tun_dns
            .prepare_with_language(lang)
            .and_then(|()| tun_dns.activate_with_language(lang));
        return Err(error.to_string());
    }
    Ok(())
}

fn apply_proxy_mode_worker(
    service: &Arc<Mutex<ManisService>>,
    proxy: &Arc<Mutex<ProxyTransportState>>,
    proxy_mode_atomic: &Arc<AtomicU8>,
    store_dir: &Path,
    target: ProxyMode,
) -> Result<String, String> {
    let lang_code = {
        let guard = service.lock().unwrap_or_else(PoisonError::into_inner);
        guard.snapshot_arc().language.clone()
    };
    let zh = is_chinese_language(&lang_code);
    let lang = language_from_code(&lang_code);

    if target != ProxyMode::Off && std::env::var_os("MANIS_PREVIEW_READONLY_PROXY").is_some() {
        return Err(tr(
            zh,
            "当前为隔离预览窗口，为保护正在运行的旧版代理连接，已禁用接管切换（可用 --allow-proxy 开启）",
            "Isolated preview mode: proxy takeover disabled to protect your active connection (pass --allow-proxy to enable)",
        )
        .to_owned());
    }

    let mut state = proxy.lock().unwrap_or_else(PoisonError::into_inner);
    let previous = state.proxy_mode;
    if target == previous {
        return Ok(tr(zh, "代理模式无变化", "Proxy mode unchanged").to_owned());
    }

    let attached = transition_proxy_state(&mut state, store_dir, previous, target, lang)?;
    state.proxy_mode = target;
    let controller_for_probe = (target != ProxyMode::Off)
        .then(|| state.controller.clone())
        .flatten();
    proxy_mode_atomic.store(encode_proxy_mode(target), Ordering::Release);
    drop(state);

    if let Some((endpoint, secret)) = attached {
        let mut guard = service.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = guard.dispatch_command(ServiceCommand::AttachLiveController {
            endpoint,
            secret,
            proxy_mode: Some(wire_proxy_mode(target).to_owned()),
        });
        let _ = guard.dispatch_command(ServiceCommand::SyncLiveRuntime {
            core_log_path: None,
        });
    }
    if let Some(ctrl) = controller_for_probe {
        spawn_active_exits_ip_probe(Arc::clone(service), ctrl);
    }

    Ok(match target {
        ProxyMode::System => tr(zh, "已开启系统代理", "System proxy enabled").to_owned(),
        ProxyMode::Tun => tr(zh, "已开启 TUN 全局接管", "TUN mode enabled").to_owned(),
        ProxyMode::Off => tr(zh, "已断开代理并恢复网络", "Proxy disconnected").to_owned(),
    })
}

fn transition_proxy_state(
    state: &mut ProxyTransportState,
    store_dir: &Path,
    previous: ProxyMode,
    target: ProxyMode,
    lang: Language,
) -> Result<Option<(String, Option<String>)>, String> {
    match (previous, target) {
        (ProxyMode::System, ProxyMode::Off) => {
            state
                .system_proxy
                .disable_with_language(lang)
                .map_err(|error| error.to_string())?;
            Ok(state.endpoint_info.clone())
        }
        (ProxyMode::Tun, ProxyMode::Off) => {
            if let Some(controller) = state.controller.clone() {
                disable_tun_with_dns(&controller, &mut state.tun_dns, lang)?;
            } else {
                let _ = state.tun_dns.disable_with_language(lang);
            }
            Ok(state.endpoint_info.clone())
        }
        (ProxyMode::Off, ProxyMode::System) => {
            let (endpoint, secret, mixed_port) = ensure_connected_controller(state, store_dir)?;
            let ports = ProxyPorts {
                http: Some(mixed_port),
                socks: Some(mixed_port),
            };
            state
                .system_proxy
                .enable_with_language(ports, lang)
                .map_err(|error| error.to_string())?;
            Ok(Some((endpoint, secret)))
        }
        (ProxyMode::Off, ProxyMode::Tun) => {
            let (endpoint, secret, _mixed_port) = ensure_connected_controller(state, store_dir)?;
            let controller = state
                .controller
                .clone()
                .ok_or_else(|| "managed kernel unavailable".to_owned())?;
            enable_tun_with_dns(&controller, &mut state.tun_dns, lang)?;
            Ok(Some((endpoint, secret)))
        }
        (ProxyMode::System, ProxyMode::Tun) => {
            let (endpoint, secret, mixed_port) = ensure_connected_controller(state, store_dir)?;
            let controller = state
                .controller
                .clone()
                .ok_or_else(|| "managed kernel unavailable".to_owned())?;
            state
                .system_proxy
                .disable_with_language(lang)
                .map_err(|error| error.to_string())?;
            if let Err(error) = enable_tun_with_dns(&controller, &mut state.tun_dns, lang) {
                let ports = ProxyPorts {
                    http: Some(mixed_port),
                    socks: Some(mixed_port),
                };
                let _ = state.system_proxy.enable_with_language(ports, lang);
                return Err(error);
            }
            Ok(Some((endpoint, secret)))
        }
        (ProxyMode::Tun, ProxyMode::System) => {
            let (endpoint, secret, mixed_port) = ensure_connected_controller(state, store_dir)?;
            let controller = state
                .controller
                .clone()
                .ok_or_else(|| "managed kernel unavailable".to_owned())?;
            disable_tun_with_dns(&controller, &mut state.tun_dns, lang)?;
            let ports = ProxyPorts {
                http: Some(mixed_port),
                socks: Some(mixed_port),
            };
            if let Err(error) = state.system_proxy.enable_with_language(ports, lang) {
                let _ = enable_tun_with_dns(&controller, &mut state.tun_dns, lang);
                return Err(error.to_string());
            }
            Ok(Some((endpoint, secret)))
        }
        (ProxyMode::Off, ProxyMode::Off)
        | (ProxyMode::System, ProxyMode::System)
        | (ProxyMode::Tun, ProxyMode::Tun) => Ok(state.endpoint_info.clone()),
    }
}

const fn command_mutates_profile(command: &ServiceCommand) -> bool {
    matches!(
        command,
        ServiceCommand::ReorderRulePipeline { .. }
            | ServiceCommand::ToggleRuleBlock { .. }
            | ServiceCommand::RetargetRuleBlock { .. }
            | ServiceCommand::RetargetManualRule { .. }
            | ServiceCommand::UpsertManualRule { .. }
            | ServiceCommand::ToggleManualRule { .. }
            | ServiceCommand::RemoveManualRule { .. }
            | ServiceCommand::SetFallbackPolicy { .. }
            | ServiceCommand::UpsertRemoteRuleSource { .. }
            | ServiceCommand::RemoveRemoteRuleSource { .. }
            | ServiceCommand::RefreshRemoteRuleSources
            | ServiceCommand::UpsertLocalRuleGroup { .. }
            | ServiceCommand::RemoveLocalRuleGroup { .. }
            | ServiceCommand::SetProxyDns { .. }
            | ServiceCommand::ImportPortableConfig { .. }
            | ServiceCommand::UpsertSubscription { .. }
            | ServiceCommand::ToggleSubscription { .. }
            | ServiceCommand::RemoveSubscription { .. }
            | ServiceCommand::UpsertSingleNode { .. }
            | ServiceCommand::ToggleSingleNode { .. }
            | ServiceCommand::RemoveSingleNode { .. }
            | ServiceCommand::UpsertPolicyGroup { .. }
            | ServiceCommand::EditPolicyGroupMember { .. }
            | ServiceCommand::RemovePolicyGroup { .. }
            | ServiceCommand::SetTailscale { .. }
    )
}

fn reload_config_and_apply_kernel(
    service: &Arc<Mutex<ManisService>>,
    proxy: &Arc<Mutex<ProxyTransportState>>,
    store_dir: &Path,
    ui_refresh: &Arc<AtomicBool>,
    observed_sig: &Arc<Mutex<ConfigSignature>>,
    pending_sig: &Arc<Mutex<Option<(ConfigSignature, Instant)>>>,
) -> ControlResponse {
    let mut data = {
        let mut guard = service.lock().unwrap_or_else(PoisonError::into_inner);
        match guard.validate_and_reload_store() {
            Ok(data) => data,
            Err((code, message)) => {
                return ControlResponse::err(ResponseSource::LiveDaemon, code, message);
            }
        }
    };
    let controller = {
        let state = proxy.lock().unwrap_or_else(PoisonError::into_inner);
        state.controller.clone()
    };
    if let Some(runtime) = controller {
        if let Err(error) = runtime.apply_saved_sources(store_dir) {
            return ControlResponse::err(
                ResponseSource::LiveDaemon,
                "kernel_reload_failed",
                error.to_string(),
            );
        }
        let mut guard = service.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = guard.dispatch_command(ServiceCommand::SyncLiveRuntime {
            core_log_path: None,
        });
        data.applied_kernel = true;
    }
    *observed_sig.lock().unwrap_or_else(PoisonError::into_inner) = config_file_signature(store_dir);
    *pending_sig.lock().unwrap_or_else(PoisonError::into_inner) = None;
    ui_refresh.store(true, Ordering::Release);
    ControlResponse::ok(ResponseSource::LiveDaemon, &data)
}

fn maybe_reload_external_config(
    service: &Arc<Mutex<ManisService>>,
    proxy: &Arc<Mutex<ProxyTransportState>>,
    store_dir: &Path,
    ui_refresh: &Arc<AtomicBool>,
    observed_sig: &Arc<Mutex<ConfigSignature>>,
    pending_sig: &Arc<Mutex<Option<(ConfigSignature, Instant)>>>,
) {
    let current = config_file_signature(store_dir);
    let observed = *observed_sig.lock().unwrap_or_else(PoisonError::into_inner);
    if current == observed {
        *pending_sig.lock().unwrap_or_else(PoisonError::into_inner) = None;
        return;
    }
    let ready = {
        let mut pending = pending_sig.lock().unwrap_or_else(PoisonError::into_inner);
        match pending.as_ref() {
            Some((sig, seen_at)) if *sig == current => {
                seen_at.elapsed() >= EXTERNAL_CONFIG_DEBOUNCE
            }
            _ => {
                *pending = Some((current, Instant::now()));
                false
            }
        }
    };
    if !ready {
        return;
    }
    let resp = reload_config_and_apply_kernel(
        service,
        proxy,
        store_dir,
        ui_refresh,
        observed_sig,
        pending_sig,
    );
    if !resp.ok {
        // Record the signature so a malformed edit does not re-trigger every 2 seconds until
        // the user saves a newer version of config.jsonc.
        *observed_sig.lock().unwrap_or_else(PoisonError::into_inner) = current;
        *pending_sig.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Resolves the store directory using the same precedence as the headless `manis` CLI
/// (`MANIS_STORE_DIR` override -> active `control.sock` -> `config.jsonc` -> XDG config dir).
#[must_use]
pub fn resolve_store_dir() -> Option<PathBuf> {
    manis_service::control_api::default_store_dir()
}
