use crate::config_jsonc::SubscriptionRecord;

use super::{
    MAX_SUBSCRIPTION_PROXY_DNS_SERVERS, MAX_SUBSCRIPTION_SOURCE_NAME_BYTES, Path, PathBuf,
    ProxyDnsServer, RemoteSourceRefreshInterval, STORED_SUBSCRIPTION_PREFIX, SecretUrl,
    StoredSubscription, SubscriptionStoreError, brand, current_unix_secs, next_stored_source_id,
    require_clean_absolute_store, valid_stored_id,
};

pub(crate) fn imported_subscription_store_dir() -> Result<PathBuf, SubscriptionStoreError> {
    brand::config_dir().ok_or(SubscriptionStoreError::DataDirectoryUnavailable)
}

#[cfg(all(test, not(windows)))]
pub(crate) fn save_subscription_source_in(
    directory: &Path,
    input: &str,
) -> Result<StoredSubscription, SubscriptionStoreError> {
    let source = SecretUrl::parse_subscription(input)
        .map_err(|_error| SubscriptionStoreError::InvalidSource)?;
    let name = source
        .subscription_name()
        .unwrap_or_else(|| "Subscription".to_owned());
    save_subscription_source_with_options_in(
        directory,
        input,
        &name,
        RemoteSourceRefreshInterval::Manual,
        true,
    )
}

pub(crate) fn save_subscription_source_with_options_in(
    directory: &Path,
    input: &str,
    name: &str,
    refresh_interval: RemoteSourceRefreshInterval,
    enabled: bool,
) -> Result<StoredSubscription, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    validate_subscription_url_len(input)?;
    let source = SecretUrl::parse_subscription(input)
        .map_err(|_error| SubscriptionStoreError::InvalidSource)?;
    let name = validate_subscription_source_name(name)?;
    if let Some(existing) = load_subscription_sources_in(directory)?
        .into_iter()
        .find(|stored| stored.source == source)
    {
        return upsert_subscription_record(
            directory,
            SubscriptionRecord {
                id: existing.id,
                name,
                url: input.to_owned(),
                enabled,
                refresh: Some(refresh_interval.key().to_owned()),
                proxy_dns: existing
                    .proxy_server_nameservers
                    .iter()
                    .map(|dns| dns.as_str().to_owned())
                    .collect(),
                last_success: Some(existing.last_successful_update_unix_secs),
            },
        );
    }
    let id = next_stored_source_id(STORED_SUBSCRIPTION_PREFIX);
    let last_successful_update_unix_secs = current_unix_secs();
    upsert_subscription_record(
        directory,
        SubscriptionRecord {
            id,
            name,
            url: input.to_owned(),
            enabled,
            refresh: Some(refresh_interval.key().to_owned()),
            proxy_dns: Vec::new(),
            last_success: Some(last_successful_update_unix_secs),
        },
    )
}

pub(crate) fn update_subscription_source_in(
    directory: &Path,
    id: &str,
    input: &str,
    name: &str,
    refresh_interval: RemoteSourceRefreshInterval,
    enabled: bool,
) -> Result<StoredSubscription, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    validate_subscription_url_len(input)?;
    let existing = find_subscription_record_by_id(directory, id)?;
    let source = SecretUrl::parse_subscription(input)
        .map_err(|_error| SubscriptionStoreError::InvalidSource)?;
    if load_subscription_sources_in(directory)?
        .iter()
        .any(|stored| stored.id != id && stored.source == source)
    {
        return Err(SubscriptionStoreError::InvalidSource);
    }
    let existing_source = SecretUrl::parse_subscription(&existing.url)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let source_changed = existing_source != source;
    let validated_name = validate_subscription_source_name(name)?;
    upsert_subscription_record(
        directory,
        SubscriptionRecord {
            id: id.to_owned(),
            name: validated_name,
            url: input.to_owned(),
            enabled,
            refresh: Some(refresh_interval.key().to_owned()),
            proxy_dns: if source_changed {
                Vec::new()
            } else {
                existing.proxy_dns
            },
            last_success: if source_changed {
                Some(current_unix_secs())
            } else {
                existing.last_success
            },
        },
    )
}

pub(crate) fn update_subscription_source_enabled_in(
    directory: &Path,
    id: &str,
    enabled: bool,
) -> Result<StoredSubscription, SubscriptionStoreError> {
    let mut record = find_subscription_record_by_id(directory, id)?;
    record.enabled = enabled;
    upsert_subscription_record(directory, record)
}

#[cfg(all(test, not(windows)))]
pub(crate) fn update_subscription_source_refresh_interval_in(
    directory: &Path,
    id: &str,
    refresh_interval: RemoteSourceRefreshInterval,
) -> Result<StoredSubscription, SubscriptionStoreError> {
    let mut record = find_subscription_record_by_id(directory, id)?;
    record.refresh = Some(refresh_interval.key().to_owned());
    upsert_subscription_record(directory, record)
}

