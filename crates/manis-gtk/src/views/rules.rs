//! Workspace 2 — Routing Rules: Pure drag-and-drop Priority Pipeline with in-place expandable
//! rule group cards (`手动规则`, Local Rule Groups, Remote Rule Sources), Flow Lens (`流向拓扑`),
//! and terminal `FINAL` fallback selector.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use manis_service::service::{ServiceCommand, ServiceWorkspaceSnapshot};

use crate::model::{is_chinese_language, reorder_pipeline_ids, tr};
use crate::runtime::LinuxRuntime;
use crate::views::rules_dialogs::{
    open_local_rule_group_dialog, open_manual_rule_dialog, open_remote_source_dialog,
};
use crate::views::rules_topology::RulesTopologyWorkbench;
use crate::views::{RefreshSlot, clear_box, make_pill, make_segmented_box};

/// Builds the Routing Rules workspace and returns its root widget plus state-refresh closure.
pub fn build_rules_view(
    runtime: Rc<RefCell<LinuxRuntime>>,
    toast_overlay: adw::ToastOverlay,
    on_state_changed: Rc<dyn Fn()>,
) -> (gtk4::Widget, Rc<dyn Fn()>) {
    let outer = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(0)
        .vexpand(true)
        .hexpand(true)
        .build();

    let header_slot = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(6)
        .margin_top(12)
        .margin_bottom(6)
        .margin_start(20)
        .margin_end(20)
        .build();
    let header_clamp = adw::Clamp::builder()
        .maximum_size(1120)
        .child(&header_slot)
        .build();
    outer.append(&header_clamp);

    let pipeline_slot = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(10)
        .margin_top(6)
        .margin_bottom(24)
        .margin_start(20)
        .margin_end(20)
        .build();
    let pipeline_clamp = adw::Clamp::builder()
        .maximum_size(1120)
        .child(&pipeline_slot)
        .build();
    let pipeline_scroller = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .child(&pipeline_clamp)
        .vexpand(true)
        .hexpand(true)
        .build();

    let topo_workbench = RulesTopologyWorkbench::new(
        Rc::clone(&runtime),
        toast_overlay.clone(),
        Rc::clone(&on_state_changed),
    );

    let view_stack = gtk4::Stack::builder()
        .transition_type(gtk4::StackTransitionType::None)
        .vhomogeneous(false)
        .hhomogeneous(false)
        .vexpand(true)
        .hexpand(true)
        .build();
    view_stack.add_named(&pipeline_scroller, Some("pipeline"));
    view_stack.add_named(&topo_workbench.widget(), Some("topology"));
    view_stack.set_visible_child_name("pipeline");
    outer.append(&view_stack);

    let flow_lens = Rc::new(RefCell::new(false));
    let expanded_blocks: Rc<RefCell<HashSet<String>>> = Rc::new(RefCell::new(HashSet::new()));
    let last_rendered: Rc<RefCell<Option<(u64, bool)>>> = Rc::new(RefCell::new(None));

    let refresh_slot: RefreshSlot = Rc::new(RefCell::new(None));
    let refresh_slot_inner = Rc::clone(&refresh_slot);

    let refresh: Rc<dyn Fn()> = Rc::new(move || {
        let snap = runtime.borrow().snapshot();
        let is_flow = *flow_lens.borrow();
        let key = (snap.revision, is_flow);
        if *last_rendered.borrow() == Some(key) {
            return;
        }
        *last_rendered.borrow_mut() = Some(key);
        let zh = is_chinese_language(&snap.language);

        clear_box(&header_slot);
        populate_rules_header(
            &header_slot,
            &snap,
            zh,
            is_flow,
            &flow_lens,
            &refresh_slot_inner,
            &runtime,
            &toast_overlay,
            &on_state_changed,
        );

        view_stack.set_visible_child_name(if is_flow { "topology" } else { "pipeline" });
        if is_flow {
            topo_workbench.render(&snap, zh);
        } else {
            clear_box(&pipeline_slot);
            render_pipeline(
                &pipeline_slot,
                &snap,
                zh,
                &expanded_blocks,
                &runtime,
                &toast_overlay,
                &on_state_changed,
            );
        }
    });

    *refresh_slot.borrow_mut() = Some(Rc::clone(&refresh));
    (outer.upcast(), refresh)
}

