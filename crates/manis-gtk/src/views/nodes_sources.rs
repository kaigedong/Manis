//! Zone 2 of the Nodes first screen: collapsible Node Source cards (Subscriptions & Saved Single
//! Nodes) displaying all proxy nodes with 2-letter region badges, protocols, exit IPs, latencies,
//! refresh/latency-test actions, and click-to-select Global Exit.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use manis_service::service::{
    NodeSourceGroupData, ServiceCommand, ServiceWorkspaceSnapshot, SourceNodeData,
};

use crate::model::tr;
use crate::runtime::LinuxRuntime;
use crate::views::nodes_dialogs::{
    make_latency_with_age, make_region_badge, show_add_source_dialog,
};
use crate::views::subscription_dialog::open_subscription_dialog;
use crate::views::{clear_box, make_pill, make_toast};

/// Rebuilds the collapsible Node Source cards in `container` for all enabled subscriptions and
/// saved single nodes matching `filter`. Cards start collapsed by default unless explicitly
/// expanded by clicking or matched by a non-empty filter query.
#[allow(clippy::too_many_arguments)]
pub fn populate_source_cards(
    container: &gtk4::Box,
    snap: &ServiceWorkspaceSnapshot,
    filter: &str,
    expanded_sources: &Rc<RefCell<HashSet<String>>>,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    clear_box(container);
    let needle = filter.trim().to_lowercase();

    if snap.node_sources.is_empty() {
        container.append(&build_empty_sources_card(
            runtime,
            toast_overlay,
            on_state_changed,
            zh,
        ));
        return;
    }

    let mut shown_groups = 0usize;
    for group in &snap.node_sources {
        let filtered_nodes: Vec<&SourceNodeData> = group
            .nodes
            .iter()
            .filter(|node| node_matches_filter(node, &group.name, &needle))
            .collect();
        if !needle.is_empty()
            && filtered_nodes.is_empty()
            && !group.name.to_lowercase().contains(&needle)
        {
            continue;
        }
        shown_groups += 1;
        let sub_meta = group.subscription_id.as_deref().and_then(|sid| {
            snap.config
                .subscriptions
                .iter()
                .find(|s| s.id == sid)
                .map(|s| (s.custom_proxy_dns, s.proxy_dns_count))
        });
        container.append(&build_source_card(
            group,
            sub_meta,
            &filtered_nodes,
            !needle.is_empty(),
            expanded_sources,
            zh,
            runtime,
            toast_overlay,
            on_state_changed,
        ));
    }

    if shown_groups == 0 {
        let empty = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        empty.add_css_class("manis-card");
        let lbl = gtk4::Label::new(Some(tr(
            zh,
            "没有匹配当前关键词的节点或来源",
            "No nodes or sources match your filter",
        )));
        lbl.add_css_class("manis-muted");
        empty.append(&lbl);
        container.append(&empty);
    }
}

fn node_matches_filter(node: &SourceNodeData, group_name: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    node.name.to_lowercase().contains(needle)
        || node.region.to_lowercase().contains(needle)
        || node.protocol.to_lowercase().contains(needle)
        || group_name.to_lowercase().contains(needle)
}

fn build_empty_sources_card(
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
    zh: bool,
) -> gtk4::Box {
    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    card.add_css_class("manis-card");
    let title = gtk4::Label::new(Some(tr(zh, "还没有节点来源", "No node sources yet")));
    title.set_halign(gtk4::Align::Start);
    title.add_css_class("manis-section-title");
    let body = gtk4::Label::new(Some(tr(
        zh,
        "导入 HTTP/HTTPS 订阅链接或单节点分享链接后，所有节点会按来源展示在这里，并自动供给上方策略组。",
        "Import an HTTP/HTTPS subscription or single-node share link to list all nodes here and feed policy groups.",
    )));
    body.set_halign(gtk4::Align::Start);
    body.set_wrap(true);
    body.add_css_class("manis-muted");

    let add_btn =
        gtk4::Button::with_label(tr(zh, "+ 添加订阅或单节点", "+ Add Subscription or Node"));
    add_btn.add_css_class("manis-primary-btn");
    add_btn.set_halign(gtk4::Align::Start);
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        add_btn.connect_clicked(move |btn| {
            show_add_source_dialog(btn, &rt, &toast, &cb, zh);
        });
    }
    card.append(&title);
    card.append(&body);
    card.append(&add_btn);
    card
}

