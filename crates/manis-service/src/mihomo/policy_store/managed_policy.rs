use crate::config_jsonc::{PolicyGroupRecord, PolicyMemberRecord};

use super::{ManagedPolicyGroup, ManagedPolicyIcon, ManagedPolicyStrategy};

use super::{
    BTreeSet, HashMap, LEGACY_MANAGED_POLICY_PREFIX, LoadError, MANAGED_POLICY_PREFIX,
    MANIS_GLOBAL_GROUP_NAME, MAX_MANAGED_POLICIES, Name, NodeIdentity, Path,
    PolicyCandidateMatcher, PolicyRef, SAVED_SINGLE_NODE_PREFIX, StoredSingleNode,
    SubscriptionStoreError, UserPolicyGroup, UserPolicyGroupKind, VlessProxy,
    next_stored_source_id, require_clean_absolute_store, valid_stored_id,
};

#[must_use]
pub fn new_managed_policy_id() -> String {
    next_stored_source_id(MANAGED_POLICY_PREFIX)
}

fn direct_policy_for_member(
    member: &NodeIdentity,
    current_group_id: &str,
    groups: &[ManagedPolicyGroup],
) -> Result<Option<PolicyRef>, LoadError> {
    if member.source_id == "builtin" {
        return Ok(match member.node_name.as_str() {
            "DIRECT" => Some(PolicyRef::Direct),
            "REJECT" => Some(PolicyRef::Reject),
            "PROXY" => Some(PolicyRef::Group(
                Name::parse(MANIS_GLOBAL_GROUP_NAME)
                    .map_err(|error| LoadError::Runtime(error.to_string()))?,
            )),
            _ => None,
        });
    }
    let Some(policy_id) = member.source_id.strip_prefix("policy:") else {
        return Ok(None);
    };
    if policy_id == current_group_id {
        return Ok(None);
    }
    groups
        .iter()
        .find(|candidate| candidate.id == policy_id)
        .map(|candidate| {
            Name::parse(&candidate.name)
                .map(PolicyRef::Group)
                .map_err(|error| LoadError::Runtime(error.to_string()))
        })
        .transpose()
}

pub fn compile_managed_policy_groups(
    groups: &[ManagedPolicyGroup],
    stored_provider_indexes: &HashMap<String, usize>,
    stored_single_nodes: &[StoredSingleNode],
    vless_nodes: &[VlessProxy],
    provider_count: usize,
) -> Result<Vec<UserPolicyGroup>, LoadError> {
    validate_managed_policy_references(groups)?;
    let context = ManagedPolicyCompileContext {
        groups,
        stored_provider_indexes,
        stored_single_nodes,
        vless_nodes,
        provider_count,
    };
    groups
        .iter()
        .map(|group| compile_managed_policy_group(group, &context))
        .collect()
}

struct ManagedPolicyCompileContext<'a> {
    groups: &'a [ManagedPolicyGroup],
    stored_provider_indexes: &'a HashMap<String, usize>,
    stored_single_nodes: &'a [StoredSingleNode],
    vless_nodes: &'a [VlessProxy],
    provider_count: usize,
}

fn compile_managed_policy_group(
    group: &ManagedPolicyGroup,
    context: &ManagedPolicyCompileContext<'_>,
) -> Result<UserPolicyGroup, LoadError> {
    let (provider_indexes, direct_proxies, direct_policies, filter) =
        compile_policy_candidates(group, context)?;
    if provider_indexes.is_empty() && direct_proxies.is_empty() && direct_policies.is_empty() {
        return Err(LoadError::Runtime(format!(
            "policy group '{}' matched no available nodes",
            group.name
        )));
    }
    let kind = match group.strategy {
        ManagedPolicyStrategy::Manual => UserPolicyGroupKind::Select,
        ManagedPolicyStrategy::LowestLatency => UserPolicyGroupKind::UrlTest {
            tolerance: group.switch_tolerance_ms,
            interval_secs: group.test_interval_secs,
        },
    };
    Ok(UserPolicyGroup {
        name: Name::parse(&group.name).map_err(|error| LoadError::Runtime(error.to_string()))?,
        icon: None,
        kind,
        provider_indexes,
        direct_proxies,
        direct_policies,
        filter,
    })
}

type CompiledPolicyCandidates = (Vec<usize>, Vec<Name>, Vec<PolicyRef>, Option<String>);

