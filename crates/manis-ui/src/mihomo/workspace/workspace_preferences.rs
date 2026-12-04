use std::fs;
use std::io::Read as _;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::config_jsonc::ProxyDnsRecord;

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
    if crate::brand::config_dir().as_deref() == Some(directory) {
        crate::brand::data_dir().map_or_else(
            || directory.join(UI_STATE_CACHE_DIR_NAME),
            |data_dir| data_dir.join(UI_STATE_CACHE_DIR_NAME),
        )
    } else {
        directory.join(UI_STATE_CACHE_DIR_NAME)
    }
}

pub(crate) fn save_collapsed_groups_in<'a>(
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

pub(crate) fn load_collapsed_groups_in(
    directory: &Path,
) -> Result<Vec<String>, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let path = ui_state_cache_dir(directory).join(UI_STATE_FILE_NAME);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(SubscriptionStoreError::StoredSourceUnavailable),
    };
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_UI_STATE_BYTES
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
    file.take(MAX_UI_STATE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    if bytes.len() as u64 > MAX_UI_STATE_BYTES {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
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

pub(crate) fn save_routing_mode_in(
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

pub(crate) fn load_routing_mode_in(
    directory: &Path,
) -> Result<RoutingMode, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let doc = crate::config_jsonc::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let Some(mode) = doc.routing.mode.as_deref() else {
        return Ok(RoutingMode::Rule);
    };
    RoutingMode::parse_wire_value(mode.trim())
        .ok_or(SubscriptionStoreError::StoredSourceUnavailable)
}

pub(crate) fn profile_mode(mode: RoutingMode) -> ProfileMode {
    match mode {
        RoutingMode::Direct => ProfileMode::Direct,
        RoutingMode::Global => ProfileMode::Global,
        RoutingMode::Rule => ProfileMode::Rule,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct StoredProxyDnsEntry {
    pub(crate) server: ProxyDnsServer,
    pub(crate) enabled: bool,
}

pub(crate) fn save_custom_proxy_dns_entries_in(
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

pub(crate) fn load_custom_proxy_dns_entries_in(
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

#[cfg(all(test, not(windows)))]
pub(crate) fn save_custom_proxy_dns_servers_in(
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

pub(crate) fn load_custom_proxy_dns_servers_in(
    directory: &Path,
) -> Result<Vec<ProxyDnsServer>, SubscriptionStoreError> {
    Ok(load_custom_proxy_dns_entries_in(directory)?
        .into_iter()
        .filter(|entry| entry.enabled)
        .map(|entry| entry.server)
        .collect())
}
