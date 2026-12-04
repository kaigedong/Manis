//! Kernel-neutral traffic accounting, time-bucketed aggregation, and cross-dimensional querying.
//!
//! Mihomo exposes exact monotonic global byte counters (`downloadTotal` / `uploadTotal`) alongside
//! point-in-time snapshots of currently active connections. This module diffs active connection
//! watermarks across snapshots, reconciles any short-lived / tail-byte residual against the exact
//! global counters, and maintains a compact 2D `(node, app)` table per hour so callers can rank
//! and cross-filter by node, application, rule, domain, and time without an external database.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::net::IpAddr;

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

/// In-memory ledger combining live watermark diffing, hourly buckets, and daily archive summaries.
#[derive(Clone, Debug)]
pub struct TrafficLedger {
    hourly: BTreeMap<u64, HourlyTrafficBucket>,
    daily_archive: BTreeMap<u64, DailyTrafficSummary>,
    rate_ring: VecDeque<TrafficRateSample>,
    active_watermarks: HashMap<String, (u64, u64)>,
    prev_global: Option<(u64, u64, u64)>,
    record_domains: bool,
}

impl Default for TrafficLedger {
    fn default() -> Self {
        Self {
            hourly: BTreeMap::new(),
            daily_archive: BTreeMap::new(),
            rate_ring: VecDeque::with_capacity(RATE_RING_CAPACITY),
            active_watermarks: HashMap::new(),
            prev_global: None,
            record_domains: true,
        }
    }
}

impl TrafficLedger {
    /// Creates a ledger with the given domain-recording preference.
    #[must_use]
    pub fn new(record_domains: bool) -> Self {
        Self {
            record_domains,
            ..Self::default()
        }
    }

    /// Whether root-domain aggregation is currently enabled.
    #[must_use]
    pub const fn record_domains(&self) -> bool {
        self.record_domains
    }

    /// Updates the domain-recording preference.
    pub fn set_record_domains(&mut self, enabled: bool) {
        self.record_domains = enabled;
    }

    /// Returns all currently loaded hourly buckets keyed by UTC hour epoch.
    #[must_use]
    pub const fn hourly_buckets(&self) -> &BTreeMap<u64, HourlyTrafficBucket> {
        &self.hourly
    }

    /// Returns all archived daily summaries keyed by UTC day epoch.
    #[must_use]
    pub const fn daily_archive(&self) -> &BTreeMap<u64, DailyTrafficSummary> {
        &self.daily_archive
    }

    /// Returns the live 1-second rate ring buffer.
    #[must_use]
    pub const fn rate_ring(&self) -> &VecDeque<TrafficRateSample> {
        &self.rate_ring
    }

    /// Loads persisted hourly buckets into the ledger.
    pub fn load_hourly_buckets(&mut self, buckets: impl IntoIterator<Item = HourlyTrafficBucket>) {
        for bucket in buckets {
            self.hourly
                .entry(bucket.hour_epoch)
                .and_modify(|existing| existing.merge_from(bucket.clone()))
                .or_insert(bucket);
        }
    }

    /// Loads persisted daily archive summaries into the ledger.
    pub fn load_daily_archive(&mut self, summaries: impl IntoIterator<Item = DailyTrafficSummary>) {
        for summary in summaries {
            self.daily_archive.insert(summary.day_epoch, summary);
        }
    }

    /// Clears persisted & in-memory historical buckets without resetting live connection watermarks.
    ///
    /// Keeping `active_watermarks` and `prev_global` intact guarantees that already-open
    /// connections do not dump their pre-clear cumulative bytes back into the freshly cleared
    /// ledger on the next snapshot tick.
    pub fn clear_history(&mut self) {
        self.hourly.clear();
        self.daily_archive.clear();
        self.rate_ring.clear();
    }

    /// Returns the most recent instantaneous `(upload_bps, download_bps)` if fresh within 4s.
    #[must_use]
    pub fn current_rate_bps(&self, now_secs: u64) -> (u64, u64) {
        self.rate_ring
            .back()
            .filter(|sample| now_secs.saturating_sub(sample.timestamp_secs) <= 4)
            .map_or((0, 0), |sample| (sample.upload_bps, sample.download_bps))
    }

    /// Ingests one Mihomo `/connections` snapshot and returns the UTC day epoch modified (if any).
    pub fn ingest_snapshot(
        &mut self,
        timestamp_ms: u64,
        download_total: u64,
        upload_total: u64,
        connections: &[ConnectionSample],
    ) -> Option<u64> {
        let timestamp_secs = timestamp_ms / 1_000;
        let is_initial_seed = self.prev_global.is_none();
        let (delta_global_up, delta_global_down, elapsed_ms) =
            self.advance_global_totals(timestamp_ms, upload_total, download_total);

        self.push_rate_sample(
            timestamp_secs,
            delta_global_up,
            delta_global_down,
            elapsed_ms,
        );

        let hour_epoch = timestamp_secs / SECS_PER_HOUR;
        let (attr_up, attr_down, new_conns, rejected_conns) =
            self.diff_connections(hour_epoch, is_initial_seed, connections);

        let unattributed_up = delta_global_up.saturating_sub(attr_up);
        let unattributed_down = delta_global_down.saturating_sub(attr_down);
        let exact_up = delta_global_up.max(attr_up);
        let exact_down = delta_global_down.max(attr_down);

        if exact_up == 0 && exact_down == 0 && new_conns == 0 && rejected_conns == 0 {
            return None;
        }

        let bucket = self
            .hourly
            .entry(hour_epoch)
            .or_insert_with(|| HourlyTrafficBucket::new(hour_epoch));
        bucket.total_upload = bucket.total_upload.saturating_add(exact_up);
        bucket.total_download = bucket.total_download.saturating_add(exact_down);
        bucket.unattributed_upload = bucket.unattributed_upload.saturating_add(unattributed_up);
        bucket.unattributed_download = bucket
            .unattributed_download
            .saturating_add(unattributed_down);
        bucket.connections = bucket.connections.saturating_add(new_conns);
        bucket.rejected_connections = bucket.rejected_connections.saturating_add(rejected_conns);
        if bucket.by_domain.len() > DOMAIN_PRUNE_THRESHOLD
            || bucket.proxy_by_domain.len() > DOMAIN_PRUNE_THRESHOLD
        {
            bucket.prune_domains();
        }
        Some(timestamp_secs / SECS_PER_DAY)
    }

