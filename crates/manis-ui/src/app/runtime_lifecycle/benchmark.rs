use super::{
    Context, ControllerState, Duration, GroupBenchmarkState, LogLevel, ManisApp,
    PolicyBenchmarkRun, UiEvent, benchmark_timestamp, copy, mihomo, record_event, trace_ui,
};

impl ManisApp {
    pub(in crate::app) fn schedule_automatic_policy_benchmarks(
        live_generation: u64,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| {
                    if this.live_generation != live_generation {
                        return;
                    }
                    this.start_due_automatic_policy_benchmark(cx);
                    Self::schedule_automatic_policy_benchmarks(live_generation, cx);
                });
            }
        })
        .detach();
    }

    pub(in crate::app) fn start_due_automatic_policy_benchmark(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.controller, ControllerState::Connected { .. })
            || self.configuration_transfer.active
            || self.proxy_mode_busy.is_some()
            || self.managed_policies.active_benchmark_generation.is_some()
        {
            return;
        }
        let now = benchmark_timestamp();
        // Settle any automatic group whose physical nodes were already measured in this live
        // session (e.g. by a sibling group sharing the same nodes) without re-testing every node.
        let settle_candidate = self.managed_policies.groups.iter().find_map(|managed| {
            if managed.strategy != manis_core::ManagedPolicyStrategy::LowestLatency {
                return None;
            }
            let group = self
                .policy_groups()
                .find(|group| group.name == managed.name)?;
            if self
                .managed_policies
                .settled_url_test_groups
                .contains(&group.id)
                || !self.group_nodes_measured_in_live_session(group)
            {
                return None;
            }
            let best_node = self.fastest_healthy_candidate_name(group)?;
            Some((group.id.clone(), group.name.clone(), best_node))
        });
        if let Some((group_id, group_name, best_node)) = settle_candidate {
            self.managed_policies
                .settled_url_test_groups
                .insert(group_id.clone());
            self.reconcile_url_test_group_baseline(group_id, group_name, best_node, cx);
            return;
        }
        let due_policy = self.managed_policies.groups.iter().find_map(|managed| {
            if managed.strategy != manis_core::ManagedPolicyStrategy::LowestLatency {
                return None;
            }
            let group = self
                .policy_groups()
                .find(|group| group.name == managed.name)?;
            let unsettled = !self
                .managed_policies
                .settled_url_test_groups
                .contains(&group.id);
            // If every physical node in this group already has a fresh shared latency record AND
            // the group's baseline has already been settled and stays within tolerance, reuse
            // those shared measurements instead of redundantly re-testing the same nodes.
            if !unsettled
                && self.group_nodes_fresh_in_shared_cache(group, now, managed.test_interval_secs)
                && !self.url_test_group_needs_refresh(group)
            {
                return None;
            }
            let key = Self::policy_group_benchmark_key(&group.id);
            let group_due = self
                .managed_policies
                .benchmarks
                .get(&key)
                .is_none_or(|state| state.is_due(now, managed.test_interval_secs));
            (unsettled || group_due || self.url_test_group_needs_refresh(group))
                .then(|| group.id.clone())
        });
        if let Some(id) = due_policy {
            self.start_policy_group_benchmark_with_ip_refresh(&id, false, cx);
        }
    }

    pub(in crate::app) fn start_policy_group_benchmark(
        &mut self,
        id: &manis_core::PolicyGroupId,
        cx: &mut Context<Self>,
    ) {
        self.start_policy_group_benchmark_with_ip_refresh(id, true, cx);
    }

    fn start_policy_group_benchmark_with_ip_refresh(
        &mut self,
        id: &manis_core::PolicyGroupId,
        refresh_exit_ip: bool,
        cx: &mut Context<Self>,
    ) {
        let language = self.language();
        if !matches!(self.controller, ControllerState::Connected { .. }) {
            language
                .localized(copy::app::START_MIHOMO_BEFORE_TESTING_THIS_POLICY_GROUP)
                .clone_into(&mut self.status);
            cx.notify();
            return;
        }
        let Some(group) = self.policy_groups().find(|group| group.id == *id).cloned() else {
            return;
        };
        let key = Self::policy_group_benchmark_key(&group.id);
        if matches!(
            self.managed_policies.benchmarks.get(&key),
            Some(GroupBenchmarkState::Running { .. })
        ) {
            return;
        }
        let targets = group
            .nodes
            .iter()
            .map(mihomo::ProxyDelayTarget::from_policy_node)
            .collect::<Vec<_>>();
        let exit_ip_targets = group
            .nodes
            .iter()
            .filter(|node| node.kind == manis_core::PolicyCandidateKind::Node)
            .map(mihomo::ProxyDelayTarget::from_policy_node)
            .collect::<Vec<_>>();
        if targets.is_empty() {
            language
                .localized(copy::app::THIS_POLICY_GROUP_HAS_NO_TESTABLE_CANDIDATES)
                .clone_into(&mut self.status);
            cx.notify();
            return;
        }
        let Some(generation) = self.begin_group_benchmark(key.clone()) else {
            language
                .localized(copy::app::ANOTHER_GROUP_IS_BEING_TESTED_WAIT_FOR_IT_TO_FINISH)
                .clone_into(&mut self.status);
            cx.notify();
            return;
        };
        self.status = copy::app::testing_policy_candidates(language, &group.name, targets.len());
        trace_ui(UiEvent::GroupBenchmarkStarted);

        let runtime = self.runtime.clone();
        let group_id = group.id.clone();
        let group_name = group.name.clone();
        let group_kind = group.kind;
        let total = targets.len();
        let tested_nodes = targets
            .iter()
            .map(|target| target.name().to_owned())
            .collect::<Vec<_>>();
        let run = PolicyBenchmarkRun {
            key,
            generation,
            group_id,
            group_name: group_name.clone(),
            group_kind,
            total,
            tested_nodes,
            refresh_exit_ip,
        };
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let result = executor
                .spawn(async move {
                    if group_kind == manis_core::PolicyGroupKind::Direct {
                        runtime
                            .test_proxy_delay_targets_with_progress(&targets, |_name, _delay| {})
                            .map(|delays| mihomo::PolicyGroupBenchmarkSnapshot {
                                delays,
                                current: None,
                            })
                    } else {
                        runtime.test_policy_group_delay(&group_name, &targets)
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                this.finish_policy_group_benchmark(run, result, exit_ip_targets, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn finish_policy_group_benchmark(
        &mut self,
        run: PolicyBenchmarkRun,
        result: Result<mihomo::PolicyGroupBenchmarkSnapshot, mihomo::LoadError>,
        exit_ip_targets: Vec<mihomo::ProxyDelayTarget>,
        cx: &mut Context<Self>,
    ) {
        let PolicyBenchmarkRun {
            key,
            generation,
            group_id,
            group_name,
            group_kind,
            total,
            tested_nodes,
            refresh_exit_ip,
        } = run;
        let language = self.language();
        if self.managed_policies.active_benchmark_generation != Some(generation) {
            return;
        }
        self.managed_policies.active_benchmark_generation = None;
        let successful_exit_ip_targets = successful_exit_ip_targets(&result, exit_ip_targets);
        let (delays, current, failure) = match result {
            Ok(snapshot) => (Some(snapshot.delays), snapshot.current, None),
            Err(error) => {
                record_event(
                    LogLevel::Warn,
                    "group.delay.failed",
                    format!("group={} error={error}", group_id.as_str()),
                );
                (
                    None,
                    None,
                    Some(Self::benchmark_failure_description(language, &error)),
                )
            }
        };
        let (reconcile_winner, confirmed_current) = self.ingest_policy_benchmark_delays(
            &group_id,
            group_kind,
            &tested_nodes,
            current.as_deref(),
            delays.as_ref(),
        );
        let has_delays = delays.is_some();
        let Some(state) = self.managed_policies.benchmarks.get_mut(&key) else {
            cx.notify();
            return;
        };
        let accepted = match delays {
            Some(delays) => state.complete(generation, total, delays),
            None => state.fail(generation, failure.clone()),
        };
        if !accepted {
            return;
        }
        let completed_summary = match state {
            GroupBenchmarkState::Complete { summary, .. } => Some(*summary),
            GroupBenchmarkState::Failed { .. } => None,
            GroupBenchmarkState::Idle | GroupBenchmarkState::Running { .. } => {
                record_event(
                    LogLevel::Warn,
                    "group_benchmark.completion_rejected",
                    "reason=unexpected_state_after_completion",
                );
                return;
            }
        };
        if let Some(summary) = completed_summary {
            trace_ui(UiEvent::GroupBenchmarkSucceeded);
            self.status =
                Self::policy_benchmark_status(language, group_kind, confirmed_current, summary);
            if let Some(best_node) = reconcile_winner {
                self.reconcile_url_test_group_baseline(group_id.clone(), group_name, best_node, cx);
            }
            if has_delays {
                self.sync_affected_url_test_groups(&tested_nodes, Some(&group_id), cx);
            }
        } else {
            trace_ui(UiEvent::GroupBenchmarkFailed);
            self.status = format!(
                "{}：{}",
                language.localized(copy::app::POLICY_GROUP_BENCHMARK_FAILED),
                failure.as_deref().unwrap_or_else(|| {
                    language.localized(copy::common::MIHOMO_DID_NOT_RETURN_A_RESULT)
                })
            );
        }
        self.persist_group_benchmarks();
        self.start_exit_ip_probe(successful_exit_ip_targets, refresh_exit_ip, cx);
        cx.notify();
    }

    fn ingest_policy_benchmark_delays<'a>(
        &mut self,
        group_id: &manis_core::PolicyGroupId,
        group_kind: manis_core::PolicyGroupKind,
        tested_nodes: &[String],
        current: Option<&'a str>,
        delays: Option<&std::collections::BTreeMap<String, u16>>,
    ) -> (Option<String>, Option<&'a str>) {
        let mut reconcile_winner = None;
        if let Some(delays) = delays {
            if let Some(catalog) = self.catalog.as_mut() {
                let _ = catalog.apply_group_benchmark(group_id, current, delays);
            }
            self.record_shared_node_latencies(tested_nodes, delays, benchmark_timestamp());
            reconcile_winner =
                self.initial_url_test_reconcile_winner(group_id, group_kind, current, delays);
        }
        let confirmed_current = current.filter(|name| {
            delays.is_some_and(|delays| {
                delays
                    .get(*name)
                    .is_some_and(|measured_delay| *measured_delay > 0)
            })
        });
        if current.is_some() && confirmed_current.is_none() {
            record_event(
                LogLevel::Warn,
                "group.delay.unhealthy_current_ignored",
                format!(
                    "group={} current={}",
                    group_id.as_str(),
                    current.unwrap_or("none")
                ),
            );
        }
        (reconcile_winner, confirmed_current)
    }

    fn initial_url_test_reconcile_winner(
        &mut self,
        group_id: &manis_core::PolicyGroupId,
        group_kind: manis_core::PolicyGroupKind,
        current: Option<&str>,
        delays: &std::collections::BTreeMap<String, u16>,
    ) -> Option<String> {
        if group_kind != manis_core::PolicyGroupKind::UrlTest || delays.is_empty() {
            return None;
        }
        if !self
            .managed_policies
            .settled_url_test_groups
            .insert(group_id.clone())
        {
            return None;
        }
        let fastest = delays
            .iter()
            .filter(|(_, delay)| **delay > 0)
            .min_by_key(|(_, delay)| **delay)
            .map(|(name, _)| name.clone())?;
        (current != Some(fastest.as_str())).then_some(fastest)
    }
}

fn successful_exit_ip_targets(
    result: &Result<mihomo::PolicyGroupBenchmarkSnapshot, mihomo::LoadError>,
    targets: Vec<mihomo::ProxyDelayTarget>,
) -> Vec<mihomo::ProxyDelayTarget> {
    let Ok(snapshot) = result else {
        return Vec::new();
    };
    targets
        .into_iter()
        .filter(|target| {
            snapshot
                .delays
                .get(target.name())
                .is_some_and(|delay| *delay > 0)
        })
        .collect()
}
