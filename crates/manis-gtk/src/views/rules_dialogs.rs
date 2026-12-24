//! Native dialogs for Routing Rules: Add Manual Rule (1–4 AND conditions), Add/Edit Local Rule
//! Group, and Add Remote Rule Source (also reused by Settings).

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use manis_service::control_api::protocol::LocalRuleGroupData;
use manis_service::service::{LocalRuleItemInput, ManualRuleConditionInput, ServiceCommand};

use crate::model::tr;
use crate::runtime::LinuxRuntime;

const CONDITION_KINDS: [&str; 6] = [
    "host-suffix",
    "host",
    "host-keyword",
    "ip-cidr",
    "process-name",
    "dst-port",
];

/// Opens the Add Remote QX/Clash Rule Source dialog.
pub fn open_remote_source_dialog(
    parent: &impl IsA<gtk4::Widget>,
    zh: bool,
    policies: &[String],
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let dialog = adw::Dialog::builder()
        .title(tr(zh, "添加远程规则源", "Add Remote Rule Source"))
        .content_width(480)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());

    let form = build_dialog_form();
    let name_entry = gtk4::Entry::builder()
        .placeholder_text(tr(zh, "规则集名称，例如 AI 服务", "Name, e.g. AI Services"))
        .build();
    let url_entry = gtk4::Entry::builder()
        .placeholder_text("https://raw.githubusercontent.com/.../rules.list")
        .build();

    let policy_strs: Vec<&str> = policies.iter().map(String::as_str).collect();
    let target_dd = gtk4::DropDown::from_strings(&policy_strs);
    let save_btn = gtk4::Button::with_label(tr(zh, "保存远程规则源", "Save Remote Source"));
    save_btn.add_css_class("manis-primary-btn");
    save_btn.set_halign(gtk4::Align::End);

    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        let dlg = dialog.clone();
        let pols = policies.to_vec();
        let n_c = name_entry.clone();
        let u_c = url_entry.clone();
        let dd_c = target_dd.clone();
        save_btn.connect_clicked(move |_| {
            let name = n_c.text().trim().to_owned();
            let url = u_c.text().trim().to_owned();
            if name.is_empty() || url.is_empty() {
                toast.add_toast(crate::views::make_toast(tr(
                    zh,
                    "请填写规则集名称与 HTTPS 链接",
                    "Enter both name and HTTPS URL",
                )));
                return;
            }
            let target_policy = pols
                .get(dd_c.selected() as usize)
                .cloned()
                .unwrap_or_else(|| "DIRECT".to_owned());
            let resp = rt
                .borrow()
                .dispatch(ServiceCommand::UpsertRemoteRuleSource {
                    id: None,
                    name,
                    url,
                    target_policy,
                    enabled: true,
                    content: None,
                });
            show_result_and_close(
                &resp,
                &toast,
                &cb,
                &dlg,
                tr(zh, "远程规则源已保存", "Remote rule source saved"),
            );
        });
    }

    form.append(&name_entry);
    form.append(&url_entry);
    form.append(&target_dd);
    form.append(&save_btn);
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.present(Some(parent));
}

/// Opens the Add Manual Rule dialog supporting 1 to 4 `AND`-combined conditions.
pub fn open_manual_rule_dialog(
    parent: &impl IsA<gtk4::Widget>,
    zh: bool,
    policies: &[String],
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let dialog = adw::Dialog::builder()
        .title(tr(zh, "添加手动规则", "Add Manual Rule"))
        .content_width(540)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());

    let form = build_dialog_form();
    let hint = gtk4::Label::new(Some(tr(
        zh,
        "支持单条件或 2–4 条 AND 组合条件（例如域名后缀 + 端口 / 进程名）。",
        "Supports single condition or 2–4 AND conditions (e.g. host-suffix + port / process).",
    )));
    hint.set_halign(gtk4::Align::Start);
    hint.set_wrap(true);
    hint.add_css_class("manis-caption");
    form.append(&hint);

    let rows_box = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    let rows_state: Rc<RefCell<Vec<(gtk4::DropDown, gtk4::Entry)>>> =
        Rc::new(RefCell::new(Vec::new()));
    append_condition_row(&rows_box, &rows_state, zh);
    form.append(&rows_box);

    let add_cond_btn = gtk4::Button::with_label(tr(zh, "+ 追加 AND 条件", "+ Add AND Condition"));
    add_cond_btn.add_css_class("manis-secondary-btn");
    add_cond_btn.add_css_class("manis-btn-xs");
    add_cond_btn.set_halign(gtk4::Align::Start);
    {
        let rb = rows_box.clone();
        let rs = Rc::clone(&rows_state);
        add_cond_btn.connect_clicked(move |btn| {
            if rs.borrow().len() < 4 {
                append_condition_row(&rb, &rs, zh);
            }
            if rs.borrow().len() >= 4 {
                btn.set_sensitive(false);
            }
        });
    }
    form.append(&add_cond_btn);

    let policy_strs: Vec<&str> = policies.iter().map(String::as_str).collect();
    let target_dd = gtk4::DropDown::from_strings(&policy_strs);
    form.append(&target_dd);

    let save_btn = gtk4::Button::with_label(tr(zh, "保存规则", "Save Rule"));
    save_btn.add_css_class("manis-primary-btn");
    save_btn.set_halign(gtk4::Align::End);
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        let dlg = dialog.clone();
        let pols = policies.to_vec();
        let rs = Rc::clone(&rows_state);
        let dd_c = target_dd.clone();
        save_btn.connect_clicked(move |_| {
            let conditions = collect_manual_conditions(&rs.borrow());
            if conditions.is_empty() {
                toast.add_toast(crate::views::make_toast(tr(
                    zh,
                    "请至少填写一条匹配条件",
                    "Enter at least one match condition",
                )));
                return;
            }
            let target = pols
                .get(dd_c.selected() as usize)
                .cloned()
                .unwrap_or_else(|| "DIRECT".to_owned());
            let resp = rt.borrow().dispatch(ServiceCommand::UpsertManualRule {
                index: None,
                conditions,
                target,
                enabled: true,
            });
            show_result_and_close(
                &resp,
                &toast,
                &cb,
                &dlg,
                tr(zh, "手动规则已保存", "Manual rule saved"),
            );
        });
    }
    form.append(&save_btn);
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.present(Some(parent));
}

