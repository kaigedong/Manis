//! Workspace 5 — Settings: Clean centered grouped cards and collapsed-by-default disclosure cards
//! modeled after Manis's native Settings layout (General, Config Transfer, Runtime, Tailscale,
//! Proxy Sources with per-subscription Node `DoH`, Rule Sources, and About).

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use manis_service::service::{ServiceCommand, ServiceWorkspaceSnapshot};

use crate::model::{ThemePreference, is_chinese_language, tr};
use crate::runtime::LinuxRuntime;
use crate::views::{
    clear_box, make_pill, make_segmented_box, rules, rules_dialogs, settings_transfer,
    subscription_dialog,
};

#[derive(Default)]
struct SettingsUiState {
    expanded: HashSet<&'static str>,
}

/// Builds the Settings workspace as a clean centered scrollable document of grouped & collapsible
/// disclosure cards and returns its root widget plus state-refresh closure.
pub fn build_settings_view(
    runtime: Rc<RefCell<LinuxRuntime>>,
    toast_overlay: adw::ToastOverlay,
    theme_pref: Rc<RefCell<ThemePreference>>,
    on_apply_theme: Rc<dyn Fn(ThemePreference)>,
    on_state_changed: Rc<dyn Fn()>,
) -> (gtk4::ScrolledWindow, Rc<dyn Fn()>) {
    let doc_root = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(12)
        .margin_top(14)
        .margin_bottom(28)
        .margin_start(22)
        .margin_end(22)
        .build();
    let clamp = adw::Clamp::builder()
        .maximum_size(820)
        .child(&doc_root)
        .build();
    let scroller = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .child(&clamp)
        .hexpand(true)
        .vexpand(true)
        .build();

    let ui_state = Rc::new(RefCell::new(SettingsUiState::default()));
    let last_rendered: Rc<RefCell<Option<(u64, ThemePreference)>>> = Rc::new(RefCell::new(None));

    let refresh: Rc<dyn Fn()> = Rc::new(move || {
        let snap = runtime.borrow().snapshot();
        let cur_theme = *theme_pref.borrow();
        let key = (snap.revision, cur_theme);
        if *last_rendered.borrow() == Some(key) {
            return;
        }
        *last_rendered.borrow_mut() = Some(key);
        let zh = is_chinese_language(&snap.language);

        clear_box(&doc_root);
        populate_settings_document(
            &doc_root,
            &snap,
            zh,
            &ui_state,
            &runtime,
            &toast_overlay,
            &theme_pref,
            &on_apply_theme,
            &on_state_changed,
        );
    });

    (scroller, refresh)
}

#[allow(clippy::too_many_arguments)]
fn populate_settings_document(
    root: &gtk4::Box,
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    ui_state: &Rc<RefCell<SettingsUiState>>,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    theme_pref: &Rc<RefCell<ThemePreference>>,
    on_apply_theme: &Rc<dyn Fn(ThemePreference)>,
    on_state_changed: &Rc<dyn Fn()>,
) {
    // 1. General (Appearance, Language, Startup)
    root.append(&build_general_section(
        snap,
        zh,
        runtime,
        toast_overlay,
        theme_pref,
        on_apply_theme,
        on_state_changed,
    ));

    // 2. Config Transfer & Backups (collapsed by default)
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        root.append(&build_disclosure_card(
            "config",
            "document-save-symbolic",
            tr(
                zh,
                "配置导入、导出与备份",
                "Config Import, Export & Backups",
            ),
            "manis-config-v2",
            ui_state,
            move || settings_transfer::build_transfer_disclosure_body(zh, &rt, &toast, &cb),
        ));
    }

    // 3. Runtime (Mihomo Core)
    root.append(&build_runtime_section(snap, zh, toast_overlay));

    // 4. Tailscale (collapsed by default)
    let ts_summary = tailscale_summary_label(snap, zh);
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        root.append(&build_disclosure_card(
            "tailscale",
            "network-vpn-symbolic",
            tr(zh, "Tailscale 内网出站", "Built-in Tailscale"),
            &ts_summary,
            ui_state,
            move || {
                let cur = rt.borrow().snapshot();
                build_tailscale_inline_body(&cur, zh, &rt, &toast, &cb)
            },
        ));
    }

    // 5. Proxy Sources & 6. Rule Sources (collapsed by default)
    let source_total = snap.config.subscriptions.len() + snap.config.single_nodes.len();
    let src_summary = format!("{source_total} {}", tr(zh, "个来源", "sources"));
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        root.append(&build_disclosure_card(
            "proxy_sources",
            "network-workgroup-symbolic",
            tr(zh, "代理来源", "Proxy Sources"),
            &src_summary,
            ui_state,
            move || {
                let cur = rt.borrow().snapshot();
                build_proxy_sources_body(&cur, zh, &rt, &toast, &cb)
            },
        ));
    }

    let rule_summary = format!(
        "{} {}",
        snap.rules.remote_sources.len(),
        tr(zh, "个来源", "sources")
    );
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        root.append(&build_disclosure_card(
            "rule_sources",
            "view-list-symbolic",
            tr(zh, "规则来源", "Rule Sources"),
            &rule_summary,
            ui_state,
            move || {
                let cur = rt.borrow().snapshot();
                build_rule_sources_body(&cur, zh, &rt, &toast, &cb)
            },
        ));
    }

    // 7. About & Updates
    root.append(&build_about_section(snap, zh, toast_overlay));
}

