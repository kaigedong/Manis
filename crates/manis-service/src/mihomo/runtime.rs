use std::path::Path;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

#[cfg(target_os = "macos")]
use manis_core::KernelKind;
#[cfg(target_os = "macos")]
use manis_engine::{EngineManager, ReadinessPolicy, validate_managed_config};

use super::{
    ControllerRuntime, GeneratedProfileApply, LoadError, LoadedSnapshot, ManagedGeneratedProfile,
    ManagedRuntimeHealth, RuntimeConfig, RuntimeProfileSource, RuntimeSnapshot,
    fetch_runtime_config, load, managed_apply, validate_managed_runtime,
};
#[cfg(target_os = "macos")]
use super::{GENERATED_PROFILE_FILE, managed_engine_config, readiness_probe};
#[cfg(target_os = "linux")]
use super::{GENERATED_PROFILE_FILE, managed_engine_config_for_privilege};

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod platform;
mod proxy_policy;

const MANAGED_KERNEL_LOCK_POISONED: &str = "managed kernel state lock is poisoned";
const MIXED_PORT_READY_ATTEMPTS: usize = 40;
const MIXED_PORT_READY_DELAY: Duration = Duration::from_millis(25);

impl ControllerRuntime {
    #[must_use]
    pub fn is_fixture(&self) -> bool {
        match self {
            #[cfg(any(test, feature = "snapshot-fixtures"))]
            Self::Fixture { .. } => true,
            _ => false,
        }
    }

    #[must_use]
    pub fn managed_data_dir(&self) -> Option<&Path> {
        match self {
            Self::Managed {
                generated_profile: Some(spec),
                ..
            } => Some(spec.data_dir.as_path()),
            _ => None,
        }
    }

