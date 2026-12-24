//! Complete native GTK4/Libadwaita Policy Group editor dialog supporting all three candidate
//! scopes (`explicit` members — built-in exits, nested sub-policy groups, and specific nodes —
//! `all` nodes, and `name_contains` keyword filter) plus automatic latency interval/tolerance.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use manis_service::service::{
    ManagedPolicySummaryData, NodeSourceGroupData, PolicyMemberInput, ServiceCommand,
    ServiceWorkspaceSnapshot,
};

use crate::model::tr;
use crate::runtime::LinuxRuntime;
use crate::views::nodes_dialogs::{make_latency_with_age, make_region_badge};
use crate::views::{make_pill, make_segmented_box, make_toast};

type MemberKey = (String, String);

struct PickerRowRef {
    source_id: String,
    node_name: String,
    haystack: String,
    row: gtk4::Box,
    check: gtk4::CheckButton,
}

struct ExplicitPicker {
    container: gtk4::Box,
    selected: Rc<RefCell<BTreeSet<MemberKey>>>,
}

/// Opens the native dialog to create or edit/delete a managed policy group.
pub fn open_policy_group_dialog(
    anchor: &impl IsA<gtk4::Widget>,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
    existing_id: Option<&str>,
    zh: bool,
) {
    let snap = runtime.borrow().snapshot();
    let existing = existing_id.and_then(|id| {
        snap.managed_policies
            .iter()
            .find(|group| group.id == id)
            .cloned()
    });
    let is_edit = existing.is_some();

    let dialog = adw::Dialog::builder()
        .title(if is_edit {
            tr(zh, "编辑策略组", "Edit Policy Group")
        } else {
            tr(zh, "新建策略组", "New Policy Group")
        })
        .content_width(540)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());

    let form = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(10)
        .margin_top(10)
        .margin_bottom(14)
        .margin_start(16)
        .margin_end(16)
        .build();
    form.add_css_class("manis-dialog-form");

    let (basic_box, name_entry, latency_btn, interval_entry, tolerance_entry) =
        build_basic_section(existing.as_ref(), zh);
    form.append(&basic_box);

    let (scope_box, explicit_btn, all_btn, keyword_btn, filter_entry, explicit_picker) =
        build_scope_section(&snap, existing.as_ref(), zh);
    form.append(&scope_box);

    let footer = build_footer_bar(
        &dialog,
        existing.as_ref(),
        &name_entry,
        &latency_btn,
        &interval_entry,
        &tolerance_entry,
        &explicit_btn,
        &all_btn,
        &keyword_btn,
        &filter_entry,
        &explicit_picker.selected,
        zh,
        runtime,
        toast_overlay,
        on_state_changed,
    );
    form.append(&footer);

    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.present(Some(anchor));
}

fn build_basic_section(
    existing: Option<&ManagedPolicySummaryData>,
    zh: bool,
) -> (
    gtk4::Box,
    gtk4::Entry,
    gtk4::ToggleButton,
    gtk4::Entry,
    gtk4::Entry,
) {
    let section = gtk4::Box::new(gtk4::Orientation::Vertical, 8);

    let name_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let name_entry = gtk4::Entry::builder()
        .placeholder_text(tr(
            zh,
            "策略组名称（如 🐟 Final / AI 平台 / 日本专线）",
            "Group name (e.g. Final / AI / Japan)",
        ))
        .text(existing.map_or("", |g| g.name.as_str()))
        .hexpand(true)
        .build();
    name_row.append(&name_entry);

    let strat_seg = make_segmented_box();
    strat_seg.add_css_class("manis-segmented-compact");
    let manual_btn = gtk4::ToggleButton::with_label(tr(zh, "手动选择", "Manual"));
    let latency_btn = gtk4::ToggleButton::with_label(tr(zh, "自动测速", "Auto"));
    latency_btn.set_group(Some(&manual_btn));
    if existing.is_some_and(|g| g.strategy == "latency") {
        latency_btn.set_active(true);
    } else {
        manual_btn.set_active(true);
    }
    strat_seg.append(&manual_btn);
    strat_seg.append(&latency_btn);
    name_row.append(&strat_seg);
    section.append(&name_row);

    let latency_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    latency_row.set_visible(latency_btn.is_active());

    let interval_val = existing
        .map(|g| g.test_interval_secs)
        .filter(|&v| v > 0)
        .unwrap_or(600);
    let tolerance_val = existing.map_or(150, |g| g.switch_tolerance_ms);

    let interval_lbl = gtk4::Label::new(Some(tr(zh, "测速间隔 (秒)", "Interval (s)")));
    interval_lbl.add_css_class("manis-caption");
    let interval_entry = gtk4::Entry::builder()
        .text(interval_val.to_string())
        .width_chars(7)
        .hexpand(true)
        .build();

    let tol_lbl = gtk4::Label::new(Some(tr(zh, "切换容差 (ms)", "Tolerance (ms)")));
    tol_lbl.add_css_class("manis-caption");
    let tolerance_entry = gtk4::Entry::builder()
        .text(tolerance_val.to_string())
        .width_chars(7)
        .hexpand(true)
        .build();

    latency_row.append(&interval_lbl);
    latency_row.append(&interval_entry);
    latency_row.append(&tol_lbl);
    latency_row.append(&tolerance_entry);

    {
        let row_c = latency_row.clone();
        latency_btn.connect_toggled(move |btn| {
            row_c.set_visible(btn.is_active());
        });
    }
    section.append(&latency_row);

    (
        section,
        name_entry,
        latency_btn,
        interval_entry,
        tolerance_entry,
    )
}

