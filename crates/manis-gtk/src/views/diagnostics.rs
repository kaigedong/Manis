//! Workspace 4 — Diagnostics Center: Persistent 4-tab workbench (`Explain`, live `DNS` with
//! Fake-IP detection, split-routing `Audit`, and filterable redacted `Logs`). Never resets user
//! inputs or results on background telemetry ticks.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use manis_service::control_api::protocol::ExplainData;
use manis_service::control_api::{
    AuditRoutesData, AuditRoutesParams, ControlRequest, DnsQueryData, DnsQueryParams,
    ExplainParams, LogsData, LogsFilter,
};
use manis_service::service::ServiceCommand;

use crate::model::tr;
use crate::runtime::LinuxRuntime;
use crate::views::{clear_box, make_pill, make_segmented_box};

/// Builds the persistent 4-tab Diagnostics Center and returns its root widget plus refresh closure.
pub fn build_diagnostics_view(
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
) -> (gtk4::ScrolledWindow, Rc<dyn Fn()>) {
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

    let explain_page = build_explain_pane(init_zh, runtime, toast_overlay);
    let dns_page = build_dns_pane(init_zh, runtime, toast_overlay);
    let (audit_page, refresh_audit) = build_audit_pane(init_zh, runtime);
    let (logs_page, refresh_logs) = build_logs_pane(init_zh, runtime, toast_overlay);

    inner_stack.add_named(&explain_page, Some("explain"));
    inner_stack.add_named(&dns_page, Some("dns"));
    inner_stack.add_named(&audit_page, Some("audit"));
    inner_stack.add_named(&logs_page, Some("logs"));

    let last_audit_rev = Rc::new(Cell::new(u64::MAX));
    let last_logs_rev = Rc::new(Cell::new(u64::MAX));

    let refresh_visible: Rc<dyn Fn()> = {
        let rt = Rc::clone(runtime);
        let stack_c = inner_stack.clone();
        let audit_rev = Rc::clone(&last_audit_rev);
        let logs_rev = Rc::clone(&last_logs_rev);
        Rc::new(move || {
            let rev = rt.borrow().snapshot().revision;
            match stack_c.visible_child_name().as_deref() {
                Some("audit") if audit_rev.get() != rev => {
                    audit_rev.set(rev);
                    refresh_audit();
                }
                Some("logs") if logs_rev.get() != rev => {
                    logs_rev.set(rev);
                    refresh_logs();
                }
                _ => {}
            }
        })
    };

    let tab_bar = make_segmented_box();
    let mut head: Option<gtk4::ToggleButton> = None;
    for (idx, (id, label)) in [
        ("explain", tr(init_zh, "路由解释", "Explain")),
        ("dns", "DNS"),
        ("audit", tr(init_zh, "分流审计", "Audit")),
        ("logs", tr(init_zh, "脱敏日志", "Logs")),
    ]
    .into_iter()
    .enumerate()
    {
        let btn = gtk4::ToggleButton::with_label(label);
        if let Some(ref h) = head {
            btn.set_group(Some(h));
        } else {
            head = Some(btn.clone());
        }
        btn.set_active(idx == 0);
        let s = inner_stack.clone();
        let refresh_c = Rc::clone(&refresh_visible);
        btn.connect_toggled(move |b| {
            if b.is_active() {
                s.set_visible_child_name(id);
                refresh_c();
            }
        });
        tab_bar.append(&btn);
    }

    let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    header.append(&tab_bar);
    root.append(&header);
    root.append(&inner_stack);

    (scroller, refresh_visible)
}