    fn controller_secret(&self) -> Option<&str> {
        match self {
            Self::Managed {
                generated_profile: Some(spec),
                ..
            } => spec.controller_secret.as_deref(),
            #[cfg(any(test, feature = "snapshot-fixtures"))]
            Self::Fixture { .. } => None,
            Self::Managed { .. } | Self::Invalid { .. } => None,
        }
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn stop_managed(&self) -> Result<(), LoadError> {
        if let Self::Managed { manager, .. } = self {
            manager
                .lock()
                .map_err(|_poisoned| LoadError::Runtime(MANAGED_KERNEL_LOCK_POISONED.to_owned()))?
                .stop()?;
        }
        Ok(())
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn managed_health(&self) -> Result<ManagedRuntimeHealth, LoadError> {
        match self {
            #[cfg(any(test, feature = "snapshot-fixtures"))]
            Self::Fixture { .. } => Ok(ManagedRuntimeHealth::NotManaged),
            Self::Invalid { message } => Err(LoadError::Runtime(message.clone())),
            Self::Managed { manager, .. } => manager
                .lock()
                .map_err(|_poisoned| LoadError::Runtime(MANAGED_KERNEL_LOCK_POISONED.to_owned()))?
                .running_endpoint()
                .map(|endpoint| {
                    if endpoint.is_some() {
                        ManagedRuntimeHealth::Running
                    } else {
                        ManagedRuntimeHealth::Stopped
                    }
                })
                .map_err(LoadError::from),
        }
    }

    #[must_use]
    pub fn profile_source(&self) -> RuntimeProfileSource {
        match self {
            #[cfg(any(test, feature = "snapshot-fixtures"))]
            Self::Fixture { .. } => RuntimeProfileSource::FixtureController,
            Self::Managed { profile_source, .. } => *profile_source,
            Self::Invalid { .. } => RuntimeProfileSource::Invalid,
        }
    }

    #[must_use]
    pub fn endpoint_label(&self) -> String {
        match self {
            #[cfg(any(test, feature = "snapshot-fixtures"))]
            Self::Fixture { endpoint } => endpoint.clone(),
            Self::Managed { .. } => "Manis managed".to_owned(),
            Self::Invalid { .. } => "not connected".to_owned(),
        }
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn connect(&self) -> Result<RuntimeSnapshot, LoadError> {
        match self {
            #[cfg(any(test, feature = "snapshot-fixtures"))]
            Self::Fixture { endpoint } => Ok(RuntimeSnapshot {
                endpoint: endpoint.clone(),
                controller_endpoint: endpoint.clone(),
                controller_secret: None,
                snapshot: load(endpoint, None)?,
            }),
            Self::Managed {
                manager,
                generated_profile,
                privileged,
                ..
            } => {
                #[cfg(not(any(target_os = "macos", target_os = "linux")))]
                let _ = privileged;
                let secret = generated_profile
                    .as_ref()
                    .and_then(|spec| spec.controller_secret.clone());
                let endpoint = {
                    let mut manager = manager.lock().map_err(|_poisoned| {
                        LoadError::Runtime(MANAGED_KERNEL_LOCK_POISONED.to_owned())
                    })?;
                    let running = manager.running_endpoint()?;
                    #[cfg(target_os = "linux")]
                    if running.is_none()
                        && let Some(spec) = generated_profile
                    {
                        let launch_cfg = managed_engine_config_for_privilege(
                            spec,
                            spec.data_dir.join(GENERATED_PROFILE_FILE),
                            privileged.load(Ordering::Acquire),
                        )?;
                        crate::linux_privileged::reclaim_stale_managed_mihomo(
                            &launch_cfg.launch_command(),
                        )
                        .map_err(LoadError::Runtime)?;
                    }
                    #[cfg(target_os = "macos")]
                    if running.is_none()
                        && !privileged.load(Ordering::Acquire)
                        && let Some(spec) = generated_profile
                        && spec.kernel == KernelKind::Mihomo
                    {
                        let config =
                            managed_engine_config(spec, spec.data_dir.join(GENERATED_PROFILE_FILE));
                        validate_managed_config(&config)?;
                        if let Some(spawner) = crate::macos_privileged::MacosPrivilegedProcessSpawner::recover_if_available()
                            .map_err(|error| {
                                LoadError::Runtime(format!(
                                    "macOS TUN helper could not be recovered: {error}"
                                ))
                            })?
                        {
                            crate::macos_privileged::MacosPrivilegedProcessSpawner::reclaim_stale_ordinary(
                                &config.launch_command(),
                            )
                                .map_err(|error| {
                                    LoadError::Runtime(format!(
                                        "stale unprivileged Mihomo process could not be reclaimed: {error}"
                                    ))
                                })?;
                            *manager = EngineManager::with_adapters(
                                config,
                                ReadinessPolicy::default(),
                                Box::new(spawner),
                                readiness_probe(spec),
                            );
                            privileged.store(true, Ordering::Release);
                        }
                    }
                    match running {
                        Some(endpoint) => endpoint,
                        None => manager.start()?,
                    }
                };
                let endpoint = endpoint.uri();
                let initial_snapshot = load(&endpoint, secret.as_deref())?;
                let snapshot = if let Some(spec) = generated_profile {
                    confirm_managed_proxy_port_ready(
                        spec,
                        manager,
                        &endpoint,
                        secret.as_deref(),
                        initial_snapshot,
                    )?
                } else {
                    initial_snapshot
                };
                Ok(RuntimeSnapshot {
                    endpoint: "Manis managed".to_owned(),
                    controller_endpoint: endpoint.clone(),
                    controller_secret: secret.clone(),
                    snapshot,
                })
            }
            Self::Invalid { message } => Err(LoadError::Runtime(message.clone())),
        }
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn apply_saved_sources(
        &self,
        store_dir: &Path,
    ) -> Result<GeneratedProfileApply, LoadError> {
        managed_apply::apply_saved_sources(self, store_dir)
    }
}

fn confirm_managed_proxy_port_ready(
    spec: &ManagedGeneratedProfile,
    manager: &std::sync::Mutex<manis_engine::EngineManager>,
    endpoint: &str,
    secret: Option<&str>,
    initial: LoadedSnapshot,
) -> Result<LoadedSnapshot, LoadError> {
    if validate_managed_runtime(spec, &initial.runtime).is_ok() {
        return Ok(initial);
    }
    let waited = wait_for_valid_managed_runtime(
        spec,
        &initial.runtime,
        MIXED_PORT_READY_ATTEMPTS,
        MIXED_PORT_READY_DELAY,
        || {
            let alive = manager
                .lock()
                .ok()
                .and_then(|mut guard| guard.running_endpoint().ok())
                .is_some_and(|running| running.is_some());
            if !alive {
                return None;
            }
            fetch_runtime_config(endpoint, secret).ok()
        },
    );
    match waited {
        Ok(()) => load(endpoint, secret),
        Err(error) => {
            let _ = manager
                .lock()
                .map_err(|_poisoned| LoadError::Runtime(MANAGED_KERNEL_LOCK_POISONED.to_owned()))?
                .stop();
            Err(error)
        }
    }
}

pub(super) fn wait_for_valid_managed_runtime(
    spec: &ManagedGeneratedProfile,
    initial: &RuntimeConfig,
    retries: usize,
    delay: Duration,
    mut poll_runtime: impl FnMut() -> Option<RuntimeConfig>,
) -> Result<(), LoadError> {
    let mut last_err = match validate_managed_runtime(spec, initial) {
        Ok(()) => return Ok(()),
        Err(error) => error,
    };
    for _ in 0..retries {
        if !delay.is_zero() {
            thread::sleep(delay);
        }
        let Some(runtime) = poll_runtime() else {
            break;
        };
        match validate_managed_runtime(spec, &runtime) {
            Ok(()) => return Ok(()),
            Err(error) => last_err = error,
        }
    }
    Err(last_err)
}
