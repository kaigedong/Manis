use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::config_jsonc::RuleGroupEntry;
use crate::diagnostics::{LogLevel, record_event};
use crate::private_io::{self, PermissionPolicy};

struct RemoteRuleRecord {
    id: String,
    name: Option<String>,
    url: String,
    target: String,
    enabled: bool,
    refresh: Option<String>,
    content: Option<String>,
}

impl RemoteRuleRecord {
    fn from_entry(entry: RuleGroupEntry) -> Option<Self> {
        match entry {
            RuleGroupEntry::Remote {
                id,
                name,
                url,
                target,
                enabled,
                refresh,
                content,
            } => Some(Self {
                id,
                name,
                url,
                target,
                enabled,
                refresh,
                content,
            }),
            RuleGroupEntry::Manual { .. } | RuleGroupEntry::Local { .. } => None,
        }
    }

    fn into_entry(self) -> RuleGroupEntry {
        RuleGroupEntry::Remote {
            id: self.id,
            name: self.name,
            url: self.url,
            target: self.target,
            enabled: self.enabled,
            refresh: self.refresh,
            content: self.content,
        }
    }
}

use super::{
    LEGACY_GENERATED_PROXY_GROUP_NAME, LoadError, MAX_QX_RULE_SOURCE_CONTENT_BYTES, Name,
    PolicyRef, Profile, QX_RULE_SOURCE_PREFIX, QxRuleList, RemoteSourceRefreshInterval,
    SaveQxRuleSourceOutcome, SecretUrl, StoredQxRuleSource, SubscriptionStoreError,
    current_unix_secs, next_stored_source_id, normalize_qx_rule_source_name,
    require_clean_absolute_store, valid_stored_id, validate_subscription_source_name,
};

const QX_RULE_CACHE_DIR_NAME: &str = "qx-rule-cache";

