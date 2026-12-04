use std::path::Path;

use crate::config_jsonc::{ConfigError, ManualRuleConditionRecord, ManualRuleRecord};

use super::{ManualRule, ManualRuleKind, ManualRuleStoreError};

fn map_config_error(error: ConfigError) -> ManualRuleStoreError {
    match error {
        ConfigError::Unavailable => ManualRuleStoreError::Unavailable,
        ConfigError::UnsafePath | ConfigError::InvalidFormat | ConfigError::Oversized => {
            ManualRuleStoreError::Corrupt
        }
    }
}

pub(crate) fn encode_manual_rule_record(rule: &ManualRule) -> ManualRuleRecord {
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

pub(crate) fn decode_manual_rule_record(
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
    ]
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

pub(crate) fn save_manual_rules_in(
    directory: &Path,
    rules: &[ManualRule],
) -> Result<(), ManualRuleStoreError> {
    if rules.iter().filter(|rule| rule.is_final()).count() > 1 {
        return Err(ManualRuleStoreError::Corrupt);
    }
    let mut ordered: Vec<ManualRuleRecord> = rules
        .iter()
        .filter(|rule| !rule.is_final())
        .map(encode_manual_rule_record)
        .collect();
    if let Some(final_rule) = rules.iter().find(|rule| rule.is_final()) {
        ordered.push(encode_manual_rule_record(final_rule));
    }
    crate::config_jsonc::update(directory, map_config_error, |doc| {
        doc.manual_rules = Some(ordered);
        Ok(())
    })
}

pub(crate) fn load_manual_rules_in(
    directory: &Path,
) -> Result<Vec<ManualRule>, ManualRuleStoreError> {
    let doc = crate::config_jsonc::load(directory).map_err(map_config_error)?;
    let Some(records) = doc.manual_rules else {
        return Ok(default_manual_rules());
    };
    let rules = records
        .iter()
        .map(|record| decode_manual_rule_record(record, None))
        .collect::<Result<Vec<_>, _>>()?;
    normalize_loaded_rule_order(rules)
}
