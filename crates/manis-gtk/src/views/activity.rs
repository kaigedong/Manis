//! Workspace 3 — Network Activity: Non-destructive Live Connections (persistent live search,
//! 3-segment Route Truth Chain, target-selectable `+ Rule` dialog) and Traffic Ledger
//! (time-bucketed Cairo bar chart, node/app/rule/domain dimension switcher, share progress bars).

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use manis_service::control_api::{
    ConnectionsData, ConnectionsFilter, ControlRequest, TrafficData, TrafficParams,
};
use manis_service::service::{ManualRuleConditionInput, ServiceCommand};

use crate::model::{format_bytes, is_chinese_language, tr};
use crate::runtime::LinuxRuntime;
use crate::theme::active_cairo_palette;
use crate::views::{ViewWithTick, clear_box, make_pill, make_segmented_box};

/// Builds the Network Activity workspace and returns `(widget, on_state_changed, on_telemetry_tick)`.
pub fn build_activity_view(
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> ViewWithTick {
    let root = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(24)
        .margin_start(20)
        .margin_end(20)
        .build();

    let clamp = adw::Clamp::builder()
        .maximum_size(1060)
        .child(&root)
        .build();
    let scroller = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .child(&clamp)
        .vexpand(true)
        .build();

    let init_zh = runtime.borrow().is_chinese();
    let inner_stack = gtk4::Stack::builder()
        .transition_type(gtk4::StackTransitionType::None)
        .vhomogeneous(false)
        .hhomogeneous(false)
        .build();

    let (header_row, conn_tab_btn, traf_tab_btn) = build_activity_header(&inner_stack, init_zh);
    root.append(&header_row);
    root.append(&inner_stack);

    let query_text = Rc::new(RefCell::new(String::new()));
    let (conn_page, conn_search, conn_list_slot) = build_connections_page_skeleton(init_zh);
    inner_stack.add_named(&conn_page, Some("connections"));

    let traffic_page = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    inner_stack.add_named(&traffic_page, Some("traffic"));

    let (refresh_all, tick_refresh) = wire_activity_refreshers(
        runtime,
        toast_overlay,
        on_state_changed,
        &inner_stack,
        &conn_tab_btn,
        &traf_tab_btn,
        &conn_search,
        &conn_list_slot,
        &traffic_page,
        &query_text,
    );
    (scroller.upcast(), refresh_all, tick_refresh)
}

type ActivityRefreshers = (Rc<dyn Fn()>, Rc<dyn Fn()>);
type TrafficRenderKey = (u64, String, String, bool);

#[allow(clippy::too_many_arguments)]
fn wire_activity_refreshers(
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
    inner_stack: &gtk4::Stack,
    conn_tab_btn: &gtk4::ToggleButton,
    traf_tab_btn: &gtk4::ToggleButton,
    conn_search: &gtk4::SearchEntry,
    conn_list_slot: &gtk4::Box,
    traffic_page: &gtk4::Box,
    query_text: &Rc<RefCell<String>>,
) -> ActivityRefreshers {
    let traffic_range = Rc::new(RefCell::new("24h".to_owned()));
    let traffic_group_by = Rc::new(RefCell::new("node".to_owned()));
    let include_direct = Rc::new(RefCell::new(true));
    let last_conn_key: Rc<RefCell<Option<(u64, String)>>> = Rc::new(RefCell::new(None));
    let last_traf_key: Rc<RefCell<Option<TrafficRenderKey>>> = Rc::new(RefCell::new(None));

    let refresh_connections: Rc<dyn Fn()> = {
        let rt = Rc::clone(runtime);
        let q = Rc::clone(query_text);
        let slot = conn_list_slot.clone();
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        let cache = Rc::clone(&last_conn_key);
        Rc::new(move || {
            let snap = rt.borrow().snapshot();
            let query = q.borrow().clone();
            let key = (snap.revision, query.clone());
            if *cache.borrow() == Some(key.clone()) {
                return;
            }
            *cache.borrow_mut() = Some(key);
            let zh = is_chinese_language(&snap.language);
            populate_connections_list(&slot, &query, zh, &rt, &toast, &cb);
        })
    };

    let refresh_traffic: Rc<dyn Fn()> = {
        let rt = Rc::clone(runtime);
        let range = Rc::clone(&traffic_range);
        let by = Rc::clone(&traffic_group_by);
        let inc = Rc::clone(&include_direct);
        let page = traffic_page.clone();
        let cache = Rc::clone(&last_traf_key);
        Rc::new(move || {
            let snap = rt.borrow().snapshot();
            let key = (
                snap.revision,
                range.borrow().clone(),
                by.borrow().clone(),
                *inc.borrow(),
            );
            if *cache.borrow() == Some(key.clone()) {
                return;
            }
            *cache.borrow_mut() = Some(key);
            let zh = is_chinese_language(&snap.language);
            clear_box(&page);
            render_traffic_pane(&page, zh, &rt, &range, &by, &inc);
        })
    };

    {
        let q = Rc::clone(query_text);
        let r_conn = Rc::clone(&refresh_connections);
        conn_search.connect_search_changed(move |entry| {
            *q.borrow_mut() = entry.text().to_string();
            r_conn();
        });
    }
    {
        let r_traf = Rc::clone(&refresh_traffic);
        traf_tab_btn.connect_toggled(move |b| {
            if b.is_active() {
                r_traf();
            }
        });
    }

    let refresh_all: Rc<dyn Fn()> = {
        let rt = Rc::clone(runtime);
        let r_conn = Rc::clone(&refresh_connections);
        let r_traf = Rc::clone(&refresh_traffic);
        let stack_c = inner_stack.clone();
        let c_btn = conn_tab_btn.clone();
        let t_btn = traf_tab_btn.clone();
        let s_entry = conn_search.clone();
        Rc::new(move || {
            let zh = is_chinese_language(&rt.borrow().snapshot().language);
            c_btn.set_label(tr(zh, "实时连接", "Connections"));
            t_btn.set_label(tr(zh, "流量统计", "Traffic"));
            s_entry.set_placeholder_text(Some(tr(
                zh,
                "实时筛选域名、IP 或进程…",
                "Filter host, IP, or process…",
            )));
            if stack_c.visible_child_name().as_deref() == Some("traffic") {
                r_traf();
            } else {
                r_conn();
            }
        })
    };

    let tick_refresh: Rc<dyn Fn()> = {
        let stack_c = inner_stack.clone();
        let r_conn = Rc::clone(&refresh_connections);
        Rc::new(move || {
            if stack_c.visible_child_name().as_deref() != Some("traffic") {
                r_conn();
            }
        })
    };
    (refresh_all, tick_refresh)
}

fn build_activity_header(
    stack: &gtk4::Stack,
    zh: bool,
) -> (gtk4::Box, gtk4::ToggleButton, gtk4::ToggleButton) {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    let tabs = make_segmented_box();
    let conn_btn = gtk4::ToggleButton::with_label(tr(zh, "实时连接", "Connections"));
    conn_btn.set_active(true);
    let traf_btn = gtk4::ToggleButton::with_label(tr(zh, "流量统计", "Traffic"));
    traf_btn.set_group(Some(&conn_btn));
    {
        let s = stack.clone();
        conn_btn.connect_toggled(move |b| {
            if b.is_active() {
                s.set_visible_child_name("connections");
            }
        });
    }
    {
        let s = stack.clone();
        traf_btn.connect_toggled(move |b| {
            if b.is_active() {
                s.set_visible_child_name("traffic");
            }
        });
    }
    tabs.append(&conn_btn);
    tabs.append(&traf_btn);
    row.append(&tabs);
    (row, conn_btn, traf_btn)
}

fn build_connections_page_skeleton(zh: bool) -> (gtk4::Box, gtk4::SearchEntry, gtk4::Box) {
    let page = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    let search = gtk4::SearchEntry::builder()
        .placeholder_text(tr(
            zh,
            "实时筛选域名、IP 或进程…",
            "Filter host, IP, or process…",
        ))
        .build();
    let list_slot = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    page.append(&search);
    page.append(&list_slot);
    (page, search, list_slot)
}

fn populate_connections_list(
    slot: &gtk4::Box,
    filter_raw: &str,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    clear_box(slot);
    let filter_str = filter_raw.trim().to_owned();
    let resp = runtime
        .borrow()
        .dispatch(ServiceCommand::Control(ControlRequest::Connections(
            ConnectionsFilter {
                host: (!filter_str.is_empty()).then_some(filter_str),
                limit: Some(80),
                ..ConnectionsFilter::default()
            },
        )));
    let data: Option<ConnectionsData> = resp.data.and_then(|val| serde_json::from_value(val).ok());

    let Some(conns) = data.filter(|c| !c.connections.is_empty()) else {
        let empty = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        empty.add_css_class("manis-card");
        let t = gtk4::Label::new(Some(tr(zh, "当前无活跃连接", "No active connections")));
        t.set_halign(gtk4::Align::Start);
        t.add_css_class("manis-section-title");
        let sub = gtk4::Label::new(Some(tr(
            zh,
            "开启系统代理或 TUN 后，实时连接与三段式路由真值链将自动展示在此处。",
            "Connect System Proxy or TUN to inspect live flows and Route Truth Chains.",
        )));
        sub.set_halign(gtk4::Align::Start);
        sub.set_wrap(true);
        sub.add_css_class("manis-muted");
        empty.append(&t);
        empty.append(&sub);
        slot.append(&empty);
        return;
    };

    let policies: Vec<String> = {
        let snap = runtime.borrow().snapshot();
        let mut list = crate::views::rules::build_policy_targets(&snap);
        if list.is_empty() {
            list.push("DIRECT".to_owned());
        }
        list
    };

    for conn in conns.connections {
        let card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(5)
            .build();
        card.add_css_class("manis-rule-row");

        let top = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let host_lbl = gtk4::Label::new(Some(conn.host.as_deref().unwrap_or(&conn.target)));
        host_lbl.set_halign(gtk4::Align::Start);
        host_lbl.set_hexpand(true);
        host_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        host_lbl.add_css_class("manis-mono");
        host_lbl.add_css_class("manis-section-title");
        top.append(&host_lbl);

        if let Some(proc_name) = conn.process.as_deref().filter(|p| !p.is_empty()) {
            top.append(&make_pill(proc_name, "manis-pill-muted"));
        }
        let bytes_lbl = gtk4::Label::new(Some(&format!(
            "↓ {}  ↑ {}",
            format_bytes(conn.download_bytes),
            format_bytes(conn.upload_bytes),
        )));
        bytes_lbl.add_css_class("manis-mono");
        bytes_lbl.add_css_class("manis-caption");
        top.append(&bytes_lbl);
        card.append(&top);

        // 3-segment Route Truth Chain: [Rule] -> [Policy Group] -> [Exit Node]
        let bottom = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        let rule_label = conn.rule.as_deref().unwrap_or("MATCH");
        let policy_label = conn.chains.last().map_or("DIRECT", String::as_str);
        let exit_label = conn.exit.as_deref().unwrap_or(policy_label);

        bottom.append(&make_pill(rule_label, "manis-pill-accent"));
        let arrow1 = gtk4::Label::new(Some("->"));
        arrow1.add_css_class("manis-caption");
        bottom.append(&arrow1);
        bottom.append(&make_pill(policy_label, "manis-pill-route"));
        if exit_label != policy_label {
            let arrow2 = gtk4::Label::new(Some("->"));
            arrow2.add_css_class("manis-caption");
            bottom.append(&arrow2);
            bottom.append(&make_pill(exit_label, "manis-pill-ok"));
        }

        let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        bottom.append(&spacer);

        let add_btn = gtk4::Button::with_label(tr(zh, "+ 建规则", "+ Rule"));
        add_btn.add_css_class("manis-secondary-btn");
        add_btn.add_css_class("manis-btn-xs");
        let host = conn.host.clone().unwrap_or_else(|| conn.target.clone());
        let pols = policies.clone();
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        add_btn.connect_clicked(move |btn| {
            open_quick_rule_dialog(btn, &host, &pols, zh, &rt, &toast, &cb);
        });
        bottom.append(&add_btn);
        card.append(&bottom);
        slot.append(&card);
    }
}

fn open_quick_rule_dialog(
    parent: &impl IsA<gtk4::Widget>,
    host: &str,
    policies: &[String],
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let dialog = adw::Dialog::builder()
        .title(tr(zh, "为该域名快速创建规则", "Quick Rule for Host"))
        .content_width(420)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());

    let form = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(10)
        .margin_top(12)
        .margin_bottom(16)
        .margin_start(16)
        .margin_end(16)
        .build();
    form.add_css_class("manis-dialog-form");
    let host_entry = gtk4::Entry::builder().text(host).build();
    let pol_refs: Vec<&str> = policies.iter().map(String::as_str).collect();
    let target_dd = gtk4::DropDown::from_strings(&pol_refs);
    let save_btn = gtk4::Button::with_label(tr(zh, "保存规则", "Save Rule"));
    save_btn.add_css_class("manis-primary-btn");
    save_btn.set_halign(gtk4::Align::End);

    let policies_c = policies.to_vec();
    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    let dlg = dialog.clone();
    let entry_c = host_entry.clone();
    let dd_c = target_dd.clone();
    save_btn.connect_clicked(move |_| {
        let param = entry_c.text().trim().to_owned();
        if param.is_empty() {
            return;
        }
        let target = policies_c
            .get(dd_c.selected() as usize)
            .cloned()
            .unwrap_or_else(|| "DIRECT".to_owned());
        let resp = rt.borrow().dispatch(ServiceCommand::UpsertManualRule {
            index: None,
            conditions: vec![ManualRuleConditionInput {
                kind: "host-suffix".to_owned(),
                parameter: param.clone(),
            }],
            target: target.clone(),
            enabled: true,
        });
        if resp.ok {
            toast.add_toast(crate::views::make_toast(&format!("+ {param} -> {target}")));
            cb();
            dlg.close();
        } else if let Some(err) = resp.error {
            toast.add_toast(crate::views::make_toast(&err.message));
        }
    });

    form.append(&host_entry);
    form.append(&target_dd);
    form.append(&save_btn);
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.present(Some(parent));
}

