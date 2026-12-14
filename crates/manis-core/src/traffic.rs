//! Kernel-neutral traffic accounting, time-bucketed aggregation, and cross-dimensional querying.
//!
//! Mihomo exposes exact monotonic global byte counters (`downloadTotal` / `uploadTotal`) alongside
//! point-in-time snapshots of currently active connections. This module diffs active connection
//! watermarks across snapshots, reconciles any short-lived / tail-byte residual against the exact
//! global counters, and maintains a compact 2D `(node, app)` table per hour so callers can rank
//! and cross-filter by node, application, rule, domain, and time without an external database.

use std::collections::BTreeMap;

mod ledger;
mod normalize;
mod query;
#[cfg(test)]
mod tests;

pub use ledger::TrafficLedger;
pub use normalize::{
    billing_cycle_start_day, civil_from_days, days_from_civil, days_in_month, extract_root_domain,
    is_fake_ip, normalize_app_name,
};
use query::share_bps;

/// Maximum number of 1-second live rate samples kept in memory (5 minutes).
pub const RATE_RING_CAPACITY: usize = 300;
/// Maximum number of distinct domains persisted per hour bucket before folding into `"_other"`.
pub const MAX_DOMAINS_PER_HOUR: usize = 150;
/// Soft upper bound before triggering a Top-K domain prune during live ingestion.
const DOMAIN_PRUNE_THRESHOLD: usize = 240;
/// Number of days to retain hourly granularity before rolling up into daily summaries.
pub const HOURLY_RETENTION_DAYS: u64 = 30;
/// Number of days to retain rolled-up daily archive summaries.
pub const DAILY_ARCHIVE_RETENTION_DAYS: u64 = 365;
/// Synthetic bucket key for overflow domains beyond [`MAX_DOMAINS_PER_HOUR`].
pub const OTHER_DOMAIN_KEY: &str = "_other";
/// Display key for connections whose process cannot be determined on localhost.
pub const UNKNOWN_APP_KEY: &str = "System";

const SECS_PER_HOUR: u64 = 3_600;
const SECS_PER_DAY: u64 = 86_400;

/// Upload/download byte totals and observed connection count for a single aggregation key.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TrafficCounters {
    #[cfg_attr(feature = "serde", serde(rename = "up"))]
    pub upload: u64,
    #[cfg_attr(feature = "serde", serde(rename = "down"))]
    pub download: u64,
    #[cfg_attr(feature = "serde", serde(rename = "conns", default))]
    pub connections: u64,
}

impl TrafficCounters {
    /// Returns combined upload + download bytes with saturating arithmetic.
    #[must_use]
    pub const fn total(self) -> u64 {
        self.upload.saturating_add(self.download)
    }

    /// Returns whether no bytes or connections have been recorded.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.upload == 0 && self.download == 0 && self.connections == 0
    }

    /// Accumulates another counter delta into `self`.
    pub fn add_assign(&mut self, other: Self) {
        self.upload = self.upload.saturating_add(other.upload);
        self.download = self.download.saturating_add(other.download);
        self.connections = self.connections.saturating_add(other.connections);
    }
}

/// High-level routing outcome for one connection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RouteCategory {
    Proxy,
    Direct,
    Reject,
}

/// Ranking dimension in the traffic breakdown view.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TrafficDimension {
    #[default]
    Node,
    App,
    Rule,
    Domain,
}

/// Preset time window for traffic queries.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TrafficTimeRange {
    Today,
    #[default]
    Last24Hours,
    Last7Days,
    Last30Days,
    /// Monthly billing cycle starting on `reset_day` (`1..=31`, clamped to shorter months).
    BillingCycle {
        reset_day: u8,
    },
    All,
}

/// One active connection extracted from a kernel snapshot for delta accounting.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConnectionSample {
    pub id: String,
    pub upload: u64,
    pub download: u64,
    pub exit_node: String,
    pub route_category: RouteCategory,
    pub app_name: String,
    pub rule: String,
    pub domain: Option<String>,
}

/// One instantaneous transfer-rate sample stored in the live ring buffer.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TrafficRateSample {
    pub timestamp_secs: u64,
    pub upload_bps: u64,
    pub download_bps: u64,
}

#[cfg(feature = "serde")]
mod serde_node_app {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::TrafficCounters;

