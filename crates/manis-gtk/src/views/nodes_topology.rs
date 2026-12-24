//! Interactive multi-tier DAG Topology workbench for the Nodes workspace:
//! - Top Inspector Bar with live transitive exit-chain breadcrumb, color legend, unpin chip,
//!   and `+ New Policy Group` trigger.
//! - Left-to-right DAG policy columns (`01 · 复合策略组` -> `02 · 策略组`) + `44px` Bézier bays +
//!   rightmost `全部节点` column with clickable source filter chips.
//! - Zero-flicker in-place hover/pin highlight tracing, peer-column auto-scroll, click-to-switch
//!   exit, two-step `+`/`-` member editing (`EditPolicyGroupMember`), and double-click latency test.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use manis_service::control_api::{ControlRequest, SelectPolicyParams};
use manis_service::localization::{Language, copy};
use manis_service::service::{ServiceCommand, ServiceWorkspaceSnapshot};
use manis_service::topology::{
    MemberEditAction, MemberEditOp, NodeHighlightRole, NodesTopoFocus, NodesTopologyModel,
    PolicyHighlightRole, TopoEdgeTone, TopoNodeItem, TopoPolicyItem, build_nodes_topology,
    compute_nodes_view_state, resolve_policy_exit_chain,
};

use crate::model::{current_unix_secs, format_inline_latency_with_age, strategy_label, tr};
use crate::runtime::LinuxRuntime;
use crate::views::nodes::attach_policy_drag_and_drop;
use crate::views::nodes_dialogs::{
    display_policy_target_name, make_latency_compact, make_region_badge,
};
use crate::views::policy_group_dialog::open_policy_group_dialog;
use crate::views::topology_canvas::{
    PortAnchor, PortDotSpec, PortSide, TopologyCanvasData, auto_scroll_scroller_to_widgets,
    build_topology_drawing_area, make_legend_entry, wire_scroller_redraw,
};
use crate::views::{clear_box, make_pill, make_toast};

const CARD_STATE_CLASSES: &[&str] = &[
    "manis-topo-card-focused",
    "manis-topo-card-active",
    "manis-topo-card-route",
    "manis-topo-card-armed-add",
    "manis-topo-card-armed-remove",
    "manis-topo-dimmed",
];

struct PolicyCardHandle {
    id: String,
    card: gtk4::Box,
    role_pill: gtk4::Label,
    member_bar: gtk4::Box,
    has_left_port: bool,
    has_right_port: bool,
}

struct NodeCardHandle {
    name: String,
    card: gtk4::Box,
    role_pill: gtk4::Label,
    member_bar: gtk4::Box,
}

struct NodesTopoState {
    zh: bool,
    model: NodesTopologyModel,
    source_filter: Option<String>,
    hovered: Option<NodesTopoFocus>,
    pinned: Option<NodesTopoFocus>,
    pending_edit: Option<MemberEditAction>,
    last_build_key: Option<(u64, u64, String, Option<String>)>,
    policy_handles: HashMap<String, PolicyCardHandle>,
    node_handles: HashMap<String, NodeCardHandle>,
    policy_scrollers: Vec<gtk4::ScrolledWindow>,
    nodes_scroller: Option<gtk4::ScrolledWindow>,
}

/// Stateful, zero-flicker GTK4 Nodes DAG Topology workbench.
pub struct NodesTopologyWorkbench {
    root: gtk4::Box,
    inspector_card: gtk4::Box,
    inspector_summary: gtk4::Box,
    unpin_btn: gtk4::Button,
    legend_active: gtk4::Label,
    legend_member: gtk4::Label,
    add_policy_btn: gtk4::Button,
    columns_host: gtk4::Box,
    drawing_area: gtk4::DrawingArea,
    canvas_data: Rc<RefCell<TopologyCanvasData>>,
    state: Rc<RefCell<NodesTopoState>>,
    runtime: Rc<RefCell<LinuxRuntime>>,
    toast_overlay: adw::ToastOverlay,
    on_state_changed: Rc<dyn Fn()>,
}

