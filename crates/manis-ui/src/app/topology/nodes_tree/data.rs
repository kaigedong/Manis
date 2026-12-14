use std::collections::{BTreeMap, BTreeSet};

use manis_core::{ManagedPolicyStrategy, NodeIdentity, PolicyGroupId};

use super::super::compact_protocol_label;
use super::{TreeNodeData, TreePolicyData, TreeSourceChip};
use crate::{
    app::{
        ManisApp,
        nodes::{parse_latency_ms, region_code},
        presentation::policy_kind_label,
    },
    localization::Language,
};

impl ManisApp {
    pub(super) fn collect_nodes_tree_data(
        &self,
        language: Language,
    ) -> (Vec<TreePolicyData>, Vec<TreeNodeData>, Vec<TreeSourceChip>) {
        let policies = self.collect_tree_policies(language);
        let (nodes, source_chips) = self.collect_tree_nodes(&policies, language);
        (policies, nodes, source_chips)
    }

    fn collect_tree_policies(&self, language: Language) -> Vec<TreePolicyData> {
        let mut policies = Vec::new();
        if self.catalog.is_some() {
            for group in self
                .policy_groups()
                .filter(|group| group.name != manis_profile::MANIS_GLOBAL_GROUP_NAME)
            {
                let selected = self.selected_node_for_policy(group);
                let managed_id = self
                    .editable_policy_group_id(&group.name)
                    .map(str::to_owned);
                let (current_latency_ms, current_latency_measured_at) =
                    selected.map_or((None, None), |node| {
                        self.resolved_policy_exit_latency(
                            &node.name,
                            node.latency_ms.map(u64::from),
                        )
                    });
                policies.push(TreePolicyData {
                    id: managed_id
                        .clone()
                        .unwrap_or_else(|| group.id.as_str().to_owned()),
                    managed_id,
                    group_id: group.id.clone(),
                    name: group.name.clone(),
                    strategy: policy_kind_label(language, group.kind).to_owned(),
                    allows_manual_selection: group.kind.allows_manual_selection(),
                    current_exit: selected.map(|node| node.name.clone()),
                    current_latency_ms,
                    current_latency_measured_at,
                    is_testing: self.is_tree_policy_benchmarking(&group.id),
                    members: group
                        .nodes
                        .iter()
                        .map(|node| (node.id.clone(), node.name.clone()))
                        .collect(),
                });
            }
        } else {
            for group in &self.managed_policies.groups {
                let candidates = self.managed_policy_candidate_nodes(group);
                let selected_name = self
                    .managed_policies
                    .node_selections
                    .policy_target(&group.name)
                    .map(str::to_owned)
                    .or_else(|| candidates.first().map(|node| node.name.clone()));
                let fallback_latency_ms = selected_name.as_deref().and_then(|name| {
                    candidates
                        .iter()
                        .find(|node| node.name == name)
                        .and_then(|node| node.latency_ms)
                        .map(u64::from)
                });
                let (current_latency_ms, current_latency_measured_at) =
                    selected_name.as_deref().map_or((None, None), |name| {
                        self.resolved_policy_exit_latency(name, fallback_latency_ms)
                    });
                let group_id = PolicyGroupId::new(group.id.clone());
                let is_testing = self.is_tree_policy_benchmarking(&group_id);
                policies.push(TreePolicyData {
                    id: group.id.clone(),
                    managed_id: Some(group.id.clone()),
                    group_id,
                    name: group.name.clone(),
                    strategy: Self::offline_policy_strategy(language, group.strategy),
                    allows_manual_selection: group.strategy == ManagedPolicyStrategy::Manual,
                    current_exit: selected_name,
                    current_latency_ms,
                    current_latency_measured_at,
                    is_testing,
                    members: candidates
                        .into_iter()
                        .map(|node| (node.id, node.name))
                        .collect(),
                });
            }
        }
        policies
    }

