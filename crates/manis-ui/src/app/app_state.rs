//! Cohesive domain sub-state bundles owned by [`super::ManisApp`].
//!
//! Grouping tightly coupled UI and runtime fields into dedicated state structs keeps
//! `ManisApp` readable and enables disjoint borrows across independent app subsystems.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, VecDeque};

use manis_core::{ProxyMode, RoutingMode};
use manis_mihomo::Connection;

use super::{
    AppUpdateState, LocalRuleGroupDraft, LocalRuleGroupEditorState, ManualRuleConditionEditor,
    ManualRuleEditorState, ManualRuleInsert, ManualRulePopover, ManualRulePrefill,
    MihomoCoreUpdateState, PolicyTargetSyncState, RoutingApplyState, RuleRowScope, activity,
    configuration, logs,
};
use crate::mihomo::{
    KernelLogEntry, LiveRuntimeSession, LiveStreamStatus, ProxyDelayTarget, StoredProxyDnsEntry,
    StoredTailscaleConfig, TailscaleRuntimeStatus,
};

pub(in crate::app) struct WorkspaceScrollHandles {
    pub(in crate::app) configuration: gpui::ScrollHandle,
    pub(in crate::app) nodes: gpui::ScrollHandle,
    pub(in crate::app) routing_rules: gpui::ScrollHandle,
    pub(in crate::app) configuration_navigation: gpui::ScrollHandle,
    pub(in crate::app) nested_lists:
        RefCell<HashMap<String, crate::components::NestedUniformListScroll>>,
}

impl Default for WorkspaceScrollHandles {
    fn default() -> Self {
        Self {
            configuration: gpui::ScrollHandle::new(),
            nodes: gpui::ScrollHandle::new(),
            routing_rules: gpui::ScrollHandle::new(),
            configuration_navigation: gpui::ScrollHandle::new(),
            nested_lists: RefCell::new(HashMap::new()),
        }
    }
}

pub(in crate::app) struct UpdateCoordinatorState {
    pub(in crate::app) mihomo_core: MihomoCoreUpdateState,
    pub(in crate::app) app: AppUpdateState,
    pub(in crate::app) dismissed_app_version: Option<String>,
}

impl UpdateCoordinatorState {
    pub(in crate::app) fn new(mihomo_core: MihomoCoreUpdateState) -> Self {
        Self {
            mihomo_core,
            app: AppUpdateState::Idle,
            dismissed_app_version: None,
        }
    }
}

pub(in crate::app) struct TailscaleWorkspaceState {
    pub(in crate::app) config: StoredTailscaleConfig,
    pub(in crate::app) status: TailscaleRuntimeStatus,
    pub(in crate::app) editor: configuration::TailscaleEditorState,
    pub(in crate::app) probe_generation: u64,
}

impl TailscaleWorkspaceState {
    pub(in crate::app) fn new(config: StoredTailscaleConfig) -> Self {
        let mut status = TailscaleRuntimeStatus::default();
        status.reset_for_config(config.enabled);
        Self {
            config,
            status,
            editor: configuration::TailscaleEditorState::default(),
            probe_generation: 0,
        }
    }
}

#[derive(Default)]
pub(in crate::app) struct ExitIpProbeState {
    pub(in crate::app) cached: BTreeMap<String, (Option<String>, u64)>,
    pub(in crate::app) active: bool,
    pub(in crate::app) pending_targets: Vec<ProxyDelayTarget>,
}

impl ExitIpProbeState {
    pub(in crate::app) fn with_cached(cached: BTreeMap<String, (Option<String>, u64)>) -> Self {
        Self {
            cached,
            active: false,
            pending_targets: Vec::new(),
        }
    }
}

pub(in crate::app) struct ManualRuleEditorBundle {
    pub(in crate::app) conditions: Vec<ManualRuleConditionEditor>,
    /// Values a connection offers for the first condition, cleared whenever the editor resets.
    pub(in crate::app) prefills: Vec<ManualRulePrefill>,
    pub(in crate::app) condition_count: usize,
    /// Where a new rule is inserted; rules created from the activity list must win.
    pub(in crate::app) insert: ManualRuleInsert,
    pub(in crate::app) target: String,
    pub(in crate::app) state: ManualRuleEditorState,
    pub(in crate::app) popover: Option<ManualRulePopover>,
    pub(in crate::app) error: Option<crate::manual_rule::ManualRuleError>,
    /// The rule list the rule editor and its rows act on.
    pub(in crate::app) scope: RuleRowScope,
}

