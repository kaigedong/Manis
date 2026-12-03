use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::localization::LanguagePreference;
use crate::mihomo::{self, SubscriptionStoreError};

const MAX_BACKUP_TEXT_BYTES: u64 = 64 * 1024 * 1024;
const BACKUP_DIRECTORY_NAME: &str = "configuration-backups";

mod filesystem;
mod readable;
mod restore;

use filesystem::{
    backup_current_store, backup_root as backup_storage_root, create_backup_dir,
    current_unix_nanos, require_clean_absolute_path,
};
use restore::validate_store;
pub(crate) use restore::{backup_root, restore};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct BackupSummary {
    pub(crate) subscriptions: usize,
    pub(crate) single_nodes: usize,
    pub(crate) policy_groups: usize,
    pub(crate) rule_sources: usize,
    pub(crate) manual_rules: usize,
    pub(crate) local_rule_groups: usize,
}

#[derive(Clone)]
pub(crate) struct PreparedBackup {
    source: String,
    files: BTreeMap<String, String>,
    summary: BackupSummary,
}

impl PreparedBackup {
    #[must_use]
    pub(crate) fn summary(&self) -> &BackupSummary {
        &self.summary
    }
}

impl fmt::Debug for PreparedBackup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PreparedBackup")
            .field("source_bytes", &self.source.len())
            .field("entry_count", &self.files.len())
            .field("summary", &self.summary)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ImportResult {
    pub(crate) backup_dir: PathBuf,
}

#[derive(Debug)]
pub(crate) struct ImportError {
    pub(crate) backup_dir: Option<PathBuf>,
    pub(crate) rollback_failed: bool,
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
pub(crate) enum BackupError {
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

impl From<crate::config_toml::ConfigTomlError> for BackupError {
    fn from(error: crate::config_toml::ConfigTomlError) -> Self {
        match error {
            crate::config_toml::ConfigTomlError::Unavailable => Self::Unavailable,
            crate::config_toml::ConfigTomlError::UnsafePath => Self::UnsafePath,
            crate::config_toml::ConfigTomlError::InvalidFormat => Self::InvalidFormat,
            crate::config_toml::ConfigTomlError::Oversized => Self::Oversized,
        }
    }
}

impl From<SubscriptionStoreError> for BackupError {
    fn from(_: SubscriptionStoreError) -> Self {
        Self::InvalidConfiguration
    }
}

pub(crate) fn read_configuration_for_editing(directory: &Path) -> Result<String, BackupError> {
    let source = crate::config_toml::read_source(directory).map_err(BackupError::from)?;
    // JSONC is the editor format. Switching to it drops hand-written TOML comments, which the
    // readable view used to preserve; a record this build cannot interpret still falls back.
    match crate::config_jsonc::to_jsonc(&source) {
        Ok(jsonc) => Ok(jsonc),
        Err(_) => readable::to_readable_source(&source),
    }
}

/// Accepts the JSONC editor format and the older readable formats, so pasted text keeps working.
fn storage_source_for_import(text: &str) -> Result<String, BackupError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if crate::config_jsonc::looks_like_jsonc(text) {
        crate::config_jsonc::from_jsonc(text)
    } else {
        readable::to_storage_source(text)
    }
}

#[cfg(test)]
pub(crate) fn export_backup(directory: &Path) -> Result<String, BackupError> {
    let source = read_configuration_for_editing(directory)?;
    prepare_import(&source)?;
    Ok(source)
}

pub(crate) fn prepare_import(text: &str) -> Result<PreparedBackup, BackupError> {
    if text.len() as u64 > MAX_BACKUP_TEXT_BYTES {
        return Err(BackupError::Oversized);
    }
    let storage_source = storage_source_for_import(text)?;
    let files = crate::config_toml::entries_from_source(&storage_source)?;
    let temp = TempStore::new()?;
    crate::config_toml::replace_source(temp.store_dir(), &storage_source)?;
    let summary = validate_store(temp.store_dir(), &files)?;
    Ok(PreparedBackup {
        source: storage_source,
        files,
        summary,
    })
}

struct TempStore {
    root: PathBuf,
    store: PathBuf,
}

impl TempStore {
    fn new() -> Result<Self, BackupError> {
        for _ in 0..80 {
            let root = std::env::temp_dir().join(format!(
                "manis-configuration-{}-{:x}",
                std::process::id(),
                current_unix_nanos()
            ));
            match fs::create_dir(&root) {
                Ok(()) => {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt as _;
                        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))
                            .map_err(|_| BackupError::Unavailable)?;
                    }
                    return Ok(Self {
                        store: root.join("config"),
                        root,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err(BackupError::Unavailable),
            }
        }
        Err(BackupError::Unavailable)
    }

