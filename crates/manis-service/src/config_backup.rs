use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use crate::config_jsonc::{ConfigDocument, ConfigError, RuleGroupEntry};
use crate::localization::LanguagePreference;
use crate::mihomo::{self, SubscriptionStoreError};

const MAX_BACKUP_TEXT_BYTES: u64 = 64 * 1024 * 1024;
const BACKUP_DIRECTORY_NAME: &str = "configuration-backups";

mod filesystem;
mod restore;

use filesystem::{
    backup_current_store, backup_root as backup_storage_root, create_backup_dir,
    require_clean_absolute_path,
};
use restore::validate_store;
pub use restore::{backup_root, restore};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BackupSummary {
    pub subscriptions: usize,
    pub single_nodes: usize,
    pub policy_groups: usize,
    pub rule_sources: usize,
    pub manual_rules: usize,
    pub local_rule_groups: usize,
}

#[derive(Clone)]
pub struct PreparedBackup {
    source: String,
    rule_contents: BTreeMap<String, String>,
    summary: BackupSummary,
}

impl PreparedBackup {
    #[must_use]
    pub fn summary(&self) -> &BackupSummary {
        &self.summary
    }
}

impl fmt::Debug for PreparedBackup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PreparedBackup")
            .field("source_bytes", &self.source.len())
            .field("rule_cache_count", &self.rule_contents.len())
            .field("summary", &self.summary)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportResult {
    pub backup_dir: PathBuf,
}

#[derive(Debug)]
pub struct ImportError {
    pub backup_dir: Option<PathBuf>,
    pub rollback_failed: bool,
    kind: BackupError,
}

impl ImportError {
    fn new(kind: BackupError) -> Self {
        Self {
            backup_dir: None,
            rollback_failed: false,
            kind,
        }
    }

    fn with_backup(kind: BackupError, backup_dir: PathBuf, rollback_failed: bool) -> Self {
        Self {
            backup_dir: Some(backup_dir),
            rollback_failed,
            kind,
        }
    }
}

impl fmt::Display for ImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.kind.fmt(formatter)
    }
}

impl std::error::Error for ImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.kind)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BackupError {
    Unavailable,
    UnsafePath,
    Oversized,
    InvalidFormat,
    InvalidConfiguration,
    RemoteSourceUnavailable,
}

impl fmt::Display for BackupError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Unavailable => "configuration is unavailable",
            Self::UnsafePath => "configuration path is not safe",
            Self::Oversized => "configuration is too large",
            Self::InvalidFormat => "configuration format is invalid or unsupported",
            Self::InvalidConfiguration => "configuration contains invalid values or references",
            Self::RemoteSourceUnavailable => "remote rule source could not be downloaded",
        })
    }
}

impl std::error::Error for BackupError {}

impl From<ConfigError> for BackupError {
    fn from(error: ConfigError) -> Self {
        match error {
            ConfigError::Unavailable => Self::Unavailable,
            ConfigError::UnsafePath => Self::UnsafePath,
            ConfigError::InvalidFormat => Self::InvalidFormat,
            ConfigError::Oversized => Self::Oversized,
        }
    }
}

