use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde_json::{Map, Value};

use super::{SubscriptionStoreError, qx_rule_cache_dir};

#[derive(Clone)]
pub(crate) struct SubscriptionStoreSnapshot {
    fields: Map<String, Value>,
    local_fields: Map<String, Value>,
    rule_cache: BTreeMap<String, Vec<u8>>,
}

impl SubscriptionStoreSnapshot {
    pub(crate) fn capture(directory: &Path) -> Result<Self, SubscriptionStoreError> {
        let fields = crate::config_jsonc::read_json_object(directory)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
        let local_fields = crate::local_state::read_json_object(directory)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
        let rule_cache = capture_rule_cache(directory)?;
        Ok(Self {
            fields,
            local_fields,
            rule_cache,
        })
    }
}

fn capture_rule_cache(
    directory: &Path,
) -> Result<BTreeMap<String, Vec<u8>>, SubscriptionStoreError> {
    let mut cache = BTreeMap::new();
    let cache_dir = qx_rule_cache_dir(directory);
    let entries = match fs::read_dir(&cache_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(cache),
        Err(_) => return Err(SubscriptionStoreError::StoredSourceUnavailable),
    };
    for entry in entries {
        let entry = entry.map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !name.ends_with(".qxrules") {
            continue;
        }
        let path = entry.path();
        if let Ok(meta) = fs::symlink_metadata(&path)
            && meta.is_file()
            && !meta.file_type().is_symlink()
        {
            let bytes =
                fs::read(&path).map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
            cache.insert(name, bytes);
        }
    }
    Ok(cache)
}

/// Mutations run against a private copy, so a failed multi-field write never
/// exposes a partially saved configuration in the live store.
pub(crate) struct SourceStoreTransaction {
    staged: tempfile::TempDir,
    before: SubscriptionStoreSnapshot,
}