fn build_scope_section(
    snap: &ServiceWorkspaceSnapshot,
    existing: Option<&ManagedPolicySummaryData>,
    zh: bool,
) -> (
    gtk4::Box,
    gtk4::ToggleButton,
    gtk4::ToggleButton,
    gtk4::ToggleButton,
    gtk4::Entry,
    ExplicitPicker,
) {
    let section = gtk4::Box::new(gtk4::Orientation::Vertical, 8);

    let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let lbl = gtk4::Label::new(Some(tr(zh, "候选成员范围", "Candidate Scope")));
    lbl.add_css_class("manis-row-title");
    lbl.set_halign(gtk4::Align::Start);
    lbl.set_hexpand(true);
    header.append(&lbl);

    let seg = make_segmented_box();
    seg.add_css_class("manis-segmented-compact");
    let explicit_btn = gtk4::ToggleButton::with_label(tr(zh, "指定成员", "Pick Members"));
    let all_btn = gtk4::ToggleButton::with_label(tr(zh, "全部节点", "All Nodes"));
    let keyword_btn = gtk4::ToggleButton::with_label(tr(zh, "按关键字", "Keyword"));
    all_btn.set_group(Some(&explicit_btn));
    keyword_btn.set_group(Some(&explicit_btn));
    match existing.map(|g| g.matcher_kind.as_str()) {
        Some("name_contains") => keyword_btn.set_active(true),
        Some("explicit") | None => explicit_btn.set_active(true),
        Some(_) => all_btn.set_active(true),
    }
    seg.append(&explicit_btn);
    seg.append(&all_btn);
    seg.append(&keyword_btn);
    header.append(&seg);
    section.append(&header);

    let all_node_names = collect_all_node_names(snap);
    let all_panel = build_all_nodes_panel(all_node_names.len(), zh);
    let (keyword_panel, filter_entry) = build_keyword_panel(existing, &all_node_names, zh);
    let explicit_picker = build_explicit_picker(snap, existing, zh);

    all_panel.set_visible(all_btn.is_active());
    keyword_panel.set_visible(keyword_btn.is_active());
    explicit_picker
        .container
        .set_visible(explicit_btn.is_active());

    let sync_panels = {
        let all_p = all_panel.clone();
        let kw_p = keyword_panel.clone();
        let exp_p = explicit_picker.container.clone();
        let e_b = explicit_btn.clone();
        let a_b = all_btn.clone();
        let k_b = keyword_btn.clone();
        Rc::new(move || {
            exp_p.set_visible(e_b.is_active());
            all_p.set_visible(a_b.is_active());
            kw_p.set_visible(k_b.is_active());
        })
    };
    for btn in [&explicit_btn, &all_btn, &keyword_btn] {
        let sync = Rc::clone(&sync_panels);
        btn.connect_toggled(move |_| sync());
    }

    section.append(&explicit_picker.container);
    section.append(&all_panel);
    section.append(&keyword_panel);

    (
        section,
        explicit_btn,
        all_btn,
        keyword_btn,
        filter_entry,
        explicit_picker,
    )
}

fn build_all_nodes_panel(total_nodes: usize, zh: bool) -> gtk4::Box {
    let panel = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    panel.add_css_class("manis-subtle-panel");
    let text = if zh {
        format!(
            "自动包含所有已启用订阅与单节点中的全部节点（当前共 {total_nodes} 个节点），订阅刷新后自动同步。"
        )
    } else {
        format!(
            "Automatically includes all nodes from enabled subscriptions and single nodes ({total_nodes} currently available)."
        )
    };
    let lbl = gtk4::Label::new(Some(&text));
    lbl.set_halign(gtk4::Align::Start);
    lbl.set_wrap(true);
    lbl.add_css_class("manis-caption");
    panel.append(&lbl);
    panel
}