fn render_traffic_pane(
    container: &gtk4::Box,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    traffic_range: &Rc<RefCell<String>>,
    traffic_group_by: &Rc<RefCell<String>>,
    include_direct: &Rc<RefCell<bool>>,
) {
    let current_range = traffic_range.borrow().clone();
    let current_by = traffic_group_by.borrow().clone();
    append_traffic_toolbar(
        container,
        zh,
        &current_range,
        &current_by,
        runtime,
        traffic_range,
        traffic_group_by,
        include_direct,
    );

    let resp = runtime
        .borrow()
        .dispatch(ServiceCommand::Control(ControlRequest::Traffic(
            TrafficParams {
                range: Some(current_range),
                group_by: Some(current_by),
                include_series: Some(true),
                include_direct: Some(*include_direct.borrow()),
                limit: Some(15),
                ..TrafficParams::default()
            },
        )));
    let data: Option<TrafficData> = resp.data.and_then(|v| serde_json::from_value(v).ok());

    if let Some(traffic) = data {
        append_traffic_chart_card(container, zh, &traffic);
        append_traffic_rankings(container, zh, &traffic);
    }
}

#[allow(clippy::too_many_arguments)]
fn append_traffic_toolbar(
    container: &gtk4::Box,
    zh: bool,
    current_range: &str,
    current_by: &str,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    traffic_range: &Rc<RefCell<String>>,
    traffic_group_by: &Rc<RefCell<String>>,
    include_direct: &Rc<RefCell<bool>>,
) {
    let toolbar = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);

    let ranges = make_segmented_box();
    ranges.add_css_class("manis-segmented-compact");
    let mut r_head: Option<gtk4::ToggleButton> = None;
    for (key, label) in [
        ("today", tr(zh, "今日", "Today")),
        ("24h", "24h"),
        ("7d", "7d"),
        ("30d", "30d"),
    ] {
        let btn = gtk4::ToggleButton::with_label(label);
        if let Some(ref h) = r_head {
            btn.set_group(Some(h));
        } else {
            r_head = Some(btn.clone());
        }
        btn.set_active(current_range == key);
        let page_c = container.clone();
        let rt_c = Rc::clone(runtime);
        let range_c = Rc::clone(traffic_range);
        let by_c = Rc::clone(traffic_group_by);
        let direct_c = Rc::clone(include_direct);
        btn.connect_toggled(move |b| {
            if b.is_active() && *range_c.borrow() != key {
                key.clone_into(&mut range_c.borrow_mut());
                clear_box(&page_c);
                render_traffic_pane(&page_c, zh, &rt_c, &range_c, &by_c, &direct_c);
            }
        });
        ranges.append(&btn);
    }
    toolbar.append(&ranges);

    let dims = make_segmented_box();
    dims.add_css_class("manis-segmented-compact");
    let mut d_head: Option<gtk4::ToggleButton> = None;
    for (key, label) in [
        ("node", tr(zh, "节点", "Node")),
        ("app", tr(zh, "应用", "App")),
        ("rule", tr(zh, "规则", "Rule")),
        ("domain", tr(zh, "域名", "Domain")),
    ] {
        let btn = gtk4::ToggleButton::with_label(label);
        if let Some(ref h) = d_head {
            btn.set_group(Some(h));
        } else {
            d_head = Some(btn.clone());
        }
        btn.set_active(current_by == key);
        let page_c = container.clone();
        let rt_c = Rc::clone(runtime);
        let range_c = Rc::clone(traffic_range);
        let by_c = Rc::clone(traffic_group_by);
        let direct_c = Rc::clone(include_direct);
        btn.connect_toggled(move |b| {
            if b.is_active() && *by_c.borrow() != key {
                key.clone_into(&mut by_c.borrow_mut());
                clear_box(&page_c);
                render_traffic_pane(&page_c, zh, &rt_c, &range_c, &by_c, &direct_c);
            }
        });
        dims.append(&btn);
    }
    toolbar.append(&dims);

    let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    toolbar.append(&spacer);

    let direct_check = gtk4::CheckButton::with_label(tr(zh, "含直连", "Include DIRECT"));
    direct_check.set_active(*include_direct.borrow());
    let page_c = container.clone();
    let rt_c = Rc::clone(runtime);
    let range_c = Rc::clone(traffic_range);
    let by_c = Rc::clone(traffic_group_by);
    let direct_c = Rc::clone(include_direct);
    direct_check.connect_toggled(move |btn| {
        *direct_c.borrow_mut() = btn.is_active();
        clear_box(&page_c);
        render_traffic_pane(&page_c, zh, &rt_c, &range_c, &by_c, &direct_c);
    });
    toolbar.append(&direct_check);
    container.append(&toolbar);
}