fn tailscale_summary_label(snap: &ServiceWorkspaceSnapshot, zh: bool) -> String {
    snap.config.tailscale.as_ref().map_or_else(
        || tr(zh, "未启用", "Off").to_owned(),
        |t| {
            if !t.enabled {
                tr(zh, "未启用", "Off").to_owned()
            } else if t.hostname.is_empty() {
                tr(zh, "已启用", "On").to_owned()
            } else {
                t.hostname.clone()
            }
        },
    )
}

fn make_icon_badge(icon_name: &str) -> gtk4::Box {
    let badge = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    badge.add_css_class("manis-icon-badge");
    badge.set_hexpand(false);
    badge.set_vexpand(false);
    badge.set_width_request(26);
    badge.set_height_request(26);
    badge.set_halign(gtk4::Align::Start);
    badge.set_valign(gtk4::Align::Center);
    let img = gtk4::Image::from_icon_name(icon_name);
    img.set_pixel_size(14);
    img.set_width_request(26);
    img.set_halign(gtk4::Align::Center);
    img.set_valign(gtk4::Align::Center);
    badge.append(&img);
    badge
}

fn make_section_heading(title: &str) -> gtk4::Label {
    let lbl = gtk4::Label::new(Some(title));
    lbl.set_halign(gtk4::Align::Start);
    lbl.add_css_class("manis-settings-section-label");
    lbl
}

fn build_disclosure_card(
    key: &'static str,
    icon_name: &str,
    title: &str,
    summary: &str,
    ui_state: &Rc<RefCell<SettingsUiState>>,
    build_body: impl Fn() -> gtk4::Box + 'static,
) -> gtk4::Box {
    let expanded = ui_state.borrow().expanded.contains(key);
    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    card.add_css_class("manis-grouped-card");

    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    row.set_hexpand(true);
    row.append(&make_icon_badge(icon_name));

    let title_lbl = gtk4::Label::new(Some(title));
    title_lbl.set_halign(gtk4::Align::Start);
    title_lbl.set_hexpand(true);
    title_lbl.add_css_class("manis-row-title");
    row.append(&title_lbl);

    let sum_lbl = gtk4::Label::new(Some(summary));
    sum_lbl.add_css_class("manis-caption");
    sum_lbl.add_css_class("manis-mono");
    row.append(&sum_lbl);

    let indicator = gtk4::Image::from_icon_name(if expanded {
        "pan-down-symbolic"
    } else {
        "go-next-symbolic"
    });
    indicator.set_pixel_size(14);
    indicator.add_css_class("manis-caption");
    row.append(&indicator);

    let body_slot = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    body_slot.set_visible(expanded);
    if expanded {
        body_slot.append(&build_body());
    }

    let header_btn = gtk4::Button::builder().child(&row).build();
    header_btn.add_css_class("flat");
    header_btn.add_css_class("manis-policy-row");
    header_btn.set_cursor_from_name(Some("pointer"));
    {
        let st = Rc::clone(ui_state);
        let slot = body_slot.clone();
        let ind = indicator.clone();
        header_btn.connect_clicked(move |_| {
            let now_open = {
                let mut s = st.borrow_mut();
                if s.expanded.remove(key) {
                    false
                } else {
                    s.expanded.insert(key);
                    true
                }
            };
            if now_open && slot.first_child().is_none() {
                slot.append(&build_body());
            }
            slot.set_visible(now_open);
            ind.set_icon_name(Some(if now_open {
                "pan-down-symbolic"
            } else {
                "go-next-symbolic"
            }));
        });
    }
    card.append(&header_btn);
    card.append(&body_slot);
    card
}