fn compile_policy_candidates(
    group: &ManagedPolicyGroup,
    context: &ManagedPolicyCompileContext<'_>,
) -> Result<CompiledPolicyCandidates, LoadError> {
    let mut provider_indexes = Vec::new();
    let mut direct_proxies = Vec::new();
    let mut direct_policies = Vec::new();
    let filter = match &group.matcher {
        PolicyCandidateMatcher::All => {
            provider_indexes.extend(0..context.provider_count);
            direct_proxies.extend(context.vless_nodes.iter().map(|proxy| proxy.name().clone()));
            None
        }
        PolicyCandidateMatcher::NameContains(fragment) => {
            provider_indexes.extend(0..context.provider_count);
            let lowercase = fragment.to_lowercase();
            direct_proxies.extend(
                context
                    .vless_nodes
                    .iter()
                    .filter(|proxy| proxy.name().as_str().to_lowercase().contains(&lowercase))
                    .map(|proxy| proxy.name().clone()),
            );
            Some(format!("(?i){}", escape_regex(fragment)))
        }
        PolicyCandidateMatcher::Explicit(members) => compile_explicit_policy_candidates(
            group,
            members,
            context,
            &mut provider_indexes,
            &mut direct_proxies,
            &mut direct_policies,
        )?,
    };
    Ok((provider_indexes, direct_proxies, direct_policies, filter))
}

fn compile_explicit_policy_candidates(
    group: &ManagedPolicyGroup,
    members: &BTreeSet<NodeIdentity>,
    context: &ManagedPolicyCompileContext<'_>,
    provider_indexes: &mut Vec<usize>,
    direct_proxies: &mut Vec<Name>,
    direct_policies: &mut Vec<PolicyRef>,
) -> Result<Option<String>, LoadError> {
    let mut provider_names = Vec::new();
    for member in members {
        if member.source_id == "builtin" || member.source_id.starts_with("policy:") {
            if let Some(policy) = direct_policy_for_member(member, &group.id, context.groups)? {
                direct_policies.push(policy);
            }
            continue;
        }
        if member.source_id == "saved" || member.source_id.starts_with(SAVED_SINGLE_NODE_PREFIX) {
            if let Some(stored) = context.stored_single_nodes.iter().find(|stored| {
                stored.id == member.source_id
                    || stored.name == member.node_name
                    || stored.source.preview().name == member.node_name
            }) && let Some(index) = context
                .stored_provider_indexes
                .get(stored.id.as_str())
                .copied()
            {
                if !provider_indexes.contains(&index) {
                    provider_indexes.push(index);
                }
            } else if let Some(proxy) = context
                .vless_nodes
                .iter()
                .find(|proxy| proxy.name().as_str() == member.node_name)
            {
                direct_proxies.push(proxy.name().clone());
            }
            continue;
        }
        let Some(stored_id) = member.source_id.strip_prefix("subscription:") else {
            continue;
        };
        let Some(index) = context.stored_provider_indexes.get(stored_id).copied() else {
            continue;
        };
        if !provider_indexes.contains(&index) {
            provider_indexes.push(index);
        }
        provider_names.push(member.node_name.as_str());
    }
    Ok((!provider_names.is_empty()).then(|| {
        format!(
            "^(?:{})$",
            provider_names
                .into_iter()
                .map(escape_regex)
                .collect::<Vec<_>>()
                .join("|")
        )
    }))
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn validate_managed_policy_references(groups: &[ManagedPolicyGroup]) -> Result<(), LoadError> {
    fn visit(
        id: &str,
        groups: &[ManagedPolicyGroup],
        visiting: &mut BTreeSet<String>,
        visited: &mut BTreeSet<String>,
    ) -> Result<(), LoadError> {
        if visited.contains(id) {
            return Ok(());
        }
        if !visiting.insert(id.to_owned()) {
            return Err(LoadError::Runtime(
                "policy groups cannot contain cyclic references".to_owned(),
            ));
        }
        let group = groups.iter().find(|group| group.id == id).ok_or_else(|| {
            LoadError::Runtime("referenced policy group does not exist".to_owned())
        })?;
        if let PolicyCandidateMatcher::Explicit(members) = &group.matcher {
            for member in members {
                if let Some(candidate_id) = member.source_id.strip_prefix("policy:") {
                    if candidate_id == id {
                        return Err(LoadError::Runtime(
                            "a policy group cannot reference itself".to_owned(),
                        ));
                    }
                    visit(candidate_id, groups, visiting, visited)?;
                }
            }
        }
        visiting.remove(id);
        visited.insert(id.to_owned());
        Ok(())
    }

    let mut visiting = BTreeSet::new();
    let mut visited = BTreeSet::new();
    for group in groups {
        visit(&group.id, groups, &mut visiting, &mut visited)?;
    }
    Ok(())
}

fn escape_regex(value: &str) -> String {
    regex::escape(value)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn save_managed_policy_in(
    directory: &Path,
    group: &ManagedPolicyGroup,
) -> Result<(), SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    group
        .validate()
        .map_err(|_error| SubscriptionStoreError::InvalidSource)?;
    if !valid_managed_policy_id(&group.id) {
        return Err(SubscriptionStoreError::InvalidSource);
    }
    let record = encode_managed_policy_record(group)?;
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            if let Some(slot) = doc.groups.iter_mut().find(|g| g.id == record.id) {
                *slot = record;
            } else {
                if doc.groups.len() >= MAX_MANAGED_POLICIES {
                    return Err(SubscriptionStoreError::StoreUnavailable);
                }
                doc.groups.push(record);
            }
            Ok(())
        },
    )
}