impl From<SubscriptionStoreError> for BackupError {
    fn from(_: SubscriptionStoreError) -> Self {
        Self::InvalidConfiguration
    }
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn read_configuration_for_editing(directory: &Path) -> Result<String, BackupError> {
    crate::config_jsonc::read_source(directory).map_err(BackupError::from)
}

#[cfg(any(test, feature = "snapshot-fixtures"))]
/// Reads and validates the portable configuration document for backup export.
///
/// # Errors
///
/// Returns [`BackupError`] if the store cannot be read or fails validation.
pub fn export_backup(directory: &Path) -> Result<String, BackupError> {
    let source = read_configuration_for_editing(directory)?;
    prepare_import(&source)?;
    Ok(source)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn prepare_import(text: &str) -> Result<PreparedBackup, BackupError> {
    prepare_import_with_download(text, |url| {
        crate::rule_source::download_qx_rule_document(url)
            .map_err(|_| BackupError::RemoteSourceUnavailable)
    })
}

fn prepare_import_with_download(
    text: &str,
    download: impl Fn(&str) -> Result<String, BackupError> + Sync,
) -> Result<PreparedBackup, BackupError> {
    if text.len() as u64 > MAX_BACKUP_TEXT_BYTES {
        return Err(BackupError::Oversized);
    }
    let mut doc = crate::config_jsonc::parse_document(text)?;
    let has_inline_remote_content = doc.rules.iter().any(|entry| {
        matches!(
            entry,
            RuleGroupEntry::Remote {
                content: Some(_),
                ..
            }
        )
    });
    let rule_contents = collect_rule_source_contents(&mut doc, &download);
    let has_device_only_keys = has_non_portable_keys(text);
    let source = if is_v2_jsonc(text) && !has_inline_remote_content && !has_device_only_keys {
        text.to_owned()
    } else {
        crate::config_jsonc::render_document(&doc)?
    };
    let temp = TempStore::new()?;
    crate::config_jsonc::replace_source(temp.store_dir(), &source)?;
    for (id, content) in &rule_contents {
        mihomo::write_qx_rule_cache(temp.store_dir(), id, content)?;
    }
    let summary = validate_store(temp.store_dir(), &doc)?;
    Ok(PreparedBackup {
        source,
        rule_contents,
        summary,
    })
}

fn is_v2_jsonc(text: &str) -> bool {
    let trimmed = text.strip_prefix('\u{feff}').unwrap_or(text);
    let parsed: Option<serde_json::Value> =
        jsonc_parser::parse_to_serde_value(trimmed, &jsonc_parser::ParseOptions::default())
            .ok()
            .flatten();
    parsed
        .as_ref()
        .and_then(|v| v.get("format"))
        .and_then(serde_json::Value::as_str)
        == Some(crate::config_jsonc::CONFIG_FORMAT)
}

fn has_non_portable_keys(text: &str) -> bool {
    let trimmed = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Ok(Some(serde_json::Value::Object(map))) =
        jsonc_parser::parse_to_serde_value(trimmed, &jsonc_parser::ParseOptions::default())
    else {
        return false;
    };
    if ["language", "startup", "nodeSelections", "tailscale"]
        .iter()
        .any(|key| map.contains_key(*key))
    {
        return true;
    }
    if map
        .get("subscriptions")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|items| items.iter().any(|item| item.get("lastSuccess").is_some()))
    {
        return true;
    }
    map.get("rules")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|items| items.iter().any(|item| item.get("lastSuccess").is_some()))
}

