use std::collections::BTreeSet;
use std::net::IpAddr;
use std::path::Path;

use serde_json::Value;

const MAX_EXCLUDE_FILTER_BYTES: usize = 1024;
const MAX_PROVIDER_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Builds a Mihomo `exclude-filter` regex that excludes loopback or unspecified placeholder proxies
/// (such as `127.0.0.1`, `localhost`, `::1`, `0.0.0.0`) found in cached provider YAML files.
///
/// Numeric runs inside detected loopback proxy names (for example remaining traffic counters or
/// expiry dates) are generalized to `\d+(?:\.\d+)?` only when the resulting pattern does not match
/// any non-loopback proxy across the scanned providers.
#[must_use]
pub fn loopback_proxy_exclude_filter_from_provider_files<'a>(
    paths: impl IntoIterator<Item = &'a Path>,
) -> Option<String> {
    let mut yaml_docs = Vec::new();
    for path in paths {
        let Ok(metadata) = std::fs::metadata(path) else {
            continue;
        };
        if !metadata.is_file() || metadata.len() > MAX_PROVIDER_FILE_BYTES {
            continue;
        }
        if let Ok(contents) = std::fs::read_to_string(path) {
            yaml_docs.push(contents);
        }
    }
    loopback_proxy_exclude_filter_from_yamls(yaml_docs.iter().map(String::as_str))
}

/// Builds a Mihomo `exclude-filter` regex for loopback/unspecified placeholder proxies found in one
/// or more Clash/Mihomo provider YAML documents.
#[must_use]
pub fn loopback_proxy_exclude_filter_from_yamls<'a>(
    documents: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    let mut loopback_names = Vec::new();
    let mut loopback_seen = BTreeSet::new();
    let mut non_loopback_names = Vec::new();

    for yaml in documents {
        collect_provider_proxies(
            yaml,
            &mut loopback_names,
            &mut loopback_seen,
            &mut non_loopback_names,
        );
    }
    build_exclude_filter(&loopback_names, &non_loopback_names)
}

fn collect_provider_proxies(
    yaml: &str,
    loopback_names: &mut Vec<String>,
    loopback_seen: &mut BTreeSet<String>,
    non_loopback_names: &mut Vec<String>,
) {
    let Ok(Value::Object(root)) = serde_saphyr::from_str::<Value>(yaml) else {
        return;
    };
    let Some(Value::Array(proxies)) = root.get("proxies") else {
        return;
    };
    for entry in proxies {
        let Some(object) = entry.as_object() else {
            continue;
        };
        let Some(name) = object
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty() && !value.chars().any(char::is_control))
        else {
            continue;
        };
        let Some(server) = object.get("server").and_then(Value::as_str) else {
            continue;
        };
        if is_loopback_or_unspecified_server(server) {
            if loopback_seen.insert(name.to_owned()) {
                loopback_names.push(name.to_owned());
            }
        } else {
            non_loopback_names.push(name.to_owned());
        }
    }
}

fn is_loopback_or_unspecified_server(server: &str) -> bool {
    let trimmed = server.trim();
    let host = trimmed
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(trimmed);
    if host.eq_ignore_ascii_case("localhost") || host.eq_ignore_ascii_case("localhost.") {
        return true;
    }
    host.parse::<IpAddr>()
        .is_ok_and(|address| address.is_loopback() || address.is_unspecified())
}

fn build_exclude_filter(
    loopback_names: &[String],
    non_loopback_names: &[String],
) -> Option<String> {
    if loopback_names.is_empty() {
        return None;
    }
    let mut patterns = Vec::new();
    let mut seen_patterns = BTreeSet::new();
    for name in loopback_names {
        let pattern = pattern_for_loopback_name(name, non_loopback_names);
        if seen_patterns.insert(pattern.clone()) {
            patterns.push(pattern);
        }
    }
    let mut combined = String::from("^(?:");
    let mut count = 0usize;
    for pattern in patterns {
        let separator = usize::from(count > 0);
        // Reserve 2 bytes for the closing `)$`.
        if combined.len() + separator + pattern.len() + 2 > MAX_EXCLUDE_FILTER_BYTES {
            break;
        }
        if count > 0 {
            combined.push('|');
        }
        combined.push_str(&pattern);
        count += 1;
    }
    if count == 0 {
        return None;
    }
    combined.push_str(")$");
    Some(combined)
}

fn pattern_for_loopback_name(name: &str, non_loopback_names: &[String]) -> String {
    let template = NumericTemplate::from_name(name);
    if template.can_generalize()
        && non_loopback_names
            .iter()
            .all(|candidate| !template.matches(candidate))
    {
        template.to_regex()
    } else {
        escape_regex(name)
    }
}

