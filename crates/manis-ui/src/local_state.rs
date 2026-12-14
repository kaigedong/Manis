//! Per-device local state store (`cache/local-state.json`).
//!
//! Holds machine-specific preferences, runtime sync timestamps, node selections, and local
//! Tailscale identity so `config.jsonc` remains purely portable across devices.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const LOCAL_STATE_DIR_NAME: &str = "cache";
pub(crate) const LOCAL_STATE_FILE_NAME: &str = "local-state.json";
const MAX_LOCAL_STATE_BYTES: u64 = 4 * 1024 * 1024;

static LOCAL_STATE_WRITE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LocalStateError {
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
pub(crate) struct LocalStateDocument {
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
pub(crate) struct StartupConfig {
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
pub(crate) struct NodeSelectionsRecord {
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
pub(crate) struct NodeIdentityRecord {
    pub source: String,
    pub node: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TailscaleRecord {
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

pub(crate) fn local_state_dir(directory: &Path) -> Result<PathBuf, LocalStateError> {
    require_clean_absolute_directory(directory)?;
    Ok(
        if crate::brand::config_dir().as_deref() == Some(directory) {
            crate::brand::data_dir().map_or_else(
                || directory.join(LOCAL_STATE_DIR_NAME),
                |data_dir| data_dir.join(LOCAL_STATE_DIR_NAME),
            )
        } else {
            directory.join(LOCAL_STATE_DIR_NAME)
        },
    )
}

pub(crate) fn local_state_path(directory: &Path) -> Result<PathBuf, LocalStateError> {
    Ok(local_state_dir(directory)?.join(LOCAL_STATE_FILE_NAME))
}

pub(crate) fn load(directory: &Path) -> Result<LocalStateDocument, LocalStateError> {
    let path = local_state_path(directory)?;
    let Some(bytes) = read_private_file(&path)? else {
        return Ok(LocalStateDocument::default());
    };
    serde_json::from_slice(&bytes).map_err(|_| LocalStateError::InvalidFormat)
}

pub(crate) fn save(directory: &Path, doc: &LocalStateDocument) -> Result<(), LocalStateError> {
    let _guard = LOCAL_STATE_WRITE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    write_document_unlocked(directory, doc)
}

pub(crate) fn read_json_object(directory: &Path) -> Result<Map<String, Value>, LocalStateError> {
    let doc = load(directory)?;
    match serde_json::to_value(doc).map_err(|_| LocalStateError::InvalidFormat)? {
        Value::Object(map) => Ok(map),
        _ => Err(LocalStateError::InvalidFormat),
    }
}

pub(crate) fn replace_field_if_unchanged(
    directory: &Path,
    key: &str,
    expected: Option<&Value>,
    replacement: Option<&Value>,
) -> Result<bool, LocalStateError> {
    let _guard = LOCAL_STATE_WRITE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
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

pub(crate) fn update<E>(
    directory: &Path,
    map_err: impl Fn(LocalStateError) -> E,
    mutate: impl FnOnce(&mut LocalStateDocument) -> Result<(), E>,
) -> Result<(), E> {
    let _guard = LOCAL_STATE_WRITE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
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

fn read_private_file(path: &Path) -> Result<Option<Vec<u8>>, LocalStateError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(LocalStateError::Unavailable),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(LocalStateError::UnsafePath);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(LocalStateError::UnsafePath);
        }
    }
    if metadata.len() > MAX_LOCAL_STATE_BYTES {
        return Err(LocalStateError::Oversized);
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options
        .open(path)
        .map_err(|_| LocalStateError::Unavailable)?;
    let mut bytes = Vec::new();
    file.take(MAX_LOCAL_STATE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| LocalStateError::Unavailable)?;
    if bytes.len() as u64 > MAX_LOCAL_STATE_BYTES {
        return Err(LocalStateError::Oversized);
    }
    Ok(Some(bytes))
}

fn require_clean_absolute_directory(directory: &Path) -> Result<(), LocalStateError> {
    if !directory.is_absolute()
        || directory
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(LocalStateError::UnsafePath);
    }
    if let Ok(metadata) = fs::symlink_metadata(directory)
        && metadata.file_type().is_symlink()
    {
        return Err(LocalStateError::UnsafePath);
    }
    Ok(())
}
