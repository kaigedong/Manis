use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use crate::config_jsonc::RuleSourceRecord;

use super::{
    LEGACY_GENERATED_PROXY_GROUP_NAME, LoadError, MANIS_GLOBAL_GROUP_NAME,
    MAX_QX_RULE_SOURCE_CONTENT_BYTES, Name, PolicyRef, Profile, QX_RULE_SOURCE_PREFIX, QxRuleList,
    RemoteSourceRefreshInterval, Rule, SaveQxRuleSourceOutcome, SecretUrl, StoredQxRuleSource,
    SubscriptionStoreError, current_unix_secs, next_stored_source_id,
    normalize_qx_rule_source_name, require_clean_absolute_store, valid_stored_id,
    validate_subscription_source_name,
};

const QX_RULE_CACHE_DIR_NAME: &str = "qx-rule-cache";

pub(crate) fn qx_rule_cache_dir(directory: &Path) -> PathBuf {
    if crate::brand::config_dir().as_deref() == Some(directory) {
        crate::brand::data_dir().map_or_else(
            || directory.join(QX_RULE_CACHE_DIR_NAME),
            |data_dir| data_dir.join(QX_RULE_CACHE_DIR_NAME),
        )
    } else {
        directory.join(QX_RULE_CACHE_DIR_NAME)
    }
}

pub(crate) fn write_qx_rule_cache(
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
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(SubscriptionStoreError::StoredSourceUnavailable),
    };
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_QX_RULE_SOURCE_CONTENT_BYTES as u64
    {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options
        .open(&path)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let mut bytes = Vec::new();
    file.take(MAX_QX_RULE_SOURCE_CONTENT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    if bytes.len() > MAX_QX_RULE_SOURCE_CONTENT_BYTES {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)
}

fn remove_qx_rule_cache(directory: &Path, id: &str) {
    if valid_stored_id(id, QX_RULE_SOURCE_PREFIX) {
        let path = qx_rule_cache_dir(directory).join(format!("{id}.qxrules"));
        let _ = fs::remove_file(path);
    }
}

#[cfg(test)]
pub(crate) fn save_qx_rule_source_in(
    directory: &Path,
    url_input: &str,
    target_policy: &str,
    content: &str,
) -> Result<SaveQxRuleSourceOutcome, SubscriptionStoreError> {
    save_named_qx_rule_source_in(directory, url_input, "", target_policy, content)
}

pub(crate) fn save_named_qx_rule_source_in(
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
    let record = RuleSourceRecord {
        id: id.clone(),
        name: name.clone(),
        url: url_input.to_owned(),
        target: target_policy.as_str().to_owned(),
        enabled: true,
        refresh: Some(RemoteSourceRefreshInterval::Manual.key().to_owned()),
        content: None,
        last_success: Some(last_successful_update_unix_secs),
    };
    upsert_rule_source_record(directory, record)?;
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

pub(crate) fn load_qx_rule_sources_in(
    directory: &Path,
) -> Result<Vec<StoredQxRuleSource>, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let doc = crate::config_jsonc::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let mut sources = Vec::with_capacity(doc.rule_sources.len());
    for record in doc.rule_sources {
        sources.push(decode_qx_rule_record(directory, &record)?);
    }
    sources.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(sources)
}

pub(crate) fn remove_qx_rule_source_in(
    directory: &Path,
    id: &str,
) -> Result<(), SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    if !valid_stored_id(id, QX_RULE_SOURCE_PREFIX) {
        return Err(SubscriptionStoreError::StoreUnavailable);
    }
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            doc.rule_sources.retain(|src| src.id != id);
            Ok(())
        },
    )?;
    remove_qx_rule_cache(directory, id);
    Ok(())
}

pub(crate) fn update_qx_rule_source_refresh_interval_in(
    directory: &Path,
    id: &str,
    refresh_interval: RemoteSourceRefreshInterval,
) -> Result<StoredQxRuleSource, SubscriptionStoreError> {
    let mut record = find_rule_source_record_by_id(directory, id)?;
    record.refresh = Some(refresh_interval.key().to_owned());
    let stored = decode_qx_rule_record(directory, &record)
        .map_err(|_| SubscriptionStoreError::InvalidSource)?;
    upsert_rule_source_record(directory, record)?;
    Ok(stored)
}

pub(crate) fn update_qx_rule_source_name_in(
    directory: &Path,
    id: &str,
    name: &str,
) -> Result<StoredQxRuleSource, SubscriptionStoreError> {
    let mut record = find_rule_source_record_by_id(directory, id)?;
    record.name = normalize_qx_rule_source_name(name)?;
    let stored = decode_qx_rule_record(directory, &record)
        .map_err(|_| SubscriptionStoreError::InvalidSource)?;
    upsert_rule_source_record(directory, record)?;
    Ok(stored)
}