    #[derive(Serialize, Deserialize)]
    struct NodeAppEntry<'a> {
        node: &'a str,
        app: &'a str,
        up: u64,
        down: u64,
        #[serde(default)]
        conns: u64,
    }

    #[derive(Deserialize)]
    struct OwnedNodeAppEntry {
        node: String,
        app: String,
        up: u64,
        down: u64,
        #[serde(default)]
        conns: u64,
    }

    pub(super) fn serialize<S>(
        map: &BTreeMap<(String, String), TrafficCounters>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let entries: Vec<NodeAppEntry<'_>> = map
            .iter()
            .map(|((node, app), counters)| NodeAppEntry {
                node,
                app,
                up: counters.upload,
                down: counters.download,
                conns: counters.connections,
            })
            .collect();
        entries.serialize(serializer)
    }

    pub(super) fn deserialize<'de, D>(
        deserializer: D,
    ) -> Result<BTreeMap<(String, String), TrafficCounters>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let entries = Vec::<OwnedNodeAppEntry>::deserialize(deserializer)?;
        Ok(entries
            .into_iter()
            .map(|entry| {
                (
                    (entry.node, entry.app),
                    TrafficCounters {
                        upload: entry.up,
                        download: entry.down,
                        connections: entry.conns,
                    },
                )
            })
            .collect())
    }
}

/// Aggregated traffic metrics for a single UTC hour (`timestamp_secs / 3600`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct HourlyTrafficBucket {
    #[cfg_attr(feature = "serde", serde(rename = "hour"))]
    pub hour_epoch: u64,
    #[cfg_attr(feature = "serde", serde(rename = "total_up"))]
    pub total_upload: u64,
    #[cfg_attr(feature = "serde", serde(rename = "total_down"))]
    pub total_download: u64,
    #[cfg_attr(feature = "serde", serde(rename = "proxy_up"))]
    pub proxy_upload: u64,
    #[cfg_attr(feature = "serde", serde(rename = "proxy_down"))]
    pub proxy_download: u64,
    #[cfg_attr(feature = "serde", serde(rename = "direct_up"))]
    pub direct_upload: u64,
    #[cfg_attr(feature = "serde", serde(rename = "direct_down"))]
    pub direct_download: u64,
    #[cfg_attr(feature = "serde", serde(rename = "unattr_up"))]
    pub unattributed_upload: u64,
    #[cfg_attr(feature = "serde", serde(rename = "unattr_down"))]
    pub unattributed_download: u64,
    #[cfg_attr(feature = "serde", serde(rename = "conns", default))]
    pub connections: u64,
    #[cfg_attr(feature = "serde", serde(rename = "rejected", default))]
    pub rejected_connections: u64,
    /// Core 2D cross-table keyed by `(exit_node, app_name)`.
    #[cfg_attr(feature = "serde", serde(default, with = "serde_node_app"))]
    pub node_app: BTreeMap<(String, String), TrafficCounters>,
    #[cfg_attr(feature = "serde", serde(rename = "rules", default))]
    pub by_rule: BTreeMap<String, TrafficCounters>,
    #[cfg_attr(feature = "serde", serde(rename = "domains", default))]
    pub by_domain: BTreeMap<String, TrafficCounters>,
    /// Non-direct (`Proxy` / `Reject`) subset of `by_rule` for direct-hidden views.
    #[cfg_attr(
        feature = "serde",
        serde(
            rename = "proxy_rules",
            default,
            skip_serializing_if = "BTreeMap::is_empty"
        )
    )]
    pub proxy_by_rule: BTreeMap<String, TrafficCounters>,
    /// Non-direct (`Proxy` / `Reject`) subset of `by_domain` for direct-hidden views.
    #[cfg_attr(
        feature = "serde",
        serde(
            rename = "proxy_domains",
            default,
            skip_serializing_if = "BTreeMap::is_empty"
        )
    )]
    pub proxy_by_domain: BTreeMap<String, TrafficCounters>,
}

impl HourlyTrafficBucket {
    /// Creates an empty bucket for the given UTC hour epoch.
    #[must_use]
    pub fn new(hour_epoch: u64) -> Self {
        Self {
            hour_epoch,
            ..Self::default()
        }
    }

    /// Merges another hourly bucket for the same hour into `self`.
    pub fn merge_from(&mut self, other: Self) {
        self.total_upload = self.total_upload.saturating_add(other.total_upload);
        self.total_download = self.total_download.saturating_add(other.total_download);
        self.proxy_upload = self.proxy_upload.saturating_add(other.proxy_upload);
        self.proxy_download = self.proxy_download.saturating_add(other.proxy_download);
        self.direct_upload = self.direct_upload.saturating_add(other.direct_upload);
        self.direct_download = self.direct_download.saturating_add(other.direct_download);
        self.unattributed_upload = self
            .unattributed_upload
            .saturating_add(other.unattributed_upload);
        self.unattributed_download = self
            .unattributed_download
            .saturating_add(other.unattributed_download);
        self.connections = self.connections.saturating_add(other.connections);
        self.rejected_connections = self
            .rejected_connections
            .saturating_add(other.rejected_connections);
        for (key, counters) in other.node_app {
            self.node_app.entry(key).or_default().add_assign(counters);
        }
        for (key, counters) in other.by_rule {
            self.by_rule.entry(key).or_default().add_assign(counters);
        }
        for (key, counters) in other.by_domain {
            self.by_domain.entry(key).or_default().add_assign(counters);
        }
        for (key, counters) in other.proxy_by_rule {
            self.proxy_by_rule
                .entry(key)
                .or_default()
                .add_assign(counters);
        }
        for (key, counters) in other.proxy_by_domain {
            self.proxy_by_domain
                .entry(key)
                .or_default()
                .add_assign(counters);
        }
        self.prune_domains();
    }

