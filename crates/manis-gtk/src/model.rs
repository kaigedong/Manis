//! Cross-platform view-model formatting, sparkline normalization, rule-pipeline drag-drop
//! reordering, Omarchy theme palette parsing, and bilingual UI copy.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::collections::BTreeMap;
use std::env;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Active primary workspace in the sidebar.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WorkspaceTab {
    #[default]
    Nodes,
    Rules,
    Activity,
    Diagnostics,
    Settings,
}

impl WorkspaceTab {
    /// Ordered list of all 5 aligned workspaces.
    pub const ALL: [Self; 5] = [
        Self::Nodes,
        Self::Rules,
        Self::Activity,
        Self::Diagnostics,
        Self::Settings,
    ];

    /// Stable stack page identifier.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Nodes => "nodes",
            Self::Rules => "rules",
            Self::Activity => "activity",
            Self::Diagnostics => "diagnostics",
            Self::Settings => "settings",
        }
    }

    /// Parses a workspace tab identifier (`nodes`, `rules`, `activity`, `diagnostics`, `settings`).
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "nodes" => Some(Self::Nodes),
            "rules" => Some(Self::Rules),
            "activity" => Some(Self::Activity),
            "diagnostics" => Some(Self::Diagnostics),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }

    /// Standard freedesktop/Adwaita symbolic icon name (zero emojis).
    #[must_use]
    pub const fn icon_name(self) -> &'static str {
        match self {
            Self::Nodes => "network-vpn-symbolic",
            Self::Rules => "view-list-symbolic",
            Self::Activity => "network-transmit-receive-symbolic",
            Self::Diagnostics => "utilities-terminal-symbolic",
            Self::Settings => "emblem-system-symbolic",
        }
    }

    /// Localized workspace title.
    #[must_use]
    pub const fn title(self, zh: bool) -> &'static str {
        match (self, zh) {
            (Self::Nodes, true) => "节点",
            (Self::Nodes, false) => "Nodes",
            (Self::Rules, true) => "分流规则",
            (Self::Rules, false) => "Routing Rules",
            (Self::Activity, true) => "网络活动",
            (Self::Activity, false) => "Activity",
            (Self::Diagnostics, true) => "诊断中心",
            (Self::Diagnostics, false) => "Diagnostics",
            (Self::Settings, true) => "配置与系统",
            (Self::Settings, false) => "Settings",
        }
    }
}

/// Appearance palette mode persisted per-device in `cache/ui-state.json`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    /// Follows desktop dark/light preference using Carbon Studio (dark) / Porcelain Paper (light).
    #[default]
    System,
    /// Carbon Studio dark matte graphite palette.
    Dark,
    /// Porcelain Paper clean daylight palette.
    Light,
    /// Syncs live with Omarchy's active desktop theme (`colors.toml`), falling back to Carbon Dark.
    Omarchy,
}

impl ThemePreference {
    /// Ordered selectable theme modes.
    pub const ALL: [Self; 4] = [Self::System, Self::Dark, Self::Light, Self::Omarchy];

    /// Parses a wire/env theme preference key.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "system" => Some(Self::System),
            "dark" | "carbon" => Some(Self::Dark),
            "light" | "porcelain" => Some(Self::Light),
            "omarchy" => Some(Self::Omarchy),
            _ => None,
        }
    }

    /// Localized short button label.
    #[must_use]
    pub const fn label(self, zh: bool) -> &'static str {
        match (self, zh) {
            (Self::System, true) => "跟随系统",
            (Self::System, false) => "System",
            (Self::Dark, true) => "深色",
            (Self::Dark, false) => "Dark",
            (Self::Light, true) => "浅色",
            (Self::Light, false) => "Light",
            (Self::Omarchy, _) => "Omarchy",
        }
    }

    /// Cycles to the next appearance mode for quick header toggling.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::System => Self::Dark,
            Self::Dark => Self::Light,
            Self::Light => Self::Omarchy,
            Self::Omarchy => Self::System,
        }
    }
}

/// Pure drag-and-drop reordering helper for the priority rule pipeline.
///
/// Removes `dragged_id` from `order` and inserts it immediately before or after `target_id`.
/// Returns `None` when the drag is a no-op or either identifier is unknown.
#[must_use]
pub fn reorder_pipeline_ids(
    order: &[String],
    dragged_id: &str,
    target_id: &str,
    place_after: bool,
) -> Option<Vec<String>> {
    if dragged_id == target_id {
        return None;
    }
    let from_idx = order.iter().position(|id| id == dragged_id)?;
    let _target_exists = order.iter().position(|id| id == target_id)?;

    let mut next = order.to_vec();
    let moved = next.remove(from_idx);
    let target_idx = next.iter().position(|id| id == target_id)?;
    let insert_idx = if place_after {
        target_idx + 1
    } else {
        target_idx
    };
    next.insert(insert_idx, moved);

    if next == order { None } else { Some(next) }
}