fn collect_manual_conditions(
    rows: &[(gtk4::DropDown, gtk4::Entry)],
) -> Vec<ManualRuleConditionInput> {
    rows.iter()
        .filter_map(|(dd, entry)| {
            let param = entry.text().trim().to_owned();
            if param.is_empty() {
                return None;
            }
            let kind = CONDITION_KINDS
                .get(dd.selected() as usize)
                .copied()
                .unwrap_or("host-suffix")
                .to_owned();
            Some(ManualRuleConditionInput {
                kind,
                parameter: param,
            })
        })
        .collect()
}

/// Opens a dialog to create or edit a Local Rule Group (name, target policy, and line-by-line
/// domain/suffix/IP rules).
pub fn open_local_rule_group_dialog(
    parent: &impl IsA<gtk4::Widget>,
    zh: bool,
    policies: &[String],
    existing: Option<&LocalRuleGroupData>,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let dialog = adw::Dialog::builder()
        .title(if existing.is_some() {
            tr(zh, "编辑本地规则组", "Edit Local Rule Group")
        } else {
            tr(zh, "新建本地规则组", "New Local Rule Group")
        })
        .content_width(520)
        .content_height(440)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());

    let form = build_dialog_form();
    let name_entry = gtk4::Entry::builder()
        .placeholder_text(tr(
            zh,
            "规则组名称，例如 公司内网直连",
            "Group name, e.g. Corp Direct",
        ))
        .text(existing.map_or("", |g| g.name.as_str()))
        .build();
    form.append(&name_entry);

    let policy_strs: Vec<&str> = policies.iter().map(String::as_str).collect();
    let target_dd = gtk4::DropDown::from_strings(&policy_strs);
    if let Some(g) = existing
        && let Some(pos) = policies.iter().position(|p| p == &g.target_policy)
        && let Ok(idx) = u32::try_from(pos)
    {
        target_dd.set_selected(idx);
    }
    form.append(&target_dd);

    let hint = gtk4::Label::new(Some(tr(
        zh,
        "每行一条规则，支持直接写域名后缀（如 github.com）或 `DOMAIN,foo.com` / `IP-CIDR,10.0.0.0/8`：",
        "One rule per line: bare domain suffix (e.g. github.com) or `DOMAIN,foo.com` / `IP-CIDR,10.0.0.0/8`:",
    )));
    hint.set_halign(gtk4::Align::Start);
    hint.set_wrap(true);
    hint.add_css_class("manis-caption");
    form.append(&hint);

    let initial_lines = existing
        .map(|g| {
            g.rules
                .iter()
                .map(|r| r.match_expression.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    let buffer = gtk4::TextBuffer::new(None);
    buffer.set_text(&initial_lines);
    let tv = gtk4::TextView::builder()
        .buffer(&buffer)
        .monospace(true)
        .build();
    form.append(
        &gtk4::ScrolledWindow::builder()
            .vexpand(true)
            .child(&tv)
            .build(),
    );

    let save_btn = build_local_group_save_button(
        zh,
        existing,
        policies,
        &name_entry,
        &target_dd,
        &buffer,
        &dialog,
        runtime,
        toast_overlay,
        on_state_changed,
    );
    form.append(&save_btn);
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.present(Some(parent));
}

#[allow(clippy::too_many_arguments)]
fn build_local_group_save_button(
    zh: bool,
    existing: Option<&LocalRuleGroupData>,
    policies: &[String],
    name_entry: &gtk4::Entry,
    target_dd: &gtk4::DropDown,
    buffer: &gtk4::TextBuffer,
    dialog: &adw::Dialog,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Button {
    let save_btn = gtk4::Button::with_label(tr(zh, "保存本地规则组", "Save Local Group"));
    save_btn.add_css_class("manis-primary-btn");
    save_btn.set_halign(gtk4::Align::End);
    let existing_id = existing.map(|g| g.id.clone());
    let existing_enabled = existing.is_none_or(|g| g.enabled);
    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    let dlg = dialog.clone();
    let pols = policies.to_vec();
    let n_c = name_entry.clone();
    let dd_c = target_dd.clone();
    let buf = buffer.clone();
    save_btn.connect_clicked(move |_| {
        let name = n_c.text().trim().to_owned();
        if name.is_empty() {
            toast.add_toast(crate::views::make_toast(tr(
                zh,
                "请输入规则组名称",
                "Enter a group name",
            )));
            return;
        }
        let raw = buf
            .text(&buf.start_iter(), &buf.end_iter(), false)
            .to_string();
        let rules = parse_local_rule_lines(&raw);
        let target_policy = pols
            .get(dd_c.selected() as usize)
            .cloned()
            .unwrap_or_else(|| "DIRECT".to_owned());
        let resp = rt.borrow().dispatch(ServiceCommand::UpsertLocalRuleGroup {
            id: existing_id.clone(),
            name,
            target_policy,
            enabled: existing_enabled,
            rules,
        });
        show_result_and_close(
            &resp,
            &toast,
            &cb,
            &dlg,
            tr(zh, "本地规则组已保存", "Local rule group saved"),
        );
    });
    save_btn
}

fn parse_local_rule_lines(raw: &str) -> Vec<LocalRuleItemInput> {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (kind, param) = if let Some((prefix, rest)) = line.split_once(',') {
                let mapped = match prefix.trim().to_ascii_uppercase().as_str() {
                    "DOMAIN" | "HOST" => "host",
                    "DOMAIN-KEYWORD" | "HOST-KEYWORD" => "host-keyword",
                    "IP-CIDR" | "IP-CIDR6" => "ip-cidr",
                    "PROCESS-NAME" => "process-name",
                    "DST-PORT" => "dst-port",
                    _ => "host-suffix",
                };
                (mapped, rest.trim())
            } else {
                ("host-suffix", line)
            };
            LocalRuleItemInput {
                conditions: vec![ManualRuleConditionInput {
                    kind: kind.to_owned(),
                    parameter: param.to_owned(),
                }],
                enabled: true,
            }
        })
        .collect()
}

fn append_condition_row(
    rows_box: &gtk4::Box,
    rows_state: &Rc<RefCell<Vec<(gtk4::DropDown, gtk4::Entry)>>>,
    zh: bool,
) {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let labels = [
        tr(zh, "域名后缀 (DOMAIN-SUFFIX)", "Host Suffix"),
        tr(zh, "完整域名 (DOMAIN)", "Exact Host"),
        tr(zh, "域名关键字 (KEYWORD)", "Host Keyword"),
        tr(zh, "目标网段 (IP-CIDR)", "IP CIDR"),
        tr(zh, "进程名 (PROCESS-NAME)", "Process Name"),
        tr(zh, "目标端口 (DST-PORT)", "Destination Port"),
    ];
    let dd = gtk4::DropDown::from_strings(&labels);
    let entry = gtk4::Entry::builder()
        .placeholder_text(tr(
            zh,
            "如 openai.com / 443 / curl",
            "e.g. openai.com / 443",
        ))
        .hexpand(true)
        .build();
    row.append(&dd);
    row.append(&entry);
    rows_box.append(&row);
    rows_state.borrow_mut().push((dd, entry));
}

fn build_dialog_form() -> gtk4::Box {
    let form = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(10)
        .margin_top(12)
        .margin_bottom(16)
        .margin_start(16)
        .margin_end(16)
        .build();
    form.add_css_class("manis-dialog-form");
    form
}

fn show_result_and_close(
    resp: &manis_service::control_api::ControlResponse,
    toast: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
    dialog: &adw::Dialog,
    ok_msg: &str,
) {
    if resp.ok {
        toast.add_toast(crate::views::make_toast(ok_msg));
        on_state_changed();
        dialog.close();
    } else if let Some(err) = resp.error.as_ref() {
        toast.add_toast(crate::views::make_toast(&err.message));
    }
}
