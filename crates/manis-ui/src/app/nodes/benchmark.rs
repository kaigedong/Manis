use super::{
    BTreeMap, Context, GroupBenchmarkState, MAX_GROUP_BENCHMARK_NODES, ManisApp, ProxyDelayTarget,
    UiEvent, benchmark_timestamp, copy, mihomo, trace_ui,
};

pub(in crate::app) struct SourceGroupBenchmarkOutcome<'a> {
    pub(in crate::app) key: &'a str,
    pub(in crate::app) generation: u64,
    pub(in crate::app) total: usize,
    pub(in crate::app) tested_nodes: &'a [String],
    pub(in crate::app) result: Result<BTreeMap<String, u16>, mihomo::LoadError>,
    pub(in crate::app) exit_ip_targets: Vec<ProxyDelayTarget>,
}

impl ManisApp {
    pub(in crate::app) fn clear_managed_policy_benchmarks(
        &mut self,
        id: &str,
        previous_name: Option<&str>,
        next_name: Option<&str>,
    ) {
        self.managed_policies
            .benchmarks
            .remove(&Self::managed_policy_benchmark_key(id));
        for name in previous_name.into_iter().chain(next_name) {
            self.managed_policies
                .benchmarks
                .remove(&format!("policy:{name}"));
        }
    }