fn build_explain_pane(
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
) -> gtk4::Box {
    let page = gtk4::Box::new(gtk4::Orientation::Vertical, 12);

    let query_card = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    query_card.add_css_class("manis-card");

    let caption = gtk4::Label::new(Some(tr(
        zh,
        "输入任意域名或 IP，按真实规则管线自上而下演算命中规则与最终出口",
        "Trace any host or IP top-to-bottom across manual, local, and remote rules",
    )));
    caption.set_halign(gtk4::Align::Start);
    caption.add_css_class("manis-muted");
    query_card.append(&caption);

    let input_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let target_entry = gtk4::Entry::builder()
        .hexpand(true)
        .placeholder_text(tr(
            zh,
            "目标域名或 IP，例如 api.openai.com",
            "Host or IP, e.g. api.openai.com",
        ))
        .build();
    let proc_entry = gtk4::Entry::builder()
        .width_request(180)
        .placeholder_text(tr(zh, "进程名（可选）", "Process (optional)"))
        .build();
    let run_btn = gtk4::Button::with_label(tr(zh, "解析链路", "Explain"));
    run_btn.add_css_class("manis-primary-btn");
    input_row.append(&target_entry);
    input_row.append(&proc_entry);
    input_row.append(&run_btn);
    query_card.append(&input_row);
    page.append(&query_card);

    let result_slot = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    page.append(&result_slot);

    let execute: Rc<dyn Fn()> = {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let out = result_slot.clone();
        let target_c = target_entry.clone();
        let proc_c = proc_entry.clone();
        Rc::new(move || {
            let target = target_c.text().trim().to_owned();
            if target.is_empty() {
                toast.add_toast(crate::views::make_toast(tr(
                    zh,
                    "请输入域名或 IP",
                    "Enter a host or IP",
                )));
                return;
            }
            let proc_val = proc_c.text().trim().to_owned();
            let resp = rt
                .borrow()
                .dispatch(ServiceCommand::Control(ControlRequest::Explain(
                    ExplainParams {
                        target,
                        process: (!proc_val.is_empty()).then_some(proc_val),
                        process_path: None,
                        port: None,
                    },
                )));
            clear_box(&out);
            if let Some(val) = resp.data
                && let Ok(explain) = serde_json::from_value::<ExplainData>(val)
            {
                out.append(&build_explain_result_card(&explain, zh));
            } else if let Some(err) = resp.error {
                toast.add_toast(crate::views::make_toast(&err.message));
            }
        })
    };

    {
        let exec = Rc::clone(&execute);
        run_btn.connect_clicked(move |_| exec());
    }
    {
        let exec = Rc::clone(&execute);
        target_entry.connect_activate(move |_| exec());
    }

    page
}

fn build_explain_result_card(explain: &ExplainData, zh: bool) -> gtk4::Box {
    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    card.add_css_class("manis-card");

    let top = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let tgt = gtk4::Label::new(Some(&explain.target));
    tgt.set_halign(gtk4::Align::Start);
    tgt.set_hexpand(true);
    tgt.add_css_class("manis-mono");
    tgt.add_css_class("manis-section-title");
    top.append(&tgt);
    top.append(&make_pill(
        &explain.routing_mode.to_uppercase(),
        "manis-pill-accent",
    ));
    card.append(&top);

    let chain_str = if explain.policy_chain.is_empty() {
        explain.target_policy.clone()
    } else {
        explain.policy_chain.join(" -> ")
    };
    let exit_str = explain
        .resolved_exit
        .as_deref()
        .unwrap_or(&explain.target_policy);

    for (num, label, val, pill_cls) in [
        (
            "01",
            tr(zh, "命中来源", "Source"),
            explain.matched_source.as_str(),
            "manis-pill-muted",
        ),
        (
            "02",
            tr(zh, "匹配规则", "Matched Rule"),
            explain.matched_rule.as_str(),
            "manis-pill-accent",
        ),
        (
            "03",
            tr(zh, "策略链路", "Policy Chain"),
            chain_str.as_str(),
            "manis-pill-route",
        ),
        (
            "04",
            tr(zh, "最终出口", "Resolved Exit"),
            exit_str,
            "manis-pill-ok",
        ),
    ] {
        let step_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        step_row.add_css_class("manis-subtle-panel");
        let n = gtk4::Label::new(Some(num));
        n.add_css_class("manis-step-badge");
        n.add_css_class("manis-mono");
        let l = gtk4::Label::new(Some(label));
        l.set_width_chars(10);
        l.set_xalign(0.0);
        l.add_css_class("manis-muted");
        let v = make_pill(val, pill_cls);
        v.add_css_class("manis-mono");
        step_row.append(&n);
        step_row.append(&l);
        step_row.append(&v);
        card.append(&step_row);
    }

    if let Some(note) = &explain.note {
        let note_lbl = gtk4::Label::new(Some(note));
        note_lbl.set_halign(gtk4::Align::Start);
        note_lbl.set_wrap(true);
        note_lbl.add_css_class("manis-caption");
        card.append(&note_lbl);
    }
    card
}