#[must_use]
pub fn qx_rule_cache_dir(directory: &Path) -> PathBuf {
    crate::brand::data_subdir_for_config(directory, QX_RULE_CACHE_DIR_NAME)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn write_qx_rule_cache(
    directory: &Path,
    id: &str,
    content: &str,
) -> Result<(), SubscriptionStoreError> {
    if !valid_stored_id(id, QX_RULE_SOURCE_PREFIX) {
        return Err(SubscriptionStoreError::InvalidSource);
    }
    let cache_dir = qx_rule_cache_dir(directory);
    manis_profile::write_private_atomic(&cache_dir, &format!("{id}.qxrules"), content.as_bytes())
        .map(|_| ())
        .map_err(|_| SubscriptionStoreError::StoreUnavailable)
}

fn read_qx_rule_cache(
    directory: &Path,
    id: &str,
) -> Result<Option<String>, SubscriptionStoreError> {
    if !valid_stored_id(id, QX_RULE_SOURCE_PREFIX) {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    let path = qx_rule_cache_dir(directory).join(format!("{id}.qxrules"));
    private_io::read_private_text(
        &path,
        MAX_QX_RULE_SOURCE_CONTENT_BYTES as u64,
        PermissionPolicy::StrictPrivate,
    )
    .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)
}

fn remove_qx_rule_cache(directory: &Path, id: &str) {
    if valid_stored_id(id, QX_RULE_SOURCE_PREFIX) {
        let path = qx_rule_cache_dir(directory).join(format!("{id}.qxrules"));
        let _ = fs::remove_file(path);
    }
}

#[cfg(any(test, feature = "snapshot-fixtures"))]
/// Saves a remote QX rule source with an automatically derived display name.
///
/// # Errors
///
/// Returns [`SubscriptionStoreError`] if validation or persistence fails.
pub fn save_qx_rule_source_in(
    directory: &Path,
    url_input: &str,
    target_policy: &str,
    content: &str,
) -> Result<SaveQxRuleSourceOutcome, SubscriptionStoreError> {
    save_named_qx_rule_source_in(directory, url_input, "", target_policy, content)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn save_named_qx_rule_source_in(
    directory: &Path,
    url_input: &str,
    name: &str,
    target_policy: &str,
    content: &str,
) -> Result<SaveQxRuleSourceOutcome, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let source = SecretUrl::parse_https(url_input)
        .map_err(|_error| SubscriptionStoreError::InvalidSource)?;
    let name = normalize_qx_rule_source_name(name)?;
    let target_policy =
        Name::parse(target_policy).map_err(|_error| SubscriptionStoreError::InvalidSource)?;
    let (rule_count, diagnostic_count) = validate_qx_rule_source_content(content)?;
    if let Some(existing) = load_qx_rule_sources_in(directory)?
        .into_iter()
        .find(|stored| stored.source == source)
    {
        return Ok(SaveQxRuleSourceOutcome::Existing(existing));
    }
    let id = next_stored_source_id(QX_RULE_SOURCE_PREFIX);
    let last_successful_update_unix_secs = current_unix_secs();
    write_qx_rule_cache(directory, &id, content)?;
    let record = RemoteRuleRecord {
        id: id.clone(),
        name: name.clone(),
        url: url_input.to_owned(),
        target: target_policy.as_str().to_owned(),
        enabled: true,
        refresh: Some(RemoteSourceRefreshInterval::Manual.key().to_owned()),
        content: None,
    };
    upsert_rule_source_record(directory, record)?;
    save_rule_last_success(directory, &id, Some(last_successful_update_unix_secs))?;
    Ok(SaveQxRuleSourceOutcome::Created(StoredQxRuleSource {
        id,
        name,
        source,
        enabled: true,
        target_policy,
        content: content.to_owned(),
        rule_count,
        diagnostic_count,
        refresh_interval: RemoteSourceRefreshInterval::Manual,
        last_successful_update_unix_secs,
    }))
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn load_qx_rule_sources_in(
    directory: &Path,
) -> Result<Vec<StoredQxRuleSource>, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let doc = crate::config_jsonc::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let last_success_map = crate::local_state::load(directory)
        .map(|state| state.rule_last_success)
        .unwrap_or_default();
    let mut sources = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in doc.rules {
        let Some(record) = RemoteRuleRecord::from_entry(entry) else {
            continue;
        };
        if !seen.insert(record.id.clone()) {
            return Err(SubscriptionStoreError::StoredSourceUnavailable);
        }
        let last_success = last_success_map
            .get(&record.id)
            .copied()
            .unwrap_or_default();
        sources.push(decode_qx_rule_record(directory, &record, last_success)?);
    }
    sources.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(sources)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn remove_qx_rule_source_in(directory: &Path, id: &str) -> Result<(), SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    if !valid_stored_id(id, QX_RULE_SOURCE_PREFIX) {
        return Err(SubscriptionStoreError::StoreUnavailable);
    }
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            doc.rules
                .retain(|entry| !matches!(entry, RuleGroupEntry::Remote { id: existing, .. } if existing == id));
            Ok(())
        },
    )?;
    remove_qx_rule_cache(directory, id);
    let _ = save_rule_last_success(directory, id, None);
    Ok(())
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn update_qx_rule_source_refresh_interval_in(
    directory: &Path,
    id: &str,
    refresh_interval: RemoteSourceRefreshInterval,
) -> Result<StoredQxRuleSource, SubscriptionStoreError> {
    let mut record = find_rule_source_record_by_id(directory, id)?;
    record.refresh = Some(refresh_interval.key().to_owned());
    let last_success = load_rule_last_success(directory, id);
    let stored = decode_qx_rule_record(directory, &record, last_success)
        .map_err(|_| SubscriptionStoreError::InvalidSource)?;
    upsert_rule_source_record(directory, record)?;
    Ok(stored)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn update_qx_rule_source_name_in(
    directory: &Path,
    id: &str,
    name: &str,
) -> Result<StoredQxRuleSource, SubscriptionStoreError> {
    let mut record = find_rule_source_record_by_id(directory, id)?;
    record.name = normalize_qx_rule_source_name(name)?;
    let last_success = load_rule_last_success(directory, id);
    let stored = decode_qx_rule_record(directory, &record, last_success)
        .map_err(|_| SubscriptionStoreError::InvalidSource)?;
    upsert_rule_source_record(directory, record)?;
    Ok(stored)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn update_qx_rule_source_target_in(
    directory: &Path,
    id: &str,
    target_policy: &str,
) -> Result<StoredQxRuleSource, SubscriptionStoreError> {
    let target_policy =
        Name::parse(target_policy).map_err(|_| SubscriptionStoreError::InvalidSource)?;
    let mut record = find_rule_source_record_by_id(directory, id)?;
    target_policy.as_str().clone_into(&mut record.target);
    let last_success = load_rule_last_success(directory, id);
    let stored = decode_qx_rule_record(directory, &record, last_success)
        .map_err(|_| SubscriptionStoreError::InvalidSource)?;
    upsert_rule_source_record(directory, record)?;
    Ok(stored)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn update_qx_rule_source_enabled_in(
    directory: &Path,
    id: &str,
    enabled: bool,
) -> Result<StoredQxRuleSource, SubscriptionStoreError> {
    let mut record = find_rule_source_record_by_id(directory, id)?;
    record.enabled = enabled;
    let last_success = load_rule_last_success(directory, id);
    let stored = decode_qx_rule_record(directory, &record, last_success)
        .map_err(|_| SubscriptionStoreError::InvalidSource)?;
    upsert_rule_source_record(directory, record)?;
    Ok(stored)
}

#[derive(Clone, Copy)]
pub struct QxRuleSourceDefinitionUpdate<'a> {
    pub name: &'a str,
    pub url_input: &'a str,
    pub target_policy: &'a str,
    pub content: &'a str,
    pub refresh_interval: RemoteSourceRefreshInterval,
    pub last_successful_update_unix_secs: u64,
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn replace_qx_rule_source_definition_in(
    directory: &Path,
    id: &str,
    update: QxRuleSourceDefinitionUpdate<'_>,
) -> Result<StoredQxRuleSource, SubscriptionStoreError> {
    let QxRuleSourceDefinitionUpdate {
        name,
        url_input,
        target_policy,
        content,
        refresh_interval,
        last_successful_update_unix_secs,
    } = update;
    require_clean_absolute_store(directory)?;
    let source =
        SecretUrl::parse_https(url_input).map_err(|_| SubscriptionStoreError::InvalidSource)?;
    if load_qx_rule_sources_in(directory)?
        .into_iter()
        .any(|stored| stored.id != id && stored.source == source)
    {
        return Err(SubscriptionStoreError::InvalidSource);
    }
    let mut record = find_rule_source_record_by_id(directory, id)?;
    let validated_name = normalize_qx_rule_source_name(name)?;
    let validated_target =
        Name::parse(target_policy).map_err(|_| SubscriptionStoreError::InvalidSource)?;
    validate_qx_rule_source_content(content)?;
    write_qx_rule_cache(directory, id, content)?;
    url_input.clone_into(&mut record.url);
    record.name = validated_name;
    validated_target.as_str().clone_into(&mut record.target);
    record.refresh = Some(refresh_interval.key().to_owned());
    record.content = None;
    let stored = decode_qx_rule_record(directory, &record, last_successful_update_unix_secs)
        .map_err(|_| SubscriptionStoreError::InvalidSource)?;
    upsert_rule_source_record(directory, record)?;
    save_rule_last_success(directory, id, Some(last_successful_update_unix_secs))?;
    Ok(stored)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn replace_qx_rule_source_content_in(
    directory: &Path,
    id: &str,
    content: &str,
    last_successful_update_unix_secs: u64,
) -> Result<StoredQxRuleSource, SubscriptionStoreError> {
    let mut record = find_rule_source_record_by_id(directory, id)?;
    validate_qx_rule_source_content(content)?;
    write_qx_rule_cache(directory, id, content)?;
    let had_inline_content = record.content.take().is_some();
    let stored = decode_qx_rule_record(directory, &record, last_successful_update_unix_secs)
        .map_err(|_| SubscriptionStoreError::InvalidSource)?;
    if had_inline_content {
        upsert_rule_source_record(directory, record)?;
    }
    save_rule_last_success(directory, id, Some(last_successful_update_unix_secs))?;
    Ok(stored)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn apply_qx_rule_sources(
    profile: &mut Profile,
    sources: &[StoredQxRuleSource],
) -> Result<(), LoadError> {
    let legacy_proxy_target = manis_profile::legacy_proxy_target(profile);
    let mut imported_rules = Vec::new();
    for source in sources {
        if !source.enabled {
            continue;
        }
        if source.content.trim().is_empty() {
            record_event(
                LogLevel::Warn,
                "routing.qx_rule.cache_missing",
                format!("source={}; skipping until refreshed", source.id),
            );
            continue;
        }
        let target_policy =
            qx_rule_target_policy(&source.target_policy, legacy_proxy_target.as_ref());
        let parsed = QxRuleList::parse(&source.content);
        if parsed.rules.is_empty() {
            return Err(LoadError::Runtime(
                "已保存的 QX 规则源没有可导入规则".to_owned(),
            ));
        }
        let rules = parsed
            .to_profile_rules(|_source_policy| Some(target_policy.clone()))
            .map_err(|_error| LoadError::Runtime("无法映射 QX 规则策略".to_owned()))?;
        imported_rules.extend(rules);
    }
    if imported_rules.is_empty() {
        return Ok(());
    }
    manis_profile::insert_rules_before_match(profile, imported_rules);
    profile
        .validate()
        .map_err(|error| LoadError::Runtime(error.to_string()))
}

fn qx_rule_target_policy(
    target_policy: &Name,
    legacy_proxy_target: Option<&PolicyRef>,
) -> PolicyRef {
    match target_policy.as_str() {
        "DIRECT" => PolicyRef::Direct,
        "REJECT" => PolicyRef::Reject,
        LEGACY_GENERATED_PROXY_GROUP_NAME => legacy_proxy_target
            .cloned()
            .unwrap_or_else(|| PolicyRef::Group(target_policy.clone())),
        _ => PolicyRef::Group(target_policy.clone()),
    }
}

fn find_rule_source_record_by_id(
    directory: &Path,
    id: &str,
) -> Result<RemoteRuleRecord, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    if !valid_stored_id(id, QX_RULE_SOURCE_PREFIX) {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    let doc = crate::config_jsonc::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    doc.rules
        .into_iter()
        .filter_map(RemoteRuleRecord::from_entry)
        .find(|src| src.id == id)
        .ok_or(SubscriptionStoreError::StoredSourceUnavailable)
}

fn upsert_rule_source_record(
    directory: &Path,
    record: RemoteRuleRecord,
) -> Result<(), SubscriptionStoreError> {
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            if let Some(slot) = doc.rules.iter_mut().find(
                |entry| matches!(entry, RuleGroupEntry::Remote { id, .. } if *id == record.id),
            ) {
                *slot = record.into_entry();
            } else {
                doc.rules.push(record.into_entry());
            }
            Ok(())
        },
    )
}

fn load_rule_last_success(directory: &Path, id: &str) -> u64 {
    crate::local_state::load(directory)
        .ok()
        .and_then(|state| state.rule_last_success.get(id).copied())
        .unwrap_or_default()
}

fn save_rule_last_success(
    directory: &Path,
    id: &str,
    timestamp: Option<u64>,
) -> Result<(), SubscriptionStoreError> {
    crate::local_state::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |state| {
            match timestamp {
                Some(ts) if ts > 0 => {
                    state.rule_last_success.insert(id.to_owned(), ts);
                }
                _ => {
                    state.rule_last_success.remove(id);
                }
            }
            Ok(())
        },
    )
}

fn decode_qx_rule_record(
    directory: &Path,
    record: &RemoteRuleRecord,
    last_successful_update_unix_secs: u64,
) -> Result<StoredQxRuleSource, SubscriptionStoreError> {
    if !valid_stored_id(&record.id, QX_RULE_SOURCE_PREFIX) {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    let source = SecretUrl::parse_https(&record.url)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let name = match record.name.as_deref() {
        Some(raw) => Some(
            validate_subscription_source_name(raw)
                .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?,
        ),
        None => None,
    };
    let target_policy =
        Name::parse(&record.target).map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let refresh_interval = match record.refresh.as_deref() {
        Some(key) => RemoteSourceRefreshInterval::parse_key(key)
            .ok_or(SubscriptionStoreError::StoredSourceUnavailable)?,
        None => RemoteSourceRefreshInterval::default(),
    };
    let cached_content = match read_qx_rule_cache(directory, &record.id)? {
        Some(cached) => Some(cached),
        None => record
            .content
            .as_deref()
            .filter(|text| !text.is_empty() && *text != "<re-downloaded on import>")
            .map(str::to_owned),
    };
    let (content, rule_count, diagnostic_count) = match cached_content {
        Some(content) => {
            let (rule_count, diagnostic_count) = validate_qx_rule_source_content(&content)
                .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
            (content, rule_count, diagnostic_count)
        }
        // When `config.jsonc` is copied to another machine without `qx-rule-cache/`, allow the
        // source to load in a pending-cache state so the routing core can still start and refresh
        // the remote rules once connected.
        None => (String::new(), 0, 0),
    };
    Ok(StoredQxRuleSource {
        id: record.id.clone(),
        name,
        source,
        enabled: record.enabled,
        target_policy,
        content,
        rule_count,
        diagnostic_count,
        refresh_interval,
        last_successful_update_unix_secs,
    })
}

fn validate_qx_rule_source_content(
    content: &str,
) -> Result<(usize, usize), SubscriptionStoreError> {
    if content.is_empty() || content.len() > MAX_QX_RULE_SOURCE_CONTENT_BYTES {
        return Err(SubscriptionStoreError::InvalidSource);
    }
    let parsed = QxRuleList::parse(content);
    if parsed.rules.is_empty() {
        return Err(SubscriptionStoreError::InvalidSource);
    }
    Ok((parsed.rules.len(), parsed.diagnostics.len()))
}