    pub(in crate::app) fn start_source_group_benchmark(
        &mut self,
        id: &str,
        name: &str,
        targets: Vec<ProxyDelayTarget>,
        cx: &mut Context<Self>,
    ) {
        let key = Self::source_group_benchmark_key(id);
        if matches!(
            self.managed_policies.benchmarks.get(&key),
            Some(GroupBenchmarkState::Running { .. })
        ) {
            return;
        }
        if targets.is_empty() {
            self.language()
                .localized(copy::nodes::THIS_SOURCE_HAS_NO_NODES_TO_TEST)
                .clone_into(&mut self.status);
            cx.notify();
            return;
        }
        if targets.len() > MAX_GROUP_BENCHMARK_NODES {
            let language = self.language();
            format!(
                "{}; {}",
                Self::group_limit_label(targets.len(), language),
                Self::single_test_limit_label(MAX_GROUP_BENCHMARK_NODES, language)
            )
            .clone_into(&mut self.status);
            cx.notify();
            return;
        }
        let Some(generation) = self.begin_group_benchmark(key.clone()) else {
            self.language()
                .localized(copy::nodes::A_GROUP_TEST_IS_ALREADY_RUNNING_WAIT_FOR_IT_TO)
                .clone_into(&mut self.status);
            cx.notify();
            return;
        };
        let language = self.language();
        self.status = format!(
            "{} “{name}” · {}",
            language.localized(copy::nodes::TESTING_SOURCE),
            Self::node_count_label(targets.len(), language)
        );
        trace_ui(UiEvent::GroupBenchmarkStarted);

        let runtime = self.runtime.clone();
        let progress =
            std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new()));
        self.poll_group_benchmark_progress(generation, key.clone(), progress.clone(), cx);
        let total = targets.len();
        let tested_nodes = targets
            .iter()
            .map(|target| target.name().to_owned())
            .collect::<Vec<_>>();
        let exit_ip_targets = targets.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let result = executor
                .spawn(async move {
                    runtime.test_proxy_delay_targets_with_progress(
                        &targets,
                        move |node_name, delay| {
                            if let Ok(mut updates) = progress.lock() {
                                updates.push_back((node_name.to_owned(), delay));
                            }
                        },
                    )
                })
                .await;
            this.update(cx, |this, cx| {
                this.finish_source_group_benchmark(
                    SourceGroupBenchmarkOutcome {
                        key: &key,
                        generation,
                        total,
                        tested_nodes: &tested_nodes,
                        result,
                        exit_ip_targets,
                    },
                    cx,
                );
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(in crate::app) fn finish_source_group_benchmark(
        &mut self,
        outcome: SourceGroupBenchmarkOutcome<'_>,
        cx: &mut Context<Self>,
    ) {
        let SourceGroupBenchmarkOutcome {
            key,
            generation,
            total,
            tested_nodes,
            result,
            exit_ip_targets,
        } = outcome;
        let language = self.language();
        if self.managed_policies.active_benchmark_generation != Some(generation) {
            return;
        }
        self.managed_policies.active_benchmark_generation = None;
        let failure = result
            .as_ref()
            .err()
            .map(|error| Self::benchmark_failure_description(language, error));
        let successful_exit_ip_targets = result
            .as_ref()
            .map(|delays| {
                exit_ip_targets
                    .into_iter()
                    .filter(|target| delays.get(target.name()).is_some_and(|delay| *delay > 0))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let measured_delays = result.as_ref().ok().cloned();
        let Some(state) = self.managed_policies.benchmarks.get_mut(key) else {
            cx.notify();
            return;
        };
        let accepted = match result {
            Ok(delays) => state.complete(generation, total, delays),
            Err(_error) => state.fail(generation, failure.clone()),
        };
        if !accepted {
            return;
        }
        let succeeded_summary = match state {
            GroupBenchmarkState::Complete { summary, .. } => Some(*summary),
            GroupBenchmarkState::Failed { .. } => None,
            _ => return,
        };
        if let Some(summary) = succeeded_summary {
            trace_ui(UiEvent::GroupBenchmarkSucceeded);
            self.status = format!(
                "{}: {}",
                language.localized(copy::nodes::SOURCE_TEST_COMPLETED),
                Self::success_fraction_label(summary.succeeded, summary.total, language)
            );
            if let Some(delays) = measured_delays.as_ref() {
                self.record_shared_node_latencies(tested_nodes, delays, benchmark_timestamp());
                self.sync_affected_url_test_groups(tested_nodes, None, cx);
            }
        } else {
            trace_ui(UiEvent::GroupBenchmarkFailed);
            self.status = format!(
                "{}：{}",
                language.localized(copy::nodes::SOURCE_TEST_FAILED),
                failure.as_deref().unwrap_or_else(|| {
                    language.localized(copy::common::MIHOMO_DID_NOT_RETURN_A_RESULT)
                })
            );
        }
        self.persist_group_benchmarks();
        self.start_exit_ip_probe(successful_exit_ip_targets, true, cx);
        cx.notify();
    }

    pub(in crate::app) fn resolve_node_delay_target(
        &self,
        node_name: &str,
    ) -> Option<ProxyDelayTarget> {
        if node_name.eq_ignore_ascii_case("DIRECT") || node_name.eq_ignore_ascii_case("REJECT") {
            return None;
        }
        for group in self.policy_groups() {
            if let Some(node) = group.nodes.iter().find(|node| node.name == node_name) {
                return Some(ProxyDelayTarget::from_policy_node(node));
            }
        }
        let has_local_sources = self
            .imported_subscriptions
            .iter()
            .any(|subscription| subscription.enabled)
            || !self.saved_single_nodes.is_empty();
        for source in self.node_source_groups(has_local_sources, self.language()) {
            if let Some(target) = source
                .delay_targets()
                .into_iter()
                .find(|target| target.name() == node_name)
            {
                return Some(target);
            }
        }
        Some(ProxyDelayTarget::direct(node_name.to_owned()))
    }

    pub(in crate::app) fn tree_node_exit_ip(&self, node_name: &str) -> Option<String> {
        if node_name == manis_profile::TAILSCALE_PROXY_NAME {
            return self
                .tailscale
                .status
                .tailscale_ip
                .clone()
                .or_else(|| self.exit_ip_label(node_name).map(str::to_owned));
        }
        self.exit_ip_label(node_name).map(str::to_owned)
    }

    pub(in crate::app) fn is_tree_policy_benchmarking(
        &self,
        group_id: &manis_core::PolicyGroupId,
    ) -> bool {
        self.managed_policies
            .benchmarks
            .get(&Self::policy_group_benchmark_key(group_id))
            .is_some_and(GroupBenchmarkState::is_running)
    }

    pub(in crate::app) fn is_tree_policy_name_benchmarking(&self, policy_name: &str) -> bool {
        if policy_name == manis_profile::TAILSCALE_PROXY_NAME {
            return self.tailscale.editor.is_probing();
        }
        let Some(group) = self.find_policy_group_for_tree_target(policy_name) else {
            return self.is_tree_node_benchmarking(policy_name);
        };
        if group.name == manis_profile::MANIS_GLOBAL_GROUP_NAME
            && let Some(selected) = self.selected_node_for_policy(group)
            && self.is_tree_node_benchmarking(&selected.name)
        {
            return true;
        }
        self.is_tree_policy_benchmarking(&group.id)
    }

    pub(in crate::app) fn is_tree_node_benchmarking(&self, node_name: &str) -> bool {
        if node_name == manis_profile::TAILSCALE_PROXY_NAME {
            return self.tailscale.editor.is_probing();
        }
        let single_key = Self::source_group_benchmark_key(&format!("node:{node_name}"));
        if self
            .managed_policies
            .benchmarks
            .get(&single_key)
            .is_some_and(GroupBenchmarkState::is_running)
        {
            return true;
        }
        self.policy_groups().any(|group| {
            group.nodes.iter().any(|node| node.name == node_name)
                && self
                    .managed_policies
                    .benchmarks
                    .get(&Self::policy_group_benchmark_key(&group.id))
                    .is_some_and(|state| match state {
                        GroupBenchmarkState::Running { results, .. } => {
                            !results.contains_key(node_name)
                        }
                        _ => false,
                    })
        })
    }

    fn find_policy_group_for_tree_target(
        &self,
        target_name: &str,
    ) -> Option<&manis_core::PolicyGroup> {
        let is_global_alias = target_name == manis_profile::MANIS_GLOBAL_GROUP_NAME
            || copy::configuration::GLOBAL_EXIT.matches(target_name);
        if is_global_alias {
            return self
                .policy_groups()
                .find(|group| group.name == manis_profile::MANIS_GLOBAL_GROUP_NAME);
        }
        self.policy_groups().find(|group| group.name == target_name)
    }

    pub(in crate::app) fn start_single_node_benchmark(
        &mut self,
        node_name: &str,
        cx: &mut Context<Self>,
    ) {
        if node_name.eq_ignore_ascii_case("DIRECT") || node_name.eq_ignore_ascii_case("REJECT") {
            return;
        }
        if node_name == manis_profile::TAILSCALE_PROXY_NAME {
            self.schedule_tailscale_status_probe(cx);
            return;
        }
        if !matches!(self.controller, mihomo::ControllerState::Connected { .. }) {
            self.language()
                .localized(copy::app::START_MIHOMO_BEFORE_TESTING_THIS_POLICY_GROUP)
                .clone_into(&mut self.status);
            cx.notify();
            return;
        }
        let Some(target) = self.resolve_node_delay_target(node_name) else {
            return;
        };
        let display_name = Self::policy_candidate_display_name(node_name).to_owned();
        self.start_source_group_benchmark(
            &format!("node:{node_name}"),
            &display_name,
            vec![target],
            cx,
        );
    }

    pub(in crate::app) fn benchmark_tree_policy_or_target(
        &mut self,
        target_name: &str,
        cx: &mut Context<Self>,
    ) {
        if target_name.eq_ignore_ascii_case("DIRECT") || target_name.eq_ignore_ascii_case("REJECT")
        {
            return;
        }
        if target_name == manis_profile::TAILSCALE_PROXY_NAME {
            self.schedule_tailscale_status_probe(cx);
            return;
        }
        if let Some(group) = self.find_policy_group_for_tree_target(target_name) {
            if group.name == manis_profile::MANIS_GLOBAL_GROUP_NAME
                && let Some(selected) = self.selected_node_for_policy(group)
            {
                let selected_name = selected.name.clone();
                self.start_single_node_benchmark(&selected_name, cx);
                return;
            }
            let group_id = group.id.clone();
            self.start_policy_group_benchmark(&group_id, cx);
            return;
        }
        self.start_single_node_benchmark(target_name, cx);
    }

    pub(in crate::app) fn benchmark_tree_targets(
        &mut self,
        target_names: &[String],
        label: &str,
        cx: &mut Context<Self>,
    ) {
        let mut unique_targets = Vec::new();
        for name in target_names {
            if name.eq_ignore_ascii_case("DIRECT") || name.eq_ignore_ascii_case("REJECT") {
                continue;
            }
            if !unique_targets.contains(name) {
                unique_targets.push(name.clone());
            }
        }
        if unique_targets.is_empty() {
            return;
        }
        if unique_targets.len() == 1 {
            self.benchmark_tree_policy_or_target(&unique_targets[0], cx);
            return;
        }
        if !matches!(self.controller, mihomo::ControllerState::Connected { .. }) {
            self.language()
                .localized(copy::app::START_MIHOMO_BEFORE_TESTING_THIS_POLICY_GROUP)
                .clone_into(&mut self.status);
            cx.notify();
            return;
        }
        let mut delay_targets = std::collections::BTreeSet::new();
        for target_name in &unique_targets {
            if target_name == manis_profile::TAILSCALE_PROXY_NAME {
                self.schedule_tailscale_status_probe(cx);
                continue;
            }
            if let Some(group) = self.find_policy_group_for_tree_target(target_name) {
                if let Some(selected) = self.selected_node_for_policy(group) {
                    if let Some(target) = self.resolve_node_delay_target(&selected.name) {
                        delay_targets.insert(target);
                    }
                } else {
                    for node in &group.nodes {
                        if node.kind == manis_core::PolicyCandidateKind::Node {
                            delay_targets.insert(ProxyDelayTarget::from_policy_node(node));
                        }
                    }
                }
            } else if let Some(target) = self.resolve_node_delay_target(target_name) {
                delay_targets.insert(target);
            }
        }
        if !delay_targets.is_empty() {
            self.start_source_group_benchmark(
                &format!("tree-multi:{label}"),
                label,
                delay_targets.into_iter().collect(),
                cx,
            );
        }
    }
}
