use std::collections::{BTreeMap, BTreeSet};

use crate::config_jsonc::{ManualRuleRecord, RuleGroupEntry};
use crate::manual_rule::{ManualRule, decode_manual_rule_record, encode_manual_rule_record};

use super::{
    LOCAL_ROUTING_RULE_GROUP_PREFIX, MAX_LOCAL_ROUTING_RULE_GROUP_RULES, MAX_ROUTING_RULE_GROUPS,
    Name, Path, SubscriptionStoreError, next_stored_source_id, require_clean_absolute_store,
    valid_stored_id, validate_subscription_source_name,
};

/// A local routing rule group: a name, one target policy and its own rules, stored without a URL.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalRoutingRuleGroup {
    pub id: String,
    pub name: String,
    pub target_policy: Name,
    pub enabled: bool,
    pub rules: Vec<ManualRule>,
}

impl LocalRoutingRuleGroup {
    /// Creates an enabled, empty group with a freshly generated id.
    ///
    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn new(name: &str, target_policy: &str) -> Result<Self, SubscriptionStoreError> {
        let name = validate_subscription_source_name(name)?;
        let target_policy =
            Name::parse(target_policy).map_err(|_error| SubscriptionStoreError::InvalidSource)?;
        Ok(Self {
            id: next_stored_source_id(LOCAL_ROUTING_RULE_GROUP_PREFIX),
            name,
            target_policy,
            enabled: true,
            rules: Vec::new(),
        })
    }

    /// Every rule in the group routes to the group target, so a change re-points them all.
    ///
    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn rename(&mut self, name: &str) -> Result<(), SubscriptionStoreError> {
        self.name = validate_subscription_source_name(name)?;
        Ok(())
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn retarget(&mut self, target_policy: &str) -> Result<(), SubscriptionStoreError> {
        let target_policy =
            Name::parse(target_policy).map_err(|_error| SubscriptionStoreError::InvalidSource)?;
        for rule in &mut self.rules {
            rule.retarget(target_policy.as_str())
                .map_err(|_error| SubscriptionStoreError::InvalidSource)?;
        }
        self.target_policy = target_policy;
        Ok(())
    }
}

struct LocalGroupFields {
    id: String,
    name: String,
    target: String,
    enabled: bool,
    items: Vec<ManualRuleRecord>,
}

impl LocalGroupFields {
    fn from_entry(entry: RuleGroupEntry) -> Option<Self> {
        match entry {
            RuleGroupEntry::Local {
                id,
                name,
                target,
                enabled,
                items,
            } => Some(Self {
                id,
                name,
                target,
                enabled,
                items,
            }),
            RuleGroupEntry::Manual { .. } | RuleGroupEntry::Remote { .. } => None,
        }
    }

