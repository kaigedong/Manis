use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{Context, Div, IntoElement, ParentElement, Render, Styled, Window, div, prelude::*, px};
use manis_core::{
    NodeWorkspaceState, PolicyCatalog, PolicyGroupId, PolicyWorkspaceState, PrimaryWorkspace,
    ProxyMode, RoutingMode, WindowSizeClass,
};
use manis_mihomo::{Connection, ObservedRouteEvidence, RuntimeConfig};
use manis_profile::{QxRuleList, SecretUrl};

use crate::{
    auto_connect, autostart,
    diagnostics::{self, LogLevel, UiEvent, record_event, trace_ui},
    kernel::KernelRuntime,
    localization::{CountNoun, Language, LanguagePreference, Localizer, Message, copy},
    mihomo::{
        self, ControllerRuntime, ControllerState, GeneratedProfileApply, KernelLogEntry,
        LiveRuntimeSession, LiveStreamStatus, LoadedProvider, RemoteSourceRefreshInterval,
        StoredQxRuleSource, StoredSingleNode, StoredSubscription, SubscriptionPreviewError,
        SubscriptionStoreError,
    },
    subscription::{SourceKind, SubscriptionInputError, SubscriptionPreview},
    subscription_input::{SubscriptionInputChanged, SubscriptionTextInput, TextInputSpec},
    system_proxy::{ProxyPorts, SystemProxySession, TunDnsSession},
    theme::Theme,
};

mod about;
mod activity;
mod configuration;
mod control;
mod exit_ip;
pub(crate) mod logs;
mod nodes;
mod policy_presentation;
mod policy_workspace;
mod presentation;
mod proxy_transition;
mod routing_apply;
mod routing_controls;
mod runtime_lifecycle;
mod stored_workspace;
mod subscription_workflow;
mod topology;
pub(crate) mod windows;
mod workspace_inputs;

#[cfg(not(test))]
use crate::core_update;
use configuration::{
    ImportQxRuleError, LocalRuleGroupDraft, LocalRuleGroupEditorState, ManualRuleConditionEditor,
    ManualRuleEditorState, ManualRuleInsert, ManualRulePopover, ManualRulePrefill,
    ProxySourceEditorState, QxRuleEditorPopover, QxRuleImportFeedback, QxRuleImportResult,
    QxRuleSourceRefreshState, RuleRowScope, RuleSourceState,
};
pub(crate) use nodes::benchmark_timestamp;
use nodes::{
    GroupBenchmarkNodeState, GroupBenchmarkProgressQueue, GroupBenchmarkState,
    GroupBenchmarkSummary, ManagedPolicyRuntimeState, ManagedPolicyState, NodeLatencyRecord,
    PolicyBenchmarkRun,
};
use policy_workspace::PolicySelectionRequest;
use presentation::{
    compact_proxy_mode_label, controller_state_label, format_bytes, policy_kind_label,
    policy_target_is_selectable, proxy_mode_label, routing_mode_label,
};
use proxy_transition::apply_proxy_mode_transition;
#[cfg(all(test, not(windows)))]
use proxy_transition::tun_dns_log_details;
use routing_apply::{
    RoutingApplyRollback, RoutingApplyState, SourceMutation, SourceRuntimeApply,
    mutate_saved_sources,
};
use runtime_lifecycle::LifecycleSubscriptions;
use runtime_lifecycle::{AppUpdateState, MihomoCoreUpdatePhase, MihomoCoreUpdateState};
use stored_workspace::StoredWorkspace;
use subscription_workflow::{
    DueRemoteSource, ImportedSubscription, ImportedSubscriptionState, SourceLoadOutcome,
    SourceRefreshSchedulerState, SubscriptionFeedback, SubscriptionImportRequest,
    managed_subscription_provider_index, source_kind,
};
#[cfg(all(test, not(windows)))]
use subscription_workflow::{ImportSubscriptionError, next_due_remote_source};
use topology::{TopologyState, WorkspaceViewMode};
use workspace_inputs::WorkspaceInputs;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum ConfigurationSection {
    #[default]
    General,
    Runtime,
    Tailscale,
    ProxySources,
    RuleSources,
    Updates,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum ProxySourceEditorKind {
    #[default]
    Subscription,
    SingleNode,
}

impl ConfigurationSection {
    const ALL: [Self; 6] = [
        Self::General,
        Self::Runtime,
        Self::Tailscale,
        Self::ProxySources,
        Self::RuleSources,
        Self::Updates,
    ];

    const fn key(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Runtime => "runtime",
            Self::Tailscale => "tailscale",
            Self::ProxySources => "proxy-sources",
            Self::RuleSources => "rule-sources",
            Self::Updates => "updates",
        }
    }
}