fn make_grouped_row(
    icon_name: &str,
    title: &str,
    trailing: &impl IsA<gtk4::Widget>,
    has_top_divider: bool,
) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    row.add_css_class("manis-policy-row");
    if has_top_divider {
        row.add_css_class("manis-policy-row-divider");
    }
    row.append(&make_icon_badge(icon_name));

    let lbl = gtk4::Label::new(Some(title));
    lbl.set_halign(gtk4::Align::Start);
    lbl.set_hexpand(true);
    lbl.add_css_class("manis-row-title");
    row.append(&lbl);

    trailing.set_valign(gtk4::Align::Center);
    row.append(trailing);
    row
}

#[allow(clippy::too_many_arguments)]
fn build_general_section(
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    theme_pref: &Rc<RefCell<ThemePreference>>,
    on_apply_theme: &Rc<dyn Fn(ThemePreference)>,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let section = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    section.append(&make_section_heading(tr(zh, "常规", "General")));

    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    card.add_css_class("manis-grouped-card");

    let theme_bar = build_theme_segmented(zh, theme_pref, on_apply_theme, on_state_changed);
    card.append(&make_grouped_row(
        "preferences-desktop-appearance-symbolic",
        tr(zh, "主题配色", "Appearance"),
        &theme_bar,
        false,
    ));

    let lang_bar = build_language_segmented(snap, zh, runtime, on_state_changed);
    card.append(&make_grouped_row(
        "preferences-desktop-locale-symbolic",
        tr(zh, "界面语言", "Language"),
        &lang_bar,
        true,
    ));

    let login_sw = build_startup_switch(
        StartupToggle::LaunchAtLogin,
        &snap.startup,
        runtime,
        toast_overlay,
        on_state_changed,
    );
    card.append(&make_grouped_row(
        "media-playback-start-symbolic",
        tr(zh, "登录时自动启动", "Launch at Login"),
        &login_sw,
        true,
    ));

    let auto_sw = build_startup_switch(
        StartupToggle::AutoConnect,
        &snap.startup,
        runtime,
        toast_overlay,
        on_state_changed,
    );
    card.append(&make_grouped_row(
        "network-transmit-receive-symbolic",
        tr(zh, "启动时自动连接", "Auto-Connect on Launch"),
        &auto_sw,
        true,
    ));

    section.append(&card);
    section
}

fn build_theme_segmented(
    zh: bool,
    theme_pref: &Rc<RefCell<ThemePreference>>,
    on_apply_theme: &Rc<dyn Fn(ThemePreference)>,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let bar = make_segmented_box();
    bar.add_css_class("manis-segmented-compact");
    let cur_theme = *theme_pref.borrow();
    let mut head: Option<gtk4::ToggleButton> = None;
    for pref_val in ThemePreference::ALL {
        let btn = gtk4::ToggleButton::with_label(pref_val.label(zh));
        if let Some(ref h) = head {
            btn.set_group(Some(h));
        } else {
            head = Some(btn.clone());
        }
        btn.set_active(cur_theme == pref_val);
        let apply_c = Rc::clone(on_apply_theme);
        let cb = Rc::clone(on_state_changed);
        btn.connect_toggled(move |b| {
            if b.is_active() {
                apply_c(pref_val);
                cb();
            }
        });
        bar.append(&btn);
    }
    bar
}

fn build_language_segmented(
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let bar = make_segmented_box();
    bar.add_css_class("manis-segmented-compact");
    let mut head: Option<gtk4::ToggleButton> = None;
    for (key, label) in [
        ("system", tr(zh, "系统", "System")),
        ("zh", "简体中文"),
        ("en", "English"),
    ] {
        let btn = gtk4::ToggleButton::with_label(label);
        if let Some(ref h) = head {
            btn.set_group(Some(h));
        } else {
            head = Some(btn.clone());
        }
        let active = snap.language == key || (key == "zh" && snap.language == "zh-CN");
        btn.set_active(active);
        let rt = Rc::clone(runtime);
        let cb = Rc::clone(on_state_changed);
        btn.connect_toggled(move |b| {
            if b.is_active() && rt.borrow().snapshot().language != key {
                let _ = rt.borrow().dispatch(ServiceCommand::SetLanguage {
                    preference: key.to_owned(),
                });
                cb();
            }
        });
        bar.append(&btn);
    }
    bar
}

