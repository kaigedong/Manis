//! Cached parsed view and O(1) lookup index for remote Quantumult X / Clash rule sources.
//!
//! Parsing tens of thousands of remote rule lines on every GPUI frame stalls 120Hz rendering and
//! churns tens of megabytes of short-lived heap allocations. Caching the parsed rules and
//! pre-indexed lookup sets keyed by content digest turns both rule rendering and Activity
//! connection attribution into O(1) operations.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use manis_profile::{QxRule, QxRuleKind, QxRuleList};

use super::StoredQxRuleSource;

const MAX_CACHED_RULE_SOURCES: usize = 32;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct RuleSourceCacheKey {
    id: String,
    len: usize,
    digest: u64,
}

/// Pre-parsed remote rule list with O(1) lookup tables for Activity attribution.
#[derive(Debug)]
pub(crate) struct ParsedQxRuleIndex {
    pub(crate) rules: Vec<QxRule>,
    pub(crate) samples: Vec<String>,
    domains: HashSet<String>,
    domain_suffixes: HashSet<String>,
    domain_keywords: HashSet<String>,
}

impl ParsedQxRuleIndex {
    fn from_content(content: &str) -> Self {
        let parsed = QxRuleList::parse(content);
        let samples = parsed
            .rules
            .iter()
            .take(2)
            .map(|rule| rule.value.clone())
            .collect();
        let mut domains = HashSet::new();
        let mut domain_suffixes = HashSet::new();
        let mut domain_keywords = HashSet::new();
        for rule in &parsed.rules {
            match rule.kind {
                QxRuleKind::Domain => {
                    domains.insert(rule.value.clone());
                }
                QxRuleKind::DomainSuffix => {
                    domain_suffixes.insert(rule.value.clone());
                }
                QxRuleKind::DomainKeyword => {
                    domain_keywords.insert(rule.value.clone());
                }
            }
        }
        Self {
            rules: parsed.rules,
            samples,
            domains,
            domain_suffixes,
            domain_keywords,
        }
    }

    /// Checks whether any rule in this source matches Mihomo's `(rule_kind, rule_payload)`.
    #[must_use]
    pub(crate) fn matches_normalized(&self, normalized_kind: &str, payload: &str) -> bool {
        match normalized_kind {
            "domain" => self.domains.contains(payload),
            "domainsuffix" => self.domain_suffixes.contains(payload),
            "domainkeyword" => self.domain_keywords.contains(payload),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct RuleSourceFastKey {
    id: String,
    ptr: usize,
    len: usize,
    sample_digest: u64,
}

#[derive(Default)]
struct QxRuleCache {
    by_content: HashMap<RuleSourceCacheKey, Arc<ParsedQxRuleIndex>>,
    by_fast_key: HashMap<RuleSourceFastKey, Arc<ParsedQxRuleIndex>>,
}

fn cache() -> &'static Mutex<QxRuleCache> {
    static CACHE: OnceLock<Mutex<QxRuleCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(QxRuleCache::default()))
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// O(1) edge+midpoint sample digest paired with `(ptr, len)` so unchanged rule buffers hit cache
/// without re-scanning megabytes of rule text on every 120Hz frame.
fn sample_digest(bytes: &[u8]) -> u64 {
    const SAMPLE: usize = 32;
    let len = bytes.len();
    if len <= SAMPLE * 3 {
        return fnv1a_64(bytes);
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mid = len / 2 - SAMPLE / 2;
    for slice in [
        &bytes[..SAMPLE],
        &bytes[mid..mid + SAMPLE],
        &bytes[len - SAMPLE..],
    ] {
        for &byte in slice {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

/// Returns the cached [`ParsedQxRuleIndex`] for a stored remote rule source, parsing once per
/// distinct `(id, content)` revision.
pub(crate) fn parsed_qx_rules(source: &StoredQxRuleSource) -> Arc<ParsedQxRuleIndex> {
    let bytes = source.content.as_bytes();
    let fast_key = RuleSourceFastKey {
        id: source.id.clone(),
        ptr: bytes.as_ptr() as usize,
        len: bytes.len(),
        sample_digest: sample_digest(bytes),
    };
    if let Ok(guard) = cache().lock()
        && let Some(existing) = guard.by_fast_key.get(&fast_key)
    {
        return Arc::clone(existing);
    }
    let key = RuleSourceCacheKey {
        id: source.id.clone(),
        len: bytes.len(),
        digest: fnv1a_64(bytes),
    };
    if let Ok(mut guard) = cache().lock()
        && let Some(existing) = guard.by_content.get(&key).cloned()
    {
        if guard.by_fast_key.len() >= MAX_CACHED_RULE_SOURCES * 2 {
            guard.by_fast_key.clear();
        }
        guard.by_fast_key.insert(fast_key, Arc::clone(&existing));
        return existing;
    }
    let built = Arc::new(ParsedQxRuleIndex::from_content(&source.content));
    if let Ok(mut guard) = cache().lock() {
        if guard.by_content.len() >= MAX_CACHED_RULE_SOURCES {
            guard.by_content.clear();
            guard.by_fast_key.clear();
        }
        guard.by_content.insert(key, Arc::clone(&built));
        guard.by_fast_key.insert(fast_key, Arc::clone(&built));
    }
    built
}

#[cfg(test)]
mod tests {
    use manis_profile::{Name, SecretUrl};

    use super::parsed_qx_rules;
    use crate::mihomo::{RemoteSourceRefreshInterval, StoredQxRuleSource};

    fn fixture_source(id: &str, content: &str) -> StoredQxRuleSource {
        StoredQxRuleSource {
            id: id.to_owned(),
            name: Some("Test".to_owned()),
            source: SecretUrl::parse_https("https://rules.example.invalid/test.list")
                .expect("valid url"),
            enabled: true,
            target_policy: Name::parse("Proxy").expect("valid policy"),
            content: content.to_owned(),
            rule_count: 2,
            diagnostic_count: 0,
            refresh_interval: RemoteSourceRefreshInterval::default(),
            last_successful_update_unix_secs: 0,
        }
    }

    #[test]
    fn cache_reuses_index_for_same_content_and_invalidates_on_change() {
        let source = fixture_source(
            "cache-test",
            "HOST-SUFFIX,example.com,Proxy\nHOST-KEYWORD,openai,Proxy\n",
        );
        let first = parsed_qx_rules(&source);
        let second = parsed_qx_rules(&source);
        assert!(std::sync::Arc::ptr_eq(&first, &second));
        assert!(first.matches_normalized("domainsuffix", "example.com"));
        assert!(first.matches_normalized("domainkeyword", "openai"));
        assert!(!first.matches_normalized("domain", "example.com"));
        assert_eq!(first.samples, vec!["example.com", "openai"]);

        let updated = fixture_source("cache-test", "HOST,exact.example.com,Proxy\n");
        let third = parsed_qx_rules(&updated);
        assert!(!std::sync::Arc::ptr_eq(&first, &third));
        assert!(third.matches_normalized("domain", "exact.example.com"));
        assert!(!third.matches_normalized("domainsuffix", "example.com"));
    }
}
