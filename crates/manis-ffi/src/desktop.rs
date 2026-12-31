//! Safe desktop runtime backing [`crate::ManisDesktopHandle`] for native macOS (`SwiftUI`) and
//! other non-Rust desktop frontends.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use manis_core::ProxyMode;
use manis_service::control_api::{
    ControlRequest, ControlResponse, ControlServerHandle, ResponseSource, start_server,
};
use manis_service::core_update::{CoreUpdateCheck, check_for_core_update};
use manis_service::localization::Language;
use manis_service::mihomo::{self, ControllerRuntime, ManagedRuntimeHealth, ProxyDelayTarget};
use manis_service::service::{ManisService, ServiceCommand, config_file_signature};
use manis_service::single_instance::{self, SingleInstanceGuard};
use manis_service::system_proxy::{ProxyPorts, SystemProxySession, TunDnsSession};
use serde_json::Value;

const MANIS_GLOBAL_GROUP_NAME: &str = "__MANIS_GLOBAL__";
const DEFAULT_MIXED_PORT: u16 = 17_890;

struct DesktopProxyState {
    controller: Option<ControllerRuntime>,
    endpoint_info: Option<(String, Option<String>)>,
    mixed_port: u16,
    system_proxy: SystemProxySession,
    tun_dns: TunDnsSession,
    proxy_mode: ProxyMode,
}

impl DesktopProxyState {
    fn new() -> Self {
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

/// Thread-safe desktop runtime owning [`ManisService`], single-instance guard, Control API server,
/// and managed Mihomo / system proxy / TUN DNS lifecycle.
pub(crate) struct DesktopRuntime {
    service: Arc<Mutex<ManisService>>,
    store_dir: PathBuf,
    proxy: Arc<Mutex<DesktopProxyState>>,
    observed_config_sig: Arc<Mutex<ConfigSignature>>,
    pending_config_sig: Arc<Mutex<Option<(ConfigSignature, Instant)>>>,
    activation_pending: Arc<AtomicBool>,
    _single_instance: Option<SingleInstanceGuard>,
    _control_server: Option<ControlServerHandle>,
}

impl DesktopRuntime {
    pub(crate) fn open(store_dir_override: Option<PathBuf>) -> Result<Self, String> {
        let isolated =
            store_dir_override.is_some() || std::env::var_os("MANIS_STORE_DIR").is_some();
        let activation_pending = Arc::new(AtomicBool::new(false));

        let single_instance_guard = if isolated {
            None
        } else {
            let claimed = single_instance::claim();
            if !claimed.is_primary() {
                return Err("secondary_instance".to_owned());
            }
            let flag = Arc::clone(&activation_pending);
            claimed.spawn_watcher(move || {
                flag.store(true, Ordering::Release);
            })
        };

        let store_dir = if let Some(dir) = store_dir_override {
            dir
        } else {
            manis_service::control_api::default_store_dir()
                .ok_or_else(|| "unable to resolve default Manis config directory".to_owned())?
        };

        let service = Arc::new(Mutex::new(
            ManisService::open(store_dir.clone()).map_err(|error| error.to_string())?,
        ));
        let proxy = Arc::new(Mutex::new(DesktopProxyState::new()));
        let observed_config_sig = Arc::new(Mutex::new(config_file_signature(&store_dir)));
        let pending_config_sig = Arc::new(Mutex::new(None));

        let service_for_api = Arc::clone(&service);
        let proxy_for_api = Arc::clone(&proxy);
        let store_for_api = store_dir.clone();
        let observed_for_api = Arc::clone(&observed_config_sig);
        let pending_for_api = Arc::clone(&pending_config_sig);
        let control_server = start_server(&store_dir, move |request| match request {
            ControlRequest::Reload => reload_desktop_config_and_kernel(
                &service_for_api,
                &proxy_for_api,
                &store_for_api,
                &observed_for_api,
                &pending_for_api,
            ),
            other => {
                let mutates = matches!(
                    other,
                    ControlRequest::SelectPolicy(_) | ControlRequest::SetRoutingMode(_)
                );
                let resp = {
                    let mut guard = service_for_api
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    guard.handle_control_request(other)
                };
                if resp.ok && mutates {
                    *observed_for_api
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner) =
                        config_file_signature(&store_for_api);
                    *pending_for_api
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner) = None;
                }
                resp
            }
        });

        Ok(Self {
            service,
            store_dir,
            proxy,
            observed_config_sig,
            pending_config_sig,
            activation_pending,
            _single_instance: single_instance_guard,
            _control_server: control_server,
        })
    }