    /// Rolls hourly buckets older than [`HOURLY_RETENTION_DAYS`] into daily archive summaries and
    /// prunes archive entries older than [`DAILY_ARCHIVE_RETENTION_DAYS`].
    ///
    /// Returns the sorted UTC day epochs whose hourly daily shards should be removed from disk.
    pub fn rollup_expired(&mut self, now_secs: u64) -> Vec<u64> {
        let today_epoch = now_secs / SECS_PER_DAY;
        let hourly_cutoff_day = today_epoch.saturating_sub(HOURLY_RETENTION_DAYS);
        let archive_cutoff_day = today_epoch.saturating_sub(DAILY_ARCHIVE_RETENTION_DAYS);

        let expired_hours: Vec<u64> = self
            .hourly
            .keys()
            .copied()
            .filter(|hour| hour / 24 < hourly_cutoff_day)
            .collect();
        let mut expired_days = HashSet::new();
        for hour in expired_hours {
            if let Some(bucket) = self.hourly.remove(&hour) {
                let day = hour / 24;
                expired_days.insert(day);
                if day >= archive_cutoff_day {
                    self.daily_archive
                        .entry(day)
                        .or_insert_with(|| DailyTrafficSummary::new(day))
                        .fold_hourly(&bucket);
                }
            }
        }
        self.daily_archive
            .retain(|day, _| *day >= archive_cutoff_day);
        let mut days: Vec<u64> = expired_days.into_iter().collect();
        days.sort_unstable();
        days
    }

    /// Queries an aggregated [`TrafficReport`] for the requested time window, dimension, and
    /// optional chart slot / cross-breakdown selection.
    #[must_use]
    pub fn query(&self, query: &TrafficQuery) -> TrafficReport {
        let window = TimeWindow::resolve(query.range, query.now_secs, query.tz_offset_secs);
        let mut series_map: BTreeMap<i64, TrafficSeriesPoint> = window
            .initial_slots()
            .into_iter()
            .map(|slot_key| {
                (
                    slot_key,
                    TrafficSeriesPoint {
                        slot_key,
                        ..TrafficSeriesPoint::default()
                    },
                )
            })
            .collect();

        let mut report = TrafficReport {
            hourly_granularity: window.hourly,
            ..TrafficReport::default()
        };
        let mut node_app_totals: BTreeMap<(String, String), TrafficCounters> = BTreeMap::new();
        let mut rule_totals: BTreeMap<String, TrafficCounters> = BTreeMap::new();
        let mut domain_totals: BTreeMap<String, TrafficCounters> = BTreeMap::new();

        for bucket in self.hourly.values() {
            let bucket_secs = bucket.hour_epoch.saturating_mul(SECS_PER_HOUR);
            if !window.contains_hour(bucket_secs) {
                continue;
            }
            let slot_key = window.slot_for_utc_secs(bucket_secs, query.tz_offset_secs);
            accumulate_series_from_hourly(&mut series_map, slot_key, bucket);
            if query.selected_slot.is_some_and(|slot| slot != slot_key) {
                continue;
            }
            accumulate_report_from_hourly(
                &mut report,
                bucket,
                query.include_direct,
                &mut node_app_totals,
                &mut rule_totals,
                &mut domain_totals,
            );
        }

        if !window.hourly {
            for summary in self.daily_archive.values() {
                let day_mid_secs = summary
                    .day_epoch
                    .saturating_mul(SECS_PER_DAY)
                    .saturating_add(SECS_PER_DAY / 2);
                if !window.contains_day(day_mid_secs) {
                    continue;
                }
                let slot_key = window.slot_for_utc_secs(day_mid_secs, query.tz_offset_secs);
                accumulate_series_from_daily(&mut series_map, slot_key, summary);
                if query.selected_slot.is_some_and(|slot| slot != slot_key) {
                    continue;
                }
                accumulate_report_from_daily(
                    &mut report,
                    summary,
                    query.include_direct,
                    &mut node_app_totals,
                    &mut rule_totals,
                );
            }
        }

        report.series = series_map.into_values().collect();
        report.rankings = build_rankings(
            query.dimension,
            &node_app_totals,
            &rule_totals,
            &domain_totals,
        );
        if let Some(selected_key) = query.selected_key.as_deref() {
            report.cross_breakdown =
                build_cross_breakdown(query.dimension, selected_key, &node_app_totals);
        }
        report
    }

    fn advance_global_totals(
        &mut self,
        timestamp_ms: u64,
        upload_total: u64,
        download_total: u64,
    ) -> (u64, u64, u64) {
        let result = match self.prev_global {
            None => {
                // First observation on a fresh session: establish baseline without counting
                // historical kernel bytes from before Manis started observing.
                self.active_watermarks.clear();
                (0, 0, 0)
            }
            Some((prev_up, prev_down, prev_ts)) => {
                if upload_total < prev_up || download_total < prev_down {
                    // Kernel restarted or counters reset; start a new epoch cleanly.
                    self.active_watermarks.clear();
                    (
                        upload_total,
                        download_total,
                        timestamp_ms.saturating_sub(prev_ts),
                    )
                } else {
                    (
                        upload_total.saturating_sub(prev_up),
                        download_total.saturating_sub(prev_down),
                        timestamp_ms.saturating_sub(prev_ts),
                    )
                }
            }
        };
        self.prev_global = Some((upload_total, download_total, timestamp_ms));
        result
    }

    fn push_rate_sample(
        &mut self,
        timestamp_secs: u64,
        delta_up: u64,
        delta_down: u64,
        elapsed_ms: u64,
    ) {
        if elapsed_ms == 0 {
            return;
        }
        let upload_bps = u64::try_from(
            u128::from(delta_up).saturating_mul(1_000) / u128::from(elapsed_ms.max(1)),
        )
        .unwrap_or(u64::MAX);
        let download_bps = u64::try_from(
            u128::from(delta_down).saturating_mul(1_000) / u128::from(elapsed_ms.max(1)),
        )
        .unwrap_or(u64::MAX);
        if let Some(last) = self.rate_ring.back_mut()
            && last.timestamp_secs == timestamp_secs
        {
            last.upload_bps = upload_bps;
            last.download_bps = download_bps;
            return;
        }
        if self.rate_ring.len() == RATE_RING_CAPACITY {
            self.rate_ring.pop_front();
        }
        self.rate_ring.push_back(TrafficRateSample {
            timestamp_secs,
            upload_bps,
            download_bps,
        });
    }

