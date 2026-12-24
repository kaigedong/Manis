use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde_json::{Map, Value};

use super::{SubscriptionStoreError, qx_rule_cache_dir};

#[derive(Clone)]
pub struct SubscriptionStoreSnapshot {
    fields: Map<String, Value>,
    local_fields: Map<String, Value>,
    rule_cache: BTreeMap<String, Vec<u8>>,
}

impl SubscriptionStoreSnapshot {
    pub fn capture(directory: &Path) -> Result<Self, SubscriptionStoreError> {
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
pub struct SourceStoreTransaction {
    staged: tempfile::TempDir,
    before: SubscriptionStoreSnapshot,
}

impl SourceStoreTransaction {
    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn begin(directory: &Path) -> Result<Self, SubscriptionStoreError> {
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

    #[must_use]
    pub fn directory(&self) -> &Path {
        self.staged.path()
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn changes(&self) -> Result<SourceStoreChanges, SubscriptionStoreError> {
        let after = SubscriptionStoreSnapshot::capture(self.staged.path())?;
        let mut field_changes = diff_json_objects(
            JsonStoreKind::ConfigJsonc,
            &self.before.fields,
            &after.fields,
        );
        field_changes.extend(diff_json_objects(
            JsonStoreKind::LocalState,
            &self.before.local_fields,
            &after.local_fields,
        ));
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
            cache_changes,
            installed_cache: 0,
        })
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum JsonStoreKind {
    ConfigJsonc,
    LocalState,
}

impl JsonStoreKind {
    fn read_object(self, directory: &Path) -> Result<Map<String, Value>, SubscriptionStoreError> {
        match self {
            Self::ConfigJsonc => crate::config_jsonc::read_json_object(directory)
                .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable),
            Self::LocalState => crate::local_state::read_json_object(directory)
                .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable),
        }
    }

    fn replace_field_if_unchanged(
        self,
        directory: &Path,
        key: &str,
        expected: Option<&Value>,
        replacement: Option<&Value>,
    ) -> Result<bool, SubscriptionStoreError> {
        match self {
            Self::ConfigJsonc => crate::config_jsonc::replace_field_if_unchanged(
                directory,
                key,
                expected,
                replacement,
            )
            .map_err(|_| SubscriptionStoreError::StoreUnavailable),
            Self::LocalState => crate::local_state::replace_field_if_unchanged(
                directory,
                key,
                expected,
                replacement,
            )
            .map_err(|_| SubscriptionStoreError::StoreUnavailable),
        }
    }
}

fn diff_json_objects(
    store: JsonStoreKind,
    before: &Map<String, Value>,
    after: &Map<String, Value>,
) -> Vec<FieldChange> {
    let keys: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    keys.into_iter()
        .filter(|key| before.get(*key) != after.get(*key))
        .map(|key| FieldChange {
            store,
            key: key.clone(),
            before: before.get(key).cloned(),
            after: after.get(key).cloned(),
        })
        .collect()
}

struct FieldChange {
    store: JsonStoreKind,
    key: String,
    before: Option<Value>,
    after: Option<Value>,
}

struct CacheChange {
    name: String,
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
}

pub struct SourceStoreChanges {
    field_changes: Vec<FieldChange>,
    installed_fields: usize,
    cache_changes: Vec<CacheChange>,
    installed_cache: usize,
}

impl SourceStoreChanges {
    pub fn install(&mut self, directory: &Path) -> Result<(), SubscriptionStoreError> {
        let current_config = JsonStoreKind::ConfigJsonc.read_object(directory)?;
        let current_local = JsonStoreKind::LocalState.read_object(directory)?;
        for change in &self.field_changes {
            let current = match change.store {
                JsonStoreKind::ConfigJsonc => &current_config,
                JsonStoreKind::LocalState => &current_local,
            };
            if current.get(&change.key) != change.before.as_ref() {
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
            if !change.store.replace_field_if_unchanged(
                directory,
                &change.key,
                change.before.as_ref(),
                change.after.as_ref(),
            )? {
                return Err(SubscriptionStoreError::StoreUnavailable);
            }
        }
        Ok(())
    }

    pub fn rollback(&self, directory: &Path) -> Result<(), SubscriptionStoreError> {
        let mut result = Ok(());
        for change in self.field_changes.iter().take(self.installed_fields).rev() {
            let restored = (|| -> Result<(), SubscriptionStoreError> {
                if change.store.replace_field_if_unchanged(
                    directory,
                    &change.key,
                    change.after.as_ref(),
                    change.before.as_ref(),
                )? {
                    return Ok(());
                }
                let current = change.store.read_object(directory)?;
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
