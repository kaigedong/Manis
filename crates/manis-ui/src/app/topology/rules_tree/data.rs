use std::collections::{BTreeMap, BTreeSet};

use super::super::compact_protocol_label;
use super::{
    ActiveExitSlot, DIRECT_TARGET, PolicySlot, REJECT_TARGET, RuleColumnEntry, RuleRetargetAction,
    RuleToggleAction, RuleTreeItem, RulesTreeData, active_rules_in_mode,
};
use crate::{
    app::{ManisApp, nodes::region_code, presentation::policy_kind_label},
    localization::{Language, copy},
    manual_rule::ManualRule,
    mihomo,
};

struct PolicyLookupEntry {
    strategy: String,
    exit_name: String,
    latency_ms: Option<u64>,
    latency_measured_at: Option<u64>,
    protocol: String,
}

struct CollectedPolicySlots {
    slots: Vec<PolicySlot>,
    exit_protocols: BTreeMap<String, String>,
    exit_latencies: BTreeMap<String, (Option<u64>, Option<u64>)>,
}

impl ManisApp {
    pub(super) fn collect_rules_tree_data(
        &self,
        language: Language,
        pinned_rule_id: Option<&str>,
        manual_expanded: bool,
        preview_order: Option<&[String]>,
    ) -> RulesTreeData {
        let managed_policy_names: BTreeSet<String> = self
            .managed_policies
            .groups
            .iter()
            .map(|group| group.name.clone())
            .collect();
        let (policy_order, policy_lookup) = self.collect_policy_lookup(language);
        let entries = self.collect_rule_entries(language, preview_order);
        let collected = self.collect_policy_slots(
            &policy_order,
            &policy_lookup,
            &entries,
            pinned_rule_id,
            manual_expanded,
            language,
        );
        let exit_slots = self.collect_active_exit_slots(&collected);

        RulesTreeData {
            entries,
            policy_slots: collected.slots,
            exit_slots,
            managed_policy_names,
        }
    }

    fn collect_policy_lookup(
        &self,
        language: Language,
    ) -> (Vec<String>, BTreeMap<String, PolicyLookupEntry>) {
        let mut policy_lookup: BTreeMap<String, PolicyLookupEntry> = BTreeMap::new();
        let mut policy_order: Vec<String> = Vec::new();

        if self.catalog.is_some() {
            for group in self
                .policy_groups()
                .filter(|g| g.name != manis_profile::MANIS_GLOBAL_GROUP_NAME)
            {
                let selected = self.selected_node_for_policy(group);
                let exit_name =
                    selected.map_or_else(|| DIRECT_TARGET.to_owned(), |node| node.name.clone());
                let (latency_ms, latency_measured_at) = selected.map_or((None, None), |node| {
                    self.resolved_policy_exit_latency(&node.name, node.latency_ms.map(u64::from))
                });
                let protocol = selected
                    .map(|node| compact_protocol_label(&node.detail))
                    .unwrap_or_default();
                let strategy = policy_kind_label(language, group.kind).to_owned();
                policy_order.push(group.name.clone());
                policy_lookup.insert(
                    group.name.clone(),
                    PolicyLookupEntry {
                        strategy,
                        exit_name,
                        latency_ms,
                        latency_measured_at,
                        protocol,
                    },
                );
            }
        } else {
            for group in &self.managed_policies.groups {
                let candidates = self.managed_policy_candidate_nodes(group);
                let selected_name = self
                    .managed_policies
                    .node_selections
                    .policy_target(&group.name)
                    .map(str::to_owned)
                    .or_else(|| candidates.first().map(|node| node.name.clone()))
                    .unwrap_or_else(|| DIRECT_TARGET.to_owned());
                let selected_node = candidates.iter().find(|node| node.name == selected_name);
                let fallback_ms = selected_node
                    .and_then(|node| node.latency_ms)
                    .map(u64::from);
                let (latency_ms, latency_measured_at) =
                    self.resolved_policy_exit_latency(&selected_name, fallback_ms);
                let protocol = selected_node
                    .map(|node| compact_protocol_label(&node.detail))
                    .unwrap_or_default();
                let strategy = Self::offline_policy_strategy(language, group.strategy);
                policy_order.push(group.name.clone());
                policy_lookup.insert(
                    group.name.clone(),
                    PolicyLookupEntry {
                        strategy,
                        exit_name: selected_name,
                        latency_ms,
                        latency_measured_at,
                        protocol,
                    },
                );
            }
        }

        (policy_order, policy_lookup)
    }

