use std::collections::BTreeMap;

use super::normalize::billing_cycle_start_day;
use super::{
    DailyTrafficSummary, HourlyTrafficBucket, SECS_PER_DAY, SECS_PER_HOUR, TrafficCounters,
    TrafficDimension, TrafficRankingRow, TrafficReport, TrafficSeriesPoint, TrafficTimeRange,
};

pub(super) struct TimeWindow {
    pub(super) hourly: bool,
    pub(super) start_utc_secs: Option<u64>,
    pub(super) end_utc_secs: u64,
    pub(super) start_slot: Option<i64>,
    pub(super) end_slot: i64,
}

impl TimeWindow {
    pub(super) fn resolve(range: TrafficTimeRange, now_secs: u64, tz_offset_secs: i64) -> Self {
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

    pub(super) fn initial_slots(&self) -> Vec<i64> {
        let Some(start) = self.start_slot else {
            return Vec::new();
        };
        if start > self.end_slot {
            return Vec::new();
        }
        (start..=self.end_slot).collect()
    }

    pub(super) fn contains_hour(&self, bucket_utc_secs: u64) -> bool {
        let after_start = self
            .start_utc_secs
            .is_none_or(|start| bucket_utc_secs.saturating_add(SECS_PER_HOUR) > start);
        after_start && bucket_utc_secs <= self.end_utc_secs
    }

    pub(super) fn contains_day(&self, day_mid_utc_secs: u64) -> bool {
        let after_start = self
            .start_utc_secs
            .is_none_or(|start| day_mid_utc_secs >= start);
        after_start && day_mid_utc_secs <= self.end_utc_secs.saturating_add(SECS_PER_DAY)
    }

    pub(super) fn slot_for_utc_secs(&self, utc_secs: u64, tz_offset_secs: i64) -> i64 {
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

pub(super) fn accumulate_series_from_hourly(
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

pub(super) fn accumulate_series_from_daily(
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

pub(super) fn accumulate_report_from_hourly(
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

pub(super) fn accumulate_report_from_daily(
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

pub(super) fn build_rankings(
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

pub(super) fn build_cross_breakdown(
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

pub(super) fn share_bps(part: u64, total: u64) -> u16 {
    if total == 0 || part == 0 {
        return 0;
    }
    let scaled = u128::from(part)
        .saturating_mul(10_000)
        .saturating_add(u128::from(total) / 2)
        / u128::from(total);
    u16::try_from(scaled.min(10_000)).unwrap_or(10_000)
}