/// Parses key-value color entries (`key = "#rrggbb"` or `mode = "dark"`) from Omarchy's `colors.toml`.
#[must_use]
pub fn parse_omarchy_colors_toml(content: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for raw_line in content.lines() {
        let line = raw_line.split('#').next().unwrap_or(raw_line).trim();
        let line = if raw_line.contains("=\"#") || raw_line.contains("= \"#") {
            // Preserve hex values inside quotes; strip trailing comment after closing quote.
            raw_line.trim()
        } else {
            line
        };
        let Some((key_raw, val_raw)) = line.split_once('=') else {
            continue;
        };
        let key = key_raw.trim();
        if key.is_empty() {
            continue;
        }
        let val_trimmed = val_raw.trim();
        let value = if let Some(rest) = val_trimmed.strip_prefix('"') {
            rest.split('"').next().unwrap_or_default().trim()
        } else if let Some(rest) = val_trimmed.strip_prefix('\'') {
            rest.split('\'').next().unwrap_or_default().trim()
        } else {
            val_trimmed.split_whitespace().next().unwrap_or_default()
        };
        if !value.is_empty() {
            map.insert(key.to_owned(), value.to_owned());
        }
    }
    map
}

/// Detects Wayland tiling window managers (Hyprland / Sway) for compact tiling-native chrome.
#[must_use]
pub fn is_tiling_wayland_session() -> bool {
    is_tiling_env(|key| env::var_os(key).is_some())
}

#[must_use]
pub fn is_tiling_env(has_var: impl Fn(&str) -> bool) -> bool {
    has_var("HYPRLAND_INSTANCE_SIGNATURE") || has_var("SWAYSOCK")
}

/// Returns `true` when the active language preference resolves to Simplified Chinese.
#[must_use]
pub fn is_chinese_language(language_key: &str) -> bool {
    match language_key.trim().to_ascii_lowercase().as_str() {
        "zh" | "zh-cn" | "zh-hans" | "chinese" => true,
        "en" | "en-us" | "en-gb" | "english" => false,
        _ => sys_locale_prefers_zh(),
    }
}

fn sys_locale_prefers_zh() -> bool {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = env::var(key) {
            let lowered = value.trim().to_ascii_lowercase();
            if !lowered.is_empty() && lowered != "c" && lowered != "posix" {
                return lowered.starts_with("zh");
            }
        }
    }
    false
}

/// Bilingual inline copy selector.
#[must_use]
pub const fn tr<'a>(zh: bool, zh_text: &'a str, en_text: &'a str) -> &'a str {
    if zh { zh_text } else { en_text }
}

/// Human-readable byte formatter (binary units, tabular-num friendly).
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    #[allow(clippy::cast_precision_loss)]
    let value = bytes as f64;
    if value >= GIB {
        format!("{:.2} GB", value / GIB)
    } else if value >= MIB {
        format!("{:.1} MB", value / MIB)
    } else if value >= KIB {
        format!("{:.1} KB", value / KIB)
    } else {
        format!("{bytes} B")
    }
}

/// Human-readable throughput rate formatter.
#[must_use]
pub fn format_rate(bytes_per_sec: u64) -> String {
    format!("{}/s", format_bytes(bytes_per_sec))
}

/// Normalizes `(download_bps, upload_bps)` history into `[0.0, 1.0]` Y coordinates for sparklines.
#[cfg(test)]
#[must_use]
pub fn normalize_sparkline_samples(samples: &[(u64, u64)]) -> Vec<(f64, f64)> {
    if samples.is_empty() {
        return vec![(0.0, 0.0), (0.0, 0.0)];
    }
    let peak = samples
        .iter()
        .map(|(down, up)| (*down).max(*up))
        .max()
        .unwrap_or(0)
        .max(1024);
    #[allow(clippy::cast_precision_loss)]
    let denom = peak as f64;
    let mut normalized: Vec<(f64, f64)> = samples
        .iter()
        .map(|(down, up)| {
            #[allow(clippy::cast_precision_loss)]
            let d = (*down as f64 / denom).clamp(0.0, 1.0);
            #[allow(clippy::cast_precision_loss)]
            let u = (*up as f64 / denom).clamp(0.0, 1.0);
            (d, u)
        })
        .collect();
    if normalized.len() == 1 {
        normalized.push(normalized[0]);
    }
    normalized
}