    fn collect_rule_entries(
        &self,
        language: Language,
        preview_order: Option<&[String]>,
    ) -> Vec<RuleColumnEntry> {
        let persisted_order = self.normalized_rule_group_order();
        let group_order = match preview_order {
            Some(preview) if preview.len() == persisted_order.len() => preview.to_vec(),
            _ => persisted_order,
        };
        let group_count = group_order.len();

        let mut entries = Vec::new();
        for (position, group_id) in group_order.iter().enumerate() {
            let order_label = format!("{:02}", position + 1);
            if group_id == mihomo::MANUAL_ROUTING_RULE_GROUP_ID {
                if let Some(entry) =
                    self.manual_rule_group_entry(order_label, (position, group_count), language)
                {
                    entries.push(entry);
                }
            } else if let Some((source_index, source)) = self
                .rule_sources
                .sources
                .iter()
                .enumerate()
                .find(|(_, source)| source.id == *group_id)
            {
                let parsed = crate::mihomo::parsed_qx_rules(source);
                let target = self.effective_rule_target(source.target_policy.as_str(), language);
                let name = Self::qx_rule_source_name(source, source_index, language);
                entries.push(RuleColumnEntry::Single(RuleTreeItem {
                    id: format!("remote:{}", source.id),
                    order: order_label,
                    title: name,
                    subtitle: copy::topology::remote_rule_source_subtitle(
                        language,
                        parsed.rules.len(),
                    ),
                    samples: parsed.samples.clone(),
                    target_policy: target,
                    enabled: source.enabled,
                    is_manual_child: false,
                    group_order_id: Some(source.id.clone()),
                    group_position: Some((position, group_count)),
                    toggle: Some(RuleToggleAction::Remote(source.id.clone())),
                    retarget: Some(RuleRetargetAction::RemoteSource(source.id.clone())),
                }));
            } else if let Some((group_index, group)) = self
                .local_rule_groups
                .iter()
                .enumerate()
                .find(|(_, group)| group.id == *group_id)
            {
                let target = self.effective_rule_target(group.target_policy.as_str(), language);
                let samples = group
                    .rules
                    .iter()
                    .take(2)
                    .map(format_manual_rule_value)
                    .collect();
                entries.push(RuleColumnEntry::Single(RuleTreeItem {
                    id: format!("local:{}", group.id),
                    order: order_label,
                    title: group.name.clone(),
                    subtitle: copy::topology::local_rule_group_subtitle(
                        language,
                        group.rules.len(),
                    ),
                    samples,
                    target_policy: target,
                    enabled: group.enabled,
                    is_manual_child: false,
                    group_order_id: Some(group.id.clone()),
                    group_position: Some((position, group_count)),
                    toggle: Some(RuleToggleAction::Local(group_index)),
                    retarget: Some(RuleRetargetAction::LocalGroup(group_index)),
                }));
            }
        }

        if !entries.is_empty() || self.final_fallback_target_raw().is_some() {
            let fallback_target = self.final_fallback_target_label(language);
            entries.push(RuleColumnEntry::Single(RuleTreeItem {
                id: "final".to_owned(),
                order: "END".to_owned(),
                title: language
                    .localized(copy::topology::FINAL_FALLBACK_TITLE)
                    .to_owned(),
                subtitle: language
                    .localized(copy::topology::FINAL_FALLBACK_SUBTITLE)
                    .to_owned(),
                samples: vec!["MATCH".to_owned()],
                target_policy: fallback_target,
                enabled: true,
                is_manual_child: false,
                group_order_id: None,
                group_position: None,
                toggle: None,
                retarget: Some(RuleRetargetAction::FinalFallback),
            }));
        }

        entries
    }