fn build_dns_pane(
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
) -> gtk4::Box {
    let page = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    let query_card = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    query_card.add_css_class("manis-card");

    let input_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let host_entry = gtk4::Entry::builder()
        .hexpand(true)
        .placeholder_text(tr(
            zh,
            "查询域名，例如 github.com",
            "Query host, e.g. github.com",
        ))
        .build();
    let types = ["A", "AAAA", "HTTPS", "CNAME"];
    let type_dd = gtk4::DropDown::from_strings(&types);
    let query_btn = gtk4::Button::with_label(tr(zh, "查询 DNS", "Query DNS"));
    query_btn.add_css_class("manis-primary-btn");
    input_row.append(&host_entry);
    input_row.append(&type_dd);
    input_row.append(&query_btn);
    query_card.append(&input_row);
    page.append(&query_card);

    let result_slot = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    page.append(&result_slot);

    let execute: Rc<dyn Fn()> = {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let out = result_slot.clone();
        let host_c = host_entry.clone();
        let dd_c = type_dd.clone();
        Rc::new(move || {
            let host = host_c.text().trim().to_owned();
            if host.is_empty() {
                return;
            }
            let rtype = types
                .get(dd_c.selected() as usize)
                .copied()
                .unwrap_or("A")
                .to_owned();
            let resp = rt
                .borrow()
                .dispatch(ServiceCommand::Control(ControlRequest::DnsQuery(
                    DnsQueryParams {
                        host,
                        record_type: Some(rtype),
                    },
                )));
            clear_box(&out);
            if let Some(val) = resp.data
                && let Ok(dns) = serde_json::from_value::<DnsQueryData>(val)
            {
                out.append(&build_dns_result_card(&dns, zh));
            } else if let Some(err) = resp.error {
                toast.add_toast(crate::views::make_toast(&err.message));
            }
        })
    };

    {
        let exec = Rc::clone(&execute);
        query_btn.connect_clicked(move |_| exec());
    }
    {
        let exec = Rc::clone(&execute);
        host_entry.connect_activate(move |_| exec());
    }

    page
}

fn build_dns_result_card(dns: &DnsQueryData, zh: bool) -> gtk4::Box {
    let res = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    res.add_css_class("manis-card");
    let top = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let title = gtk4::Label::new(Some(&format!("{} ({})", dns.host, dns.record_type)));
    title.set_hexpand(true);
    title.set_halign(gtk4::Align::Start);
    title.add_css_class("manis-mono");
    title.add_css_class("manis-section-title");
    top.append(&title);
    top.append(&make_pill(
        if dns.contains_fake_ip {
            "FAKE-IP 198.18.0.0/15"
        } else {
            tr(zh, "真实解析", "REAL IP")
        },
        if dns.contains_fake_ip {
            "manis-pill-warn"
        } else {
            "manis-pill-ok"
        },
    ));
    res.append(&top);

    for ans in &dns.answers {
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        row.add_css_class("manis-subtle-panel");
        let val_lbl = gtk4::Label::new(Some(&ans.data));
        val_lbl.set_hexpand(true);
        val_lbl.set_halign(gtk4::Align::Start);
        val_lbl.set_selectable(true);
        val_lbl.add_css_class("manis-mono");
        let ttl_lbl = gtk4::Label::new(Some(&format!("TTL {}s", ans.ttl)));
        ttl_lbl.add_css_class("manis-mono");
        ttl_lbl.add_css_class("manis-caption");
        row.append(&val_lbl);
        row.append(&ttl_lbl);
        res.append(&row);
    }
    res
}