    fn diff_connections(
        &mut self,
        hour_epoch: u64,
        is_initial_seed: bool,
        connections: &[ConnectionSample],
    ) -> (u64, u64, u64, u64) {
        let mut seen_ids = HashSet::with_capacity(connections.len());
        let mut attr_up = 0_u64;
        let mut attr_down = 0_u64;
        let mut new_conns = 0_u64;
        let mut rejected_conns = 0_u64;

        for conn in connections {
            if conn.id.is_empty() {
                continue;
            }
            seen_ids.insert(conn.id.as_str());
            let prev = self.active_watermarks.get(&conn.id).copied();
            let (delta_up, delta_down, is_new) = match prev {
                Some((prev_up, prev_down)) => (
                    conn.upload.saturating_sub(prev_up),
                    conn.download.saturating_sub(prev_down),
                    false,
                ),
                None if is_initial_seed => (0, 0, false),
                None => (conn.upload, conn.download, true),
            };
            self.active_watermarks
                .insert(conn.id.clone(), (conn.upload, conn.download));

            if is_new {
                new_conns = new_conns.saturating_add(1);
                if conn.route_category == RouteCategory::Reject {
                    rejected_conns = rejected_conns.saturating_add(1);
                }
            }
            if delta_up == 0 && delta_down == 0 && !is_new {
                continue;
            }

            attr_up = attr_up.saturating_add(delta_up);
            attr_down = attr_down.saturating_add(delta_down);
            let delta = TrafficCounters {
                upload: delta_up,
                download: delta_down,
                connections: u64::from(is_new),
            };

            let bucket = self
                .hourly
                .entry(hour_epoch)
                .or_insert_with(|| HourlyTrafficBucket::new(hour_epoch));
            match conn.route_category {
                RouteCategory::Proxy => {
                    bucket.proxy_upload = bucket.proxy_upload.saturating_add(delta_up);
                    bucket.proxy_download = bucket.proxy_download.saturating_add(delta_down);
                }
                RouteCategory::Direct => {
                    bucket.direct_upload = bucket.direct_upload.saturating_add(delta_up);
                    bucket.direct_download = bucket.direct_download.saturating_add(delta_down);
                }
                RouteCategory::Reject => {}
            }
            bucket
                .node_app
                .entry((conn.exit_node.clone(), conn.app_name.clone()))
                .or_default()
                .add_assign(delta);
            let is_non_direct = conn.route_category != RouteCategory::Direct;
            if !conn.rule.is_empty() {
                bucket
                    .by_rule
                    .entry(conn.rule.clone())
                    .or_default()
                    .add_assign(delta);
                if is_non_direct {
                    bucket
                        .proxy_by_rule
                        .entry(conn.rule.clone())
                        .or_default()
                        .add_assign(delta);
                }
            }
            if self.record_domains
                && let Some(domain) = conn.domain.as_deref()
                && !domain.is_empty()
            {
                bucket
                    .by_domain
                    .entry(domain.to_owned())
                    .or_default()
                    .add_assign(delta);
                if is_non_direct {
                    bucket
                        .proxy_by_domain
                        .entry(domain.to_owned())
                        .or_default()
                        .add_assign(delta);
                }
            }
        }

        self.active_watermarks
            .retain(|id, _| seen_ids.contains(id.as_str()));
        (attr_up, attr_down, new_conns, rejected_conns)
    }
}

struct TimeWindow {
    hourly: bool,
    start_utc_secs: Option<u64>,
    end_utc_secs: u64,
    start_slot: Option<i64>,
    end_slot: i64,
}

impl TimeWindow {
    fn resolve(range: TrafficTimeRange, now_secs: u64, tz_offset_secs: i64) -> Self {
        let local_now = i64::try_from(now_secs)
            .unwrap_or(i64::MAX)
            .saturating_add(tz_offset_secs);
        let local_day = local_now.div_euclid(86_400);
        let local_hour = local_now.div_euclid(3_600);
        match range {
            TrafficTimeRange::Today => {
                let start_local_secs = local_day.saturating_mul(86_400);
                let start_utc = u64::try_from(start_local_secs.saturating_sub(tz_offset_secs))
                    .unwrap_or_default();
                Self {
                    hourly: true,
                    start_utc_secs: Some(start_utc),
                    end_utc_secs: now_secs,
                    start_slot: Some(local_day.saturating_mul(24)),
                    end_slot: local_hour,
                }
            }
            TrafficTimeRange::Last24Hours => {
                let start_slot = local_hour.saturating_sub(23);
                let start_local_secs = start_slot.saturating_mul(3_600);
                let start_utc = u64::try_from(start_local_secs.saturating_sub(tz_offset_secs))
                    .unwrap_or_default();
                Self {
                    hourly: true,
                    start_utc_secs: Some(start_utc),
                    end_utc_secs: now_secs,
                    start_slot: Some(start_slot),
                    end_slot: local_hour,
                }
            }
            TrafficTimeRange::Last7Days => {
                let start_slot = local_day.saturating_sub(6);
                let start_local_secs = start_slot.saturating_mul(86_400);
                let start_utc = u64::try_from(start_local_secs.saturating_sub(tz_offset_secs))
                    .unwrap_or_default();
                Self {
                    hourly: false,
                    start_utc_secs: Some(start_utc),
                    end_utc_secs: now_secs,
                    start_slot: Some(start_slot),
                    end_slot: local_day,
                }
            }
            TrafficTimeRange::Last30Days => {
                let start_slot = local_day.saturating_sub(29);
                let start_local_secs = start_slot.saturating_mul(86_400);
                let start_utc = u64::try_from(start_local_secs.saturating_sub(tz_offset_secs))
                    .unwrap_or_default();
                Self {
                    hourly: false,
                    start_utc_secs: Some(start_utc),
                    end_utc_secs: now_secs,
                    start_slot: Some(start_slot),
                    end_slot: local_day,
                }
            }
            TrafficTimeRange::BillingCycle { reset_day } => {
                let start_slot = billing_cycle_start_day(local_day, reset_day);
                let start_local_secs = start_slot.saturating_mul(86_400);
                let start_utc = u64::try_from(start_local_secs.saturating_sub(tz_offset_secs))
                    .unwrap_or_default();
                Self {
                    hourly: false,
                    start_utc_secs: Some(start_utc),
                    end_utc_secs: now_secs,
                    start_slot: Some(start_slot),
                    end_slot: local_day,
                }
            }
            TrafficTimeRange::All => Self {
                hourly: false,
                start_utc_secs: None,
                end_utc_secs: now_secs,
                start_slot: None,
                end_slot: local_day,
            },
        }
    }

