use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::config_jsonc::RuleGroupEntry;

use super::{
    LOCAL_ROUTING_RULE_GROUP_PREFIX, LocalRoutingRuleGroup, MANUAL_ROUTING_RULE_GROUP_ID,
    MAX_ROUTING_RULE_GROUPS, QX_RULE_SOURCE_PREFIX, StoredQxRuleSource, SubscriptionStoreError,
    require_clean_absolute_store, valid_stored_id,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MoveDirection {
    Up,
    Down,
}

/// One ordered list of rule groups: the manual group, remote sources and local groups.
pub fn normalized_routing_rule_group_order(
    stored_order: &[String],
    has_manual_rules: bool,
    sources: &[StoredQxRuleSource],
    local_groups: &[LocalRoutingRuleGroup],
) -> Vec<String> {
    let known = sources
        .iter()
        .map(|source| source.id.as_str())
        .chain(local_groups.iter().map(|group| group.id.as_str()))
        .collect::<BTreeSet<_>>();
    let mut seen = BTreeSet::new();
    let mut order = stored_order
        .iter()
        .filter_map(|id| {
            let id = id.as_str();
            let retained =
                (has_manual_rules && id == MANUAL_ROUTING_RULE_GROUP_ID) || known.contains(id);
            retained.then_some(id)
        })
        .filter(|id| seen.insert(*id))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if has_manual_rules && seen.insert(MANUAL_ROUTING_RULE_GROUP_ID) {
        order.insert(0, MANUAL_ROUTING_RULE_GROUP_ID.to_owned());
    }
    for id in sources
        .iter()
        .map(|source| source.id.as_str())
        .chain(local_groups.iter().map(|group| group.id.as_str()))
    {
        if seen.insert(id) {
            order.push(id.to_owned());
        }
    }
    order
}

pub fn move_routing_rule_group(
    order: &mut [String],
    group_id: &str,
    direction: MoveDirection,
) -> bool {
    let Some(index) = order.iter().position(|id| id == group_id) else {
        return false;
    };
    let target = match direction {
        MoveDirection::Up => index.checked_sub(1),
        MoveDirection::Down => index.checked_add(1).filter(|target| *target < order.len()),
    };
    let Some(target) = target else {
        return false;
    };
    order.swap(index, target);
    true
}

/// Place a group before or after an existing anchor without disturbing other groups.
pub fn place_routing_rule_group(
    order: &mut [String],
    group_id: &str,
    anchor_id: &str,
    after: bool,
) -> bool {
    let Some(source) = order.iter().position(|id| id == group_id) else {
        return false;
    };
    let Some(anchor) = order.iter().position(|id| id == anchor_id) else {
        return false;
    };
    if source == anchor {
        return false;
    }
    let slot = anchor + usize::from(after);
    let target = slot - usize::from(source < slot);
    match source.cmp(&target) {
        std::cmp::Ordering::Less => order[source..=target].rotate_left(1),
        std::cmp::Ordering::Greater => order[target..=source].rotate_right(1),
        std::cmp::Ordering::Equal => return false,
    }
    true
}

#[cfg_attr(windows, allow(dead_code))]
fn valid_routing_rule_group_id(id: &str) -> bool {
    id == MANUAL_ROUTING_RULE_GROUP_ID
        || valid_stored_id(id, QX_RULE_SOURCE_PREFIX)
        || valid_stored_id(id, LOCAL_ROUTING_RULE_GROUP_PREFIX)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn save_routing_rule_group_order_in(
    directory: &Path,
    order: &[String],
) -> Result<(), SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    if order.len() > MAX_ROUTING_RULE_GROUPS {
        return Err(SubscriptionStoreError::StoreUnavailable);
    }
    let mut seen = BTreeSet::new();
    if order
        .iter()
        .any(|id| !valid_routing_rule_group_id(id) || !seen.insert(id.as_str()))
    {
        return Err(SubscriptionStoreError::StoreUnavailable);
    }
    let order_vec = order.to_vec();
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            let mut entries_by_id: BTreeMap<String, RuleGroupEntry> = BTreeMap::new();
            let mut existing_ids = Vec::with_capacity(doc.rules.len());
            for entry in std::mem::take(&mut doc.rules) {
                let id = entry.group_id().to_owned();
                existing_ids.push(id.clone());
                entries_by_id.insert(id, entry);
            }
            if order_vec
                .iter()
                .any(|id| id == MANUAL_ROUTING_RULE_GROUP_ID)
                && !entries_by_id.contains_key(MANUAL_ROUTING_RULE_GROUP_ID)
            {
                let items = if doc.final_rule.is_some() {
                    Vec::new()
                } else {
                    crate::manual_rule::default_manual_rule_records()
                };
                entries_by_id.insert(
                    MANUAL_ROUTING_RULE_GROUP_ID.to_owned(),
                    RuleGroupEntry::Manual { items },
                );
            }
            let mut reordered = Vec::with_capacity(entries_by_id.len());
            for id in &order_vec {
                if let Some(entry) = entries_by_id.remove(id) {
                    reordered.push(entry);
                }
            }
            for id in existing_ids {
                if let Some(entry) = entries_by_id.remove(&id) {
                    reordered.push(entry);
                }
            }
            doc.rules = reordered;
            Ok(())
        },
    )
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn load_routing_rule_group_order_in(
    directory: &Path,
) -> Result<Vec<String>, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let doc = crate::config_jsonc::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    if doc.rules.len() > MAX_ROUTING_RULE_GROUPS {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    let mut seen = BTreeSet::new();
    doc.rules
        .iter()
        .map(|entry| {
            let id = entry.group_id().to_owned();
            if valid_routing_rule_group_id(&id) && seen.insert(id.clone()) {
                Ok(id)
            } else {
                Err(SubscriptionStoreError::StoredSourceUnavailable)
            }
        })
        .collect()
}

