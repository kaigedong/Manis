use crate::config_jsonc::SingleNodeRecord;

use super::{
    Path, SAVED_SINGLE_NODE_PREFIX, SingleNodeSource, StoredSingleNode, SubscriptionStoreError,
    next_stored_source_id, require_clean_absolute_store, valid_stored_id,
    validate_subscription_source_name,
};

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
#[cfg(all(test, not(windows)))]
pub fn save_single_node_source_in(
    directory: &Path,
    input: &str,
) -> Result<StoredSingleNode, SubscriptionStoreError> {
    let source =
        SingleNodeSource::parse(input).map_err(|_error| SubscriptionStoreError::InvalidSource)?;
    let name = source.preview().name.clone();
    save_single_node_source_with_options_in(directory, input, &name, true)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn save_single_node_source_with_options_in(
    directory: &Path,
    input: &str,
    name: &str,
    enabled: bool,
) -> Result<StoredSingleNode, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let source =
        SingleNodeSource::parse(input).map_err(|_error| SubscriptionStoreError::InvalidSource)?;
    if let Some(existing) = load_single_node_sources_in(directory)?
        .into_iter()
        .find(|stored| stored.source == source)
    {
        if existing.enabled == enabled && existing.name == name.trim() {
            return Ok(existing);
        }
        return update_single_node_source_in(directory, &existing.id, input, name, enabled);
    }
    let id = next_stored_source_id(SAVED_SINGLE_NODE_PREFIX);
    let name = validate_subscription_source_name(name)?;
    let normalized_url =
        SingleNodeSource::input_with_name(input, &name).unwrap_or_else(|_| input.to_owned());
    upsert_single_node_record(
        directory,
        SingleNodeRecord {
            id,
            name: Some(name),
            url: normalized_url,
            enabled,
        },
    )
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn update_single_node_source_in(
    directory: &Path,
    id: &str,
    input: &str,
    name: &str,
    enabled: bool,
) -> Result<StoredSingleNode, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    if !valid_stored_id(id, SAVED_SINGLE_NODE_PREFIX) {
        return Err(SubscriptionStoreError::InvalidSource);
    }
    let source =
        SingleNodeSource::parse(input).map_err(|_error| SubscriptionStoreError::InvalidSource)?;
    if load_single_node_sources_in(directory)?
        .into_iter()
        .any(|stored| stored.id != id && stored.source == source)
    {
        return Err(SubscriptionStoreError::InvalidSource);
    }
    let name = validate_subscription_source_name(name)?;
    let normalized_url =
        SingleNodeSource::input_with_name(input, &name).unwrap_or_else(|_| input.to_owned());
    upsert_single_node_record(
        directory,
        SingleNodeRecord {
            id: id.to_owned(),
            name: Some(name),
            url: normalized_url,
            enabled,
        },
    )
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn update_single_node_source_enabled_in(
    directory: &Path,
    id: &str,
    enabled: bool,
) -> Result<StoredSingleNode, SubscriptionStoreError> {
    let stored = load_single_node_sources_in(directory)?
        .into_iter()
        .find(|stored| stored.id == id)
        .ok_or(SubscriptionStoreError::StoredSourceUnavailable)?;
    let input = stored.source.expose_to(str::to_owned);
    update_single_node_source_in(directory, id, &input, &stored.name, enabled)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn load_single_node_sources_in(
    directory: &Path,
) -> Result<Vec<StoredSingleNode>, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let doc = crate::config_jsonc::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let mut nodes = Vec::with_capacity(doc.nodes.len());
    for record in doc.nodes {
        nodes.push(decode_single_node_record(&record)?);
    }
    nodes.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(nodes)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn remove_single_node_source_in(
    directory: &Path,
    id: &str,
) -> Result<(), SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    if !valid_stored_id(id, SAVED_SINGLE_NODE_PREFIX) {
        return Err(SubscriptionStoreError::StoreUnavailable);
    }
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            doc.nodes.retain(|node| node.id != id);
            Ok(())
        },
    )
}

fn upsert_single_node_record(
    directory: &Path,
    record: SingleNodeRecord,
) -> Result<StoredSingleNode, SubscriptionStoreError> {
    let stored =
        decode_single_node_record(&record).map_err(|_| SubscriptionStoreError::InvalidSource)?;
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            if let Some(slot) = doc.nodes.iter_mut().find(|n| n.id == record.id) {
                *slot = record;
            } else {
                doc.nodes.push(record);
            }
            doc.nodes.sort_by(|a, b| a.id.cmp(&b.id));
            Ok(())
        },
    )?;
    Ok(stored)
}

fn decode_single_node_record(
    record: &SingleNodeRecord,
) -> Result<StoredSingleNode, SubscriptionStoreError> {
    if !valid_stored_id(&record.id, SAVED_SINGLE_NODE_PREFIX) {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    let source = SingleNodeSource::parse(&record.url)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let name = match record.name.as_deref() {
        Some(raw) => validate_subscription_source_name(raw)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?,
        None => source.preview().name.clone(),
    };
    Ok(StoredSingleNode {
        id: record.id.clone(),
        name,
        source,
        enabled: record.enabled,
    })
}