fn build_audit_pane(zh: bool, runtime: &Rc<RefCell<LinuxRuntime>>) -> (gtk4::Box, Rc<dyn Fn()>) {
    let page = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    let slot = gtk4::Box::new(gtk4::Orientation::Vertical, 10);

    let bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let title = gtk4::Label::new(Some(tr(
        zh,
        "分流冲突与 DIRECT 泄漏审计",
        "Split-Routing & DIRECT Leak Audit",
    )));
    title.set_halign(gtk4::Align::Start);
    title.set_hexpand(true);
    title.add_css_class("manis-section-title");
    let rerun_btn = gtk4::Button::with_label(tr(zh, "重新扫描", "Rescan"));
    rerun_btn.add_css_class("manis-secondary-btn");
    bar.append(&title);
    bar.append(&rerun_btn);
    page.append(&bar);
    page.append(&slot);

    let refresh: Rc<dyn Fn()> = {
        let rt = Rc::clone(runtime);
        let slot_c = slot.clone();
        Rc::new(move || {
            clear_box(&slot_c);
            let resp = rt
                .borrow()
                .dispatch(ServiceCommand::Control(ControlRequest::AuditRoutes(
                    AuditRoutesParams::default(),
                )));
            let data: Option<AuditRoutesData> =
                resp.data.and_then(|v| serde_json::from_value(v).ok());

            let card = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
            card.add_css_class("manis-grouped-card");
            if let Some(audit) = data {
                if audit.warnings.is_empty() {
                    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
                    row.add_css_class("manis-policy-row");
                    let info = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
                    info.set_hexpand(true);
                    let t = gtk4::Label::new(Some(tr(
                        zh,
                        "未发现分流异常或直连泄漏",
                        "No split-routing leaks detected",
                    )));
                    t.set_halign(gtk4::Align::Start);
                    t.add_css_class("manis-row-title");
                    let sub = gtk4::Label::new(Some(&format!(
                        "{} {}",
                        audit.total_observations,
                        tr(zh, "条观测记录", "observations scanned")
                    )));
                    sub.set_halign(gtk4::Align::Start);
                    sub.add_css_class("manis-caption");
                    info.append(&t);
                    info.append(&sub);
                    row.append(&info);
                    row.append(&make_pill(tr(zh, "正常", "Clean"), "manis-pill-ok"));
                    card.append(&row);
                } else {
                    for (idx, warn) in audit.warnings.into_iter().enumerate() {
                        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
                        row.add_css_class("manis-policy-row");
                        if idx > 0 {
                            row.add_css_class("manis-policy-row-divider");
                        }
                        let info = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
                        info.set_hexpand(true);
                        let t = gtk4::Label::new(Some(&format!(
                            "{} · {}",
                            warn.domain_family, warn.process
                        )));
                        t.set_halign(gtk4::Align::Start);
                        t.add_css_class("manis-row-title");
                        let sub = gtk4::Label::new(Some(&warn.detail));
                        sub.set_halign(gtk4::Align::Start);
                        sub.set_wrap(true);
                        sub.add_css_class("manis-caption");
                        info.append(&t);
                        info.append(&sub);
                        row.append(&info);
                        row.append(&make_pill(&warn.exits.join(" / "), "manis-pill-warn"));
                        card.append(&row);
                    }
                }
            }
            slot_c.append(&card);
        })
    };

    {
        let r = Rc::clone(&refresh);
        rerun_btn.connect_clicked(move |_| r());
    }

    (page, refresh)
}

