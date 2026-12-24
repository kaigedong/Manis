use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::config_jsonc::ProxyDnsRecord;
use crate::private_io::{self, PermissionPolicy};

use super::{
    MAX_SUBSCRIPTION_PROXY_DNS_SERVERS, Path, ProfileMode, ProxyDnsServer, RoutingMode,
    SubscriptionStoreError, require_clean_absolute_store, valid_workspace_group_id,
};

const UI_STATE_CACHE_DIR_NAME: &str = "cache";
const UI_STATE_FILE_NAME: &str = "ui-state.json";
const MAX_UI_STATE_BYTES: u64 = 256 * 1024;

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct UiStateCache {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    collapsed_groups: Vec<String>,
}

fn ui_state_cache_dir(directory: &Path) -> PathBuf {
    crate::brand::data_subdir_for_config(directory, UI_STATE_CACHE_DIR_NAME)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn save_collapsed_groups_in<'a>(
    directory: &Path,
    group_ids: impl IntoIterator<Item = &'a str>,
) -> Result<(), SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let mut ids: Vec<String> = group_ids
        .into_iter()
        .filter(|id| valid_workspace_group_id(id))
        .map(str::to_owned)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let payload = serde_json::to_vec_pretty(&UiStateCache {
        collapsed_groups: ids,
    })
    .map_err(|_| SubscriptionStoreError::StoreUnavailable)?;
    let cache_dir = ui_state_cache_dir(directory);
    manis_profile::write_private_atomic(&cache_dir, UI_STATE_FILE_NAME, &payload)
        .map(|_| ())
        .map_err(|_| SubscriptionStoreError::StoreUnavailable)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn load_collapsed_groups_in(directory: &Path) -> Result<Vec<String>, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let path = ui_state_cache_dir(directory).join(UI_STATE_FILE_NAME);
    let Some(bytes) =
        private_io::read_private_bytes(&path, MAX_UI_STATE_BYTES, PermissionPolicy::StrictPrivate)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?
    else {
        return Ok(Vec::new());
    };
    let state: UiStateCache = serde_json::from_slice(&bytes)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    state
        .collapsed_groups
        .into_iter()
        .map(|id| {
            valid_workspace_group_id(&id)
                .then_some(id)
                .ok_or(SubscriptionStoreError::StoredSourceUnavailable)
        })
        .collect()
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn save_routing_mode_in(
    directory: &Path,
    mode: RoutingMode,
) -> Result<(), SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            doc.routing.mode = Some(mode.wire_value().to_owned());
            Ok(())
        },
    )
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn load_routing_mode_in(directory: &Path) -> Result<RoutingMode, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let doc = crate::config_jsonc::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let Some(mode) = doc.routing.mode.as_deref() else {
        return Ok(RoutingMode::Rule);
    };
    RoutingMode::parse_wire_value(mode.trim())
        .ok_or(SubscriptionStoreError::StoredSourceUnavailable)
}

#[must_use]
pub fn profile_mode(mode: RoutingMode) -> ProfileMode {
    match mode {
        RoutingMode::Direct => ProfileMode::Direct,
        RoutingMode::Global => ProfileMode::Global,
        RoutingMode::Rule => ProfileMode::Rule,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredProxyDnsEntry {
    pub server: ProxyDnsServer,
    pub enabled: bool,
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn save_custom_proxy_dns_entries_in(
    directory: &Path,
    entries: &[StoredProxyDnsEntry],
) -> Result<(), SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    if entries.len() > MAX_SUBSCRIPTION_PROXY_DNS_SERVERS {
        return Err(SubscriptionStoreError::InvalidSource);
    }
    let mut deduplicated: Vec<ProxyDnsRecord> = Vec::with_capacity(entries.len());
    for entry in entries {
        let server = entry.server.as_str().to_owned();
        if !deduplicated
            .iter()
            .any(|existing| existing.server == server)
        {
            deduplicated.push(ProxyDnsRecord {
                server,
                enabled: entry.enabled,
            });
        }
    }
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            doc.proxy_dns = deduplicated;
            Ok(())
        },
    )
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn load_custom_proxy_dns_entries_in(
    directory: &Path,
) -> Result<Vec<StoredProxyDnsEntry>, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let doc = crate::config_jsonc::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let mut entries: Vec<StoredProxyDnsEntry> = Vec::new();
    for record in doc.proxy_dns {
        let server = ProxyDnsServer::parse_any(&record.server)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
        if !entries.iter().any(|existing| existing.server == server) {
            if entries.len() >= MAX_SUBSCRIPTION_PROXY_DNS_SERVERS {
                return Err(SubscriptionStoreError::StoredSourceUnavailable);
            }
            entries.push(StoredProxyDnsEntry {
                server,
                enabled: record.enabled,
            });
        }
    }
    Ok(entries)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
#[cfg(all(test, not(windows)))]
pub fn save_custom_proxy_dns_servers_in(
    directory: &Path,
    servers: &[ProxyDnsServer],
) -> Result<(), SubscriptionStoreError> {
    let entries: Vec<StoredProxyDnsEntry> = servers
        .iter()
        .cloned()
        .map(|server| StoredProxyDnsEntry {
            server,
            enabled: true,
        })
        .collect();
    save_custom_proxy_dns_entries_in(directory, &entries)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn load_custom_proxy_dns_servers_in(
    directory: &Path,
) -> Result<Vec<ProxyDnsServer>, SubscriptionStoreError> {
    Ok(load_custom_proxy_dns_entries_in(directory)?
        .into_iter()
        .filter(|entry| entry.enabled)
        .map(|entry| entry.server)
        .collect())
}