#[allow(clippy::too_many_arguments)]
fn populate_rules_header(
    header_slot: &gtk4::Box,
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    is_flow: bool,
    flow_lens: &Rc<RefCell<bool>>,
    refresh_slot: &RefreshSlot,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let mode_bar = make_segmented_box();
    let pipe_btn = gtk4::ToggleButton::with_label(tr(zh, "优先级管线", "Pipeline"));
    pipe_btn.set_active(!is_flow);
    let flow_btn = gtk4::ToggleButton::with_label(tr(zh, "流向拓扑", "Flow Lens"));
    flow_btn.set_group(Some(&pipe_btn));
    flow_btn.set_active(is_flow);
    {
        let flow_c = Rc::clone(flow_lens);
        let slot_c = Rc::clone(refresh_slot);
        pipe_btn.connect_toggled(move |b| {
            if b.is_active() && *flow_c.borrow() {
                *flow_c.borrow_mut() = false;
                if let Some(cb) = slot_c.borrow().as_ref() {
                    cb();
                }
            }
        });
    }
    {
        let flow_c = Rc::clone(flow_lens);
        let slot_c = Rc::clone(refresh_slot);
        flow_btn.connect_toggled(move |b| {
            if b.is_active() && !*flow_c.borrow() {
                *flow_c.borrow_mut() = true;
                if let Some(cb) = slot_c.borrow().as_ref() {
                    cb();
                }
            }
        });
    }
    mode_bar.append(&pipe_btn);
    mode_bar.append(&flow_btn);
    header_slot.append(&mode_bar);

    let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    header_slot.append(&spacer);

    let sync_btn = gtk4::Button::with_label(tr(zh, "同步远程规则", "Sync Remote"));
    sync_btn.add_css_class("manis-secondary-btn");
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        sync_btn.connect_clicked(move |_| {
            let resp = rt
                .borrow()
                .dispatch(ServiceCommand::RefreshRemoteRuleSources);
            if resp.ok {
                toast.add_toast(crate::views::make_toast(tr(
                    zh,
                    "远程规则源已同步",
                    "Remote rule sources synced",
                )));
                cb();
            } else if let Some(err) = resp.error {
                toast.add_toast(crate::views::make_toast(&err.message));
            }
        });
    }
    header_slot.append(&sync_btn);

    let policies = build_policy_targets(snap);
    let add_local_btn = gtk4::Button::with_label(tr(zh, "+ 本地规则组", "+ Local Group"));
    add_local_btn.add_css_class("manis-secondary-btn");
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        let pols = policies.clone();
        add_local_btn.connect_clicked(move |btn| {
            open_local_rule_group_dialog(btn, zh, &pols, None, &rt, &toast, &cb);
        });
    }
    header_slot.append(&add_local_btn);

    let add_remote_btn = gtk4::Button::with_label(tr(zh, "+ 远程规则源", "+ Remote Source"));
    add_remote_btn.add_css_class("manis-secondary-btn");
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        let pols = policies.clone();
        add_remote_btn.connect_clicked(move |btn| {
            open_remote_source_dialog(btn, zh, &pols, &rt, &toast, &cb);
        });
    }
    header_slot.append(&add_remote_btn);

    let add_btn = gtk4::Button::with_label(tr(zh, "+ 添加规则", "+ Add Rule"));
    add_btn.add_css_class("manis-primary-btn");
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        add_btn.connect_clicked(move |btn| {
            open_manual_rule_dialog(btn, zh, &policies, &rt, &toast, &cb);
        });
    }
    header_slot.append(&add_btn);
}

/// Returns selectable routing targets (`Policy Groups` + `DIRECT` + `REJECT`).
pub(crate) fn build_policy_targets(snap: &ServiceWorkspaceSnapshot) -> Vec<String> {
    let mut targets: Vec<String> = snap
        .policies
        .groups
        .iter()
        .map(|g| g.name.clone())
        .collect();
    for builtin in ["DIRECT", "REJECT"] {
        if !targets.iter().any(|t| t == builtin) {
            targets.push(builtin.to_owned());
        }
    }
    targets
}