    fn initial_slots(&self) -> Vec<i64> {
        let Some(start) = self.start_slot else {
            return Vec::new();
        };
        if start > self.end_slot {
            return Vec::new();
        }
        (start..=self.end_slot).collect()
    }

    fn contains_hour(&self, bucket_utc_secs: u64) -> bool {
        let after_start = self
            .start_utc_secs
            .is_none_or(|start| bucket_utc_secs.saturating_add(SECS_PER_HOUR) > start);
        after_start && bucket_utc_secs <= self.end_utc_secs
    }

    fn contains_day(&self, day_mid_utc_secs: u64) -> bool {
        let after_start = self
            .start_utc_secs
            .is_none_or(|start| day_mid_utc_secs >= start);
        after_start && day_mid_utc_secs <= self.end_utc_secs.saturating_add(SECS_PER_DAY)
    }

    fn slot_for_utc_secs(&self, utc_secs: u64, tz_offset_secs: i64) -> i64 {
        let local = i64::try_from(utc_secs)
            .unwrap_or(i64::MAX)
            .saturating_add(tz_offset_secs);
        if self.hourly {
            local.div_euclid(3_600)
        } else {
            local.div_euclid(86_400)
        }
    }
}

fn accumulate_series_from_hourly(
    series: &mut BTreeMap<i64, TrafficSeriesPoint>,
    slot_key: i64,
    bucket: &HourlyTrafficBucket,
) {
    let point = series
        .entry(slot_key)
        .or_insert_with(|| TrafficSeriesPoint {
            slot_key,
            ..TrafficSeriesPoint::default()
        });
    point.upload = point.upload.saturating_add(bucket.total_upload);
    point.download = point.download.saturating_add(bucket.total_download);
    point.proxy_upload = point.proxy_upload.saturating_add(bucket.proxy_upload);
    point.proxy_download = point.proxy_download.saturating_add(bucket.proxy_download);
    point.proxy_bytes = point
        .proxy_bytes
        .saturating_add(bucket.proxy_upload.saturating_add(bucket.proxy_download));
    point.direct_bytes = point
        .direct_bytes
        .saturating_add(bucket.direct_upload.saturating_add(bucket.direct_download));
    point.unattributed_bytes = point.unattributed_bytes.saturating_add(
        bucket
            .unattributed_upload
            .saturating_add(bucket.unattributed_download),
    );
}

fn accumulate_series_from_daily(
    series: &mut BTreeMap<i64, TrafficSeriesPoint>,
    slot_key: i64,
    summary: &DailyTrafficSummary,
) {
    let point = series
        .entry(slot_key)
        .or_insert_with(|| TrafficSeriesPoint {
            slot_key,
            ..TrafficSeriesPoint::default()
        });
    point.upload = point.upload.saturating_add(summary.total_upload);
    point.download = point.download.saturating_add(summary.total_download);
    point.proxy_upload = point.proxy_upload.saturating_add(summary.proxy_upload);
    point.proxy_download = point.proxy_download.saturating_add(summary.proxy_download);
    point.proxy_bytes = point
        .proxy_bytes
        .saturating_add(summary.proxy_upload.saturating_add(summary.proxy_download));
    point.direct_bytes = point.direct_bytes.saturating_add(
        summary
            .direct_upload
            .saturating_add(summary.direct_download),
    );
    point.unattributed_bytes = point.unattributed_bytes.saturating_add(
        summary
            .unattributed_upload
            .saturating_add(summary.unattributed_download),
    );
}

fn accumulate_report_from_hourly(
    report: &mut TrafficReport,
    bucket: &HourlyTrafficBucket,
    include_direct: bool,
    node_app: &mut BTreeMap<(String, String), TrafficCounters>,
    by_rule: &mut BTreeMap<String, TrafficCounters>,
    by_domain: &mut BTreeMap<String, TrafficCounters>,
) {
    report.total_upload = report.total_upload.saturating_add(bucket.total_upload);
    report.total_download = report.total_download.saturating_add(bucket.total_download);
    report.proxy_upload = report.proxy_upload.saturating_add(bucket.proxy_upload);
    report.proxy_download = report.proxy_download.saturating_add(bucket.proxy_download);
    report.direct_upload = report.direct_upload.saturating_add(bucket.direct_upload);
    report.direct_download = report
        .direct_download
        .saturating_add(bucket.direct_download);
    report.unattributed_upload = report
        .unattributed_upload
        .saturating_add(bucket.unattributed_upload);
    report.unattributed_download = report
        .unattributed_download
        .saturating_add(bucket.unattributed_download);
    report.connections = report.connections.saturating_add(bucket.connections);
    report.rejected_connections = report
        .rejected_connections
        .saturating_add(bucket.rejected_connections);

    for (key, counters) in &bucket.node_app {
        if !include_direct && key.0.eq_ignore_ascii_case("DIRECT") {
            continue;
        }
        node_app
            .entry(key.clone())
            .or_default()
            .add_assign(*counters);
    }
    let rules_source = if include_direct {
        &bucket.by_rule
    } else {
        &bucket.proxy_by_rule
    };
    for (key, counters) in rules_source {
        by_rule
            .entry(key.clone())
            .or_default()
            .add_assign(*counters);
    }
    let domains_source = if include_direct {
        &bucket.by_domain
    } else {
        &bucket.proxy_by_domain
    };
    for (key, counters) in domains_source {
        by_domain
            .entry(key.clone())
            .or_default()
            .add_assign(*counters);
    }
}