#[derive(Clone, Copy)]
enum StartupToggle {
    LaunchAtLogin,
    AutoConnect,
}

fn build_startup_switch(
    kind: StartupToggle,
    startup: &manis_service::service::StartupPreferencesData,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Switch {
    let (active, sensitive) = match kind {
        StartupToggle::LaunchAtLogin => (startup.launch_at_login, startup.autostart_supported),
        StartupToggle::AutoConnect => (startup.auto_connect, true),
    };
    let switch = gtk4::Switch::builder()
        .active(active)
        .sensitive(sensitive)
        .valign(gtk4::Align::Center)
        .build();
    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    switch.connect_state_set(move |_, state| {
        let (launch_at_login, auto_connect) = match kind {
            StartupToggle::LaunchAtLogin => (Some(state), None),
            StartupToggle::AutoConnect => (None, Some(state)),
        };
        let resp = rt.borrow().dispatch(ServiceCommand::SetStartupPreferences {
            launch_at_login,
            auto_connect,
        });
        if !resp.ok
            && let Some(err) = resp.error
        {
            toast.add_toast(crate::views::make_toast(&err.message));
        }
        cb();
        glib::Propagation::Proceed
    });
    switch
}

fn build_runtime_section(
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    toast_overlay: &adw::ToastOverlay,
) -> gtk4::Box {
    let section = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    section.append(&make_section_heading(tr(zh, "运行时", "Runtime")));

    let core_card = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    core_card.add_css_class("manis-grouped-card");

    let trailing = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    let ver_lbl = gtk4::Label::new(Some(
        snap.status.core_version.as_deref().unwrap_or("managed"),
    ));
    ver_lbl.add_css_class("manis-caption");
    ver_lbl.add_css_class("manis-mono");
    trailing.append(&ver_lbl);

    let check_btn = gtk4::Button::with_label(tr(zh, "检查更新", "Check Updates"));
    check_btn.add_css_class("manis-secondary-btn");
    {
        let current_ver = snap.status.core_version.clone();
        let toast = toast_overlay.clone();
        check_btn.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            let rx = LinuxRuntime::spawn_core_update_check(current_ver.clone(), zh);
            poll_text_result(rx, btn.clone(), toast.clone());
        });
    }
    trailing.append(&check_btn);
    core_card.append(&make_grouped_row(
        "application-x-executable-symbolic",
        tr(zh, "Mihomo 内核", "Mihomo Core"),
        &trailing,
        false,
    ));
    section.append(&core_card);
    section
}

fn build_tailscale_inline_body(
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let body = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    body.add_css_class("manis-disclosure-body");
    let current = snap.config.tailscale.as_ref();

    let enable_check = gtk4::CheckButton::with_label(tr(
        zh,
        "启用内置 Tailscale 出站（仅保存于本机）",
        "Enable built-in Tailscale outbound (device-local only)",
    ));
    enable_check.set_active(current.is_some_and(|t| t.enabled));
    body.append(&enable_check);

    let host_entry = gtk4::Entry::builder()
        .placeholder_text(tr(zh, "设备主机名，例如 manis-linux", "Hostname"))
        .text(current.map_or("", |t| t.hostname.as_str()))
        .build();
    let key_entry = gtk4::PasswordEntry::builder()
        .placeholder_text(if current.is_some_and(|t| t.has_auth_key) {
            tr(zh, "已配置 Auth Key（留空保持不变）", "Auth Key configured")
        } else {
            "tskey-auth-..."
        })
        .show_peek_icon(true)
        .build();
    let ctrl_entry = gtk4::Entry::builder()
        .placeholder_text(tr(
            zh,
            "自定义 Control URL（可选）",
            "Control URL (optional)",
        ))
        .text(current.and_then(|t| t.control_url.as_deref()).unwrap_or(""))
        .build();
    let exit_entry = gtk4::Entry::builder()
        .placeholder_text(tr(zh, "Exit Node（可选）", "Exit Node (optional)"))
        .text(current.and_then(|t| t.exit_node.as_deref()).unwrap_or(""))
        .build();
    let subnets_entry = gtk4::Entry::builder()
        .placeholder_text(tr(
            zh,
            "子网路由 CIDR（逗号分隔，例如 10.0.0.0/8）",
            "Subnet CIDRs (comma-separated)",
        ))
        .text(current.map_or_else(String::new, |t| t.subnet_cidrs.join(", ")))
        .build();

    body.append(&host_entry);
    body.append(&key_entry);
    body.append(&ctrl_entry);
    body.append(&exit_entry);
    body.append(&subnets_entry);
    body.append(&build_tailscale_inline_actions(
        zh,
        &enable_check,
        &host_entry,
        &key_entry,
        &ctrl_entry,
        &exit_entry,
        &subnets_entry,
        runtime,
        toast_overlay,
        on_state_changed,
    ));
    body
}