struct NumericTemplate {
    /// Literal segments interleaved with numeric runs: `literals.len() == numeric_slots + 1`.
    literals: Vec<String>,
}

impl NumericTemplate {
    fn from_name(name: &str) -> Self {
        let mut literals = Vec::new();
        let mut current = String::new();
        let bytes = name.as_bytes();
        let mut index = 0usize;
        while index < bytes.len() {
            if bytes[index].is_ascii_digit() {
                literals.push(std::mem::take(&mut current));
                while index < bytes.len() && bytes[index].is_ascii_digit() {
                    index += 1;
                }
                if index + 1 < bytes.len()
                    && bytes[index] == b'.'
                    && bytes[index + 1].is_ascii_digit()
                {
                    index += 1;
                    while index < bytes.len() && bytes[index].is_ascii_digit() {
                        index += 1;
                    }
                }
            } else {
                let ch = name[index..]
                    .chars()
                    .next()
                    .expect("index is always on a UTF-8 char boundary");
                current.push(ch);
                index += ch.len_utf8();
            }
        }
        literals.push(current);
        Self { literals }
    }

    fn can_generalize(&self) -> bool {
        self.literals.len() > 1
            && self
                .literals
                .iter()
                .any(|segment| !segment.trim().is_empty())
    }

    fn matches(&self, candidate: &str) -> bool {
        let Some(mut rest) = candidate.strip_prefix(&self.literals[0]) else {
            return false;
        };
        for literal in &self.literals[1..] {
            let Some(after_number) = strip_leading_number(rest) else {
                return false;
            };
            let Some(after_literal) = after_number.strip_prefix(literal.as_str()) else {
                return false;
            };
            rest = after_literal;
        }
        rest.is_empty()
    }

    fn to_regex(&self) -> String {
        let mut out = String::new();
        for (index, literal) in self.literals.iter().enumerate() {
            if index > 0 {
                out.push_str(r"\d+(?:\.\d+)?");
            }
            out.push_str(&escape_regex(literal));
        }
        out
    }
}

fn strip_leading_number(value: &str) -> Option<&str> {
    let bytes = value.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index == 0 {
        return None;
    }
    if index + 1 < bytes.len() && bytes[index] == b'.' && bytes[index + 1].is_ascii_digit() {
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
    }
    Some(&value[index..])
}

fn escape_regex(literal: &str) -> String {
    let mut escaped = String::with_capacity(literal.len());
    for ch in literal.chars() {
        if matches!(
            ch,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$'
        ) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excludes_loopback_placeholder_nodes_and_generalizes_counters_safely() {
        let yaml = r"
proxies:
  - {name: '剩余流量：92.74 GB', type: ss, server: 127.0.0.1, port: 80}
  - {name: '距离下次重置剩余：18 天', type: ss, server: 127.0.0.1, port: 80}
  - {name: '套餐到期：2027-11-21', type: ss, server: localhost, port: 80}
  - {name: '防失联 naiufabu.com', type: ss, server: '::1', port: 80}
  - {name: 'HK 01', type: ss, server: hk1.example.com, port: 443}
  - {name: 'HK 02', type: ss, server: hk2.example.com, port: 443}
";
        let filter = loopback_proxy_exclude_filter_from_yamls([yaml]).expect("filter generated");
        assert_eq!(
            filter,
            r"^(?:剩余流量：\d+(?:\.\d+)? GB|距离下次重置剩余：\d+(?:\.\d+)? 天|套餐到期：\d+(?:\.\d+)?-\d+(?:\.\d+)?-\d+(?:\.\d+)?|防失联 naiufabu\.com)$"
        );
    }

    #[test]
    fn avoids_generalizing_numbers_when_pattern_would_collide_with_real_proxy() {
        let yaml = r"
proxies:
  - {name: 'HK 99', type: ss, server: 127.0.0.1, port: 80}
  - {name: 'HK 01', type: ss, server: hk1.example.com, port: 443}
";
        let filter = loopback_proxy_exclude_filter_from_yamls([yaml]).expect("filter generated");
        assert_eq!(filter, r"^(?:HK 99)$");
    }

    #[test]
    fn returns_none_when_no_loopback_proxies_exist() {
        let yaml = r"
proxies:
  - {name: 'HK 01', type: ss, server: hk1.example.com, port: 443}
";
        assert_eq!(loopback_proxy_exclude_filter_from_yamls([yaml]), None);
    }
}