fn accumulate_report_from_daily(
    report: &mut TrafficReport,
    summary: &DailyTrafficSummary,
    include_direct: bool,
    node_app: &mut BTreeMap<(String, String), TrafficCounters>,
    by_rule: &mut BTreeMap<String, TrafficCounters>,
) {
    report.total_upload = report.total_upload.saturating_add(summary.total_upload);
    report.total_download = report.total_download.saturating_add(summary.total_download);
    report.proxy_upload = report.proxy_upload.saturating_add(summary.proxy_upload);
    report.proxy_download = report.proxy_download.saturating_add(summary.proxy_download);
    report.direct_upload = report.direct_upload.saturating_add(summary.direct_upload);
    report.direct_download = report
        .direct_download
        .saturating_add(summary.direct_download);
    report.unattributed_upload = report
        .unattributed_upload
        .saturating_add(summary.unattributed_upload);
    report.unattributed_download = report
        .unattributed_download
        .saturating_add(summary.unattributed_download);
    report.connections = report.connections.saturating_add(summary.connections);
    report.rejected_connections = report
        .rejected_connections
        .saturating_add(summary.rejected_connections);

    for (key, counters) in &summary.node_app {
        if !include_direct && key.0.eq_ignore_ascii_case("DIRECT") {
            continue;
        }
        node_app
            .entry(key.clone())
            .or_default()
            .add_assign(*counters);
    }
    let rules_source = if include_direct {
        &summary.by_rule
    } else {
        &summary.proxy_by_rule
    };
    for (key, counters) in rules_source {
        by_rule
            .entry(key.clone())
            .or_default()
            .add_assign(*counters);
    }
}

fn build_rankings(
    dimension: TrafficDimension,
    node_app: &BTreeMap<(String, String), TrafficCounters>,
    by_rule: &BTreeMap<String, TrafficCounters>,
    by_domain: &BTreeMap<String, TrafficCounters>,
) -> Vec<TrafficRankingRow> {
    let aggregated: BTreeMap<String, TrafficCounters> = match dimension {
        TrafficDimension::Node => {
            let mut map: BTreeMap<String, TrafficCounters> = BTreeMap::new();
            for ((node, _), counters) in node_app {
                map.entry(node.clone()).or_default().add_assign(*counters);
            }
            map
        }
        TrafficDimension::App => {
            let mut map: BTreeMap<String, TrafficCounters> = BTreeMap::new();
            for ((_, app), counters) in node_app {
                map.entry(app.clone()).or_default().add_assign(*counters);
            }
            map
        }
        TrafficDimension::Rule => by_rule.clone(),
        TrafficDimension::Domain => by_domain.clone(),
    };
    rank_counters(aggregated)
}

fn build_cross_breakdown(
    dimension: TrafficDimension,
    selected_key: &str,
    node_app: &BTreeMap<(String, String), TrafficCounters>,
) -> Vec<TrafficRankingRow> {
    let mut map: BTreeMap<String, TrafficCounters> = BTreeMap::new();
    match dimension {
        TrafficDimension::Node => {
            for ((node, app), counters) in node_app {
                if node == selected_key {
                    map.entry(app.clone()).or_default().add_assign(*counters);
                }
            }
        }
        TrafficDimension::App => {
            for ((node, app), counters) in node_app {
                if app == selected_key {
                    map.entry(node.clone()).or_default().add_assign(*counters);
                }
            }
        }
        TrafficDimension::Rule | TrafficDimension::Domain => return Vec::new(),
    }
    rank_counters(map)
}

fn rank_counters(map: BTreeMap<String, TrafficCounters>) -> Vec<TrafficRankingRow> {
    let sum_bytes: u64 = map
        .values()
        .fold(0_u64, |acc, counters| acc.saturating_add(counters.total()));
    let mut rows: Vec<TrafficRankingRow> = map
        .into_iter()
        .filter(|(_, counters)| !counters.is_empty())
        .map(|(key, counters)| TrafficRankingRow {
            key,
            upload: counters.upload,
            download: counters.download,
            connections: counters.connections,
            share_bps: share_bps(counters.total(), sum_bytes),
        })
        .collect();
    rows.sort_by(|left, right| {
        right
            .total()
            .cmp(&left.total())
            .then_with(|| right.connections.cmp(&left.connections))
            .then_with(|| left.key.cmp(&right.key))
    });
    rows
}

fn share_bps(part: u64, total: u64) -> u16 {
    if total == 0 || part == 0 {
        return 0;
    }
    let scaled = u128::from(part)
        .saturating_mul(10_000)
        .saturating_add(u128::from(total) / 2)
        / u128::from(total);
    u16::try_from(scaled.min(10_000)).unwrap_or(10_000)
}

/// Normalizes a process name / executable path into a clean application-level label.
///
/// On macOS, extracts the outermost `.app` bundle name (merging Chrome/Electron helpers into their
/// host application). On Windows, strips `.exe`. When process metadata is unavailable, falls back
/// to `LAN (<ip>)` for non-loopback peers or [`UNKNOWN_APP_KEY`] for local system flows.
#[must_use]
pub fn normalize_app_name(
    process: Option<&str>,
    process_path: Option<&str>,
    source_ip: Option<&str>,
) -> String {
    if let Some(path) = process_path.map(str::trim).filter(|path| !path.is_empty())
        && let Some(bundle) = extract_macos_app_bundle(path)
    {
        return bundle.to_owned();
    }

    if let Some(raw_process) = process.map(str::trim).filter(|name| !name.is_empty()) {
        return clean_process_label(raw_process);
    }

    if let Some(path) = process_path.map(str::trim).filter(|path| !path.is_empty())
        && let Some(file_name) = path.rsplit(['/', '\\']).next().filter(|s| !s.is_empty())
    {
        return clean_process_label(file_name);
    }

    if let Some(ip_str) = source_ip.map(str::trim).filter(|ip| !ip.is_empty())
        && let Ok(ip) = ip_str.parse::<IpAddr>()
        && !ip.is_loopback()
        && !is_fake_ip(ip)
    {
        return format!("LAN ({ip})");
    }

    UNKNOWN_APP_KEY.to_owned()
}

fn extract_macos_app_bundle(path: &str) -> Option<&str> {
    let app_idx = path.find(".app/")?;
    let prefix = &path[..app_idx];
    let name = prefix.rsplit('/').next()?;
    (!name.is_empty()).then_some(name)
}

fn clean_process_label(raw: &str) -> String {
    let stripped = raw
        .strip_suffix(".exe")
        .or_else(|| raw.strip_suffix(".EXE"))
        .unwrap_or(raw)
        .trim();
    if let Some(base) = stripped.split(" Helper").next()
        && !base.trim().is_empty()
        && base.len() < stripped.len()
    {
        return base.trim().to_owned();
    }
    if let Some(base) = stripped.split(" (").next()
        && !base.trim().is_empty()
        && base.len() < stripped.len()
    {
        return base.trim().to_owned();
    }
    stripped.to_owned()
}