fn build_logs_pane(
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
) -> (gtk4::Box, Rc<dyn Fn()>) {
    let page = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    let level_filter = Rc::new(RefCell::new("all".to_owned()));
    let slot = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    let last_dump = Rc::new(RefCell::new(String::new()));

    let refresh_slot: crate::views::RefreshSlot = Rc::new(RefCell::new(None));
    let bar = build_logs_toolbar(zh, &level_filter, &refresh_slot, &last_dump, toast_overlay);
    page.append(&bar);
    page.append(&slot);

    let refresh: Rc<dyn Fn()> = {
        let rt = Rc::clone(runtime);
        let lf = Rc::clone(&level_filter);
        let slot_c = slot.clone();
        let dump_c = Rc::clone(&last_dump);
        Rc::new(move || {
            clear_box(&slot_c);
            let lvl = lf.borrow().clone();
            let resp = rt
                .borrow()
                .dispatch(ServiceCommand::Control(ControlRequest::Logs(LogsFilter {
                    level: (lvl != "all").then_some(lvl),
                    limit: Some(100),
                    ..LogsFilter::default()
                })));
            let data: Option<LogsData> = resp.data.and_then(|v| serde_json::from_value(v).ok());

            let dump = data
                .as_ref()
                .map(|d| {
                    d.entries
                        .iter()
                        .map(|e| format!("[{}] [{}] {}", e.source, e.level, e.message))
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            *dump_c.borrow_mut() = dump;

            let card = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
            card.add_css_class("manis-grouped-card");
            match data {
                Some(logs) if !logs.entries.is_empty() => {
                    for (idx, entry) in logs.entries.into_iter().take(60).enumerate() {
                        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
                        row.add_css_class("manis-policy-row");
                        if idx > 0 {
                            row.add_css_class("manis-policy-row-divider");
                        }
                        let lvl_cls = match entry.level.as_str() {
                            "error" => "manis-pill-err",
                            "warning" | "warn" => "manis-pill-warn",
                            _ => "manis-pill-muted",
                        };
                        let lvl = make_pill(&entry.level.to_uppercase(), lvl_cls);
                        lvl.add_css_class("manis-mono");
                        row.append(&lvl);

                        let msg = gtk4::Label::new(Some(&entry.message));
                        msg.set_halign(gtk4::Align::Start);
                        msg.set_hexpand(true);
                        msg.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                        msg.add_css_class("manis-mono");
                        msg.add_css_class("manis-muted");
                        row.append(&msg);

                        if let Some(exit) = entry.exit {
                            row.append(&make_pill(&exit, "manis-pill-route"));
                        }
                        card.append(&row);
                    }
                }
                _ => {
                    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
                    row.add_css_class("manis-policy-row");
                    let empty = gtk4::Label::new(Some(tr(
                        zh,
                        "暂无日志条目",
                        "No log entries buffered yet",
                    )));
                    empty.set_halign(gtk4::Align::Start);
                    empty.add_css_class("manis-muted");
                    row.append(&empty);
                    card.append(&row);
                }
            }
            slot_c.append(&card);
        })
    };

    *refresh_slot.borrow_mut() = Some(Rc::clone(&refresh));
    (page, refresh)
}

fn build_logs_toolbar(
    zh: bool,
    level_filter: &Rc<RefCell<String>>,
    refresh_slot: &crate::views::RefreshSlot,
    last_dump: &Rc<RefCell<String>>,
    toast_overlay: &adw::ToastOverlay,
) -> gtk4::Box {
    let bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let levels = make_segmented_box();
    levels.add_css_class("manis-segmented-compact");
    let mut head: Option<gtk4::ToggleButton> = None;
    for (idx, (key, label)) in [
        ("all", tr(zh, "全部", "All")),
        ("info", "INFO"),
        ("warning", "WARN"),
        ("error", "ERROR"),
    ]
    .into_iter()
    .enumerate()
    {
        let btn = gtk4::ToggleButton::with_label(label);
        if let Some(ref h) = head {
            btn.set_group(Some(h));
        } else {
            head = Some(btn.clone());
        }
        btn.set_active(idx == 0);
        let lf = Rc::clone(level_filter);
        let rslot = Rc::clone(refresh_slot);
        btn.connect_toggled(move |b| {
            if b.is_active() {
                key.clone_into(&mut lf.borrow_mut());
                if let Some(cb) = rslot.borrow().as_ref() {
                    cb();
                }
            }
        });
        levels.append(&btn);
    }
    bar.append(&levels);

    let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    bar.append(&spacer);

    let refresh_btn = gtk4::Button::with_label(tr(zh, "刷新", "Refresh"));
    refresh_btn.add_css_class("manis-secondary-btn");
    {
        let rslot = Rc::clone(refresh_slot);
        refresh_btn.connect_clicked(move |_| {
            if let Some(cb) = rslot.borrow().as_ref() {
                cb();
            }
        });
    }
    let copy_btn = gtk4::Button::with_label(tr(zh, "复制脱敏日志", "Copy Logs"));
    copy_btn.add_css_class("manis-secondary-btn");
    {
        let dump_c = Rc::clone(last_dump);
        let toast = toast_overlay.clone();
        copy_btn.connect_clicked(move |_| {
            if let Some(display) = gtk4::gdk::Display::default() {
                display.clipboard().set_text(&dump_c.borrow());
                toast.add_toast(crate::views::make_toast(tr(
                    zh,
                    "已复制脱敏日志",
                    "Redacted logs copied",
                )));
            }
        });
    }
    bar.append(&refresh_btn);
    bar.append(&copy_btn);
    bar
}
