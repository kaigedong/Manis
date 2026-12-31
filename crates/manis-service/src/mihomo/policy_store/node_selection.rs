use crate::local_state::{NodeIdentityRecord, NodeSelectionsRecord};

use super::super::{
    BTreeMap, MAX_NODE_SELECTION_POLICY_TARGETS, Name, NodeIdentity, Path, SubscriptionStoreError,
    require_clean_absolute_store,
};

pub(super) fn validate_node_selection_policy(policy: &str) -> Result<(), SubscriptionStoreError> {
    Name::parse(policy)
        .map(|_name| ())
        .map_err(|_error| SubscriptionStoreError::InvalidSource)
}

pub(super) fn validate_node_selection_target(target: &str) -> Result<(), SubscriptionStoreError> {
    if valid_node_selection_target(target) {
        Ok(())
    } else {
        Err(SubscriptionStoreError::InvalidSource)
    }
}

fn valid_node_selection_target(target: &str) -> bool {
    !target.is_empty()
        && target.len() <= 512
        && target.trim() == target
        && !target.chars().any(char::is_control)
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NodeSelectionPreferences {
    global: Option<NodeIdentity>,
    policy_targets: BTreeMap<String, String>,
}

impl NodeSelectionPreferences {
    #[must_use]
    pub fn global(&self) -> Option<&NodeIdentity> {
        self.global.as_ref()
    }

    pub fn set_global(&mut self, global: NodeIdentity) {
        self.global = Some(global);
    }

    pub fn policy_target(&self, policy: &str) -> Option<&str> {
        self.policy_targets.get(policy).map(String::as_str)
    }

    pub fn remove_policy_target(&mut self, policy: &str) -> Option<String> {
        self.policy_targets.remove(policy)
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn set_policy_target(
        &mut self,
        policy: impl AsRef<str>,
        target: impl AsRef<str>,
    ) -> Result<(), SubscriptionStoreError> {
        let policy = policy.as_ref();
        let target = target.as_ref();
        validate_node_selection_policy(policy)?;
        validate_node_selection_target(target)?;
        if !self.policy_targets.contains_key(policy)
            && self.policy_targets.len() >= MAX_NODE_SELECTION_POLICY_TARGETS
        {
            return Err(SubscriptionStoreError::InvalidSource);
        }
        self.policy_targets
            .insert(policy.to_owned(), target.to_owned());
        Ok(())
    }

    pub fn iter_policy_targets(&self) -> impl Iterator<Item = (&str, &str)> {
        self.policy_targets
            .iter()
            .map(|(policy, target)| (policy.as_str(), target.as_str()))
    }

    fn validate(&self) -> Result<(), SubscriptionStoreError> {
        if self.policy_targets.len() > MAX_NODE_SELECTION_POLICY_TARGETS {
            return Err(SubscriptionStoreError::InvalidSource);
        }
        for (policy, target) in &self.policy_targets {
            validate_node_selection_policy(policy)?;
            validate_node_selection_target(target)?;
        }
        Ok(())
    }
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn save_node_selection_preferences_in(
    directory: &Path,
    preferences: &NodeSelectionPreferences,
) -> Result<(), SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    preferences.validate()?;
    let global = preferences
        .global()
        .map(|identity| {
            let checked = NodeIdentity::new(&identity.source_id, &identity.node_name)
                .map_err(|_| SubscriptionStoreError::InvalidSource)?;
            Ok(NodeIdentityRecord {
                source: checked.source_id,
                node: checked.node_name,
            })
        })
        .transpose()?;
    let policies: BTreeMap<String, String> = preferences
        .iter_policy_targets()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    crate::local_state::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            doc.node_selections = NodeSelectionsRecord { global, policies };
            Ok(())
        },
    )
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn load_node_selection_preferences_in(
    directory: &Path,
) -> Result<NodeSelectionPreferences, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let doc = crate::local_state::load(directory)
        .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
    let mut preferences = NodeSelectionPreferences::default();
    if let Some(global) = doc.node_selections.global {
        preferences.global = Some(
            NodeIdentity::new(&global.source, &global.node)
                .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?,
        );
    }
    if doc.node_selections.policies.len() > MAX_NODE_SELECTION_POLICY_TARGETS {
        return Err(SubscriptionStoreError::StoredSourceUnavailable);
    }
    for (policy, target) in doc.node_selections.policies {
        validate_node_selection_policy(&policy)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
        validate_node_selection_target(&target)
            .map_err(|_| SubscriptionStoreError::StoredSourceUnavailable)?;
        preferences.policy_targets.insert(policy, target);
    }
    Ok(preferences)
}
