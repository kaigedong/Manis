//! Control API adapter translating [`TrafficParams`] into structured [`TrafficData`] reports.
//!
//! Shared between the live desktop control server (`ResponseSource::LiveDaemon`) and the offline
//! store fallback (`ResponseSource::OfflineStore`), keeping CLI (`manis traffic`) and MCP
//! (`manis_get_traffic_stats`) responses strictly consistent.

use manis_core::{
    TrafficDimension, TrafficQuery, TrafficRankingRow, TrafficSeriesPoint, TrafficTimeRange,
    billing_cycle_start_day, civil_from_days,
};

use crate::telemetry::{TrafficCollector, now_unix_secs};

use super::protocol::{
    TrafficData, TrafficParams, TrafficRankingRowData, TrafficRateData, TrafficSeriesPointData,
    TrafficTotalsData,
};

const DEFAULT_TRAFFIC_LIMIT: usize = 20;
const MAX_TRAFFIC_LIMIT: usize = 200;

/// Builds a redacted, structured [`TrafficData`] snapshot from `collector` according to `params`.
///
/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn build_traffic_data(
    collector: &TrafficCollector,
    params: &TrafficParams,
    include_live_rate: bool,
) -> Result<TrafficData, (&'static str, String)> {
    let now_secs = now_unix_secs();
    let tz_offset_secs = i64::from(local_utc_offset_seconds());
    build_traffic_data_at(
        collector,
        params,
        now_secs,
        tz_offset_secs,
        include_live_rate,
    )
}

pub fn build_traffic_data_at(
    collector: &TrafficCollector,
    params: &TrafficParams,
    now_secs: u64,
    tz_offset_secs: i64,
    include_live_rate: bool,
) -> Result<TrafficData, (&'static str, String)> {
    let node_filter = normalize_filter(params.node.as_deref());
    let app_filter = normalize_filter(params.app.as_deref());
    if node_filter.is_some() && app_filter.is_some() {
        return Err((
            "invalid_argument",
            "specify at most one of 'node' or 'app' for cross-breakdown".to_owned(),
        ));
    }

    if let Some(day) = params.reset_day
        && !(1..=31).contains(&day)
    {
        return Err((
            "invalid_argument",
            format!("reset_day must be between 1 and 31 (got {day})"),
        ));
    }

    let configured_reset_day = collector.billing_reset_day();
    let effective_reset_day = params
        .reset_day
        .or(configured_reset_day)
        .unwrap_or(1)
        .clamp(1, 31);
    let (range, range_wire) = parse_range(params.range.as_deref(), effective_reset_day)?;

    let (dimension, dimension_wire, selected_key) =
        resolve_dimension_and_filter(params.group_by.as_deref(), node_filter, app_filter)?;

    let limit = params
        .limit
        .unwrap_or(DEFAULT_TRAFFIC_LIMIT)
        .clamp(1, MAX_TRAFFIC_LIMIT);
    let include_series = params.include_series.unwrap_or(true);
    let include_direct = params.include_direct.unwrap_or(true);

    let report = collector.query(&TrafficQuery {
        range,
        dimension,
        now_secs,
        tz_offset_secs,
        selected_slot: None,
        selected_key: selected_key.clone(),
        include_direct,
    });

    let cycle_start_date = resolve_cycle_start_date(range, now_secs, tz_offset_secs);

    let current_rate = if include_live_rate {
        let (upload_bps, download_bps) = collector.current_rate_bps();
        Some(TrafficRateData {
            upload_bps,
            download_bps,
        })
    } else {
        None
    };

    let cross_dimension = selected_key.as_ref().and_then(|_| match dimension {
        TrafficDimension::Node => Some("app".to_owned()),
        TrafficDimension::App => Some("node".to_owned()),
        TrafficDimension::Rule | TrafficDimension::Domain => None,
    });

    let series = if include_series {
        report
            .series
            .iter()
            .map(|point| series_point_to_data(point, report.hourly_granularity))
            .collect()
    } else {
        Vec::new()
    };

    Ok(TrafficData {
        range: range_wire.to_owned(),
        group_by: dimension_wire.to_owned(),
        hourly_granularity: report.hourly_granularity,
        record_domains: collector.record_domains(),
        include_direct,
        billing_reset_day: match range {
            TrafficTimeRange::BillingCycle { reset_day } => Some(reset_day),
            _ => configured_reset_day,
        },
        cycle_start_date,
        totals: report_totals_to_data(&report),
        current_rate,
        rankings: report
            .rankings
            .iter()
            .take(limit)
            .map(ranking_row_to_data)
            .collect(),
        cross_dimension,
        cross_target: selected_key,
        cross_breakdown: report
            .cross_breakdown
            .iter()
            .take(limit)
            .map(ranking_row_to_data)
            .collect(),
        series,
    })
}