/// Persists a user-specified visual ordering for managed policy groups in `config.jsonc`.
///
/// Any managed policy groups present in `config.jsonc` that are omitted from `order` retain their
/// relative order after the explicitly ordered entries so filtered or partial drags never drop
/// groups.
///
/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn reorder_managed_policies_in(
    directory: &Path,
    order: &[String],
) -> Result<(), SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    if order.len() > MAX_MANAGED_POLICIES {
        return Err(SubscriptionStoreError::StoreUnavailable);
    }
    let mut seen = BTreeSet::new();
    if order
        .iter()
        .any(|id| !valid_managed_policy_id(id) || !seen.insert(id.as_str()))
    {
        return Err(SubscriptionStoreError::InvalidSource);
    }
    let order_vec = order.to_vec();
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            let mut remaining = std::mem::take(&mut doc.groups);
            let mut reordered = Vec::with_capacity(remaining.len());
            for id in &order_vec {
                if let Some(pos) = remaining.iter().position(|g| &g.id == id) {
                    reordered.push(remaining.remove(pos));
                }
            }
            reordered.extend(remaining);
            doc.groups = reordered;
            Ok(())
        },
    )
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn load_managed_policy_groups_in(
    directory: &Path,
) -> Result<Vec<ManagedPolicyGroup>, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let doc = crate::config_jsonc::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    if doc.groups.len() > MAX_MANAGED_POLICIES {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    let mut seen_ids = BTreeSet::new();
    let mut groups = Vec::with_capacity(doc.groups.len());
    for record in doc.groups {
        let group = decode_managed_policy_record(&record)?;
        if !seen_ids.insert(group.id.clone()) {
            return Err(SubscriptionStoreError::StoredSourceUnavailable);
        }
        groups.push(group);
    }
    Ok(groups)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn remove_managed_policy_in(directory: &Path, id: &str) -> Result<(), SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    if !valid_managed_policy_id(id) {
        return Err(SubscriptionStoreError::StoreUnavailable);
    }
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            doc.groups.retain(|g| g.id != id);
            Ok(())
        },
    )
}

fn encode_managed_policy_record(
    group: &ManagedPolicyGroup,
) -> Result<PolicyGroupRecord, SubscriptionStoreError> {
    group
        .validate()
        .map_err(|_error| SubscriptionStoreError::InvalidSource)?;
    let (matcher, filter, members) = match &group.matcher {
        PolicyCandidateMatcher::All => (Some("all".to_owned()), None, Vec::new()),
        PolicyCandidateMatcher::NameContains(value) => {
            (Some("name".to_owned()), Some(value.clone()), Vec::new())
        }
        PolicyCandidateMatcher::Explicit(members) => (
            None,
            None,
            members
                .iter()
                .map(|member| PolicyMemberRecord {
                    from: member.source_id.clone(),
                    node: member.node_name.clone(),
                })
                .collect(),
        ),
    };
    let icon_key = group.icon.key();
    let is_latency = group.strategy == ManagedPolicyStrategy::LowestLatency;
    Ok(PolicyGroupRecord {
        id: group.id.clone(),
        name: group.name.clone(),
        icon: (icon_key != "none").then(|| icon_key.to_owned()),
        strategy: group.strategy.key().to_owned(),
        interval: (is_latency && group.test_interval_secs != 600)
            .then_some(group.test_interval_secs),
        tolerance_ms: (is_latency
            && group.switch_tolerance_ms != ManagedPolicyGroup::DEFAULT_SWITCH_TOLERANCE_MS)
            .then_some(group.switch_tolerance_ms),
        matcher,
        filter,
        members,
    })
}