pub(crate) fn mark_subscription_source_update_success_in(
    directory: &Path,
    id: &str,
    last_successful_update_unix_secs: u64,
) -> Result<StoredSubscription, SubscriptionStoreError> {
    let mut record = find_subscription_record_by_id(directory, id)?;
    record.last_success = Some(last_successful_update_unix_secs);
    upsert_subscription_record(directory, record)
}

pub(crate) fn update_subscription_source_proxy_nameservers_in(
    directory: &Path,
    id: &str,
    proxy_server_nameservers: &[ProxyDnsServer],
) -> Result<StoredSubscription, SubscriptionStoreError> {
    if proxy_server_nameservers.len() > MAX_SUBSCRIPTION_PROXY_DNS_SERVERS {
        return Err(SubscriptionStoreError::InvalidSource);
    }
    let mut record = find_subscription_record_by_id(directory, id)?;
    record.proxy_dns = proxy_server_nameservers
        .iter()
        .map(|dns| dns.as_str().to_owned())
        .collect();
    upsert_subscription_record(directory, record)
}

pub(crate) fn remove_subscription_source_in(
    directory: &Path,
    id: &str,
) -> Result<(), SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    if !valid_subscription_source_id(id) {
        return Err(SubscriptionStoreError::StoreUnavailable);
    }
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            doc.subscriptions.retain(|sub| sub.id != id);
            Ok(())
        },
    )
}

pub(crate) fn load_subscription_sources_in(
    directory: &Path,
) -> Result<Vec<StoredSubscription>, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let doc = crate::config_jsonc::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let mut sources = Vec::with_capacity(doc.subscriptions.len());
    for record in doc.subscriptions {
        sources.push(decode_subscription_record(&record)?);
    }
    sources.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(sources)
}

pub(crate) fn validate_subscription_source_name(
    name: &str,
) -> Result<String, SubscriptionStoreError> {
    let name = name.trim();
    if name.is_empty()
        || name.len() > MAX_SUBSCRIPTION_SOURCE_NAME_BYTES
        || name.chars().any(char::is_control)
    {
        return Err(SubscriptionStoreError::InvalidSource);
    }
    Ok(name.to_owned())
}

pub(crate) fn normalize_qx_rule_source_name(
    name: &str,
) -> Result<Option<String>, SubscriptionStoreError> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(None);
    }
    validate_subscription_source_name(name).map(Some)
}

fn validate_subscription_url_len(input: &str) -> Result<(), SubscriptionStoreError> {
    if input.len() > crate::subscription::MAX_SUBSCRIPTION_BYTES {
        Err(SubscriptionStoreError::InvalidSource)
    } else {
        Ok(())
    }
}

fn valid_subscription_source_id(id: &str) -> bool {
    valid_stored_id(id, STORED_SUBSCRIPTION_PREFIX) || id == "subscription:legacy"
}

fn find_subscription_record_by_id(
    directory: &Path,
    id: &str,
) -> Result<SubscriptionRecord, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    if !valid_subscription_source_id(id) {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    let doc = crate::config_jsonc::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    doc.subscriptions
        .into_iter()
        .find(|sub| sub.id == id)
        .ok_or(SubscriptionStoreError::StoredSourceUnavailable)
}

fn upsert_subscription_record(
    directory: &Path,
    record: SubscriptionRecord,
) -> Result<StoredSubscription, SubscriptionStoreError> {
    let stored =
        decode_subscription_record(&record).map_err(|_| SubscriptionStoreError::InvalidSource)?;
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            if let Some(slot) = doc.subscriptions.iter_mut().find(|s| s.id == record.id) {
                *slot = record;
            } else {
                doc.subscriptions.push(record);
            }
            doc.subscriptions.sort_by(|a, b| a.id.cmp(&b.id));
            Ok(())
        },
    )?;
    Ok(stored)
}

fn decode_subscription_record(
    record: &SubscriptionRecord,
) -> Result<StoredSubscription, SubscriptionStoreError> {
    if !valid_subscription_source_id(&record.id) {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    if record.url.len() > crate::subscription::MAX_SUBSCRIPTION_BYTES {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    let source = SecretUrl::parse_subscription(&record.url)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let name = validate_subscription_source_name(&record.name)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let refresh_interval = match record.refresh.as_deref() {
        Some(key) => RemoteSourceRefreshInterval::parse_key(key)
            .ok_or(SubscriptionStoreError::StoredSourceUnavailable)?,
        None => RemoteSourceRefreshInterval::default(),
    };
    if record.proxy_dns.len() > MAX_SUBSCRIPTION_PROXY_DNS_SERVERS {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    let mut proxy_server_nameservers = Vec::with_capacity(record.proxy_dns.len());
    for raw in &record.proxy_dns {
        let server = ProxyDnsServer::parse_any(raw)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
        if !proxy_server_nameservers.contains(&server) {
            proxy_server_nameservers.push(server);
        }
    }
    Ok(StoredSubscription {
        id: record.id.clone(),
        name,
        source,
        enabled: record.enabled,
        refresh_interval,
        last_successful_update_unix_secs: record.last_success.unwrap_or_default(),
        proxy_server_nameservers,
    })
}