fn append_traffic_chart_card(container: &gtk4::Box, zh: bool, traffic: &TrafficData) {
    let card = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(12)
        .build();
    card.add_css_class("manis-card");

    let summary_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    for (title, val) in [
        (
            tr(zh, "总流量", "Total"),
            format_bytes(traffic.totals.total_bytes),
        ),
        (
            tr(zh, "代理流量", "Proxy"),
            format_bytes(traffic.totals.proxy_bytes),
        ),
        (
            tr(zh, "直连流量", "Direct"),
            format_bytes(traffic.totals.direct_bytes),
        ),
        (
            tr(zh, "累计连接", "Sessions"),
            traffic.totals.connections.to_string(),
        ),
    ] {
        let tile = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .build();
        tile.add_css_class("manis-kpi-tile");
        let l = gtk4::Label::new(Some(title));
        l.set_halign(gtk4::Align::Start);
        l.add_css_class("manis-caption");
        let v = gtk4::Label::new(Some(&val));
        v.set_halign(gtk4::Align::Start);
        v.add_css_class("manis-kpi-value");
        v.add_css_class("manis-mono");
        tile.append(&l);
        tile.append(&v);
        summary_row.append(&tile);
    }
    card.append(&summary_row);

    let chart = gtk4::DrawingArea::builder()
        .content_height(104)
        .hexpand(true)
        .build();
    let series_values: Vec<u64> = traffic.series.iter().map(|p| p.total_bytes).collect();
    chart.set_draw_func(move |_area, cr, width, height| {
        let w = f64::from(width.max(1));
        let h = f64::from(height.max(1));
        let pal = active_cairo_palette();
        if series_values.is_empty() {
            return;
        }
        let peak = series_values.iter().copied().max().unwrap_or(1).max(1);
        #[allow(clippy::cast_precision_loss)]
        let bar_w = (w / series_values.len() as f64).max(4.0);
        cr.set_source_rgba(pal.download.0, pal.download.1, pal.download.2, 0.85);
        for (idx, bytes) in series_values.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let ratio = (*bytes as f64 / peak as f64).clamp(0.0, 1.0);
            let bh = (ratio * (h - 8.0)).max(2.0);
            #[allow(clippy::cast_precision_loss)]
            let x = idx as f64 * bar_w + 1.5;
            cr.rectangle(x, h - bh - 2.0, (bar_w - 3.0).max(2.0), bh);
            let _ = cr.fill();
        }
    });
    card.append(&chart);
    container.append(&card);
}

