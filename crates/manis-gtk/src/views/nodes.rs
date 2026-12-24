//! Workspace 1: Nodes — unified two-zone desktop layout (`Policy Groups` + `Node Sources` with
//! all subscription & single nodes) sharing the full-width expandable group-row UX of Routing
//! Rules, plus an interactive `List | Topology` view switcher.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{gdk, glib};
use libadwaita as adw;
use manis_service::control_api::{ControlRequest, PolicyGroupData, SelectPolicyParams};
use manis_service::service::{
    ManagedPolicySummaryData, NodeSourceGroupData, ServiceCommand, ServiceWorkspaceSnapshot,
};

use crate::model::{current_unix_secs, is_chinese_language, reorder_pipeline_ids, tr};
use crate::runtime::LinuxRuntime;
use crate::views::nodes_dialogs::{
    display_policy_target_name, make_latency_with_age, make_region_badge, show_add_source_dialog,
};
use crate::views::nodes_sources::populate_source_cards;
use crate::views::nodes_topology::NodesTopologyWorkbench;
use crate::views::policy_group_dialog::open_policy_group_dialog;
use crate::views::{ViewWithTick, clear_box, make_pill, make_segmented_box, make_toast};

#[derive(Clone, Copy, Eq, PartialEq)]
enum NodesViewMode {
    List,
    Topology,
}

struct NodesRenderState {
    mode: NodesViewMode,
    filter: String,
    expanded_policy: Option<String>,
    expanded_sources: Rc<RefCell<HashSet<String>>>,
    last_rendered: Option<(u64, u64, NodesViewMode, String)>,
    last_policies: Vec<PolicyGroupData>,
    last_sources: Vec<NodeSourceGroupData>,
}

struct NodesWidgets {
    mode_list_btn: gtk4::ToggleButton,
    mode_topo_btn: gtk4::ToggleButton,
    search_entry: gtk4::SearchEntry,
    view_stack: gtk4::Stack,
    policy_title: gtk4::Label,
    policy_count_pill: gtk4::Label,
    add_policy_btn: gtk4::Button,
    policy_list: gtk4::Box,
    policy_empty: gtk4::Box,
    sources_title: gtk4::Label,
    sources_count_pill: gtk4::Label,
    add_source_btn: gtk4::Button,
    sources_list: gtk4::Box,
}

