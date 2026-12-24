//! Interactive 3-column Flow Topology workbench (`流向拓扑`) for the Routing Rules workspace:
//! `01 · 分流规则` -> `02 · 策略组` -> `03 · 当前激活出口`, connected by live Cairo cubic Bézier
//! curves with bidirectional hover/pin tracing, collapsible `手动规则` focused-wire mode, inline
//! enable switches, drag-and-drop rule block priority reordering, and Pin-to-Retarget switching.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::time::Duration;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use manis_service::localization::{Language, copy};
use manis_service::service::{ServiceCommand, ServiceWorkspaceSnapshot};
use manis_service::topology::{
    DIRECT_TARGET, PolicyPinRole, REJECT_TARGET, RuleRetargetKind, RulesTopoFocus,
    RulesTopologyModel, TopoEdgeTone, TopoExitSlot, TopoPolicySlot, TopoRuleEntry, TopoRuleItem,
    TopoRuleItemKind, active_rules_in_mode, build_rules_topology, compute_rules_view_state,
};

use crate::model::{
    current_unix_secs, format_inline_latency_with_age, reorder_pipeline_ids, strategy_label, tr,
};
use crate::runtime::LinuxRuntime;
use crate::views::nodes::attach_policy_drag_and_drop;
use crate::views::nodes_dialogs::{
    display_policy_target_name, make_latency_compact, make_region_badge,
};
use crate::views::rules::build_policy_targets;
use crate::views::topology_canvas::{
    PortAnchor, PortDotSpec, PortSide, TopologyCanvasData, auto_scroll_scroller_to_widgets,
    build_topology_drawing_area, make_legend_entry, wire_scroller_redraw,
};
use crate::views::{clear_box, make_pill, make_toast};

const CARD_STATE_CLASSES: &[&str] = &[
    "manis-topo-card-focused",
    "manis-topo-card-active",
    "manis-topo-card-route",
    "manis-topo-card-builtin",
    "manis-topo-dimmed",
];

struct RuleCardHandle {
    id: String,
    is_manual_child: bool,
    enabled: bool,
    card: gtk4::Box,
    pinned_pill: gtk4::Label,
}

struct PolicySlotHandle {
    name: String,
    is_builtin: bool,
    strategy_label: String,
    card: gtk4::Box,
    role_pill: gtk4::Label,
}

struct ExitSlotHandle {
    name: String,
    is_builtin: bool,
    card: gtk4::Box,
}

struct RulesTopoState {
    zh: bool,
    model: RulesTopologyModel,
    manual_expanded: bool,
    hovered: Option<RulesTopoFocus>,
    pinned: Option<RulesTopoFocus>,
    last_build_key: Option<(u64, bool, bool)>,
    group_order: Vec<String>,
    rule_handles: HashMap<String, RuleCardHandle>,
    policy_handles: HashMap<String, PolicySlotHandle>,
    exit_handles: HashMap<String, ExitSlotHandle>,
    manual_group_box: Option<gtk4::Box>,
    col_scrollers: [Option<gtk4::ScrolledWindow>; 3],
}

/// Stateful, zero-flicker GTK4 3-column Rules Flow Topology workbench.
pub struct RulesTopologyWorkbench {
    root: gtk4::Box,
    inspector_card: gtk4::Box,
    inspector_summary: gtk4::Box,
    unpin_btn: gtk4::Button,
    legend_rule: gtk4::Label,
    legend_exit: gtk4::Label,
    columns_host: gtk4::Box,
    drawing_area: gtk4::DrawingArea,
    canvas_data: Rc<RefCell<TopologyCanvasData>>,
    state: Rc<RefCell<RulesTopoState>>,
    runtime: Rc<RefCell<LinuxRuntime>>,
    toast_overlay: adw::ToastOverlay,
    on_state_changed: Rc<dyn Fn()>,
}

impl RulesTopologyWorkbench {
    /// Creates a new reusable 3-column Rules Flow Topology workbench.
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

        let legend_rule_box = make_legend_entry("manis-topo-legend-route", "规则命中");
        let legend_rule = legend_rule_box
            .last_child()
            .and_then(|w| w.downcast::<gtk4::Label>().ok())
            .unwrap_or_else(|| gtk4::Label::new(Some("规则命中")));
        right_box.append(&legend_rule_box);

        let legend_exit_box = make_legend_entry("manis-topo-legend-ok", "激活出口");
        let legend_exit = legend_exit_box
            .last_child()
            .and_then(|w| w.downcast::<gtk4::Label>().ok())
            .unwrap_or_else(|| gtk4::Label::new(Some("激活出口")));
        right_box.append(&legend_exit_box);

        let unpin_btn = gtk4::Button::with_label("解除锁定");
        unpin_btn.add_css_class("manis-secondary-btn");
        unpin_btn.set_visible(false);
        right_box.append(&unpin_btn);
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

        let state = Rc::new(RefCell::new(RulesTopoState {
            zh: true,
            model: RulesTopologyModel::default(),
            manual_expanded: false,
            hovered: None,
            pinned: None,
            last_build_key: None,
            group_order: Vec::new(),
            rule_handles: HashMap::new(),
            policy_handles: HashMap::new(),
            exit_handles: HashMap::new(),
            manual_group_box: None,
            col_scrollers: [None, None, None],
        }));

        let wb = Rc::new(Self {
            root,
            inspector_card,
            inspector_summary,
            unpin_btn,
            legend_rule,
            legend_exit,
            columns_host,
            drawing_area,
            canvas_data,
            state,
            runtime,
            toast_overlay,
            on_state_changed,
        });

        {
            let wb_c = Rc::clone(&wb);
            wb.unpin_btn.connect_clicked(move |_| {
                wb_c.clear_pin_and_refresh();
            });
        }

        // Click blank canvas space clears pin
        {
            let click = gtk4::GestureClick::new();
            click.set_propagation_phase(gtk4::PropagationPhase::Bubble);
            let wb_c = Rc::clone(&wb);
            click.connect_released(move |_, _, _, _| {
                if wb_c.state.borrow().pinned.is_some() {
                    wb_c.clear_pin_and_refresh();
                }
            });
            canvas_card.add_controller(click);
        }

