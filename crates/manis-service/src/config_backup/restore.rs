use crate::config_jsonc::ConfigDocument;

use super::{
    BackupError, BackupSummary, ImportError, ImportResult, LanguagePreference, Path, PathBuf,
    PreparedBackup, backup_current_store, create_backup_dir, mihomo, require_clean_absolute_path,
};

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn restore(directory: &Path, prepared: &PreparedBackup) -> Result<ImportResult, ImportError> {
    require_clean_absolute_path(directory).map_err(ImportError::new)?;
    let previous = crate::config_jsonc::read_source(directory)
        .map_err(|error| ImportError::new(BackupError::from(error)))?;
    let backup_dir = create_backup_dir(directory).map_err(ImportError::new)?;
    backup_current_store(directory, &backup_dir)
        .map_err(|error| ImportError::with_backup(error, backup_dir.clone(), false))?;

    let restore_result = (|| -> Result<(), BackupError> {
        let doc = crate::config_jsonc::parse_document(&prepared.source)?;
        for (id, content) in &prepared.rule_contents {
            mihomo::write_qx_rule_cache(directory, id, content)?;
        }
        crate::config_jsonc::replace_source(directory, &prepared.source)?;
        validate_store(directory, &doc)?;
        Ok(())
    })();

    if let Err(error) = restore_result {
        let rollback_failed = crate::config_jsonc::replace_source(directory, &previous).is_err();
        return Err(ImportError::with_backup(error, backup_dir, rollback_failed));
    }

    Ok(ImportResult { backup_dir })
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn backup_root(directory: &Path) -> Result<PathBuf, BackupError> {
    require_clean_absolute_path(directory)?;
    Ok(super::backup_storage_root(directory))
}

pub(super) fn validate_store(
    directory: &Path,
    doc: &ConfigDocument,
) -> Result<BackupSummary, BackupError> {
    let subscriptions = mihomo::load_subscription_sources_in(directory)?.len();
    let single_nodes = mihomo::load_single_node_sources_in(directory)?.len();
    let rule_sources = mihomo::load_qx_rule_sources_in(directory)?.len();
    let local_rule_groups = mihomo::load_local_routing_rule_groups_in(directory)?.len();
    let policies = mihomo::load_managed_policy_groups_in(directory)?;
    mihomo::validate_managed_policy_references(&policies)
        .map_err(|_| BackupError::InvalidConfiguration)?;
    mihomo::load_routing_rule_group_order_in(directory)?;
    mihomo::load_node_selection_preferences_in(directory)?;
    mihomo::load_routing_mode_in(directory)?;
    mihomo::load_custom_proxy_dns_servers_in(directory)?;
    mihomo::load_tailscale_config_in(directory)?;
    crate::localization::load_language_preference_in(directory)
        .map(|_: LanguagePreference| ())
        .map_err(|_| BackupError::InvalidConfiguration)?;
    let manual_rules = if doc.has_manual_rules_configured() {
        crate::manual_rule::load_manual_rules_in(directory)
            .map_err(|_| BackupError::InvalidConfiguration)?
            .len()
    } else {
        0
    };
    Ok(BackupSummary {
        subscriptions,
        single_nodes,
        policy_groups: policies.len(),
        rule_sources,
        manual_rules,
        local_rule_groups,
    })
}