#[allow(clippy::too_many_arguments)]
fn render_pipeline(
    container: &gtk4::Box,
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    expanded_blocks: &Rc<RefCell<HashSet<String>>>,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let header_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let section_title = gtk4::Label::new(Some(tr(zh, "规则组优先级", "Rule Group Priority")));
    section_title.set_halign(gtk4::Align::Start);
    section_title.set_hexpand(true);
    section_title.add_css_class("manis-section-title");
    header_row.append(&section_title);

    let hint = gtk4::Label::new(Some(tr(
        zh,
        "按住左侧把手上下拖拽排序 · 点击规则组展开明细",
        "Drag left grip to reorder · Click a group to expand rules",
    )));
    hint.add_css_class("manis-caption");
    header_row.append(&hint);
    container.append(&header_row);

    let pipeline_list = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    for (idx, block_id) in snap.rules.group_order.iter().enumerate() {
        if let Some(card) = build_draggable_rule_group_card(
            idx,
            block_id,
            snap,
            zh,
            expanded_blocks,
            runtime,
            toast_overlay,
            on_state_changed,
        ) {
            pipeline_list.append(&card);
        }
    }
    container.append(&pipeline_list);

    append_fallback_group(
        container,
        snap,
        zh,
        runtime,
        toast_overlay,
        on_state_changed,
    );
}

struct PipelineBlockDescriptor {
    title: String,
    subtitle: String,
    target: Option<String>,
    enabled: bool,
    toggleable: bool,
    removable_kind: Option<&'static str>,
}

fn describe_pipeline_block(
    block_id: &str,
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
) -> Option<PipelineBlockDescriptor> {
    if block_id == "manual" {
        let non_final: Vec<_> = snap
            .rules
            .manual_rules
            .iter()
            .filter(|r| !r.is_final)
            .collect();
        let mut unique_targets: Vec<&str> = Vec::new();
        for rule in non_final.iter().filter(|r| r.enabled) {
            if !unique_targets.contains(&rule.target_policy.as_str()) {
                unique_targets.push(rule.target_policy.as_str());
            }
        }
        let shared_target = (unique_targets.len() == 1).then(|| unique_targets[0].to_owned());
        return Some(PipelineBlockDescriptor {
            title: tr(zh, "手动规则", "Manual rules").to_owned(),
            subtitle: format!("{} {}", non_final.len(), tr(zh, "条规则", "rules")),
            target: shared_target,
            enabled: true,
            toggleable: false,
            removable_kind: None,
        });
    }
    if let Some(local) = snap.rules.local_groups.iter().find(|g| g.id == block_id) {
        return Some(PipelineBlockDescriptor {
            title: local.name.clone(),
            subtitle: format!(
                "{} · {} {}",
                tr(zh, "本地规则组", "Local Group"),
                local.rule_count,
                tr(zh, "条规则", "rules")
            ),
            target: Some(local.target_policy.clone()),
            enabled: local.enabled,
            toggleable: true,
            removable_kind: Some("local"),
        });
    }
    let remote = snap
        .rules
        .remote_sources
        .iter()
        .find(|s| s.id == block_id)?;
    Some(PipelineBlockDescriptor {
        title: remote.name.clone(),
        subtitle: format!(
            "{} · {} {}",
            tr(zh, "远程规则集", "Remote Source"),
            remote.rule_count,
            tr(zh, "条规则", "rules")
        ),
        target: Some(remote.target_policy.clone()),
        enabled: remote.enabled,
        toggleable: true,
        removable_kind: Some("remote"),
    })
}

