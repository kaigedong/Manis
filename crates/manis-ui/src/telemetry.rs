//! Background traffic collector wired directly into the Mihomo `/connections` stream.
//!
//! Runs inside `LiveRuntimeSession`'s background thread so every snapshot is accounted even when
//! the main window is minimized or closed to the system tray, and flushes aggregated daily shards
//! atomically to `<data_dir>/telemetry/`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use manis_core::{
    ConnectionSample, DailyTrafficSummary, HourlyTrafficBucket, RouteCategory, TrafficLedger,
    TrafficQuery, TrafficReport, extract_root_domain, normalize_app_name,
};
use manis_mihomo::{Connection, ConnectionsState};
use manis_profile::{MANIS_EXIT_IP_PROBE_GROUP_NAME, MANIS_GLOBAL_GROUP_NAME};

mod store;

use store::{TelemetrySettings, TelemetryStore};

const FLUSH_INTERVAL_SECS: u64 = 30;
const TELEMETRY_SUBDIR: &str = "telemetry";

struct CollectorState {
    ledger: TrafficLedger,
    billing_reset_day: Option<u8>,
    show_direct: bool,
    store: Option<TelemetryStore>,
    dirty_days: BTreeSet<u64>,
    archive_dirty: bool,
    last_flush_secs: u64,
    last_hour_epoch: Option<u64>,
}

struct FlushBatch {
    store: TelemetryStore,
    daily_shards: Vec<(u64, Vec<HourlyTrafficBucket>)>,
    expired_days: Vec<u64>,
    archive: Option<Vec<DailyTrafficSummary>>,
}

/// Thread-safe handle to the background traffic accounting ledger.
#[derive(Clone)]
pub(crate) struct TrafficCollector {
    state: Arc<Mutex<CollectorState>>,
}

impl Default for TrafficCollector {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl TrafficCollector {
    /// Creates an in-memory collector with no disk persistence (used by tests and fixture runs).
    #[must_use]
    pub(crate) fn in_memory() -> Self {
        Self {
            state: Arc::new(Mutex::new(CollectorState {
                ledger: TrafficLedger::default(),
                billing_reset_day: None,
                show_direct: true,
                store: None,
                dirty_days: BTreeSet::new(),
                archive_dirty: false,
                last_flush_secs: now_unix_secs(),
                last_hour_epoch: None,
            })),
        }
    }

    /// Opens a persisted collector rooted under `<data_dir>/telemetry/`.
    #[must_use]
    pub(crate) fn open(data_dir: Option<PathBuf>) -> Self {
        let Some(root) = data_dir.map(|dir| dir.join(TELEMETRY_SUBDIR)) else {
            return Self::in_memory();
        };
        let store = TelemetryStore::new(root);
        let settings = store.load_settings();
        let billing_reset_day = settings.billing_reset_day.map(|day| day.clamp(1, 31));
        let show_direct = settings.show_direct;
        let mut ledger = TrafficLedger::new(settings.record_domains);
        ledger.load_hourly_buckets(store.load_hourly_buckets());
        ledger.load_daily_archive(store.load_archive());

        let now_secs = now_unix_secs();
        let expired_days = ledger.rollup_expired(now_secs);
        if !expired_days.is_empty() {
            for day in &expired_days {
                store.remove_daily_shard(*day);
            }
            let archive: Vec<DailyTrafficSummary> =
                ledger.daily_archive().values().cloned().collect();
            store.save_archive(&archive);
        }

        Self {
            state: Arc::new(Mutex::new(CollectorState {
                ledger,
                billing_reset_day,
                show_direct,
                store: Some(store),
                dirty_days: BTreeSet::new(),
                archive_dirty: false,
                last_flush_secs: now_secs,
                last_hour_epoch: Some(now_secs / 3_600),
            })),
        }
    }