pub(crate) fn update_qx_rule_source_target_in(
    directory: &Path,
    id: &str,
    target_policy: &str,
) -> Result<StoredQxRuleSource, SubscriptionStoreError> {
    let target_policy =
        Name::parse(target_policy).map_err(|_| SubscriptionStoreError::InvalidSource)?;
    let mut record = find_rule_source_record_by_id(directory, id)?;
    target_policy.as_str().clone_into(&mut record.target);
    let stored = decode_qx_rule_record(directory, &record)
        .map_err(|_| SubscriptionStoreError::InvalidSource)?;
    upsert_rule_source_record(directory, record)?;
    Ok(stored)
}

pub(crate) fn update_qx_rule_source_enabled_in(
    directory: &Path,
    id: &str,
    enabled: bool,
) -> Result<StoredQxRuleSource, SubscriptionStoreError> {
    let mut record = find_rule_source_record_by_id(directory, id)?;
    record.enabled = enabled;
    let stored = decode_qx_rule_record(directory, &record)
        .map_err(|_| SubscriptionStoreError::InvalidSource)?;
    upsert_rule_source_record(directory, record)?;
    Ok(stored)
}

#[expect(
    clippy::too_many_arguments,
    reason = "Atomic update of all QX rule source fields"
)]
pub(crate) fn replace_qx_rule_source_definition_in(
    directory: &Path,
    id: &str,
    name: &str,
    url_input: &str,
    target_policy: &str,
    content: &str,
    refresh_interval: RemoteSourceRefreshInterval,
    last_successful_update_unix_secs: u64,
) -> Result<StoredQxRuleSource, SubscriptionStoreError> {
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
    record.last_success = Some(last_successful_update_unix_secs);
    let stored = decode_qx_rule_record(directory, &record)
        .map_err(|_| SubscriptionStoreError::InvalidSource)?;
    upsert_rule_source_record(directory, record)?;
    Ok(stored)
}

pub(crate) fn replace_qx_rule_source_content_in(
    directory: &Path,
    id: &str,
    content: &str,
    last_successful_update_unix_secs: u64,
) -> Result<StoredQxRuleSource, SubscriptionStoreError> {
    let mut record = find_rule_source_record_by_id(directory, id)?;
    validate_qx_rule_source_content(content)?;
    write_qx_rule_cache(directory, id, content)?;
    record.content = None;
    record.last_success = Some(last_successful_update_unix_secs);
    let stored = decode_qx_rule_record(directory, &record)
        .map_err(|_| SubscriptionStoreError::InvalidSource)?;
    upsert_rule_source_record(directory, record)?;
    Ok(stored)
}

pub(crate) fn apply_qx_rule_sources(
    profile: &mut Profile,
    sources: &[StoredQxRuleSource],
) -> Result<(), LoadError> {
    let has_user_named_proxy = profile
        .groups
        .iter()
        .any(|group| group.name.as_str() == LEGACY_GENERATED_PROXY_GROUP_NAME);
    let legacy_proxy_target = (!has_user_named_proxy)
        .then(|| {
            profile
                .groups
                .iter()
                .find(|group| group.name.as_str() != MANIS_GLOBAL_GROUP_NAME)
                .or_else(|| profile.groups.first())
                .map(|group| PolicyRef::Group(group.name.clone()))
        })
        .flatten();
    let mut imported_rules = Vec::new();
    for source in sources {
        if !source.enabled {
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
    let insert_at = profile
        .rules
        .iter()
        .position(|rule| matches!(rule, Rule::Match { .. }))
        .unwrap_or(profile.rules.len());
    profile.rules.splice(insert_at..insert_at, imported_rules);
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
) -> Result<RuleSourceRecord, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    if !valid_stored_id(id, QX_RULE_SOURCE_PREFIX) {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    let doc = crate::config_jsonc::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    doc.rule_sources
        .into_iter()
        .find(|src| src.id == id)
        .ok_or(SubscriptionStoreError::StoredSourceUnavailable)
}

fn upsert_rule_source_record(
    directory: &Path,
    record: RuleSourceRecord,
) -> Result<(), SubscriptionStoreError> {
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            if let Some(slot) = doc.rule_sources.iter_mut().find(|s| s.id == record.id) {
                *slot = record;
            } else {
                doc.rule_sources.push(record);
            }
            doc.rule_sources.sort_by(|a, b| a.id.cmp(&b.id));
            Ok(())
        },
    )
}

fn decode_qx_rule_record(
    directory: &Path,
    record: &RuleSourceRecord,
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
    let content = match read_qx_rule_cache(directory, &record.id)? {
        Some(cached) => cached,
        None => record
            .content
            .as_deref()
            .filter(|text| !text.is_empty() && *text != "<re-downloaded on import>")
            .map(str::to_owned)
            .ok_or(SubscriptionStoreError::StoredSourceUnavailable)?,
    };
    let (rule_count, diagnostic_count) = validate_qx_rule_source_content(&content)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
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
        last_successful_update_unix_secs: record.last_success.unwrap_or_default(),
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