impl ManualRuleEditorBundle {
    pub(in crate::app) fn new(default_target: String) -> Self {
        Self {
            conditions: Vec::new(),
            prefills: Vec::new(),
            condition_count: 1,
            insert: ManualRuleInsert::Append,
            target: default_target,
            state: ManualRuleEditorState::Closed,
            popover: None,
            error: None,
            scope: RuleRowScope::Manual,
        }
    }
}

pub(in crate::app) struct LocalRuleGroupUiState {
    pub(in crate::app) editor: LocalRuleGroupEditorState,
    pub(in crate::app) draft: LocalRuleGroupDraft,
    pub(in crate::app) delete: Option<usize>,
}

impl LocalRuleGroupUiState {
    pub(in crate::app) fn new(default_target: String) -> Self {
        Self {
            editor: LocalRuleGroupEditorState::Closed,
            draft: LocalRuleGroupDraft::new(default_target),
            delete: None,
        }
    }
}

pub(in crate::app) struct ActivityWorkspaceState {
    pub(in crate::app) connections: Vec<Connection>,
    pub(in crate::app) connections_generation: u64,
    pub(in crate::app) live: activity::ActivityLiveState,
    pub(in crate::app) tab: activity::ActivityWorkspaceTab,
    pub(in crate::app) filter: activity::ActivityRouteFilter,
    pub(in crate::app) traffic: activity::TrafficViewState,
    pub(in crate::app) collector: crate::telemetry::TrafficCollector,
}

impl ActivityWorkspaceState {
    pub(in crate::app) fn new(collector: crate::telemetry::TrafficCollector) -> Self {
        Self {
            connections: Vec::new(),
            connections_generation: 0,
            live: activity::ActivityLiveState::default(),
            tab: activity::ActivityWorkspaceTab::Live,
            filter: activity::ActivityRouteFilter::All,
            traffic: activity::TrafficViewState::default(),
            collector,
        }
    }
}

pub(in crate::app) struct RuntimeTelemetryState {
    pub(in crate::app) memory_usage: crate::memory::MemorySnapshot,
    pub(in crate::app) memory_sampler: Option<gpui::Task<()>>,
    pub(in crate::app) kernel_logs: VecDeque<KernelLogEntry>,
    pub(in crate::app) logs_state: logs::LogsWorkspaceState,
}

impl RuntimeTelemetryState {
    pub(in crate::app) fn new() -> Self {
        Self {
            memory_usage: crate::memory::MemorySnapshot {
                ui_bytes: crate::memory::sample_ui_memory_bytes(),
                kernel_bytes: None,
            },
            memory_sampler: None,
            kernel_logs: VecDeque::with_capacity(500),
            logs_state: logs::LogsWorkspaceState::default(),
        }
    }
}

#[derive(Default)]
pub(in crate::app) struct ProxyDnsWorkspaceState {
    pub(in crate::app) entries: Vec<StoredProxyDnsEntry>,
    pub(in crate::app) editor: configuration::ProxyDnsEditorState,
}

impl ProxyDnsWorkspaceState {
    pub(in crate::app) fn new(entries: Vec<StoredProxyDnsEntry>) -> Self {
        Self {
            entries,
            editor: configuration::ProxyDnsEditorState::default(),
        }
    }
}

#[derive(Default)]
pub(in crate::app) struct BusyOperationsState {
    pub(in crate::app) proxy_mode: Option<ProxyMode>,
    pub(in crate::app) routing_mode: Option<RoutingMode>,
    pub(in crate::app) global_selection: Option<String>,
    pub(in crate::app) policy_selection: Option<String>,
    pub(in crate::app) routing_apply: RoutingApplyState,
}

#[derive(Default)]
pub(in crate::app) struct LiveSessionState {
    pub(in crate::app) runtime: Option<LiveRuntimeSession>,
    pub(in crate::app) generation: u64,
    pub(in crate::app) managed_health_tick: u8,
    pub(in crate::app) policy_target_sync: PolicyTargetSyncState,
    pub(in crate::app) status: LiveStreamStatus,
}