/// Builds the Nodes workspace returning `(root_widget, on_state_changed, on_telemetry_tick)`.
#[allow(clippy::too_many_lines)]
pub fn build_nodes_view(
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> ViewWithTick {
    let outer = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(0)
        .vexpand(true)
        .hexpand(true)
        .build();

    let state = Rc::new(RefCell::new(NodesRenderState {
        mode: NodesViewMode::List,
        filter: String::new(),
        expanded_policy: None,
        expanded_sources: Rc::new(RefCell::new(HashSet::new())),
        last_rendered: None,
        last_policies: Vec::new(),
        last_sources: Vec::new(),
    }));

    let (toolbar, mode_list_btn, mode_topo_btn, search_entry) = build_nodes_toolbar();
    toolbar.set_margin_top(12);
    toolbar.set_margin_bottom(6);
    toolbar.set_margin_start(20);
    toolbar.set_margin_end(20);
    let toolbar_clamp = adw::Clamp::builder()
        .maximum_size(1120)
        .tightening_threshold(760)
        .child(&toolbar)
        .build();
    outer.append(&toolbar_clamp);

    let (
        list_container,
        policy_title,
        policy_count_pill,
        add_policy_btn,
        policy_list,
        policy_empty,
        sources_title,
        sources_count_pill,
        add_source_btn,
        sources_list,
    ) = build_list_sections(runtime, toast_overlay, on_state_changed);
    list_container.set_margin_top(8);
    list_container.set_margin_bottom(24);
    list_container.set_margin_start(20);
    list_container.set_margin_end(20);

    let list_clamp = adw::Clamp::builder()
        .maximum_size(1120)
        .tightening_threshold(760)
        .child(&list_container)
        .build();
    let list_scroller = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vexpand(true)
        .hexpand(true)
        .child(&list_clamp)
        .build();

    let topo_workbench = NodesTopologyWorkbench::new(
        Rc::clone(runtime),
        toast_overlay.clone(),
        Rc::clone(on_state_changed),
    );

    let view_stack = gtk4::Stack::builder()
        .transition_type(gtk4::StackTransitionType::None)
        .vhomogeneous(false)
        .hhomogeneous(false)
        .vexpand(true)
        .hexpand(true)
        .build();
    view_stack.add_named(&list_scroller, Some("list"));
    view_stack.add_named(&topo_workbench.widget(), Some("topology"));
    view_stack.set_visible_child_name("list");
    outer.append(&view_stack);

    let widgets = Rc::new(NodesWidgets {
        mode_list_btn,
        mode_topo_btn,
        search_entry,
        view_stack,
        policy_title,
        policy_count_pill,
        add_policy_btn,
        policy_list,
        policy_empty,
        sources_title,
        sources_count_pill,
        add_source_btn,
        sources_list,
    });

    let render_all = build_nodes_renderer(
        runtime,
        &widgets,
        &state,
        &topo_workbench,
        toast_overlay,
        on_state_changed,
    );

    wire_toolbar_interactions(&widgets, &state, &render_all);

    let on_tick: Rc<dyn Fn()> = {
        let rt = Rc::clone(runtime);
        let st = Rc::clone(&state);
        let render = Rc::clone(&render_all);
        Rc::new(move || {
            let snap = rt.borrow().snapshot();
            let age_bucket = current_unix_secs() / 10;
            let changed = {
                let s = st.borrow();
                let data_changed =
                    s.last_policies != snap.policies.groups || s.last_sources != snap.node_sources;
                let age_ticked = s
                    .last_rendered
                    .as_ref()
                    .is_some_and(|(_, prev_bucket, _, _)| *prev_bucket != age_bucket)
                    && (snap
                        .policies
                        .groups
                        .iter()
                        .any(|g| g.latency_measured_at_unix_secs.is_some())
                        || snap.node_sources.iter().any(|src| {
                            src.nodes
                                .iter()
                                .any(|n| n.latency_measured_at_unix_secs.is_some())
                        }));
                data_changed || age_ticked
            };
            if changed {
                render();
            }
        })
    };

    (outer.upcast(), render_all, on_tick)
}

fn build_nodes_toolbar() -> (
    gtk4::Box,
    gtk4::ToggleButton,
    gtk4::ToggleButton,
    gtk4::SearchEntry,
) {
    let bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);

    let seg = make_segmented_box();
    let list_btn = gtk4::ToggleButton::with_label("列表");
    list_btn.set_active(true);
    let topo_btn = gtk4::ToggleButton::with_label("拓扑");
    topo_btn.set_group(Some(&list_btn));
    seg.append(&list_btn);
    seg.append(&topo_btn);
    bar.append(&seg);

    let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    bar.append(&spacer);

    let search = gtk4::SearchEntry::builder()
        .placeholder_text("筛选策略组、节点、地区或协议…")
        .width_request(240)
        .build();
    bar.append(&search);

    (bar, list_btn, topo_btn, search)
}

type ListSectionsTuple = (
    gtk4::Box,
    gtk4::Label,
    gtk4::Label,
    gtk4::Button,
    gtk4::Box,
    gtk4::Box,
    gtk4::Label,
    gtk4::Label,
    gtk4::Button,
    gtk4::Box,
);