/// Extracts an aggregated root domain (eTLD+1) from a host string for privacy-preserving stats.
///
/// Strips any `:port` suffix, lowercases, skips raw IP literals (including Fake-IP `198.18.0.0/15`),
/// and recognizes common multi-part public suffixes (`.co.uk`, `.com.cn`, `.com.hk`, `.co.jp`, etc.).
#[must_use]
pub fn extract_root_domain(host: &str) -> Option<String> {
    let trimmed = host.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        return None;
    }
    let without_port = if trimmed.starts_with('[') {
        return None;
    } else if let Some((head, tail)) = trimmed.rsplit_once(':')
        && !head.contains(':')
        && tail.bytes().all(|byte| byte.is_ascii_digit())
    {
        head
    } else {
        trimmed
    };

    if without_port.parse::<IpAddr>().is_ok() {
        return None;
    }

    let lower = without_port.to_ascii_lowercase();
    let labels: Vec<&str> = lower.split('.').filter(|label| !label.is_empty()).collect();
    if labels.len() < 2 {
        return None;
    }

    let suffix_len = if labels.len() >= 3 && is_two_part_public_suffix(&labels[labels.len() - 2..])
    {
        3
    } else {
        2
    };
    let start = labels.len().saturating_sub(suffix_len);
    Some(labels[start..].join("."))
}

fn is_two_part_public_suffix(tail: &[&str]) -> bool {
    matches!(
        tail,
        ["co", "uk" | "jp" | "kr" | "nz" | "in" | "id" | "il" | "za"]
            | ["ac" | "gov" | "org" | "net" | "me", "uk" | "jp" | "cn"]
            | [
                "com" | "edu" | "org" | "net" | "gov",
                "cn" | "hk" | "tw" | "au" | "sg" | "br" | "mx" | "tr" | "my"
            ]
            | ["ne" | "or" | "go", "jp"]
    )
}

/// Returns whether an IP address lies in Mihomo's RFC 2544 Fake-IP range (`198.18.0.0/15`).
#[must_use]
pub const fn is_fake_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            octets[0] == 198 && (octets[1] == 18 || octets[1] == 19)
        }
        IpAddr::V6(_) => false,
    }
}

/// Converts Unix epoch days (0 = 1970-01-01) to proleptic Gregorian `(year, month, day)`.
#[must_use]
pub const fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097).cast_unsigned();
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe.cast_signed() + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    #[allow(clippy::cast_possible_truncation)]
    (year, m as u32, d as u32)
}

/// Converts proleptic Gregorian `(year, month, day)` to Unix epoch days (0 = 1970-01-01).
#[must_use]
pub const fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400).cast_unsigned();
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe.cast_signed() - 719_468
}