#[allow(clippy::too_many_arguments)]
fn build_source_card(
    group: &NodeSourceGroupData,
    sub_dns_meta: Option<(bool, usize)>,
    visible_nodes: &[&SourceNodeData],
    force_open: bool,
    expanded_sources: &Rc<RefCell<HashSet<String>>>,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    card.add_css_class("manis-source-card");

    let expanded = force_open || expanded_sources.borrow().contains(&group.id);
    let body_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    body_box.set_visible(expanded);
    let owned_nodes: Vec<SourceNodeData> = visible_nodes.iter().map(|n| (*n).clone()).collect();
    let group_has_nodes = !group.nodes.is_empty();

    if expanded {
        populate_source_body(
            &body_box,
            &owned_nodes,
            group_has_nodes,
            zh,
            runtime,
            on_state_changed,
        );
    }

    let header = build_source_header(
        group,
        sub_dns_meta,
        visible_nodes.len(),
        expanded_sources,
        &body_box,
        owned_nodes,
        group_has_nodes,
        zh,
        runtime,
        toast_overlay,
        on_state_changed,
    );
    card.append(&header);
    card.append(&body_box);
    card
}

fn populate_source_body(
    body_box: &gtk4::Box,
    visible_nodes: &[SourceNodeData],
    group_has_nodes: bool,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    on_state_changed: &Rc<dyn Fn()>,
) {
    if visible_nodes.is_empty() {
        let empty = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        empty.set_margin_start(16);
        empty.set_margin_end(16);
        empty.set_margin_top(10);
        empty.set_margin_bottom(12);
        let msg = if group_has_nodes {
            tr(zh, "无匹配节点", "No matching nodes")
        } else {
            tr(
                zh,
                "此来源暂无缓存节点，点击右侧刷新按钮拉取最新节点列表。",
                "No cached nodes yet. Click Refresh on the right to fetch this subscription.",
            )
        };
        let lbl = gtk4::Label::new(Some(msg));
        lbl.add_css_class("manis-muted");
        lbl.set_halign(gtk4::Align::Start);
        empty.append(&lbl);
        body_box.append(&empty);
        return;
    }

    for node in visible_nodes {
        body_box.append(&build_node_row(node, zh, runtime, on_state_changed));
    }
}

