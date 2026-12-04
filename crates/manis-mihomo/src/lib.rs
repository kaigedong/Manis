#![forbid(unsafe_code)]

mod catalog;
mod client;
mod config;
mod error;
mod http;
mod http_socket;
mod live;
mod log_parser;
mod models;

pub use catalog::to_policy_catalog;
pub use client::MihomoClient;
pub use config::ControllerConfig;
pub use error::MihomoError;
#[cfg(windows)]
pub use http::NamedPipeTransport;
#[cfg(unix)]
pub use http::UnixSocketTransport;
pub use http::{ControllerTransport, StdHttpTransport, validate_windows_pipe_name};
pub use live::LiveController;
pub use log_parser::{ParsedTrafficLog, parse_mihomo_traffic_log};
pub use manis_core::RoutingMode;
pub use models::{
    Connection, ConnectionMetadata, ConnectionsState, DelayHistory, DnsAnswer, DnsQueryResponse,
    GroupKind, MihomoLogEntry, MihomoMemoryUsage, MihomoPolicyGroup, MihomoSnapshot,
    ObservedRouteEvidence, PolicyGroup, Proxy, ProxyProvider, Rule, RuleExtra, RuntimeConfig,
    RuntimeTunConfig, VersionInfo,
};
