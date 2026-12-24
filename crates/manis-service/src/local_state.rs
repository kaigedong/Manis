//! Per-device local state store (`cache/local-state.json`).
//!
//! Holds machine-specific preferences, runtime sync timestamps, node selections, and local
//! Tailscale identity so `config.jsonc` remains purely portable across devices.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::private_io::{self, PermissionPolicy, PrivateIoError};

const LOCAL_STATE_DIR_NAME: &str = "cache";
pub const LOCAL_STATE_FILE_NAME: &str = "local-state.json";
const MAX_LOCAL_STATE_BYTES: u64 = 4 * 1024 * 1024;

static LOCAL_STATE_WRITE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalStateError {
    Unavailable,
    UnsafePath,
    InvalidFormat,
    Oversized,
}

impl fmt::Display for LocalStateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Unavailable => "local device state is unavailable",
            Self::UnsafePath => "local device state path is unsafe",
            Self::InvalidFormat => "local device state JSON is invalid",
            Self::Oversized => "local device state is too large",
        })
    }
}

impl std::error::Error for LocalStateError {}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalStateDocument {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "StartupConfig::is_empty")]
    pub startup: StartupConfig,
    #[serde(default, skip_serializing_if = "NodeSelectionsRecord::is_empty")]
    pub node_selections: NodeSelectionsRecord,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tailscale: Option<TailscaleRecord>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub subscription_last_success: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rule_last_success: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_at_login: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_connect: Option<bool>,
}

impl StartupConfig {
    fn is_empty(&self) -> bool {
        self.launch_at_login.is_none() && self.auto_connect.is_none()
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeSelectionsRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global: Option<NodeIdentityRecord>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub policies: BTreeMap<String, String>,
}

impl NodeSelectionsRecord {
    fn is_empty(&self) -> bool {
        self.global.is_none() && self.policies.is_empty()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeIdentityRecord {
    pub source: String,
    pub node: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TailscaleRecord {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_node: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subnets: Vec<String>,
}

impl From<PrivateIoError> for LocalStateError {
    fn from(error: PrivateIoError) -> Self {
        match error {
            PrivateIoError::UnsafePath => Self::UnsafePath,
            PrivateIoError::Oversized => Self::Oversized,
            PrivateIoError::InvalidUtf8 => Self::InvalidFormat,
            PrivateIoError::Unavailable => Self::Unavailable,
        }
    }
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn local_state_dir(directory: &Path) -> Result<PathBuf, LocalStateError> {
    private_io::require_clean_absolute_directory(directory)?;
    Ok(crate::brand::data_subdir_for_config(
        directory,
        LOCAL_STATE_DIR_NAME,
    ))
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn local_state_path(directory: &Path) -> Result<PathBuf, LocalStateError> {
    Ok(local_state_dir(directory)?.join(LOCAL_STATE_FILE_NAME))
}

fn local_state_lock() -> Result<std::sync::MutexGuard<'static, ()>, LocalStateError> {
    LOCAL_STATE_WRITE_LOCK
        .lock()
        .map_err(|_| LocalStateError::Unavailable)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn load(directory: &Path) -> Result<LocalStateDocument, LocalStateError> {
    let path = local_state_path(directory)?;
    let Some(bytes) = private_io::read_private_bytes(
        &path,
        MAX_LOCAL_STATE_BYTES,
        PermissionPolicy::StrictPrivate,
    )?
    else {
        return Ok(LocalStateDocument::default());
    };
    serde_json::from_slice(&bytes).map_err(|_| LocalStateError::InvalidFormat)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn save(directory: &Path, doc: &LocalStateDocument) -> Result<(), LocalStateError> {
    let _guard = local_state_lock()?;
    write_document_unlocked(directory, doc)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn read_json_object(directory: &Path) -> Result<Map<String, Value>, LocalStateError> {
    let doc = load(directory)?;
    match serde_json::to_value(doc).map_err(|_| LocalStateError::InvalidFormat)? {
        Value::Object(map) => Ok(map),
        _ => Err(LocalStateError::InvalidFormat),
    }
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn replace_field_if_unchanged(
    directory: &Path,
    key: &str,
    expected: Option<&Value>,
    replacement: Option<&Value>,
) -> Result<bool, LocalStateError> {
    let _guard = local_state_lock()?;
    let doc = load(directory)?;
    let Value::Object(mut map) =
        serde_json::to_value(doc).map_err(|_| LocalStateError::InvalidFormat)?
    else {
        return Err(LocalStateError::InvalidFormat);
    };
    if map.get(key) != expected {
        return Ok(false);
    }
    match replacement {
        Some(value) => {
            map.insert(key.to_owned(), value.clone());
        }
        None => {
            map.remove(key);
        }
    }
    let updated: LocalStateDocument =
        serde_json::from_value(Value::Object(map)).map_err(|_| LocalStateError::InvalidFormat)?;
    write_document_unlocked(directory, &updated)?;
    Ok(true)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn update<E>(
    directory: &Path,
    map_err: impl Fn(LocalStateError) -> E,
    mutate: impl FnOnce(&mut LocalStateDocument) -> Result<(), E>,
) -> Result<(), E> {
    let _guard = local_state_lock().map_err(&map_err)?;
    let mut doc = load(directory).map_err(&map_err)?;
    mutate(&mut doc)?;
    write_document_unlocked(directory, &doc).map_err(map_err)
}

fn write_document_unlocked(
    directory: &Path,
    doc: &LocalStateDocument,
) -> Result<(), LocalStateError> {
    let state_dir = local_state_dir(directory)?;
    let path = state_dir.join(LOCAL_STATE_FILE_NAME);
    if let Ok(metadata) = fs::symlink_metadata(&path)
        && (metadata.file_type().is_symlink() || !metadata.is_file())
    {
        return Err(LocalStateError::UnsafePath);
    }
    let payload = serde_json::to_vec_pretty(doc).map_err(|_| LocalStateError::Unavailable)?;
    manis_profile::write_private_atomic(&state_dir, LOCAL_STATE_FILE_NAME, &payload)
        .map(|_| ())
        .map_err(|error| match error {
            manis_profile::WriteError::InvalidRuntimePath
            | manis_profile::WriteError::InvalidFileName
            | manis_profile::WriteError::RuntimeDirSymlink
            | manis_profile::WriteError::RuntimeDirNotDirectory
            | manis_profile::WriteError::FinalPathSymlink
            | manis_profile::WriteError::FinalPathNotFile => LocalStateError::UnsafePath,
            manis_profile::WriteError::Io(_) => LocalStateError::Unavailable,
        })
}
