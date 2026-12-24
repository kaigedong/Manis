//! Typed, domain-scoped product copy.
//!
//! Keeping translations here makes UI code describe intent instead of embedding
//! two language variants at every render or state transition site.

pub mod activity;
pub mod app;
pub mod app_update;
pub mod backup;
pub mod common;
pub mod configuration;
pub mod core_update;
pub mod kernel;
pub mod logs;
pub mod nodes;
pub mod subscription_input;
pub mod system_proxy;
pub mod topology;
pub mod tray;