/// Maps proxy mode wire values to localized display labels.
#[must_use]
pub fn proxy_mode_label(mode: &str, zh: bool) -> &'static str {
    match mode.trim().to_ascii_lowercase().as_str() {
        "system" => tr(zh, "系统代理", "System Proxy"),
        "tun" => tr(zh, "TUN 接管", "TUN Mode"),
        _ => tr(zh, "未接管", "Off"),
    }
}

/// Maps policy strategy wire names to localized human labels.
#[must_use]
pub fn strategy_label(strategy: &str, zh: bool) -> &'static str {
    match strategy.trim().to_ascii_lowercase().as_str() {
        "latency" | "url-test" => tr(zh, "自动测速", "Auto-Fast"),
        "fallback" => tr(zh, "故障转移", "Fallback"),
        "load-balance" => tr(zh, "负载均衡", "Load Balance"),
        _ => tr(zh, "手动选择", "Manual"),
    }
}

/// Latency tier semantic CSS class name.
#[allow(dead_code)]
#[must_use]
pub const fn latency_css_class(latency_ms: Option<u64>) -> &'static str {
    match latency_ms {
        Some(ms) if ms < 120 => "manis-pill-ok",
        Some(ms) if ms < 320 => "manis-pill-warn",
        Some(_) => "manis-pill-err",
        None => "manis-pill-muted",
    }
}

/// Current wall-clock UNIX timestamp in seconds.
#[must_use]
pub fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Formats how long ago a latency measurement occurred (`刚刚`/`15秒前`/`3分前`/`2小时前`/`1天前`).
#[must_use]
pub fn format_latency_age(
    measured_at_unix_secs: Option<u64>,
    now_unix_secs: u64,
    zh: bool,
) -> Option<String> {
    let ts = measured_at_unix_secs.filter(|&v| v > 0)?;
    let delta = now_unix_secs.saturating_sub(ts);
    let label = if delta < 10 {
        tr(zh, "刚刚", "now").to_owned()
    } else if delta < 60 {
        if zh {
            format!("{delta}秒前")
        } else {
            format!("{delta}s ago")
        }
    } else if delta < 3600 {
        let mins = delta / 60;
        if zh {
            format!("{mins}分前")
        } else {
            format!("{mins}m ago")
        }
    } else if delta < 86_400 {
        let hours = delta / 3600;
        if zh {
            format!("{hours}小时前")
        } else {
            format!("{hours}h ago")
        }
    } else {
        let days = delta / 86_400;
        if zh {
            format!("{days}天前")
        } else {
            format!("{days}d ago")
        }
    };
    Some(label)
}

