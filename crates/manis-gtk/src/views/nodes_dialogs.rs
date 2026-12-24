//! Shared badges and native dialogs for the Nodes workspace (`+ New/Edit Policy Group` and
//! `+ Add Source` supporting both Subscription URLs and Single-Node share links).

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use manis_service::service::ServiceCommand;

use crate::model::{current_unix_secs, format_latency_age, latency_css_class, tr};
use crate::runtime::LinuxRuntime;
use crate::views::{make_pill, make_toast};

/// Renders a deterministic 2-letter ISO region badge for genuine geographic codes (`HK`, `JP`,
/// `SG`, `US`, ...), or a quiet centered dot for unrecognized names (`--`).
#[must_use]
pub fn make_region_badge(region: &str) -> gtk4::Label {
    let trimmed = region.trim();
    if trimmed.is_empty() || trimmed == "--" {
        let dot = gtk4::Label::new(Some("·"));
        dot.set_width_request(22);
        dot.set_xalign(0.5);
        dot.set_valign(gtk4::Align::Center);
        dot.add_css_class("manis-caption");
        return dot;
    }
    let badge = gtk4::Label::new(Some(trimmed));
    badge.set_xalign(0.5);
    badge.set_valign(gtk4::Align::Center);
    badge.add_css_class("manis-region-badge");
    badge.add_css_class("manis-mono");
    badge
}

/// Renders clean tabular-monospace latency text (`<150ms` green, `<350ms` amber, `>=350ms` coral,
/// or muted `—`) without a heavy pill container.
#[must_use]
pub fn make_latency_text(latency_ms: Option<u64>) -> gtk4::Label {
    let (text, class_name) = match latency_ms {
        Some(ms) if ms > 0 => {
            let cls = if ms < 150 {
                "manis-latency-good"
            } else if ms < 350 {
                "manis-latency-warn"
            } else {
                "manis-latency-bad"
            };
            (format!("{ms} ms"), cls)
        }
        _ => ("—".to_owned(), "manis-caption"),
    };
    let lbl = gtk4::Label::new(Some(&text));
    lbl.set_width_chars(7);
    lbl.set_xalign(1.0);
    lbl.set_valign(gtk4::Align::Center);
    lbl.add_css_class("manis-mono");
    lbl.add_css_class(class_name);
    lbl
}

/// Renders tabular latency (`XX ms`) paired with a right-aligned relative measurement age
/// (`刚刚` / `15秒前` / `3分前`) for structured table and policy rows.
#[must_use]
pub fn make_latency_with_age(
    latency_ms: Option<u64>,
    measured_at_unix_secs: Option<u64>,
    zh: bool,
) -> gtk4::Box {
    build_latency_with_age(latency_ms, measured_at_unix_secs, zh, true)
}

/// Compact latency + age pair without fixed age column padding, suited for narrow topology cards.
#[must_use]
pub fn make_latency_compact(
    latency_ms: Option<u64>,
    measured_at_unix_secs: Option<u64>,
    zh: bool,
) -> gtk4::Box {
    build_latency_with_age(latency_ms, measured_at_unix_secs, zh, false)
}

fn build_latency_with_age(
    latency_ms: Option<u64>,
    measured_at_unix_secs: Option<u64>,
    zh: bool,
    aligned_columns: bool,
) -> gtk4::Box {
    let container = gtk4::Box::new(
        gtk4::Orientation::Horizontal,
        if aligned_columns { 6 } else { 4 },
    );
    container.set_halign(gtk4::Align::End);
    container.set_valign(gtk4::Align::Center);

    match latency_ms {
        Some(ms) if ms > 0 => {
            let ms_lbl = make_latency_text(Some(ms));
            if !aligned_columns {
                ms_lbl.set_width_chars(-1);
            }
            container.append(&ms_lbl);
            if let Some(age) = format_latency_age(measured_at_unix_secs, current_unix_secs(), zh) {
                let age_lbl = gtk4::Label::new(Some(&age));
                if aligned_columns {
                    age_lbl.set_width_chars(5);
                }
                age_lbl.set_xalign(1.0);
                age_lbl.set_valign(gtk4::Align::Center);
                age_lbl.add_css_class("manis-latency-age");
                age_lbl.add_css_class("manis-mono");
                container.append(&age_lbl);
            } else if aligned_columns {
                let pad = gtk4::Label::new(Some(""));
                pad.set_width_chars(5);
                pad.add_css_class("manis-latency-age");
                pad.add_css_class("manis-mono");
                container.append(&pad);
            }
        }
        _ => {
            let dash = make_latency_text(None);
            if !aligned_columns {
                dash.set_width_chars(-1);
            }
            container.append(&dash);
            if aligned_columns {
                let pad = gtk4::Label::new(Some(""));
                pad.set_width_chars(5);
                pad.add_css_class("manis-latency-age");
                pad.add_css_class("manis-mono");
                container.append(&pad);
            }
        }
    }

    container
}

