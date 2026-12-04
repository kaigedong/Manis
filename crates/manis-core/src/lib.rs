mod catalog;
mod kernel;
mod managed_policy;
mod navigation;
mod traffic;
mod workspace;

/// Internal selector that keeps the node-page global exit independent from rule policy groups.
pub const MANIS_GLOBAL_GROUP_NAME: &str = "__MANIS_GLOBAL__";
/// Internal selector used only by the loopback exit-IP lookup listener.
pub const MANIS_EXIT_IP_PROBE_GROUP_NAME: &str = "__MANIS_EXIT_IP_PROBE__";

pub use catalog::{
    EmptyPolicyCatalog, PolicyCandidateKind, PolicyCatalog, PolicyGroup, PolicyGroupId,
    PolicyGroupKind, PolicyNode, PolicyRule, ProxyId, RoutingRule,
};
pub use kernel::{KernelCapabilities, KernelCapability, KernelKind};
pub use managed_policy::{
    ManagedPolicyError, ManagedPolicyGroup, ManagedPolicyIcon, ManagedPolicyStrategy, NodeIdentity,
    PolicyCandidateMatcher,
};
pub use navigation::{
    CompactNavigation, NodeWorkspaceState, PrimaryWorkspace, ProxyMode, RoutingMode,
    WindowSizeClass,
};
pub use traffic::{
    ConnectionSample, DAILY_ARCHIVE_RETENTION_DAYS, DailyTrafficSummary, HOURLY_RETENTION_DAYS,
    HourlyTrafficBucket, MAX_DOMAINS_PER_HOUR, OTHER_DOMAIN_KEY, RATE_RING_CAPACITY, RouteCategory,
    TrafficCounters, TrafficDimension, TrafficLedger, TrafficQuery, TrafficRankingRow,
    TrafficRateSample, TrafficReport, TrafficSeriesPoint, TrafficTimeRange, UNKNOWN_APP_KEY,
    billing_cycle_start_day, civil_from_days, days_from_civil, days_in_month, extract_root_domain,
    is_fake_ip, normalize_app_name,
};
pub use workspace::PolicyWorkspaceState;