fn collect_rule_source_contents(
    doc: &mut ConfigDocument,
    download: &(impl Fn(&str) -> Result<String, BackupError> + Sync),
) -> BTreeMap<String, String> {
    let urls_to_fetch: Vec<String> = doc
        .rules
        .iter()
        .filter_map(|entry| match entry {
            RuleGroupEntry::Remote { url, content, .. }
                if content
                    .as_deref()
                    .is_none_or(|c| c.is_empty() || c == "<re-downloaded on import>") =>
            {
                Some(url.clone())
            }
            _ => None,
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let downloaded: BTreeMap<String, Result<String, BackupError>> = if urls_to_fetch.len() <= 1 {
        urls_to_fetch
            .into_iter()
            .map(|url| {
                let outcome = download(&url);
                (url, outcome)
            })
            .collect()
    } else {
        std::thread::scope(|scope| {
            let handles: Vec<_> = urls_to_fetch
                .iter()
                .map(|url| {
                    let url_ref = url.as_str();
                    (url.clone(), scope.spawn(move || download(url_ref)))
                })
                .collect();
            handles
                .into_iter()
                .map(|(url, handle)| {
                    let outcome = handle
                        .join()
                        .unwrap_or(Err(BackupError::RemoteSourceUnavailable));
                    (url, outcome)
                })
                .collect()
        })
    };

    let mut contents = BTreeMap::new();
    for entry in &mut doc.rules {
        let RuleGroupEntry::Remote {
            id, url, content, ..
        } = entry
        else {
            continue;
        };
        let inline = content
            .take()
            .filter(|c| !c.is_empty() && c != "<re-downloaded on import>");
        match inline {
            Some(text) => {
                contents.insert(id.clone(), text);
            }
            None => {
                // Best-effort prefetch: if the new machine cannot reach the remote rule host yet
                // (e.g., before the proxy starts), allow import to succeed and let Manis populate
                // the cache automatically once connected.
                if let Some(Ok(body)) = downloaded.get(url) {
                    contents.insert(id.clone(), body.clone());
                }
            }
        }
    }
    contents
}

struct TempStore {
    _root: tempfile::TempDir,
    store: PathBuf,
}

impl TempStore {
    fn new() -> Result<Self, BackupError> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("manis-configuration-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let root = builder.tempdir().map_err(|_| BackupError::Unavailable)?;
        let store = root.path().join("config");
        Ok(Self { _root: root, store })
    }

    fn store_dir(&self) -> &Path {
        &self.store
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn store(name: &str) -> PathBuf {
        let prefix = format!("manis-config-backup-{name}-");
        let mut builder = tempfile::Builder::new();
        builder.prefix(&prefix);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        builder.tempdir().expect("create temp backup store").keep()
    }

    #[test]
    fn editor_round_trip_preserves_jsonc_comments_and_entries()
    -> Result<(), Box<dyn std::error::Error>> {
        let source = store("source");
        let target = store("target");
        let text = r#"{
  // 用户注释
  "format": "manis-config-v2",
  "routing": { "mode": "global" }
}
"#;
        crate::config_jsonc::replace_source(&source, text)?;
        let edited = read_configuration_for_editing(&source)?;
        assert!(edited.contains("\"mode\": \"global\""), "{edited}");
        assert!(edited.contains("用户注释"), "{edited}");
        let prepared = prepare_import(&edited)?;
        restore(&target, &prepared)?;
        let restored = crate::config_jsonc::read_source(&target)?;
        assert!(restored.contains("\"mode\": \"global\""), "{restored}");
        assert!(restored.contains("用户注释"), "{restored}");
        fs::remove_dir_all(source)?;
        fs::remove_dir_all(target)?;
        Ok(())
    }

    #[test]
    fn invalid_jsonc_and_invalid_values_are_rejected() {
        assert!(matches!(
            prepare_import("{"),
            Err(BackupError::InvalidFormat)
        ));
        let invalid = r#"{
  "format": "manis-config-v2",
  "routing": { "mode": "impossible" }
}"#;
        assert!(matches!(
            prepare_import(invalid),
            Err(BackupError::InvalidConfiguration)
        ));
    }

    #[test]
    fn backup_restore_saves_previous_jsonc_before_replacing()
    -> Result<(), Box<dyn std::error::Error>> {
        let target = store("restore");
        let before =
            "{\n  \"format\": \"manis-config-v2\",\n  \"routing\": { \"mode\": \"rule\" }\n}\n";
        let after =
            "{\n  \"format\": \"manis-config-v2\",\n  \"routing\": { \"mode\": \"direct\" }\n}\n";
        crate::config_jsonc::replace_source(&target, before)?;
        let result = restore(&target, &prepare_import(after)?)?;
        assert_eq!(
            fs::read_to_string(result.backup_dir.join("previous.jsonc"))?,
            before
        );
        assert_eq!(crate::config_jsonc::read_source(&target)?, after);
        fs::remove_dir_all(target)?;
        Ok(())
    }

    #[test]
    fn offline_import_succeeds_without_remote_rule_download_and_strips_device_keys()
    -> Result<(), Box<dyn std::error::Error>> {
        let target = store("offline-import");
        let pasted = r#"{
  "format": "manis-config-v2",
  "language": "zh-CN",
  "startup": { "launchAtLogin": true },
  "tailscale": { "enabled": true, "hostname": "manis-m4" },
  "nodeSelections": { "policies": { "Proxy": "HK 01" } },
  "subscriptions": [
    {
      "id": "source-1",
      "name": "Airport",
      "url": "https://sub.example.invalid/api",
      "lastSuccess": 999
    }
  ],
  "rules": [
    {
      "type": "remote",
      "id": "qx-rule-2001-0",
      "name": "AI",
      "url": "https://rules.example.invalid/ai.list",
      "target": "Proxy",
      "lastSuccess": 888
    }
  ]
}"#;
        let prepared =
            prepare_import_with_download(pasted, |_| Err(BackupError::RemoteSourceUnavailable))?;
        assert_eq!(prepared.summary().subscriptions, 1);
        assert_eq!(prepared.summary().rule_sources, 1);
        assert!(prepared.rule_contents.is_empty());
        assert!(!prepared.source.contains("tailscale"));
        assert!(!prepared.source.contains("manis-m4"));
        assert!(!prepared.source.contains("language"));
        assert!(!prepared.source.contains("startup"));
        assert!(!prepared.source.contains("nodeSelections"));
        assert!(!prepared.source.contains("lastSuccess"));

        restore(&target, &prepared)?;
        let sources = mihomo::load_qx_rule_sources_in(&target)?;
        assert_eq!(sources.len(), 1);
        assert!(sources[0].content.is_empty());
        fs::remove_dir_all(target)?;
        Ok(())
    }
}