fn build_keyword_panel(
    existing: Option<&ManagedPolicySummaryData>,
    all_node_names: &[String],
    zh: bool,
) -> (gtk4::Box, gtk4::Entry) {
    let panel = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    panel.add_css_class("manis-subtle-panel");

    let initial_filter = existing
        .and_then(|g| g.name_filter.as_deref())
        .unwrap_or("");
    let entry = gtk4::Entry::builder()
        .placeholder_text(tr(
            zh,
            "节点名称关键字（不区分大小写，如 香港 / 日本 / SG / US）",
            "Node name keyword (case-insensitive, e.g. HK / Tokyo / US)",
        ))
        .text(initial_filter)
        .build();
    panel.append(&entry);

    let preview_lbl = gtk4::Label::new(None);
    preview_lbl.set_halign(gtk4::Align::Start);
    preview_lbl.add_css_class("manis-caption");
    update_keyword_preview(&preview_lbl, initial_filter, all_node_names, zh);
    panel.append(&preview_lbl);

    {
        let names = all_node_names.to_vec();
        let lbl_c = preview_lbl.clone();
        entry.connect_changed(move |e| {
            update_keyword_preview(&lbl_c, e.text().as_str(), &names, zh);
        });
    }
    (panel, entry)
}

fn update_keyword_preview(lbl: &gtk4::Label, raw: &str, all_node_names: &[String], zh: bool) {
    let needle = raw.trim().to_lowercase();
    if needle.is_empty() {
        lbl.set_text(tr(
            zh,
            "输入关键字后将实时显示匹配节点数。",
            "Type a keyword to preview matched nodes.",
        ));
        return;
    }
    let matched = all_node_names
        .iter()
        .filter(|name| name.to_lowercase().contains(&needle))
        .count();
    lbl.set_text(&if zh {
        format!("当前匹配 {matched} / {} 个可用节点", all_node_names.len())
    } else {
        format!(
            "Matches {matched} of {} available nodes",
            all_node_names.len()
        )
    });
}

fn build_explicit_picker(
    snap: &ServiceWorkspaceSnapshot,
    existing: Option<&ManagedPolicySummaryData>,
    zh: bool,
) -> ExplicitPicker {
    let container = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    let selected = Rc::new(RefCell::new(initial_selected_members(existing)));
    let updating = Rc::new(Cell::new(false));
    let rows: Rc<RefCell<Vec<PickerRowRef>>> = Rc::new(RefCell::new(Vec::new()));

    // Top bar: selected count badge + instant search + Clear button
    let toolbar = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let count_pill = make_pill("", "manis-pill-accent");
    toolbar.append(&count_pill);

    let search = gtk4::SearchEntry::builder()
        .placeholder_text(tr(
            zh,
            "搜索策略组、内置出口或节点…",
            "Search policy groups, built-ins, or nodes…",
        ))
        .hexpand(true)
        .build();
    toolbar.append(&search);

    let clear_btn = gtk4::Button::with_label(tr(zh, "清空", "Clear"));
    clear_btn.add_css_class("manis-secondary-btn");
    clear_btn.add_css_class("manis-btn-xs");
    clear_btn.set_valign(gtk4::Align::Center);
    toolbar.append(&clear_btn);
    container.append(&toolbar);

    // Selected items quick-preview chip strip (click × to remove)
    let chips_flow = gtk4::FlowBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .column_spacing(5)
        .row_spacing(5)
        .max_children_per_line(8)
        .build();
    chips_flow.add_css_class("manis-selected-strip");
    container.append(&chips_flow);

    // Categorized scrollable checklist
    let scroller = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .min_content_height(240)
        .max_content_height(300)
        .build();
    scroller.add_css_class("manis-picker-scroll");

    let list_box = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    list_box.set_margin_top(6);
    list_box.set_margin_bottom(6);
    list_box.set_margin_start(8);
    list_box.set_margin_end(8);
    scroller.set_child(Some(&list_box));
    container.append(&scroller);

    let refresh_summary: Rc<dyn Fn()> = {
        let sel = Rc::clone(&selected);
        let pill = count_pill.clone();
        let flow = chips_flow.clone();
        let rows_c = Rc::clone(&rows);
        let upd = Rc::clone(&updating);
        Rc::new(move || {
            let items: Vec<MemberKey> = sel.borrow().iter().cloned().collect();
            pill.set_text(&if zh {
                format!("已选 {} 项", items.len())
            } else {
                format!("{} selected", items.len())
            });
            render_selected_chips(&flow, &items, &sel, &rows_c, &upd, &pill, zh);
        })
    };

    populate_picker_sections(
        &list_box,
        snap,
        existing.map(|g| g.id.as_str()),
        &selected,
        &updating,
        &rows,
        &refresh_summary,
        zh,
    );
    refresh_summary();

    {
        let rows_c = Rc::clone(&rows);
        search.connect_search_changed(move |entry| {
            let needle = entry.text().trim().to_lowercase();
            for item in rows_c.borrow().iter() {
                let matched = needle.is_empty() || item.haystack.contains(&needle);
                item.row.set_visible(matched);
            }
        });
    }
    {
        let sel = Rc::clone(&selected);
        let rows_c = Rc::clone(&rows);
        let upd = Rc::clone(&updating);
        let refresh = Rc::clone(&refresh_summary);
        clear_btn.connect_clicked(move |_| {
            sel.borrow_mut().clear();
            upd.set(true);
            for item in rows_c.borrow().iter() {
                item.check.set_active(false);
            }
            upd.set(false);
            refresh();
        });
    }

    ExplicitPicker {
        container,
        selected,
    }
}