type SingleNodeImportResult = Result<SourceLoadOutcome<StoredSingleNode>, SubscriptionStoreError>;
type QxRuleRefreshResult = Result<SourceMutation<StoredQxRuleSource>, ImportQxRuleError>;

enum PreferencePersistence {
    Saved,
    Skipped,
    Failed(SubscriptionStoreError),
}

type RoutingModeApplyResult = Result<PreferencePersistence, mihomo::LoadError>;

/// Whether opening Manis starts the managed kernel, and which step of that attempt is running.
#[derive(Debug, Default)]
pub(in crate::app) struct AutoConnectState {
    pub(super) enabled: bool,
    pub(super) stage: AutoConnectStage,
    pub(super) attempts: u8,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::app) enum AutoConnectStage {
    #[default]
    Idle,
    WaitingForCore,
    Connecting,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PolicyTargetSyncState {
    Idle { tick: u8 },
    InFlight,
}

impl Default for PolicyTargetSyncState {
    fn default() -> Self {
        Self::Idle { tick: 0 }
    }
}

pub struct ManisApp {
    localizer: Localizer,
    primary_workspace: PrimaryWorkspace,
    configuration_section: ConfigurationSection,
    configuration_scroll: gpui::ScrollHandle,
    nodes_scroll: gpui::ScrollHandle,
    routing_rules_scroll: gpui::ScrollHandle,
    configuration_navigation_scroll: gpui::ScrollHandle,
    nested_list_scrolls: RefCell<HashMap<String, crate::components::NestedUniformListScroll>>,
    configuration_add_section: Option<ConfigurationSection>,
    configuration_transfer: configuration::ConfigurationTransfer,
    settings_disclosure: configuration::SettingsDisclosureState,
    node_workspace: NodeWorkspaceState,
    workspace: PolicyWorkspaceState,
    topology: TopologyState,
    expanded_policy_group: Option<PolicyGroupId>,
    catalog: Option<PolicyCatalog>,
    runtime: KernelRuntime,
    mihomo_core_update_state: MihomoCoreUpdateState,
    app_update_state: AppUpdateState,
    app_update_dismissed_version: Option<String>,
    controller: ControllerState,
    observed_routes: Vec<ObservedRouteEvidence>,
    source_providers: Vec<LoadedProvider>,
    subscription_preview_providers: Vec<LoadedProvider>,
    subscription_action_generation: u64,
    subscription_store_dir: Option<PathBuf>,
    imported_subscriptions: Vec<ImportedSubscription>,
    saved_single_nodes: Vec<StoredSingleNode>,
    rule_sources: RuleSourceState,
    managed_policies: ManagedPolicyState,
    source_store_error: Option<SubscriptionStoreError>,
    proxy_mode: ProxyMode,
    proxy_mode_busy: Option<ProxyMode>,
    routing_mode: RoutingMode,
    routing_mode_busy: Option<RoutingMode>,
    routing_apply_state: RoutingApplyState,
    global_selection_busy: Option<String>,
    policy_selection_busy: Option<String>,
    proxy_runtime: RuntimeConfig,
    system_proxy: Arc<Mutex<SystemProxySession>>,
    tun_dns: Arc<Mutex<TunDnsSession>>,
    active_connections: Vec<Connection>,
    active_connections_generation: u64,
    activity_live: activity::ActivityLiveState,
    activity_tab: activity::ActivityWorkspaceTab,
    activity_filter: activity::ActivityRouteFilter,
    traffic_state: activity::TrafficViewState,
    traffic_collector: crate::telemetry::TrafficCollector,
    live_runtime: Option<LiveRuntimeSession>,
    live_generation: u64,
    managed_health_tick: u8,
    policy_target_sync: PolicyTargetSyncState,
    live_status: LiveStreamStatus,
    memory_usage: crate::memory::MemorySnapshot,
    memory_sampler: Option<gpui::Task<()>>,
    kernel_logs: VecDeque<KernelLogEntry>,
    logs_state: logs::LogsWorkspaceState,
    exit_ips: BTreeMap<String, (Option<String>, u64)>,
    exit_ip_probe_active: bool,
    pending_exit_ip_targets: Vec<mihomo::ProxyDelayTarget>,
    dark: bool,
    status: String,
    launch_at_login: bool,
    auto_connect: AutoConnectState,
    custom_proxy_dns_entries: Vec<mihomo::StoredProxyDnsEntry>,
    proxy_dns_editor: configuration::ProxyDnsEditorState,
    tailscale_config: mihomo::StoredTailscaleConfig,
    tailscale_status: mihomo::TailscaleRuntimeStatus,
    tailscale_editor: configuration::TailscaleEditorState,
    tailscale_probe_generation: u64,
    proxy_source_editor: ProxySourceEditorState,
    inputs: WorkspaceInputs,
    manual_rules: Vec<crate::manual_rule::ManualRule>,
    manual_rule_conditions: Vec<ManualRuleConditionEditor>,
    /// Values a connection offers for the first condition, cleared whenever the editor resets.
    manual_rule_prefills: Vec<ManualRulePrefill>,
    manual_rule_condition_count: usize,
    /// Where a new rule is inserted; rules created from the activity list must win.
    manual_rule_insert: ManualRuleInsert,
    manual_rule_target: String,
    manual_rule_editor_state: ManualRuleEditorState,
    manual_rule_popover: Option<ManualRulePopover>,
    manual_rule_error: Option<crate::manual_rule::ManualRuleError>,
    /// The rule list the rule editor and its rows act on.
    rule_editor_scope: RuleRowScope,
    local_rule_groups: Vec<mihomo::LocalRoutingRuleGroup>,
    local_rule_group_editor: LocalRuleGroupEditorState,
    local_rule_group_draft: LocalRuleGroupDraft,
    local_rule_group_delete: Option<usize>,
    lifecycle_subscriptions: LifecycleSubscriptions,
}

impl ManisApp {
    #[must_use]
    pub fn new() -> Self {
        let store = mihomo::imported_subscription_store_dir();
        let store = store.ok();
        diagnostics::initialize(store.as_deref().and_then(std::path::Path::parent));
        #[cfg(not(test))]
        match core_update::install_bundled_seed_if_missing() {
            Ok(core_update::SeedInstallOutcome::Installed(path)) => record_event(
                LogLevel::Info,
                "core.seed.installed",
                format!("path={}", path.display()),
            ),
            Ok(
                core_update::SeedInstallOutcome::AlreadyPresent(_)
                | core_update::SeedInstallOutcome::MissingSeed { .. },
            ) => {}
            Err(error) => record_event(LogLevel::Warn, "core.seed.failed", error.to_string()),
        }
        let language = Localizer::load(store.as_deref()).language();
        let runtime = KernelRuntime::configured(store.as_deref(), language);
        diagnostics::record_event(
            LogLevel::Info,
            "app.runtime.prepared",
            format!(
                "kernel={} ownership={} profile={}",
                runtime.kind().display_name(),
                if matches!(&*runtime, ControllerRuntime::Managed { .. }) {
                    "managed"
                } else if runtime.is_fixture() {
                    "fixture"
                } else {
                    "invalid"
                },
                runtime.profile_source().diagnostic_key()
            ),
        );
        let app = Self::with_runtime_and_store(runtime, store);
        #[cfg(not(test))]
        let app = {
            let mut app = app;
            app.recover_stale_system_proxy();
            app
        };
        app
    }

    #[must_use]
    pub fn new_with_lifecycle(cx: &mut Context<Self>) -> Self {
        let mut app = Self::new();
        app.lifecycle_subscriptions.app_lifecycle = Some(cx.on_app_quit(Self::shutdown_for_quit));
        app.restore_imported_subscriptions(cx);
        #[cfg(not(test))]
        app.sync_launch_at_login();
        if app.mihomo_core_update_state.is_installed() {
            #[cfg(not(test))]
            app.probe_mihomo_core_version(cx);
        } else {
            app.update_mihomo_core(cx);
        }
        app.maybe_auto_connect(cx);
        #[cfg(not(test))]
        app.maybe_auto_check_app_update(cx);
        app
    }

    #[must_use]
    #[cfg(any(test, feature = "snapshot-fixtures"))]
    #[doc(hidden)]
    pub fn with_fixture_controller(endpoint: impl Into<String>) -> Self {
        Self::with_runtime_and_store(
            KernelRuntime::mihomo(ControllerRuntime::Fixture {
                endpoint: endpoint.into(),
            }),
            None,
        )
    }

    /// Creates a deterministic fixture backed by an explicit subscription store.
    #[must_use]
    #[cfg(any(test, feature = "snapshot-fixtures"))]
    #[doc(hidden)]
    pub fn with_fixture_controller_and_subscription_store(
        endpoint: impl Into<String>,
        subscription_store_dir: PathBuf,
    ) -> Self {
        Self::with_runtime_and_store(
            KernelRuntime::mihomo(ControllerRuntime::Fixture {
                endpoint: endpoint.into(),
            }),
            Some(subscription_store_dir),
        )
    }

    #[allow(clippy::too_many_lines)] // One place that assembles the whole application state.
    fn with_runtime_and_store(
        runtime: KernelRuntime,
        subscription_store_dir: Option<PathBuf>,
    ) -> Self {
        let localizer = Localizer::load(subscription_store_dir.as_deref());
        let language = localizer.language();
        let launch_at_login = autostart::load_preference(subscription_store_dir.as_deref());
        let stored_workspace = StoredWorkspace::load(subscription_store_dir.as_deref());
        let status = Self::restored_workspace_status(
            &runtime,
            subscription_store_dir.as_deref(),
            &stored_workspace,
            language,
        );
        let StoredWorkspace {
            imported_subscriptions,
            saved_single_nodes,
            qx_rule_sources,
            local_rule_groups,
            routing_rule_group_order,
            collapsed_groups,
            managed_policy_groups,
            node_selection_preferences,
            benchmarks,
            node_latencies,
            exit_ips,
            routing_mode,
            custom_proxy_dns_entries,
            tailscale_config,
            error: source_store_error,
        } = stored_workspace;
        let mut tailscale_status = mihomo::TailscaleRuntimeStatus::default();
        tailscale_status.reset_for_config(tailscale_config.enabled);
        let traffic_collector = if cfg!(test) || runtime.is_fixture() {
            crate::telemetry::TrafficCollector::in_memory()
        } else {
            crate::telemetry::TrafficCollector::open(crate::brand::data_dir())
        };
        let default_rule_target = managed_policy_groups
            .first()
            .map_or_else(|| "DIRECT".to_owned(), |group| group.name.clone());
        let mut node_workspace = NodeWorkspaceState::default();
        node_workspace.replace_collapsed_groups(collapsed_groups.iter().map(String::as_str));
        let auto_connect_enabled = auto_connect::load_preference(subscription_store_dir.as_deref());
        Self {
            localizer,
            primary_workspace: PrimaryWorkspace::default(),
            configuration_section: ConfigurationSection::default(),
            configuration_scroll: gpui::ScrollHandle::new(),
            nodes_scroll: gpui::ScrollHandle::new(),
            routing_rules_scroll: gpui::ScrollHandle::new(),
            configuration_navigation_scroll: gpui::ScrollHandle::new(),
            nested_list_scrolls: RefCell::new(HashMap::new()),
            configuration_add_section: None,
            configuration_transfer: configuration::ConfigurationTransfer::default(),
            settings_disclosure: configuration::SettingsDisclosureState::default(),
            node_workspace,
            workspace: PolicyWorkspaceState::default(),
            topology: TopologyState::default(),
            expanded_policy_group: None,
            catalog: None,
            runtime,
            mihomo_core_update_state: Self::initial_mihomo_core_update_state(),
            app_update_state: AppUpdateState::Idle,
            app_update_dismissed_version: None,
            controller: ControllerState::Disconnected,
            observed_routes: Vec::new(),
            source_providers: Vec::new(),
            subscription_preview_providers: Vec::new(),
            subscription_action_generation: 0,
            subscription_store_dir,
            imported_subscriptions,
            saved_single_nodes,
            rule_sources: RuleSourceState::restored(
                qx_rule_sources,
                routing_rule_group_order,
                default_rule_target.clone(),
            ),
            managed_policies: ManagedPolicyState::restored(
                managed_policy_groups,
                node_selection_preferences,
                benchmarks,
                node_latencies,
            ),
            source_store_error,
            proxy_mode: ProxyMode::Off,
            proxy_mode_busy: None,
            routing_mode,
            routing_mode_busy: None,
            routing_apply_state: RoutingApplyState::default(),
            global_selection_busy: None,
            policy_selection_busy: None,
            proxy_runtime: RuntimeConfig::default(),
            system_proxy: Arc::new(Mutex::new(SystemProxySession::default())),
            tun_dns: Arc::new(Mutex::new(TunDnsSession::default())),
            active_connections: Vec::new(),
            active_connections_generation: 0,
            activity_live: activity::ActivityLiveState::default(),
            activity_tab: activity::ActivityWorkspaceTab::Live,
            activity_filter: activity::ActivityRouteFilter::All,
            traffic_state: activity::TrafficViewState::default(),
            traffic_collector,
            live_runtime: None,
            live_generation: 0,
            managed_health_tick: 0,
            policy_target_sync: PolicyTargetSyncState::default(),
            live_status: LiveStreamStatus::default(),
            memory_usage: crate::memory::MemorySnapshot {
                ui_bytes: crate::memory::sample_ui_memory_bytes(),
                kernel_bytes: None,
            },
            memory_sampler: None,
            kernel_logs: VecDeque::with_capacity(500),
            logs_state: logs::LogsWorkspaceState::default(),
            exit_ips,
            exit_ip_probe_active: false,
            pending_exit_ip_targets: Vec::new(),
            dark: false,
            status,
            launch_at_login,
            auto_connect: AutoConnectState {
                enabled: auto_connect_enabled,
                ..AutoConnectState::default()
            },
            custom_proxy_dns_entries,
            proxy_dns_editor: configuration::ProxyDnsEditorState::default(),
            tailscale_config,
            tailscale_status,
            tailscale_editor: configuration::TailscaleEditorState::default(),
            tailscale_probe_generation: 0,
            proxy_source_editor: ProxySourceEditorState::default(),
            inputs: WorkspaceInputs::default(),
            manual_rules: Vec::new(),
            manual_rule_conditions: Vec::new(),
            manual_rule_prefills: Vec::new(),
            manual_rule_condition_count: 1,
            manual_rule_insert: ManualRuleInsert::Append,
            manual_rule_target: default_rule_target.clone(),
            manual_rule_editor_state: ManualRuleEditorState::Closed,
            manual_rule_popover: None,
            manual_rule_error: None,
            rule_editor_scope: RuleRowScope::Manual,
            local_rule_groups,
            local_rule_group_editor: LocalRuleGroupEditorState::Closed,
            local_rule_group_draft: LocalRuleGroupDraft::new(default_rule_target.clone()),
            local_rule_group_delete: None,
            lifecycle_subscriptions: LifecycleSubscriptions::default(),
        }
    }

    pub(crate) fn attach_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace.resize(window.viewport_size().width.as_f32());
        crate::theme::sync_component_theme(self.theme(), self.dark, Some(window), cx);
        self.sync_window_inputs(window, cx);
        self.ensure_source_refresh_scheduler(cx);
        self.ensure_memory_sampler(cx);
        let _previous =
            self.lifecycle_subscriptions
                .window_bounds
                .replace(cx.observe_window_bounds(window, |this, window, cx| {
                    this.workspace.resize(window.viewport_size().width.as_f32());
                    cx.notify();
                }));
    }

    fn sync_window_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theme = self.theme();
        self.ensure_subscription_input(theme, window, cx);
        self.ensure_qx_rule_input(theme, window, cx);
        self.ensure_policy_group_inputs(theme, window, cx);
        self.ensure_runtime_search_inputs(theme, window, cx);
    }

    #[must_use]
    pub(super) fn language(&self) -> Language {
        self.localizer.language()
    }

    pub(in crate::app) fn nested_list_scroll(
        &self,
        key: &str,
    ) -> crate::components::NestedUniformListScroll {
        let mut scrolls = self.nested_list_scrolls.borrow_mut();
        if let Some(existing) = scrolls.get(key) {
            return existing.clone();
        }
        let handle = crate::components::NestedUniformListScroll::new();
        scrolls.insert(key.to_owned(), handle.clone());
        handle
    }

    #[must_use]
    fn language_preference(&self) -> LanguagePreference {
        self.localizer.preference()
    }

    fn ensure_subscription_input(
        &mut self,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = self.language();
        if let Some(input) = self.proxy_source_editor.input.as_ref() {
            input.update(cx, |input, cx| {
                input.set_theme(theme, self.dark, cx);
                input.set_language(language, cx);
            });
            if let Some(name_input) = self.proxy_source_editor.name_input.as_ref() {
                name_input.update(cx, |input, cx| {
                    input.set_theme(theme, self.dark, cx);
                    input.set_placeholder(
                        language.localized(copy::common::FOR_EXAMPLE_MY_SUBSCRIPTION),
                        cx,
                    );
                });
            }
            return;
        }

        let input = cx.new(|cx| {
            SubscriptionTextInput::new_with_language(language, theme, self.dark, window, cx)
        });
        let events = cx.subscribe(&input, |this, _input, _: &SubscriptionInputChanged, cx| {
            if !this.proxy_source_editor.is_importing()
                && this.proxy_source_editor.feedback != SubscriptionFeedback::Idle
            {
                this.proxy_source_editor.feedback = SubscriptionFeedback::Idle;
                cx.notify();
            }
        });
        self.proxy_source_editor.input = Some(input);
        self.proxy_source_editor.name_input = Some(cx.new(|cx| {
            SubscriptionTextInput::new_field(
                TextInputSpec::new(
                    "subscription-name-input",
                    language.localized(copy::common::FOR_EXAMPLE_MY_SUBSCRIPTION),
                    96,
                    theme,
                    self.dark,
                ),
                window,
                cx,
            )
        }));
        self.proxy_source_editor.input_events = Some(events);
        self.restore_imported_subscriptions(cx);
    }

    fn ensure_qx_rule_input(&mut self, theme: Theme, window: &mut Window, cx: &mut Context<Self>) {
        let language = self.language();
        if let Some(input) = self.inputs.qx_rule.as_ref() {
            input.update(cx, |input, cx| input.set_theme(theme, self.dark, cx));
            if let Some(input) = self.inputs.qx_rule_name.as_ref() {
                input.update(cx, |input, cx| {
                    input.set_theme(theme, self.dark, cx);
                    input.set_placeholder(
                        language.localized(copy::configuration::RULE_SOURCE_NAME_PLACEHOLDER),
                        cx,
                    );
                });
            }
            return;
        }
        let input = cx.new(|cx| {
            SubscriptionTextInput::new_field(
                TextInputSpec::new(
                    "qx-rule-url-input",
                    "https://example.com/rules.list",
                    16 * 1024,
                    theme,
                    self.dark,
                ),
                window,
                cx,
            )
        });
        let events = cx.subscribe(&input, |this, _input, _: &SubscriptionInputChanged, cx| {
            if this.rule_sources.feedback != QxRuleImportFeedback::Idle {
                this.rule_sources.feedback = QxRuleImportFeedback::Idle;
                cx.notify();
            }
        });
        self.inputs.qx_rule = Some(input);
        self.inputs.qx_rule_events = Some(events);
        let name_input = cx.new(|cx| {
            SubscriptionTextInput::new_field(
                TextInputSpec::new(
                    "qx-rule-name-input",
                    language.localized(copy::configuration::RULE_SOURCE_NAME_PLACEHOLDER),
                    96,
                    theme,
                    self.dark,
                ),
                window,
                cx,
            )
        });
        self.inputs.qx_rule_name_events = Some(cx.subscribe(
            &name_input,
            |this, _input, _: &SubscriptionInputChanged, cx| {
                if this.rule_sources.feedback != QxRuleImportFeedback::Idle {
                    this.rule_sources.feedback = QxRuleImportFeedback::Idle;
                    cx.notify();
                }
            },
        ));
        self.inputs.qx_rule_name = Some(name_input);
    }

    fn ensure_policy_group_inputs(
        &mut self,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = self.language();
        for input in [
            self.inputs.policy_group_name.as_ref(),
            self.inputs.policy_group_filter.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            input.update(cx, |input, cx| input.set_theme(theme, self.dark, cx));
        }
        if self.inputs.policy_group_name.is_none() {
            self.inputs.policy_group_name = Some(cx.new(|cx| {
                SubscriptionTextInput::new_field(
                    TextInputSpec::new(
                        "policy-group-name-input",
                        language.localized(copy::common::FOR_EXAMPLE_HONG_KONG_AUTO),
                        96,
                        theme,
                        self.dark,
                    ),
                    window,
                    cx,
                )
            }));
        }
        if self.inputs.policy_group_filter.is_none() {
            self.inputs.policy_group_filter = Some(cx.new(|cx| {
                SubscriptionTextInput::new_field(
                    TextInputSpec::new(
                        "policy-group-filter-input",
                        language.localized(copy::common::FOR_EXAMPLE_HONG_KONG),
                        256,
                        theme,
                        self.dark,
                    ),
                    window,
                    cx,
                )
            }));
        }
    }

    fn ensure_runtime_search_inputs(
        &mut self,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = self.language();
        if let Some(input) = self.inputs.activity_search.as_ref() {
            input.update(cx, |input, cx| {
                input.set_theme(theme, self.dark, cx);
                input.set_placeholder(
                    language.localized(copy::app::FILTER_BY_TARGET_PROCESS_RULE_OR_ROUTE),
                    cx,
                );
            });
        } else {
            let input = cx.new(|cx| {
                SubscriptionTextInput::new_field(
                    TextInputSpec::new(
                        "activity-search-input",
                        language.localized(copy::app::FILTER_BY_TARGET_PROCESS_RULE_OR_ROUTE),
                        256,
                        theme,
                        self.dark,
                    ),
                    window,
                    cx,
                )
            });
            let events = cx.subscribe(&input, |_this, _input, _: &SubscriptionInputChanged, cx| {
                cx.notify();
            });
            self.inputs.activity_search = Some(input);
            self.inputs.activity_search_events = Some(events);
        }

        if let Some(input) = self.inputs.logs_search.as_ref() {
            input.update(cx, |input, cx| {
                input.set_theme(theme, self.dark, cx);
                input.set_placeholder(
                    language.localized(copy::app::SEARCH_OPERATIONS_ERRORS_OR_LOG_LEVELS),
                    cx,
                );
            });
        } else {
            let input = cx.new(|cx| {
                SubscriptionTextInput::new_field(
                    TextInputSpec::new(
                        "logs-search-input",
                        language.localized(copy::app::SEARCH_OPERATIONS_ERRORS_OR_LOG_LEVELS),
                        256,
                        theme,
                        self.dark,
                    ),
                    window,
                    cx,
                )
            });
            let events = cx.subscribe(&input, |_this, _input, _: &SubscriptionInputChanged, cx| {
                cx.notify();
            });
            self.inputs.logs_search = Some(input);
            self.inputs.logs_search_events = Some(events);
        }
    }
}
/// Whether the controller Manis talks to is currently usable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ControllerReadiness {
    Connected,
    Disconnected,
}

