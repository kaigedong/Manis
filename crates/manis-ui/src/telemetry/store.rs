//! Private, atomic file storage for traffic telemetry under `<data_dir>/telemetry/`.
//!
//! Traffic telemetry is runtime observation data, never user configuration, so it stays strictly
//! outside `config.jsonc` and uses `manis_profile::write_private_atomic`.

use std::fs;
use std::path::{Path, PathBuf};

use manis_core::{DailyTrafficSummary, HourlyTrafficBucket};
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
            if let Some(stored) = read_bounded_json::<Vec<HourlyTrafficBucket>>(&path) {
                buckets.extend(stored);
            }
        }
        buckets
    }

    pub(super) fn save_daily_shard(&self, day_epoch: u64, buckets: &[HourlyTrafficBucket]) {
        if buckets.is_empty() {
            self.remove_daily_shard(day_epoch);
            return;
        }
        if let Ok(bytes) = serde_json::to_vec(buckets) {
            let file_name = Self::daily_file_name(day_epoch);
            let _ = write_private_atomic(&self.daily_dir(), &file_name, &bytes);
        }
    }

    pub(super) fn remove_daily_shard(&self, day_epoch: u64) {
        let path = self.daily_dir().join(Self::daily_file_name(day_epoch));
        let _ = fs::remove_file(path);
    }

    pub(super) fn load_archive(&self) -> Vec<DailyTrafficSummary> {
        read_bounded_json::<Vec<DailyTrafficSummary>>(&self.root.join(ARCHIVE_FILE))
            .unwrap_or_default()
    }

    pub(super) fn save_archive(&self, summaries: &[DailyTrafficSummary]) {
        if summaries.is_empty() {
            let _ = fs::remove_file(self.root.join(ARCHIVE_FILE));
            return;
        }
        if let Ok(bytes) = serde_json::to_vec(summaries) {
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
    use manis_core::TrafficCounters;

    use super::*;

    #[test]
    fn round_trips_settings_daily_shards_archive_and_clear() {
        let temp_dir = tempfile::tempdir().expect("create temp store dir");
        let store = TelemetryStore::new(temp_dir.path().to_path_buf());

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
    }
}