fn resolve_cycle_start_date(
    range: TrafficTimeRange,
    now_secs: u64,
    tz_offset_secs: i64,
) -> Option<String> {
    match range {
        TrafficTimeRange::BillingCycle { reset_day } => {
            let local_day = i64::try_from(now_secs)
                .unwrap_or(i64::MAX)
                .saturating_add(tz_offset_secs)
                .div_euclid(86_400);
            Some(format_civil_date(billing_cycle_start_day(
                local_day, reset_day,
            )))
        }
        _ => None,
    }
}

fn normalize_filter(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn parse_range(
    raw: Option<&str>,
    reset_day: u8,
) -> Result<(TrafficTimeRange, &'static str), (&'static str, String)> {
    let normalized = raw
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("24h")
        .to_ascii_lowercase();
    match normalized.as_str() {
        "today" => Ok((TrafficTimeRange::Today, "today")),
        "24h" | "last_24h" | "last24h" => Ok((TrafficTimeRange::Last24Hours, "24h")),
        "7d" | "last_7d" | "week" => Ok((TrafficTimeRange::Last7Days, "7d")),
        "30d" | "last_30d" | "month" => Ok((TrafficTimeRange::Last30Days, "30d")),
        "cycle" | "billing" | "billing_cycle" => {
            Ok((TrafficTimeRange::BillingCycle { reset_day }, "cycle"))
        }
        "all" => Ok((TrafficTimeRange::All, "all")),
        other => Err((
            "invalid_argument",
            format!(
                "unsupported range '{other}'; expected one of: today, 24h, 7d, 30d, cycle, all"
            ),
        )),
    }
}

fn resolve_dimension_and_filter(
    raw_group_by: Option<&str>,
    node_filter: Option<String>,
    app_filter: Option<String>,
) -> Result<(TrafficDimension, &'static str, Option<String>), (&'static str, String)> {
    let explicit = raw_group_by
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_lowercase);

    let (dimension, wire) = match explicit.as_deref() {
        Some("node" | "nodes") => (TrafficDimension::Node, "node"),
        Some("app" | "apps" | "process") => (TrafficDimension::App, "app"),
        Some("rule" | "rules") => (TrafficDimension::Rule, "rule"),
        Some("domain" | "domains") => (TrafficDimension::Domain, "domain"),
        Some(other) => {
            return Err((
                "invalid_argument",
                format!("unsupported group_by '{other}'; expected one of: node, app, rule, domain"),
            ));
        }
        None if app_filter.is_some() => (TrafficDimension::App, "app"),
        None => (TrafficDimension::Node, "node"),
    };

    let selected_key = if let Some(node) = node_filter {
        if dimension != TrafficDimension::Node {
            return Err((
                "invalid_argument",
                "'node' filter requires group_by='node' (or omitted)".to_owned(),
            ));
        }
        Some(node)
    } else if let Some(app) = app_filter {
        if dimension != TrafficDimension::App {
            return Err((
                "invalid_argument",
                "'app' filter requires group_by='app' (or omitted)".to_owned(),
            ));
        }
        Some(app)
    } else {
        None
    };

    Ok((dimension, wire, selected_key))
}

fn report_totals_to_data(report: &manis_core::TrafficReport) -> TrafficTotalsData {
    TrafficTotalsData {
        total_bytes: report.total_bytes(),
        download_bytes: report.total_download,
        upload_bytes: report.total_upload,
        proxy_bytes: report.proxy_bytes(),
        proxy_download_bytes: report.proxy_download,
        proxy_upload_bytes: report.proxy_upload,
        direct_bytes: report.direct_bytes(),
        direct_download_bytes: report.direct_download,
        direct_upload_bytes: report.direct_upload,
        unattributed_bytes: report.unattributed_bytes(),
        attribution_bps: report.attribution_bps(),
        connections: report.connections,
        rejected_connections: report.rejected_connections,
    }
}

fn ranking_row_to_data(row: &TrafficRankingRow) -> TrafficRankingRowData {
    TrafficRankingRowData {
        key: row.key.clone(),
        total_bytes: row.total(),
        download_bytes: row.download,
        upload_bytes: row.upload,
        connections: row.connections,
        share_bps: row.share_bps,
    }
}