/// Whether the active kernel and controller can hand traffic to a TUN device.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TunSupport {
    Supported,
    FixtureReadOnly,
}

/// The reason a proxy mode cannot be applied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProxyModeBlock {
    Busy,
    ControllerNotConnected,
    FixtureReadOnly,
}

impl ProxyModeBlock {
    /// A short phrase that fits after a tray menu label.
    pub(crate) const fn tray_reason(self, language: Language) -> &'static str {
        match self {
            Self::Busy => language.localized(copy::app::SWITCHING_STATUS),
            Self::ControllerNotConnected => language.localized(copy::app::CONNECT_FIRST),
            Self::FixtureReadOnly => language.localized(copy::app::TEST_FIXTURE_IS_READ_ONLY),
        }
    }
}

/// Decides whether `requested` can be applied, mirroring the guards in `apply_proxy_mode`.
///
/// Keeping this pure lets the tray disable an entry for exactly the reason the switch would
/// have failed, instead of duplicating the conditions and drifting from them.
const fn proxy_mode_block(
    requested: ProxyMode,
    switching: Option<ProxyMode>,
    controller: ControllerReadiness,
    tun: TunSupport,
) -> Option<ProxyModeBlock> {
    if switching.is_some() {
        return Some(ProxyModeBlock::Busy);
    }
    if matches!(controller, ControllerReadiness::Disconnected) {
        return Some(ProxyModeBlock::ControllerNotConnected);
    }
    match requested {
        ProxyMode::Off | ProxyMode::System => None,
        ProxyMode::Tun => match tun {
            TunSupport::Supported => None,
            TunSupport::FixtureReadOnly => Some(ProxyModeBlock::FixtureReadOnly),
        },
    }
}