impl SourceStoreTransaction {
    pub(crate) fn begin(directory: &Path) -> Result<Self, SubscriptionStoreError> {
        let before = SubscriptionStoreSnapshot::capture(directory)?;
        let mut builder = tempfile::Builder::new();
        builder.prefix("manis-source-transaction-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let staged = builder
            .tempdir()
            .map_err(|_| SubscriptionStoreError::StoreUnavailable)?;
        let doc = crate::config_jsonc::load(directory)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
        crate::config_jsonc::save(staged.path(), &doc)
            .map_err(|_| SubscriptionStoreError::StoreUnavailable)?;
        let local_doc = crate::local_state::load(directory)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
        crate::local_state::save(staged.path(), &local_doc)
            .map_err(|_| SubscriptionStoreError::StoreUnavailable)?;
        let staged_cache = qx_rule_cache_dir(staged.path());
        for (name, bytes) in &before.rule_cache {
            manis_profile::write_private_atomic(&staged_cache, name, bytes)
                .map_err(|_| SubscriptionStoreError::StoreUnavailable)?;
        }
        Ok(Self { staged, before })
    }

    pub(crate) fn directory(&self) -> &Path {
        self.staged.path()
    }

    pub(crate) fn changes(&self) -> Result<SourceStoreChanges, SubscriptionStoreError> {
        let after = SubscriptionStoreSnapshot::capture(self.staged.path())?;
        let keys: BTreeSet<&String> = self
            .before
            .fields
            .keys()
            .chain(after.fields.keys())
            .collect();
        let field_changes = keys
            .into_iter()
            .filter(|key| self.before.fields.get(*key) != after.fields.get(*key))
            .map(|key| FieldChange {
                key: key.clone(),
                before: self.before.fields.get(key).cloned(),
                after: after.fields.get(key).cloned(),
            })
            .collect();
        let local_keys: BTreeSet<&String> = self
            .before
            .local_fields
            .keys()
            .chain(after.local_fields.keys())
            .collect();
        let local_field_changes = local_keys
            .into_iter()
            .filter(|key| self.before.local_fields.get(*key) != after.local_fields.get(*key))
            .map(|key| FieldChange {
                key: key.clone(),
                before: self.before.local_fields.get(key).cloned(),
                after: after.local_fields.get(key).cloned(),
            })
            .collect();
        let cache_names: BTreeSet<&String> = self
            .before
            .rule_cache
            .keys()
            .chain(after.rule_cache.keys())
            .collect();
        let cache_changes = cache_names
            .into_iter()
            .filter(|name| self.before.rule_cache.get(*name) != after.rule_cache.get(*name))
            .map(|name| CacheChange {
                name: name.clone(),
                before: self.before.rule_cache.get(name).cloned(),
                after: after.rule_cache.get(name).cloned(),
            })
            .collect();
        Ok(SourceStoreChanges {
            field_changes,
            installed_fields: 0,
            local_field_changes,
            installed_local_fields: 0,
            cache_changes,
            installed_cache: 0,
        })
    }
}

struct FieldChange {
    key: String,
    before: Option<Value>,
    after: Option<Value>,
}

struct CacheChange {
    name: String,
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
}

pub(crate) struct SourceStoreChanges {
    field_changes: Vec<FieldChange>,
    installed_fields: usize,
    local_field_changes: Vec<FieldChange>,
    installed_local_fields: usize,
    cache_changes: Vec<CacheChange>,
    installed_cache: usize,
}

impl SourceStoreChanges {
    pub(crate) fn install(&mut self, directory: &Path) -> Result<(), SubscriptionStoreError> {
        let current = crate::config_jsonc::read_json_object(directory)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
        for change in &self.field_changes {
            if current.get(&change.key) != change.before.as_ref() {
                return Err(SubscriptionStoreError::StoreUnavailable);
            }
        }
        let current_local = crate::local_state::read_json_object(directory)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
        for change in &self.local_field_changes {
            if current_local.get(&change.key) != change.before.as_ref() {
                return Err(SubscriptionStoreError::StoreUnavailable);
            }
        }
        let cache_dir = qx_rule_cache_dir(directory);
        for change in &self.cache_changes {
            self.installed_cache += 1;
            match &change.after {
                Some(bytes) => {
                    manis_profile::write_private_atomic(&cache_dir, &change.name, bytes)
                        .map_err(|_| SubscriptionStoreError::StoreUnavailable)?;
                }
                None => {
                    let _ = fs::remove_file(cache_dir.join(&change.name));
                }
            }
        }
        for change in &self.field_changes {
            self.installed_fields += 1;
            if !crate::config_jsonc::replace_field_if_unchanged(
                directory,
                &change.key,
                change.before.as_ref(),
                change.after.as_ref(),
            )
            .map_err(|_| SubscriptionStoreError::StoreUnavailable)?
            {
                return Err(SubscriptionStoreError::StoreUnavailable);
            }
        }
        for change in &self.local_field_changes {
            self.installed_local_fields += 1;
            if !crate::local_state::replace_field_if_unchanged(
                directory,
                &change.key,
                change.before.as_ref(),
                change.after.as_ref(),
            )
            .map_err(|_| SubscriptionStoreError::StoreUnavailable)?
            {
                return Err(SubscriptionStoreError::StoreUnavailable);
            }
        }
        Ok(())
    }

    pub(crate) fn rollback(&self, directory: &Path) -> Result<(), SubscriptionStoreError> {
        let mut result = Ok(());
        for change in self
            .local_field_changes
            .iter()
            .take(self.installed_local_fields)
            .rev()
        {
            let restored = (|| -> Result<(), SubscriptionStoreError> {
                if crate::local_state::replace_field_if_unchanged(
                    directory,
                    &change.key,
                    change.after.as_ref(),
                    change.before.as_ref(),
                )
                .map_err(|_| SubscriptionStoreError::StoreUnavailable)?
                {
                    return Ok(());
                }
                let current = crate::local_state::read_json_object(directory)
                    .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
                if current.get(&change.key) == change.before.as_ref() {
                    Ok(())
                } else {
                    Err(SubscriptionStoreError::StoreUnavailable)
                }
            })();
            if let Err(error) = restored {
                result = Err(error);
            }
        }
        for change in self.field_changes.iter().take(self.installed_fields).rev() {
            let restored = (|| -> Result<(), SubscriptionStoreError> {
                if crate::config_jsonc::replace_field_if_unchanged(
                    directory,
                    &change.key,
                    change.after.as_ref(),
                    change.before.as_ref(),
                )
                .map_err(|_| SubscriptionStoreError::StoreUnavailable)?
                {
                    return Ok(());
                }
                let current = crate::config_jsonc::read_json_object(directory)
                    .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
                if current.get(&change.key) == change.before.as_ref() {
                    Ok(())
                } else {
                    Err(SubscriptionStoreError::StoreUnavailable)
                }
            })();
            if let Err(error) = restored {
                result = Err(error);
            }
        }
        let cache_dir = qx_rule_cache_dir(directory);
        for change in self.cache_changes.iter().take(self.installed_cache).rev() {
            match &change.before {
                Some(bytes) => {
                    if manis_profile::write_private_atomic(&cache_dir, &change.name, bytes).is_err()
                    {
                        result = Err(SubscriptionStoreError::StoreUnavailable);
                    }
                }
                None => {
                    let _ = fs::remove_file(cache_dir.join(&change.name));
                }
            }
        }
        result
    }
}

#[cfg(test)]
mod transaction_tests {
    use std::fs;
    use std::path::PathBuf;