    /// Ingests one Mihomo `/connections` snapshot on the live stream thread.
    pub(crate) fn ingest_mihomo(&self, snapshot: &ConnectionsState) {
        self.ingest_mihomo_at(now_unix_ms(), snapshot);
    }

    /// Ingests one Mihomo `/connections` snapshot with an explicit timestamp (deterministic in tests).
    pub(crate) fn ingest_mihomo_at(&self, timestamp_ms: u64, snapshot: &ConnectionsState) {
        let samples: Vec<ConnectionSample> = snapshot
            .connections
            .iter()
            .map(connection_to_sample)
            .collect();
        let now_secs = timestamp_ms / 1_000;
        let current_hour = now_secs / 3_600;

        let flush_batch = {
            let Ok(mut guard) = self.state.lock() else {
                return;
            };
            if let Some(day_epoch) = guard.ledger.ingest_snapshot(
                timestamp_ms,
                snapshot.download_total,
                snapshot.upload_total,
                &samples,
            ) {
                guard.dirty_days.insert(day_epoch);
            }
            let hour_changed = guard.last_hour_epoch != Some(current_hour);
            guard.last_hour_epoch = Some(current_hour);
            let flush_due = !guard.dirty_days.is_empty()
                && (hour_changed
                    || now_secs.saturating_sub(guard.last_flush_secs) >= FLUSH_INTERVAL_SECS);
            if flush_due {
                take_flush_batch(&mut guard, now_secs, hour_changed)
            } else {
                None
            }
        };

        if let Some(batch) = flush_batch {
            write_flush_batch(&batch);
        }
    }

    /// Flushes any dirty in-memory traffic shards immediately to disk.
    pub(crate) fn flush(&self) {
        let now_secs = now_unix_secs();
        let batch = {
            let Ok(mut guard) = self.state.lock() else {
                return;
            };
            take_flush_batch(&mut guard, now_secs, false)
        };
        if let Some(batch) = batch {
            write_flush_batch(&batch);
        }
    }

    /// Queries an aggregated [`TrafficReport`] for the UI or control API.
    #[must_use]
    pub(crate) fn query(&self, query: &TrafficQuery) -> TrafficReport {
        self.state
            .lock()
            .map(|guard| guard.ledger.query(query))
            .unwrap_or_default()
    }

    /// Returns the most recent instantaneous `(upload_bps, download_bps)`.
    #[must_use]
    pub(crate) fn current_rate_bps(&self) -> (u64, u64) {
        let now_secs = now_unix_secs();
        self.state
            .lock()
            .map_or((0, 0), |guard| guard.ledger.current_rate_bps(now_secs))
    }

    /// Whether root-domain statistics are enabled.
    #[must_use]
    pub(crate) fn record_domains(&self) -> bool {
        self.state
            .lock()
            .map_or(true, |guard| guard.ledger.record_domains())
    }

    /// Toggles root-domain recording and persists the preference.
    pub(crate) fn set_record_domains(&self, enabled: bool) {
        let (store, settings) = {
            let Ok(mut guard) = self.state.lock() else {
                return;
            };
            guard.ledger.set_record_domains(enabled);
            (
                guard.store.clone(),
                TelemetrySettings {
                    record_domains: enabled,
                    billing_reset_day: guard.billing_reset_day,
                    show_direct: guard.show_direct,
                },
            )
        };
        if let Some(store) = store {
            store.save_settings(settings);
        }
    }

    /// Whether direct (`DIRECT`) traffic is shown in traffic charts and rankings.
    #[must_use]
    pub(crate) fn show_direct(&self) -> bool {
        self.state.lock().map_or(true, |guard| guard.show_direct)
    }

    /// Toggles displaying direct traffic in UI views and persists the preference.
    pub(crate) fn set_show_direct(&self, enabled: bool) {
        let (store, settings) = {
            let Ok(mut guard) = self.state.lock() else {
                return;
            };
            guard.show_direct = enabled;
            (
                guard.store.clone(),
                TelemetrySettings {
                    record_domains: guard.ledger.record_domains(),
                    billing_reset_day: guard.billing_reset_day,
                    show_direct: enabled,
                },
            )
        };
        if let Some(store) = store {
            store.save_settings(settings);
        }
    }