impl ManisApp {
    pub(crate) fn toggle_active_workspace_view(&mut self, cx: &mut Context<Self>) -> bool {
        if self
            .topology
            .toggle_view_for(self.primary_workspace)
            .is_some()
        {
            cx.notify();
            true
        } else {
            false
        }
    }

    pub(crate) fn clear_topology_pins(&mut self, cx: &mut Context<Self>) -> bool {
        if self.topology.clear_pins() {
            cx.notify();
            true
        } else {
            false
        }
    }

    fn workspace_content(
        &mut self,
        size_class: WindowSizeClass,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        // Every workspace shares one centred reading column, so a very wide window never
        // stretches a rule row or a latency value across the whole screen.
        div()
            .relative()
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .overflow_hidden()
            .flex()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .max_w(crate::theme::LayoutMetric::ContentMaxWidth.px())
                    .h_full()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .when(self.primary_workspace == PrimaryWorkspace::Nodes, |main| {
                        main.child(self.node_workspace(theme, size_class, cx))
                    })
                    .when(
                        self.primary_workspace == PrimaryWorkspace::RoutingRules,
                        |main| {
                            main.child(self.routing_rules_workspace(theme, size_class, window, cx))
                        },
                    )
                    .when(
                        self.primary_workspace == PrimaryWorkspace::Activity,
                        |main| main.child(self.activity_workspace(theme, size_class, cx)),
                    )
                    .when(self.primary_workspace == PrimaryWorkspace::Logs, |main| {
                        main.child(self.logs_workspace(theme, size_class, cx))
                    })
                    .when(
                        self.primary_workspace == PrimaryWorkspace::Configuration,
                        |main| {
                            main.child(self.configuration_workspace(theme, size_class, window, cx))
                        },
                    ),
            )
    }
}

impl Default for ManisApp {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for ManisApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size_class = WindowSizeClass::for_width(window.viewport_size().width.as_f32());
        let theme = self.theme();

        // Manis UI 2.0 shell: a full-height status rail beside one content column. The rail owns
        // navigation and telemetry; the command bar owns page identity and the two traffic
        // commands. No bottom status strip competes with content for height.
        div()
            .relative()
            .size_full()
            .flex()
            .bg(theme.window_backdrop)
            .text_color(theme.text_primary)
            .text_size(px(13.0))
            .child(self.navigation(theme, size_class, cx))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(self.command_bar(theme, size_class, cx))
                    .child(self.workspace_content(size_class, theme, window, cx)),
            )
    }
}

#[cfg(all(test, not(windows)))]
#[path = "app/tests.rs"]
mod tests;