/// Returns the number of calendar days in `(year, month)` (`month` in `1..=12`).
#[must_use]
pub const fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Computes the local Unix epoch day on which the active monthly billing cycle started.
///
/// `reset_day` is clamped into `1..=31`, and automatically clamps to the last day of shorter
/// months (for example, `reset_day = 31` resets on Feb 28 in non-leap years and Feb 29 in leap
/// years).
#[must_use]
pub fn billing_cycle_start_day(local_day: i64, reset_day: u8) -> i64 {
    let target_day = u32::from(reset_day.clamp(1, 31));
    let (year, month, day) = civil_from_days(local_day);
    let this_month_reset = target_day.min(days_in_month(year, month));
    if day >= this_month_reset {
        days_from_civil(year, month, this_month_reset)
    } else {
        let (prev_year, prev_month) = if month == 1 {
            (year - 1, 12)
        } else {
            (year, month - 1)
        };
        let prev_reset = target_day.min(days_in_month(prev_year, prev_month));
        days_from_civil(prev_year, prev_month, prev_reset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_conn(
        id: &str,
        upload: u64,
        download: u64,
        exit_node: &str,
        route_category: RouteCategory,
        app_name: &str,
        domain: Option<&str>,
    ) -> ConnectionSample {
        ConnectionSample {
            id: id.to_owned(),
            upload,
            download,
            exit_node: exit_node.to_owned(),
            route_category,
            app_name: app_name.to_owned(),
            rule: "MATCH".to_owned(),
            domain: domain.map(str::to_owned),
        }
    }

    #[test]
    fn delta_accounting_reconciles_unattributed_short_lived_traffic() {
        let mut ledger = TrafficLedger::default();
        let base_ms = 1_764_500_000_000_u64;

        // Initial snapshot establishes baseline (does not count pre-existing bytes).
        let c1 = sample_conn(
            "conn-1",
            100,
            500,
            "HK-01",
            RouteCategory::Proxy,
            "Chrome",
            Some("github.com"),
        );
        assert!(
            ledger
                .ingest_snapshot(base_ms, 10_000, 2_000, &[c1])
                .is_none()
        );

        // Second snapshot: conn-1 grew (+50 up, +300 down), conn-2 appeared (+20 up, +100 down),
        // while global grew (+100 up, +600 down) -> residual (+30 up, +200 down) unattributed.
        let c1_next = sample_conn(
            "conn-1",
            150,
            800,
            "HK-01",
            RouteCategory::Proxy,
            "Chrome",
            Some("github.com"),
        );
        let c2_new = sample_conn(
            "conn-2",
            20,
            100,
            "DIRECT",
            RouteCategory::Direct,
            "Cursor",
            Some("apple.com"),
        );
        assert!(
            ledger
                .ingest_snapshot(base_ms + 1_000, 10_600, 2_100, &[c1_next, c2_new])
                .is_some()
        );

        let report = ledger.query(&TrafficQuery {
            range: TrafficTimeRange::Last24Hours,
            dimension: TrafficDimension::Node,
            now_secs: (base_ms + 1_000) / 1_000,
            tz_offset_secs: 0,
            selected_slot: None,
            selected_key: Some("HK-01".to_owned()),
            include_direct: true,
        });

        assert_eq!(report.total_upload, 100);
        assert_eq!(report.total_download, 600);
        assert_eq!(report.proxy_upload, 50);
        assert_eq!(report.proxy_download, 300);
        assert_eq!(report.direct_upload, 20);
        assert_eq!(report.direct_download, 100);
        assert_eq!(report.unattributed_upload, 30);
        assert_eq!(report.unattributed_download, 200);
        assert_eq!(report.rankings.len(), 2);
        assert_eq!(report.rankings[0].key, "HK-01");
        assert_eq!(report.rankings[0].total(), 350);
        assert_eq!(report.cross_breakdown.len(), 1);
        assert_eq!(report.cross_breakdown[0].key, "Chrome");
        assert_eq!(report.cross_breakdown[0].total(), 350);
    }

    #[test]
    fn kernel_restart_epoch_reset_and_clear_history_do_not_double_count() {
        let mut ledger = TrafficLedger::default();
        let base_ms = 1_764_500_000_000_u64;

        let c1 = sample_conn(
            "c1",
            100,
            400,
            "JP-01",
            RouteCategory::Proxy,
            "Safari",
            Some("example.com"),
        );
        ledger.ingest_snapshot(base_ms, 400, 100, &[c1]);

        let c1_grow = sample_conn(
            "c1",
            200,
            900,
            "JP-01",
            RouteCategory::Proxy,
            "Safari",
            Some("example.com"),
        );
        ledger.ingest_snapshot(base_ms + 1_000, 900, 200, &[c1_grow]);

        // Clearing history must preserve active watermarks so in-flight connections don't replay.
        ledger.clear_history();
        let c1_after_clear = sample_conn(
            "c1",
            250,
            1_000,
            "JP-01",
            RouteCategory::Proxy,
            "Safari",
            Some("example.com"),
        );
        ledger.ingest_snapshot(base_ms + 2_000, 1_000, 250, &[c1_after_clear]);

        let after_clear = ledger.query(&TrafficQuery {
            range: TrafficTimeRange::All,
            dimension: TrafficDimension::App,
            now_secs: (base_ms + 2_000) / 1_000,
            tz_offset_secs: 0,
            selected_slot: None,
            selected_key: Some("Safari".to_owned()),
            include_direct: true,
        });
        assert_eq!(after_clear.total_upload, 50);
        assert_eq!(after_clear.total_download, 100);
        assert_eq!(after_clear.cross_breakdown[0].key, "JP-01");

        // Kernel restarts: totals drop below previous values.
        let c_fresh = sample_conn(
            "c2",
            10,
            40,
            "US-01",
            RouteCategory::Proxy,
            "curl",
            Some("rust-lang.org"),
        );
        ledger.ingest_snapshot(base_ms + 3_000, 40, 10, &[c_fresh]);

        let after_restart = ledger.query(&TrafficQuery {
            range: TrafficTimeRange::All,
            dimension: TrafficDimension::Node,
            now_secs: (base_ms + 3_000) / 1_000,
            tz_offset_secs: 0,
            selected_slot: None,
            selected_key: None,
            include_direct: true,
        });
        assert_eq!(after_restart.total_upload, 60);
        assert_eq!(after_restart.total_download, 140);
    }

    #[test]
    fn rollup_expired_archives_old_hours_and_prunes_past_retention() {
        let mut ledger = TrafficLedger::default();
        let now_day = 20_500_u64;
        let recent_hour = now_day * 24;
        let archivable_hour = (now_day - HOURLY_RETENTION_DAYS - 5) * 24 + 3;
        let ancient_hour = (now_day - DAILY_ARCHIVE_RETENTION_DAYS - 10) * 24 + 1;

        for (hour, bytes) in [
            (recent_hour, 100),
            (archivable_hour, 250),
            (ancient_hour, 999),
        ] {
            let mut bucket = HourlyTrafficBucket::new(hour);
            bucket.total_download = bytes;
            bucket.proxy_download = bytes;
            bucket.node_app.insert(
                ("HK-01".to_owned(), "Chrome".to_owned()),
                TrafficCounters {
                    upload: 0,
                    download: bytes,
                    connections: 1,
                },
            );
            ledger.load_hourly_buckets([bucket]);
        }

        let expired_days = ledger.rollup_expired(now_day * SECS_PER_DAY);
        assert_eq!(expired_days.len(), 2);
        assert!(ledger.hourly_buckets().contains_key(&recent_hour));
        assert!(!ledger.hourly_buckets().contains_key(&archivable_hour));
        assert!(ledger.daily_archive().contains_key(&(archivable_hour / 24)));
        assert!(!ledger.daily_archive().contains_key(&(ancient_hour / 24)));
    }

    #[test]
    fn normalizers_clean_app_bundles_helpers_lan_and_root_domains() {
        assert_eq!(
            normalize_app_name(
                Some("Google Chrome Helper (Renderer)"),
                Some(
                    "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Helpers/Google Chrome Helper (Renderer).app/Contents/MacOS/Google Chrome Helper (Renderer)"
                ),
                None,
            ),
            "Google Chrome"
        );
        assert_eq!(normalize_app_name(Some("Code.exe"), None, None), "Code");
        assert_eq!(
            normalize_app_name(None, None, Some("192.168.1.42")),
            "LAN (192.168.1.42)"
        );
        assert_eq!(
            normalize_app_name(None, None, Some("198.18.0.1")),
            UNKNOWN_APP_KEY
        );

        assert_eq!(
            extract_root_domain("api.github.com:443").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            extract_root_domain("sub.example.co.uk.").as_deref(),
            Some("example.co.uk")
        );
        assert_eq!(
            extract_root_domain("cdn.service.com.cn").as_deref(),
            Some("service.com.cn")
        );
        assert_eq!(extract_root_domain("198.18.0.1:443"), None);
        assert_eq!(extract_root_domain("[2001:db8::1]:443"), None);
    }

    #[test]
    fn billing_cycle_handles_mid_month_year_wrap_and_february_clamping() {
        // Round-trip sanity on epoch and leap day.
        assert_eq!(civil_from_days(days_from_civil(1970, 1, 1)), (1970, 1, 1));
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        assert_eq!(
            civil_from_days(days_from_civil(2026, 11, 30)),
            (2026, 11, 30)
        );

        // On 2026-11-30 with reset day 15 -> cycle began 2026-11-15.
        let nov_30 = days_from_civil(2026, 11, 30);
        assert_eq!(
            civil_from_days(billing_cycle_start_day(nov_30, 15)),
            (2026, 11, 15)
        );
        // On 2026-01-10 with reset day 15 -> wraps to 2025-12-15.
        let jan_10 = days_from_civil(2026, 1, 10);
        assert_eq!(
            civil_from_days(billing_cycle_start_day(jan_10, 15)),
            (2025, 12, 15)
        );
        // On 2026-03-30 with reset day 31 -> clamps previous month to 2026-02-28.
        let mar_30_2026 = days_from_civil(2026, 3, 30);
        assert_eq!(
            civil_from_days(billing_cycle_start_day(mar_30_2026, 31)),
            (2026, 2, 28)
        );
        // On 2024-03-30 (leap year) with reset day 31 -> clamps previous month to 2024-02-29.
        let mar_30_2024 = days_from_civil(2024, 3, 30);
        assert_eq!(
            civil_from_days(billing_cycle_start_day(mar_30_2024, 31)),
            (2024, 2, 29)
        );
        // On 2026-02-28 with reset day 31 -> cycle resets today (2026-02-28).
        let feb_28_2026 = days_from_civil(2026, 2, 28);
        assert_eq!(
            civil_from_days(billing_cycle_start_day(feb_28_2026, 31)),
            (2026, 2, 28)
        );

        // Query filtering honors billing cycle start boundary.
        let mut ledger = TrafficLedger::default();
        let before_cycle_day = u64::try_from(days_from_civil(2026, 11, 14)).expect("day");
        let in_cycle_day = u64::try_from(days_from_civil(2026, 11, 16)).expect("day");
        let mut old_bucket = HourlyTrafficBucket::new(before_cycle_day * 24 + 12);
        old_bucket.total_download = 9_000;
        let mut current_bucket = HourlyTrafficBucket::new(in_cycle_day * 24 + 12);
        current_bucket.total_download = 2_500;
        ledger.load_hourly_buckets([old_bucket, current_bucket]);

        let now_secs = u64::try_from(days_from_civil(2026, 11, 30)).expect("day") * SECS_PER_DAY
            + 12 * SECS_PER_HOUR;
        let report = ledger.query(&TrafficQuery {
            range: TrafficTimeRange::BillingCycle { reset_day: 15 },
            dimension: TrafficDimension::Node,
            now_secs,
            tz_offset_secs: 0,
            selected_slot: None,
            selected_key: None,
            include_direct: true,
        });
        assert!(!report.hourly_granularity);
        assert_eq!(report.total_download, 2_500);
        assert_eq!(report.series.len(), 16); // Nov 15..=Nov 30
    }

    #[test]
    fn exclude_direct_filters_nodes_apps_rules_domains_and_cross_breakdown() {
        let mut ledger = TrafficLedger::default();
        let base_ms = 1_764_500_000_000_u64;

        // Baseline seed.
        ledger.ingest_snapshot(base_ms, 0, 0, &[]);

        let mut proxy_conn = sample_conn(
            "p1",
            100,
            400,
            "US-03",
            RouteCategory::Proxy,
            "Chrome",
            Some("github.com"),
        );
        proxy_conn.rule = "DOMAIN-SUFFIX(github.com)".to_owned();
        let mut direct_conn = sample_conn(
            "d1",
            2_000,
            8_000,
            "DIRECT",
            RouteCategory::Direct,
            "Chrome",
            Some("bilibili.com"),
        );
        direct_conn.rule = "GEOIP(cn)".to_owned();
        let mut direct_only_app = sample_conn(
            "d2",
            500,
            500,
            "DIRECT",
            RouteCategory::Direct,
            "WeChat",
            Some("qq.com"),
        );
        direct_only_app.rule = "GEOIP(cn)".to_owned();

        ledger.ingest_snapshot(
            base_ms + 1_000,
            8_900,
            2_600,
            &[proxy_conn, direct_conn, direct_only_app],
        );

        let now_secs = (base_ms + 1_000) / 1_000;

        // Nodes without direct: only US-03 with 100% share.
        let nodes = ledger.query(&TrafficQuery {
            range: TrafficTimeRange::Last24Hours,
            dimension: TrafficDimension::Node,
            now_secs,
            tz_offset_secs: 0,
            selected_slot: None,
            selected_key: None,
            include_direct: false,
        });
        assert_eq!(nodes.rankings.len(), 1);
        assert_eq!(nodes.rankings[0].key, "US-03");
        assert_eq!(nodes.rankings[0].total(), 500);
        assert_eq!(nodes.rankings[0].share_bps, 10_000);
        assert_eq!(nodes.direct_bytes(), 11_000);
        assert_eq!(nodes.proxy_bytes(), 500);
        let active_slot = nodes
            .series
            .iter()
            .find(|point| point.proxy_bytes > 0)
            .expect("active slot");
        assert_eq!(active_slot.proxy_upload, 100);
        assert_eq!(active_slot.proxy_download, 400);

        // Apps without direct: WeChat disappears, Chrome only counts its 500 B proxied bytes,
        // and Chrome's node cross-breakdown only lists US-03.
        let apps = ledger.query(&TrafficQuery {
            range: TrafficTimeRange::Last24Hours,
            dimension: TrafficDimension::App,
            now_secs,
            tz_offset_secs: 0,
            selected_slot: None,
            selected_key: Some("Chrome".to_owned()),
            include_direct: false,
        });
        assert_eq!(apps.rankings.len(), 1);
        assert_eq!(apps.rankings[0].key, "Chrome");
        assert_eq!(apps.rankings[0].total(), 500);
        assert_eq!(apps.cross_breakdown.len(), 1);
        assert_eq!(apps.cross_breakdown[0].key, "US-03");

        // Rules without direct: GEOIP(cn) excluded.
        let rules = ledger.query(&TrafficQuery {
            range: TrafficTimeRange::Last24Hours,
            dimension: TrafficDimension::Rule,
            now_secs,
            tz_offset_secs: 0,
            selected_slot: None,
            selected_key: None,
            include_direct: false,
        });
        assert_eq!(rules.rankings.len(), 1);
        assert_eq!(rules.rankings[0].key, "DOMAIN-SUFFIX(github.com)");

        // Domains without direct: bilibili.com and qq.com excluded.
        let domains = ledger.query(&TrafficQuery {
            range: TrafficTimeRange::Last24Hours,
            dimension: TrafficDimension::Domain,
            now_secs,
            tz_offset_secs: 0,
            selected_slot: None,
            selected_key: None,
            include_direct: false,
        });
        assert_eq!(domains.rankings.len(), 1);
        assert_eq!(domains.rankings[0].key, "github.com");
    }
}