    fn collect_tree_nodes(
        &self,
        policies: &[TreePolicyData],
        language: Language,
    ) -> (Vec<TreeNodeData>, Vec<TreeSourceChip>) {
        let has_local_sources = self
            .imported_subscriptions
            .iter()
            .any(|subscription| subscription.enabled)
            || !self.saved_single_nodes.is_empty();
        let source_groups = self.node_source_groups(has_local_sources, language);

        let mut nodes = Vec::new();
        let mut seen = BTreeSet::new();
        let mut source_chips = Vec::new();

        for (source_index, source) in source_groups.iter().enumerate() {
            let mut count_in_source = 0usize;
            for (provider_index, provider) in source.providers.iter().enumerate() {
                let runtime_provider = source
                    .runtime_provider_names
                    .get(provider_index)
                    .cloned()
                    .unwrap_or_else(|| provider.name.clone());
                for node in &provider.nodes {
                    if !seen.insert(node.name.clone()) {
                        continue;
                    }
                    count_in_source += 1;
                    let (latency_ms, latency_measured_at) = self.resolved_node_latency(
                        &node.name,
                        node.latency_label.as_deref().and_then(parse_latency_ms),
                    );
                    nodes.push(TreeNodeData {
                        region: region_code(&node.name),
                        protocol: compact_protocol_label(&node.protocol),
                        latency_ms,
                        latency_measured_at,
                        exit_ip: self.tree_node_exit_ip(&node.name),
                        is_testing: self.is_tree_node_benchmarking(&node.name),
                        source_id: source.id.clone(),
                        source_index,
                        identity: NodeIdentity::new(&runtime_provider, &node.name).ok(),
                        managed_identity: NodeIdentity::new(&source.id, &node.name).ok(),
                        name: node.name.clone(),
                    });
                }
            }
            for saved in &source.saved_nodes {
                if !seen.insert(saved.name.clone()) {
                    continue;
                }
                count_in_source += 1;
                let (latency_ms, latency_measured_at) =
                    self.resolved_node_latency(&saved.name, None);
                nodes.push(TreeNodeData {
                    region: region_code(&saved.name),
                    protocol: compact_protocol_label(saved.protocol),
                    latency_ms,
                    latency_measured_at,
                    exit_ip: self.tree_node_exit_ip(&saved.name),
                    is_testing: self.is_tree_node_benchmarking(&saved.name),
                    source_id: source.id.clone(),
                    source_index,
                    identity: NodeIdentity::new(&source.id, &saved.name).ok(),
                    managed_identity: NodeIdentity::new(&source.id, &saved.name).ok(),
                    name: saved.name.clone(),
                });
            }
            if count_in_source > 0 {
                source_chips.push(TreeSourceChip {
                    id: source.id.clone(),
                    name: source.name.clone(),
                    count: count_in_source,
                    color_index: source_index,
                });
            }
        }

        self.append_runtime_fallback_nodes(policies, &source_chips, &mut nodes, &mut seen);
        (nodes, source_chips)
    }

    fn append_runtime_fallback_nodes(
        &self,
        policies: &[TreePolicyData],
        source_chips: &[TreeSourceChip],
        nodes: &mut Vec<TreeNodeData>,
        seen: &mut BTreeSet<String>,
    ) {
        // Fill in latency from catalog nodes when source provider snapshot lacks it, and ensure
        // every leaf exit referenced by a policy group (such as DIRECT / REJECT or runtime-only
        // proxies) exists in the physical nodes tier — never duplicating other policy groups there.
        let policy_names: BTreeSet<&str> = policies.iter().map(|p| p.name.as_str()).collect();
        let mut catalog_meta: BTreeMap<&str, (&str, Option<u64>)> = BTreeMap::new();
        for group in self.policy_groups() {
            for node in &group.nodes {
                catalog_meta
                    .entry(node.name.as_str())
                    .or_insert((node.detail.as_str(), node.latency_ms.map(u64::from)));
            }
        }
        for node in nodes.iter_mut() {
            if node.latency_ms.is_none()
                && let Some((_, Some(ms))) = catalog_meta.get(node.name.as_str())
            {
                node.latency_ms = Some(*ms);
            }
        }
        for policy in policies {
            for (_, member_name) in &policy.members {
                if policy_names.contains(member_name.as_str()) || !seen.insert(member_name.clone())
                {
                    continue;
                }
                let (proto, ms) = catalog_meta
                    .get(member_name.as_str())
                    .copied()
                    .unwrap_or(("", None));
                let (latency_ms, latency_measured_at) = self.resolved_node_latency(member_name, ms);
                let managed_identity = if matches!(member_name.as_str(), "DIRECT" | "REJECT") {
                    NodeIdentity::new("builtin", member_name).ok()
                } else {
                    None
                };
                nodes.push(TreeNodeData {
                    region: region_code(member_name),
                    protocol: compact_protocol_label(proto),
                    latency_ms,
                    latency_measured_at,
                    exit_ip: self.tree_node_exit_ip(member_name),
                    is_testing: self.is_tree_node_benchmarking(member_name),
                    source_id: "runtime".to_owned(),
                    source_index: source_chips.len(),
                    identity: NodeIdentity::new("runtime", member_name).ok(),
                    managed_identity,
                    name: member_name.clone(),
                });
            }
        }
    }
}