#[allow(clippy::too_many_arguments)]
fn build_tailscale_inline_actions(
    zh: bool,
    enable_check: &gtk4::CheckButton,
    host_entry: &gtk4::Entry,
    key_entry: &gtk4::PasswordEntry,
    ctrl_entry: &gtk4::Entry,
    exit_entry: &gtk4::Entry,
    subnets_entry: &gtk4::Entry,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let reset_btn = gtk4::Button::with_label(tr(zh, "重置设备状态", "Reset Device"));
    reset_btn.add_css_class("manis-secondary-btn");
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        reset_btn.connect_clicked(move |_| match rt.borrow().reset_tailscale_state() {
            Ok(()) => toast.add_toast(crate::views::make_toast(tr(
                zh,
                "已重置本机 Tailscale 状态",
                "Tailscale device state reset",
            ))),
            Err(err) => toast.add_toast(crate::views::make_toast(&err)),
        });
    }

    let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);

    let save_btn = gtk4::Button::with_label(tr(zh, "保存设置", "Save"));
    save_btn.add_css_class("manis-primary-btn");
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        let en = enable_check.clone();
        let h_in = host_entry.clone();
        let k_in = key_entry.clone();
        let c_in = ctrl_entry.clone();
        let e_in = exit_entry.clone();
        let s_in = subnets_entry.clone();
        save_btn.connect_clicked(move |_| {
            let key_val = k_in.text().trim().to_owned();
            let ctrl_val = c_in.text().trim().to_owned();
            let exit_val = e_in.text().trim().to_owned();
            let host_val = h_in.text().trim().to_owned();
            let subnet_cidrs: Vec<String> = s_in
                .text()
                .split([',', '\n', ';'])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect();
            let resp = rt.borrow().dispatch(ServiceCommand::SetTailscale {
                enabled: en.is_active(),
                auth_key: (!key_val.is_empty()).then_some(key_val),
                hostname: (!host_val.is_empty()).then_some(host_val),
                control_url: (!ctrl_val.is_empty()).then_some(ctrl_val),
                exit_node: (!exit_val.is_empty()).then_some(exit_val),
                subnet_cidrs,
            });
            if resp.ok {
                toast.add_toast(crate::views::make_toast(tr(
                    zh,
                    "Tailscale 设置已保存",
                    "Tailscale saved",
                )));
                cb();
            } else if let Some(err) = resp.error {
                toast.add_toast(crate::views::make_toast(&err.message));
            }
        });
    }

    row.append(&reset_btn);
    row.append(&spacer);
    row.append(&save_btn);
    row
}

fn build_proxy_sources_body(
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let body = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    body.add_css_class("manis-disclosure-body");

    let actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    actions.set_halign(gtk4::Align::End);
    let add_sub = gtk4::Button::with_label(tr(zh, "+ 添加订阅", "+ Subscription"));
    add_sub.add_css_class("manis-secondary-btn");
    add_sub.add_css_class("manis-btn-xs");
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        add_sub.connect_clicked(move |btn| {
            subscription_dialog::open_subscription_dialog(btn, None, zh, &rt, &toast, &cb);
        });
    }
    let add_node = gtk4::Button::with_label(tr(zh, "+ 添加单节点", "+ Single Node"));
    add_node.add_css_class("manis-secondary-btn");
    add_node.add_css_class("manis-btn-xs");
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        add_node.connect_clicked(move |btn| {
            open_add_single_node_dialog(btn, zh, &rt, &toast, &cb);
        });
    }
    actions.append(&add_sub);
    actions.append(&add_node);
    body.append(&actions);

    if snap.config.subscriptions.is_empty() && snap.config.single_nodes.is_empty() {
        let empty = gtk4::Label::new(Some(tr(
            zh,
            "尚未添加订阅或单节点",
            "No subscriptions or single nodes",
        )));
        empty.set_halign(gtk4::Align::Start);
        empty.add_css_class("manis-caption");
        body.append(&empty);
        return body;
    }

    for sub in &snap.config.subscriptions {
        body.append(&build_subscription_inline_row(
            sub,
            zh,
            runtime,
            toast_overlay,
            on_state_changed,
        ));
    }
    for node in &snap.config.single_nodes {
        body.append(&build_single_node_inline_row(
            node,
            zh,
            runtime,
            on_state_changed,
        ));
    }
    body
}