fn build_list_sections(
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> ListSectionsTuple {
    let container = gtk4::Box::new(gtk4::Orientation::Vertical, 12);

    // Zone 1: Policy Groups (full-width expandable rows matching Routing Rules UX)
    let policy_hdr = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    let policy_title = gtk4::Label::new(Some("策略组"));
    policy_title.add_css_class("manis-section-title");
    policy_hdr.append(&policy_title);

    let policy_count_pill = gtk4::Label::new(Some("0"));
    policy_count_pill.add_css_class("manis-caption");
    policy_count_pill.add_css_class("manis-mono");
    policy_hdr.append(&policy_count_pill);

    let spacer1 = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer1.set_hexpand(true);
    policy_hdr.append(&spacer1);

    let add_policy_btn = gtk4::Button::with_label("+ 新建策略组");
    add_policy_btn.add_css_class("manis-secondary-btn");
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        add_policy_btn.connect_clicked(move |btn| {
            let zh = is_chinese_language(&rt.borrow().snapshot().language);
            open_policy_group_dialog(btn, &rt, &toast, &cb, None, zh);
        });
    }
    policy_hdr.append(&add_policy_btn);
    container.append(&policy_hdr);

    let policy_list = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    policy_list.add_css_class("manis-grouped-card");
    container.append(&policy_list);

    let policy_empty = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    policy_empty.add_css_class("manis-card");
    let empty_lbl = gtk4::Label::new(Some("尚未配置策略组，可点击右上角「+ 新建策略组」。"));
    empty_lbl.set_halign(gtk4::Align::Start);
    empty_lbl.add_css_class("manis-muted");
    policy_empty.append(&empty_lbl);
    policy_empty.set_visible(false);
    container.append(&policy_empty);

    // Subtle divider between Zone 1 (Policy Groups) and Zone 2 (Node Sources)
    let sep = gtk4::Separator::new(gtk4::Orientation::Horizontal);
    sep.set_margin_top(4);
    sep.set_margin_bottom(2);
    container.append(&sep);

    // Zone 2: Node Sources (All Subscriptions + Saved Single Nodes)
    let sources_hdr = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    let sources_title = gtk4::Label::new(Some("节点来源"));
    sources_title.add_css_class("manis-section-title");
    sources_hdr.append(&sources_title);

    let sources_count_pill = gtk4::Label::new(Some("0"));
    sources_count_pill.add_css_class("manis-caption");
    sources_count_pill.add_css_class("manis-mono");
    sources_hdr.append(&sources_count_pill);

    let spacer2 = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer2.set_hexpand(true);
    sources_hdr.append(&spacer2);

    let add_source_btn = gtk4::Button::with_label("+ 添加来源");
    add_source_btn.add_css_class("manis-primary-btn");
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        add_source_btn.connect_clicked(move |btn| {
            let zh = is_chinese_language(&rt.borrow().snapshot().language);
            show_add_source_dialog(btn, &rt, &toast, &cb, zh);
        });
    }
    sources_hdr.append(&add_source_btn);
    container.append(&sources_hdr);

    let sources_list = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    container.append(&sources_list);

    (
        container,
        policy_title,
        policy_count_pill,
        add_policy_btn,
        policy_list,
        policy_empty,
        sources_title,
        sources_count_pill,
        add_source_btn,
        sources_list,
    )
}

fn wire_toolbar_interactions(
    widgets: &Rc<NodesWidgets>,
    state: &Rc<RefCell<NodesRenderState>>,
    render_all: &Rc<dyn Fn()>,
) {
    {
        let st = Rc::clone(state);
        let render = Rc::clone(render_all);
        widgets.mode_list_btn.connect_toggled(move |b| {
            if b.is_active() {
                st.borrow_mut().mode = NodesViewMode::List;
                render();
            }
        });
    }
    {
        let st = Rc::clone(state);
        let render = Rc::clone(render_all);
        widgets.mode_topo_btn.connect_toggled(move |b| {
            if b.is_active() {
                st.borrow_mut().mode = NodesViewMode::Topology;
                render();
            }
        });
    }
    {
        let st = Rc::clone(state);
        let render = Rc::clone(render_all);
        widgets.search_entry.connect_search_changed(move |entry| {
            st.borrow_mut().filter = entry.text().to_string();
            render();
        });
    }
}