impl NodesTopologyWorkbench {
    /// Creates a new reusable Nodes DAG Topology workbench widget tree.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn new(
        runtime: Rc<RefCell<LinuxRuntime>>,
        toast_overlay: adw::ToastOverlay,
        on_state_changed: Rc<dyn Fn()>,
    ) -> Rc<Self> {
        let root = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(10)
            .vexpand(true)
            .hexpand(true)
            .margin_top(6)
            .margin_bottom(14)
            .margin_start(20)
            .margin_end(20)
            .build();

        let inspector_card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .build();
        inspector_card.add_css_class("manis-topo-inspector");

        let inspector_summary = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(6)
            .hexpand(true)
            .build();
        inspector_summary.set_valign(gtk4::Align::Center);
        inspector_card.append(&inspector_summary);

        let right_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        right_box.set_valign(gtk4::Align::Center);

        let legend_active_box = make_legend_entry("manis-topo-legend-ok", "当前激活出口");
        let legend_active = legend_active_box
            .last_child()
            .and_then(|w| w.downcast::<gtk4::Label>().ok())
            .unwrap_or_else(|| gtk4::Label::new(Some("当前激活出口")));
        right_box.append(&legend_active_box);

        let legend_member_box = make_legend_entry("manis-topo-legend-accent", "策略组成员节点");
        let legend_member = legend_member_box
            .last_child()
            .and_then(|w| w.downcast::<gtk4::Label>().ok())
            .unwrap_or_else(|| gtk4::Label::new(Some("策略组成员节点")));
        right_box.append(&legend_member_box);

        let unpin_btn = gtk4::Button::with_label("解除锁定");
        unpin_btn.add_css_class("manis-secondary-btn");
        unpin_btn.set_visible(false);
        right_box.append(&unpin_btn);

        let add_policy_btn = gtk4::Button::with_label("+ 新建策略组");
        add_policy_btn.add_css_class("manis-primary-btn");
        {
            let rt = Rc::clone(&runtime);
            let toast = toast_overlay.clone();
            let cb = Rc::clone(&on_state_changed);
            add_policy_btn.connect_clicked(move |btn| {
                let zh = crate::model::is_chinese_language(&rt.borrow().snapshot().language);
                open_policy_group_dialog(btn, &rt, &toast, &cb, None, zh);
            });
        }
        right_box.append(&add_policy_btn);
        inspector_card.append(&right_box);
        root.append(&inspector_card);

        let canvas_card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .vexpand(true)
            .hexpand(true)
            .build();
        canvas_card.add_css_class("manis-topo-canvas");

        let canvas_data = Rc::new(RefCell::new(TopologyCanvasData::default()));
        let drawing_area = build_topology_drawing_area(Rc::clone(&canvas_data));

        let columns_host = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .vexpand(true)
            .hexpand(true)
            .build();

        let overlay = gtk4::Overlay::new();
        overlay.set_vexpand(true);
        overlay.set_hexpand(true);
        overlay.set_child(Some(&columns_host));
        overlay.add_overlay(&drawing_area);
        canvas_card.append(&overlay);
        root.append(&canvas_card);

        let state = Rc::new(RefCell::new(NodesTopoState {
            zh: true,
            model: NodesTopologyModel::default(),
            source_filter: None,
            hovered: None,
            pinned: None,
            pending_edit: None,
            last_build_key: None,
            policy_handles: HashMap::new(),
            node_handles: HashMap::new(),
            policy_scrollers: Vec::new(),
            nodes_scroller: None,
        }));

        let wb = Rc::new(Self {
            root,
            inspector_card,
            inspector_summary,
            unpin_btn,
            legend_active,
            legend_member,
            add_policy_btn,
            columns_host,
            drawing_area,
            canvas_data,
            state,
            runtime,
            toast_overlay,
            on_state_changed,
        });

        // Unpin button click handler
        {
            let wb_c = Rc::clone(&wb);
            wb.unpin_btn.connect_clicked(move |_| {
                {
                    let mut st = wb_c.state.borrow_mut();
                    st.pinned = None;
                    st.pending_edit = None;
                }
                wb_c.sync_visual_state();
            });
        }

        // Clicking empty canvas space clears pending member edit first, then unpins.
        {
            let click = gtk4::GestureClick::new();
            click.set_propagation_phase(gtk4::PropagationPhase::Bubble);
            let wb_c = Rc::clone(&wb);
            click.connect_released(move |_gesture, _n, _x, _y| {
                let changed = {
                    let mut st = wb_c.state.borrow_mut();
                    if st.pending_edit.take().is_some() {
                        true
                    } else {
                        st.pinned.take().is_some()
                    }
                };
                if changed {
                    wb_c.sync_visual_state();
                }
            });
            canvas_card.add_controller(click);
        }

        wb
    }

    /// Returns the root GTK widget to mount into the Nodes `gtk4::Stack`.
    #[must_use]
    pub fn widget(&self) -> gtk4::Box {
        self.root.clone()
    }

    /// Re-synchronizes the topology DOM if `(snap.revision, filter, source_filter)` changed,
    /// then refreshes highlight roles, inspector breadcrumbs, and Bézier curves.
    pub fn render(self: &Rc<Self>, snap: &ServiceWorkspaceSnapshot, filter: &str, zh: bool) {
        self.legend_active
            .set_text(tr(zh, "当前激活出口", "Active exit"));
        self.legend_member
            .set_text(tr(zh, "策略组成员节点", "Group member"));
        self.unpin_btn.set_label(tr(zh, "解除锁定", "Unpin"));
        self.add_policy_btn
            .set_label(tr(zh, "+ 新建策略组", "+ New Policy Group"));

        let source_filter = self.state.borrow().source_filter.clone();
        let age_bucket = current_unix_secs() / 10;
        let build_key = (
            snap.revision,
            age_bucket,
            filter.to_owned(),
            source_filter.clone(),
        );
        let needs_rebuild = self.state.borrow().last_build_key.as_ref() != Some(&build_key);

        if needs_rebuild {
            let model = build_nodes_topology(snap, source_filter.as_deref(), filter);
            {
                let mut st = self.state.borrow_mut();
                st.zh = zh;
                st.last_build_key = Some(build_key);
                st.source_filter.clone_from(&model.active_source_filter);
                st.pending_edit = None;
                // Keep pin if target still exists.
                if let Some(NodesTopoFocus::Policy(ref pid)) = st.pinned
                    && !model.policies.iter().any(|p| p.id == *pid)
                {
                    st.pinned = None;
                }
                if let Some(NodesTopoFocus::Node(ref name)) = st.pinned
                    && !model.visible_nodes.iter().any(|n| n.name == *name)
                {
                    st.pinned = None;
                }
                st.model = model;
            }
            self.rebuild_columns();
        } else {
            self.state.borrow_mut().zh = zh;
        }

        self.sync_visual_state();
        let area = self.drawing_area.clone();
        glib::idle_add_local_once(move || {
            area.queue_draw();
        });
    }

    #[allow(clippy::too_many_lines)]
    fn rebuild_columns(self: &Rc<Self>) {
        clear_box(&self.columns_host);
        self.canvas_data.borrow_mut().ports.clear();
        {
            let mut st = self.state.borrow_mut();
            st.policy_handles.clear();
            st.node_handles.clear();
            st.policy_scrollers.clear();
            st.nodes_scroller = None;
        }

        let (model, zh) = {
            let st = self.state.borrow();
            (st.model.clone(), st.zh)
        };
        let lang = if zh {
            Language::SimplifiedChinese
        } else {
            Language::English
        };

        if model.policies.is_empty() && model.all_nodes.is_empty() {
            let empty = gtk4::Label::new(Some(tr(
                zh,
                "尚未配置策略组与节点来源，请先添加订阅或新建策略组。",
                "No policy groups or node sources yet. Add a subscription or policy group first.",
            )));
            empty.add_css_class("manis-muted");
            empty.set_hexpand(true);
            empty.set_vexpand(true);
            self.columns_host.append(&empty);
            return;
        }

        let policy_layer_count = model.graph.layers.len().max(1);
        let total_cols = policy_layer_count + 1;
        let bay_width = if total_cols >= 3 { 40 } else { 48 };
        let use_hscroll = total_cols >= 4;

        let cols_row = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(0)
            .hexpand(true)
            .vexpand(true)
            .build();

        // 1..K Policy DAG layer columns
        if model.policies.is_empty() {
            let (col_box, scroller, list_box) = build_column_shell(
                &copy::topology::policy_groups_column(lang, 1, 0),
                "manis-topo-col-tag",
                use_hscroll,
                &self.drawing_area,
            );
            let lbl = gtk4::Label::new(Some(tr(zh, "暂无策略组", "No policy groups")));
            lbl.add_css_class("manis-muted");
            list_box.append(&lbl);
            self.state.borrow_mut().policy_scrollers.push(scroller);
            cols_row.append(&col_box);
        } else {
            for (layer_idx, policy_indices) in model.graph.layers.iter().enumerate() {
                if layer_idx > 0 {
                    cols_row.append(&make_bay_spacer(bay_width));
                }
                let col_num = layer_idx + 1;
                let (tag_label, tag_extra_class) = if policy_layer_count == 1 {
                    (
                        copy::topology::policy_groups_column(lang, 1, model.policies.len()),
                        None,
                    )
                } else if layer_idx + 1 < policy_layer_count {
                    (
                        copy::topology::composite_policies_column(
                            lang,
                            col_num,
                            policy_indices.len(),
                        ),
                        Some("manis-topo-col-tag-route"),
                    )
                } else {
                    (
                        copy::topology::policy_groups_column(lang, col_num, policy_indices.len()),
                        None,
                    )
                };

                let (col_box, scroller, list_box) = build_column_shell(
                    &tag_label,
                    tag_extra_class.unwrap_or("manis-topo-col-tag"),
                    use_hscroll,
                    &self.drawing_area,
                );

                for &p_idx in policy_indices {
                    let policy = &model.policies[p_idx];
                    let has_left = model.graph.has_incoming_policy[p_idx];
                    let has_right = !policy.members.is_empty();
                    let handle = self.build_policy_card(policy, has_left, has_right, lang, zh);
                    self.canvas_data.borrow_mut().ports.insert(
                        format!("p:{}", policy.id),
                        PortAnchor {
                            card: handle.card.clone().upcast(),
                            viewport: scroller.clone().upcast(),
                        },
                    );
                    list_box.append(&handle.card);
                    self.state
                        .borrow_mut()
                        .policy_handles
                        .insert(policy.id.clone(), handle);
                }

                self.state.borrow_mut().policy_scrollers.push(scroller);
                cols_row.append(&col_box);
            }
        }

        // Bay between last policy tier and All Nodes column
        cols_row.append(&make_bay_spacer(bay_width));

        // Rightmost column: All Physical & Builtin Nodes + Source Filter Chips
        let nodes_col_label = copy::topology::all_nodes_column(
            lang,
            policy_layer_count + 1,
            model.visible_nodes.len(),
        );
        let (nodes_col_box, nodes_header, nodes_scroller, nodes_list) = build_column_shell_ext(
            &nodes_col_label,
            "manis-topo-col-tag-ok",
            use_hscroll,
            &self.drawing_area,
        );

        if model.source_chips.len() > 1 {
            let filter_flow = gtk4::FlowBox::builder()
                .selection_mode(gtk4::SelectionMode::None)
                .column_spacing(4)
                .row_spacing(4)
                .max_children_per_line(8)
                .build();

            let all_btn = gtk4::Button::with_label(&copy::topology::all_sources_filter(
                lang,
                model.all_nodes.len(),
            ));
            all_btn.add_css_class("manis-topo-source-chip");
            if model.active_source_filter.is_none() {
                all_btn.add_css_class("manis-topo-source-chip-active");
            }
            {
                let wb_c = Rc::clone(self);
                all_btn.connect_clicked(move |_| {
                    wb_c.set_source_filter(None);
                });
            }
            filter_flow.insert(&all_btn, -1);

            for chip in &model.source_chips {
                let chip_name = if chip.id == "saved" {
                    tr(zh, "单节点", "Saved")
                } else {
                    chip.name.as_str()
                };
                let btn = gtk4::Button::with_label(&format!("{chip_name} ({})", chip.count));
                btn.add_css_class("manis-topo-source-chip");
                if model.active_source_filter.as_deref() == Some(chip.id.as_str()) {
                    btn.add_css_class("manis-topo-source-chip-active");
                }
                let wb_c = Rc::clone(self);
                let cid = chip.id.clone();
                btn.connect_clicked(move |_| {
                    wb_c.set_source_filter(Some(cid.clone()));
                });
                filter_flow.insert(&btn, -1);
            }
            nodes_header.append(&filter_flow);
        }

        if model.visible_nodes.is_empty() {
            let empty = gtk4::Label::new(Some(tr(zh, "暂无匹配节点", "No matching nodes")));
            empty.add_css_class("manis-muted");
            nodes_list.append(&empty);
        } else {
            for node in &model.visible_nodes {
                let handle = self.build_node_card(node, zh);
                self.canvas_data.borrow_mut().ports.insert(
                    format!("n:{}", node.name),
                    PortAnchor {
                        card: handle.card.clone().upcast(),
                        viewport: nodes_scroller.clone().upcast(),
                    },
                );
                nodes_list.append(&handle.card);
                self.state
                    .borrow_mut()
                    .node_handles
                    .insert(node.name.clone(), handle);
            }
        }

        self.state.borrow_mut().nodes_scroller = Some(nodes_scroller);
        cols_row.append(&nodes_col_box);

        if use_hscroll {
            let hscroll = gtk4::ScrolledWindow::builder()
                .hscrollbar_policy(gtk4::PolicyType::Automatic)
                .vscrollbar_policy(gtk4::PolicyType::Never)
                .hexpand(true)
                .vexpand(true)
                .child(&cols_row)
                .build();
            wire_scroller_redraw(&hscroll, &self.drawing_area);
            self.columns_host.append(&hscroll);
        } else {
            self.columns_host.append(&cols_row);
        }
    }

    fn set_source_filter(self: &Rc<Self>, next: Option<String>) {
        let (snap, filter, zh) = {
            let mut st = self.state.borrow_mut();
            let filter = st
                .last_build_key
                .as_ref()
                .map(|(_, _, f, _)| f.clone())
                .unwrap_or_default();
            st.source_filter = next;
            st.last_build_key = None;
            (self.runtime.borrow().snapshot(), filter, st.zh)
        };
        self.render(&snap, &filter, zh);
    }

    #[allow(clippy::too_many_lines)]
    fn build_policy_card(
        self: &Rc<Self>,
        policy: &TopoPolicyItem,
        has_left_port: bool,
        has_right_port: bool,
        lang: Language,
        zh: bool,
    ) -> PolicyCardHandle {
        let card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(4)
            .margin_start(6)
            .margin_end(6)
            .build();
        card.add_css_class("manis-topo-card");
        card.set_cursor_from_name(Some("pointer"));
        card.set_tooltip_text(Some(if policy.managed_id.is_some() {
            tr(
                zh,
                "单击锁定链路 · 双击测速策略组 · 按住上下拖动调整位置",
                "Click to pin · Double-click to benchmark · Drag to reorder",
            )
        } else {
            tr(
                zh,
                "单击锁定链路 · 双击测速策略组",
                "Click to pin · Double-click to benchmark group",
            )
        }));

        // Row 1: Drag grip + Title + Role pill + inline +/- member bar
        let row1 = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        if policy.managed_id.is_some() {
            let grip = gtk4::Image::from_icon_name("list-drag-handle-symbolic");
            grip.add_css_class("manis-drag-handle");
            grip.set_cursor_from_name(Some("grab"));
            row1.append(&grip);
        }
        let title = gtk4::Label::new(Some(&policy.name));
        title.add_css_class("manis-row-title");
        title.set_halign(gtk4::Align::Start);
        title.set_hexpand(true);
        title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        row1.append(&title);

        let role_pill = make_pill("", "manis-pill-accent");
        role_pill.set_visible(false);
        row1.append(&role_pill);

        let member_bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
        member_bar.set_visible(false);
        row1.append(&member_bar);
        card.append(&row1);

        // Row 2: Strategy badge + member count summary
        let row2 = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        row2.append(&make_pill(
            strategy_label(&policy.strategy, zh),
            "manis-pill-muted",
        ));
        let summary_text = copy::topology::policy_member_summary(
            lang,
            policy.sub_group_count,
            policy.leaf_node_count,
        );
        let count_lbl = gtk4::Label::new(Some(&summary_text));
        count_lbl.add_css_class("manis-caption");
        count_lbl.add_css_class("manis-mono");
        count_lbl.set_hexpand(true);
        count_lbl.set_halign(gtk4::Align::End);
        row2.append(&count_lbl);
        card.append(&row2);

        // Row 3: Active exit chip + latency
        let exit_chip = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        exit_chip.add_css_class("manis-topo-exit-chip");
        let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        dot.add_css_class("manis-status-dot");
        dot.add_css_class(if policy.current_exit.is_some() {
            "manis-dot-ok"
        } else {
            "manis-dot-muted"
        });
        dot.set_valign(gtk4::Align::Center);
        exit_chip.append(&dot);

        let exit_label_text = policy
            .current_exit
            .as_deref()
            .map_or("—", |n| display_policy_target_name(n, zh));
        let exit_lbl = gtk4::Label::new(Some(exit_label_text));
        exit_lbl.add_css_class("manis-caption");
        exit_lbl.set_hexpand(true);
        exit_lbl.set_halign(gtk4::Align::Start);
        exit_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        exit_chip.append(&exit_lbl);

        exit_chip.append(&make_latency_compact(
            policy.latency_ms,
            policy.latency_measured_at_unix_secs,
            zh,
        ));
        card.append(&exit_chip);

        // Hover controller (zero widget rebuild)
        {
            let motion = gtk4::EventControllerMotion::new();
            let wb_enter = Rc::clone(self);
            let pid_enter = policy.id.clone();
            motion.connect_enter(move |_, _, _| {
                let changed = {
                    let mut st = wb_enter.state.borrow_mut();
                    let next = Some(NodesTopoFocus::Policy(pid_enter.clone()));
                    if st.hovered == next {
                        false
                    } else {
                        st.hovered = next;
                        true
                    }
                };
                if changed {
                    wb_enter.sync_visual_state();
                }
            });
            let wb_leave = Rc::clone(self);
            let pid_leave = policy.id.clone();
            motion.connect_leave(move |_| {
                let changed = {
                    let mut st = wb_leave.state.borrow_mut();
                    if st.hovered.as_ref() == Some(&NodesTopoFocus::Policy(pid_leave.clone())) {
                        st.hovered = None;
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    wb_leave.sync_visual_state();
                }
            });
            card.add_controller(motion);
        }

        // Click (pin/switch) & Double-click (benchmark group)
        {
            let click = gtk4::GestureClick::new();
            let wb_c = Rc::clone(self);
            let pid = policy.id.clone();
            let pname = policy.name.clone();
            let members = policy.members.clone();
            let card_ref = card.clone();
            click.connect_released(move |gesture, n_press, x, y| {
                if x < 0.0
                    || y < 0.0
                    || x > f64::from(card_ref.width())
                    || y > f64::from(card_ref.height())
                {
                    return;
                }
                gesture.set_state(gtk4::EventSequenceState::Claimed);
                if n_press >= 2 {
                    wb_c.benchmark_policy_group(pname.clone(), members.clone());
                    return;
                }
                wb_c.on_policy_card_clicked(&pid);
            });
            card.add_controller(click);
        }

        if let Some(ref managed_id) = policy.managed_id {
            attach_policy_drag_and_drop(
                &card,
                managed_id,
                &self.runtime,
                &self.toast_overlay,
                &self.on_state_changed,
            );
        }

        PolicyCardHandle {
            id: policy.id.clone(),
            card,
            role_pill,
            member_bar,
            has_left_port,
            has_right_port,
        }
    }

    #[allow(clippy::too_many_lines)]
    fn build_node_card(self: &Rc<Self>, node: &TopoNodeItem, zh: bool) -> NodeCardHandle {
        let card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(3)
            .margin_start(6)
            .margin_end(6)
            .build();
        card.add_css_class("manis-topo-card");
        card.set_cursor_from_name(Some("pointer"));
        let is_builtin =
            node.name.eq_ignore_ascii_case("DIRECT") || node.name.eq_ignore_ascii_case("REJECT");
        card.set_tooltip_text(Some(if is_builtin {
            tr(zh, "点击切换出口", "Click to select exit")
        } else {
            tr(
                zh,
                "单击切换出口 · 双击测速节点",
                "Click to select exit · Double-click to benchmark node",
            )
        }));

        // Row 1: Region + name + role pill + member bar + active dot
        let row1 = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        row1.append(&make_region_badge(&node.region));

        let name_lbl = gtk4::Label::new(Some(display_policy_target_name(&node.name, zh)));
        name_lbl.add_css_class("manis-row-title");
        name_lbl.set_hexpand(true);
        name_lbl.set_halign(gtk4::Align::Start);
        name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        row1.append(&name_lbl);

        let role_pill = make_pill("", "manis-pill-ok");
        role_pill.set_visible(false);
        row1.append(&role_pill);

        let member_bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
        member_bar.set_visible(false);
        row1.append(&member_bar);

        let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        dot.add_css_class("manis-status-dot");
        dot.add_css_class(if node.active_anywhere {
            "manis-dot-ok"
        } else {
            "manis-dot-muted"
        });
        dot.set_valign(gtk4::Align::Center);
        row1.append(&dot);
        card.append(&row1);

        // Row 2: Protocol + Exit IP + Latency
        let row2 = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        let proto = gtk4::Label::new(Some(&node.protocol));
        proto.add_css_class("manis-caption");
        proto.add_css_class("manis-mono");
        row2.append(&proto);

        let ip_text = if node.name.eq_ignore_ascii_case("DIRECT") {
            tr(zh, "本地直连", "Direct").to_owned()
        } else if node.name.eq_ignore_ascii_case("REJECT") {
            tr(zh, "拒绝连接", "Reject").to_owned()
        } else {
            node.exit_ip
                .as_deref()
                .map_or_else(|| "IP —".to_owned(), |ip| format!("IP {ip}"))
        };
        let ip_lbl = gtk4::Label::new(Some(&ip_text));
        ip_lbl.add_css_class("manis-caption");
        ip_lbl.add_css_class("manis-mono");
        ip_lbl.set_hexpand(true);
        ip_lbl.set_halign(gtk4::Align::Start);
        ip_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        row2.append(&ip_lbl);

        row2.append(&make_latency_compact(
            node.latency_ms,
            node.latency_measured_at_unix_secs,
            zh,
        ));
        card.append(&row2);

        // Hover controller
        {
            let motion = gtk4::EventControllerMotion::new();
            let wb_enter = Rc::clone(self);
            let n_enter = node.name.clone();
            motion.connect_enter(move |_, _, _| {
                let changed = {
                    let mut st = wb_enter.state.borrow_mut();
                    let next = Some(NodesTopoFocus::Node(n_enter.clone()));
                    if st.hovered == next {
                        false
                    } else {
                        st.hovered = next;
                        true
                    }
                };
                if changed {
                    wb_enter.sync_visual_state();
                }
            });
            let wb_leave = Rc::clone(self);
            let n_leave = node.name.clone();
            motion.connect_leave(move |_| {
                let changed = {
                    let mut st = wb_leave.state.borrow_mut();
                    if st.hovered.as_ref() == Some(&NodesTopoFocus::Node(n_leave.clone())) {
                        st.hovered = None;
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    wb_leave.sync_visual_state();
                }
            });
            card.add_controller(motion);
        }

        // Click (switch pinned policy exit OR select global exit) + Double-click (benchmark)
        {
            let click = gtk4::GestureClick::new();
            let wb_c = Rc::clone(self);
            let nname = node.name.clone();
            let sid = node.member_source_id.clone().unwrap_or_default();
            let provider = node.runtime_provider_name.clone();
            click.connect_pressed(move |gesture, n_press, _, _| {
                gesture.set_state(gtk4::EventSequenceState::Claimed);
                if n_press >= 2 && !is_builtin {
                    wb_c.benchmark_single_node(provider.clone(), nname.clone());
                    return;
                }
                wb_c.on_node_card_clicked(&nname, &sid);
            });
            card.add_controller(click);
        }

        NodeCardHandle {
            name: node.name.clone(),
            card,
            role_pill,
            member_bar,
        }
    }

    fn on_policy_card_clicked(self: &Rc<Self>, policy_id: &str) {
        // 1. If a two-step edit is armed, clicking outside its confirm button cancels it.
        if self.state.borrow().pending_edit.is_some() {
            self.state.borrow_mut().pending_edit = None;
            self.sync_visual_state();
            return;
        }

        // 2. If another manual policy is pinned and this card is one of its members, switch exit!
        let switch_req = {
            let st = self.state.borrow();
            let pinned_pid = match st.pinned.as_ref() {
                Some(NodesTopoFocus::Policy(id)) => Some(id.as_str()),
                _ => None,
            };
            let focus = st.pinned.as_ref().or(st.hovered.as_ref());
            let view = compute_nodes_view_state(&st.model, focus, pinned_pid, None);
            view.pinned_switches.get(&format!("p:{policy_id}")).cloned()
        };
        if let Some((group, target)) = switch_req {
            let resp = self.runtime.borrow().dispatch(ServiceCommand::Control(
                ControlRequest::SelectPolicy(SelectPolicyParams {
                    group: group.clone(),
                    node: target.clone(),
                }),
            ));
            if !resp.ok
                && let Some(err) = resp.error
            {
                self.toast_overlay.add_toast(make_toast(&err.message));
            }
            (self.on_state_changed)();
            return;
        }

        // 3. Otherwise toggle pin on this policy card + auto-scroll peer columns.
        let newly_pinned = {
            let mut st = self.state.borrow_mut();
            if st.pinned.as_ref() == Some(&NodesTopoFocus::Policy(policy_id.to_owned())) {
                st.pinned = None;
                false
            } else {
                st.pinned = Some(NodesTopoFocus::Policy(policy_id.to_owned()));
                true
            }
        };
        self.sync_visual_state();
        if newly_pinned {
            self.auto_scroll_for_pinned_policy(policy_id);
        }
    }

    fn on_node_card_clicked(self: &Rc<Self>, node_name: &str, member_source_id: &str) {
        if self.state.borrow().pending_edit.is_some() {
            self.state.borrow_mut().pending_edit = None;
            self.sync_visual_state();
            return;
        }

        let switch_req = {
            let st = self.state.borrow();
            let pinned_pid = match st.pinned.as_ref() {
                Some(NodesTopoFocus::Policy(id)) => Some(id.as_str()),
                _ => None,
            };
            let focus = st.pinned.as_ref().or(st.hovered.as_ref());
            let view = compute_nodes_view_state(&st.model, focus, pinned_pid, None);
            view.pinned_switches.get(&format!("n:{node_name}")).cloned()
        };

        if let Some((group, target)) = switch_req {
            let resp = self.runtime.borrow().dispatch(ServiceCommand::Control(
                ControlRequest::SelectPolicy(SelectPolicyParams {
                    group,
                    node: target,
                }),
            ));
            if !resp.ok
                && let Some(err) = resp.error
            {
                self.toast_overlay.add_toast(make_toast(&err.message));
            }
            (self.on_state_changed)();
            return;
        }

        // Fallback: if not pinned to a manual policy, select as global exit (or toggle node pin).
        if !member_source_id.is_empty() && member_source_id != "builtin" {
            let resp = self
                .runtime
                .borrow()
                .dispatch(ServiceCommand::SelectGlobalNode {
                    source_id: member_source_id.to_owned(),
                    node_name: node_name.to_owned(),
                });
            if !resp.ok
                && let Some(err) = resp.error
            {
                self.toast_overlay.add_toast(make_toast(&err.message));
            }
            (self.on_state_changed)();
        } else {
            let mut st = self.state.borrow_mut();
            if st.pinned.as_ref() == Some(&NodesTopoFocus::Node(node_name.to_owned())) {
                st.pinned = None;
            } else {
                st.pinned = Some(NodesTopoFocus::Node(node_name.to_owned()));
            }
            drop(st);
            self.sync_visual_state();
        }
    }

    fn auto_scroll_for_pinned_policy(&self, policy_id: &str) {
        let st = self.state.borrow();
        let Some(focused_idx) = st.model.policies.iter().position(|p| p.id == policy_id) else {
            return;
        };
        let focused_layer = st.model.graph.layer_of[focused_idx];
        let focus = NodesTopoFocus::Policy(policy_id.to_owned());
        let view = compute_nodes_view_state(&st.model, Some(&focus), Some(policy_id), None);

        for (layer_idx, indices) in st.model.graph.layers.iter().enumerate() {
            if layer_idx == focused_layer {
                continue;
            }
            let Some(scroller) = st.policy_scrollers.get(layer_idx) else {
                continue;
            };
            let targets: Vec<gtk4::Widget> = indices
                .iter()
                .filter_map(|&idx| {
                    let id = &st.model.policies[idx].id;
                    view.policy_roles
                        .contains_key(id)
                        .then(|| st.policy_handles.get(id))
                        .flatten()
                        .map(|h| h.card.clone().upcast())
                })
                .collect();
            auto_scroll_scroller_to_widgets(scroller, &targets);
        }

        if let Some(ref nodes_scroller) = st.nodes_scroller {
            let targets: Vec<gtk4::Widget> = st
                .model
                .visible_nodes
                .iter()
                .filter(|n| view.node_roles.contains_key(&n.name))
                .filter_map(|n| st.node_handles.get(&n.name))
                .map(|h| h.card.clone().upcast())
                .collect();
            auto_scroll_scroller_to_widgets(nodes_scroller, &targets);
        }
    }

    fn benchmark_policy_group(&self, group_name: String, candidates: Vec<String>) {
        let zh = self.state.borrow().zh;
        let rx = self
            .runtime
            .borrow()
            .spawn_group_benchmark(group_name.clone(), candidates);
        let toast = self.toast_overlay.clone();
        let cb = Rc::clone(&self.on_state_changed);
        glib::timeout_add_local(Duration::from_millis(80), move || match rx.try_recv() {
            Ok(Ok(count)) => {
                toast.add_toast(make_toast(&if zh {
                    format!("{group_name} 测速完成（{count} 节点）")
                } else {
                    format!("{group_name}: tested {count} nodes")
                }));
                cb();
                glib::ControlFlow::Break
            }
            Ok(Err(err)) => {
                toast.add_toast(make_toast(&err));
                glib::ControlFlow::Break
            }
            Err(async_channel::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(async_channel::TryRecvError::Closed) => glib::ControlFlow::Break,
        });
    }

    fn benchmark_single_node(&self, provider: Option<String>, node_name: String) {
        let zh = self.state.borrow().zh;
        let rx = self
            .runtime
            .borrow()
            .spawn_source_benchmark(vec![(provider, node_name.clone())]);
        let toast = self.toast_overlay.clone();
        let cb = Rc::clone(&self.on_state_changed);
        glib::timeout_add_local(Duration::from_millis(80), move || match rx.try_recv() {
            Ok(Ok(_)) => {
                toast.add_toast(make_toast(&if zh {
                    format!("已更新 {node_name} 延迟")
                } else {
                    format!("Updated latency for {node_name}")
                }));
                cb();
                glib::ControlFlow::Break
            }
            Ok(Err(err)) => {
                toast.add_toast(make_toast(&err));
                glib::ControlFlow::Break
            }
            Err(async_channel::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(async_channel::TryRecvError::Closed) => glib::ControlFlow::Break,
        });
    }

    fn commit_member_edit(self: &Rc<Self>, edit: &MemberEditAction) {
        let zh = self.state.borrow().zh;
        self.state.borrow_mut().pending_edit = None;
        let resp = self
            .runtime
            .borrow()
            .dispatch(ServiceCommand::EditPolicyGroupMember {
                policy_id: edit.parent_policy_id.clone(),
                action: edit.op.wire_action().to_owned(),
                source_id: edit.source_id.clone(),
                node_name: edit.node_name.clone(),
            });
        if resp.ok {
            let msg = match edit.op {
                MemberEditOp::Add => {
                    if zh {
                        format!(
                            "已将「{}」添加到「{}」",
                            edit.target_label, edit.parent_policy_name
                        )
                    } else {
                        format!("Added {} to {}", edit.target_label, edit.parent_policy_name)
                    }
                }
                MemberEditOp::Remove => {
                    if zh {
                        format!(
                            "已从「{}」移除「{}」",
                            edit.parent_policy_name, edit.target_label
                        )
                    } else {
                        format!(
                            "Removed {} from {}",
                            edit.target_label, edit.parent_policy_name
                        )
                    }
                }
            };
            self.toast_overlay.add_toast(make_toast(&msg));
            (self.on_state_changed)();
        } else if let Some(err) = resp.error {
            self.toast_overlay.add_toast(make_toast(&err.message));
            self.sync_visual_state();
        }
    }

    #[allow(clippy::too_many_lines)]
    fn sync_visual_state(self: &Rc<Self>) {
        let (zh, model, focus, pinned_policy_id, pending_edit) = {
            let st = self.state.borrow();
            let focus = st.pinned.clone().or_else(|| st.hovered.clone());
            let pinned_pid = match st.pinned.as_ref() {
                Some(NodesTopoFocus::Policy(id)) => Some(id.clone()),
                _ => None,
            };
            (
                st.zh,
                st.model.clone(),
                focus,
                pinned_pid,
                st.pending_edit.clone(),
            )
        };
        let lang = if zh {
            Language::SimplifiedChinese
        } else {
            Language::English
        };

        let view = compute_nodes_view_state(
            &model,
            focus.as_ref(),
            pinned_policy_id.as_deref(),
            pending_edit.as_ref(),
        );

        // 1. Update Inspector Bar
        self.unpin_btn
            .set_visible(self.state.borrow().pinned.is_some());
        if view.has_focus {
            self.inspector_card
                .add_css_class("manis-topo-inspector-active");
        } else {
            self.inspector_card
                .remove_css_class("manis-topo-inspector-active");
        }
        self.update_inspector_summary(
            &model,
            focus.as_ref(),
            pinned_policy_id.as_deref(),
            pending_edit.as_ref(),
            lang,
            zh,
        );

        // 2. Update Policy Card styles, role pills, +/- controls, and port dots
        let mut dots = Vec::new();
        {
            let st = self.state.borrow();
            for handle in st.policy_handles.values() {
                clear_card_state_classes(&handle.card);
                let target_key = format!("p:{}", handle.id);
                let is_pinned = pinned_policy_id.as_deref() == Some(handle.id.as_str());
                let role = view.policy_roles.get(&handle.id).copied();
                let member_action = view.member_actions.get(&target_key);
                let is_armed = pending_edit
                    .as_ref()
                    .is_some_and(|p| p.target_key == target_key);
                let dimmed = view.has_focus && role.is_none() && !is_armed;

                let dot_tone = if is_armed {
                    if let Some(MemberEditOp::Add) = pending_edit.as_ref().map(|p| p.op) {
                        handle.card.add_css_class("manis-topo-card-armed-add");
                        TopoEdgeTone::PendingAdd
                    } else {
                        handle.card.add_css_class("manis-topo-card-armed-remove");
                        TopoEdgeTone::PendingRemove
                    }
                } else {
                    match role {
                        Some(
                            PolicyHighlightRole::ActiveChild
                            | PolicyHighlightRole::ActiveDescendant,
                        ) => {
                            handle.card.add_css_class("manis-topo-card-active");
                            TopoEdgeTone::ActiveExit
                        }
                        Some(PolicyHighlightRole::Parent) => {
                            handle.card.add_css_class("manis-topo-card-route");
                            TopoEdgeTone::ParentRoute
                        }
                        Some(
                            PolicyHighlightRole::Focused | PolicyHighlightRole::CandidateChild,
                        ) => {
                            handle.card.add_css_class("manis-topo-card-focused");
                            TopoEdgeTone::Candidate
                        }
                        None => TopoEdgeTone::Idle,
                    }
                };
                if dimmed {
                    handle.card.add_css_class("manis-topo-dimmed");
                }

                // Role pill
                let can_switch = view.pinned_switches.contains_key(&target_key);
                if is_pinned {
                    set_role_pill(
                        &handle.role_pill,
                        Some((lang.localized(copy::topology::PINNED), "manis-pill-accent")),
                    );
                } else {
                    let pill = match role {
                        Some(PolicyHighlightRole::ActiveChild) => Some((
                            lang.localized(copy::topology::BADGE_ACTIVE_EXIT),
                            "manis-pill-ok",
                        )),
                        Some(PolicyHighlightRole::CandidateChild) if can_switch => Some((
                            lang.localized(copy::topology::BADGE_SWITCH),
                            "manis-pill-accent",
                        )),
                        Some(PolicyHighlightRole::Parent) => Some((
                            lang.localized(copy::topology::BADGE_PARENT),
                            "manis-pill-route",
                        )),
                        _ => None,
                    };
                    set_role_pill(&handle.role_pill, pill);
                }

                self.populate_member_bar(
                    &handle.member_bar,
                    member_action,
                    pending_edit.as_ref(),
                    lang,
                );

                let highlighted = role.is_some() || is_armed;
                if handle.has_left_port {
                    dots.push(PortDotSpec {
                        key: target_key.clone(),
                        side: PortSide::Left,
                        tone: dot_tone,
                        filled: highlighted,
                        emphasized: highlighted,
                        dimmed,
                    });
                }
                if handle.has_right_port {
                    dots.push(PortDotSpec {
                        key: target_key,
                        side: PortSide::Right,
                        tone: dot_tone,
                        filled: highlighted,
                        emphasized: highlighted,
                        dimmed,
                    });
                }
            }

            // 3. Update Leaf Node Card styles, role pills, +/- controls, and left port dots
            for handle in st.node_handles.values() {
                clear_card_state_classes(&handle.card);
                let target_key = format!("n:{}", handle.name);
                let role = view.node_roles.get(&handle.name).copied();
                let member_action = view.member_actions.get(&target_key);
                let is_armed = pending_edit
                    .as_ref()
                    .is_some_and(|p| p.target_key == target_key);
                let dimmed = view.has_focus && role.is_none() && !is_armed;

                let dot_tone = if is_armed {
                    if let Some(MemberEditOp::Add) = pending_edit.as_ref().map(|p| p.op) {
                        handle.card.add_css_class("manis-topo-card-armed-add");
                        TopoEdgeTone::PendingAdd
                    } else {
                        handle.card.add_css_class("manis-topo-card-armed-remove");
                        TopoEdgeTone::PendingRemove
                    }
                } else {
                    match role {
                        Some(NodeHighlightRole::ActiveExit | NodeHighlightRole::ActiveNode) => {
                            handle.card.add_css_class("manis-topo-card-active");
                            TopoEdgeTone::ActiveExit
                        }
                        Some(
                            NodeHighlightRole::SwitchCandidate
                            | NodeHighlightRole::CandidateMember
                            | NodeHighlightRole::StandbyNode,
                        ) => {
                            handle.card.add_css_class("manis-topo-card-focused");
                            TopoEdgeTone::Candidate
                        }
                        None => TopoEdgeTone::Idle,
                    }
                };
                if dimmed {
                    handle.card.add_css_class("manis-topo-dimmed");
                }

                let pill = match role {
                    Some(NodeHighlightRole::ActiveExit) => Some((
                        lang.localized(copy::topology::BADGE_ACTIVE_EXIT),
                        "manis-pill-ok",
                    )),
                    Some(NodeHighlightRole::SwitchCandidate) => Some((
                        lang.localized(copy::topology::BADGE_SWITCH),
                        "manis-pill-accent",
                    )),
                    Some(NodeHighlightRole::CandidateMember) => Some((
                        lang.localized(copy::topology::BADGE_CANDIDATE),
                        "manis-pill-muted",
                    )),
                    Some(NodeHighlightRole::ActiveNode) => Some((
                        lang.localized(copy::topology::BADGE_ACTIVE_NODE),
                        "manis-pill-ok",
                    )),
                    Some(NodeHighlightRole::StandbyNode) => Some((
                        lang.localized(copy::topology::BADGE_STANDBY),
                        "manis-pill-muted",
                    )),
                    None => None,
                };
                set_role_pill(&handle.role_pill, pill);

                self.populate_member_bar(
                    &handle.member_bar,
                    member_action,
                    pending_edit.as_ref(),
                    lang,
                );

                let highlighted = role.is_some() || is_armed;
                dots.push(PortDotSpec {
                    key: target_key,
                    side: PortSide::Left,
                    tone: dot_tone,
                    filled: highlighted,
                    emphasized: highlighted,
                    dimmed,
                });
            }
        }

        // 4. Push edges + dots to Cairo overlay and repaint
        {
            let mut canvas = self.canvas_data.borrow_mut();
            canvas.edges = view.bg_edges.into_iter().chain(view.fg_edges).collect();
            canvas.dots = dots;
        }
        self.drawing_area.queue_draw();
    }

    fn populate_member_bar(
        self: &Rc<Self>,
        bar: &gtk4::Box,
        action: Option<&MemberEditAction>,
        pending_edit: Option<&MemberEditAction>,
        lang: Language,
    ) {
        clear_box(bar);
        let Some(action) = action else {
            bar.set_visible(false);
            return;
        };
        bar.set_visible(true);

        let is_armed = pending_edit.is_some_and(|p| {
            p.parent_policy_id == action.parent_policy_id && p.target_key == action.target_key
        });

        if is_armed {
            let (label, css_class) = match action.op {
                MemberEditOp::Add => (
                    format!("✓ {}", lang.localized(copy::topology::CONFIRM_ADD)),
                    "manis-topo-member-add",
                ),
                MemberEditOp::Remove => (
                    format!("✓ {}", lang.localized(copy::topology::CONFIRM_REMOVE)),
                    "manis-topo-member-remove",
                ),
            };
            let confirm_btn = gtk4::Button::with_label(&label);
            confirm_btn.add_css_class(css_class);
            {
                let wb_c = Rc::clone(self);
                let act = action.clone();
                confirm_btn.connect_clicked(move |_| {
                    wb_c.commit_member_edit(&act);
                });
            }
            bar.append(&confirm_btn);

            let cancel_btn = gtk4::Button::with_label("×");
            cancel_btn.add_css_class("manis-topo-member-cancel");
            {
                let wb_c = Rc::clone(self);
                cancel_btn.connect_clicked(move |_| {
                    wb_c.state.borrow_mut().pending_edit = None;
                    wb_c.sync_visual_state();
                });
            }
            bar.append(&cancel_btn);
        } else {
            let (glyph, css_class) = match action.op {
                MemberEditOp::Add => ("+", "manis-topo-member-add"),
                MemberEditOp::Remove => ("−", "manis-topo-member-remove"),
            };
            let trigger = gtk4::Button::with_label(glyph);
            trigger.add_css_class(css_class);
            {
                let wb_c = Rc::clone(self);
                let act = action.clone();
                trigger.connect_clicked(move |_| {
                    wb_c.state.borrow_mut().pending_edit = Some(act.clone());
                    wb_c.sync_visual_state();
                });
            }
            bar.append(&trigger);
        }
    }

    #[allow(clippy::too_many_lines)]
    fn update_inspector_summary(
        &self,
        model: &NodesTopologyModel,
        focus: Option<&NodesTopoFocus>,
        pinned_policy_id: Option<&str>,
        pending_edit: Option<&MemberEditAction>,
        lang: Language,
        zh: bool,
    ) {
        clear_box(&self.inspector_summary);
        match focus {
            None => {
                let hint = gtk4::Label::new(Some(tr(
                    zh,
                    "悬停查看策略链路 · 单击策略组锁定以切换出口或 + / − 调整成员 · 双击名称测速",
                    "Hover to trace · Click policy to pin & switch exit or + / − edit members · Double-click to benchmark",
                )));
                hint.add_css_class("manis-caption");
                hint.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                self.inspector_summary.append(&hint);
            }
            Some(NodesTopoFocus::Policy(pid)) => {
                let Some(policy) = model.policies.iter().find(|p| p.id == *pid) else {
                    return;
                };
                self.inspector_summary
                    .append(&make_pill(&policy.name, "manis-pill-accent"));
                let summary_str = format!(
                    "{} · {}",
                    strategy_label(&policy.strategy, zh),
                    copy::topology::policy_member_summary(
                        lang,
                        policy.sub_group_count,
                        policy.leaf_node_count
                    )
                );
                self.inspector_summary
                    .append(&make_pill(&summary_str, "manis-pill-muted"));

                let (hops, final_ms, final_measured_at) =
                    resolve_policy_exit_chain(&model.policies, &policy.id);
                if hops.is_empty() {
                    self.inspector_summary.append(&make_arrow_label());
                    self.inspector_summary.append(&make_pill(
                        lang.localized(copy::topology::NO_EXIT),
                        "manis-pill-muted",
                    ));
                } else {
                    for (hop_name, is_group) in hops {
                        self.inspector_summary.append(&make_arrow_label());
                        if is_group {
                            self.inspector_summary
                                .append(&make_pill(&hop_name, "manis-pill-accent"));
                        } else {
                            let disp = display_policy_target_name(&hop_name, zh);
                            let text = match final_ms {
                                Some(ms) => {
                                    let lat_age = format_inline_latency_with_age(
                                        ms,
                                        final_measured_at,
                                        current_unix_secs(),
                                        zh,
                                    );
                                    format!("{disp} · {lat_age}")
                                }
                                None => disp.to_owned(),
                            };
                            self.inspector_summary
                                .append(&make_pill(&text, "manis-pill-ok"));
                        }
                    }
                }

                if pinned_policy_id == Some(policy.id.as_str()) {
                    if let Some(pending) = pending_edit {
                        let (banner, cls) = match pending.op {
                            MemberEditOp::Add => (
                                copy::topology::confirm_add_member_banner(
                                    lang,
                                    &pending.target_label,
                                    &pending.parent_policy_name,
                                ),
                                "manis-pill-ok",
                            ),
                            MemberEditOp::Remove => (
                                copy::topology::confirm_remove_member_banner(
                                    lang,
                                    &pending.target_label,
                                    &pending.parent_policy_name,
                                ),
                                "manis-pill-err",
                            ),
                        };
                        self.inspector_summary.append(&make_pill(&banner, cls));
                    } else {
                        let hint = if policy.managed_id.is_some() {
                            lang.localized(copy::topology::PINNED_EDIT_MEMBERS_HINT)
                        } else if policy.allows_manual_selection {
                            lang.localized(copy::topology::PINNED_SWITCH_EXIT_HINT)
                        } else {
                            lang.localized(copy::topology::PINNED_AUTO_POLICY_HINT)
                        };
                        self.inspector_summary
                            .append(&make_pill(hint, "manis-pill-route"));
                    }
                }
            }
            Some(NodesTopoFocus::Node(node_name)) => {
                let belong_count = model
                    .policies
                    .iter()
                    .filter(|p| p.members.iter().any(|m| m == node_name))
                    .count();
                let active_count = model
                    .policies
                    .iter()
                    .filter(|p| p.current_exit.as_deref() == Some(node_name.as_str()))
                    .count();
                let region = model
                    .all_nodes
                    .iter()
                    .find(|n| n.name == *node_name)
                    .map_or("--", |n| n.region.as_str());
                self.inspector_summary.append(&make_region_badge(region));
                let title = gtk4::Label::new(Some(display_policy_target_name(node_name, zh)));
                title.add_css_class("manis-row-title");
                self.inspector_summary.append(&title);
                self.inspector_summary.append(&make_pill(
                    &copy::topology::in_policy_groups_count(lang, belong_count),
                    "manis-pill-muted",
                ));
                if active_count > 0 {
                    self.inspector_summary.append(&make_pill(
                        &copy::topology::active_in_groups_count(lang, active_count),
                        "manis-pill-ok",
                    ));
                }
            }
        }
    }
}

fn build_column_shell(
    tag_text: &str,
    tag_class: &str,
    use_hscroll: bool,
    drawing_area: &gtk4::DrawingArea,
) -> (gtk4::Box, gtk4::ScrolledWindow, gtk4::Box) {
    let (col, _hdr, scroller, list) =
        build_column_shell_ext(tag_text, tag_class, use_hscroll, drawing_area);
    (col, scroller, list)
}

fn build_column_shell_ext(
    tag_text: &str,
    tag_class: &str,
    use_hscroll: bool,
    drawing_area: &gtk4::DrawingArea,
) -> (gtk4::Box, gtk4::Box, gtk4::ScrolledWindow, gtk4::Box) {
    let col = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(6)
        .hexpand(true)
        .vexpand(true)
        .build();
    if use_hscroll {
        col.set_width_request(240);
    }

    let header = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    header.add_css_class("manis-topo-col-header");
    let tag = gtk4::Label::new(Some(tag_text));
    tag.add_css_class("manis-topo-col-tag");
    if tag_class != "manis-topo-col-tag" {
        tag.add_css_class(tag_class);
    }
    tag.set_halign(gtk4::Align::Start);
    header.append(&tag);
    col.append(&header);

    let list = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(6)
        .margin_top(4)
        .margin_bottom(8)
        .build();

    let scroller = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .hexpand(true)
        .vexpand(true)
        .child(&list)
        .build();
    wire_scroller_redraw(&scroller, drawing_area);
    col.append(&scroller);

    (col, header, scroller, list)
}

fn make_bay_spacer(width: i32) -> gtk4::Box {
    let bay = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    bay.set_width_request(width);
    bay.set_hexpand(false);
    bay
}

fn make_arrow_label() -> gtk4::Label {
    let lbl = gtk4::Label::new(Some("→"));
    lbl.add_css_class("manis-caption");
    lbl.add_css_class("manis-mono");
    lbl
}

fn clear_card_state_classes(card: &gtk4::Box) {
    for cls in CARD_STATE_CLASSES {
        card.remove_css_class(cls);
    }
}

fn set_role_pill(pill: &gtk4::Label, spec: Option<(&str, &str)>) {
    for cls in [
        "manis-pill-accent",
        "manis-pill-ok",
        "manis-pill-route",
        "manis-pill-muted",
        "manis-pill-err",
    ] {
        pill.remove_css_class(cls);
    }
    if let Some((text, cls)) = spec {
        pill.set_text(text);
        pill.add_css_class(cls);
        pill.set_visible(true);
    } else {
        pill.set_visible(false);
    }
}