    /// Bounds the per-hour domain tables to [`MAX_DOMAINS_PER_HOUR`] top entries plus `_other`.
    pub fn prune_domains(&mut self) {
        prune_domain_map(&mut self.by_domain);
        prune_domain_map(&mut self.proxy_by_domain);
    }
}

fn prune_domain_map(domains: &mut BTreeMap<String, TrafficCounters>) {
    let non_other_count = domains
        .keys()
        .filter(|key| key.as_str() != OTHER_DOMAIN_KEY)
        .count();
    if non_other_count <= MAX_DOMAINS_PER_HOUR {
        return;
    }
    let mut ranked: Vec<(String, TrafficCounters)> = domains
        .iter()
        .filter(|(key, _)| key.as_str() != OTHER_DOMAIN_KEY)
        .map(|(key, counters)| (key.clone(), *counters))
        .collect();
    ranked.sort_by(|left, right| {
        right
            .1
            .total()
            .cmp(&left.1.total())
            .then_with(|| left.0.cmp(&right.0))
    });
    let mut other_total = domains.get(OTHER_DOMAIN_KEY).copied().unwrap_or_default();
    let mut next = BTreeMap::new();
    for (index, (domain, counters)) in ranked.into_iter().enumerate() {
        if index < MAX_DOMAINS_PER_HOUR {
            next.insert(domain, counters);
        } else {
            other_total.add_assign(counters);
        }
    }
    if !other_total.is_empty() {
        next.insert(OTHER_DOMAIN_KEY.to_owned(), other_total);
    }
    *domains = next;
}

/// Compact daily rollup archived once hourly data ages past [`HOURLY_RETENTION_DAYS`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DailyTrafficSummary {
    #[cfg_attr(feature = "serde", serde(rename = "day"))]
    pub day_epoch: u64,
    #[cfg_attr(feature = "serde", serde(rename = "total_up"))]
    pub total_upload: u64,
    #[cfg_attr(feature = "serde", serde(rename = "total_down"))]
    pub total_download: u64,
    #[cfg_attr(feature = "serde", serde(rename = "proxy_up"))]
    pub proxy_upload: u64,
    #[cfg_attr(feature = "serde", serde(rename = "proxy_down"))]
    pub proxy_download: u64,
    #[cfg_attr(feature = "serde", serde(rename = "direct_up"))]
    pub direct_upload: u64,
    #[cfg_attr(feature = "serde", serde(rename = "direct_down"))]
    pub direct_download: u64,
    #[cfg_attr(feature = "serde", serde(rename = "unattr_up"))]
    pub unattributed_upload: u64,
    #[cfg_attr(feature = "serde", serde(rename = "unattr_down"))]
    pub unattributed_download: u64,
    #[cfg_attr(feature = "serde", serde(rename = "conns", default))]
    pub connections: u64,
    #[cfg_attr(feature = "serde", serde(rename = "rejected", default))]
    pub rejected_connections: u64,
    #[cfg_attr(feature = "serde", serde(default, with = "serde_node_app"))]
    pub node_app: BTreeMap<(String, String), TrafficCounters>,
    #[cfg_attr(feature = "serde", serde(rename = "rules", default))]
    pub by_rule: BTreeMap<String, TrafficCounters>,
    /// Non-direct (`Proxy` / `Reject`) subset of `by_rule`.
    #[cfg_attr(
        feature = "serde",
        serde(
            rename = "proxy_rules",
            default,
            skip_serializing_if = "BTreeMap::is_empty"
        )
    )]
    pub proxy_by_rule: BTreeMap<String, TrafficCounters>,
}

impl DailyTrafficSummary {
    /// Creates an empty summary for the given UTC day epoch (`timestamp_secs / 86400`).
    #[must_use]
    pub fn new(day_epoch: u64) -> Self {
        Self {
            day_epoch,
            ..Self::default()
        }
    }