    use manis_core::RoutingMode;

    use crate::localization::{
        LanguagePreference, load_language_preference_in, save_language_preference_in,
    };
    use crate::mihomo::{load_routing_mode_in, save_routing_mode_in};

    use super::*;

    fn store(name: &str) -> PathBuf {
        let prefix = format!("manis-store-{name}-");
        let mut builder = tempfile::Builder::new();
        builder.prefix(&prefix);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        builder.tempdir().expect("temp store").keep()
    }

    #[test]
    fn rollback_only_restores_installed_changes() {
        let store = store("rollback");
        save_routing_mode_in(&store, RoutingMode::Rule).unwrap();
        save_language_preference_in(&store, LanguagePreference::SimplifiedChinese).unwrap();

        let staged = SourceStoreTransaction::begin(&store).unwrap();
        save_routing_mode_in(staged.directory(), RoutingMode::Global).unwrap();
        let mut changes = staged.changes().unwrap();

        // Concurrent unrelated preference change must survive install & rollback.
        save_language_preference_in(&store, LanguagePreference::English).unwrap();

        changes.install(&store).unwrap();
        assert_eq!(load_routing_mode_in(&store).unwrap(), RoutingMode::Global);
        assert_eq!(
            load_language_preference_in(&store).unwrap(),
            LanguagePreference::English
        );

        changes.rollback(&store).unwrap();
        assert_eq!(load_routing_mode_in(&store).unwrap(), RoutingMode::Rule);
        assert_eq!(
            load_language_preference_in(&store).unwrap(),
            LanguagePreference::English
        );
        fs::remove_dir_all(store).unwrap();
    }

    #[test]
    fn commit_rejects_a_concurrent_change_to_the_same_field() {
        let store = store("conflict");
        save_routing_mode_in(&store, RoutingMode::Rule).unwrap();
        let staged = SourceStoreTransaction::begin(&store).unwrap();
        save_routing_mode_in(staged.directory(), RoutingMode::Global).unwrap();
        let mut changes = staged.changes().unwrap();

        save_routing_mode_in(&store, RoutingMode::Direct).unwrap();
        assert!(changes.install(&store).is_err());
        changes.rollback(&store).unwrap();
        assert_eq!(load_routing_mode_in(&store).unwrap(), RoutingMode::Direct);
        fs::remove_dir_all(store).unwrap();
    }

    #[test]
    fn rollback_reports_conflicts_and_still_restores_other_fields() {
        let store = store("rollback-conflict");
        save_routing_mode_in(&store, RoutingMode::Rule).unwrap();
        save_language_preference_in(&store, LanguagePreference::FollowSystem).unwrap();
        let staged = SourceStoreTransaction::begin(&store).unwrap();
        save_routing_mode_in(staged.directory(), RoutingMode::Global).unwrap();
        save_language_preference_in(staged.directory(), LanguagePreference::SimplifiedChinese)
            .unwrap();
        let mut changes = staged.changes().unwrap();
        changes.install(&store).unwrap();

        save_language_preference_in(&store, LanguagePreference::English).unwrap();
        assert!(changes.rollback(&store).is_err());
        assert_eq!(load_routing_mode_in(&store).unwrap(), RoutingMode::Rule);
        assert_eq!(
            load_language_preference_in(&store).unwrap(),
            LanguagePreference::English
        );
        fs::remove_dir_all(store).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn staged_transaction_directory_and_config_are_private() {
        use std::os::unix::fs::PermissionsExt as _;

        let store = store("private");
        save_routing_mode_in(&store, RoutingMode::Rule).unwrap();
        let staged = SourceStoreTransaction::begin(&store).unwrap();
        let path = staged.directory().to_path_buf();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(path.join(crate::config_jsonc::CONFIG_FILE_NAME))
                .unwrap()
                .permissions()
                .mode()
                & 0o077,
            0
        );
        drop(staged);
        assert!(!path.exists());
        fs::remove_dir_all(store).unwrap();
    }
}