fn append_traffic_rankings(container: &gtk4::Box, zh: bool, traffic: &TrafficData) {
    let card = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(10)
        .build();
    card.add_css_class("manis-card");

    let heading = gtk4::Label::new(Some(tr(zh, "流量排行", "Top Traffic Breakdown")));
    heading.set_halign(gtk4::Align::Start);
    heading.add_css_class("manis-section-title");
    card.append(&heading);

    if traffic.rankings.is_empty() {
        let empty = gtk4::Label::new(Some(tr(zh, "暂无流量记录", "No traffic recorded yet")));
        empty.set_halign(gtk4::Align::Start);
        empty.add_css_class("manis-muted");
        card.append(&empty);
    } else {
        for item in &traffic.rankings {
            let row = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
            let top = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            let name = gtk4::Label::new(Some(&item.key));
            name.set_halign(gtk4::Align::Start);
            name.set_hexpand(true);
            name.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            top.append(&name);

            let bytes_lbl = gtk4::Label::new(Some(&format_bytes(item.total_bytes)));
            bytes_lbl.add_css_class("manis-mono");
            bytes_lbl.add_css_class("manis-caption");
            top.append(&bytes_lbl);
            row.append(&top);

            let bar = gtk4::ProgressBar::new();
            bar.add_css_class("manis-share-bar");
            bar.set_fraction((f64::from(item.share_bps) / 10_000.0).clamp(0.02, 1.0));
            row.append(&bar);
            card.append(&row);
        }
    }
    container.append(&card);
}
