//! Shared native dialog for adding or editing a Subscription source and its per-subscription
//! node-resolution `DoH` (`dns.proxy-server-nameserver`) configuration.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use manis_service::service::ServiceCommand;

use crate::model::tr;
use crate::runtime::LinuxRuntime;
use crate::views::make_segmented_box;

const DOMESTIC_DOH_PRESETS: [(&str, &str); 2] = [
    ("阿里 DoH", "https://223.5.5.5/dns-query"),
    ("腾讯 DoH", "https://1.12.12.12/dns-query"),
];

struct ExistingSubscriptionContext {
    id: String,
    name: String,
    enabled: bool,
    url_host: Option<String>,
    custom_dns: bool,
    dns_urls: Vec<String>,
}

struct SubscriptionDnsControls {
    section: gtk4::Box,
    custom_btn: gtk4::ToggleButton,
    buffer: gtk4::TextBuffer,
}

/// Opens the native dialog to create or edit a subscription source and its per-subscription
/// node-hostname `DoH` (`跟随订阅` vs `手动指定`).
pub fn open_subscription_dialog(
    parent: &impl IsA<gtk4::Widget>,
    existing_id: Option<&str>,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let existing = existing_id.and_then(|id| load_existing_context(runtime, id));
    let is_edit = existing.is_some();

    let dialog = adw::Dialog::builder()
        .title(if is_edit {
            tr(zh, "编辑订阅与节点 DoH", "Edit Subscription & Node DoH")
        } else {
            tr(zh, "添加订阅来源", "Add Subscription Source")
        })
        .content_width(480)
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

    let name_entry = gtk4::Entry::builder()
        .placeholder_text(tr(zh, "订阅名称，例如 主力机场", "Name, e.g. Primary"))
        .text(existing.as_ref().map_or("", |c| c.name.as_str()))
        .build();
    let url_placeholder = match existing.as_ref() {
        Some(ctx) => {
            let host = ctx.url_host.as_deref().unwrap_or("https");
            if zh {
                format!("已配置 ({host})，留空保持原订阅链接不变")
            } else {
                format!("Configured ({host}) — leave blank to keep current URL")
            }
        }
        None => "https://example.com/subscribe?token=...".to_owned(),
    };
    let url_entry = gtk4::Entry::builder()
        .placeholder_text(&url_placeholder)
        .build();

    let dns_controls = build_dns_section(existing.as_ref(), zh);

    let footer = build_footer_bar(
        &dialog,
        existing.as_ref(),
        &name_entry,
        &url_entry,
        &dns_controls.custom_btn,
        &dns_controls.buffer,
        zh,
        runtime,
        toast_overlay,
        on_state_changed,
    );

    form.append(&name_entry);
    form.append(&url_entry);
    form.append(&dns_controls.section);
    form.append(&footer);

    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.present(Some(parent));
}

