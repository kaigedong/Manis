mod catalog;
mod kernel;
mod managed_policy;
mod navigation;
mod traffic;
mod workspace;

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
    extract_root_domain, normalize_app_name,
};
pub use workspace::PolicyWorkspaceState;