    fn into_entry(self) -> RuleGroupEntry {
        RuleGroupEntry::Local {
            id: self.id,
            name: self.name,
            target: self.target,
            enabled: self.enabled,
            items: self.items,
        }
    }
}

fn encode_local_group_records(
    groups: &[LocalRoutingRuleGroup],
) -> Result<Vec<LocalGroupFields>, SubscriptionStoreError> {
    if groups.len() > MAX_ROUTING_RULE_GROUPS {
        return Err(SubscriptionStoreError::InvalidSource);
    }
    let mut seen = BTreeSet::new();
    let mut records = Vec::with_capacity(groups.len());
    for group in groups {
        if !valid_stored_id(&group.id, LOCAL_ROUTING_RULE_GROUP_PREFIX)
            || !seen.insert(group.id.as_str())
            || group.rules.len() > MAX_LOCAL_ROUTING_RULE_GROUP_RULES
        {
            return Err(SubscriptionStoreError::InvalidSource);
        }
        let name = validate_subscription_source_name(&group.name)?;
        let items = group
            .rules
            .iter()
            .map(|rule| {
                let mut record = encode_manual_rule_record(rule);
                record.target.clear();
                record
            })
            .collect();
        records.push(LocalGroupFields {
            id: group.id.clone(),
            name,
            target: group.target_policy.as_str().to_owned(),
            enabled: group.enabled,
            items,
        });
    }
    Ok(records)
}

fn decode_local_group_records(
    records: Vec<LocalGroupFields>,
) -> Result<Vec<LocalRoutingRuleGroup>, SubscriptionStoreError> {
    if records.len() > MAX_ROUTING_RULE_GROUPS {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    let mut groups = Vec::with_capacity(records.len());
    let mut seen = BTreeSet::new();
    for record in records {
        if !valid_stored_id(&record.id, LOCAL_ROUTING_RULE_GROUP_PREFIX)
            || !seen.insert(record.id.clone())
            || record.items.len() > MAX_LOCAL_ROUTING_RULE_GROUP_RULES
        {
            return Err(SubscriptionStoreError::StoredSourceUnavailable);
        }
        let name = validate_subscription_source_name(&record.name)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
        let target_policy = Name::parse(&record.target)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
        let rules = record
            .items
            .iter()
            .map(|rule| {
                decode_manual_rule_record(rule, Some(target_policy.as_str()))
                    .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)
            })
            .collect::<Result<Vec<_>, _>>()?;
        groups.push(LocalRoutingRuleGroup {
            id: record.id,
            name,
            target_policy,
            enabled: record.enabled,
            rules,
        });
    }
    Ok(groups)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn load_local_routing_rule_groups_in(
    directory: &Path,
) -> Result<Vec<LocalRoutingRuleGroup>, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let doc = crate::config_jsonc::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let records: Vec<LocalGroupFields> = doc
        .rules
        .into_iter()
        .filter_map(LocalGroupFields::from_entry)
        .collect();
    decode_local_group_records(records)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn save_local_routing_rule_groups_in(
    directory: &Path,
    groups: &[LocalRoutingRuleGroup],
) -> Result<(), SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let records = encode_local_group_records(groups)?;
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            let mut by_id: BTreeMap<String, LocalGroupFields> = records
                .into_iter()
                .map(|record| (record.id.clone(), record))
                .collect();
            let mut updated_rules = Vec::with_capacity(doc.rules.len() + by_id.len());
            for entry in std::mem::take(&mut doc.rules) {
                match entry {
                    RuleGroupEntry::Local { id, .. } => {
                        if let Some(replacement) = by_id.remove(&id) {
                            updated_rules.push(replacement.into_entry());
                        }
                    }
                    other => updated_rules.push(other),
                }
            }
            for group in groups {
                if let Some(added) = by_id.remove(&group.id) {
                    updated_rules.push(added.into_entry());
                }
            }
            doc.rules = updated_rules;
            Ok(())
        },
    )
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use crate::manual_rule::{ManualRule, ManualRuleKind};
    use crate::mihomo::LocalRoutingRuleGroup;

    use super::{
        MAX_ROUTING_RULE_GROUPS, load_local_routing_rule_groups_in,
        save_local_routing_rule_groups_in,
    };

    fn store(name: &str) -> PathBuf {
        let prefix = format!("manis-local-rule-groups-{name}-");
        let mut builder = tempfile::Builder::new();
        builder.prefix(&prefix);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        builder.tempdir().expect("create fixture root").keep()
    }

    fn group(name: &str, target: &str) -> LocalRoutingRuleGroup {
        LocalRoutingRuleGroup::new(name, target).expect("valid group")
    }

    fn rule(kind: ManualRuleKind, parameter: &str, target: &str) -> ManualRule {
        ManualRule::parse(kind, parameter, target).expect("valid rule")
    }

    #[test]
    fn groups_round_trip_with_enabled_flags_and_compound_rules() {
        let store = store("round-trip");
        let mut first = group("Work", "DIRECT");
        let mut compound = ManualRule::parse_conditions(
            vec![
                (ManualRuleKind::HostSuffix, "corp.example".to_owned()),
                (ManualRuleKind::DstPort, "443".to_owned()),
            ],
            "DIRECT",
        )
        .expect("compound");
        compound.set_enabled(false);
        first.rules = vec![compound];
        let mut second = group("Blocked", "REJECT");
        second.enabled = false;
        second.rules = vec![rule(ManualRuleKind::Host, "ads.example", "REJECT")];

        save_local_routing_rule_groups_in(&store, &[first.clone(), second.clone()])
            .expect("save groups");
        assert_eq!(
            load_local_routing_rule_groups_in(&store).expect("load groups"),
            vec![first, second]
        );
        fs::remove_dir_all(store).expect("remove fixture");
    }

    #[test]
    fn too_many_groups_are_rejected() {
        let store = store("too-many");
        let groups: Vec<_> = (0..=MAX_ROUTING_RULE_GROUPS)
            .map(|i| group(&format!("Group {i}"), "DIRECT"))
            .collect();
        assert!(save_local_routing_rule_groups_in(&store, &groups).is_err());
        fs::remove_dir_all(store).expect("remove fixture");
    }

    #[test]
    fn a_group_without_a_name_or_target_policy_is_refused() {
        assert!(LocalRoutingRuleGroup::new("", "DIRECT").is_err());
        assert!(LocalRoutingRuleGroup::new("Group", "").is_err());
        assert!(LocalRoutingRuleGroup::new("Group", "Policy, direct").is_err());
        let mut stored = group("Group", "DIRECT");
        assert!(stored.rename("").is_err());
        assert!(stored.retarget("").is_err());
    }

    #[test]
    fn retargeting_a_group_repoints_every_rule_it_holds() {
        let mut stored = group("Group", "DIRECT");
        stored.rules = vec![rule(ManualRuleKind::HostSuffix, "example.com", "DIRECT")];
        stored.retarget("REJECT").expect("retarget");
        assert_eq!(stored.target_policy.as_str(), "REJECT");
        assert_eq!(stored.rules[0].target(), "REJECT");
    }

    #[test]
    fn a_failed_save_keeps_the_previous_document() {
        let store = store("failed-save");
        let good = group("Good", "DIRECT");
        save_local_routing_rule_groups_in(&store, std::slice::from_ref(&good))
            .expect("save groups");
        let mut duplicated = good.clone();
        duplicated.name = "Duplicate id".to_owned();
        assert!(save_local_routing_rule_groups_in(&store, &[good.clone(), duplicated]).is_err());
        assert_eq!(
            load_local_routing_rule_groups_in(&store).expect("reload groups"),
            std::slice::from_ref(&good)
        );
        fs::remove_dir_all(store).expect("remove fixture");
    }

    #[test]
    fn a_corrupt_document_is_reported_instead_of_silently_dropped() {
        let store = store("corrupt");
        manis_profile::write_private_atomic(
            &store,
            crate::config_jsonc::CONFIG_FILE_NAME,
            b"{not valid jsonc",
        )
        .expect("write corrupt fixture");
        assert!(load_local_routing_rule_groups_in(&store).is_err());
        fs::remove_dir_all(store).expect("remove fixture");
    }
}