#[allow(clippy::too_many_arguments)]
fn populate_picker_sections(
    list_box: &gtk4::Box,
    snap: &ServiceWorkspaceSnapshot,
    editing_id: Option<&str>,
    selected: &Rc<RefCell<BTreeSet<MemberKey>>>,
    updating: &Rc<Cell<bool>>,
    rows: &Rc<RefCell<Vec<PickerRowRef>>>,
    refresh_summary: &Rc<dyn Fn()>,
    zh: bool,
) {
    let mut known_keys = HashSet::new();
    append_builtin_section(
        list_box,
        selected,
        updating,
        rows,
        refresh_summary,
        &mut known_keys,
        zh,
    );
    append_subpolicy_section(
        list_box,
        snap,
        editing_id,
        selected,
        updating,
        rows,
        refresh_summary,
        &mut known_keys,
        zh,
    );
    for source in &snap.node_sources {
        append_node_source_section(
            list_box,
            source,
            selected,
            updating,
            rows,
            refresh_summary,
            &mut known_keys,
            zh,
        );
    }
    append_orphan_saved_section(
        list_box,
        selected,
        updating,
        rows,
        refresh_summary,
        &known_keys,
        zh,
    );
}

fn render_selected_chips(
    flow: &gtk4::FlowBox,
    items: &[MemberKey],
    selected: &Rc<RefCell<BTreeSet<MemberKey>>>,
    rows: &Rc<RefCell<Vec<PickerRowRef>>>,
    updating: &Rc<Cell<bool>>,
    pill: &gtk4::Label,
    zh: bool,
) {
    while let Some(child) = flow.first_child() {
        flow.remove(&child);
    }
    flow.set_visible(!items.is_empty());
    for (sid, nname) in items {
        let display = format_member_chip_label(sid, nname, zh);
        let btn = gtk4::Button::with_label(&format!("{display} ×"));
        btn.add_css_class("manis-selected-tag");
        btn.set_cursor_from_name(Some("pointer"));
        let sel = Rc::clone(selected);
        let rows_c = Rc::clone(rows);
        let upd = Rc::clone(updating);
        let flow_c = flow.clone();
        let pill_c = pill.clone();
        let key = (sid.clone(), nname.clone());
        btn.connect_clicked(move |_| {
            sel.borrow_mut().remove(&key);
            upd.set(true);
            for item in rows_c.borrow().iter() {
                if item.source_id == key.0 && item.node_name == key.1 {
                    item.check.set_active(false);
                }
            }
            upd.set(false);
            let remaining: Vec<MemberKey> = sel.borrow().iter().cloned().collect();
            pill_c.set_text(&if zh {
                format!("已选 {} 项", remaining.len())
            } else {
                format!("{} selected", remaining.len())
            });
            render_selected_chips(&flow_c, &remaining, &sel, &rows_c, &upd, &pill_c, zh);
        });
        flow.insert(&btn, -1);
    }
}