/// Formats an inline latency + relative age string (e.g., `"42 ms · 刚刚"` or `"42 ms"`).
#[must_use]
pub fn format_inline_latency_with_age(
    latency_ms: u64,
    measured_at_unix_secs: Option<u64>,
    now_unix_secs: u64,
    zh: bool,
) -> String {
    match format_latency_age(measured_at_unix_secs, now_unix_secs, zh) {
        Some(age) => format!("{latency_ms} ms · {age}"),
        None => format!("{latency_ms} ms"),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        WorkspaceTab, format_bytes, format_inline_latency_with_age, format_latency_age,
        format_rate, is_tiling_env, latency_css_class, normalize_sparkline_samples,
        parse_omarchy_colors_toml, reorder_pipeline_ids,
    };

    #[test]
    fn sparkline_normalization_bounds_values() {
        let empty = normalize_sparkline_samples(&[]);
        assert_eq!(empty.len(), 2);
        assert_eq!(empty[0], (0.0, 0.0));

        let scaled = normalize_sparkline_samples(&[(0, 512), (2048, 1024)]);
        assert_eq!(scaled.len(), 2);
        assert!((scaled[1].0 - 1.0).abs() < f64::EPSILON);
        assert!((scaled[1].1 - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn tiling_wm_detection_identifies_hyprland_and_sway() {
        assert!(is_tiling_env(|k| k == "HYPRLAND_INSTANCE_SIGNATURE"));
        assert!(is_tiling_env(|k| k == "SWAYSOCK"));
        assert!(!is_tiling_env(|_| false));
    }

    #[test]
    fn pipeline_drag_drop_reorders_cleanly() {
        let order = vec![
            "manual".to_owned(),
            "local-rule-1".to_owned(),
            "qx-rule-1".to_owned(),
            "qx-rule-2".to_owned(),
        ];

        // Drag last item above first item.
        assert_eq!(
            reorder_pipeline_ids(&order, "qx-rule-2", "manual", false),
            Some(vec![
                "qx-rule-2".to_owned(),
                "manual".to_owned(),
                "local-rule-1".to_owned(),
                "qx-rule-1".to_owned(),
            ])
        );

        // Drag first item below third item.
        assert_eq!(
            reorder_pipeline_ids(&order, "manual", "qx-rule-1", true),
            Some(vec![
                "local-rule-1".to_owned(),
                "qx-rule-1".to_owned(),
                "manual".to_owned(),
                "qx-rule-2".to_owned(),
            ])
        );

        // Dropping onto self or keeping same effective position is a no-op.
        assert_eq!(
            reorder_pipeline_ids(&order, "manual", "manual", false),
            None
        );
        assert_eq!(
            reorder_pipeline_ids(&order, "manual", "local-rule-1", false),
            None
        );
        assert_eq!(
            reorder_pipeline_ids(&order, "missing", "manual", false),
            None
        );
    }

    #[test]
    fn omarchy_colors_toml_parser_reads_quoted_hex_values() {
        let sample = r##"
mode = "dark"
accent = "#f38d70" # warm accent
background = "#2c2525"
dark_background = "#211b1b"
foreground = "#e6d9db"
"##;
        let parsed = parse_omarchy_colors_toml(sample);
        assert_eq!(parsed.get("mode").map(String::as_str), Some("dark"));
        assert_eq!(parsed.get("accent").map(String::as_str), Some("#f38d70"));
        assert_eq!(
            parsed.get("background").map(String::as_str),
            Some("#2c2525")
        );
        assert_eq!(
            parsed.get("foreground").map(String::as_str),
            Some("#e6d9db")
        );
    }

    #[test]
    fn formatting_and_zero_emoji_workspace_labels() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_rate(1_048_576), "1.0 MB/s");
        assert_eq!(latency_css_class(Some(42)), "manis-pill-ok");
        assert_eq!(latency_css_class(Some(220)), "manis-pill-warn");
        assert_eq!(latency_css_class(Some(500)), "manis-pill-err");
        assert_eq!(latency_css_class(None), "manis-pill-muted");

        for tab in WorkspaceTab::ALL {
            for zh in [false, true] {
                let title = tab.title(zh);
                assert!(!title.is_empty());
                assert!(
                    !title
                        .chars()
                        .any(|c| matches!(c as u32, 0x1F300..=0x1FAFF | 0x2600..=0x27BF)),
                    "workspace title must not contain emojis: {title}"
                );
            }
        }
    }

    #[test]
    fn latency_age_formatting_covers_zh_and_en_buckets() {
        let now = 2_000_000u64;
        assert_eq!(format_latency_age(None, now, true), None);
        assert_eq!(format_latency_age(Some(0), now, false), None);
        assert_eq!(
            format_latency_age(Some(now - 5), now, true).as_deref(),
            Some("刚刚")
        );
        assert_eq!(
            format_latency_age(Some(now - 5), now, false).as_deref(),
            Some("now")
        );
        assert_eq!(
            format_latency_age(Some(now - 25), now, true).as_deref(),
            Some("25秒前")
        );
        assert_eq!(
            format_latency_age(Some(now - 25), now, false).as_deref(),
            Some("25s ago")
        );
        assert_eq!(
            format_latency_age(Some(now - 180), now, true).as_deref(),
            Some("3分前")
        );
        assert_eq!(
            format_latency_age(Some(now - 180), now, false).as_deref(),
            Some("3m ago")
        );
        assert_eq!(
            format_latency_age(Some(now - 7200), now, true).as_deref(),
            Some("2小时前")
        );
        assert_eq!(
            format_latency_age(Some(now - 7200), now, false).as_deref(),
            Some("2h ago")
        );
        assert_eq!(
            format_latency_age(Some(now - 172_800), now, true).as_deref(),
            Some("2天前")
        );
        assert_eq!(
            format_latency_age(Some(now - 172_800), now, false).as_deref(),
            Some("2d ago")
        );
        assert_eq!(
            format_inline_latency_with_age(42, Some(now - 5), now, true),
            "42 ms · 刚刚"
        );
        assert_eq!(format_inline_latency_with_age(42, None, now, true), "42 ms");
    }
}