fn series_point_to_data(point: &TrafficSeriesPoint, hourly: bool) -> TrafficSeriesPointData {
    let label = if hourly {
        let day_index = point.slot_key.div_euclid(24);
        let hour = point.slot_key.rem_euclid(24);
        let (year, month, day) = civil_from_days(day_index);
        format!("{year:04}-{month:02}-{day:02} {hour:02}:00")
    } else {
        format_civil_date(point.slot_key)
    };
    TrafficSeriesPointData {
        slot_key: point.slot_key,
        label,
        total_bytes: point.total(),
        download_bytes: point.download,
        upload_bytes: point.upload,
        proxy_bytes: point.proxy_bytes,
        direct_bytes: point.direct_bytes,
        unattributed_bytes: point.unattributed_bytes,
    }
}

fn format_civil_date(days_since_epoch: i64) -> String {
    let (year, month, day) = civil_from_days(days_since_epoch);
    format!("{year:04}-{month:02}-{day:02}")
}

fn local_utc_offset_seconds() -> i32 {
    crate::telemetry::local_utc_offset_seconds()
}

#[cfg(test)]
mod tests {
    use manis_mihomo::{Connection, ConnectionMetadata, ConnectionsState};

    use super::*;

    fn sample_connection(
        id: &str,
        upload: u64,
        download: u64,
        exit: &str,
        process: &str,
        host: &str,
    ) -> Connection {
        Connection {
            id: Some(id.to_owned()),
            metadata: ConnectionMetadata {
                host: Some(host.to_owned()),
                process: Some(process.to_owned()),
                ..ConnectionMetadata::default()
            },
            upload,
            download,
            start: None,
            chains: vec![exit.to_owned(), "Proxy".to_owned()],
            provider_chains: Vec::new(),
            rule: Some("DOMAIN-SUFFIX".to_owned()),
            rule_payload: Some("github.com".to_owned()),
        }
    }

    #[test]
    fn builds_rankings_cross_breakdown_and_billing_cycle() {
        let collector = TrafficCollector::in_memory();
        let now_secs = 1_796_040_000_u64; // 2026-11-30 12:00:00 UTC
        let base_ms = now_secs * 1_000;
        collector.ingest_mihomo_at(
            base_ms,
            &ConnectionsState {
                download_total: 1_000,
                upload_total: 200,
                connections: vec![sample_connection(
                    "c1",
                    200,
                    1_000,
                    "HK-01",
                    "Cursor",
                    "api.github.com",
                )],
            },
        );
        collector.ingest_mihomo_at(
            base_ms + 1_000,
            &ConnectionsState {
                download_total: 6_000,
                upload_total: 1_200,
                connections: vec![sample_connection(
                    "c1",
                    1_200,
                    6_000,
                    "HK-01",
                    "Cursor",
                    "api.github.com",
                )],
            },
        );

        let data = build_traffic_data_at(
            &collector,
            &TrafficParams {
                range: Some("cycle".to_owned()),
                group_by: None,
                node: Some("HK-01".to_owned()),
                app: None,
                reset_day: Some(15),
                limit: Some(10),
                include_series: Some(false),
                include_direct: Some(false),
            },
            now_secs + 1,
            0,
            false,
        )
        .expect("traffic data");

        assert_eq!(data.range, "cycle");
        assert_eq!(data.group_by, "node");
        assert!(!data.include_direct);
        assert_eq!(data.billing_reset_day, Some(15));
        assert_eq!(data.cycle_start_date.as_deref(), Some("2026-11-15"));
        assert_eq!(data.totals.total_bytes, 6_000);
        assert_eq!(data.rankings.len(), 1);
        assert_eq!(data.rankings[0].key, "HK-01");
        assert_eq!(data.cross_dimension.as_deref(), Some("app"));
        assert_eq!(data.cross_breakdown.len(), 1);
        assert_eq!(data.cross_breakdown[0].key, "Cursor");
        assert!(data.series.is_empty());

        // Reject invalid combinations.
        assert!(
            build_traffic_data_at(
                &collector,
                &TrafficParams {
                    node: Some("HK-01".to_owned()),
                    app: Some("Cursor".to_owned()),
                    ..TrafficParams::default()
                },
                now_secs + 1,
                0,
                false,
            )
            .is_err()
        );
        assert!(
            build_traffic_data_at(
                &collector,
                &TrafficParams {
                    reset_day: Some(32),
                    ..TrafficParams::default()
                },
                now_secs + 1,
                0,
                false,
            )
            .is_err()
        );
    }
}