fn build_nodes_renderer(
    runtime: &Rc<RefCell<LinuxRuntime>>,
    widgets: &Rc<NodesWidgets>,
    state: &Rc<RefCell<NodesRenderState>>,
    topo_workbench: &Rc<NodesTopologyWorkbench>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> Rc<dyn Fn()> {
    let rt = Rc::clone(runtime);
    let w = Rc::clone(widgets);
    let st = Rc::clone(state);
    let topo = Rc::clone(topo_workbench);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);

    Rc::new(move || {
        let snap = rt.borrow().snapshot();
        let (mode, filter, expanded_policy, expanded_sources, should_render) = {
            let mut s = st.borrow_mut();
            let age_bucket = current_unix_secs() / 10;
            let key = (snap.revision, age_bucket, s.mode, s.filter.clone());
            let changed = s.last_rendered.as_ref() != Some(&key);
            if changed {
                s.last_rendered = Some(key);
                s.last_policies.clone_from(&snap.policies.groups);
                s.last_sources.clone_from(&snap.node_sources);
            }
            (
                s.mode,
                s.filter.clone(),
                s.expanded_policy.clone(),
                Rc::clone(&s.expanded_sources),
                changed,
            )
        };
        if !should_render {
            return;
        }
        let zh = is_chinese_language(&snap.language);

        w.mode_list_btn.set_label(tr(zh, "列表", "List"));
        w.mode_topo_btn.set_label(tr(zh, "拓扑", "Topology"));
        w.search_entry.set_placeholder_text(Some(tr(
            zh,
            "筛选策略组、节点、地区或协议…",
            "Filter policy groups, nodes, region, or protocol…",
        )));

        w.policy_title.set_text(tr(zh, "策略组", "Policy Groups"));
        w.policy_count_pill.set_text(&format!(
            "{} {}",
            snap.policies.groups.len(),
            tr(zh, "个策略组", "groups")
        ));
        w.add_policy_btn
            .set_label(tr(zh, "+ 新建策略组", "+ New Policy Group"));

        let total_nodes: usize = snap.node_sources.iter().map(|s| s.nodes.len()).sum();
        w.sources_title.set_text(tr(zh, "节点来源", "Node Sources"));
        w.sources_count_pill.set_text(&format!(
            "{} {} · {} {}",
            snap.node_sources.len(),
            tr(zh, "个来源", "sources"),
            total_nodes,
            tr(zh, "个节点", "nodes")
        ));
        w.add_source_btn
            .set_label(tr(zh, "+ 添加来源", "+ Add Source"));

        let is_list = mode == NodesViewMode::List;
        w.view_stack
            .set_visible_child_name(if is_list { "list" } else { "topology" });

        if is_list {
            populate_policy_rows(
                &w.policy_list,
                &w.policy_empty,
                &snap,
                &filter,
                expanded_policy.as_deref(),
                &st,
                zh,
                &rt,
                &toast,
                &cb,
            );
            populate_source_cards(
                &w.sources_list,
                &snap,
                &filter,
                &expanded_sources,
                zh,
                &rt,
                &toast,
                &cb,
            );
        } else {
            topo.render(&snap, &filter, zh);
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn populate_policy_rows(
    list: &gtk4::Box,
    empty_box: &gtk4::Box,
    snap: &ServiceWorkspaceSnapshot,
    filter: &str,
    expanded_policy: Option<&str>,
    state: &Rc<RefCell<NodesRenderState>>,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    clear_box(list);
    let needle = filter.trim().to_lowercase();
    let exit_col_group = gtk4::SizeGroup::new(gtk4::SizeGroupMode::Horizontal);
    let latency_col_group = gtk4::SizeGroup::new(gtk4::SizeGroupMode::Horizontal);
    let open_drawer: Rc<RefCell<Option<(String, gtk4::Box)>>> = Rc::new(RefCell::new(None));
    let mut shown = 0usize;

    for group in &snap.policies.groups {
        let matches = needle.is_empty()
            || group.name.to_lowercase().contains(&needle)
            || group
                .current
                .as_deref()
                .is_some_and(|c| c.to_lowercase().contains(&needle))
            || group
                .candidates
                .iter()
                .any(|c| c.name.to_lowercase().contains(&needle));
        if !matches {
            continue;
        }
        let editable = snap
            .managed_policies
            .iter()
            .find(|cfg| cfg.name == group.name);
        let expanded = expanded_policy == Some(group.name.as_str());
        let row_wrapper = build_policy_group_row(
            group,
            editable,
            expanded,
            shown > 0,
            &needle,
            &exit_col_group,
            &latency_col_group,
            &open_drawer,
            state,
            zh,
            runtime,
            toast_overlay,
            on_state_changed,
        );
        list.append(&row_wrapper);
        shown += 1;
    }

    empty_box.set_visible(shown == 0);
    list.set_visible(shown > 0);
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn build_policy_group_row(
    group: &PolicyGroupData,
    editable: Option<&ManagedPolicySummaryData>,
    expanded: bool,
    has_top_divider: bool,
    needle: &str,
    exit_col_group: &gtk4::SizeGroup,
    latency_col_group: &gtk4::SizeGroup,
    open_drawer: &Rc<RefCell<Option<(String, gtk4::Box)>>>,
    state: &Rc<RefCell<NodesRenderState>>,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let container = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    container.add_css_class("manis-policy-group-item");

    let resolved_exit = group.current.as_deref().or(group.saved_target.as_deref());
    let current_exit = resolved_exit.unwrap_or_else(|| tr(zh, "无可用节点", "No nodes"));
    let active_cand =
        resolved_exit.and_then(|target| group.candidates.iter().find(|c| c.name == target));
    let exit_latency = group
        .latency_ms
        .or_else(|| active_cand.and_then(|c| c.latency_ms));
    let exit_measured_at = group
        .latency_measured_at_unix_secs
        .or_else(|| active_cand.and_then(|c| c.latency_measured_at_unix_secs));
    let exit_ip = group
        .exit_ip
        .as_deref()
        .or_else(|| active_cand.and_then(|c| c.exit_ip.as_deref()));

    let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    header.add_css_class("manis-policy-row");
    if has_top_divider {
        header.add_css_class("manis-policy-row-divider");
    }

    if editable.is_some() {
        let grip = gtk4::Image::from_icon_name("list-drag-handle-symbolic");
        grip.add_css_class("manis-drag-handle");
        grip.set_cursor_from_name(Some("grab"));
        grip.set_tooltip_text(Some(tr(
            zh,
            "按住上下拖动调整位置",
            "Drag to reorder policy group",
        )));
        header.append(&grip);
    } else {
        let grip_pad = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        grip_pad.set_width_request(16);
        header.append(&grip_pad);
    }

    let drawer_slot = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    drawer_slot.set_visible(expanded);
    if expanded {
        append_policy_candidate_drawer(
            &drawer_slot,
            group,
            current_exit,
            needle,
            zh,
            runtime,
            toast_overlay,
            on_state_changed,
        );
        *open_drawer.borrow_mut() = Some((group.name.clone(), drawer_slot.clone()));
    }

    let id_row = build_policy_identity_row(
        group,
        resolved_exit,
        current_exit,
        exit_latency,
        exit_measured_at,
        exit_ip,
        exit_col_group,
        latency_col_group,
        zh,
    );
    let toggle_btn = gtk4::Button::builder().child(&id_row).build();
    toggle_btn.add_css_class("manis-row-trigger");
    toggle_btn.set_hexpand(true);
    toggle_btn.set_cursor_from_name(Some("pointer"));
    wire_expand_toggle(
        &toggle_btn,
        state,
        open_drawer,
        &drawer_slot,
        group,
        current_exit,
        needle,
        zh,
        runtime,
        toast_overlay,
        on_state_changed,
    );
    header.append(&toggle_btn);

    let actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 2);
    actions.set_valign(gtk4::Align::Center);
    actions.append(&build_policy_test_button(
        group,
        zh,
        runtime,
        toast_overlay,
        on_state_changed,
    ));

    if let Some(cfg_group) = editable {
        let gear_btn = gtk4::Button::builder()
            .icon_name("emblem-system-symbolic")
            .tooltip_text(tr(zh, "编辑策略组", "Edit policy group"))
            .valign(gtk4::Align::Center)
            .build();
        gear_btn.add_css_class("manis-quiet-icon-btn");
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        let group_id = cfg_group.id.clone();
        gear_btn.connect_clicked(move |btn| {
            open_policy_group_dialog(btn, &rt, &toast, &cb, Some(&group_id), zh);
        });
        actions.append(&gear_btn);
    } else {
        let pad = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        pad.set_width_request(24);
        actions.append(&pad);
    }
    header.append(&actions);
    container.append(&header);
    container.append(&drawer_slot);
    if let Some(cfg_group) = editable {
        attach_policy_drag_and_drop(
            &container,
            &cfg_group.id,
            runtime,
            toast_overlay,
            on_state_changed,
        );
    }
    container
}

#[allow(clippy::too_many_arguments)]
fn build_policy_identity_row(
    group: &PolicyGroupData,
    resolved_exit: Option<&str>,
    current_exit: &str,
    exit_latency: Option<u64>,
    exit_measured_at: Option<u64>,
    exit_ip: Option<&str>,
    exit_col_group: &gtk4::SizeGroup,
    latency_col_group: &gtk4::SizeGroup,
    zh: bool,
) -> gtk4::Box {
    let id_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    id_row.set_hexpand(true);

    // Column 1: Group Name + quiet neutral strategy chip + muted node count
    let left_col = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    left_col.set_hexpand(true);

    let name_lbl = gtk4::Label::new(Some(&group.name));
    name_lbl.set_halign(gtk4::Align::Start);
    name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    name_lbl.add_css_class("manis-row-title");
    left_col.append(&name_lbl);

    let strat_short = if group.allows_manual_selection {
        tr(zh, "手动", "Manual")
    } else {
        tr(zh, "自动", "Auto")
    };
    let strat_pill = make_pill(strat_short, "manis-pill-muted");
    left_col.append(&strat_pill);

    let count_lbl = gtk4::Label::new(Some(&group.candidates.len().to_string()));
    count_lbl.add_css_class("manis-caption");
    count_lbl.add_css_class("manis-mono");
    left_col.append(&count_lbl);
    id_row.append(&left_col);

    // Column 2: Aligned Exit indicator (semantic dot + clean exit name, optional exit IP tooltip)
    let exit_col = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    exit_col.set_valign(gtk4::Align::Center);
    let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    dot.set_valign(gtk4::Align::Center);
    dot.add_css_class("manis-status-dot");
    let dot_class = match resolved_exit {
        None | Some("DIRECT") => "manis-dot-muted",
        Some("REJECT") => "manis-dot-err",
        Some(_) => "manis-dot-ok",
    };
    dot.add_css_class(dot_class);
    exit_col.append(&dot);

    let exit_lbl = gtk4::Label::new(Some(display_policy_target_name(current_exit, zh)));
    exit_lbl.set_halign(gtk4::Align::Start);
    exit_lbl.set_max_width_chars(26);
    exit_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    if let Some(ip) = exit_ip {
        exit_lbl.set_tooltip_text(Some(&format!("{current_exit} · IP {ip}")));
    }
    if resolved_exit.is_none() || matches!(resolved_exit, Some("DIRECT")) {
        exit_lbl.add_css_class("manis-muted");
    }
    exit_col.append(&exit_lbl);
    exit_col_group.add_widget(&exit_col);
    id_row.append(&exit_col);

    // Column 3: Aligned tabular latency + relative age
    let lat_box = make_latency_with_age(exit_latency, exit_measured_at, zh);
    latency_col_group.add_widget(&lat_box);
    id_row.append(&lat_box);

    id_row
}

#[allow(clippy::too_many_arguments)]
fn wire_expand_toggle(
    btn: &gtk4::Button,
    state: &Rc<RefCell<NodesRenderState>>,
    open_drawer: &Rc<RefCell<Option<(String, gtk4::Box)>>>,
    drawer_slot: &gtk4::Box,
    group: &PolicyGroupData,
    current_exit: &str,
    needle: &str,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let st = Rc::clone(state);
    let open_c = Rc::clone(open_drawer);
    let slot = drawer_slot.clone();
    let group_c = group.clone();
    let exit_c = current_exit.to_owned();
    let needle_c = needle.to_owned();
    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    btn.connect_clicked(move |_| {
        let mut s = st.borrow_mut();
        let closing = s.expanded_policy.as_deref() == Some(group_c.name.as_str());
        if closing {
            s.expanded_policy = None;
            drop(s);
            slot.set_visible(false);
            *open_c.borrow_mut() = None;
            return;
        }
        s.expanded_policy = Some(group_c.name.clone());
        drop(s);

        if let Some((_, prev_slot)) = open_c.borrow_mut().take() {
            prev_slot.set_visible(false);
        }
        if slot.first_child().is_none() {
            append_policy_candidate_drawer(
                &slot, &group_c, &exit_c, &needle_c, zh, &rt, &toast, &cb,
            );
        }
        slot.set_visible(true);
        *open_c.borrow_mut() = Some((group_c.name.clone(), slot.clone()));
    });
}

fn build_policy_test_button(
    group: &PolicyGroupData,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Button {
    let test_btn = gtk4::Button::builder()
        .icon_name("network-transmit-receive-symbolic")
        .tooltip_text(tr(zh, "测试此策略组延迟", "Test group latency"))
        .valign(gtk4::Align::Center)
        .build();
    test_btn.add_css_class("manis-quiet-icon-btn");
    test_btn.set_sensitive(!group.candidates.is_empty());
    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    let gname = group.name.clone();
    let cand_names: Vec<String> = group.candidates.iter().map(|c| c.name.clone()).collect();
    test_btn.connect_clicked(move |btn| {
        btn.set_sensitive(false);
        let rx = rt
            .borrow()
            .spawn_group_benchmark(gname.clone(), cand_names.clone());
        let btn_c = btn.clone();
        let toast_c = toast.clone();
        let cb_c = Rc::clone(&cb);
        glib::timeout_add_local(Duration::from_millis(120), move || match rx.try_recv() {
            Ok(Ok(count)) => {
                btn_c.set_sensitive(true);
                toast_c.add_toast(make_toast(&format!(
                    "{}: {count} {}",
                    tr(zh, "测速完成", "Tested"),
                    tr(zh, "个节点", "nodes")
                )));
                cb_c();
                glib::ControlFlow::Break
            }
            Ok(Err(err)) => {
                btn_c.set_sensitive(true);
                toast_c.add_toast(make_toast(&err));
                glib::ControlFlow::Break
            }
            Err(async_channel::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(async_channel::TryRecvError::Closed) => {
                btn_c.set_sensitive(true);
                glib::ControlFlow::Break
            }
        });
    });
    test_btn
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn append_policy_candidate_drawer(
    container: &gtk4::Box,
    group: &PolicyGroupData,
    current_exit: &str,
    needle: &str,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let drawer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    drawer.add_css_class("manis-policy-drawer");

    if group.candidates.is_empty() {
        let empty = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        empty.add_css_class("manis-policy-drawer-empty");
        let lbl = gtk4::Label::new(Some(tr(
            zh,
            "当前没有匹配此策略组的候选节点",
            "No candidates match this policy group",
        )));
        lbl.set_halign(gtk4::Align::Start);
        lbl.add_css_class("manis-caption");
        empty.append(&lbl);
        drawer.append(&empty);
        container.append(&drawer);
        return;
    }

    let lat_col_group = gtk4::SizeGroup::new(gtk4::SizeGroupMode::Horizontal);
    let mut shown = 0usize;

    for cand in group.candidates.iter().filter(|c| {
        needle.is_empty()
            || c.name.to_lowercase().contains(needle)
            || group.name.to_lowercase().contains(needle)
    }) {
        let selected = cand.name == current_exit;
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        row.set_hexpand(true);

        // Column 1: selection dot + region + candidate name + badges
        let name_col = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        name_col.set_hexpand(true);

        let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        dot.set_valign(gtk4::Align::Center);
        dot.add_css_class("manis-status-dot");
        dot.add_css_class(if selected {
            "manis-dot-ok"
        } else {
            "manis-dot-muted"
        });
        name_col.append(&dot);

        let display_name = display_policy_target_name(&cand.name, zh);
        let region = if cand.kind == "policy_group" || cand.kind == "builtin" {
            "--".to_owned()
        } else {
            manis_service::node_sources::region_code(&cand.name)
        };
        name_col.append(&make_region_badge(&region));

        let lbl = gtk4::Label::new(Some(display_name));
        lbl.set_halign(gtk4::Align::Start);
        lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        if selected {
            lbl.add_css_class("route-trace");
        }
        name_col.append(&lbl);

        if selected {
            name_col.append(&make_pill(tr(zh, "当前", "Active"), "manis-pill-accent"));
        }
        if cand.kind == "policy_group" {
            name_col.append(&make_pill(tr(zh, "策略组", "Group"), "manis-pill-muted"));
        }
        row.append(&name_col);

        // Column 2: Protocol / kind
        let proto_text = cand.protocol.as_deref().unwrap_or_else(|| {
            if cand.kind == "policy_group" {
                tr(zh, "策略组", "Group")
            } else if cand.kind == "builtin" {
                tr(zh, "内置", "Built-in")
            } else {
                "Proxy"
            }
        });
        let proto_lbl = gtk4::Label::new(Some(proto_text));
        proto_lbl.set_width_request(78);
        proto_lbl.set_halign(gtk4::Align::Start);
        proto_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        proto_lbl.add_css_class("manis-caption");
        proto_lbl.add_css_class("manis-mono");
        row.append(&proto_lbl);

        // Column 3: Exit IP
        let ip_lbl = gtk4::Label::new(Some(cand.exit_ip.as_deref().unwrap_or("—")));
        ip_lbl.set_width_request(116);
        ip_lbl.set_halign(gtk4::Align::Start);
        ip_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        ip_lbl.add_css_class("manis-caption");
        ip_lbl.add_css_class("manis-mono");
        row.append(&ip_lbl);

        // Column 4: Tabular latency + relative age
        let lat_box =
            make_latency_with_age(cand.latency_ms, cand.latency_measured_at_unix_secs, zh);
        lat_col_group.add_widget(&lat_box);
        row.append(&lat_box);

        if group.allows_manual_selection {
            let btn = gtk4::Button::builder().child(&row).build();
            btn.add_css_class("manis-node-row");
            if selected {
                btn.add_css_class("manis-node-selected");
            }
            btn.set_cursor_from_name(Some("pointer"));
            let rt = Rc::clone(runtime);
            let toast = toast_overlay.clone();
            let cb = Rc::clone(on_state_changed);
            let gname = group.name.clone();
            let cname = cand.name.clone();
            btn.connect_clicked(move |_| {
                let resp =
                    rt.borrow()
                        .dispatch(ServiceCommand::Control(ControlRequest::SelectPolicy(
                            SelectPolicyParams {
                                group: gname.clone(),
                                node: cname.clone(),
                            },
                        )));
                if !resp.ok
                    && let Some(err) = resp.error
                {
                    toast.add_toast(make_toast(&err.message));
                }
                cb();
            });
            drawer.append(&btn);
        } else {
            row.add_css_class("manis-policy-member-row");
            if selected {
                row.add_css_class("manis-node-selected");
            }
            row.set_tooltip_text(Some(tr(
                zh,
                "自动测速策略组会自动选择最优节点",
                "Automatic group selects the fastest node automatically",
            )));
            drawer.append(&row);
        }
        shown += 1;
    }

    if shown == 0 {
        let empty = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        empty.add_css_class("manis-policy-drawer-empty");
        let lbl = gtk4::Label::new(Some(tr(
            zh,
            "没有匹配当前筛选条件的候选节点",
            "No candidates match the current filter",
        )));
        lbl.set_halign(gtk4::Align::Start);
        lbl.add_css_class("manis-caption");
        empty.append(&lbl);
        drawer.append(&empty);
    }

    container.append(&drawer);
}

const POLICY_DND_PREFIX: &str = "policy:";

#[allow(clippy::too_many_lines)]
pub(crate) fn attach_policy_drag_and_drop(
    card: &gtk4::Box,
    policy_id: &str,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let drag_source = gtk4::DragSource::builder()
        .actions(gdk::DragAction::MOVE)
        .build();
    {
        let payload = format!("{POLICY_DND_PREFIX}{policy_id}");
        drag_source.connect_prepare(move |_, _, _| {
            Some(gdk::ContentProvider::for_value(&payload.to_value()))
        });
    }
    {
        let card_c = card.clone();
        drag_source.connect_drag_begin(move |src, _| {
            let paintable = gtk4::WidgetPaintable::new(Some(&card_c));
            src.set_icon(Some(&paintable), 24, 18);
            card_c.add_css_class("manis-dragging");
        });
    }
    {
        let card_c = card.clone();
        drag_source.connect_drag_end(move |_, _, _| {
            card_c.remove_css_class("manis-dragging");
        });
    }
    card.add_controller(drag_source);

    let drop_target = gtk4::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
    drop_target.set_preload(true);
    let drop_after = Rc::new(RefCell::new(false));
    {
        let card_c = card.clone();
        let after_c = Rc::clone(&drop_after);
        let target_id = policy_id.to_owned();
        drop_target.connect_motion(move |target, _x, y| {
            let valid_policy_drag = target
                .value()
                .and_then(|v| v.get::<String>().ok())
                .and_then(|s| s.strip_prefix(POLICY_DND_PREFIX).map(str::to_owned))
                .is_none_or(|dragged| dragged != target_id);
            let is_non_policy_payload = target
                .value()
                .and_then(|v| v.get::<String>().ok())
                .is_some_and(|s| !s.starts_with(POLICY_DND_PREFIX));
            if is_non_policy_payload || !valid_policy_drag {
                card_c.remove_css_class("manis-drop-above");
                card_c.remove_css_class("manis-drop-below");
                return gdk::DragAction::empty();
            }
            let after = y >= f64::from(card_c.height().max(1)) * 0.5;
            *after_c.borrow_mut() = after;
            if after {
                card_c.remove_css_class("manis-drop-above");
                card_c.add_css_class("manis-drop-below");
            } else {
                card_c.remove_css_class("manis-drop-below");
                card_c.add_css_class("manis-drop-above");
            }
            gdk::DragAction::MOVE
        });
    }
    {
        let card_c = card.clone();
        drop_target.connect_leave(move |_| {
            card_c.remove_css_class("manis-drop-above");
            card_c.remove_css_class("manis-drop-below");
        });
    }
    {
        let card_c = card.clone();
        let after_c = Rc::clone(&drop_after);
        let target_id = policy_id.to_owned();
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        drop_target.connect_drop(move |_, value, _x, y| {
            card_c.remove_css_class("manis-drop-above");
            card_c.remove_css_class("manis-drop-below");
            let Ok(raw_payload) = value.get::<String>() else {
                return false;
            };
            let Some(dragged_id) = raw_payload.strip_prefix(POLICY_DND_PREFIX) else {
                return false;
            };
            let place_after = if card_c.height() > 0 {
                y >= f64::from(card_c.height()) * 0.5
            } else {
                *after_c.borrow()
            };
            let current_order: Vec<String> = rt
                .borrow()
                .snapshot()
                .managed_policies
                .iter()
                .map(|m| m.id.clone())
                .collect();
            let Some(next_order) =
                reorder_pipeline_ids(&current_order, dragged_id, &target_id, place_after)
            else {
                return false;
            };
            let resp = rt
                .borrow()
                .dispatch(ServiceCommand::ReorderPolicyGroups { order: next_order });
            if !resp.ok
                && let Some(err) = resp.error
            {
                toast.add_toast(make_toast(&err.message));
            }
            cb();
            true
        });
    }
    card.add_controller(drop_target);
}
