//! Headless cross-platform Manis runtime, portable configuration store, and control service.

pub mod app_update;
pub mod auto_connect;
pub mod autostart;
pub mod brand;
pub mod config_backup;
pub mod config_jsonc;
pub mod control_api;
pub mod core_update;
pub mod diagnostics;
pub mod kernel;
#[cfg(target_os = "linux")]
pub mod linux_privileged;
pub mod local_state;
pub mod localization;
#[cfg(target_os = "macos")]
pub mod macos_privileged;
pub mod manual_rule;
pub mod memory;
pub mod mihomo;
pub mod node_sources;
pub mod private_io;
pub mod rule_source;
pub mod service;
pub mod single_instance;
pub mod subscription;
pub mod system_proxy;
pub mod telemetry;
pub mod topology;
pub mod update_common;

/// Returns the version embedded by the packaging workflow.
#[must_use]
pub fn version() -> &'static str {
    app_update::current_version()
}