    fn manual_rule_group_entry(
        &self,
        order: String,
        group_position: (usize, usize),
        language: Language,
    ) -> Option<RuleColumnEntry> {
        let children = self
            .manual_rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| !rule.is_final())
            .enumerate()
            .map(|(child_idx, (rule_index, rule))| {
                let target = self.effective_rule_target(rule.target(), language);
                RuleTreeItem {
                    id: format!("manual:{rule_index}"),
                    order: format!("#{}", child_idx + 1),
                    title: format_manual_rule_summary(rule),
                    subtitle: format!("→ {target}"),
                    samples: Vec::new(),
                    target_policy: target,
                    enabled: rule.is_enabled(),
                    is_manual_child: true,
                    group_order_id: None,
                    group_position: None,
                    toggle: Some(RuleToggleAction::ManualRule(rule_index)),
                    retarget: Some(RuleRetargetAction::ManualRule(rule_index)),
                }
            })
            .collect::<Vec<_>>();
        (!children.is_empty()).then_some(RuleColumnEntry::ManualGroup {
            order,
            group_position,
            children,
        })
    }

    fn collect_policy_slots(
        &self,
        policy_order: &[String],
        policy_lookup: &BTreeMap<String, PolicyLookupEntry>,
        entries: &[RuleColumnEntry],
        pinned_rule_id: Option<&str>,
        manual_expanded: bool,
        language: Language,
    ) -> CollectedPolicySlots {
        let mut policy_slots = Vec::new();
        let mut seen_policies = BTreeSet::new();
        let mut exit_protocols: BTreeMap<String, String> = BTreeMap::new();
        let mut exit_latencies: BTreeMap<String, (Option<u64>, Option<u64>)> = BTreeMap::new();

        for name in policy_order {
            if let Some(entry) = policy_lookup.get(name) {
                seen_policies.insert(name.clone());
                exit_protocols
                    .entry(entry.exit_name.clone())
                    .or_insert_with(|| entry.protocol.clone());
                exit_latencies
                    .entry(entry.exit_name.clone())
                    .or_insert((entry.latency_ms, entry.latency_measured_at));
                policy_slots.push(PolicySlot {
                    is_testing: self.is_tree_policy_name_benchmarking(name),
                    name: name.clone(),
                    strategy: entry.strategy.clone(),
                    exit_name: entry.exit_name.clone(),
                    latency_ms: entry.latency_ms,
                    latency_measured_at: entry.latency_measured_at,
                    is_direct: false,
                    is_reject: false,
                });
            }
        }

        let active_rules = active_rules_in_mode(entries, manual_expanded);
        let mut extra_targets: Vec<String> = active_rules
            .iter()
            .map(|item| item.target_policy.clone())
            .collect();
        if let Some(pinned_id) = pinned_rule_id
            && let Some(pinned) = active_rules.iter().find(|item| item.id == pinned_id)
            && let Some(retarget) = pinned.retarget.as_ref()
        {
            match retarget {
                RuleRetargetAction::ManualRule(_) | RuleRetargetAction::LocalGroup(_) => {
                    extra_targets.push(DIRECT_TARGET.to_owned());
                    extra_targets.push(REJECT_TARGET.to_owned());
                }
                RuleRetargetAction::RemoteSource(_) => {
                    extra_targets.push(DIRECT_TARGET.to_owned());
                }
                RuleRetargetAction::FinalFallback => {
                    extra_targets.push(
                        language
                            .localized(copy::configuration::GLOBAL_EXIT)
                            .to_owned(),
                    );
                    extra_targets.push(DIRECT_TARGET.to_owned());
                    extra_targets.push(REJECT_TARGET.to_owned());
                }
            }
        }

        for target_name in extra_targets {
            if seen_policies.insert(target_name.clone()) {
                policy_slots.push(self.build_extra_policy_slot(target_name, language));
            }
        }

        CollectedPolicySlots {
            slots: policy_slots,
            exit_protocols,
            exit_latencies,
        }
    }

    fn build_extra_policy_slot(&self, target_name: String, language: Language) -> PolicySlot {
        let is_direct = target_name.eq_ignore_ascii_case(DIRECT_TARGET);
        let is_reject = target_name.eq_ignore_ascii_case(REJECT_TARGET);
        let (strategy, exit_name) = if is_direct {
            (
                language
                    .localized(copy::topology::BUILTIN_STRATEGY)
                    .to_owned(),
                DIRECT_TARGET.to_owned(),
            )
        } else if is_reject {
            (
                language
                    .localized(copy::topology::BUILTIN_STRATEGY)
                    .to_owned(),
                REJECT_TARGET.to_owned(),
            )
        } else {
            let live_global = self
                .policy_groups()
                .find(|group| group.name == manis_profile::MANIS_GLOBAL_GROUP_NAME)
                .and_then(|group| self.selected_node_for_policy(group))
                .map(|node| node.name.clone());
            let global_exit = live_global
                .or_else(|| {
                    self.managed_policies
                        .node_selections
                        .global()
                        .map(|id| id.node_name.clone())
                })
                .unwrap_or_else(|| DIRECT_TARGET.to_owned());
            (
                language
                    .localized(copy::topology::GLOBAL_STRATEGY)
                    .to_owned(),
                global_exit,
            )
        };
        let (latency_ms, latency_measured_at) = if is_direct || is_reject {
            (None, None)
        } else {
            self.resolved_policy_exit_latency(&exit_name, None)
        };
        let is_testing = if is_direct || is_reject {
            false
        } else {
            self.is_tree_policy_name_benchmarking(&target_name)
        };
        PolicySlot {
            name: target_name,
            strategy,
            exit_name,
            latency_ms,
            latency_measured_at,
            is_testing,
            is_direct,
            is_reject,
        }
    }

    fn collect_active_exit_slots(&self, collected: &CollectedPolicySlots) -> Vec<ActiveExitSlot> {
        let CollectedPolicySlots {
            slots: policy_slots,
            exit_protocols,
            exit_latencies,
        } = collected;
        let mut exit_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut exit_order: Vec<String> = Vec::new();
        for slot in policy_slots {
            let count = exit_counts.entry(slot.exit_name.clone()).or_insert(0);
            if *count == 0 {
                exit_order.push(slot.exit_name.clone());
            }
            *count += 1;
        }

        exit_order
            .into_iter()
            .map(|exit_name| {
                let is_direct = exit_name.eq_ignore_ascii_case(DIRECT_TARGET);
                let is_reject = exit_name.eq_ignore_ascii_case(REJECT_TARGET);
                let serving_count = exit_counts.get(&exit_name).copied().unwrap_or(0);
                let region = if is_direct {
                    "CN".to_owned()
                } else if is_reject {
                    "NO".to_owned()
                } else {
                    region_code(&exit_name)
                };
                let protocol = if is_direct {
                    DIRECT_TARGET.to_owned()
                } else if is_reject {
                    REJECT_TARGET.to_owned()
                } else {
                    exit_protocols.get(&exit_name).cloned().unwrap_or_default()
                };
                let (latency_ms, latency_measured_at) = if is_direct || is_reject {
                    (None, None)
                } else {
                    let fallback = exit_latencies.get(&exit_name).and_then(|(ms, _)| *ms);
                    self.resolved_policy_exit_latency(&exit_name, fallback)
                };
                let exit_ip = if is_direct || is_reject {
                    None
                } else {
                    self.tree_node_exit_ip(&exit_name)
                };
                let is_testing = if is_direct || is_reject {
                    false
                } else {
                    self.is_tree_node_benchmarking(&exit_name)
                };
                ActiveExitSlot {
                    name: exit_name,
                    region,
                    protocol,
                    latency_ms,
                    latency_measured_at,
                    exit_ip,
                    is_testing,
                    serving_count,
                    is_direct,
                    is_reject,
                }
            })
            .collect()
    }
}

fn format_manual_rule_summary(rule: &ManualRule) -> String {
    match rule.conditions().first() {
        Some(cond) => format!("{} {}", cond.kind().display_label(), cond.parameter()),
        None => "FINAL".to_owned(),
    }
}

fn format_manual_rule_value(rule: &ManualRule) -> String {
    match rule.conditions().first() {
        Some(cond) => cond.parameter().to_owned(),
        None => "FINAL".to_owned(),
    }
}