    pub(crate) fn dispatch_json(&self, command_json: &str) -> String {
        if let Ok(value) = serde_json::from_str::<Value>(command_json)
            && let Some(cmd_name) = value.get("command").and_then(Value::as_str)
        {
            match cmd_name {
                "desktop_test_group_latency" => {
                    return self.handle_desktop_test_group_latency(value.get("params"));
                }
                "desktop_test_source_latency" => {
                    return self.handle_desktop_test_source_latency(value.get("params"));
                }
                "desktop_reset_tailscale_state" => {
                    return self.handle_desktop_reset_tailscale_state();
                }
                "desktop_check_core_update" => {
                    return self.handle_desktop_check_core_update();
                }
                _ => {}
            }
        }

        let parsed_command = serde_json::from_str::<ServiceCommand>(command_json).ok();
        if matches!(parsed_command, Some(ServiceCommand::SyncLiveRuntime { .. })) {
            maybe_reload_desktop_external_config(
                &self.service,
                &self.proxy,
                &self.store_dir,
                &self.observed_config_sig,
                &self.pending_config_sig,
            );
        }
        let should_reload = parsed_command.as_ref().is_some_and(command_mutates_profile);
        let should_probe_exits = parsed_command.as_ref().is_some_and(|cmd| {
            matches!(
                cmd,
                ServiceCommand::SelectGlobalNode { .. }
                    | ServiceCommand::Control(ControlRequest::SelectPolicy(_))
            )
        });

        let response = if let Some(command) = parsed_command {
            if matches!(command, ServiceCommand::Control(ControlRequest::Reload)) {
                return serialize_response(&reload_desktop_config_and_kernel(
                    &self.service,
                    &self.proxy,
                    &self.store_dir,
                    &self.observed_config_sig,
                    &self.pending_config_sig,
                ));
            }
            let mut guard = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            guard.dispatch_command(command)
        } else {
            let mut guard = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            return guard.dispatch_json(command_json);
        };

        if response.ok && should_reload {
            *self
                .observed_config_sig
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = config_file_signature(&self.store_dir);
            *self
                .pending_config_sig
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = None;
            if let Err(error) = self.reload_live_controller_if_connected() {
                let reload_err =
                    ControlResponse::err(ResponseSource::LiveDaemon, "kernel_reload_failed", error);
                return serialize_response(&reload_err);
            }
        }
        if response.ok && should_probe_exits {
            self.spawn_active_desktop_exits_ip_probe();
        }
        serialize_response(&response)
    }

    fn reload_live_controller_if_connected(&self) -> Result<(), String> {
        let controller = {
            let proxy = self.proxy.lock().unwrap_or_else(PoisonError::into_inner);
            if proxy.proxy_mode == ProxyMode::Off {
                None
            } else {
                proxy.controller.clone()
            }
        };
        if let Some(runtime) = controller {
            runtime
                .apply_saved_sources(&self.store_dir)
                .map_err(|error| error.to_string())?;
            let mut guard = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = guard.dispatch_command(ServiceCommand::SyncLiveRuntime {
                core_log_path: None,
            });
        }
        Ok(())
    }

