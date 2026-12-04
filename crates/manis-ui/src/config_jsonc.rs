//! Single-source-of-truth JSONC configuration store (`config.jsonc`).
//!
//! All user configuration lives in one private `0o600` JSONC file (`config.jsonc`).
//! Comments and trailing commas are supported via `jsonc-parser`.
//!
//! Routing rules (`manual`, `remote`, and `local` groups) live in one ordered `rules` array
//! whose element order *is* the evaluation priority order, with the fallback policy in `final`.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub(crate) const CONFIG_FILE_NAME: &str = "config.jsonc";
pub(crate) const CONFIG_FORMAT: &str = "manis-config-v2";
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
    pub rules: Vec<RuleGroupEntry>,
    #[serde(rename = "final", default, skip_serializing_if = "Option::is_none")]
    pub final_rule: Option<FinalRuleRecord>,
    #[serde(default, skip_serializing_if = "NodeSelectionsRecord::is_empty")]
    pub node_selections: NodeSelectionsRecord,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proxy_dns: Vec<ProxyDnsRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tailscale: Option<TailscaleRecord>,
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
            rules: Vec::new(),
            final_rule: None,
            node_selections: NodeSelectionsRecord::default(),
            proxy_dns: Vec::new(),
            tailscale: None,
        }
    }
}

impl ConfigDocument {
    #[must_use]
    pub(crate) fn has_manual_rules_configured(&self) -> bool {
        self.final_rule.is_some()
            || self
                .rules
                .iter()
                .any(|entry| matches!(entry, RuleGroupEntry::Manual { .. }))
    }
}

fn default_format() -> String {
    CONFIG_FORMAT.to_owned()
}

const fn default_true() -> bool {
    true
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if passes fields by reference"
)]
const fn is_true(value: &bool) -> bool {
    *value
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

/// One ordered rule group entry in `config.jsonc`'s top-level `rules` pipeline.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub(crate) enum RuleGroupEntry {
    Manual {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        items: Vec<ManualRuleRecord>,
    },
    #[serde(rename_all = "camelCase")]
    Remote {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        url: String,
        target: String,
        #[serde(default = "default_true")]
        enabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        refresh: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last_success: Option<u64>,
    },
    #[serde(rename_all = "camelCase")]
    Local {
        id: String,
        name: String,
        target: String,
        #[serde(default = "default_true")]
        enabled: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        items: Vec<ManualRuleRecord>,
    },
}

impl RuleGroupEntry {
    #[must_use]
    pub(crate) fn group_id(&self) -> &str {
        match self {
            Self::Manual { .. } => crate::mihomo::MANUAL_ROUTING_RULE_GROUP_ID,
            Self::Remote { id, .. } | Self::Local { id, .. } => id.as_str(),
        }
    }
}

/// Top-level fallback rule (`"final": "Proxy"` when enabled, or `{ "target": "...", "enabled": false }`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum FinalRuleRecord {
    Target(String),
    Detailed {
        target: String,
        #[serde(default = "default_true")]
        enabled: bool,
    },
}

impl FinalRuleRecord {
    #[must_use]
    pub(crate) fn new(target: String, enabled: bool) -> Self {
        if enabled {
            Self::Target(target)
        } else {
            Self::Detailed { target, enabled }
        }
    }

    #[must_use]
    pub(crate) fn target(&self) -> &str {
        match self {
            Self::Target(target) | Self::Detailed { target, .. } => target.as_str(),
        }
    }