#[allow(clippy::too_many_arguments)]
fn build_source_header(
    group: &NodeSourceGroupData,
    sub_dns_meta: Option<(bool, usize)>,
    visible_count: usize,
    expanded_sources: &Rc<RefCell<HashSet<String>>>,
    body_box: &gtk4::Box,
    owned_nodes: Vec<SourceNodeData>,
    group_has_nodes: bool,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    header.add_css_class("manis-source-header");

    let title_text = if group.id == "saved" {
        tr(zh, "已保存单节点", "Saved Nodes")
    } else {
        group.name.as_str()
    };
    let count_text = if visible_count == group.nodes.len() {
        format!("{} {}", group.nodes.len(), tr(zh, "个节点", "nodes"))
    } else {
        format!(
            "{visible_count}/{} {}",
            group.nodes.len(),
            tr(zh, "个节点", "nodes")
        )
    };

    let top = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    top.set_hexpand(true);
    let name_lbl = gtk4::Label::new(Some(title_text));
    name_lbl.set_halign(gtk4::Align::Start);
    name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    name_lbl.add_css_class("manis-row-title");
    top.append(&name_lbl);

    let meta_text = match sub_dns_meta {
        Some((true, count)) if count > 0 => format!(
            "{} · {count_text} · {}",
            group.vehicle,
            tr(zh, "自定义 DoH", "Custom DoH")
        ),
        Some((false, count)) if count > 0 => format!(
            "{} · {count_text} · {}",
            group.vehicle,
            tr(zh, "订阅 DoH", "Sub DoH")
        ),
        _ => format!("{} · {count_text}", group.vehicle),
    };
    let meta_lbl = gtk4::Label::new(Some(&meta_text));
    meta_lbl.set_halign(gtk4::Align::Start);
    meta_lbl.add_css_class("manis-caption");
    meta_lbl.add_css_class("manis-mono");
    top.append(&meta_lbl);

    let identity_btn = gtk4::Button::builder().child(&top).build();
    identity_btn.add_css_class("manis-row-trigger");
    identity_btn.set_hexpand(true);
    identity_btn.set_cursor_from_name(Some("pointer"));
    wire_source_collapse(
        &identity_btn,
        expanded_sources,
        body_box,
        owned_nodes,
        group_has_nodes,
        zh,
        runtime,
        on_state_changed,
        &group.id,
    );
    header.append(&identity_btn);

    let actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 2);
    actions.set_valign(gtk4::Align::Center);
    if let Some(sub_id) = group.subscription_id.clone() {
        actions.append(&build_source_refresh_button(
            sub_id.clone(),
            zh,
            runtime,
            toast_overlay,
            on_state_changed,
        ));
        actions.append(&build_source_edit_button(
            sub_id,
            zh,
            runtime,
            toast_overlay,
            on_state_changed,
        ));
    }
    actions.append(&build_source_test_button(
        group,
        zh,
        runtime,
        toast_overlay,
        on_state_changed,
    ));
    header.append(&actions);

    header
}

#[allow(clippy::too_many_arguments)]
fn wire_source_collapse(
    btn: &gtk4::Button,
    expanded_sources: &Rc<RefCell<HashSet<String>>>,
    body_box: &gtk4::Box,
    owned_nodes: Vec<SourceNodeData>,
    group_has_nodes: bool,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    on_state_changed: &Rc<dyn Fn()>,
    group_id: &str,
) {
    let set_c = Rc::clone(expanded_sources);
    let body = body_box.clone();
    let rt = Rc::clone(runtime);
    let cb = Rc::clone(on_state_changed);
    let gid = group_id.to_owned();
    btn.connect_clicked(move |_| {
        let now_open = {
            let mut set = set_c.borrow_mut();
            if set.remove(&gid) {
                false
            } else {
                set.insert(gid.clone());
                true
            }
        };
        if now_open && body.first_child().is_none() {
            populate_source_body(&body, &owned_nodes, group_has_nodes, zh, &rt, &cb);
        }
        body.set_visible(now_open);
    });
}

