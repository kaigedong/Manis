use std::net::IpAddr;

use super::UNKNOWN_APP_KEY;

/// Normalizes a process name / executable path into a clean application-level label.
///
/// On macOS, extracts the outermost `.app` bundle name (merging Chrome/Electron helpers into their
/// host application). On Windows, strips `.exe`. When process metadata is unavailable, falls back
/// to `LAN (<ip>)` for non-loopback peers or [`UNKNOWN_APP_KEY`] for local system flows.
#[must_use]
pub fn normalize_app_name(
    process: Option<&str>,
    process_path: Option<&str>,
    source_ip: Option<&str>,
) -> String {
    if let Some(path) = process_path.map(str::trim).filter(|path| !path.is_empty())
        && let Some(bundle) = extract_macos_app_bundle(path)
    {
        return bundle.to_owned();
    }

    if let Some(raw_process) = process.map(str::trim).filter(|name| !name.is_empty()) {
        return clean_process_label(raw_process);
    }

    if let Some(path) = process_path.map(str::trim).filter(|path| !path.is_empty())
        && let Some(file_name) = path.rsplit(['/', '\\']).next().filter(|s| !s.is_empty())
    {
        return clean_process_label(file_name);
    }

    if let Some(ip_str) = source_ip.map(str::trim).filter(|ip| !ip.is_empty())
        && let Ok(ip) = ip_str.parse::<IpAddr>()
        && !ip.is_loopback()
        && !is_fake_ip(ip)
    {
        return format!("LAN ({ip})");
    }

    UNKNOWN_APP_KEY.to_owned()
}

fn extract_macos_app_bundle(path: &str) -> Option<&str> {
    let app_idx = path.find(".app/")?;
    let prefix = &path[..app_idx];
    let name = prefix.rsplit('/').next()?;
    (!name.is_empty()).then_some(name)
}

fn clean_process_label(raw: &str) -> String {
    let stripped = raw
        .strip_suffix(".exe")
        .or_else(|| raw.strip_suffix(".EXE"))
        .unwrap_or(raw)
        .trim();
    if let Some(base) = stripped.split(" Helper").next()
        && !base.trim().is_empty()
        && base.len() < stripped.len()
    {
        return base.trim().to_owned();
    }
    if let Some(base) = stripped.split(" (").next()
        && !base.trim().is_empty()
        && base.len() < stripped.len()
    {
        return base.trim().to_owned();
    }
    stripped.to_owned()
}

/// Extracts an aggregated root domain (eTLD+1) from a host string for privacy-preserving stats.
///
/// Strips any `:port` suffix, lowercases, skips raw IP literals (including Fake-IP `198.18.0.0/15`),
/// and recognizes common multi-part public suffixes (`.co.uk`, `.com.cn`, `.com.hk`, `.co.jp`, etc.).
#[must_use]
pub fn extract_root_domain(host: &str) -> Option<String> {
    let trimmed = host.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        return None;
    }
    let without_port = if trimmed.starts_with('[') {
        return None;
    } else if let Some((head, tail)) = trimmed.rsplit_once(':')
        && !head.contains(':')
        && tail.bytes().all(|byte| byte.is_ascii_digit())
    {
        head
    } else {
        trimmed
    };

    if without_port.parse::<IpAddr>().is_ok() {
        return None;
    }

    let lower = without_port.to_ascii_lowercase();
    let labels: Vec<&str> = lower.split('.').filter(|label| !label.is_empty()).collect();
    if labels.len() < 2 {
        return None;
    }

    let suffix_len = if labels.len() >= 3 && is_two_part_public_suffix(&labels[labels.len() - 2..])
    {
        3
    } else {
        2
    };
    let start = labels.len().saturating_sub(suffix_len);
    Some(labels[start..].join("."))
}

fn is_two_part_public_suffix(tail: &[&str]) -> bool {
    matches!(
        tail,
        ["co", "uk" | "jp" | "kr" | "nz" | "in" | "id" | "il" | "za"]
            | ["ac" | "gov" | "org" | "net" | "me", "uk" | "jp" | "cn"]
            | [
                "com" | "edu" | "org" | "net" | "gov",
                "cn" | "hk" | "tw" | "au" | "sg" | "br" | "mx" | "tr" | "my"
            ]
            | ["ne" | "or" | "go", "jp"]
    )
}

/// Returns whether an IP address lies in Mihomo's RFC 2544 Fake-IP range (`198.18.0.0/15`).
#[must_use]
pub const fn is_fake_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            octets[0] == 198 && (octets[1] == 18 || octets[1] == 19)
        }
        IpAddr::V6(_) => false,
    }
}

/// Converts Unix epoch days (0 = 1970-01-01) to proleptic Gregorian `(year, month, day)`.
#[must_use]
pub const fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097).cast_unsigned();
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe.cast_signed() + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "Gregorian month is in 1..=12 and day is in 1..=31"
    )]
    (year, m as u32, d as u32)
}

/// Converts proleptic Gregorian `(year, month, day)` to Unix epoch days (0 = 1970-01-01).
#[must_use]
pub const fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400).cast_unsigned();
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe.cast_signed() - 719_468
}

/// Returns the number of calendar days in `(year, month)` (`month` in `1..=12`).
#[must_use]
pub const fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Computes the local Unix epoch day on which the active monthly billing cycle started.
///
/// `reset_day` is clamped into `1..=31`, and automatically clamps to the last day of shorter
/// months (for example, `reset_day = 31` resets on Feb 28 in non-leap years and Feb 29 in leap
/// years).
#[must_use]
pub fn billing_cycle_start_day(local_day: i64, reset_day: u8) -> i64 {
    let target_day = u32::from(reset_day.clamp(1, 31));
    let (year, month, day) = civil_from_days(local_day);
    let this_month_reset = target_day.min(days_in_month(year, month));
    if day >= this_month_reset {
        days_from_civil(year, month, this_month_reset)
    } else {
        let (prev_year, prev_month) = if month == 1 {
            (year - 1, 12)
        } else {
            (year, month - 1)
        };
        let prev_reset = target_day.min(days_in_month(prev_year, prev_month));
        days_from_civil(prev_year, prev_month, prev_reset)
    }
}