fn append_builtin_section(
    parent: &gtk4::Box,
    selected: &Rc<RefCell<BTreeSet<MemberKey>>>,
    updating: &Rc<Cell<bool>>,
    rows: &Rc<RefCell<Vec<PickerRowRef>>>,
    refresh_summary: &Rc<dyn Fn()>,
    known: &mut HashSet<MemberKey>,
    zh: bool,
) {
    parent.append(&make_section_heading(
        tr(zh, "内置出口", "Built-in Exits"),
        None,
    ));
    let builtins = [
        (
            "DIRECT",
            tr(zh, "DIRECT · 直接连接", "DIRECT · Direct connection"),
        ),
        (
            "REJECT",
            tr(zh, "REJECT · 拦截拒绝", "REJECT · Block traffic"),
        ),
        (
            "PROXY",
            tr(
                zh,
                "全局所选节点 (PROXY) · 跟随首页选中出口",
                "Global Selection (PROXY) · Follow active exit",
            ),
        ),
    ];
    for (name, label) in builtins {
        let key = ("builtin".to_owned(), name.to_owned());
        known.insert(key.clone());
        append_picker_row(
            parent,
            key,
            label,
            None,
            None,
            None,
            None,
            zh,
            selected,
            updating,
            rows,
            refresh_summary,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn append_subpolicy_section(
    parent: &gtk4::Box,
    snap: &ServiceWorkspaceSnapshot,
    editing_id: Option<&str>,
    selected: &Rc<RefCell<BTreeSet<MemberKey>>>,
    updating: &Rc<Cell<bool>>,
    rows: &Rc<RefCell<Vec<PickerRowRef>>>,
    refresh_summary: &Rc<dyn Fn()>,
    known: &mut HashSet<MemberKey>,
    zh: bool,
) {
    let eligible: Vec<&ManagedPolicySummaryData> = snap
        .managed_policies
        .iter()
        .filter(|candidate| {
            editing_id != Some(candidate.id.as_str())
                && !would_create_cycle(editing_id, &candidate.id, &snap.managed_policies)
        })
        .collect();
    if eligible.is_empty() {
        return;
    }
    parent.append(&make_section_heading(
        tr(zh, "子策略组（嵌套路由）", "Sub-Policy Groups"),
        None,
    ));
    for group in eligible {
        let key = (format!("policy:{}", group.id), group.name.clone());
        known.insert(key.clone());
        let badge = if group.strategy == "latency" {
            tr(zh, "自动", "Auto")
        } else {
            tr(zh, "手动", "Manual")
        };
        append_picker_row(
            parent,
            key,
            &group.name,
            Some(badge),
            None,
            None,
            None,
            zh,
            selected,
            updating,
            rows,
            refresh_summary,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn append_node_source_section(
    parent: &gtk4::Box,
    source: &NodeSourceGroupData,
    selected: &Rc<RefCell<BTreeSet<MemberKey>>>,
    updating: &Rc<Cell<bool>>,
    rows: &Rc<RefCell<Vec<PickerRowRef>>>,
    refresh_summary: &Rc<dyn Fn()>,
    known: &mut HashSet<MemberKey>,
    zh: bool,
) {
    if source.nodes.is_empty() {
        return;
    }
    let source_keys: Vec<MemberKey> = source
        .nodes
        .iter()
        .map(|node| (source.id.clone(), node.name.clone()))
        .collect();

    let toggle_all = gtk4::Button::with_label(tr(zh, "全选/取消本组", "Toggle Source"));
    toggle_all.add_css_class("manis-secondary-btn");
    toggle_all.add_css_class("manis-btn-xs");
    {
        let sel = Rc::clone(selected);
        let rows_c = Rc::clone(rows);
        let upd = Rc::clone(updating);
        let refresh = Rc::clone(refresh_summary);
        let keys = source_keys.clone();
        toggle_all.connect_clicked(move |_| {
            let all_selected = {
                let cur = sel.borrow();
                keys.iter().all(|k| cur.contains(k))
            };
            {
                let mut cur = sel.borrow_mut();
                for k in &keys {
                    if all_selected {
                        cur.remove(k);
                    } else {
                        cur.insert(k.clone());
                    }
                }
            }
            upd.set(true);
            for item in rows_c.borrow().iter() {
                let k = (item.source_id.clone(), item.node_name.clone());
                if keys.contains(&k) {
                    item.check.set_active(!all_selected);
                }
            }
            upd.set(false);
            refresh();
        });
    }

    let heading_text = format!("{} ({})", source.name, source.nodes.len());
    parent.append(&make_section_heading(&heading_text, Some(&toggle_all)));

    for node in &source.nodes {
        let key = (source.id.clone(), node.name.clone());
        known.insert(key.clone());
        let region = (node.region != "--").then_some(node.region.as_str());
        append_picker_row(
            parent,
            key,
            &node.name,
            Some(&node.protocol),
            region,
            node.latency_ms,
            node.latency_measured_at_unix_secs,
            zh,
            selected,
            updating,
            rows,
            refresh_summary,
        );
    }
}

fn append_orphan_saved_section(
    parent: &gtk4::Box,
    selected: &Rc<RefCell<BTreeSet<MemberKey>>>,
    updating: &Rc<Cell<bool>>,
    rows: &Rc<RefCell<Vec<PickerRowRef>>>,
    refresh_summary: &Rc<dyn Fn()>,
    known: &HashSet<MemberKey>,
    zh: bool,
) {
    let orphans: Vec<MemberKey> = selected
        .borrow()
        .iter()
        .filter(|k| !known.contains(*k))
        .cloned()
        .collect();
    if orphans.is_empty() {
        return;
    }
    parent.append(&make_section_heading(
        tr(
            zh,
            "已保存成员（离线缓存未加载）",
            "Saved Members (Offline)",
        ),
        None,
    ));
    for key in orphans {
        let label = key.1.clone();
        append_picker_row(
            parent,
            key,
            &label,
            Some(tr(zh, "已保存", "Saved")),
            None,
            None,
            None,
            zh,
            selected,
            updating,
            rows,
            refresh_summary,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn append_picker_row(
    parent: &gtk4::Box,
    key: MemberKey,
    display_label: &str,
    tag: Option<&str>,
    region: Option<&str>,
    latency_ms: Option<u64>,
    latency_measured_at_unix_secs: Option<u64>,
    zh: bool,
    selected: &Rc<RefCell<BTreeSet<MemberKey>>>,
    updating: &Rc<Cell<bool>>,
    rows: &Rc<RefCell<Vec<PickerRowRef>>>,
    refresh_summary: &Rc<dyn Fn()>,
) {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    row.add_css_class("manis-picker-row");

    let is_checked = selected.borrow().contains(&key);
    let check = gtk4::CheckButton::builder().active(is_checked).build();
    check.set_valign(gtk4::Align::Center);
    row.append(&check);

    if let Some(code) = region {
        row.append(&make_region_badge(code));
    }

    let lbl = gtk4::Label::new(Some(display_label));
    lbl.set_halign(gtk4::Align::Start);
    lbl.set_hexpand(true);
    lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    lbl.add_css_class("manis-row-title");
    row.append(&lbl);

    if let Some(tag_text) = tag {
        row.append(&make_pill(tag_text, "manis-pill-muted"));
    }
    if latency_ms.is_some() {
        row.append(&make_latency_with_age(
            latency_ms,
            latency_measured_at_unix_secs,
            zh,
        ));
    }

    {
        let sel = Rc::clone(selected);
        let upd = Rc::clone(updating);
        let refresh = Rc::clone(refresh_summary);
        let key_c = key.clone();
        check.connect_toggled(move |btn| {
            if upd.get() {
                return;
            }
            if btn.is_active() {
                sel.borrow_mut().insert(key_c.clone());
            } else {
                sel.borrow_mut().remove(&key_c);
            }
            refresh();
        });
    }

    let gesture = gtk4::GestureClick::new();
    {
        let check_c = check.clone();
        gesture.connect_released(move |_, _, _, _| {
            check_c.set_active(!check_c.is_active());
        });
    }
    lbl.add_controller(gesture);

    let haystack = format!(
        "{} {} {}",
        display_label.to_lowercase(),
        key.1.to_lowercase(),
        region.unwrap_or("").to_lowercase()
    );
    rows.borrow_mut().push(PickerRowRef {
        source_id: key.0,
        node_name: key.1,
        haystack,
        row: row.clone(),
        check,
    });
    parent.append(&row);
}

#[allow(clippy::too_many_arguments)]
fn build_footer_bar(
    dialog: &adw::Dialog,
    existing: Option<&ManagedPolicySummaryData>,
    name_entry: &gtk4::Entry,
    latency_btn: &gtk4::ToggleButton,
    interval_entry: &gtk4::Entry,
    tolerance_entry: &gtk4::Entry,
    explicit_btn: &gtk4::ToggleButton,
    all_btn: &gtk4::ToggleButton,
    keyword_btn: &gtk4::ToggleButton,
    filter_entry: &gtk4::Entry,
    selected_members: &Rc<RefCell<BTreeSet<MemberKey>>>,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let footer = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    footer.set_margin_top(6);

    if let Some(group) = existing {
        let delete_btn = gtk4::Button::with_label(tr(zh, "删除策略组", "Delete Group"));
        delete_btn.add_css_class("manis-danger-btn");
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        let dlg = dialog.clone();
        let id = group.id.clone();
        delete_btn.connect_clicked(move |_| {
            let resp = rt
                .borrow()
                .dispatch(ServiceCommand::RemovePolicyGroup { id: id.clone() });
            show_result_toast(
                &toast,
                &resp,
                tr(zh, "已删除策略组", "Policy group deleted"),
            );
            if resp.ok {
                dlg.close();
                cb();
            }
        });
        footer.append(&delete_btn);
    }

    let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    footer.append(&spacer);

    let cancel_btn = gtk4::Button::with_label(tr(zh, "取消", "Cancel"));
    cancel_btn.add_css_class("manis-secondary-btn");
    {
        let dlg = dialog.clone();
        cancel_btn.connect_clicked(move |_| {
            dlg.close();
        });
    }
    footer.append(&cancel_btn);

    let save_btn = gtk4::Button::with_label(tr(zh, "保存", "Save"));
    save_btn.add_css_class("manis-primary-btn");
    wire_policy_save_button(
        &save_btn,
        dialog,
        existing.map(|g| g.id.clone()),
        name_entry,
        latency_btn,
        interval_entry,
        tolerance_entry,
        explicit_btn,
        all_btn,
        keyword_btn,
        filter_entry,
        selected_members,
        zh,
        runtime,
        toast_overlay,
        on_state_changed,
    );
    footer.append(&save_btn);
    footer
}

#[allow(clippy::too_many_arguments)]
fn wire_policy_save_button(
    save_btn: &gtk4::Button,
    dialog: &adw::Dialog,
    existing_id: Option<String>,
    name_entry: &gtk4::Entry,
    latency_btn: &gtk4::ToggleButton,
    interval_entry: &gtk4::Entry,
    tolerance_entry: &gtk4::Entry,
    explicit_btn: &gtk4::ToggleButton,
    all_btn: &gtk4::ToggleButton,
    keyword_btn: &gtk4::ToggleButton,
    filter_entry: &gtk4::Entry,
    selected_members: &Rc<RefCell<BTreeSet<MemberKey>>>,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let name_c = name_entry.clone();
    let lat_c = latency_btn.clone();
    let int_c = interval_entry.clone();
    let tol_c = tolerance_entry.clone();
    let exp_c = explicit_btn.clone();
    let all_c = all_btn.clone();
    let kw_c = keyword_btn.clone();
    let flt_c = filter_entry.clone();
    let sel_c = Rc::clone(selected_members);
    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    let dlg = dialog.clone();
    save_btn.connect_clicked(move |_| {
        let name = name_c.text().trim().to_owned();
        if name.is_empty() {
            toast.add_toast(make_toast(tr(
                zh,
                "请输入策略组名称",
                "Policy group name is required",
            )));
            return;
        }
        let is_latency = lat_c.is_active();
        let Some((test_interval_secs, switch_tolerance_ms)) =
            parse_latency_inputs(is_latency, &int_c, &tol_c, &toast, zh)
        else {
            return;
        };

        let Some((matcher_kind, name_filter, members)) =
            collect_matcher_submission(&exp_c, &all_c, &kw_c, &flt_c, &sel_c, &toast, zh)
        else {
            return;
        };

        let resp = rt.borrow().dispatch(ServiceCommand::UpsertPolicyGroup {
            id: existing_id.clone(),
            name,
            strategy: if is_latency { "latency" } else { "manual" }.to_owned(),
            icon: None,
            test_interval_secs,
            switch_tolerance_ms,
            matcher_kind: matcher_kind.to_owned(),
            name_filter,
            members,
        });
        show_result_toast(&toast, &resp, tr(zh, "已保存策略组", "Policy group saved"));
        if resp.ok {
            dlg.close();
            cb();
        }
    });
}

fn parse_latency_inputs(
    is_latency: bool,
    interval_entry: &gtk4::Entry,
    tolerance_entry: &gtk4::Entry,
    toast: &adw::ToastOverlay,
    zh: bool,
) -> Option<(Option<u32>, Option<u16>)> {
    if !is_latency {
        return Some((None, None));
    }
    let Ok(interval) = interval_entry.text().trim().parse::<u32>() else {
        toast.add_toast(make_toast(tr(
            zh,
            "测速间隔请输入 60–86400 的整数",
            "Enter an interval between 60 and 86400 seconds",
        )));
        return None;
    };
    let Ok(tolerance) = tolerance_entry.text().trim().parse::<u16>() else {
        toast.add_toast(make_toast(tr(
            zh,
            "切换容差请输入 0–5000 的整数",
            "Enter a tolerance between 0 and 5000 ms",
        )));
        return None;
    };
    Some((Some(interval), Some(tolerance)))
}

fn collect_matcher_submission(
    explicit_btn: &gtk4::ToggleButton,
    all_btn: &gtk4::ToggleButton,
    keyword_btn: &gtk4::ToggleButton,
    filter_entry: &gtk4::Entry,
    selected_members: &Rc<RefCell<BTreeSet<MemberKey>>>,
    toast: &adw::ToastOverlay,
    zh: bool,
) -> Option<(&'static str, Option<String>, Vec<PolicyMemberInput>)> {
    if explicit_btn.is_active() {
        let picked: Vec<PolicyMemberInput> = selected_members
            .borrow()
            .iter()
            .map(|(source_id, node_name)| PolicyMemberInput {
                source_id: source_id.clone(),
                node_name: node_name.clone(),
            })
            .collect();
        if picked.is_empty() {
            toast.add_toast(make_toast(tr(
                zh,
                "请至少勾选一个节点、子策略组或内置出口",
                "Select at least one node, sub-policy, or built-in exit",
            )));
            return None;
        }
        return Some(("explicit", None, picked));
    }
    if keyword_btn.is_active() {
        let kw = filter_entry.text().trim().to_owned();
        if kw.is_empty() {
            toast.add_toast(make_toast(tr(
                zh,
                "请输入节点名称筛选关键字",
                "Enter a keyword filter",
            )));
            return None;
        }
        return Some(("name_contains", Some(kw), Vec::new()));
    }
    let _ = all_btn.is_active();
    Some(("all", None, Vec::new()))
}

fn make_section_heading(title: &str, action: Option<&gtk4::Button>) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    row.set_margin_top(6);
    row.set_margin_bottom(2);
    let lbl = gtk4::Label::new(Some(title));
    lbl.set_halign(gtk4::Align::Start);
    lbl.set_hexpand(true);
    lbl.add_css_class("manis-caption");
    lbl.add_css_class("manis-picker-heading");
    row.append(&lbl);
    if let Some(btn) = action {
        row.append(btn);
    }
    row
}

fn initial_selected_members(existing: Option<&ManagedPolicySummaryData>) -> BTreeSet<MemberKey> {
    let Some(group) = existing else {
        return BTreeSet::new();
    };
    group
        .members
        .iter()
        .map(|m| {
            let source = if m.source_id.starts_with("source-") {
                format!("subscription:{}", m.source_id)
            } else if m.source_id.starts_with("saved-") {
                "saved".to_owned()
            } else {
                m.source_id.clone()
            };
            (source, m.node_name.clone())
        })
        .collect()
}

fn collect_all_node_names(snap: &ServiceWorkspaceSnapshot) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for source in &snap.node_sources {
        for node in &source.nodes {
            if seen.insert(node.name.clone()) {
                out.push(node.name.clone());
            }
        }
    }
    out
}

fn format_member_chip_label(source_id: &str, node_name: &str, zh: bool) -> String {
    if source_id == "builtin" && node_name == "PROXY" {
        return tr(zh, "全局所选节点", "Global").to_owned();
    }
    node_name.to_owned()
}

/// Returns `true` if adding `editing_id -> candidate_id` would create a cycle in `groups`.
fn would_create_cycle(
    editing_id: Option<&str>,
    candidate_id: &str,
    groups: &[ManagedPolicySummaryData],
) -> bool {
    let Some(target_id) = editing_id else {
        return false;
    };
    let mut stack = vec![candidate_id];
    let mut visited = HashSet::new();
    while let Some(current) = stack.pop() {
        if current == target_id {
            return true;
        }
        if !visited.insert(current) {
            continue;
        }
        if let Some(group) = groups.iter().find(|g| g.id == current) {
            for member in &group.members {
                if let Some(next_id) = member.source_id.strip_prefix("policy:") {
                    stack.push(next_id);
                }
            }
        }
    }
    false
}

fn show_result_toast(
    toast: &adw::ToastOverlay,
    resp: &manis_service::control_api::ControlResponse,
    ok_msg: &str,
) {
    if resp.ok {
        toast.add_toast(make_toast(ok_msg));
    } else if let Some(err) = resp.error.as_ref() {
        toast.add_toast(make_toast(&err.message));
    }
}

#[cfg(test)]
mod tests {
    use manis_service::service::{ManagedPolicySummaryData, PolicyMemberInput};

    use super::{initial_selected_members, would_create_cycle};

    #[test]
    fn cycle_detection_blocks_direct_and_transitive_loops() {
        let groups = vec![
            ManagedPolicySummaryData {
                id: "policy-a".to_owned(),
                name: "A".to_owned(),
                matcher_kind: "explicit".to_owned(),
                members: vec![PolicyMemberInput {
                    source_id: "policy:policy-b".to_owned(),
                    node_name: "B".to_owned(),
                }],
                ..ManagedPolicySummaryData::default()
            },
            ManagedPolicySummaryData {
                id: "policy-b".to_owned(),
                name: "B".to_owned(),
                matcher_kind: "explicit".to_owned(),
                members: vec![PolicyMemberInput {
                    source_id: "policy:policy-c".to_owned(),
                    node_name: "C".to_owned(),
                }],
                ..ManagedPolicySummaryData::default()
            },
            ManagedPolicySummaryData {
                id: "policy-c".to_owned(),
                name: "C".to_owned(),
                matcher_kind: "all".to_owned(),
                ..ManagedPolicySummaryData::default()
            },
        ];

        assert!(would_create_cycle(Some("policy-c"), "policy-a", &groups));
        assert!(would_create_cycle(Some("policy-c"), "policy-b", &groups));
        assert!(!would_create_cycle(Some("policy-a"), "policy-c", &groups));
        assert!(!would_create_cycle(None, "policy-a", &groups));
    }

    #[test]
    fn initial_selected_members_normalizes_source_ids() {
        let summary = ManagedPolicySummaryData {
            id: "policy-final".to_owned(),
            name: "Final".to_owned(),
            matcher_kind: "explicit".to_owned(),
            members: vec![
                PolicyMemberInput {
                    source_id: "source-1".to_owned(),
                    node_name: "HK-01".to_owned(),
                },
                PolicyMemberInput {
                    source_id: "saved-1".to_owned(),
                    node_name: "MyNode".to_owned(),
                },
                PolicyMemberInput {
                    source_id: "builtin".to_owned(),
                    node_name: "DIRECT".to_owned(),
                },
            ],
            ..ManagedPolicySummaryData::default()
        };
        let selected = initial_selected_members(Some(&summary));
        assert!(selected.contains(&("subscription:source-1".to_owned(), "HK-01".to_owned())));
        assert!(selected.contains(&("saved".to_owned(), "MyNode".to_owned())));
        assert!(selected.contains(&("builtin".to_owned(), "DIRECT".to_owned())));
    }
}