    /// Configured monthly billing reset day (`1..=31`), if any.
    #[must_use]
    pub(crate) fn billing_reset_day(&self) -> Option<u8> {
        self.state
            .lock()
            .ok()
            .and_then(|guard| guard.billing_reset_day)
    }

    /// Sets or clears the monthly billing reset day (`1..=31`) and persists the preference.
    pub(crate) fn set_billing_reset_day(&self, reset_day: Option<u8>) {
        let normalized = reset_day.map(|day| day.clamp(1, 31));
        let (store, settings) = {
            let Ok(mut guard) = self.state.lock() else {
                return;
            };
            guard.billing_reset_day = normalized;
            (
                guard.store.clone(),
                TelemetrySettings {
                    record_domains: guard.ledger.record_domains(),
                    billing_reset_day: normalized,
                    show_direct: guard.show_direct,
                },
            )
        };
        if let Some(store) = store {
            store.save_settings(settings);
        }
    }

    /// Clears all recorded historical traffic buckets while preserving active connection watermarks.
    pub(crate) fn clear_history(&self) {
        let store = {
            let Ok(mut guard) = self.state.lock() else {
                return;
            };
            guard.ledger.clear_history();
            guard.dirty_days.clear();
            guard.archive_dirty = false;
            guard.store.clone()
        };
        if let Some(store) = store {
            store.clear_history();
        }
    }
}

fn take_flush_batch(
    guard: &mut CollectorState,
    now_secs: u64,
    run_rollup: bool,
) -> Option<FlushBatch> {
    let store = guard.store.clone()?;
    let expired_days = if run_rollup {
        guard.ledger.rollup_expired(now_secs)
    } else {
        Vec::new()
    };
    if !expired_days.is_empty() {
        guard.archive_dirty = true;
    }
    if guard.dirty_days.is_empty() && !guard.archive_dirty && expired_days.is_empty() {
        return None;
    }

    let dirty_days: Vec<u64> = guard.dirty_days.iter().copied().collect();
    guard.dirty_days.clear();
    guard.last_flush_secs = now_secs;

    let daily_shards = dirty_days
        .into_iter()
        .map(|day| {
            let mut buckets: Vec<HourlyTrafficBucket> = guard
                .ledger
                .hourly_buckets()
                .range(day * 24..(day + 1) * 24)
                .map(|(_, bucket)| {
                    let mut cloned = bucket.clone();
                    cloned.prune_domains();
                    cloned
                })
                .collect();
            buckets.sort_by_key(|bucket| bucket.hour_epoch);
            (day, buckets)
        })
        .collect();

    let archive = if guard.archive_dirty {
        guard.archive_dirty = false;
        Some(guard.ledger.daily_archive().values().cloned().collect())
    } else {
        None
    };

    Some(FlushBatch {
        store,
        daily_shards,
        expired_days,
        archive,
    })
}

fn write_flush_batch(batch: &FlushBatch) {
    for (day, buckets) in &batch.daily_shards {
        batch.store.save_daily_shard(*day, buckets);
    }
    for day in &batch.expired_days {
        batch.store.remove_daily_shard(*day);
    }
    if let Some(archive) = batch.archive.as_deref() {
        batch.store.save_archive(archive);
    }
}

fn connection_to_sample(connection: &Connection) -> ConnectionSample {
    let exit_node = connection
        .chains
        .iter()
        .map(|stage| stage.trim())
        .find(|stage| {
            !stage.is_empty()
                && *stage != MANIS_GLOBAL_GROUP_NAME
                && *stage != MANIS_EXIT_IP_PROBE_GROUP_NAME
                && *stage != "GLOBAL"
        })
        .unwrap_or("DIRECT")
        .to_owned();

    let route_category = if exit_node.eq_ignore_ascii_case("DIRECT") {
        RouteCategory::Direct
    } else if exit_node.eq_ignore_ascii_case("REJECT")
        || exit_node.eq_ignore_ascii_case("REJECT-DROP")
    {
        RouteCategory::Reject
    } else {
        RouteCategory::Proxy
    };

    let app_name = normalize_app_name(
        connection.metadata.process.as_deref(),
        connection.metadata.process_path.as_deref(),
        connection.metadata.source_ip.as_deref(),
    );

    let rule = format_rule_key(
        connection.rule.as_deref(),
        connection.rule_payload.as_deref(),
    );
    let domain = connection
        .metadata
        .target_host()
        .and_then(extract_root_domain);

    ConnectionSample {
        id: connection.id.clone().unwrap_or_default(),
        upload: connection.upload,
        download: connection.download,
        exit_node,
        route_category,
        app_name,
        rule,
        domain,
    }
}

fn format_rule_key(rule: Option<&str>, payload: Option<&str>) -> String {
    let rule = rule.map(str::trim).unwrap_or_default();
    let payload = payload.map(str::trim).unwrap_or_default();
    if rule.is_empty() {
        String::new()
    } else if payload.is_empty() {
        rule.to_owned()
    } else {
        format!("{rule}({payload})")
    }
}

/// Returns the host's current UTC offset in seconds, falling back to `0` (UTC) if unreadable.
#[must_use]
pub(crate) fn local_utc_offset_seconds() -> i32 {
    jiff::ZonedDateTime::try_from(SystemTime::now()).map_or(0, |zdt| zdt.offset().seconds())
}

fn now_unix_ms() -> u64 {
    u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(u64::MAX)
}

pub(crate) fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use manis_core::{TrafficDimension, TrafficTimeRange};
    use manis_mihomo::ConnectionMetadata;