    fn spawn_active_desktop_exits_ip_probe(&self) {
        let controller = {
            let proxy = self.proxy.lock().unwrap_or_else(PoisonError::into_inner);
            if proxy.proxy_mode == ProxyMode::Off {
                None
            } else {
                proxy.controller.clone()
            }
        };
        let Some(runtime) = controller else {
            return;
        };
        let snap = {
            let svc = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            svc.snapshot()
        };
        let mut active_names = BTreeSet::new();
        if let Some(global) = snap.policies.global_target.as_deref() {
            active_names.insert(global.to_owned());
        }
        for group in &snap.policies.groups {
            if let Some(target) = group.current.as_deref().or(group.saved_target.as_deref()) {
                active_names.insert(target.to_owned());
            }
        }
        let mut seen = BTreeSet::new();
        let mut targets = Vec::new();
        for src in &snap.node_sources {
            for node in &src.nodes {
                if !active_names.contains(&node.name)
                    || node.exit_ip.is_some()
                    || !seen.insert(node.name.clone())
                {
                    continue;
                }
                targets.push(match node.runtime_provider_name.as_ref() {
                    Some(provider) if !provider.trim().is_empty() => {
                        ProxyDelayTarget::provider(provider.clone(), node.name.clone())
                    }
                    _ => ProxyDelayTarget::direct(node.name.clone()),
                });
            }
        }
        spawn_desktop_exit_ip_probe(Arc::clone(&self.service), runtime, targets);
    }

    fn handle_desktop_test_group_latency(&self, params: Option<&Value>) -> String {
        let controller = {
            let proxy = self.proxy.lock().unwrap_or_else(PoisonError::into_inner);
            proxy.controller.clone()
        };
        let Some(runtime) = controller else {
            return serialize_response(&ControlResponse::err(
                ResponseSource::LiveDaemon,
                "controller_disconnected",
                "Connect System Proxy or TUN first to run live latency tests",
            ));
        };
        let Some(group_name) = params
            .and_then(|p| p.get("group_name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            return serialize_response(&ControlResponse::err(
                ResponseSource::LiveDaemon,
                "invalid_params",
                "group_name is required",
            ));
        };
        let (provider_by_node, group_names) = {
            let svc = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            let snap = svc.snapshot();
            let mut providers = BTreeMap::new();
            for src in &snap.node_sources {
                for node in &src.nodes {
                    if let Some(provider) = node.runtime_provider_name.as_ref()
                        && !provider.trim().is_empty()
                    {
                        providers
                            .entry(node.name.clone())
                            .or_insert_with(|| provider.clone());
                    }
                }
            }
            let groups: BTreeSet<String> = snap
                .policies
                .groups
                .iter()
                .map(|g| g.name.clone())
                .collect();
            (providers, groups)
        };
        let targets: Vec<ProxyDelayTarget> = params
            .and_then(|p| p.get("candidates"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|name| {
                !matches!(*name, "DIRECT" | "REJECT" | MANIS_GLOBAL_GROUP_NAME)
                    && !group_names.contains(*name)
            })
            .map(|name| match provider_by_node.get(name) {
                Some(provider) => ProxyDelayTarget::provider(provider.clone(), name.to_owned()),
                None => ProxyDelayTarget::direct(name.to_owned()),
            })
            .collect();
        let tested_names: Vec<String> = targets.iter().map(|t| t.name().to_owned()).collect();
        match runtime.test_policy_group_delay(group_name, &targets) {
            Ok(snap) => {
                let tested = snap.delays.len();
                let alive_targets: Vec<ProxyDelayTarget> = targets
                    .into_iter()
                    .filter(|t| snap.delays.contains_key(t.name()))
                    .collect();
                record_desktop_benchmark(&self.service, &tested_names, &snap.delays);
                spawn_desktop_exit_ip_probe(Arc::clone(&self.service), runtime, alive_targets);
                serialize_response(&ControlResponse::ok(
                    ResponseSource::LiveDaemon,
                    &serde_json::json!({ "tested": tested }),
                ))
            }
            Err(error) => serialize_response(&ControlResponse::err(
                ResponseSource::LiveDaemon,
                "benchmark_failed",
                error.to_string(),
            )),
        }
    }