fn build_subscription_inline_row(
    sub: &manis_service::control_api::protocol::RedactedSubscriptionData,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    row.add_css_class("manis-policy-row-divider");
    row.set_margin_top(6);

    let info = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    info.set_hexpand(true);
    let title = gtk4::Label::new(Some(&sub.name));
    title.set_halign(gtk4::Align::Start);
    title.add_css_class("manis-row-title");
    let host = sub.url_host.as_deref().unwrap_or("https");
    let dns_tag = if sub.custom_proxy_dns {
        format!(
            "{} ({})",
            tr(zh, "自定义 DoH", "Custom DoH"),
            sub.proxy_dns_count
        )
    } else if sub.proxy_dns_count > 0 {
        format!(
            "{} ({})",
            tr(zh, "订阅 DoH", "Sub DoH"),
            sub.proxy_dns_count
        )
    } else {
        tr(zh, "默认直连 DoH", "Default DoH").to_owned()
    };
    let meta = gtk4::Label::new(Some(&format!("{host} · {dns_tag}")));
    meta.set_halign(gtk4::Align::Start);
    meta.add_css_class("manis-caption");
    meta.add_css_class("manis-mono");
    info.append(&title);
    info.append(&meta);
    row.append(&info);

    let edit_btn = gtk4::Button::builder()
        .icon_name("emblem-system-symbolic")
        .tooltip_text(tr(zh, "编辑订阅与节点 DoH", "Edit subscription & Node DoH"))
        .valign(gtk4::Align::Center)
        .build();
    edit_btn.add_css_class("manis-quiet-icon-btn");
    {
        let sub_id = sub.id.clone();
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        edit_btn.connect_clicked(move |btn| {
            subscription_dialog::open_subscription_dialog(btn, Some(&sub_id), zh, &rt, &toast, &cb);
        });
    }
    row.append(&edit_btn);

    row.append(&build_subscription_refresh_icon_btn(
        sub.id.clone(),
        zh,
        runtime,
        toast_overlay,
        on_state_changed,
    ));

    let sw = gtk4::Switch::builder()
        .active(sub.enabled)
        .valign(gtk4::Align::Center)
        .build();
    {
        let sub_id = sub.id.clone();
        let rt = Rc::clone(runtime);
        let cb = Rc::clone(on_state_changed);
        sw.connect_state_set(move |_, enabled| {
            let _ = rt.borrow().dispatch(ServiceCommand::ToggleSubscription {
                id: sub_id.clone(),
                enabled,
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
        let sub_id = sub.id.clone();
        let rt = Rc::clone(runtime);
        let cb = Rc::clone(on_state_changed);
        del.connect_clicked(move |_| {
            let _ = rt
                .borrow()
                .dispatch(ServiceCommand::RemoveSubscription { id: sub_id.clone() });
            cb();
        });
    }
    row.append(&del);
    row
}

fn build_subscription_refresh_icon_btn(
    sub_id: String,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Button {
    let refresh_btn = gtk4::Button::from_icon_name("view-refresh-symbolic");
    refresh_btn.add_css_class("manis-quiet-icon-btn");
    refresh_btn.set_valign(gtk4::Align::Center);
    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    refresh_btn.connect_clicked(move |btn| {
        btn.set_sensitive(false);
        let rx = rt.borrow().spawn_subscription_refresh(sub_id.clone());
        let btn_c = btn.clone();
        let toast_c = toast.clone();
        let cb_c = Rc::clone(&cb);
        glib::timeout_add_local(Duration::from_millis(120), move || match rx.try_recv() {
            Ok(resp) => {
                btn_c.set_sensitive(true);
                if resp.ok {
                    toast_c.add_toast(crate::views::make_toast(tr(zh, "订阅已刷新", "Refreshed")));
                    cb_c();
                } else if let Some(err) = resp.error {
                    toast_c.add_toast(crate::views::make_toast(&err.message));
                }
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

fn build_single_node_inline_row(
    node: &manis_service::control_api::protocol::RedactedSingleNodeData,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    row.add_css_class("manis-policy-row-divider");
    row.set_margin_top(6);

    let title = gtk4::Label::new(Some(&node.name));
    title.set_halign(gtk4::Align::Start);
    title.set_hexpand(true);
    title.add_css_class("manis-row-title");
    row.append(&title);

    row.append(&make_pill(tr(zh, "单节点", "Single"), "manis-pill-muted"));

    let sw = gtk4::Switch::builder()
        .active(node.enabled)
        .valign(gtk4::Align::Center)
        .build();
    {
        let node_id = node.id.clone();
        let rt = Rc::clone(runtime);
        let cb = Rc::clone(on_state_changed);
        sw.connect_state_set(move |_, enabled| {
            let _ = rt.borrow().dispatch(ServiceCommand::ToggleSingleNode {
                id: node_id.clone(),
                enabled,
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
        let node_id = node.id.clone();
        let rt = Rc::clone(runtime);
        let cb = Rc::clone(on_state_changed);
        del.connect_clicked(move |_| {
            let _ = rt.borrow().dispatch(ServiceCommand::RemoveSingleNode {
                id: node_id.clone(),
            });
            cb();
        });
    }
    row.append(&del);
    row
}

fn build_rule_sources_body(
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let body = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    body.add_css_class("manis-disclosure-body");

    let actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    actions.set_halign(gtk4::Align::End);
    let sync_btn = gtk4::Button::with_label(tr(zh, "同步全部", "Sync All"));
    sync_btn.add_css_class("manis-secondary-btn");
    sync_btn.add_css_class("manis-btn-xs");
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
                    "规则源已同步",
                    "Rule sources synced",
                )));
                cb();
            } else if let Some(err) = resp.error {
                toast.add_toast(crate::views::make_toast(&err.message));
            }
        });
    }
    let add_btn = gtk4::Button::with_label(tr(zh, "+ 添加规则源", "+ Add Source"));
    add_btn.add_css_class("manis-secondary-btn");
    add_btn.add_css_class("manis-btn-xs");
    {
        let targets = rules::build_policy_targets(snap);
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        add_btn.connect_clicked(move |btn| {
            rules_dialogs::open_remote_source_dialog(btn, zh, &targets, &rt, &toast, &cb);
        });
    }
    actions.append(&sync_btn);
    actions.append(&add_btn);
    body.append(&actions);

    if snap.rules.remote_sources.is_empty() {
        let empty = gtk4::Label::new(Some(tr(zh, "尚未添加远程规则源", "No remote rule sources")));
        empty.set_halign(gtk4::Align::Start);
        empty.add_css_class("manis-caption");
        body.append(&empty);
        return body;
    }

    for src in &snap.rules.remote_sources {
        body.append(&build_remote_rule_inline_row(
            src,
            zh,
            runtime,
            on_state_changed,
        ));
    }
    body
}

fn build_remote_rule_inline_row(
    src: &manis_service::control_api::protocol::RemoteRuleSourceData,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    row.add_css_class("manis-policy-row-divider");
    row.set_margin_top(6);

    let info = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    info.set_hexpand(true);
    let title = gtk4::Label::new(Some(&src.name));
    title.set_halign(gtk4::Align::Start);
    title.add_css_class("manis-row-title");
    let meta = gtk4::Label::new(Some(&format!(
        "{} {}",
        src.rule_count,
        tr(zh, "条规则", "rules")
    )));
    meta.set_halign(gtk4::Align::Start);
    meta.add_css_class("manis-caption");
    info.append(&title);
    info.append(&meta);
    row.append(&info);

    row.append(&make_pill(&src.target_policy, "manis-pill-muted"));

    let sw = gtk4::Switch::builder()
        .active(src.enabled)
        .valign(gtk4::Align::Center)
        .build();
    {
        let id = src.id.clone();
        let rt = Rc::clone(runtime);
        let cb = Rc::clone(on_state_changed);
        sw.connect_state_set(move |_, enabled| {
            let _ = rt.borrow().dispatch(ServiceCommand::ToggleRuleBlock {
                block_id: format!("remote:{id}"),
                enabled,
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
        let id = src.id.clone();
        let rt = Rc::clone(runtime);
        let cb = Rc::clone(on_state_changed);
        del.connect_clicked(move |_| {
            let _ = rt
                .borrow()
                .dispatch(ServiceCommand::RemoveRemoteRuleSource { id: id.clone() });
            cb();
        });
    }
    row.append(&del);
    row
}

fn build_about_section(
    snap: &ServiceWorkspaceSnapshot,
    zh: bool,
    toast_overlay: &adw::ToastOverlay,
) -> gtk4::Box {
    let section = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    section.append(&make_section_heading(tr(zh, "关于", "About")));

    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    card.add_css_class("manis-grouped-card");

    let actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let check_btn = gtk4::Button::with_label(tr(zh, "检查更新", "Check Updates"));
    check_btn.add_css_class("manis-secondary-btn");
    {
        let toast = toast_overlay.clone();
        check_btn.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            let rx = LinuxRuntime::spawn_app_update_check(zh);
            poll_text_result(rx, btn.clone(), toast.clone());
        });
    }
    let repo_btn = gtk4::Button::with_label("GitHub");
    repo_btn.add_css_class("manis-secondary-btn");
    repo_btn.connect_clicked(move |btn| {
        let parent_win = btn.root().and_downcast::<gtk4::Window>();
        gtk4::UriLauncher::new(manis_service::app_update::REPOSITORY_URL).launch(
            parent_win.as_ref(),
            gtk4::gio::Cancellable::NONE,
            |_| {},
        );
    });
    actions.append(&check_btn);
    actions.append(&repo_btn);

    card.append(&make_grouped_row(
        "dialog-information-symbolic",
        &format!("Manis {}", snap.status.app_version),
        &actions,
        false,
    ));
    section.append(&card);
    section
}

fn poll_text_result(
    rx: async_channel::Receiver<Result<String, String>>,
    btn: gtk4::Button,
    toast: adw::ToastOverlay,
) {
    glib::timeout_add_local(Duration::from_millis(120), move || match rx.try_recv() {
        Ok(Ok(msg)) => {
            btn.set_sensitive(true);
            toast.add_toast(crate::views::make_toast(&msg));
            glib::ControlFlow::Break
        }
        Ok(Err(err)) => {
            btn.set_sensitive(true);
            toast.add_toast(crate::views::make_toast(&err));
            glib::ControlFlow::Break
        }
        Err(async_channel::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(async_channel::TryRecvError::Closed) => {
            btn.set_sensitive(true);
            glib::ControlFlow::Break
        }
    });
}

fn open_add_single_node_dialog(
    parent: &impl IsA<gtk4::Widget>,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let dialog = adw::Dialog::builder()
        .title(tr(zh, "添加单节点", "Add Single Node"))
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
        .placeholder_text(tr(
            zh,
            "节点名称，例如 Tokyo-Reality",
            "Name, e.g. Tokyo-Reality",
        ))
        .build();
    let link_entry = gtk4::Entry::builder()
        .placeholder_text("vless://uuid@host:443?...")
        .build();
    let save_btn = gtk4::Button::with_label(tr(zh, "保存节点", "Save Node"));
    save_btn.add_css_class("manis-primary-btn");
    save_btn.set_halign(gtk4::Align::End);
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        let dlg = dialog.clone();
        let n_c = name_entry.clone();
        let l_c = link_entry.clone();
        save_btn.connect_clicked(move |_| {
            let name = n_c.text().trim().to_owned();
            let link = l_c.text().trim().to_owned();
            if name.is_empty() || link.is_empty() {
                toast.add_toast(crate::views::make_toast(tr(
                    zh,
                    "请填写节点名称与分享链接",
                    "Enter both node name and share link",
                )));
                return;
            }
            let resp = rt.borrow().dispatch(ServiceCommand::UpsertSingleNode {
                id: None,
                name,
                link,
                enabled: true,
            });
            if resp.ok {
                toast.add_toast(crate::views::make_toast(tr(
                    zh,
                    "单节点已保存",
                    "Single node saved",
                )));
                cb();
                dlg.close();
            } else if let Some(err) = resp.error {
                toast.add_toast(crate::views::make_toast(&err.message));
            }
        });
    }

    form.append(&name_entry);
    form.append(&link_entry);
    form.append(&save_btn);
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.present(Some(parent));
}