/// Renders a semantic latency pill (`<150ms` green, `<350ms` amber, `>=350ms` red, or muted `—`).
#[allow(dead_code)]
#[must_use]
pub fn make_latency_badge(latency_ms: Option<u64>) -> gtk4::Label {
    match latency_ms {
        Some(ms) if ms > 0 => {
            let pill = make_pill(&format!("{ms} ms"), latency_css_class(Some(ms)));
            pill.add_css_class("manis-mono");
            pill
        }
        _ => {
            let dash = gtk4::Label::new(Some("—"));
            dash.add_css_class("manis-caption");
            dash.add_css_class("manis-mono");
            dash.set_valign(gtk4::Align::Center);
            dash
        }
    }
}

/// Formats a policy candidate or active exit target for user-facing display, turning internal
/// `__MANIS_GLOBAL__` / `PROXY` references into a readable localized label.
#[must_use]
pub fn display_policy_target_name(raw: &str, zh: bool) -> &str {
    if raw == manis_profile::MANIS_GLOBAL_GROUP_NAME || raw == "PROXY" {
        tr(zh, "全局所选节点", "Global Selection")
    } else {
        raw
    }
}

/// Opens a unified `+ Add Source` dialog supporting both HTTP/HTTPS Subscription URLs and
/// single-node share links (`vless://`, `trojan://`, `ss://`, etc.).
pub fn show_add_source_dialog(
    anchor: &impl IsA<gtk4::Widget>,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
    zh: bool,
) {
    let dialog = adw::AlertDialog::builder()
        .heading(tr(zh, "添加节点来源", "Add Node Source"))
        .body(tr(
            zh,
            "粘贴 HTTP/HTTPS 订阅链接，或直接粘贴单节点分享链接（vless:// 等），系统会自动识别类型。",
            "Paste an HTTP/HTTPS subscription URL or a single-node share link (vless://, etc.).",
        ))
        .build();

    let form = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    form.add_css_class("manis-dialog-form");
    form.set_width_request(420);

    let name_entry = gtk4::Entry::builder()
        .placeholder_text(tr(
            zh,
            "来源名称（可选，如 主力订阅 / 东京节点）",
            "Display name (optional)",
        ))
        .build();
    let uri_entry = gtk4::Entry::builder()
        .placeholder_text("https://...  or  vless://...")
        .build();
    form.append(&name_entry);
    form.append(&uri_entry);

    dialog.set_extra_child(Some(&form));
    dialog.add_response("cancel", tr(zh, "取消", "Cancel"));
    dialog.add_response("save", tr(zh, "添加", "Add"));
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("save"));

    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    dialog.connect_response(None, move |_, response| {
        if response != "save" {
            return;
        }
        let raw = uri_entry.text().trim().to_owned();
        if raw.is_empty() {
            return;
        }
        let custom_name = name_entry.text().trim().to_owned();
        let lower = raw.to_ascii_lowercase();
        let is_http = lower.starts_with("http://") || lower.starts_with("https://");
        let (sub_name, resp) = if is_http {
            let name = if custom_name.is_empty() {
                tr(zh, "新建订阅", "Subscription").to_owned()
            } else {
                custom_name
            };
            let r = rt.borrow().dispatch(ServiceCommand::UpsertSubscription {
                id: None,
                name: name.clone(),
                url: raw,
                enabled: true,
                proxy_dns_mode: None,
                proxy_dns_urls: Vec::new(),
            });
            (Some(name), r)
        } else {
            let name = if custom_name.is_empty() {
                tr(zh, "单节点", "Single Node").to_owned()
            } else {
                custom_name
            };
            let r = rt.borrow().dispatch(ServiceCommand::UpsertSingleNode {
                id: None,
                name,
                link: raw,
                enabled: true,
            });
            (None, r)
        };
        show_cmd_toast(&toast, &resp, tr(zh, "已添加节点来源", "Node source added"));
        cb();
        if resp.ok
            && let Some(added_name) = sub_name
        {
            let target_id = rt
                .borrow()
                .snapshot()
                .config
                .subscriptions
                .iter()
                .rev()
                .find(|sub| sub.name == added_name)
                .map(|sub| sub.id.clone());
            if let Some(sub_id) = target_id {
                crate::views::subscription_dialog::spawn_background_subscription_refresh(
                    sub_id, zh, &rt, &toast, &cb,
                );
            }
        }
    });
    dialog.present(Some(anchor));
}

fn show_cmd_toast(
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
