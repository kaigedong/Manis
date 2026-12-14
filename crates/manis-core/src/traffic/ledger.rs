use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use super::query::{
    TimeWindow, accumulate_report_from_daily, accumulate_report_from_hourly,
    accumulate_series_from_daily, accumulate_series_from_hourly, build_cross_breakdown,
    build_rankings,
};
use super::{
    ConnectionSample, DAILY_ARCHIVE_RETENTION_DAYS, DOMAIN_PRUNE_THRESHOLD, DailyTrafficSummary,
    HOURLY_RETENTION_DAYS, HourlyTrafficBucket, RATE_RING_CAPACITY, RouteCategory, SECS_PER_DAY,
    SECS_PER_HOUR, TrafficCounters, TrafficQuery, TrafficRateSample, TrafficReport,
    TrafficSeriesPoint,
};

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