fn decode_managed_policy_record(
    record: &PolicyGroupRecord,
) -> Result<ManagedPolicyGroup, SubscriptionStoreError> {
    if !valid_managed_policy_id(&record.id) {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    let mut group = ManagedPolicyGroup::new(&record.id, &record.name)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    group.icon = match record.icon.as_deref() {
        Some(key) => ManagedPolicyIcon::parse_key(key)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?,
        None => ManagedPolicyIcon::None,
    };
    group.strategy = ManagedPolicyStrategy::parse_key(&record.strategy)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    if let Some(tolerance) = record.tolerance_ms {
        group.switch_tolerance_ms = tolerance;
    }
    group
        .set_test_interval_secs(record.interval.unwrap_or(600))
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let filter = record.filter.as_deref().unwrap_or("");
    let mut members = BTreeSet::new();
    for member in &record.members {
        members.insert(
            NodeIdentity::new(&member.from, &member.node)
                .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?,
        );
    }
    let matcher_key = record.matcher.as_deref().unwrap_or("explicit");
    let parsed_matcher = match matcher_key {
        "all" if filter.is_empty() && members.is_empty() => PolicyCandidateMatcher::All,
        "name" if !filter.is_empty() && members.is_empty() => {
            PolicyCandidateMatcher::name_contains(filter)
                .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?
        }
        "explicit" if filter.is_empty() => PolicyCandidateMatcher::Explicit(members),
        _ => return Err(SubscriptionStoreError::StoredSourceUnavailable),
    };
    group
        .set_matcher(parsed_matcher)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    group
        .validate()
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    Ok(group)
}

fn valid_managed_policy_id(id: &str) -> bool {
    valid_stored_id(id, MANAGED_POLICY_PREFIX) || valid_stored_id(id, LEGACY_MANAGED_POLICY_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_records_default_tolerance_and_round_trip() {
        let mut group = ManagedPolicyGroup::new("policy-a1", "Auto").unwrap();
        group.strategy = ManagedPolicyStrategy::LowestLatency;
        let mut record = encode_managed_policy_record(&group).unwrap();
        record.tolerance_ms = None;
        let decoded = decode_managed_policy_record(&record).unwrap();
        assert_eq!(decoded.switch_tolerance_ms, 150);
        for tolerance in [0, 50, 150, 275, 500] {
            group.switch_tolerance_ms = tolerance;
            let encoded = encode_managed_policy_record(&group).unwrap();
            assert_eq!(decode_managed_policy_record(&encoded).unwrap(), group);
        }
    }

    #[test]
    fn manual_policy_groups_omit_latency_settings_from_config_jsonc() {
        let manual = ManagedPolicyGroup::new("policy-a1", "Proxy").unwrap();
        let encoded_manual = encode_managed_policy_record(&manual).unwrap();
        assert_eq!(encoded_manual.interval, None);
        assert_eq!(encoded_manual.tolerance_ms, None);
        assert_eq!(
            decode_managed_policy_record(&encoded_manual).unwrap(),
            manual
        );

        let mut default_latency = ManagedPolicyGroup::new("policy-a2", "Auto").unwrap();
        default_latency.strategy = ManagedPolicyStrategy::LowestLatency;
        let encoded_default = encode_managed_policy_record(&default_latency).unwrap();
        assert_eq!(encoded_default.interval, None);
        assert_eq!(encoded_default.tolerance_ms, None);
        assert_eq!(
            decode_managed_policy_record(&encoded_default).unwrap(),
            default_latency
        );

        let mut custom_latency = ManagedPolicyGroup::new("policy-a3", "Fast").unwrap();
        custom_latency.strategy = ManagedPolicyStrategy::LowestLatency;
        custom_latency.set_test_interval_secs(300).unwrap();
        custom_latency.switch_tolerance_ms = 50;
        let encoded_custom = encode_managed_policy_record(&custom_latency).unwrap();
        assert_eq!(encoded_custom.interval, Some(300));
        assert_eq!(encoded_custom.tolerance_ms, Some(50));
        assert_eq!(
            decode_managed_policy_record(&encoded_custom).unwrap(),
            custom_latency
        );
    }
}