/// Spawns a non-blocking background subscription refresh (updating nodes and auto-discovered
/// `proxy-server-nameserver` `DoH`) and triggers `on_state_changed` on completion.
pub fn spawn_background_subscription_refresh(
    sub_id: String,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let rx = runtime.borrow().spawn_subscription_refresh(sub_id);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    glib::timeout_add_local(Duration::from_millis(120), move || match rx.try_recv() {
        Ok(resp) => {
            if resp.ok {
                toast.add_toast(crate::views::make_toast(tr(
                    zh,
                    "订阅节点与 DoH 已同步",
                    "Subscription nodes & DoH synced",
                )));
                cb();
            } else if let Some(err) = resp.error {
                toast.add_toast(crate::views::make_toast(&err.message));
            }
            glib::ControlFlow::Break
        }
        Err(async_channel::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(async_channel::TryRecvError::Closed) => glib::ControlFlow::Break,
    });
}

fn load_existing_context(
    runtime: &Rc<RefCell<LinuxRuntime>>,
    sub_id: &str,
) -> Option<ExistingSubscriptionContext> {
    let snap = runtime.borrow().snapshot();
    let sub = snap.config.subscriptions.iter().find(|s| s.id == sub_id)?;
    let dns = snap.subscription_dns.iter().find(|d| d.id == sub_id);
    Some(ExistingSubscriptionContext {
        id: sub.id.clone(),
        name: sub.name.clone(),
        enabled: sub.enabled,
        url_host: sub.url_host.clone(),
        custom_dns: dns.map_or(sub.custom_proxy_dns, |d| d.custom),
        dns_urls: dns.map_or_else(Vec::new, |d| d.urls.clone()),
    })
}

fn build_dns_section(
    existing: Option<&ExistingSubscriptionContext>,
    zh: bool,
) -> SubscriptionDnsControls {
    let section = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    section.set_margin_top(4);

    let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let title = gtk4::Label::new(Some(tr(zh, "节点域名解析 (DoH)", "Node DNS (DoH)")));
    title.set_halign(gtk4::Align::Start);
    title.set_hexpand(true);
    title.add_css_class("manis-section-title");
    header.append(&title);

    let seg = make_segmented_box();
    seg.add_css_class("manis-segmented-compact");
    let auto_btn = gtk4::ToggleButton::with_label(tr(zh, "跟随订阅", "Auto"));
    let custom_btn = gtk4::ToggleButton::with_label(tr(zh, "手动指定", "Custom"));
    custom_btn.set_group(Some(&auto_btn));
    let initial_custom = existing.is_some_and(|ctx| ctx.custom_dns);
    auto_btn.set_active(!initial_custom);
    custom_btn.set_active(initial_custom);
    seg.append(&auto_btn);
    seg.append(&custom_btn);
    header.append(&seg);
    section.append(&header);

    let auto_panel = build_auto_dns_panel(existing, zh);
    auto_panel.set_visible(!initial_custom);
    section.append(&auto_panel);

    let buffer = gtk4::TextBuffer::new(None);
    if let Some(ctx) = existing {
        buffer.set_text(&ctx.dns_urls.join("\n"));
    }
    let custom_panel = build_custom_dns_panel(&buffer, zh);
    custom_panel.set_visible(initial_custom);
    section.append(&custom_panel);

    {
        let auto_c = auto_panel.clone();
        let custom_c = custom_panel.clone();
        custom_btn.connect_toggled(move |btn| {
            let is_custom = btn.is_active();
            auto_c.set_visible(!is_custom);
            custom_c.set_visible(is_custom);
        });
    }

    SubscriptionDnsControls {
        section,
        custom_btn,
        buffer,
    }
}

fn build_auto_dns_panel(existing: Option<&ExistingSubscriptionContext>, zh: bool) -> gtk4::Box {
    let panel = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    panel.add_css_class("manis-subtle-panel");

    match existing {
        Some(ctx) if !ctx.custom_dns && !ctx.dns_urls.is_empty() => {
            let heading = gtk4::Label::new(Some(tr(
                zh,
                "当前生效（来自该订阅 YAML 自动提取）：",
                "Active (auto-discovered from subscription YAML):",
            )));
            heading.set_halign(gtk4::Align::Start);
            heading.add_css_class("manis-caption");
            panel.append(&heading);

            for url in &ctx.dns_urls {
                let lbl = gtk4::Label::new(Some(url));
                lbl.set_halign(gtk4::Align::Start);
                lbl.set_selectable(true);
                lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                lbl.add_css_class("manis-mono");
                lbl.add_css_class("manis-muted");
                panel.append(&lbl);
            }
        }
        Some(ctx) if ctx.custom_dns => {
            let msg = gtk4::Label::new(Some(tr(
                zh,
                "保存后将清除手动指定，并重新从该订阅提取节点 DoH；若订阅未附带则使用内置直连 DoH（223.5.5.5 / 1.12.12.12）。",
                "Saving clears custom overrides and re-discovers DoH from this subscription (or falls back to built-in direct DoH).",
            )));
            msg.set_halign(gtk4::Align::Start);
            msg.set_wrap(true);
            msg.add_css_class("manis-caption");
            panel.append(&msg);
        }
        _ => {
            let msg = gtk4::Label::new(Some(tr(
                zh,
                "自动提取该订阅 YAML 的 proxy-server-nameserver；未提供时使用内置直连 DoH（223.5.5.5 / 1.12.12.12）。",
                "Automatically uses proxy-server-nameserver from this subscription YAML, or falls back to built-in direct DoH (223.5.5.5 / 1.12.12.12).",
            )));
            msg.set_halign(gtk4::Align::Start);
            msg.set_wrap(true);
            msg.add_css_class("manis-caption");
            panel.append(&msg);
        }
    }
    panel
}

fn build_custom_dns_panel(buffer: &gtk4::TextBuffer, zh: bool) -> gtk4::Box {
    let panel = gtk4::Box::new(gtk4::Orientation::Vertical, 6);

    let top = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let hint = gtk4::Label::new(Some(tr(
        zh,
        "每行一个 https:// DoH（需国内直连可达）：",
        "One https:// DoH URL per line (must be reachable via DIRECT):",
    )));
    hint.set_halign(gtk4::Align::Start);
    hint.set_hexpand(true);
    hint.add_css_class("manis-caption");
    top.append(&hint);

    for (label, url) in DOMESTIC_DOH_PRESETS {
        let chip = gtk4::Button::with_label(&format!("+ {label}"));
        chip.add_css_class("manis-secondary-btn");
        chip.add_css_class("manis-btn-xs");
        let buf = buffer.clone();
        chip.connect_clicked(move |_| {
            let cur = buf
                .text(&buf.start_iter(), &buf.end_iter(), false)
                .to_string();
            if !cur.lines().any(|line| line.trim() == url) {
                let next = if cur.trim().is_empty() {
                    url.to_owned()
                } else {
                    format!("{}\n{url}", cur.trim_end())
                };
                buf.set_text(&next);
            }
        });
        top.append(&chip);
    }
    panel.append(&top);

    let tv = gtk4::TextView::builder()
        .buffer(buffer)
        .monospace(true)
        .height_request(72)
        .build();
    panel.append(
        &gtk4::ScrolledWindow::builder()
            .min_content_height(72)
            .child(&tv)
            .build(),
    );
    panel
}

#[allow(clippy::too_many_arguments)]
fn build_footer_bar(
    dialog: &adw::Dialog,
    existing: Option<&ExistingSubscriptionContext>,
    name_entry: &gtk4::Entry,
    url_entry: &gtk4::Entry,
    custom_btn: &gtk4::ToggleButton,
    dns_buffer: &gtk4::TextBuffer,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    row.set_halign(gtk4::Align::End);
    row.set_margin_top(4);

    let cancel_btn = gtk4::Button::with_label(tr(zh, "取消", "Cancel"));
    cancel_btn.add_css_class("manis-secondary-btn");
    {
        let dlg = dialog.clone();
        cancel_btn.connect_clicked(move |_| {
            dlg.close();
        });
    }

    let save_btn = gtk4::Button::with_label(tr(zh, "保存", "Save"));
    save_btn.add_css_class("manis-primary-btn");
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        let dlg = dialog.clone();
        let n_c = name_entry.clone();
        let u_c = url_entry.clone();
        let c_btn = custom_btn.clone();
        let buf = dns_buffer.clone();
        let existing_id = existing.map(|ctx| ctx.id.clone());
        let existing_enabled = existing.is_none_or(|ctx| ctx.enabled);
        let was_custom = existing.is_some_and(|ctx| ctx.custom_dns);
        save_btn.connect_clicked(move |_| {
            let name = n_c.text().trim().to_owned();
            let url = u_c.text().trim().to_owned();
            if name.is_empty() || (existing_id.is_none() && url.is_empty()) {
                toast.add_toast(crate::views::make_toast(tr(
                    zh,
                    "请填写订阅名称与 HTTPS 订阅链接",
                    "Enter subscription name and HTTPS URL",
                )));
                return;
            }
            let is_custom = c_btn.is_active();
            let (proxy_dns_mode, proxy_dns_urls) = if is_custom {
                let raw = buf
                    .text(&buf.start_iter(), &buf.end_iter(), false)
                    .to_string();
                let urls: Vec<String> = raw
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(ToOwned::to_owned)
                    .collect();
                (Some("custom".to_owned()), urls)
            } else if was_custom {
                (Some("auto".to_owned()), Vec::new())
            } else {
                (None, Vec::new())
            };
            let should_refresh = existing_enabled
                && (existing_id.is_none() || !url.is_empty() || (was_custom && !is_custom));
            let resp = rt.borrow().dispatch(ServiceCommand::UpsertSubscription {
                id: existing_id.clone(),
                name: name.clone(),
                url,
                enabled: existing_enabled,
                proxy_dns_mode,
                proxy_dns_urls,
            });
            if resp.ok {
                toast.add_toast(crate::views::make_toast(tr(
                    zh,
                    "订阅已保存",
                    "Subscription saved",
                )));
                cb();
                if should_refresh {
                    let target_id = existing_id.clone().or_else(|| {
                        rt.borrow()
                            .snapshot()
                            .config
                            .subscriptions
                            .iter()
                            .rev()
                            .find(|sub| sub.name == name)
                            .map(|sub| sub.id.clone())
                    });
                    if let Some(sub_id) = target_id {
                        spawn_background_subscription_refresh(sub_id, zh, &rt, &toast, &cb);
                    }
                }
                dlg.close();
            } else if let Some(err) = resp.error {
                toast.add_toast(crate::views::make_toast(&err.message));
            }
        });
    }

    row.append(&cancel_btn);
    row.append(&save_btn);
    row
}