    use super::*;

    fn test_connection(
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
    fn collector_persists_and_reloads_snapshots_from_disk() {
        let dir = std::env::temp_dir().join(format!(
            "manis-collector-test-{}-{}",
            std::process::id(),
            now_unix_ms()
        ));
        let now_ms = now_unix_ms();

        let collector = TrafficCollector::open(Some(dir.clone()));
        let first = ConnectionsState {
            download_total: 1_000,
            upload_total: 200,
            connections: vec![test_connection(
                "c1",
                200,
                1_000,
                "HK-01",
                "Google Chrome Helper (Renderer)",
                "api.github.com",
            )],
        };
        collector.ingest_mihomo_at(now_ms, &first);

        let second = ConnectionsState {
            download_total: 4_000,
            upload_total: 700,
            connections: vec![test_connection(
                "c1",
                700,
                4_000,
                "HK-01",
                "Google Chrome Helper (Renderer)",
                "api.github.com",
            )],
        };
        collector.ingest_mihomo_at(now_ms + 1_000, &second);
        collector.flush();

        let reopened = TrafficCollector::open(Some(dir.clone()));
        let report = reopened.query(&TrafficQuery {
            range: TrafficTimeRange::Last24Hours,
            dimension: TrafficDimension::App,
            now_secs: (now_ms + 1_000) / 1_000,
            tz_offset_secs: 0,
            selected_slot: None,
            selected_key: Some("Google Chrome".to_owned()),
            include_direct: true,
        });

        assert_eq!(report.total_upload, 500);
        assert_eq!(report.total_download, 3_000);
        assert_eq!(report.rankings.len(), 1);
        assert_eq!(report.rankings[0].key, "Google Chrome");
        assert_eq!(report.cross_breakdown.len(), 1);
        assert_eq!(report.cross_breakdown[0].key, "HK-01");

        let _ = std::fs::remove_dir_all(dir);
    }
}
