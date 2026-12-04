//! Single-source-of-truth JSONC configuration store (`config.jsonc`).
//!
//! All user configuration lives in one private `0o600` JSONC file (`config.jsonc`).
//! Comments and trailing commas are supported via `jsonc-parser`. Both the current
//! `manis-config-v2` schema and pasted legacy `manis-config-v1` JSONC exports are
//! accepted on read/import.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub(crate) const CONFIG_FILE_NAME: &str = "config.jsonc";
pub(crate) const CONFIG_FORMAT: &str = "manis-config-v2";
const LEGACY_JSONC_FORMAT: &str = "manis-config-v1";
const MAX_CONFIG_BYTES: u64 = 64 * 1024 * 1024;
const HEADER_COMMENT: &str =
    "// Manis configuration (JSONC — comments and trailing commas are supported).\n";

static CONFIG_WRITE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ConfigError {
    Unavailable,
    UnsafePath,
    InvalidFormat,
    Oversized,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Unavailable => "configuration is unavailable",
            Self::UnsafePath => "configuration path is unsafe",
            Self::InvalidFormat => "configuration JSONC is invalid",
            Self::Oversized => "configuration is too large",
        })
    }
}

impl std::error::Error for ConfigError {}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConfigDocument {
    #[serde(default = "default_format")]
    pub format: String,
    #[serde(default, skip_serializing_if = "RoutingConfig::is_empty")]
    pub routing: RoutingConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "StartupConfig::is_empty")]
    pub startup: StartupConfig,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subscriptions: Vec<SubscriptionRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<SingleNodeRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<PolicyGroupRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rule_sources: Vec<RuleSourceRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_rule_groups: Vec<LocalRuleGroupRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_rules: Option<Vec<ManualRuleRecord>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rule_group_order: Vec<String>,
    #[serde(default, skip_serializing_if = "NodeSelectionsRecord::is_empty")]
    pub node_selections: NodeSelectionsRecord,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proxy_dns: Vec<ProxyDnsRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tailscale: Option<TailscaleRecord>,
    #[serde(default, skip_serializing_if = "WorkspaceRecord::is_empty")]
    pub workspace: WorkspaceRecord,
}

impl Default for ConfigDocument {
    fn default() -> Self {
        Self {
            format: default_format(),
            routing: RoutingConfig::default(),
            language: None,
            startup: StartupConfig::default(),
            subscriptions: Vec::new(),
            nodes: Vec::new(),
            groups: Vec::new(),
            rule_sources: Vec::new(),
            local_rule_groups: Vec::new(),
            manual_rules: None,
            rule_group_order: Vec::new(),
            node_selections: NodeSelectionsRecord::default(),
            proxy_dns: Vec::new(),
            tailscale: None,
            workspace: WorkspaceRecord::default(),
        }
    }
}

fn default_format() -> String {
    CONFIG_FORMAT.to_owned()
}

const fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RoutingConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

