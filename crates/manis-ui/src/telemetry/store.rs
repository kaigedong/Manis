//! Private, atomic file storage for traffic telemetry under `<data_dir>/telemetry/`.
//!
//! Traffic telemetry is runtime observation data, never user configuration, so it stays strictly
//! outside `config.toml` and uses `manis_profile::write_private_atomic`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use manis_core::{DailyTrafficSummary, HourlyTrafficBucket, TrafficCounters};
use manis_profile::write_private_atomic;
use serde::{Deserialize, Serialize};

const SETTINGS_FILE: &str = "settings.json";
const ARCHIVE_FILE: &str = "archive.json";
const DAILY_DIR: &str = "daily";
const DAILY_PREFIX: &str = "day-";
const DAILY_SUFFIX: &str = ".json";
const MAX_SHARD_BYTES: u64 = 4 * 1024 * 1024;

const fn default_show_direct() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct TelemetrySettings {
    pub record_domains: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub billing_reset_day: Option<u8>,
    #[serde(default = "default_show_direct")]
    pub show_direct: bool,
}

impl Default for TelemetrySettings {
    fn default() -> Self {
        Self {
            record_domains: true,
            billing_reset_day: None,
            show_direct: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredCounters {
    up: u64,
    down: u64,
    #[serde(default)]
    conns: u64,
}

impl From<TrafficCounters> for StoredCounters {
    fn from(value: TrafficCounters) -> Self {
        Self {
            up: value.upload,
            down: value.download,
            conns: value.connections,
        }
    }
}

impl From<StoredCounters> for TrafficCounters {
    fn from(value: StoredCounters) -> Self {
        Self {
            upload: value.up,
            download: value.down,
            connections: value.conns,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredNodeApp {
    node: String,
    app: String,
    up: u64,
    down: u64,
    #[serde(default)]
    conns: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredHourlyBucket {
    hour: u64,
    total_up: u64,
    total_down: u64,
    proxy_up: u64,
    proxy_down: u64,
    direct_up: u64,
    direct_down: u64,
    unattr_up: u64,
    unattr_down: u64,
    #[serde(default)]
    conns: u64,
    #[serde(default)]
    rejected: u64,
    #[serde(default)]
    node_app: Vec<StoredNodeApp>,
    #[serde(default)]
    rules: BTreeMap<String, StoredCounters>,
    #[serde(default)]
    domains: BTreeMap<String, StoredCounters>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    proxy_rules: BTreeMap<String, StoredCounters>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    proxy_domains: BTreeMap<String, StoredCounters>,
}

impl From<&HourlyTrafficBucket> for StoredHourlyBucket {
    fn from(bucket: &HourlyTrafficBucket) -> Self {
        Self {
            hour: bucket.hour_epoch,
            total_up: bucket.total_upload,
            total_down: bucket.total_download,
            proxy_up: bucket.proxy_upload,
            proxy_down: bucket.proxy_download,
            direct_up: bucket.direct_upload,
            direct_down: bucket.direct_download,
            unattr_up: bucket.unattributed_upload,
            unattr_down: bucket.unattributed_download,
            conns: bucket.connections,
            rejected: bucket.rejected_connections,
            node_app: bucket
                .node_app
                .iter()
                .map(|((node, app), counters)| StoredNodeApp {
                    node: node.clone(),
                    app: app.clone(),
                    up: counters.upload,
                    down: counters.download,
                    conns: counters.connections,
                })
                .collect(),
            rules: bucket
                .by_rule
                .iter()
                .map(|(key, counters)| (key.clone(), StoredCounters::from(*counters)))
                .collect(),
            domains: bucket
                .by_domain
                .iter()
                .map(|(key, counters)| (key.clone(), StoredCounters::from(*counters)))
                .collect(),
            proxy_rules: bucket
                .proxy_by_rule
                .iter()
                .map(|(key, counters)| (key.clone(), StoredCounters::from(*counters)))
                .collect(),
            proxy_domains: bucket
                .proxy_by_domain
                .iter()
                .map(|(key, counters)| (key.clone(), StoredCounters::from(*counters)))
                .collect(),
        }
    }
}

impl From<StoredHourlyBucket> for HourlyTrafficBucket {
    fn from(stored: StoredHourlyBucket) -> Self {
        Self {
            hour_epoch: stored.hour,
            total_upload: stored.total_up,
            total_download: stored.total_down,
            proxy_upload: stored.proxy_up,
            proxy_download: stored.proxy_down,
            direct_upload: stored.direct_up,
            direct_download: stored.direct_down,
            unattributed_upload: stored.unattr_up,
            unattributed_download: stored.unattr_down,
            connections: stored.conns,
            rejected_connections: stored.rejected,
            node_app: stored
                .node_app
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
                .collect(),
            by_rule: stored
                .rules
                .into_iter()
                .map(|(key, counters)| (key, TrafficCounters::from(counters)))
                .collect(),
            by_domain: stored
                .domains
                .into_iter()
                .map(|(key, counters)| (key, TrafficCounters::from(counters)))
                .collect(),
            proxy_by_rule: stored
                .proxy_rules
                .into_iter()
                .map(|(key, counters)| (key, TrafficCounters::from(counters)))
                .collect(),
            proxy_by_domain: stored
                .proxy_domains
                .into_iter()
                .map(|(key, counters)| (key, TrafficCounters::from(counters)))
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredDailySummary {
    day: u64,
    total_up: u64,
    total_down: u64,
    proxy_up: u64,
    proxy_down: u64,
    direct_up: u64,
    direct_down: u64,
    unattr_up: u64,
    unattr_down: u64,
    #[serde(default)]
    conns: u64,
    #[serde(default)]
    rejected: u64,
    #[serde(default)]
    node_app: Vec<StoredNodeApp>,
    #[serde(default)]
    rules: BTreeMap<String, StoredCounters>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    proxy_rules: BTreeMap<String, StoredCounters>,
}

impl From<&DailyTrafficSummary> for StoredDailySummary {
    fn from(summary: &DailyTrafficSummary) -> Self {
        Self {
            day: summary.day_epoch,
            total_up: summary.total_upload,
            total_down: summary.total_download,
            proxy_up: summary.proxy_upload,
            proxy_down: summary.proxy_download,
            direct_up: summary.direct_upload,
            direct_down: summary.direct_download,
            unattr_up: summary.unattributed_upload,
            unattr_down: summary.unattributed_download,
            conns: summary.connections,
            rejected: summary.rejected_connections,
            node_app: summary
                .node_app
                .iter()
                .map(|((node, app), counters)| StoredNodeApp {
                    node: node.clone(),
                    app: app.clone(),
                    up: counters.upload,
                    down: counters.download,
                    conns: counters.connections,
                })
                .collect(),
            rules: summary
                .by_rule
                .iter()
                .map(|(key, counters)| (key.clone(), StoredCounters::from(*counters)))
                .collect(),
            proxy_rules: summary
                .proxy_by_rule
                .iter()
                .map(|(key, counters)| (key.clone(), StoredCounters::from(*counters)))
                .collect(),
        }
    }
}

impl From<StoredDailySummary> for DailyTrafficSummary {
    fn from(stored: StoredDailySummary) -> Self {
        Self {
            day_epoch: stored.day,
            total_upload: stored.total_up,
            total_download: stored.total_down,
            proxy_upload: stored.proxy_up,
            proxy_download: stored.proxy_down,
            direct_upload: stored.direct_up,
            direct_download: stored.direct_down,
            unattributed_upload: stored.unattr_up,
            unattributed_download: stored.unattr_down,
            connections: stored.conns,
            rejected_connections: stored.rejected,
            node_app: stored
                .node_app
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
                .collect(),
            by_rule: stored
                .rules
                .into_iter()
                .map(|(key, counters)| (key, TrafficCounters::from(counters)))
                .collect(),
            proxy_by_rule: stored
                .proxy_rules
                .into_iter()
                .map(|(key, counters)| (key, TrafficCounters::from(counters)))
                .collect(),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct TelemetryStore {
    root: PathBuf,
}

impl TelemetryStore {
    pub(super) fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn daily_dir(&self) -> PathBuf {
        self.root.join(DAILY_DIR)
    }

    fn daily_file_name(day_epoch: u64) -> String {
        format!("{DAILY_PREFIX}{day_epoch}{DAILY_SUFFIX}")
    }

    pub(super) fn load_settings(&self) -> TelemetrySettings {
        read_bounded_json(&self.root.join(SETTINGS_FILE)).unwrap_or_default()
    }

    pub(super) fn save_settings(&self, settings: TelemetrySettings) {
        if let Ok(bytes) = serde_json::to_vec(&settings) {
            let _ = write_private_atomic(&self.root, SETTINGS_FILE, &bytes);
        }
    }

    pub(super) fn load_hourly_buckets(&self) -> Vec<HourlyTrafficBucket> {
        let Ok(entries) = fs::read_dir(self.daily_dir()) else {
            return Vec::new();
        };
        let mut buckets = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if !name.starts_with(DAILY_PREFIX) || !name.ends_with(DAILY_SUFFIX) {
                continue;
            }
            if let Some(stored) = read_bounded_json::<Vec<StoredHourlyBucket>>(&path) {
                buckets.extend(stored.into_iter().map(HourlyTrafficBucket::from));
            }
        }
        buckets
    }

    pub(super) fn save_daily_shard(&self, day_epoch: u64, buckets: &[HourlyTrafficBucket]) {
        if buckets.is_empty() {
            self.remove_daily_shard(day_epoch);
            return;
        }
        let stored: Vec<StoredHourlyBucket> =
            buckets.iter().map(StoredHourlyBucket::from).collect();
        if let Ok(bytes) = serde_json::to_vec(&stored) {
            let file_name = Self::daily_file_name(day_epoch);
            let _ = write_private_atomic(&self.daily_dir(), &file_name, &bytes);
        }
    }

    pub(super) fn remove_daily_shard(&self, day_epoch: u64) {
        let path = self.daily_dir().join(Self::daily_file_name(day_epoch));
        let _ = fs::remove_file(path);
    }

    pub(super) fn load_archive(&self) -> Vec<DailyTrafficSummary> {
        read_bounded_json::<Vec<StoredDailySummary>>(&self.root.join(ARCHIVE_FILE))
            .map(|items| items.into_iter().map(DailyTrafficSummary::from).collect())
            .unwrap_or_default()
    }

    pub(super) fn save_archive(&self, summaries: &[DailyTrafficSummary]) {
        if summaries.is_empty() {
            let _ = fs::remove_file(self.root.join(ARCHIVE_FILE));
            return;
        }
        let stored: Vec<StoredDailySummary> =
            summaries.iter().map(StoredDailySummary::from).collect();
        if let Ok(bytes) = serde_json::to_vec(&stored) {
            let _ = write_private_atomic(&self.root, ARCHIVE_FILE, &bytes);
        }
    }

    pub(super) fn clear_history(&self) {
        let _ = fs::remove_file(self.root.join(ARCHIVE_FILE));
        if let Ok(entries) = fs::read_dir(self.daily_dir()) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        name.starts_with(DAILY_PREFIX) && name.ends_with(DAILY_SUFFIX)
                    })
                {
                    let _ = fs::remove_file(path);
                }
            }
        }
    }
}

fn read_bounded_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > MAX_SHARD_BYTES
    {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "manis-telemetry-store-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("create temp store dir");
        dir
    }

    #[test]
    fn round_trips_settings_daily_shards_archive_and_clear() {
        let dir = temp_store_dir("roundtrip");
        let store = TelemetryStore::new(dir.clone());

        assert!(store.load_settings().record_domains);
        assert_eq!(store.load_settings().billing_reset_day, None);
        assert!(store.load_settings().show_direct);
        store.save_settings(TelemetrySettings {
            record_domains: false,
            billing_reset_day: Some(15),
            show_direct: false,
        });
        let loaded_settings = store.load_settings();
        assert!(!loaded_settings.record_domains);
        assert_eq!(loaded_settings.billing_reset_day, Some(15));
        assert!(!loaded_settings.show_direct);

        let day = 20_500_u64;
        let mut bucket = HourlyTrafficBucket::new(day * 24 + 5);
        bucket.total_upload = 120;
        bucket.total_download = 480;
        bucket.proxy_upload = 100;
        bucket.proxy_download = 400;
        bucket.node_app.insert(
            ("HK-01".to_owned(), "Cursor".to_owned()),
            TrafficCounters {
                upload: 100,
                download: 400,
                connections: 3,
            },
        );
        bucket.by_domain.insert(
            "github.com".to_owned(),
            TrafficCounters {
                upload: 100,
                download: 400,
                connections: 3,
            },
        );
        store.save_daily_shard(day, std::slice::from_ref(&bucket));
        let loaded = store.load_hourly_buckets();
        assert_eq!(loaded, vec![bucket]);

        let mut summary = DailyTrafficSummary::new(day - 40);
        summary.total_download = 9_999;
        store.save_archive(std::slice::from_ref(&summary));
        assert_eq!(store.load_archive(), vec![summary]);

        store.clear_history();
        assert!(store.load_hourly_buckets().is_empty());
        assert!(store.load_archive().is_empty());
        assert!(!store.load_settings().record_domains);

        let _ = fs::remove_dir_all(dir);
    }
}