#[allow(clippy::too_many_arguments)]
fn build_draggable_rule_group_card(
    idx: usize,
    block_id: &str,
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    expanded_blocks: &Rc<RefCell<HashSet<String>>>,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> Option<gtk4::Box> {
    let desc = describe_pipeline_block(block_id, snap, zh)?;
    let expanded = expanded_blocks.borrow().contains(block_id);

    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    card.add_css_class("manis-source-card");
    if !desc.enabled {
        card.add_css_class("manis-rule-disabled");
    }

    let body_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    body_box.set_visible(expanded);
    if expanded {
        append_rule_group_body(
            &body_box,
            block_id,
            snap,
            zh,
            runtime,
            toast_overlay,
            on_state_changed,
        );
    }

    let header = build_rule_group_header(
        idx,
        block_id,
        &desc,
        snap,
        zh,
        expanded_blocks,
        &body_box,
        runtime,
        toast_overlay,
        on_state_changed,
    );
    card.append(&header);
    card.append(&body_box);

    attach_rule_drag_and_drop(
        &card,
        block_id,
        &snap.rules.group_order,
        runtime,
        toast_overlay,
        on_state_changed,
    );
    Some(card)
}

#[allow(clippy::too_many_arguments)]
fn build_rule_group_header(
    idx: usize,
    block_id: &str,
    desc: &PipelineBlockDescriptor,
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    expanded_blocks: &Rc<RefCell<HashSet<String>>>,
    body_box: &gtk4::Box,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    row.add_css_class("manis-source-header");

    let grip = gtk4::Image::from_icon_name("list-drag-handle-symbolic");
    grip.add_css_class("manis-drag-handle");
    grip.set_cursor_from_name(Some("grab"));
    grip.set_tooltip_text(Some(tr(zh, "按住上下拖动排序", "Drag to reorder")));
    row.append(&grip);

    let step = gtk4::Label::new(Some(&format!("{:02}", idx + 1)));
    step.add_css_class("manis-step-badge");
    step.add_css_class("manis-mono");
    step.set_valign(gtk4::Align::Center);
    row.append(&step);

    let info_col = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .hexpand(true)
        .valign(gtk4::Align::Center)
        .build();
    let title_lbl = gtk4::Label::new(Some(&desc.title));
    title_lbl.set_halign(gtk4::Align::Start);
    title_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    title_lbl.add_css_class("manis-row-title");
    let sub_lbl = gtk4::Label::new(Some(&desc.subtitle));
    sub_lbl.set_halign(gtk4::Align::Start);
    sub_lbl.add_css_class("manis-caption");
    sub_lbl.add_css_class("manis-mono");
    info_col.append(&title_lbl);
    info_col.append(&sub_lbl);

    let identity_btn = gtk4::Button::builder().child(&info_col).build();
    identity_btn.add_css_class("manis-row-trigger");
    identity_btn.set_hexpand(true);
    identity_btn.set_cursor_from_name(Some("pointer"));
    wire_rule_expand(
        &identity_btn,
        block_id,
        zh,
        expanded_blocks,
        body_box,
        runtime,
        toast_overlay,
        on_state_changed,
    );
    row.append(&identity_btn);

    if let Some(ref target_policy) = desc.target {
        row.append(&make_pill(
            &format!("→ {target_policy}"),
            "manis-pill-route",
        ));
    }

    append_block_edit_action(
        &row,
        block_id,
        snap,
        zh,
        runtime,
        toast_overlay,
        on_state_changed,
    );

    if desc.toggleable {
        row.append(&build_block_switch(
            block_id,
            desc.enabled,
            runtime,
            on_state_changed,
        ));
    }
    if let Some(kind) = desc.removable_kind {
        row.append(&build_block_delete_btn(
            block_id,
            kind,
            runtime,
            toast_overlay,
            on_state_changed,
        ));
    }

    row
}

fn append_block_edit_action(
    row: &gtk4::Box,
    block_id: &str,
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    if block_id == "manual" {
        let add_btn = gtk4::Button::with_label(tr(zh, "+ 添加", "+ Add"));
        add_btn.add_css_class("manis-secondary-btn");
        add_btn.add_css_class("manis-btn-xs");
        add_btn.set_valign(gtk4::Align::Center);
        let pols = build_policy_targets(snap);
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        add_btn.connect_clicked(move |btn| {
            open_manual_rule_dialog(btn, zh, &pols, &rt, &toast, &cb);
        });
        row.append(&add_btn);
    } else if let Some(local) = snap
        .rules
        .local_groups
        .iter()
        .find(|g| g.id == block_id)
        .cloned()
    {
        let edit_btn = gtk4::Button::builder()
            .icon_name("document-edit-symbolic")
            .tooltip_text(tr(zh, "编辑本地规则组", "Edit local group"))
            .valign(gtk4::Align::Center)
            .build();
        edit_btn.add_css_class("manis-quiet-icon-btn");
        let pols = build_policy_targets(snap);
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        edit_btn.connect_clicked(move |btn| {
            open_local_rule_group_dialog(btn, zh, &pols, Some(&local), &rt, &toast, &cb);
        });
        row.append(&edit_btn);
    }
}

#[allow(clippy::too_many_arguments)]
fn wire_rule_expand(
    btn: &gtk4::Button,
    block_id: &str,
    zh: bool,
    expanded_blocks: &Rc<RefCell<HashSet<String>>>,
    body_box: &gtk4::Box,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let set_c = Rc::clone(expanded_blocks);
    let body = body_box.clone();
    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    let id = block_id.to_owned();
    btn.connect_clicked(move |_| {
        let now_open = {
            let mut set = set_c.borrow_mut();
            if set.remove(&id) {
                false
            } else {
                set.insert(id.clone());
                true
            }
        };
        if now_open && body.first_child().is_none() {
            let snap = rt.borrow().snapshot();
            append_rule_group_body(&body, &id, &snap, zh, &rt, &toast, &cb);
        }
        body.set_visible(now_open);
    });
}

fn append_rule_group_body(
    card: &gtk4::Box,
    block_id: &str,
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    if block_id == "manual" {
        append_manual_rules_inline(card, snap, zh, runtime, toast_overlay, on_state_changed);
        return;
    }
    if let Some(local) = snap.rules.local_groups.iter().find(|g| g.id == block_id) {
        if local.rules.is_empty() {
            append_empty_inline_row(
                card,
                tr(zh, "此本地规则组暂无规则", "No rules in this group"),
            );
            return;
        }
        for (pos, rule) in local.rules.iter().enumerate() {
            let row = build_inline_rule_display_row(
                pos + 1,
                &rule.match_expression,
                &local.target_policy,
                rule.enabled,
            );
            card.append(&row);
        }
        return;
    }
    if let Some(remote) = snap.rules.remote_sources.iter().find(|s| s.id == block_id) {
        if remote.preview_rules.is_empty() {
            append_empty_inline_row(
                card,
                tr(
                    zh,
                    "尚未缓存远程规则，点击顶部「同步远程规则」拉取。",
                    "No cached rules yet. Click 'Sync Remote' above to fetch.",
                ),
            );
            return;
        }
        for (pos, expr) in remote.preview_rules.iter().enumerate() {
            card.append(&build_inline_rule_display_row(
                pos + 1,
                expr,
                &remote.target_policy,
                remote.enabled,
            ));
        }
        if remote.rule_count > remote.preview_rules.len() {
            append_empty_inline_row(
                card,
                &format!(
                    "{} {} {}",
                    tr(zh, "共", "Total"),
                    remote.rule_count,
                    tr(zh, "条规则（预览前 40 条）", "rules (showing first 40)")
                ),
            );
        }
    }
}

fn append_manual_rules_inline(
    card: &gtk4::Box,
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let non_final: Vec<_> = snap
        .rules
        .manual_rules
        .iter()
        .filter(|r| !r.is_final)
        .collect();
    if non_final.is_empty() {
        append_empty_inline_row(
            card,
            tr(
                zh,
                "暂无手动规则，点击右侧「+ 添加」创建规则。",
                "No manual rules yet. Click '+ Add' to create one.",
            ),
        );
        return;
    }

    for (pos, rule) in non_final.into_iter().enumerate() {
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        row.add_css_class("manis-rule-detail-row");
        if !rule.enabled {
            row.add_css_class("manis-rule-disabled");
        }

        let num = gtk4::Label::new(Some(&format!("#{:03}", pos + 1)));
        num.add_css_class("manis-caption");
        num.add_css_class("manis-mono");
        num.set_width_request(40);
        num.set_halign(gtk4::Align::Start);
        row.append(&num);

        let expr = gtk4::Label::new(Some(&rule.match_expression));
        expr.set_halign(gtk4::Align::Start);
        expr.set_hexpand(true);
        expr.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        expr.add_css_class("manis-mono");
        row.append(&expr);

        row.append(&make_pill(
            &format!("→ {}", rule.target_policy),
            "manis-pill-route",
        ));

        let sw = gtk4::Switch::builder()
            .active(rule.enabled)
            .valign(gtk4::Align::Center)
            .build();
        {
            let idx = rule.index;
            let rt = Rc::clone(runtime);
            let cb = Rc::clone(on_state_changed);
            sw.connect_state_set(move |_, active| {
                let _ = rt.borrow().dispatch(ServiceCommand::ToggleManualRule {
                    index: idx,
                    enabled: active,
                });
                cb();
                glib::Propagation::Proceed
            });
        }
        row.append(&sw);

        let del = gtk4::Button::from_icon_name("user-trash-symbolic");
        del.add_css_class("manis-quiet-icon-btn");
        del.set_valign(gtk4::Align::Center);
        {
            let idx = rule.index;
            let rt = Rc::clone(runtime);
            let toast = toast_overlay.clone();
            let cb = Rc::clone(on_state_changed);
            del.connect_clicked(move |_| {
                let resp = rt
                    .borrow()
                    .dispatch(ServiceCommand::RemoveManualRule { index: idx });
                if !resp.ok
                    && let Some(err) = resp.error
                {
                    toast.add_toast(crate::views::make_toast(&err.message));
                }
                cb();
            });
        }
        row.append(&del);
        card.append(&row);
    }
}

fn build_inline_rule_display_row(
    order: usize,
    match_expression: &str,
    target_policy: &str,
    enabled: bool,
) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    row.add_css_class("manis-rule-detail-row");
    if !enabled {
        row.add_css_class("manis-rule-disabled");
    }
    let num = gtk4::Label::new(Some(&format!("#{order:03}")));
    num.add_css_class("manis-caption");
    num.add_css_class("manis-mono");
    num.set_width_request(40);
    num.set_halign(gtk4::Align::Start);
    row.append(&num);

    let expr = gtk4::Label::new(Some(match_expression));
    expr.set_halign(gtk4::Align::Start);
    expr.set_hexpand(true);
    expr.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    expr.add_css_class("manis-mono");
    row.append(&expr);

    row.append(&make_pill(
        &format!("→ {target_policy}"),
        "manis-pill-route",
    ));
    row
}