    fn handle_desktop_test_source_latency(&self, params: Option<&Value>) -> String {
        let controller = {
            let proxy = self.proxy.lock().unwrap_or_else(PoisonError::into_inner);
            proxy.controller.clone()
        };
        let Some(runtime) = controller else {
            return serialize_response(&ControlResponse::err(
                ResponseSource::LiveDaemon,
                "controller_disconnected",
                "Connect System Proxy or TUN first to run live latency tests",
            ));
        };
        let targets: Vec<ProxyDelayTarget> = params
            .and_then(|p| p.get("targets"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let name = item.get("name")?.as_str()?.trim();
                if name.is_empty() || matches!(name, "DIRECT" | "REJECT") {
                    return None;
                }
                let provider = item
                    .get("provider")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|p| !p.is_empty());
                Some(match provider {
                    Some(p) => ProxyDelayTarget::provider(p.to_owned(), name.to_owned()),
                    None => ProxyDelayTarget::direct(name.to_owned()),
                })
            })
            .collect();
        let tested_names: Vec<String> = targets.iter().map(|t| t.name().to_owned()).collect();
        match runtime.test_proxy_delay_targets_with_progress(&targets, |_name, _delay| {}) {
            Ok(delays) => {
                let tested = delays.len();
                let alive_targets: Vec<ProxyDelayTarget> = targets
                    .into_iter()
                    .filter(|t| delays.contains_key(t.name()))
                    .collect();
                record_desktop_benchmark(&self.service, &tested_names, &delays);
                spawn_desktop_exit_ip_probe(Arc::clone(&self.service), runtime, alive_targets);
                serialize_response(&ControlResponse::ok(
                    ResponseSource::LiveDaemon,
                    &serde_json::json!({ "tested": tested }),
                ))
            }
            Err(error) => serialize_response(&ControlResponse::err(
                ResponseSource::LiveDaemon,
                "benchmark_failed",
                error.to_string(),
            )),
        }
    }

    fn handle_desktop_reset_tailscale_state(&self) -> String {
        let runtime = {
            let proxy = self.proxy.lock().unwrap_or_else(PoisonError::into_inner);
            proxy.controller.clone()
        }
        .unwrap_or_else(|| mihomo::configured_runtime(Some(&self.store_dir)));
        match mihomo::reset_tailscale_device_state(&runtime) {
            Ok(()) => serialize_response(&ControlResponse::ok(
                ResponseSource::LiveDaemon,
                &serde_json::json!({ "reset": true }),
            )),
            Err(error) => serialize_response(&ControlResponse::err(
                ResponseSource::LiveDaemon,
                "tailscale_reset_failed",
                error,
            )),
        }
    }

    fn handle_desktop_check_core_update(&self) -> String {
        let (zh, current_version) = {
            let svc = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            let snap = svc.snapshot();
            let zh = snap.language.to_ascii_lowercase().starts_with("zh");
            (zh, snap.status.core_version)
        };
        match check_for_core_update(current_version.as_deref()) {
            Ok(CoreUpdateCheck::Current { version }) => {
                let message = if zh {
                    format!("Mihomo 内核已是最新（{version}）")
                } else {
                    format!("Mihomo core is up to date ({version})")
                };
                serialize_response(&ControlResponse::ok(
                    ResponseSource::LiveDaemon,
                    &serde_json::json!({
                        "up_to_date": true,
                        "version": version,
                        "message": message,
                    }),
                ))
            }
            Ok(CoreUpdateCheck::Available(asset)) => {
                let message = if zh {
                    format!("发现新版本内核：{}（{}）", asset.version, asset.name)
                } else {
                    format!(
                        "New Mihomo core available: {} ({})",
                        asset.version, asset.name
                    )
                };
                serialize_response(&ControlResponse::ok(
                    ResponseSource::LiveDaemon,
                    &serde_json::json!({
                        "up_to_date": false,
                        "version": asset.version,
                        "message": message,
                    }),
                ))
            }
            Err(error) => serialize_response(&ControlResponse::err(
                ResponseSource::LiveDaemon,
                "core_update_check_failed",
                error.to_string(),
            )),
        }
    }

    pub(crate) fn take_activation(&self) -> bool {
        self.activation_pending.swap(false, Ordering::AcqRel)
    }

    pub(crate) fn set_proxy_mode(&self, mode: &str) -> Result<(String, String), String> {
        let target = match mode.trim().to_ascii_lowercase().as_str() {
            "off" => ProxyMode::Off,
            "system" => ProxyMode::System,
            "tun" => ProxyMode::Tun,
            other => {
                return Err(format!(
                    "unsupported proxy mode '{other}': expected 'off', 'system', or 'tun'"
                ));
            }
        };

        let (zh, lang) = self.current_language();
        let mut proxy = self.proxy.lock().unwrap_or_else(PoisonError::into_inner);
        let previous = proxy.proxy_mode;

        if target == previous {
            let msg = if zh {
                "代理模式无变化"
            } else {
                "Proxy mode unchanged"
            };
            return Ok((wire_proxy_mode(target).to_owned(), msg.to_owned()));
        }

        let attached =
            transition_desktop_proxy(&mut proxy, &self.store_dir, previous, target, lang)?;
        proxy.proxy_mode = target;
        drop(proxy);

        let wire = wire_proxy_mode(target);
        if let Some((endpoint, secret)) = attached {
            let mut svc = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = svc.dispatch_command(ServiceCommand::AttachLiveController {
                endpoint,
                secret,
                proxy_mode: Some(wire.to_owned()),
            });
        }
        if target != ProxyMode::Off {
            self.spawn_active_desktop_exits_ip_probe();
        }

        let msg = match (target, zh) {
            (ProxyMode::System, true) => "已开启系统代理",
            (ProxyMode::System, false) => "System proxy enabled",
            (ProxyMode::Tun, true) => "已开启 TUN 全局接管",
            (ProxyMode::Tun, false) => "TUN mode enabled",
            (ProxyMode::Off, true) => "已断开代理并恢复网络",
            (ProxyMode::Off, false) => "Proxy disconnected",
        };
        Ok((wire.to_owned(), msg.to_owned()))
    }

    pub(crate) fn shutdown(&self) {
        let (_, lang) = self.current_language();
        let mut proxy = self.proxy.lock().unwrap_or_else(PoisonError::into_inner);
        self.teardown_locked(&mut proxy, lang);
    }

    fn current_language(&self) -> (bool, Language) {
        let lang_code = {
            let svc = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            svc.snapshot().language
        };
        let zh = lang_code.to_ascii_lowercase().starts_with("zh");
        let lang = if zh {
            Language::SimplifiedChinese
        } else {
            Language::English
        };
        (zh, lang)
    }

    fn teardown_locked(&self, proxy: &mut DesktopProxyState, lang: Language) {
        let was_tun = proxy.proxy_mode == ProxyMode::Tun;
        let _ = proxy.system_proxy.shutdown_with_language(lang);
        let _ = proxy.tun_dns.shutdown_with_language(lang);
        if let Some(controller) = proxy.controller.take() {
            if was_tun {
                let _ = controller.set_tun_enabled(false);
            }
            let _ = controller.stop_managed();
        }
        proxy.endpoint_info = None;
        {
            let mut svc = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = svc.dispatch_command(ServiceCommand::DetachLiveController);
        }
        proxy.proxy_mode = ProxyMode::Off;
    }
}