        wb
    }

    /// Returns the root GTK widget to mount into the Rules `gtk4::Stack`.
    #[must_use]
    pub fn widget(&self) -> gtk4::Box {
        self.root.clone()
    }

    /// Synchronizes the 3-column flow topology with `snap`.
    pub fn render(self: &Rc<Self>, snap: &ServiceWorkspaceSnapshot, zh: bool) {
        self.legend_rule.set_text(tr(zh, "规则命中", "Rule match"));
        self.legend_exit.set_text(tr(zh, "激活出口", "Active exit"));
        self.unpin_btn.set_label(tr(zh, "解除锁定", "Unpin"));

        let has_regular_manual = snap.rules.manual_rules.iter().any(|r| !r.is_final);
        let (manual_expanded, pinned_rule_id) = {
            let mut st = self.state.borrow_mut();
            st.zh = zh;
            if !has_regular_manual {
                st.manual_expanded = false;
            }
            let pinned_rid = match st.pinned.as_ref() {
                Some(RulesTopoFocus::Rule(id)) => Some(id.clone()),
                _ => None,
            };
            (st.manual_expanded, pinned_rid)
        };

        let has_pinned_rule = pinned_rule_id.is_some();
        let build_key = (snap.revision, manual_expanded, has_pinned_rule);
        let needs_rebuild = self.state.borrow().last_build_key != Some(build_key);

        if needs_rebuild {
            let model = build_rules_topology(snap, manual_expanded, pinned_rule_id.as_deref());
            {
                let mut st = self.state.borrow_mut();
                st.last_build_key = Some(build_key);
                st.group_order.clone_from(&snap.rules.group_order);
                // Validate pin still exists in active model
                let active_rules = active_rules_in_mode(&model.entries, manual_expanded);
                match st.pinned.as_ref() {
                    Some(RulesTopoFocus::Rule(id)) if !active_rules.iter().any(|r| r.id == *id) => {
                        st.pinned = None;
                    }
                    Some(RulesTopoFocus::Policy(name))
                        if !model.policy_slots.iter().any(|p| p.name == *name) =>
                    {
                        st.pinned = None;
                    }
                    Some(RulesTopoFocus::Exit(name))
                        if !model.exit_slots.iter().any(|e| e.name == *name) =>
                    {
                        st.pinned = None;
                    }
                    _ => {}
                }
                st.model = model;
            }
            self.rebuild_columns(snap);
        }

        self.sync_visual_state();
        let area = self.drawing_area.clone();
        glib::idle_add_local_once(move || {
            area.queue_draw();
        });
    }

    fn clear_pin_and_refresh(self: &Rc<Self>) {
        let had_pinned_rule = matches!(
            self.state.borrow().pinned.as_ref(),
            Some(RulesTopoFocus::Rule(_))
        );
        self.state.borrow_mut().pinned = None;
        if had_pinned_rule {
            let snap = self.runtime.borrow().snapshot();
            let zh = self.state.borrow().zh;
            self.render(&snap, zh);
        } else {
            self.sync_visual_state();
        }
    }

    #[allow(clippy::too_many_lines)]
    fn rebuild_columns(self: &Rc<Self>, snap: &ServiceWorkspaceSnapshot) {
        clear_box(&self.columns_host);
        self.canvas_data.borrow_mut().ports.clear();
        {
            let mut st = self.state.borrow_mut();
            st.rule_handles.clear();
            st.policy_handles.clear();
            st.exit_handles.clear();
            st.manual_group_box = None;
            st.col_scrollers = [None, None, None];
        }

        let (model, manual_expanded, zh) = {
            let st = self.state.borrow();
            (st.model.clone(), st.manual_expanded, st.zh)
        };
        let lang = if zh {
            Language::SimplifiedChinese
        } else {
            Language::English
        };

        if model.entries.is_empty() {
            let empty = gtk4::Label::new(Some(tr(
                zh,
                "尚无分流规则，点击上方按钮添加规则或规则组。",
                "No routing rules yet. Add rules or rule groups from the toolbar above.",
            )));
            empty.add_css_class("manis-muted");
            empty.set_hexpand(true);
            empty.set_vexpand(true);
            self.columns_host.append(&empty);
            return;
        }

        // Column 1: Routing Rules
        let (col1, scroller1, list1) = build_column(
            &copy::topology::routing_rules_column(lang, model.entries.len()),
            "manis-topo-col-tag-route",
            &self.drawing_area,
        );
        let fallback_targets = build_policy_targets(snap);
        for entry in &model.entries {
            match entry {
                TopoRuleEntry::ManualGroup {
                    order,
                    enabled_count,
                    children,
                } => {
                    let group_box = self.build_manual_group_card(
                        order,
                        *enabled_count,
                        children,
                        manual_expanded,
                        &scroller1,
                        lang,
                        zh,
                    );
                    self.state.borrow_mut().manual_group_box = Some(group_box.clone());
                    list1.append(&group_box);
                }
                TopoRuleEntry::Single(item) => {
                    let handle = self.build_single_rule_card(item, &fallback_targets, lang);
                    self.canvas_data.borrow_mut().ports.insert(
                        format!("r:{}", item.id),
                        PortAnchor {
                            card: handle.card.clone().upcast(),
                            viewport: scroller1.clone().upcast(),
                        },
                    );
                    list1.append(&handle.card);
                    self.state
                        .borrow_mut()
                        .rule_handles
                        .insert(item.id.clone(), handle);
                }
            }
        }

        // Column 2: Policy Groups
        let (col2, scroller2, list2) = build_column(
            &copy::topology::policy_groups_column(lang, 2, model.policy_slots.len()),
            "manis-topo-col-tag",
            &self.drawing_area,
        );
        for slot in &model.policy_slots {
            let handle = self.build_policy_slot_card(slot, snap, lang, zh);
            self.canvas_data.borrow_mut().ports.insert(
                format!("rp:{}", slot.name),
                PortAnchor {
                    card: handle.card.clone().upcast(),
                    viewport: scroller2.clone().upcast(),
                },
            );
            list2.append(&handle.card);
            self.state
                .borrow_mut()
                .policy_handles
                .insert(slot.name.clone(), handle);
        }

        // Column 3: Active Exits
        let (col3, scroller3, list3) = build_column(
            &copy::topology::active_exits_column(lang, model.exit_slots.len()),
            "manis-topo-col-tag-ok",
            &self.drawing_area,
        );
        for exit in &model.exit_slots {
            let handle = self.build_exit_slot_card(exit, snap, lang, zh);
            self.canvas_data.borrow_mut().ports.insert(
                format!("re:{}", exit.name),
                PortAnchor {
                    card: handle.card.clone().upcast(),
                    viewport: scroller3.clone().upcast(),
                },
            );
            list3.append(&handle.card);
            self.state
                .borrow_mut()
                .exit_handles
                .insert(exit.name.clone(), handle);
        }

        self.state.borrow_mut().col_scrollers = [Some(scroller1), Some(scroller2), Some(scroller3)];

        self.columns_host.append(&col1);
        self.columns_host.append(&make_bay(44));
        self.columns_host.append(&col2);
        self.columns_host.append(&make_bay(44));
        self.columns_host.append(&col3);
    }

    #[allow(clippy::too_many_arguments)]
    fn build_manual_group_card(
        self: &Rc<Self>,
        order: &str,
        enabled_count: usize,
        children: &[TopoRuleItem],
        expanded: bool,
        scroller: &gtk4::ScrolledWindow,
        lang: Language,
        zh: bool,
    ) -> gtk4::Box {
        let container = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(4)
            .margin_start(6)
            .margin_end(6)
            .build();
        container.add_css_class("manis-topo-manual-box");

        let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        header.set_cursor_from_name(Some("pointer"));
        let order_pill = make_pill(order, "manis-pill-accent");
        order_pill.add_css_class("manis-mono");
        header.append(&order_pill);

        let title = gtk4::Label::new(Some(tr(zh, "手动规则", "Manual rules")));
        title.add_css_class("manis-row-title");
        title.set_hexpand(true);
        title.set_halign(gtk4::Align::Start);
        header.append(&title);

        let toggle_text = if expanded {
            tr(zh, "收起 ▾", "Collapse ▾")
        } else {
            tr(zh, "展开 ▸", "Expand ▸")
        };
        let toggle_pill = make_pill(
            toggle_text,
            if expanded {
                "manis-pill-accent"
            } else {
                "manis-pill-muted"
            },
        );
        header.append(&toggle_pill);

        {
            let click = gtk4::GestureClick::new();
            let wb_c = Rc::clone(self);
            click.connect_pressed(move |gesture, _, _, _| {
                gesture.set_state(gtk4::EventSequenceState::Claimed);
                let next_expanded = {
                    let mut st = wb_c.state.borrow_mut();
                    st.manual_expanded = !st.manual_expanded;
                    st.hovered = None;
                    if let Some(RulesTopoFocus::Rule(id)) = st.pinned.as_ref()
                        && id.starts_with("manual:") != st.manual_expanded
                    {
                        st.pinned = None;
                    }
                    st.manual_expanded
                };
                let _ = next_expanded;
                let snap = wb_c.runtime.borrow().snapshot();
                let zh_cur = wb_c.state.borrow().zh;
                wb_c.render(&snap, zh_cur);
            });
            header.add_controller(click);
        }
        container.append(&header);

        let sub_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        sub_row.append(&make_pill(
            lang.localized(copy::topology::PER_RULE_TARGETS),
            "manis-pill-accent",
        ));
        let subtitle_text = if expanded {
            copy::topology::manual_group_expanded_subtitle(lang, children.len())
        } else {
            copy::topology::manual_group_collapsed_subtitle(lang, children.len(), enabled_count)
        };
        let sub_lbl = gtk4::Label::new(Some(&subtitle_text));
        sub_lbl.add_css_class("manis-caption");
        sub_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        sub_row.append(&sub_lbl);
        container.append(&sub_row);

        // Drag-and-drop reorder support on the manual block container
        self.attach_block_dnd(&container, "manual");

        if expanded {
            let children_box = gtk4::Box::new(gtk4::Orientation::Vertical, 5);
            children_box.add_css_class("manis-topo-manual-children");
            for child in children {
                let handle = self.build_manual_child_card(child, lang, zh);
                self.canvas_data.borrow_mut().ports.insert(
                    format!("r:{}", child.id),
                    PortAnchor {
                        card: handle.card.clone().upcast(),
                        viewport: scroller.clone().upcast(),
                    },
                );
                children_box.append(&handle.card);
                self.state
                    .borrow_mut()
                    .rule_handles
                    .insert(child.id.clone(), handle);
            }
            container.append(&children_box);
        }

        container
    }

    fn build_manual_child_card(
        self: &Rc<Self>,
        item: &TopoRuleItem,
        lang: Language,
        zh: bool,
    ) -> RuleCardHandle {
        let card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(2)
            .build();
        card.add_css_class("manis-topo-card");
        card.set_cursor_from_name(Some("pointer"));
        if !item.enabled {
            card.add_css_class("manis-topo-disabled");
        }

        let row1 = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        let ord = make_pill(&item.order, "manis-pill-muted");
        ord.add_css_class("manis-mono");
        row1.append(&ord);

        let title = gtk4::Label::new(Some(&item.title));
        title.add_css_class("manis-mono");
        title.add_css_class("manis-caption");
        title.set_hexpand(true);
        title.set_halign(gtk4::Align::Start);
        title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        row1.append(&title);

        let pinned_pill = make_pill(lang.localized(copy::topology::PINNED), "manis-pill-route");
        pinned_pill.set_visible(false);
        row1.append(&pinned_pill);

        if let Some(rule_index) = item.manual_index {
            let sw = gtk4::Switch::builder()
                .active(item.enabled)
                .valign(gtk4::Align::Center)
                .build();
            let rt = Rc::clone(&self.runtime);
            let cb = Rc::clone(&self.on_state_changed);
            sw.connect_state_set(move |_, active| {
                let _ = rt.borrow().dispatch(ServiceCommand::ToggleManualRule {
                    index: rule_index,
                    enabled: active,
                });
                cb();
                glib::Propagation::Proceed
            });
            row1.append(&sw);
        }
        card.append(&row1);

        let target_lbl = gtk4::Label::new(Some(&format!(
            "→ {}",
            display_policy_target_name(&item.target_policy, zh)
        )));
        target_lbl.add_css_class("manis-caption");
        target_lbl.set_halign(gtk4::Align::Start);
        card.append(&target_lbl);

        self.attach_rule_hover_and_click(&card, &item.id, true);

        RuleCardHandle {
            id: item.id.clone(),
            is_manual_child: true,
            enabled: item.enabled,
            card,
            pinned_pill,
        }
    }

    #[allow(clippy::too_many_lines)]
    fn build_single_rule_card(
        self: &Rc<Self>,
        item: &TopoRuleItem,
        fallback_targets: &[String],
        lang: Language,
    ) -> RuleCardHandle {
        let card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(3)
            .margin_start(6)
            .margin_end(6)
            .build();
        card.add_css_class("manis-topo-card");
        card.set_cursor_from_name(Some("pointer"));
        if !item.enabled {
            card.add_css_class("manis-topo-disabled");
        }

        let row1 = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        let ord = make_pill(&item.order, "manis-pill-muted");
        ord.add_css_class("manis-mono");
        row1.append(&ord);

        let title_str = if item.kind == TopoRuleItemKind::FinalFallback {
            lang.localized(copy::topology::FINAL_FALLBACK_TITLE)
                .to_owned()
        } else {
            item.title.clone()
        };
        let title = gtk4::Label::new(Some(&title_str));
        title.add_css_class("manis-row-title");
        title.set_hexpand(true);
        title.set_halign(gtk4::Align::Start);
        title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        row1.append(&title);

        let pinned_pill = make_pill(lang.localized(copy::topology::PINNED), "manis-pill-route");
        pinned_pill.set_visible(false);
        row1.append(&pinned_pill);

        if let Some(ref block_id) = item.block_id {
            let sw = gtk4::Switch::builder()
                .active(item.enabled)
                .valign(gtk4::Align::Center)
                .build();
            let rt = Rc::clone(&self.runtime);
            let cb = Rc::clone(&self.on_state_changed);
            let bid = block_id.clone();
            sw.connect_state_set(move |_, active| {
                let _ = rt.borrow().dispatch(ServiceCommand::ToggleRuleBlock {
                    block_id: bid.clone(),
                    enabled: active,
                });
                cb();
                glib::Propagation::Proceed
            });
            row1.append(&sw);
            self.attach_block_dnd(&card, block_id);
        } else if item.kind == TopoRuleItemKind::FinalFallback && !fallback_targets.is_empty() {
            let str_refs: Vec<&str> = fallback_targets.iter().map(String::as_str).collect();
            let dropdown = gtk4::DropDown::from_strings(&str_refs);
            if let Some(pos) = fallback_targets
                .iter()
                .position(|t| t == &item.target_policy)
                && let Ok(idx) = u32::try_from(pos)
            {
                dropdown.set_selected(idx);
            }
            let rt = Rc::clone(&self.runtime);
            let cb = Rc::clone(&self.on_state_changed);
            let targets_c = fallback_targets.to_vec();
            let cur_target = item.target_policy.clone();
            dropdown.connect_selected_notify(move |dd| {
                let idx = dd.selected() as usize;
                if let Some(next) = targets_c.get(idx)
                    && next != &cur_target
                {
                    let _ = rt.borrow().dispatch(ServiceCommand::SetFallbackPolicy {
                        target: next.clone(),
                    });
                    cb();
                }
            });
            row1.append(&dropdown);
        }
        card.append(&row1);

        let row2 = gtk4::Box::new(gtk4::Orientation::Horizontal, 5);
        let subtitle_str = match item.kind {
            TopoRuleItemKind::RemoteSource => {
                copy::topology::remote_rule_source_subtitle(lang, item.rule_count)
            }
            TopoRuleItemKind::LocalGroup => {
                copy::topology::local_rule_group_subtitle(lang, item.rule_count)
            }
            TopoRuleItemKind::FinalFallback => lang
                .localized(copy::topology::FINAL_FALLBACK_SUBTITLE)
                .to_owned(),
            TopoRuleItemKind::ManualChild => format!("→ {}", item.target_policy),
        };
        let sub = gtk4::Label::new(Some(&subtitle_str));
        sub.add_css_class("manis-caption");
        sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        row2.append(&sub);

        for sample in &item.samples {
            let chip = gtk4::Label::new(Some(sample));
            chip.add_css_class("manis-topo-sample-chip");
            chip.add_css_class("manis-mono");
            chip.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            chip.set_max_width_chars(18);
            row2.append(&chip);
        }
        card.append(&row2);

        self.attach_rule_hover_and_click(&card, &item.id, false);

        RuleCardHandle {
            id: item.id.clone(),
            is_manual_child: false,
            enabled: item.enabled,
            card,
            pinned_pill,
        }
    }

    fn attach_rule_hover_and_click(
        self: &Rc<Self>,
        card: &gtk4::Box,
        rule_id: &str,
        is_manual_child: bool,
    ) {
        let motion = gtk4::EventControllerMotion::new();
        let wb_e = Rc::clone(self);
        let rid_e = rule_id.to_owned();
        motion.connect_enter(move |_, _, _| {
            let changed = {
                let mut st = wb_e.state.borrow_mut();
                if st.manual_expanded == is_manual_child {
                    let next = Some(RulesTopoFocus::Rule(rid_e.clone()));
                    if st.hovered == next {
                        false
                    } else {
                        st.hovered = next;
                        true
                    }
                } else {
                    false
                }
            };
            if changed {
                wb_e.sync_visual_state();
            }
        });
        let wb_l = Rc::clone(self);
        let rid_l = rule_id.to_owned();
        motion.connect_leave(move |_| {
            let changed = {
                let mut st = wb_l.state.borrow_mut();
                if st.hovered.as_ref() == Some(&RulesTopoFocus::Rule(rid_l.clone())) {
                    st.hovered = None;
                    true
                } else {
                    false
                }
            };
            if changed {
                wb_l.sync_visual_state();
            }
        });
        card.add_controller(motion);

        let click = gtk4::GestureClick::new();
        let wb_c = Rc::clone(self);
        let rid_c = rule_id.to_owned();
        let card_ref = card.clone();
        click.connect_released(move |gesture, _, x, y| {
            if x < 0.0
                || y < 0.0
                || x > f64::from(card_ref.width())
                || y > f64::from(card_ref.height())
            {
                return;
            }
            gesture.set_state(gtk4::EventSequenceState::Claimed);
            let (needs_render, newly_pinned_focus) = {
                let mut st = wb_c.state.borrow_mut();
                if !is_manual_child && st.manual_expanded {
                    st.manual_expanded = false;
                    let f = RulesTopoFocus::Rule(rid_c.clone());
                    st.pinned = Some(f.clone());
                    (true, Some(f))
                } else if st.pinned.as_ref() == Some(&RulesTopoFocus::Rule(rid_c.clone())) {
                    st.pinned = None;
                    (true, None)
                } else {
                    let f = RulesTopoFocus::Rule(rid_c.clone());
                    st.pinned = Some(f.clone());
                    (true, Some(f))
                }
            };
            if needs_render {
                let snap = wb_c.runtime.borrow().snapshot();
                let zh_cur = wb_c.state.borrow().zh;
                wb_c.render(&snap, zh_cur);
            } else {
                wb_c.sync_visual_state();
            }
            if let Some(ref f) = newly_pinned_focus {
                wb_c.auto_scroll_for_focus(f);
            }
        });
        card.add_controller(click);
    }

    fn attach_block_dnd(self: &Rc<Self>, widget: &gtk4::Box, block_id: &str) {
        let drag = gtk4::DragSource::new();
        drag.set_actions(gdk::DragAction::MOVE);
        let bid_drag = block_id.to_owned();
        drag.connect_prepare(move |_, _, _| {
            Some(gdk::ContentProvider::for_value(&bid_drag.to_value()))
        });
        {
            let w_c = widget.clone();
            drag.connect_drag_begin(move |src, _| {
                let paintable = gtk4::WidgetPaintable::new(Some(&w_c));
                src.set_icon(Some(&paintable), 24, 18);
                w_c.add_css_class("manis-dragging");
            });
        }
        {
            let w_c = widget.clone();
            drag.connect_drag_end(move |_, _, _| {
                w_c.remove_css_class("manis-dragging");
            });
        }
        widget.add_controller(drag);

        let drop = gtk4::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
        drop.set_preload(true);
        {
            let w_c = widget.clone();
            let target_id = block_id.to_owned();
            drop.connect_motion(move |target, _x, y| {
                let is_non_rule = target
                    .value()
                    .and_then(|v| v.get::<String>().ok())
                    .is_some_and(|s| s.starts_with("policy:") || s == target_id);
                if is_non_rule {
                    w_c.remove_css_class("manis-drop-above");
                    w_c.remove_css_class("manis-drop-below");
                    return gdk::DragAction::empty();
                }
                if y > f64::from(w_c.height().max(1)) * 0.5 {
                    w_c.remove_css_class("manis-drop-above");
                    w_c.add_css_class("manis-drop-below");
                } else {
                    w_c.remove_css_class("manis-drop-below");
                    w_c.add_css_class("manis-drop-above");
                }
                gdk::DragAction::MOVE
            });
        }
        {
            let w_c = widget.clone();
            drop.connect_leave(move |_| {
                w_c.remove_css_class("manis-drop-above");
                w_c.remove_css_class("manis-drop-below");
            });
        }
        let wb_d = Rc::clone(self);
        let target_id = block_id.to_owned();
        let target_widget = widget.clone();
        drop.connect_drop(move |_, value, _, y| {
            target_widget.remove_css_class("manis-drop-above");
            target_widget.remove_css_class("manis-drop-below");
            let Ok(source_id) = value.get::<String>() else {
                return false;
            };
            if source_id.starts_with("policy:") {
                return false;
            }
            let current_order = wb_d.state.borrow().group_order.clone();
            let place_after = y > f64::from(target_widget.height()) * 0.5;
            let Some(next_order) =
                reorder_pipeline_ids(&current_order, &source_id, &target_id, place_after)
            else {
                return false;
            };
            let resp = wb_d
                .runtime
                .borrow()
                .dispatch(ServiceCommand::ReorderRulePipeline { order: next_order });
            if !resp.ok
                && let Some(err) = resp.error
            {
                wb_d.toast_overlay.add_toast(make_toast(&err.message));
            }
            (wb_d.on_state_changed)();
            true
        });
        widget.add_controller(drop);
    }

    #[allow(clippy::too_many_lines)]
    fn build_policy_slot_card(
        self: &Rc<Self>,
        slot: &TopoPolicySlot,
        snap: &ServiceWorkspaceSnapshot,
        lang: Language,
        zh: bool,
    ) -> PolicySlotHandle {
        let is_builtin = slot.is_direct || slot.is_reject;
        let managed_id = (!is_builtin)
            .then(|| {
                snap.managed_policies
                    .iter()
                    .find(|m| m.name == slot.name)
                    .map(|m| m.id.as_str())
            })
            .flatten();
        let card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(3)
            .margin_start(6)
            .margin_end(6)
            .build();
        card.add_css_class("manis-topo-card");
        card.set_cursor_from_name(Some("pointer"));
        if !is_builtin {
            card.set_tooltip_text(Some(if managed_id.is_some() {
                tr(
                    zh,
                    "单击锁定或切换规则目标 · 双击测速 · 按住上下拖动调整位置",
                    "Click to pin or retarget · Double-click to benchmark · Drag to reorder",
                )
            } else {
                tr(
                    zh,
                    "单击锁定或切换规则目标 · 双击测速策略组",
                    "Click to pin or retarget pinned rule · Double-click to benchmark",
                )
            }));
        }

        let strat_label = if is_builtin {
            lang.localized(copy::topology::BUILTIN_STRATEGY).to_owned()
        } else if slot.strategy == "global" {
            lang.localized(copy::topology::GLOBAL_STRATEGY).to_owned()
        } else {
            strategy_label(&slot.strategy, zh).to_owned()
        };

        let row1 = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        if managed_id.is_some() {
            let grip = gtk4::Image::from_icon_name("list-drag-handle-symbolic");
            grip.add_css_class("manis-drag-handle");
            grip.set_cursor_from_name(Some("grab"));
            row1.append(&grip);
        }
        let name_lbl = gtk4::Label::new(Some(display_policy_target_name(&slot.name, zh)));
        name_lbl.add_css_class("manis-row-title");
        name_lbl.set_hexpand(true);
        name_lbl.set_halign(gtk4::Align::Start);
        name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        row1.append(&name_lbl);

        let role_pill = make_pill(&strat_label, "manis-pill-muted");
        row1.append(&role_pill);
        card.append(&row1);

        let row2 = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        let exit_desc = if slot.is_direct {
            lang.localized(copy::topology::DIRECT_EXIT_DESCRIPTION)
                .to_owned()
        } else if slot.is_reject {
            lang.localized(copy::topology::REJECT_EXIT_DESCRIPTION)
                .to_owned()
        } else {
            copy::topology::active_exit_label(lang, display_policy_target_name(&slot.exit_name, zh))
        };
        let exit_lbl = gtk4::Label::new(Some(&exit_desc));
        exit_lbl.add_css_class("manis-caption");
        exit_lbl.set_hexpand(true);
        exit_lbl.set_halign(gtk4::Align::Start);
        exit_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        row2.append(&exit_lbl);

        if slot.is_direct {
            let zero = gtk4::Label::new(Some("0 ms"));
            zero.add_css_class("manis-caption");
            zero.add_css_class("manis-mono");
            row2.append(&zero);
        } else if !slot.is_reject {
            row2.append(&make_latency_compact(
                slot.latency_ms,
                slot.latency_measured_at_unix_secs,
                zh,
            ));
        }
        card.append(&row2);

        // Hover controller
        {
            let motion = gtk4::EventControllerMotion::new();
            let wb_e = Rc::clone(self);
            let pname_e = slot.name.clone();
            motion.connect_enter(move |_, _, _| {
                let changed = {
                    let mut st = wb_e.state.borrow_mut();
                    let next = Some(RulesTopoFocus::Policy(pname_e.clone()));
                    if st.hovered == next {
                        false
                    } else {
                        st.hovered = next;
                        true
                    }
                };
                if changed {
                    wb_e.sync_visual_state();
                }
            });
            let wb_l = Rc::clone(self);
            let pname_l = slot.name.clone();
            motion.connect_leave(move |_| {
                let changed = {
                    let mut st = wb_l.state.borrow_mut();
                    if st.hovered.as_ref() == Some(&RulesTopoFocus::Policy(pname_l.clone())) {
                        st.hovered = None;
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    wb_l.sync_visual_state();
                }
            });
            card.add_controller(motion);
        }

        // Click (retarget pinned rule OR pin policy) + Double-click (benchmark)
        {
            let click = gtk4::GestureClick::new();
            let wb_c = Rc::clone(self);
            let pname = slot.name.clone();
            let candidates: Vec<String> = snap
                .policies
                .groups
                .iter()
                .find(|g| g.name == slot.name)
                .map(|g| g.candidates.iter().map(|c| c.name.clone()).collect())
                .unwrap_or_default();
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
                if n_press >= 2 && !is_builtin {
                    wb_c.benchmark_group(pname.clone(), candidates.clone());
                    return;
                }
                wb_c.on_policy_slot_clicked(&pname);
            });
            card.add_controller(click);
        }

        if let Some(mid) = managed_id {
            attach_policy_drag_and_drop(
                &card,
                mid,
                &self.runtime,
                &self.toast_overlay,
                &self.on_state_changed,
            );
        }

        PolicySlotHandle {
            name: slot.name.clone(),
            is_builtin,
            strategy_label: strat_label,
            card,
            role_pill,
        }
    }

    #[allow(clippy::too_many_lines)]
    fn build_exit_slot_card(
        self: &Rc<Self>,
        exit: &TopoExitSlot,
        snap: &ServiceWorkspaceSnapshot,
        lang: Language,
        zh: bool,
    ) -> ExitSlotHandle {
        let is_builtin = exit.is_direct || exit.is_reject;
        let card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(3)
            .margin_start(6)
            .margin_end(6)
            .build();
        card.add_css_class("manis-topo-card");
        card.set_cursor_from_name(Some("pointer"));
        if !is_builtin {
            card.set_tooltip_text(Some(tr(
                zh,
                "单击反查上游策略与规则 · 双击测速节点",
                "Click to trace upstream policies & rules · Double-click to benchmark",
            )));
        }

        let row1 = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        row1.append(&make_region_badge(&exit.region));
        let title_str = if exit.is_direct {
            lang.localized(copy::topology::DIRECT_EXIT_TITLE).to_owned()
        } else if exit.is_reject {
            lang.localized(copy::topology::REJECT_EXIT_TITLE).to_owned()
        } else {
            display_policy_target_name(&exit.name, zh).to_owned()
        };
        let title = gtk4::Label::new(Some(&title_str));
        title.add_css_class("manis-row-title");
        title.set_hexpand(true);
        title.set_halign(gtk4::Align::Start);
        title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        row1.append(&title);

        if is_builtin {
            row1.append(&make_pill(&exit.protocol, "manis-pill-muted"));
        } else {
            row1.append(&make_latency_compact(
                exit.latency_ms,
                exit.latency_measured_at_unix_secs,
                zh,
            ));
        }
        card.append(&row1);

        let row2 = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        let proto = gtk4::Label::new(Some(&exit.protocol));
        proto.add_css_class("manis-caption");
        proto.add_css_class("manis-mono");
        row2.append(&proto);

        let serves = gtk4::Label::new(Some(&copy::topology::serves_groups_count(
            lang,
            exit.serving_count,
        )));
        serves.add_css_class("manis-caption");
        serves.set_hexpand(true);
        serves.set_halign(gtk4::Align::End);
        row2.append(&serves);
        card.append(&row2);

        if !is_builtin {
            let ip_text = exit
                .exit_ip
                .as_deref()
                .map_or_else(|| "IP —".to_owned(), |ip| format!("IP {ip}"));
            let ip_lbl = gtk4::Label::new(Some(&ip_text));
            ip_lbl.add_css_class("manis-caption");
            ip_lbl.add_css_class("manis-mono");
            ip_lbl.set_halign(gtk4::Align::Start);
            ip_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            card.append(&ip_lbl);
        }

        // Hover
        {
            let motion = gtk4::EventControllerMotion::new();
            let wb_e = Rc::clone(self);
            let ename_e = exit.name.clone();
            motion.connect_enter(move |_, _, _| {
                let changed = {
                    let mut st = wb_e.state.borrow_mut();
                    let next = Some(RulesTopoFocus::Exit(ename_e.clone()));
                    if st.hovered == next {
                        false
                    } else {
                        st.hovered = next;
                        true
                    }
                };
                if changed {
                    wb_e.sync_visual_state();
                }
            });
            let wb_l = Rc::clone(self);
            let ename_l = exit.name.clone();
            motion.connect_leave(move |_| {
                let changed = {
                    let mut st = wb_l.state.borrow_mut();
                    if st.hovered.as_ref() == Some(&RulesTopoFocus::Exit(ename_l.clone())) {
                        st.hovered = None;
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    wb_l.sync_visual_state();
                }
            });
            card.add_controller(motion);
        }

        // Click (pin exit) + Double-click (benchmark)
        {
            let click = gtk4::GestureClick::new();
            let wb_c = Rc::clone(self);
            let ename = exit.name.clone();
            let provider = snap
                .node_sources
                .iter()
                .flat_map(|s| s.nodes.iter())
                .find(|n| n.name == exit.name)
                .and_then(|n| n.runtime_provider_name.clone());
            click.connect_pressed(move |gesture, n_press, _, _| {
                gesture.set_state(gtk4::EventSequenceState::Claimed);
                if n_press >= 2 && !is_builtin {
                    wb_c.benchmark_node(provider.clone(), ename.clone());
                    return;
                }
                let newly_pinned = {
                    let mut st = wb_c.state.borrow_mut();
                    if st.pinned.as_ref() == Some(&RulesTopoFocus::Exit(ename.clone())) {
                        st.pinned = None;
                        None
                    } else {
                        let f = RulesTopoFocus::Exit(ename.clone());
                        st.pinned = Some(f.clone());
                        Some(f)
                    }
                };
                wb_c.sync_visual_state();
                if let Some(ref f) = newly_pinned {
                    wb_c.auto_scroll_for_focus(f);
                }
            });
            card.add_controller(click);
        }

        ExitSlotHandle {
            name: exit.name.clone(),
            is_builtin,
            card,
        }
    }

    fn on_policy_slot_clicked(self: &Rc<Self>, policy_name: &str) {
        // Check if a rule is pinned and this policy is a valid SwitchCandidate.
        let retarget = {
            let st = self.state.borrow();
            let pinned_rid = match st.pinned.as_ref() {
                Some(RulesTopoFocus::Rule(id)) => Some(id.as_str()),
                _ => None,
            };
            let focus = st.pinned.as_ref().or(st.hovered.as_ref());
            let view =
                compute_rules_view_state(&st.model, st.manual_expanded, focus, pinned_rid, None);
            match view.policy_pin_roles.get(policy_name) {
                Some(PolicyPinRole::SwitchCandidate { retarget, .. }) => Some(retarget.clone()),
                _ => None,
            }
        };

        if let Some(retarget_kind) = retarget {
            let resp = match retarget_kind {
                RuleRetargetKind::ManualRule(index) => {
                    self.runtime
                        .borrow()
                        .dispatch(ServiceCommand::RetargetManualRule {
                            index,
                            target_policy: policy_name.to_owned(),
                        })
                }
                RuleRetargetKind::RuleBlock(block_id) => {
                    self.runtime
                        .borrow()
                        .dispatch(ServiceCommand::RetargetRuleBlock {
                            block_id,
                            target_policy: policy_name.to_owned(),
                        })
                }
                RuleRetargetKind::FinalFallback => {
                    self.runtime
                        .borrow()
                        .dispatch(ServiceCommand::SetFallbackPolicy {
                            target: policy_name.to_owned(),
                        })
                }
            };
            let zh = self.state.borrow().zh;
            if resp.ok {
                self.toast_overlay.add_toast(make_toast(&if zh {
                    format!("已切换目标策略为 {policy_name}")
                } else {
                    format!("Retargeted rule to {policy_name}")
                }));
                (self.on_state_changed)();
            } else if let Some(err) = resp.error {
                self.toast_overlay.add_toast(make_toast(&err.message));
            }
            return;
        }

        // Otherwise toggle pin on this policy slot.
        let newly_pinned = {
            let mut st = self.state.borrow_mut();
            if st.pinned.as_ref() == Some(&RulesTopoFocus::Policy(policy_name.to_owned())) {
                st.pinned = None;
                None
            } else {
                let f = RulesTopoFocus::Policy(policy_name.to_owned());
                st.pinned = Some(f.clone());
                Some(f)
            }
        };
        self.sync_visual_state();
        if let Some(ref f) = newly_pinned {
            self.auto_scroll_for_focus(f);
        }
    }

    fn auto_scroll_for_focus(&self, focus: &RulesTopoFocus) {
        let st = self.state.borrow();
        let pinned_rid = match focus {
            RulesTopoFocus::Rule(id) => Some(id.as_str()),
            _ => None,
        };
        let view =
            compute_rules_view_state(&st.model, st.manual_expanded, Some(focus), pinned_rid, None);

        if !matches!(focus, RulesTopoFocus::Rule(_))
            && let Some(ref scroller) = st.col_scrollers[0]
        {
            let targets: Vec<gtk4::Widget> = view
                .hl_rules
                .iter()
                .filter_map(|id| st.rule_handles.get(id))
                .map(|h| h.card.clone().upcast())
                .collect();
            auto_scroll_scroller_to_widgets(scroller, &targets);
        }
        if !matches!(focus, RulesTopoFocus::Policy(_))
            && let Some(ref scroller) = st.col_scrollers[1]
        {
            let targets: Vec<gtk4::Widget> = view
                .hl_policies
                .iter()
                .filter_map(|name| st.policy_handles.get(name))
                .map(|h| h.card.clone().upcast())
                .collect();
            auto_scroll_scroller_to_widgets(scroller, &targets);
        }
        if !matches!(focus, RulesTopoFocus::Exit(_))
            && let Some(ref scroller) = st.col_scrollers[2]
        {
            let targets: Vec<gtk4::Widget> = view
                .hl_exits
                .iter()
                .filter_map(|name| st.exit_handles.get(name))
                .map(|h| h.card.clone().upcast())
                .collect();
            auto_scroll_scroller_to_widgets(scroller, &targets);
        }
    }

    fn benchmark_group(&self, group_name: String, candidates: Vec<String>) {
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

    fn benchmark_node(&self, provider: Option<String>, node_name: String) {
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

    #[allow(clippy::too_many_lines)]
    fn sync_visual_state(&self) {
        let (zh, model, manual_expanded, focus, pinned_rule_id, hovered_policy) = {
            let st = self.state.borrow();
            let focus = st.pinned.clone().or_else(|| st.hovered.clone());
            let pinned_rid = match st.pinned.as_ref() {
                Some(RulesTopoFocus::Rule(id)) => Some(id.clone()),
                _ => None,
            };
            let hovered_pol = match st.hovered.as_ref() {
                Some(RulesTopoFocus::Policy(name)) => Some(name.clone()),
                _ => None,
            };
            (
                st.zh,
                st.model.clone(),
                st.manual_expanded,
                focus,
                pinned_rid,
                hovered_pol,
            )
        };
        let lang = if zh {
            Language::SimplifiedChinese
        } else {
            Language::English
        };

        let view = compute_rules_view_state(
            &model,
            manual_expanded,
            focus.as_ref(),
            pinned_rule_id.as_deref(),
            hovered_policy.as_deref(),
        );

        // 1. Inspector bar
        self.unpin_btn
            .set_visible(self.state.borrow().pinned.is_some());
        if view.has_focus {
            self.inspector_card
                .add_css_class("manis-topo-inspector-route");
        } else {
            self.inspector_card
                .remove_css_class("manis-topo-inspector-route");
        }
        self.update_inspector_summary(
            &model,
            manual_expanded,
            focus.as_ref(),
            pinned_rule_id.as_deref(),
            lang,
            zh,
        );

        // 2. Column 1..3 card visual styles & port dots
        let mut dots = Vec::new();
        {
            let st = self.state.borrow();
            if let Some(ref manual_box) = st.manual_group_box {
                if !manual_expanded && view.has_focus {
                    manual_box.add_css_class("manis-topo-dimmed");
                } else {
                    manual_box.remove_css_class("manis-topo-dimmed");
                }
            }

            for handle in st.rule_handles.values() {
                clear_classes(&handle.card);
                let suppressed = manual_expanded && !handle.is_manual_child;
                let is_pinned = pinned_rule_id.as_deref() == Some(handle.id.as_str());
                let highlighted = !suppressed && view.hl_rules.contains(&handle.id);
                let dimmed = suppressed || (view.has_focus && !highlighted);

                if highlighted {
                    handle.card.add_css_class("manis-topo-card-route");
                }
                if dimmed {
                    handle.card.add_css_class("manis-topo-dimmed");
                }
                if !handle.enabled && !dimmed {
                    handle.card.add_css_class("manis-topo-disabled");
                } else {
                    handle.card.remove_css_class("manis-topo-disabled");
                }
                handle.pinned_pill.set_visible(is_pinned && !suppressed);

                if !suppressed {
                    dots.push(PortDotSpec {
                        key: format!("r:{}", handle.id),
                        side: PortSide::Right,
                        tone: if highlighted {
                            TopoEdgeTone::RouteMatch
                        } else {
                            TopoEdgeTone::Idle
                        },
                        filled: highlighted,
                        emphasized: highlighted,
                        dimmed,
                    });
                }
            }

            for handle in st.policy_handles.values() {
                clear_classes(&handle.card);
                let highlighted = view.hl_policies.contains(&handle.name);
                let pin_role = view
                    .policy_pin_roles
                    .get(&handle.name)
                    .cloned()
                    .unwrap_or(PolicyPinRole::None);
                let is_hovered_switch = matches!(
                    pin_role,
                    PolicyPinRole::SwitchCandidate { hovered: true, .. }
                );
                let is_current_target = matches!(pin_role, PolicyPinRole::CurrentTarget);
                let dimmed = view.has_focus && !highlighted && !is_hovered_switch;

                if is_hovered_switch {
                    handle.card.add_css_class("manis-topo-card-route");
                } else if highlighted {
                    if handle.is_builtin {
                        handle.card.add_css_class("manis-topo-card-builtin");
                    } else {
                        handle.card.add_css_class("manis-topo-card-focused");
                    }
                }
                if dimmed {
                    handle.card.add_css_class("manis-topo-dimmed");
                }

                // Role pill
                if is_current_target {
                    set_pill_style(
                        &handle.role_pill,
                        lang.localized(copy::topology::BADGE_CURRENT_TARGET),
                        "manis-pill-ok",
                    );
                } else if is_hovered_switch {
                    set_pill_style(
                        &handle.role_pill,
                        lang.localized(copy::topology::BADGE_SWITCH),
                        "manis-pill-route",
                    );
                } else {
                    set_pill_style(
                        &handle.role_pill,
                        &handle.strategy_label,
                        "manis-pill-muted",
                    );
                }

                let active_port = highlighted || is_hovered_switch;
                let left_tone = if active_port {
                    TopoEdgeTone::RouteMatch
                } else {
                    TopoEdgeTone::Idle
                };
                let right_tone = if active_port {
                    if handle.is_builtin {
                        TopoEdgeTone::NeutralBuiltin
                    } else {
                        TopoEdgeTone::ActiveExit
                    }
                } else {
                    TopoEdgeTone::Idle
                };
                let key = format!("rp:{}", handle.name);
                dots.push(PortDotSpec {
                    key: key.clone(),
                    side: PortSide::Left,
                    tone: left_tone,
                    filled: active_port,
                    emphasized: active_port,
                    dimmed,
                });
                dots.push(PortDotSpec {
                    key,
                    side: PortSide::Right,
                    tone: right_tone,
                    filled: active_port,
                    emphasized: active_port,
                    dimmed,
                });
            }

            for handle in st.exit_handles.values() {
                clear_classes(&handle.card);
                let highlighted = view.hl_exits.contains(&handle.name)
                    || view.preview_exit_name.as_deref() == Some(handle.name.as_str());
                let dimmed = view.has_focus && !highlighted;

                if highlighted {
                    if handle.is_builtin {
                        handle.card.add_css_class("manis-topo-card-builtin");
                    } else {
                        handle.card.add_css_class("manis-topo-card-active");
                    }
                }
                if dimmed {
                    handle.card.add_css_class("manis-topo-dimmed");
                }

                dots.push(PortDotSpec {
                    key: format!("re:{}", handle.name),
                    side: PortSide::Left,
                    tone: if highlighted {
                        if handle.is_builtin {
                            TopoEdgeTone::NeutralBuiltin
                        } else {
                            TopoEdgeTone::ActiveExit
                        }
                    } else {
                        TopoEdgeTone::Idle
                    },
                    filled: highlighted,
                    emphasized: highlighted,
                    dimmed,
                });
            }
        }

        // 3. Push edges & dots to Cairo overlay
        {
            let mut canvas = self.canvas_data.borrow_mut();
            canvas.edges = view.edges;
            canvas.dots = dots;
        }
        self.drawing_area.queue_draw();
    }

    #[allow(clippy::too_many_lines)]
    fn update_inspector_summary(
        &self,
        model: &RulesTopologyModel,
        manual_expanded: bool,
        focus: Option<&RulesTopoFocus>,
        pinned_rule_id: Option<&str>,
        lang: Language,
        zh: bool,
    ) {
        clear_box(&self.inspector_summary);
        let active_rules = active_rules_in_mode(&model.entries, manual_expanded);

        match focus {
            None => {
                if manual_expanded {
                    self.inspector_summary.append(&make_pill(
                        lang.localized(copy::topology::MANUAL_RULES_EXPANDED_HINT),
                        "manis-pill-accent",
                    ));
                } else {
                    let hint = gtk4::Label::new(Some(tr(
                        zh,
                        "悬停查看三段路由真值链 · 单击规则锁定后点击中列策略组可直接切换目标 · 拖拽调整规则优先级",
                        "Hover to trace rule → policy → exit · Pin a rule then click any policy to retarget · Drag blocks to reorder",
                    )));
                    hint.add_css_class("manis-caption");
                    hint.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                    self.inspector_summary.append(&hint);
                }
            }
            Some(RulesTopoFocus::Rule(rule_id)) => {
                let Some(item) = active_rules.iter().copied().find(|r| r.id == *rule_id) else {
                    return;
                };
                let slot = model
                    .policy_slots
                    .iter()
                    .find(|p| p.name == item.target_policy);
                let exit_name = slot.map_or(DIRECT_TARGET, |p| p.exit_name.as_str());
                let exit_cls = if exit_name.eq_ignore_ascii_case(DIRECT_TARGET)
                    || exit_name.eq_ignore_ascii_case(REJECT_TARGET)
                {
                    "manis-pill-muted"
                } else {
                    "manis-pill-ok"
                };
                let exit_disp = display_policy_target_name(exit_name, zh);
                let exit_label = match slot.and_then(|s| s.latency_ms) {
                    Some(ms) => {
                        let lat_age = format_inline_latency_with_age(
                            ms,
                            slot.and_then(|s| s.latency_measured_at_unix_secs),
                            current_unix_secs(),
                            zh,
                        );
                        format!("{exit_disp} · {lat_age}")
                    }
                    None => exit_disp.to_owned(),
                };
                let rule_title = if item.kind == TopoRuleItemKind::FinalFallback {
                    lang.localized(copy::topology::FINAL_FALLBACK_TITLE)
                } else {
                    item.title.as_str()
                };
                self.inspector_summary
                    .append(&make_pill(rule_title, "manis-pill-route"));
                self.inspector_summary.append(&make_arrow());
                self.inspector_summary.append(&make_pill(
                    display_policy_target_name(&item.target_policy, zh),
                    "manis-pill-accent",
                ));
                self.inspector_summary.append(&make_arrow());
                self.inspector_summary
                    .append(&make_pill(&exit_label, exit_cls));

                if !item.enabled {
                    self.inspector_summary
                        .append(&make_pill(tr(zh, "已停用", "Disabled"), "manis-pill-muted"));
                }
                if pinned_rule_id == Some(item.id.as_str()) {
                    self.inspector_summary.append(&make_pill(
                        lang.localized(copy::topology::PINNED_RULE_RETARGET_HINT),
                        "manis-pill-route",
                    ));
                }
            }
            Some(RulesTopoFocus::Policy(policy_name)) => {
                let upstream_count = active_rules
                    .iter()
                    .filter(|r| r.enabled && r.target_policy == *policy_name)
                    .count();
                let slot = model.policy_slots.iter().find(|p| p.name == *policy_name);
                let exit_name = slot.map_or(DIRECT_TARGET, |p| p.exit_name.as_str());
                let exit_cls = if exit_name.eq_ignore_ascii_case(DIRECT_TARGET)
                    || exit_name.eq_ignore_ascii_case(REJECT_TARGET)
                {
                    "manis-pill-muted"
                } else {
                    "manis-pill-ok"
                };
                self.inspector_summary.append(&make_pill(
                    &copy::topology::upstream_rules_count(lang, upstream_count),
                    "manis-pill-route",
                ));
                self.inspector_summary.append(&make_arrow());
                self.inspector_summary.append(&make_pill(
                    display_policy_target_name(policy_name, zh),
                    "manis-pill-accent",
                ));
                self.inspector_summary.append(&make_arrow());
                self.inspector_summary.append(&make_pill(
                    display_policy_target_name(exit_name, zh),
                    exit_cls,
                ));
            }
            Some(RulesTopoFocus::Exit(exit_name)) => {
                let using_policies: BTreeSet<&str> = model
                    .policy_slots
                    .iter()
                    .filter(|p| p.exit_name == *exit_name)
                    .map(|p| p.name.as_str())
                    .collect();
                let rule_count = active_rules
                    .iter()
                    .filter(|r| r.enabled && using_policies.contains(r.target_policy.as_str()))
                    .count();
                let exit_cls = if exit_name.eq_ignore_ascii_case(DIRECT_TARGET)
                    || exit_name.eq_ignore_ascii_case(REJECT_TARGET)
                {
                    "manis-pill-muted"
                } else {
                    "manis-pill-ok"
                };
                self.inspector_summary.append(&make_pill(
                    display_policy_target_name(exit_name, zh),
                    exit_cls,
                ));
                self.inspector_summary.append(&make_arrow());
                self.inspector_summary.append(&make_pill(
                    &copy::topology::exit_policy_groups_count(lang, using_policies.len()),
                    "manis-pill-muted",
                ));
                self.inspector_summary.append(&make_arrow());
                self.inspector_summary.append(&make_pill(
                    &copy::topology::exit_active_rules_count(lang, rule_count),
                    "manis-pill-route",
                ));
            }
        }
    }
}

fn build_column(
    tag_text: &str,
    tag_class: &str,
    drawing_area: &gtk4::DrawingArea,
) -> (gtk4::Box, gtk4::ScrolledWindow, gtk4::Box) {
    let col = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(6)
        .hexpand(true)
        .vexpand(true)
        .build();

    let header = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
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

    (col, scroller, list)
}

fn make_bay(width: i32) -> gtk4::Box {
    let b = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    b.set_width_request(width);
    b.set_hexpand(false);
    b
}

fn make_arrow() -> gtk4::Label {
    let lbl = gtk4::Label::new(Some("→"));
    lbl.add_css_class("manis-caption");
    lbl.add_css_class("manis-mono");
    lbl
}

fn clear_classes(card: &gtk4::Box) {
    for cls in CARD_STATE_CLASSES {
        card.remove_css_class(cls);
    }
}

fn set_pill_style(pill: &gtk4::Label, text: &str, style_class: &str) {
    for cls in [
        "manis-pill-accent",
        "manis-pill-ok",
        "manis-pill-route",
        "manis-pill-muted",
        "manis-pill-err",
    ] {
        pill.remove_css_class(cls);
    }
    pill.set_text(text);
    pill.add_css_class(style_class);
}