fn append_empty_inline_row(card: &gtk4::Box, text: &str) {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    row.add_css_class("manis-rule-detail-row");
    let lbl = gtk4::Label::new(Some(text));
    lbl.set_halign(gtk4::Align::Start);
    lbl.add_css_class("manis-caption");
    row.append(&lbl);
    card.append(&row);
}

fn attach_rule_drag_and_drop(
    card: &gtk4::Box,
    block_id: &str,
    order: &[String],
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let drag_source = gtk4::DragSource::builder()
        .actions(gdk::DragAction::MOVE)
        .build();
    {
        let id = block_id.to_owned();
        drag_source
            .connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&id.to_value())));
    }
    {
        let card_c = card.clone();
        drag_source.connect_drag_begin(move |src, _| {
            let paintable = gtk4::WidgetPaintable::new(Some(&card_c));
            src.set_icon(Some(&paintable), 28, 22);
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
    let drop_after = Rc::new(RefCell::new(false));
    {
        let card_c = card.clone();
        let after_c = Rc::clone(&drop_after);
        drop_target.connect_motion(move |_, _x, y| {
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
        let target_id = block_id.to_owned();
        let order_c = order.to_vec();
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        drop_target.connect_drop(move |_, value, _x, y| {
            card_c.remove_css_class("manis-drop-above");
            card_c.remove_css_class("manis-drop-below");
            let Ok(dragged_id) = value.get::<String>() else {
                return false;
            };
            let place_after = if card_c.height() > 0 {
                y >= f64::from(card_c.height()) * 0.5
            } else {
                *after_c.borrow()
            };
            let Some(next_order) =
                reorder_pipeline_ids(&order_c, &dragged_id, &target_id, place_after)
            else {
                return false;
            };
            let resp = rt
                .borrow()
                .dispatch(ServiceCommand::ReorderRulePipeline { order: next_order });
            if !resp.ok
                && let Some(err) = resp.error
            {
                toast.add_toast(crate::views::make_toast(&err.message));
            }
            cb();
            true
        });
    }
    card.add_controller(drop_target);
}

fn build_block_switch(
    block_id: &str,
    enabled: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Switch {
    let sw = gtk4::Switch::builder()
        .active(enabled)
        .valign(gtk4::Align::Center)
        .build();
    let id = block_id.to_owned();
    let rt = Rc::clone(runtime);
    let cb = Rc::clone(on_state_changed);
    sw.connect_state_set(move |_, active| {
        let _ = rt.borrow().dispatch(ServiceCommand::ToggleRuleBlock {
            block_id: id.clone(),
            enabled: active,
        });
        cb();
        glib::Propagation::Proceed
    });
    sw
}

fn build_block_delete_btn(
    block_id: &str,
    kind: &'static str,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Button {
    let del = gtk4::Button::from_icon_name("user-trash-symbolic");
    del.add_css_class("manis-quiet-icon-btn");
    del.set_valign(gtk4::Align::Center);
    let id = block_id.to_owned();
    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    del.connect_clicked(move |_| {
        let cmd = if kind == "local" {
            ServiceCommand::RemoveLocalRuleGroup { id: id.clone() }
        } else {
            ServiceCommand::RemoveRemoteRuleSource { id: id.clone() }
        };
        let resp = rt.borrow().dispatch(cmd);
        if !resp.ok
            && let Some(err) = resp.error
        {
            toast.add_toast(crate::views::make_toast(&err.message));
        }
        cb();
    });
    del
}

fn append_fallback_group(
    container: &gtk4::Box,
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let card = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    card.add_css_class("manis-grouped-card");
    card.add_css_class("manis-source-header");

    let badge = gtk4::Label::new(Some("FINAL"));
    badge.add_css_class("manis-step-badge");
    badge.add_css_class("manis-mono");
    badge.set_valign(gtk4::Align::Center);
    card.append(&badge);

    let title = gtk4::Label::new(Some(tr(zh, "默认策略", "Fallback Policy")));
    title.add_css_class("manis-row-title");
    title.set_valign(gtk4::Align::Center);
    card.append(&title);

    let sub = gtk4::Label::new(Some(tr(
        zh,
        "未命中以上规则时走",
        "Unmatched traffic routes to",
    )));
    sub.add_css_class("manis-caption");
    sub.set_halign(gtk4::Align::Start);
    sub.set_hexpand(true);
    sub.set_valign(gtk4::Align::Center);
    card.append(&sub);

    let targets = build_policy_targets(snap);
    let target_strs: Vec<&str> = targets.iter().map(String::as_str).collect();
    let dropdown = gtk4::DropDown::from_strings(&target_strs);
    dropdown.set_valign(gtk4::Align::Center);
    let current_pos = targets
        .iter()
        .position(|t| t == &snap.rules.final_target)
        .unwrap_or(0);
    if let Ok(pos) = u32::try_from(current_pos) {
        dropdown.set_selected(pos);
    }
    let targets_c = targets.clone();
    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    let initial = snap.rules.final_target.clone();
    dropdown.connect_selected_notify(move |dd| {
        let idx = dd.selected() as usize;
        if let Some(selected) = targets_c.get(idx)
            && *selected != initial
        {
            let resp = rt.borrow().dispatch(ServiceCommand::SetFallbackPolicy {
                target: selected.clone(),
            });
            if resp.ok {
                toast.add_toast(crate::views::make_toast(&format!("FINAL -> {selected}")));
            }
            cb();
        }
    });
    card.append(&dropdown);
    container.append(&card);
}