fn reload_desktop_config_and_kernel(
    service: &Arc<Mutex<ManisService>>,
    proxy: &Arc<Mutex<DesktopProxyState>>,
    store_dir: &std::path::Path,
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
        if state.proxy_mode == ProxyMode::Off {
            None
        } else {
            state.controller.clone()
        }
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
    ControlResponse::ok(ResponseSource::LiveDaemon, &data)
}

fn maybe_reload_desktop_external_config(
    service: &Arc<Mutex<ManisService>>,
    proxy: &Arc<Mutex<DesktopProxyState>>,
    store_dir: &std::path::Path,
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
    let resp =
        reload_desktop_config_and_kernel(service, proxy, store_dir, observed_sig, pending_sig);
    if !resp.ok {
        *observed_sig.lock().unwrap_or_else(PoisonError::into_inner) = current;
        *pending_sig.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

fn ensure_desktop_controller(
    proxy: &mut DesktopProxyState,
    store_dir: &std::path::Path,
) -> Result<(String, Option<String>, u16), String> {
    if let Some(existing) = proxy.controller.as_ref()
        && existing.managed_health().ok() == Some(ManagedRuntimeHealth::Running)
        && let Some((endpoint, secret)) = proxy.endpoint_info.as_ref()
    {
        return Ok((endpoint.clone(), secret.clone(), proxy.mixed_port));
    }

    if let Some(stale) = proxy.controller.take() {
        let _ = stale.stop_managed();
    }
    proxy.endpoint_info = None;

    let runtime = mihomo::configured_runtime(Some(store_dir));
    let connected = runtime.connect().map_err(|error| error.to_string())?;
    let mixed_port = connected
        .snapshot
        .runtime
        .mixed_port
        .unwrap_or(DEFAULT_MIXED_PORT);
    let endpoint = connected.controller_endpoint;
    let secret = connected.controller_secret;
    proxy.controller = Some(runtime);
    proxy.endpoint_info = Some((endpoint.clone(), secret.clone()));
    proxy.mixed_port = mixed_port;
    Ok((endpoint, secret, mixed_port))
}

fn enable_desktop_tun(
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

fn disable_desktop_tun(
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

fn transition_desktop_proxy(
    proxy: &mut DesktopProxyState,
    store_dir: &std::path::Path,
    previous: ProxyMode,
    target: ProxyMode,
    lang: Language,
) -> Result<Option<(String, Option<String>)>, String> {
    match (previous, target) {
        (ProxyMode::System, ProxyMode::Off) => {
            proxy
                .system_proxy
                .disable_with_language(lang)
                .map_err(|error| error.to_string())?;
            Ok(proxy.endpoint_info.clone())
        }
        (ProxyMode::Tun, ProxyMode::Off) => {
            if let Some(controller) = proxy.controller.clone() {
                disable_desktop_tun(&controller, &mut proxy.tun_dns, lang)?;
            } else {
                let _ = proxy.tun_dns.disable_with_language(lang);
            }
            Ok(proxy.endpoint_info.clone())
        }
        (ProxyMode::Off, ProxyMode::System) => {
            let (endpoint, secret, mixed_port) = ensure_desktop_controller(proxy, store_dir)?;
            let ports = ProxyPorts {
                http: Some(mixed_port),
                socks: Some(mixed_port),
            };
            proxy
                .system_proxy
                .enable_with_language(ports, lang)
                .map_err(|error| error.to_string())?;
            Ok(Some((endpoint, secret)))
        }
        (ProxyMode::Off, ProxyMode::Tun) => {
            let (endpoint, secret, _) = ensure_desktop_controller(proxy, store_dir)?;
            let controller = proxy
                .controller
                .clone()
                .ok_or_else(|| "managed kernel unavailable".to_owned())?;
            enable_desktop_tun(&controller, &mut proxy.tun_dns, lang)?;
            Ok(Some((endpoint, secret)))
        }
        (ProxyMode::System, ProxyMode::Tun) => {
            let (endpoint, secret, mixed_port) = ensure_desktop_controller(proxy, store_dir)?;
            let controller = proxy
                .controller
                .clone()
                .ok_or_else(|| "managed kernel unavailable".to_owned())?;
            proxy
                .system_proxy
                .disable_with_language(lang)
                .map_err(|error| error.to_string())?;
            if let Err(error) = enable_desktop_tun(&controller, &mut proxy.tun_dns, lang) {
                let ports = ProxyPorts {
                    http: Some(mixed_port),
                    socks: Some(mixed_port),
                };
                let _ = proxy.system_proxy.enable_with_language(ports, lang);
                return Err(error);
            }
            Ok(Some((endpoint, secret)))
        }
        (ProxyMode::Tun, ProxyMode::System) => {
            let (endpoint, secret, mixed_port) = ensure_desktop_controller(proxy, store_dir)?;
            let controller = proxy
                .controller
                .clone()
                .ok_or_else(|| "managed kernel unavailable".to_owned())?;
            disable_desktop_tun(&controller, &mut proxy.tun_dns, lang)?;
            let ports = ProxyPorts {
                http: Some(mixed_port),
                socks: Some(mixed_port),
            };
            if let Err(error) = proxy.system_proxy.enable_with_language(ports, lang) {
                let _ = enable_desktop_tun(&controller, &mut proxy.tun_dns, lang);
                return Err(error.to_string());
            }
            Ok(Some((endpoint, secret)))
        }
        (ProxyMode::Off, ProxyMode::Off)
        | (ProxyMode::System, ProxyMode::System)
        | (ProxyMode::Tun, ProxyMode::Tun) => Ok(proxy.endpoint_info.clone()),
    }
}

impl Drop for DesktopRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn record_desktop_benchmark(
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

fn spawn_desktop_exit_ip_probe(
    service: Arc<Mutex<ManisService>>,
    controller: ControllerRuntime,
    targets: Vec<ProxyDelayTarget>,
) {
    if targets.is_empty() {
        return;
    }
    let _ = thread::Builder::new()
        .name("manis-ffi-exit-ip".to_owned())
        .spawn(move || {
            controller.probe_exit_ip_targets(&targets, |name, ip| {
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

const fn wire_proxy_mode(mode: ProxyMode) -> &'static str {
    match mode {
        ProxyMode::Off => "off",
        ProxyMode::System => "system",
        ProxyMode::Tun => "tun",
    }
}

const fn command_mutates_profile(command: &ServiceCommand) -> bool {
    matches!(
        command,
        ServiceCommand::ImportPortableConfig { .. }
            | ServiceCommand::ToggleRuleBlock { .. }
            | ServiceCommand::ReorderRulePipeline { .. }
            | ServiceCommand::ReorderPolicyGroups { .. }
            | ServiceCommand::UpsertManualRule { .. }
            | ServiceCommand::RemoveManualRule { .. }
            | ServiceCommand::ToggleManualRule { .. }
            | ServiceCommand::RetargetManualRule { .. }
            | ServiceCommand::SetTailscale { .. }
            | ServiceCommand::SetProxyDns { .. }
            | ServiceCommand::UpsertSubscription { .. }
            | ServiceCommand::RemoveSubscription { .. }
            | ServiceCommand::ToggleSubscription { .. }
            | ServiceCommand::RefreshSubscription { .. }
            | ServiceCommand::UpsertSingleNode { .. }
            | ServiceCommand::RemoveSingleNode { .. }
            | ServiceCommand::ToggleSingleNode { .. }
            | ServiceCommand::UpsertPolicyGroup { .. }
            | ServiceCommand::RemovePolicyGroup { .. }
            | ServiceCommand::EditPolicyGroupMember { .. }
            | ServiceCommand::SelectGlobalNode { .. }
            | ServiceCommand::UpsertRemoteRuleSource { .. }
            | ServiceCommand::RemoveRemoteRuleSource { .. }
            | ServiceCommand::RefreshRemoteRuleSources
            | ServiceCommand::UpsertLocalRuleGroup { .. }
            | ServiceCommand::RemoveLocalRuleGroup { .. }
            | ServiceCommand::RetargetRuleBlock { .. }
            | ServiceCommand::SetFallbackPolicy { .. }
    )
}

fn serialize_response(response: &ControlResponse) -> String {
    serde_json::to_string(response).unwrap_or_else(|error| {
        serde_json::json!({
            "protocol_version": 1,
            "ok": false,
            "source": "live_daemon",
            "error": {
                "code": "serialization_failed",
                "message": error.to_string(),
            }
        })
        .to_string()
    })
}