    fn store_dir(&self) -> &Path {
        &self.store
    }
}

impl Drop for TempStore {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "manis-config-backup-{name}-{}-{:x}",
            std::process::id(),
            current_unix_nanos()
        ))
    }

    #[test]
    fn editor_round_trip_drops_comments_but_keeps_entries() -> Result<(), Box<dyn std::error::Error>>
    {
        let source = store("source");
        let target = store("target");
        let text = r#"schema_version = 1

# 用户注释
[configuration]
"routing.mode" = "global" # 模式注释
"#;
        crate::config_toml::replace_source(&source, text)?;
        let edited = read_configuration_for_editing(&source)?;
        assert!(edited.contains("\"mode\": \"global\""), "{edited}");
        assert!(!edited.contains("用户注释"), "{edited}");
        let prepared = prepare_import(&edited)?;
        restore(&target, &prepared)?;
        let restored = crate::config_toml::read_source(&target)?;
        assert!(restored.contains("\"routing.mode\""), "{restored}");
        assert!(restored.contains("global"), "{restored}");
        fs::remove_dir_all(source)?;
        fs::remove_dir_all(target)?;
        Ok(())
    }

    #[test]
    fn invalid_toml_and_invalid_values_are_rejected() {
        assert!(matches!(
            prepare_import("{"),
            Err(BackupError::InvalidFormat)
        ));
        let invalid = r#"schema_version = 1
[configuration]
"routing.mode" = "impossible"
"#;
        assert!(matches!(
            prepare_import(invalid),
            Err(BackupError::InvalidConfiguration)
        ));
    }

    #[test]
    fn local_rule_groups_and_their_rules_survive_export_and_restore()
    -> Result<(), Box<dyn std::error::Error>> {
        let source = store("local-group-source");
        let mut group = crate::mihomo::LocalRoutingRuleGroup::new("Streaming", "DIRECT")?;
        group.rules = vec![
            crate::manual_rule::ManualRule::parse(
                crate::manual_rule::ManualRuleKind::HostSuffix,
                "stream.example",
                "DIRECT",
            )?,
            crate::manual_rule::ManualRule::parse(
                crate::manual_rule::ManualRuleKind::DstPort,
                "443",
                "DIRECT",
            )?,
        ];
        crate::mihomo::save_local_routing_rule_groups_in(&source, std::slice::from_ref(&group))?;
        crate::mihomo::save_routing_rule_group_order_in(&source, std::slice::from_ref(&group.id))?;

        let text = export_backup(&source)?;
        let prepared = prepare_import(&text)?;
        assert_eq!(prepared.summary().local_rule_groups, 1);
        assert_eq!(prepared.summary().rule_sources, 0);

        let target = store("local-group-target");
        restore(&target, &prepared)?;
        assert_eq!(
            crate::mihomo::load_local_routing_rule_groups_in(&target)?,
            std::slice::from_ref(&group)
        );
        assert_eq!(
            crate::mihomo::load_routing_rule_group_order_in(&target)?,
            std::slice::from_ref(&group.id)
        );
        fs::remove_dir_all(source)?;
        fs::remove_dir_all(target)?;
        Ok(())
    }

    #[test]
    fn repeated_rule_lines_survive_the_editor_round_trip() -> Result<(), Box<dyn std::error::Error>>
    {
        let source = store("repeated-rules-source");
        let rules = vec![
            crate::manual_rule::ManualRule::parse(
                crate::manual_rule::ManualRuleKind::HostSuffix,
                "one.example",
                "DIRECT",
            )?,
            crate::manual_rule::ManualRule::parse(
                crate::manual_rule::ManualRuleKind::HostSuffix,
                "two.example",
                "DIRECT",
            )?,
            crate::manual_rule::ManualRule::final_rule("REJECT")?,
        ];
        crate::manual_rule::save_manual_rules_in(&source, &rules)?;

        let prepared = prepare_import(&export_backup(&source)?)?;
        assert_eq!(prepared.summary().manual_rules, 3);
        let target = store("repeated-rules-target");
        restore(&target, &prepared)?;
        assert_eq!(crate::manual_rule::load_manual_rules_in(&target)?, rules);
        fs::remove_dir_all(source)?;
        fs::remove_dir_all(target)?;
        Ok(())
    }

    #[test]
    fn restore_saves_the_previous_toml() -> Result<(), Box<dyn std::error::Error>> {
        let target = store("previous");
        let before = r#"schema_version = 1
# before
[configuration]
"routing.mode" = "direct"
"#;
        let after = r#"schema_version = 1
# after
[configuration]
"routing.mode" = "global"
"#;
        crate::config_toml::replace_source(&target, before)?;
        let result = restore(&target, &prepare_import(after)?)?;
        assert_eq!(
            fs::read_to_string(result.backup_dir.join("previous.toml"))?,
            before
        );
        assert_eq!(crate::config_toml::read_source(&target)?, after);
        fs::remove_dir_all(target)?;
        Ok(())
    }
}
