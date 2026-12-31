use std::path::Path;

use crate::config_jsonc::{
    ConfigError, FinalRuleRecord, ManualRuleConditionRecord, ManualRuleRecord, RuleGroupEntry,
};

use super::{ManualRule, ManualRuleKind, ManualRuleStoreError};

fn map_config_error(error: ConfigError) -> ManualRuleStoreError {
    match error {
        ConfigError::Unavailable => ManualRuleStoreError::Unavailable,
        ConfigError::UnsafePath | ConfigError::InvalidFormat | ConfigError::Oversized => {
            ManualRuleStoreError::Corrupt
        }
    }
}

#[must_use]
pub fn encode_manual_rule_record(rule: &ManualRule) -> ManualRuleRecord {
    let conditions = if rule.is_final() {
        Vec::new()
    } else {
        rule.conditions()
            .iter()
            .map(|condition| ManualRuleConditionRecord {
                kind: condition.kind().storage_key().to_owned(),
                parameter: condition.parameter().to_owned(),
            })
            .collect()
    };
    ManualRuleRecord {
        enabled: rule.is_enabled(),
        target: rule.target().to_owned(),
        conditions,
    }
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn decode_manual_rule_record(
    record: &ManualRuleRecord,
    target_override: Option<&str>,
) -> Result<ManualRule, ManualRuleStoreError> {
    let target = target_override.unwrap_or(&record.target);
    let mut rule = if record.conditions.is_empty()
        || (record.conditions.len() == 1
            && ManualRuleKind::from_storage_key(&record.conditions[0].kind)
                == Some(ManualRuleKind::Final))
    {
        ManualRule::final_rule(target).map_err(|_| ManualRuleStoreError::Corrupt)?
    } else {
        let conditions = record
            .conditions
            .iter()
            .map(|cond| {
                ManualRuleKind::from_storage_key(&cond.kind)
                    .filter(|kind| *kind != ManualRuleKind::Final)
                    .map(|kind| (kind, cond.parameter.clone()))
                    .ok_or(ManualRuleStoreError::Corrupt)
            })
            .collect::<Result<Vec<_>, _>>()?;
        ManualRule::parse_conditions(conditions, target)
            .map_err(|_| ManualRuleStoreError::Corrupt)?
    };
    rule.set_enabled(record.enabled);
    Ok(rule)
}

fn default_manual_rules() -> Vec<ManualRule> {
    vec![
        ManualRule::parse(ManualRuleKind::DstPort, "22", "DIRECT")
            .expect("default SSH direct rule is valid"),
        ManualRule::parse(ManualRuleKind::IpCidr, "169.254.0.0/16", "DIRECT")
            .expect("default link-local direct rule is valid"),
        ManualRule::parse(ManualRuleKind::IpCidr, "224.0.0.0/4", "DIRECT")
            .expect("default IPv4 multicast direct rule is valid"),
        ManualRule::parse(ManualRuleKind::IpCidr, "255.255.255.255/32", "DIRECT")
            .expect("default IPv4 broadcast direct rule is valid"),
    ]
}

pub fn default_manual_rule_records() -> Vec<ManualRuleRecord> {
    default_manual_rules()
        .iter()
        .map(encode_manual_rule_record)
        .collect()
}

fn normalize_loaded_rule_order(
    mut rules: Vec<ManualRule>,
) -> Result<Vec<ManualRule>, ManualRuleStoreError> {
    if rules.iter().filter(|rule| rule.is_final()).count() > 1 {
        return Err(ManualRuleStoreError::Corrupt);
    }
    if let Some(index) = rules.iter().position(ManualRule::is_final) {
        let final_rule = rules.remove(index);
        rules.push(final_rule);
    }
    Ok(rules)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn save_manual_rules_in(
    directory: &Path,
    rules: &[ManualRule],
) -> Result<(), ManualRuleStoreError> {
    if rules.iter().filter(|rule| rule.is_final()).count() > 1 {
        return Err(ManualRuleStoreError::Corrupt);
    }
    let regular: Vec<ManualRuleRecord> = rules
        .iter()
        .filter(|rule| !rule.is_final())
        .map(encode_manual_rule_record)
        .collect();
    let final_rule = rules
        .iter()
        .find(|rule| rule.is_final())
        .map(|rule| FinalRuleRecord::new(rule.target().to_owned(), rule.is_enabled()));
    crate::config_jsonc::update(directory, map_config_error, |doc| {
        doc.final_rule = final_rule;
        let existing_index = doc
            .rules
            .iter()
            .position(|entry| matches!(entry, RuleGroupEntry::Manual { .. }));
        if regular.is_empty() && doc.final_rule.is_some() {
            if let Some(index) = existing_index {
                doc.rules.remove(index);
            }
        } else {
            let entry = RuleGroupEntry::Manual { items: regular };
            if let Some(index) = existing_index {
                doc.rules[index] = entry;
            } else {
                doc.rules.insert(0, entry);
            }
        }
        Ok(())
    })
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn load_manual_rules_in(directory: &Path) -> Result<Vec<ManualRule>, ManualRuleStoreError> {
    let doc = crate::config_jsonc::load(directory).map_err(map_config_error)?;
    let manual_entries: Vec<&[ManualRuleRecord]> = doc
        .rules
        .iter()
        .filter_map(|entry| match entry {
            RuleGroupEntry::Manual { items } => Some(items.as_slice()),
            RuleGroupEntry::Remote { .. } | RuleGroupEntry::Local { .. } => None,
        })
        .collect();
    if manual_entries.len() > 1 {
        return Err(ManualRuleStoreError::Corrupt);
    }
    if manual_entries.is_empty() && doc.final_rule.is_none() {
        return Ok(default_manual_rules());
    }
    let mut rules = Vec::new();
    if let Some(items) = manual_entries.first() {
        for record in *items {
            rules.push(decode_manual_rule_record(record, None)?);
        }
    }
    if let Some(final_record) = &doc.final_rule {
        let mut final_rule = ManualRule::final_rule(final_record.target())
            .map_err(|_| ManualRuleStoreError::Corrupt)?;
        final_rule.set_enabled(final_record.is_enabled());
        rules.push(final_rule);
    }
    normalize_loaded_rule_order(rules)
}