fn build_source_refresh_button(
    sub_id: String,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Button {
    let refresh_btn = gtk4::Button::builder()
        .icon_name("view-refresh-symbolic")
        .tooltip_text(tr(zh, "刷新此订阅节点", "Refresh subscription nodes"))
        .build();
    refresh_btn.add_css_class("manis-quiet-icon-btn");
    refresh_btn.set_valign(gtk4::Align::Center);
    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    refresh_btn.connect_clicked(move |btn| {
        btn.set_sensitive(false);
        toast.add_toast(make_toast(tr(
            zh,
            "正在后台刷新订阅节点…",
            "Refreshing subscription nodes…",
        )));
        let rx = rt.borrow().spawn_subscription_refresh(sub_id.clone());
        let btn_c = btn.clone();
        let toast_c = toast.clone();
        let cb_c = Rc::clone(&cb);
        glib::timeout_add_local(Duration::from_millis(120), move || match rx.try_recv() {
            Ok(resp) => {
                btn_c.set_sensitive(true);
                if resp.ok {
                    toast_c.add_toast(make_toast(tr(
                        zh,
                        "订阅节点已更新",
                        "Subscription nodes refreshed",
                    )));
                } else if let Some(err) = resp.error {
                    toast_c.add_toast(make_toast(&err.message));
                }
                cb_c();
                glib::ControlFlow::Break
            }
            Err(async_channel::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(async_channel::TryRecvError::Closed) => {
                btn_c.set_sensitive(true);
                glib::ControlFlow::Break
            }
        });
    });
    refresh_btn
}

fn build_source_edit_button(
    sub_id: String,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Button {
    let edit_btn = gtk4::Button::builder()
        .icon_name("emblem-system-symbolic")
        .tooltip_text(tr(zh, "编辑订阅与节点 DoH", "Edit subscription & Node DoH"))
        .valign(gtk4::Align::Center)
        .build();
    edit_btn.add_css_class("manis-quiet-icon-btn");
    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    edit_btn.connect_clicked(move |btn| {
        open_subscription_dialog(btn, Some(&sub_id), zh, &rt, &toast, &cb);
    });
    edit_btn
}

fn build_source_test_button(
    group: &NodeSourceGroupData,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Button {
    let test_btn = gtk4::Button::builder()
        .icon_name("network-transmit-receive-symbolic")
        .tooltip_text(tr(zh, "测试此来源延迟", "Test source latency"))
        .valign(gtk4::Align::Center)
        .build();
    test_btn.add_css_class("manis-quiet-icon-btn");
    test_btn.set_sensitive(!group.nodes.is_empty());
    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    let targets: Vec<(Option<String>, String)> = group
        .nodes
        .iter()
        .map(|n| (n.runtime_provider_name.clone(), n.name.clone()))
        .collect();
    test_btn.connect_clicked(move |btn| {
        btn.set_sensitive(false);
        let rx = rt.borrow().spawn_source_benchmark(targets.clone());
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

fn build_node_row(
    node: &SourceNodeData,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Button {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    row.set_hexpand(true);

    // Column 1: [Region] Name + Current Global badge
    let name_col = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    name_col.set_hexpand(true);
    name_col.append(&make_region_badge(&node.region));

    let name_lbl = gtk4::Label::new(Some(&node.name));
    name_lbl.set_halign(gtk4::Align::Start);
    name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    if node.selected_global {
        name_lbl.add_css_class("route-trace");
    }
    name_col.append(&name_lbl);

    if node.selected_global {
        let cur = make_pill(tr(zh, "全局出口", "Global"), "manis-pill-accent");
        name_col.append(&cur);
    }
    row.append(&name_col);

    // Column 2: Quiet protocol text (no heavy black pill)
    let proto_lbl = gtk4::Label::new(Some(&node.protocol));
    proto_lbl.set_width_request(78);
    proto_lbl.set_halign(gtk4::Align::Start);
    proto_lbl.add_css_class("manis-caption");
    proto_lbl.add_css_class("manis-mono");
    row.append(&proto_lbl);

    // Column 3: Exit IP
    let ip_lbl = gtk4::Label::new(Some(node.exit_ip.as_deref().unwrap_or("—")));
    ip_lbl.set_width_request(112);
    ip_lbl.set_halign(gtk4::Align::Start);
    ip_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    ip_lbl.add_css_class("manis-caption");
    ip_lbl.add_css_class("manis-mono");
    row.append(&ip_lbl);

    // Column 4: Tabular latency + relative age
    row.append(&make_latency_with_age(
        node.latency_ms,
        node.latency_measured_at_unix_secs,
        zh,
    ));

    let btn = gtk4::Button::builder().child(&row).build();
    btn.add_css_class("manis-node-row");
    if node.selected_global {
        btn.add_css_class("manis-node-selected");
    }
    btn.set_tooltip_text(Some(tr(
        zh,
        "点击将此节点设为全局模式出口",
        "Click to select as Global mode exit",
    )));
    {
        let rt = Rc::clone(runtime);
        let cb = Rc::clone(on_state_changed);
        let source_id = node.source_id.clone();
        let node_name = node.name.clone();
        btn.connect_clicked(move |_| {
            let _ = rt.borrow().dispatch(ServiceCommand::SelectGlobalNode {
                source_id: source_id.clone(),
                node_name: node_name.clone(),
            });
            cb();
        });
    }
    btn
}