impl RoutingConfig {
    fn is_empty(&self) -> bool {
        self.mode.is_none()
    }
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

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SubscriptionRecord {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proxy_dns: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_success: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SingleNodeRecord {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PolicyGroupRecord {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub strategy: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance_ms: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<PolicyMemberRecord>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PolicyMemberRecord {
    pub from: String,
    pub node: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuleSourceRecord {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub url: String,
    pub target: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_success: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LocalRuleGroupRecord {
    pub id: String,
    pub name: String,
    pub target: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<ManualRuleRecord>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ManualRuleRecord {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<ManualRuleConditionRecord>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ManualRuleConditionRecord {
    pub kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub parameter: String,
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

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProxyDnsRecord {
    pub server: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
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

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WorkspaceRecord {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collapsed_groups: Vec<String>,
}

impl WorkspaceRecord {
    fn is_empty(&self) -> bool {
        self.collapsed_groups.is_empty()
    }
}

pub(crate) fn config_path(directory: &Path) -> Result<PathBuf, ConfigError> {
    require_clean_absolute_directory(directory)?;
    Ok(directory.join(CONFIG_FILE_NAME))
}

pub(crate) fn render_document(doc: &ConfigDocument) -> Result<String, ConfigError> {
    let mut normalized = doc.clone();
    CONFIG_FORMAT.clone_into(&mut normalized.format);
    let json = serde_json::to_string_pretty(&normalized).map_err(|_| ConfigError::InvalidFormat)?;
    let rendered = format!("{HEADER_COMMENT}{json}\n");
    if rendered.len() as u64 > MAX_CONFIG_BYTES {
        return Err(ConfigError::Oversized);
    }
    Ok(rendered)
}

pub(crate) fn parse_document(source: &str) -> Result<ConfigDocument, ConfigError> {
    if source.len() as u64 > MAX_CONFIG_BYTES {
        return Err(ConfigError::Oversized);
    }
    let trimmed = source.strip_prefix('\u{feff}').unwrap_or(source);
    let parsed: Option<serde_json::Value> =
        jsonc_parser::parse_to_serde_value(trimmed, &jsonc_parser::ParseOptions::default())
            .map_err(|_| ConfigError::InvalidFormat)?;
    let Some(serde_json::Value::Object(root)) = parsed else {
        return Err(ConfigError::InvalidFormat);
    };
    match root.get("format").and_then(serde_json::Value::as_str) {
        Some(LEGACY_JSONC_FORMAT) => decode_v1_root(&root),
        Some(CONFIG_FORMAT) | None => {
            if root.get("format").is_some()
                && root.get("format").and_then(serde_json::Value::as_str) != Some(CONFIG_FORMAT)
            {
                return Err(ConfigError::InvalidFormat);
            }
            if root.contains_key("state") || root.contains_key("subscription") {
                return decode_v1_root(&root);
            }
            let mut doc: ConfigDocument = serde_json::from_value(serde_json::Value::Object(root))
                .map_err(|_| ConfigError::InvalidFormat)?;
            resolve_friendly_member_sources(&mut doc);
            CONFIG_FORMAT.clone_into(&mut doc.format);
            Ok(doc)
        }
        Some(_) => Err(ConfigError::InvalidFormat),
    }
}

pub(crate) fn read_source(directory: &Path) -> Result<String, ConfigError> {
    let _guard = config_lock()?;
    let path = config_path(directory)?;
    match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            let source = read_private_text(&path, &metadata, MAX_CONFIG_BYTES)?;
            parse_document(&source)?;
            Ok(source)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            render_document(&ConfigDocument::default())
        }
        Err(_) => Err(ConfigError::Unavailable),
    }
}

pub(crate) fn load(directory: &Path) -> Result<ConfigDocument, ConfigError> {
    let _guard = config_lock()?;
    load_unlocked(directory)
}

pub(crate) fn save(directory: &Path, doc: &ConfigDocument) -> Result<PathBuf, ConfigError> {
    let _guard = config_lock()?;
    let source = render_document(doc)?;
    write_source(directory, &source)?;
    config_path(directory)
}

pub(crate) fn update<R, E>(
    directory: &Path,
    map_err: impl Fn(ConfigError) -> E,
    mutate: impl FnOnce(&mut ConfigDocument) -> Result<R, E>,
) -> Result<R, E> {
    let _guard = config_lock().map_err(&map_err)?;
    let mut doc = load_unlocked(directory).map_err(&map_err)?;
    let result = mutate(&mut doc)?;
    let source = render_document(&doc).map_err(&map_err)?;
    write_source(directory, &source).map_err(&map_err)?;
    Ok(result)
}

pub(crate) fn replace_source(directory: &Path, source: &str) -> Result<(), ConfigError> {
    if source.len() as u64 > MAX_CONFIG_BYTES {
        return Err(ConfigError::Oversized);
    }
    let doc = parse_document(source)?;
    let _guard = config_lock()?;
    let trimmed = source.strip_prefix('\u{feff}').unwrap_or(source);
    let parsed: Option<serde_json::Value> =
        jsonc_parser::parse_to_serde_value(trimmed, &jsonc_parser::ParseOptions::default())
            .map_err(|_| ConfigError::InvalidFormat)?;
    let is_v2 = parsed
        .as_ref()
        .and_then(|value| value.get("format"))
        .and_then(serde_json::Value::as_str)
        == Some(CONFIG_FORMAT);
    if is_v2 {
        write_source(directory, source)
    } else {
        let canonical = render_document(&doc)?;
        write_source(directory, &canonical)
    }
}

pub(crate) fn read_json_object(
    directory: &Path,
) -> Result<serde_json::Map<String, serde_json::Value>, ConfigError> {
    let _guard = config_lock()?;
    let doc = load_unlocked(directory)?;
    document_to_map(&doc)
}

pub(crate) fn replace_field_if_unchanged(
    directory: &Path,
    key: &str,
    expected: Option<&serde_json::Value>,
    replacement: Option<&serde_json::Value>,
) -> Result<bool, ConfigError> {
    let _guard = config_lock()?;
    let doc = load_unlocked(directory)?;
    let mut map = document_to_map(&doc)?;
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
    let updated: ConfigDocument = serde_json::from_value(serde_json::Value::Object(map))
        .map_err(|_| ConfigError::InvalidFormat)?;
    let source = render_document(&updated)?;
    write_source(directory, &source)?;
    Ok(true)
}

fn document_to_map(
    doc: &ConfigDocument,
) -> Result<serde_json::Map<String, serde_json::Value>, ConfigError> {
    match serde_json::to_value(doc).map_err(|_| ConfigError::InvalidFormat)? {
        serde_json::Value::Object(map) => Ok(map),
        _ => Err(ConfigError::InvalidFormat),
    }
}

fn load_unlocked(directory: &Path) -> Result<ConfigDocument, ConfigError> {
    let path = config_path(directory)?;
    match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            let source = read_private_text(&path, &metadata, MAX_CONFIG_BYTES)?;
            parse_document(&source)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(ConfigDocument::default()),
        Err(_) => Err(ConfigError::Unavailable),
    }
}

fn config_lock() -> Result<std::sync::MutexGuard<'static, ()>, ConfigError> {
    CONFIG_WRITE_LOCK
        .lock()
        .map_err(|_| ConfigError::Unavailable)
}

fn write_source(directory: &Path, source: &str) -> Result<(), ConfigError> {
    let path = config_path(directory)?;
    if let Ok(metadata) = fs::symlink_metadata(&path)
        && (!metadata.is_file() || metadata.file_type().is_symlink())
    {
        return Err(ConfigError::UnsafePath);
    }
    manis_profile::write_private_atomic(directory, CONFIG_FILE_NAME, source.as_bytes())
        .map(|_| ())
        .map_err(|_| ConfigError::Unavailable)
}

fn require_clean_absolute_directory(directory: &Path) -> Result<(), ConfigError> {
    if !directory.is_absolute()
        || !directory.components().all(|component| {
            matches!(
                component,
                Component::Prefix(_) | Component::RootDir | Component::Normal(_)
            )
        })
    {
        return Err(ConfigError::UnsafePath);
    }
    match fs::symlink_metadata(directory) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            Err(ConfigError::UnsafePath)
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ConfigError::Unavailable),
    }
}

fn read_private_text(
    path: &Path,
    metadata: &fs::Metadata,
    max_bytes: u64,
) -> Result<String, ConfigError> {
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(ConfigError::UnsafePath);
    }
    if metadata.len() > max_bytes {
        return Err(ConfigError::Oversized);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(ConfigError::UnsafePath);
        }
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options.open(path).map_err(|_| ConfigError::Unavailable)?;
    let opened = file.metadata().map_err(|_| ConfigError::Unavailable)?;
    if !opened.is_file() {
        return Err(ConfigError::UnsafePath);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if opened.permissions().mode() & 0o077 != 0 {
            return Err(ConfigError::UnsafePath);
        }
    }
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| ConfigError::Unavailable)?;
    if bytes.len() as u64 > max_bytes {
        return Err(ConfigError::Oversized);
    }
    String::from_utf8(bytes).map_err(|_| ConfigError::InvalidFormat)
}

/// Allows human-written or v1-pasted policy group members to reference subscriptions or
/// other policy groups by their display name in addition to `subscription:<id>` / `policy:<id>`.
fn resolve_friendly_member_sources(doc: &mut ConfigDocument) {
    let sub_ids: BTreeMap<String, String> = doc
        .subscriptions
        .iter()
        .map(|sub| (sub.name.clone(), sub.id.clone()))
        .collect();
    let group_ids: BTreeMap<String, String> = doc
        .groups
        .iter()
        .map(|group| (group.name.clone(), group.id.clone()))
        .collect();
    for group in &mut doc.groups {
        for member in &mut group.members {
            if matches!(member.from.as_str(), "builtin" | "saved")
                || member.from.starts_with("subscription:")
                || member.from.starts_with("policy:")
            {
                continue;
            }
            if let Some(id) = sub_ids.get(&member.from) {
                member.from = format!("subscription:{id}");
            } else if let Some(id) = group_ids.get(&member.from) {
                member.from = format!("policy:{id}");
            }
        }
    }
}

/// Compatibility decoder for pasted `manis-config-v1` JSONC documents.
fn decode_v1_root(
    root: &serde_json::Map<String, serde_json::Value>,
) -> Result<ConfigDocument, ConfigError> {
    let mut doc = ConfigDocument::default();
    if let Some(mode) = root
        .get("routing")
        .and_then(|v| v.get("mode"))
        .and_then(serde_json::Value::as_str)
    {
        doc.routing.mode = Some(mode.to_owned());
    }
    if let Some(lang) = root.get("language").and_then(serde_json::Value::as_str) {
        doc.language = Some(lang.to_owned());
    }
    if let Some(sub) = root
        .get("subscription")
        .and_then(serde_json::Value::as_object)
        && let Some(record) = decode_v1_subscription(sub)
    {
        doc.subscriptions.push(record);
    }
    for sub in object_array(root, "subscriptions") {
        if let Some(record) = decode_v1_subscription(&sub) {
            doc.subscriptions.push(record);
        }
    }
    if let Some(state) = root.get("state").and_then(serde_json::Value::as_object) {
        decode_v1_state(state, &mut doc)?;
    }
    for group in object_array(root, "groups") {
        let id = str_field(&group, "id").ok_or(ConfigError::InvalidFormat)?;
        let name = str_field(&group, "name").unwrap_or_default();
        let strategy = str_field(&group, "strategy").unwrap_or_else(|| "manual".to_owned());
        let icon = str_field(&group, "icon").filter(|icon| icon != "none");
        let interval = group
            .get("interval")
            .and_then(value_as_u64)
            .and_then(|n| u32::try_from(n).ok());
        let tolerance_ms = group
            .get("toleranceMs")
            .and_then(value_as_u64)
            .and_then(|n| u16::try_from(n).ok());
        let matcher = str_field(&group, "matcher");
        let filter = str_field(&group, "filter").filter(|f| !f.is_empty());
        let mut members = Vec::new();
        for member in object_array(&group, "members") {
            let from = str_field(&member, "from").ok_or(ConfigError::InvalidFormat)?;
            let node = str_field(&member, "node").ok_or(ConfigError::InvalidFormat)?;
            members.push(PolicyMemberRecord { from, node });
        }
        doc.groups.push(PolicyGroupRecord {
            id,
            name,
            icon,
            strategy,
            interval,
            tolerance_ms,
            matcher,
            filter,
            members,
        });
    }
    for source in object_array(root, "ruleSources") {
        let id = str_field(&source, "id").ok_or(ConfigError::InvalidFormat)?;
        let url = str_field(&source, "url").ok_or(ConfigError::InvalidFormat)?;
        let target = str_field(&source, "target").unwrap_or_else(|| "DIRECT".to_owned());
        let name = str_field(&source, "name");
        let enabled = source
            .get("enabled")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let refresh = str_field(&source, "refresh");
        let content = str_field(&source, "content")
            .filter(|text| !text.is_empty() && text != "<re-downloaded on import>");
        doc.rule_sources.push(RuleSourceRecord {
            id,
            name,
            url,
            target,
            enabled,
            refresh,
            content,
            last_success: None,
        });
    }
    for (index, node) in object_array(root, "nodes").into_iter().enumerate() {
        let url = str_field(&node, "url")
            .or_else(|| str_field(&node, "format").filter(|format| !format.starts_with("manis-")))
            .ok_or(ConfigError::InvalidFormat)?;
        let id = str_field(&node, "id").unwrap_or_else(|| format!("saved-import-{index}"));
        let name = str_field(&node, "name");
        let enabled = node.get("enabled").and_then(value_as_bool).unwrap_or(true);
        doc.nodes.push(SingleNodeRecord {
            id,
            name,
            url,
            enabled,
        });
    }
    resolve_friendly_member_sources(&mut doc);
    Ok(doc)
}

fn decode_v1_subscription(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Option<SubscriptionRecord> {
    let url = str_field(object, "url")?;
    let id = str_field(object, "id").unwrap_or_else(|| "source-imported".to_owned());
    let name = str_field(object, "name").unwrap_or_else(|| "Subscription".to_owned());
    let enabled = object
        .get("enabled")
        .and_then(value_as_bool)
        .unwrap_or(true);
    let refresh = str_field(object, "refresh");
    let proxy_dns = object
        .get("proxyDns")
        .or_else(|| object.get("proxy-dns"))
        .map(value_as_strings)
        .unwrap_or_default();
    let last_success = object.get("lastSuccess").and_then(value_as_u64);
    Some(SubscriptionRecord {
        id,
        name,
        url,
        enabled,
        refresh,
        proxy_dns,
        last_success,
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "Maps each legacy manis-config-v1 state entry directly onto ConfigDocument fields"
)]
fn decode_v1_state(
    state: &serde_json::Map<String, serde_json::Value>,
    doc: &mut ConfigDocument,
) -> Result<(), ConfigError> {
    for (key, value) in state {
        let Some(object) = value.as_object() else {
            continue;
        };
        if key.starts_with("source-")
            && Path::new(key)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("url"))
        {
            if let Some(sub) = decode_v1_subscription(object) {
                doc.subscriptions.push(sub);
            }
            continue;
        }
        match key.as_str() {
            "startup.launch_at_login" => {
                doc.startup.launch_at_login =
                    str_field(object, "format").and_then(|v| parse_enabled_disabled(&v));
            }
            "startup.auto_connect" => {
                doc.startup.auto_connect =
                    str_field(object, "format").and_then(|v| parse_enabled_disabled(&v));
            }
            "workspace.state" => {
                if let Some(first) = str_field(object, "format").filter(|s| !s.is_empty()) {
                    doc.workspace.collapsed_groups.push(first);
                }
                for (k, _) in object {
                    if k != "format" && !k.is_empty() {
                        doc.workspace.collapsed_groups.push(k.clone());
                    }
                }
            }
            "routing-rule-group-order.state" => {
                for (k, _) in object {
                    if k != "format" {
                        doc.rule_group_order.push(k.clone());
                    }
                }
            }
            "proxy-dns.state" => {
                for server in object
                    .get("proxy-dns")
                    .map(value_as_strings)
                    .unwrap_or_default()
                {
                    doc.proxy_dns.push(ProxyDnsRecord {
                        server,
                        enabled: true,
                    });
                }
                for server in object
                    .get("proxy-dns-disabled")
                    .map(value_as_strings)
                    .unwrap_or_default()
                {
                    doc.proxy_dns.push(ProxyDnsRecord {
                        server,
                        enabled: false,
                    });
                }
            }
            "tailscale.state" => {
                let enabled = object
                    .get("enabled")
                    .and_then(value_as_bool)
                    .unwrap_or(false);
                doc.tailscale = Some(TailscaleRecord {
                    enabled,
                    auth_key: str_field(object, "auth-key"),
                    hostname: str_field(object, "hostname"),
                    control_url: str_field(object, "control-url"),
                    exit_node: str_field(object, "exit-node"),
                    subnets: object
                        .get("subnet")
                        .map(value_as_strings)
                        .unwrap_or_default(),
                });
            }
            "node-selection.state" => {
                if let Some(global_cells) = object.get("global").map(value_as_rows)
                    && let Some(first) = global_cells.first()
                    && first.len() == 2
                {
                    doc.node_selections.global = Some(NodeIdentityRecord {
                        source: first[0].clone(),
                        node: first[1].clone(),
                    });
                }
                if let Some(policy_rows) = object.get("policy").map(value_as_rows) {
                    for row in policy_rows {
                        if row.len() == 2 {
                            doc.node_selections
                                .policies
                                .insert(row[0].clone(), row[1].clone());
                        }
                    }
                }
            }
            "manual-routing-rules.state" => {
                let mut rules = Vec::new();
                for row in object.get("rule").map(value_as_rows).unwrap_or_default() {
                    if row.len() >= 4 && (row.len() - 2).is_multiple_of(2) {
                        let enabled = row[0] == "1" || row[0] == "true";
                        let target = row[1].clone();
                        let conditions = row[2..]
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|[kind, parameter]| ManualRuleConditionRecord {
                                kind: kind.clone(),
                                parameter: parameter.clone(),
                            })
                            .collect();
                        rules.push(ManualRuleRecord {
                            enabled,
                            target,
                            conditions,
                        });
                    }
                }
                for row in object.get("final").map(value_as_rows).unwrap_or_default() {
                    if row.len() == 2 {
                        let enabled = row[0] == "1" || row[0] == "true";
                        rules.push(ManualRuleRecord {
                            enabled,
                            target: row[1].clone(),
                            conditions: Vec::new(),
                        });
                    }
                }
                doc.manual_rules = Some(rules);
            }
            "local-routing-rule-groups.state" => {
                decode_v1_local_rule_groups(object, &mut doc.local_rule_groups)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn decode_v1_local_rule_groups(
    object: &serde_json::Map<String, serde_json::Value>,
    out: &mut Vec<LocalRuleGroupRecord>,
) -> Result<(), ConfigError> {
    let lines: Vec<Vec<String>> = if let Some(arr) = object.get("lines").and_then(|v| v.as_array())
    {
        arr.iter()
            .filter_map(|row| {
                row.as_array().map(|cells| {
                    cells
                        .iter()
                        .filter_map(|c| c.as_str().map(str::to_owned))
                        .collect()
                })
            })
            .collect()
    } else {
        let mut combined = Vec::new();
        for row in object.get("group").map(value_as_rows).unwrap_or_default() {
            let mut full = vec!["group".to_owned()];
            full.extend(row);
            combined.push(full);
        }
        for row in object.get("rule").map(value_as_rows).unwrap_or_default() {
            let mut full = vec!["rule".to_owned()];
            full.extend(row);
            combined.push(full);
        }
        combined
    };

    for row in lines {
        match row.first().map(String::as_str) {
            Some("group") if row.len() == 5 => {
                out.push(LocalRuleGroupRecord {
                    id: row[1].clone(),
                    enabled: row[2] == "1" || row[2] == "true",
                    target: row[3].clone(),
                    name: row[4].clone(),
                    rules: Vec::new(),
                });
            }
            Some("rule") if row.len() >= 4 && (row.len() - 2).is_multiple_of(2) => {
                let group = out.last_mut().ok_or(ConfigError::InvalidFormat)?;
                let enabled = row[1] == "1" || row[1] == "true";
                let conditions: Vec<ManualRuleConditionRecord> = row[2..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .filter(|[kind, _]| kind != "final")
                    .map(|[kind, parameter]| ManualRuleConditionRecord {
                        kind: kind.clone(),
                        parameter: parameter.clone(),
                    })
                    .collect();
                group.rules.push(ManualRuleRecord {
                    enabled,
                    target: group.target.clone(),
                    conditions,
                });
            }
            _ => return Err(ConfigError::InvalidFormat),
        }
    }
    Ok(())
}

fn object_array(
    root: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Vec<serde_json::Map<String, serde_json::Value>> {
    root.get(key)
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_object().cloned())
                .collect()
        })
        .unwrap_or_default()
}

fn str_field(object: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

fn value_as_u64(value: &serde_json::Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
}

fn value_as_bool(value: &serde_json::Value) -> Option<bool> {
    value.as_bool().or_else(|| match value.as_str()? {
        "true" | "1" | "enabled" => Some(true),
        "false" | "0" | "disabled" => Some(false),
        _ => None,
    })
}

fn parse_enabled_disabled(value: &str) -> Option<bool> {
    match value.trim() {
        "enabled" | "true" | "1" => Some(true),
        "disabled" | "false" | "0" => Some(false),
        _ => None,
    }
}

fn value_as_strings(value: &serde_json::Value) -> Vec<String> {
    match value {
        serde_json::Value::String(s) => vec![s.clone()],
        serde_json::Value::Array(items) => items
            .iter()
            .flat_map(|item| match item {
                serde_json::Value::String(s) => vec![s.clone()],
                serde_json::Value::Array(inner) => inner
                    .iter()
                    .filter_map(|c| c.as_str().map(str::to_owned))
                    .collect(),
                _ => Vec::new(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn value_as_rows(value: &serde_json::Value) -> Vec<Vec<String>> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    if items.iter().all(serde_json::Value::is_array) {
        items
            .iter()
            .filter_map(|row| {
                row.as_array().map(|cells| {
                    cells
                        .iter()
                        .filter_map(|c| c.as_str().map(str::to_owned))
                        .collect()
                })
            })
            .collect()
    } else {
        vec![
            items
                .iter()
                .filter_map(|c| c.as_str().map(str::to_owned))
                .collect(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jsonc_document_round_trips_with_comments_and_trailing_commas() {
        let input = r#"{
            // User comment
            "format": "manis-config-v2",
            "routing": { "mode": "global", },
            "language": "zh-CN",
            "startup": { "launchAtLogin": false, "autoConnect": true },
            "tailscale": {
                "enabled": true,
                "authKey": "tskey-auth-secret-123",
                "hostname": "manis-mbp",
                "controlUrl": "https://headscale.example.test",
                "exitNode": "exit-sg",
                "subnets": ["10.10.0.0/16",],
            },
        }"#;
        let doc = parse_document(input).expect("parse v2 jsonc");
        assert_eq!(doc.routing.mode.as_deref(), Some("global"));
        assert_eq!(doc.language.as_deref(), Some("zh-CN"));
        assert_eq!(doc.startup.launch_at_login, Some(false));
        assert_eq!(doc.startup.auto_connect, Some(true));
        let ts = doc.tailscale.as_ref().expect("tailscale present");
        assert!(ts.enabled);
        assert_eq!(ts.auth_key.as_deref(), Some("tskey-auth-secret-123"));
        assert_eq!(
            ts.control_url.as_deref(),
            Some("https://headscale.example.test")
        );

        let rendered = render_document(&doc).expect("render v2 jsonc");
        let reparsed = parse_document(&rendered).expect("reparse rendered jsonc");
        assert_eq!(reparsed, doc);
    }

    #[test]
    fn pasted_legacy_v1_jsonc_decodes_cleanly() {
        let v1 = r#"{
          "format": "manis-config-v1",
          "routing": { "mode": "rule" },
          "language": "en",
          "subscription": {
            "id": "source-1",
            "name": "Airport",
            "enabled": true,
            "url": "https://sub.example.test/api",
            "refresh": "daily",
            "proxyDns": ["https://dns.example.test/dns-query"]
          },
          "groups": [
            {
              "id": "group-1",
              "name": "Proxy",
              "strategy": "manual",
              "members": [
                { "from": "Airport", "node": "HK 01" }
              ]
            }
          ],
          "ruleSources": [
            {
              "id": "qx-rule-1",
              "name": "AI",
              "url": "https://rules.example.test/ai.list",
              "target": "Proxy",
              "enabled": true,
              "content": "<re-downloaded on import>"
            }
          ],
          "nodes": [
            { "id": "saved-1", "url": "vless://11111111-1111-4111-8111-111111111111@1.2.3.4:443#Node" }
          ],
          "state": {
            "tailscale.state": {
              "format": "manis-tailscale-v1",
              "enabled": "true",
              "hostname": "office-mac",
              "control-url": "https://hs.example.test"
            },
            "manual-routing-rules.state": {
              "format": "manis-manual-rules-v4",
              "legacy-direct-rules-migrated": "1",
              "rule": ["1", "DIRECT", "dst-port", "22"]
            }
          }
        }"#;
        let doc = parse_document(v1).expect("parse v1 jsonc");
        assert_eq!(doc.subscriptions.len(), 1);
        assert_eq!(doc.subscriptions[0].name, "Airport");
        assert_eq!(doc.groups[0].members[0].from, "subscription:source-1");
        assert_eq!(doc.rule_sources[0].content, None);
        assert_eq!(doc.nodes.len(), 1);
        assert_eq!(
            doc.tailscale.as_ref().and_then(|t| t.hostname.as_deref()),
            Some("office-mac")
        );
        assert_eq!(doc.manual_rules.as_ref().map(Vec::len), Some(1));
    }

    #[test]
    fn saves_privately_and_preserves_comments_on_replace_source() {
        let dir = tempfile::Builder::new()
            .prefix("manis-config-jsonc-")
            .tempdir()
            .expect("tempdir");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).expect("chmod");
        }
        let custom = "// keep my comment\n{\n  \"format\": \"manis-config-v2\",\n  \"language\": \"en\"\n}\n";
        replace_source(dir.path(), custom).expect("replace_source");
        assert_eq!(read_source(dir.path()).expect("read_source"), custom);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(dir.path().join(CONFIG_FILE_NAME))
                .expect("metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o077, 0);
        }
    }
}