    /// Folds an hourly bucket into this daily archive summary.
    pub fn fold_hourly(&mut self, bucket: &HourlyTrafficBucket) {
        self.total_upload = self.total_upload.saturating_add(bucket.total_upload);
        self.total_download = self.total_download.saturating_add(bucket.total_download);
        self.proxy_upload = self.proxy_upload.saturating_add(bucket.proxy_upload);
        self.proxy_download = self.proxy_download.saturating_add(bucket.proxy_download);
        self.direct_upload = self.direct_upload.saturating_add(bucket.direct_upload);
        self.direct_download = self.direct_download.saturating_add(bucket.direct_download);
        self.unattributed_upload = self
            .unattributed_upload
            .saturating_add(bucket.unattributed_upload);
        self.unattributed_download = self
            .unattributed_download
            .saturating_add(bucket.unattributed_download);
        self.connections = self.connections.saturating_add(bucket.connections);
        self.rejected_connections = self
            .rejected_connections
            .saturating_add(bucket.rejected_connections);
        for (key, counters) in &bucket.node_app {
            self.node_app
                .entry(key.clone())
                .or_default()
                .add_assign(*counters);
        }
        for (key, counters) in &bucket.by_rule {
            self.by_rule
                .entry(key.clone())
                .or_default()
                .add_assign(*counters);
        }
        for (key, counters) in &bucket.proxy_by_rule {
            self.proxy_by_rule
                .entry(key.clone())
                .or_default()
                .add_assign(*counters);
        }
    }
}

/// Parameters for querying aggregated traffic reports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrafficQuery {
    pub range: TrafficTimeRange,
    pub dimension: TrafficDimension,
    pub now_secs: u64,
    pub tz_offset_secs: i64,
    /// Optional time-slot key clicked on the trend chart (local hour or local day index).
    pub selected_slot: Option<i64>,
    /// Optional ranking row key selected for 2D cross-breakdown (`Node -> Apps` or `App -> Nodes`).
    pub selected_key: Option<String>,
    /// Whether `DIRECT` traffic is included in rankings and cross-breakdowns.
    pub include_direct: bool,
}

/// One bar/column on the traffic trend chart.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TrafficSeriesPoint {
    /// Local hour index (`local_secs / 3600`) for hourly series or local day index for daily series.
    pub slot_key: i64,
    pub upload: u64,
    pub download: u64,
    pub proxy_upload: u64,
    pub proxy_download: u64,
    pub proxy_bytes: u64,
    pub direct_bytes: u64,
    pub unattributed_bytes: u64,
}

impl TrafficSeriesPoint {
    /// Combined upload + download bytes for this slot.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.upload.saturating_add(self.download)
    }
}

/// One ranked row in a dimension leaderboard or cross-breakdown table.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrafficRankingRow {
    pub key: String,
    pub upload: u64,
    pub download: u64,
    pub connections: u64,
    /// Share in basis points (`0..=10_000`, where `10_000` is `100.00%`).
    pub share_bps: u16,
}

impl TrafficRankingRow {
    /// Combined upload + download bytes for this row.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.upload.saturating_add(self.download)
    }
}

/// Complete computed view model for a [`TrafficQuery`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TrafficReport {
    pub total_upload: u64,
    pub total_download: u64,
    pub proxy_upload: u64,
    pub proxy_download: u64,
    pub direct_upload: u64,
    pub direct_download: u64,
    pub unattributed_upload: u64,
    pub unattributed_download: u64,
    pub connections: u64,
    pub rejected_connections: u64,
    pub hourly_granularity: bool,
    pub series: Vec<TrafficSeriesPoint>,
    pub rankings: Vec<TrafficRankingRow>,
    pub cross_breakdown: Vec<TrafficRankingRow>,
}

impl TrafficReport {
    /// Combined total bytes (`upload + download`).
    #[must_use]
    pub const fn total_bytes(&self) -> u64 {
        self.total_upload.saturating_add(self.total_download)
    }

    /// Combined proxied bytes (`proxy_upload + proxy_download`).
    #[must_use]
    pub const fn proxy_bytes(&self) -> u64 {
        self.proxy_upload.saturating_add(self.proxy_download)
    }

    /// Combined direct bytes (`direct_upload + direct_download`).
    #[must_use]
    pub const fn direct_bytes(&self) -> u64 {
        self.direct_upload.saturating_add(self.direct_download)
    }

    /// Combined unattributed short-lived / tail-byte residual.
    #[must_use]
    pub const fn unattributed_bytes(&self) -> u64 {
        self.unattributed_upload
            .saturating_add(self.unattributed_download)
    }

    /// Fraction of total traffic attributed to active connections, in basis points (`0..=10_000`).
    #[must_use]
    pub fn attribution_bps(&self) -> u16 {
        let total = self.total_bytes();
        if total == 0 {
            return 10_000;
        }
        let attributed = total.saturating_sub(self.unattributed_bytes());
        share_bps(attributed, total)
    }
}