    #[must_use]
    pub(crate) const fn is_enabled(&self) -> bool {
        match self {
            Self::Target(_) => true,
            Self::Detailed { enabled, .. } => *enabled,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ManualRuleRecord {
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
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
    if let Some(format_value) = root.get("format")
        && format_value.as_str() != Some(CONFIG_FORMAT)
    {
        return Err(ConfigError::InvalidFormat);
    }
    let mut doc: ConfigDocument = serde_json::from_value(serde_json::Value::Object(root))
        .map_err(|_| ConfigError::InvalidFormat)?;
    resolve_friendly_member_sources(&mut doc);
    CONFIG_FORMAT.clone_into(&mut doc.format);
    Ok(doc)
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
    parse_document(source)?;
    let _guard = config_lock()?;
    write_source(directory, source)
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
        && (metadata.file_type().is_symlink() || !metadata.is_file())
    {
        return Err(ConfigError::UnsafePath);
    }
    manis_profile::write_private_atomic(directory, CONFIG_FILE_NAME, source.as_bytes())
        .map(|_| ())
        .map_err(|error| match error {
            manis_profile::WriteError::InvalidRuntimePath
            | manis_profile::WriteError::InvalidFileName
            | manis_profile::WriteError::RuntimeDirSymlink
            | manis_profile::WriteError::RuntimeDirNotDirectory
            | manis_profile::WriteError::FinalPathSymlink
            | manis_profile::WriteError::FinalPathNotFile => ConfigError::UnsafePath,
            manis_profile::WriteError::Io(_) => ConfigError::Unavailable,
        })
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
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(ConfigError::UnsafePath);
            }
            Ok(())
        }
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
    let mut bytes = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ConfigError::Unavailable)?;
    if bytes.len() as u64 > max_bytes {
        return Err(ConfigError::Oversized);
    }
    String::from_utf8(bytes).map_err(|_| ConfigError::InvalidFormat)
}

/// Allows human-written policy group members to reference subscriptions or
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
            "rules": [
                {
                    "type": "manual",
                    "items": [
                        { "target": "DIRECT", "conditions": [{ "kind": "dst-port", "parameter": "22" }] },
                    ],
                },
                {
                    "type": "remote",
                    "id": "qx-rule-1",
                    "name": "AI",
                    "url": "https://rules.example.test/ai.list",
                    "target": "Proxy",
                    "refresh": "12h",
                },
                {
                    "type": "local",
                    "id": "local-rule-1",
                    "name": "LAN",
                    "target": "DIRECT",
                    "items": [
                        { "conditions": [{ "kind": "geoip", "parameter": "CN" }] },
                    ],
                },
            ],
            "final": "Proxy",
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
        assert_eq!(doc.rules.len(), 3);
        assert_eq!(doc.rules[0].group_id(), "manual");
        assert_eq!(doc.rules[1].group_id(), "qx-rule-1");
        assert_eq!(doc.rules[2].group_id(), "local-rule-1");
        assert_eq!(
            doc.final_rule,
            Some(FinalRuleRecord::Target("Proxy".to_owned()))
        );
        let ts = doc.tailscale.as_ref().expect("tailscale present");
        assert!(ts.enabled);
        assert_eq!(ts.auth_key.as_deref(), Some("tskey-auth-secret-123"));
        assert_eq!(
            ts.control_url.as_deref(),
            Some("https://headscale.example.test")
        );

        let rendered = render_document(&doc).expect("render v2 jsonc");
        assert!(rendered.contains("\"final\": \"Proxy\""), "{rendered}");
        let reparsed = parse_document(&rendered).expect("reparse rendered jsonc");
        assert_eq!(reparsed, doc);
    }

    #[test]
    fn disabled_final_rule_round_trips_and_friendly_member_sources_resolve() {
        let input = r#"{
            "format": "manis-config-v2",
            "subscriptions": [
                { "id": "source-1", "name": "Airport", "url": "https://sub.example.test/api" }
            ],
            "groups": [
                {
                    "id": "policy-1",
                    "name": "Proxy",
                    "strategy": "manual",
                    "members": [{ "from": "Airport", "node": "HK 01" }]
                }
            ],
            "final": { "target": "DIRECT", "enabled": false }
        }"#;
        let doc = parse_document(input).expect("parse v2 jsonc");
        assert_eq!(doc.groups[0].members[0].from, "subscription:source-1");
        assert_eq!(
            doc.final_rule,
            Some(FinalRuleRecord::Detailed {
                target: "DIRECT".to_owned(),
                enabled: false,
            })
        );
        let rendered = render_document(&doc).expect("render");
        assert_eq!(parse_document(&rendered).expect("reparse"), doc);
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