#[cfg(test)]
mod reorder_tests {
    use super::place_routing_rule_group;

    #[test]
    fn dragging_across_multiple_groups_preserves_the_other_priorities() {
        for (source, anchor, after, expected) in [
            ("a", "d", true, ["b", "c", "d", "a"]),
            ("a", "d", false, ["b", "c", "a", "d"]),
            ("d", "a", false, ["d", "a", "b", "c"]),
            ("d", "a", true, ["a", "d", "b", "c"]),
        ] {
            let mut order = ["a", "b", "c", "d"].map(str::to_owned);
            assert!(place_routing_rule_group(&mut order, source, anchor, after));
            assert_eq!(order, expected);
        }
    }

    #[test]
    fn stale_self_and_unchanged_drops_do_not_reorder() {
        for (source, anchor, after) in [
            ("missing", "a", false),
            ("a", "missing", false),
            ("a", "a", true),
            ("a", "b", false),
            ("b", "a", true),
        ] {
            let mut order = ["a", "b", "c"].map(str::to_owned);
            assert!(!place_routing_rule_group(&mut order, source, anchor, after));
            assert_eq!(order, ["a", "b", "c"]);
        }
    }
}

#[cfg(all(test, not(windows)))]
mod local_group_order_tests {
    use super::{load_routing_rule_group_order_in, save_routing_rule_group_order_in};
    use crate::mihomo::{
        LocalRoutingRuleGroup, MANUAL_ROUTING_RULE_GROUP_ID, Name, SecretUrl, StoredQxRuleSource,
        normalized_routing_rule_group_order,
    };
    use std::fs;

    fn source(id: &str) -> StoredQxRuleSource {
        StoredQxRuleSource {
            id: id.to_owned(),
            name: None,
            source: SecretUrl::parse_https("https://example.invalid/rules").expect("source"),
            enabled: true,
            target_policy: Name::parse("DIRECT").expect("target"),
            content: "DOMAIN-SUFFIX,example.invalid,DIRECT".to_owned(),
            rule_count: 1,
            diagnostic_count: 0,
            refresh_interval: crate::mihomo::RemoteSourceRefreshInterval::Manual,
            last_successful_update_unix_secs: 0,
        }
    }

    fn local(id: &str) -> LocalRoutingRuleGroup {
        LocalRoutingRuleGroup {
            id: id.to_owned(),
            name: "Local".to_owned(),
            target_policy: Name::parse("DIRECT").expect("target"),
            enabled: true,
            rules: Vec::new(),
        }
    }

    fn order_ids(order: &[String]) -> Vec<&str> {
        order.iter().map(String::as_str).collect()
    }

    #[test]
    fn a_local_group_joins_the_shared_order_without_disturbing_the_stored_one() {
        let sources = [source("qx-rule-b")];
        let locals = [local("local-rule-1")];

        assert_eq!(
            order_ids(&normalized_routing_rule_group_order(
                &[
                    "qx-rule-b".to_owned(),
                    MANUAL_ROUTING_RULE_GROUP_ID.to_owned()
                ],
                true,
                &sources,
                &locals,
            )),
            ["qx-rule-b", MANUAL_ROUTING_RULE_GROUP_ID, "local-rule-1"]
        );
        assert_eq!(
            order_ids(&normalized_routing_rule_group_order(
                &["local-rule-1".to_owned()],
                false,
                &sources,
                &locals,
            )),
            ["local-rule-1", "qx-rule-b"]
        );
    }

    #[test]
    fn the_manual_group_comes_first_by_default_and_dropped_groups_disappear() {
        let sources = [source("qx-rule-b")];
        let locals = [local("local-rule-1")];

        assert_eq!(
            order_ids(&normalized_routing_rule_group_order(
                &[],
                true,
                &sources,
                &locals
            )),
            [MANUAL_ROUTING_RULE_GROUP_ID, "qx-rule-b", "local-rule-1"]
        );
        assert_eq!(
            order_ids(&normalized_routing_rule_group_order(
                &["local-rule-9".to_owned(), "local-rule-1".to_owned()],
                false,
                &[],
                &locals,
            )),
            ["local-rule-1"]
        );
    }

    #[test]
    fn the_group_order_file_stores_local_group_ids() {
        let store = std::env::temp_dir().join(format!(
            "manis-local-group-order-{}-{:x}",
            std::process::id(),
            crate::mihomo::current_unix_secs()
        ));
        fs::create_dir_all(&store).expect("create fixture");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&store, fs::Permissions::from_mode(0o700))
                .expect("make fixture private");
        }
        let remote = crate::mihomo::save_qx_rule_source_in(
            &store,
            "https://rules.example.invalid/b.list",
            "DIRECT",
            "DOMAIN-SUFFIX,example.invalid,DIRECT\n",
        )
        .expect("save remote")
        .into_source();
        let local_group = local("local-rule-1");
        crate::mihomo::save_local_routing_rule_groups_in(&store, &[local_group])
            .expect("save local group");
        let order = [
            MANUAL_ROUTING_RULE_GROUP_ID.to_owned(),
            "local-rule-1".to_owned(),
            remote.id,
        ];
        save_routing_rule_group_order_in(&store, &order).expect("save order");
        assert_eq!(
            load_routing_rule_group_order_in(&store).expect("load order"),
            order
        );
        fs::remove_dir_all(store).expect("remove fixture");
    }
}
