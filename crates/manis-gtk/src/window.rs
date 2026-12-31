//! Main Libadwaita `AdwApplicationWindow` + `AdwNavigationSplitView` shell with seamless flat
//! chrome, live sidebar telemetry card, non-destructive 2s telemetry updates, single-instance raise
//! watcher, and 5 aligned workspaces.

use std::cell::RefCell;
use std::env;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use manis_core::{ProxyMode, RoutingMode};
use manis_service::single_instance::{SingleInstance, SingleInstanceGuard};

use crate::model::{
    ThemePreference, WorkspaceTab, format_rate, is_chinese_language, proxy_mode_label, tr,
};
use crate::runtime::LinuxRuntime;
use crate::theme::{apply_theme, brand_mark_texture, load_theme_preference, save_theme_preference};
use crate::tray::{LinuxTrayHandle, TrayAction, TrayState};
use crate::views::{self, RefreshSlot};

type NavLabels = Rc<RefCell<Vec<(WorkspaceTab, gtk4::Label)>>>;
type TabRefreshers = Vec<(WorkspaceTab, Rc<dyn Fn()>)>;
type MountedViews = (TabRefreshers, Rc<dyn Fn()>, Rc<dyn Fn()>);

struct CommandBarWidgets {
    title_label: gtk4::Label,
    meta_pill: gtk4::Label,
    proxy_bar: gtk4::Box,
    proxy_buttons: Vec<(ProxyMode, gtk4::ToggleButton)>,
    routing_buttons: Vec<(RoutingMode, gtk4::ToggleButton)>,
    theme_btn: gtk4::Button,
    syncing: Arc<AtomicBool>,
}

struct SidebarTelemetryWidgets {
    dot: gtk4::Box,
    mode_label: gtk4::Label,
    route_pill: gtk4::Label,
    global_exit_label: gtk4::Label,
    rates_label: gtk4::Label,
    core_label: gtk4::Label,
    activity_badge: gtk4::Label,
    command_bar: Option<CommandBarWidgets>,
}

/// Constructs and presents the Manis 3.0 native Linux desktop window.
pub fn build_main_window(
    app: &adw::Application,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    single_instance: &Rc<RefCell<Option<SingleInstance>>>,
) {
    let window = build_application_window(app);

    let initial_theme = load_theme_preference(runtime.borrow().store_dir());
    let theme_pref = Rc::new(RefCell::new(initial_theme));
    apply_theme(&window, initial_theme);
    install_theme_listener(&window, &theme_pref);

    let toast_overlay = adw::ToastOverlay::new();
    let split_view = build_split_view(&window);
    let stack = gtk4::Stack::builder()
        .transition_type(gtk4::StackTransitionType::None)
        .vhomogeneous(false)
        .hhomogeneous(false)
        .build();

    let refresh_all_slot: RefreshSlot = Rc::new(RefCell::new(None));
    let on_state_changed: Rc<dyn Fn()> = {
        let slot = Rc::clone(&refresh_all_slot);
        Rc::new(move || {
            if let Some(cb) = slot.borrow().as_ref() {
                cb();
            }
        })
    };
    let on_apply_theme: Rc<dyn Fn(ThemePreference)> = {
        let win_weak = window.downgrade();
        let pref_cell = Rc::clone(&theme_pref);
        let rt_c = Rc::clone(runtime);
        Rc::new(move |pref| {
            *pref_cell.borrow_mut() = pref;
            save_theme_preference(rt_c.borrow().store_dir(), pref);
            if let Some(win) = win_weak.upgrade() {
                apply_theme(&win, pref);
            }
        })
    };

    let (state_refreshers, nodes_tick, activity_tick) = mount_workspace_views(
        &stack,
        runtime,
        &toast_overlay,
        &theme_pref,
        &on_apply_theme,
        &on_state_changed,
    );

    let initial_zh = is_chinese_language(&runtime.borrow().snapshot().language);
    let (sidebar_box, nav_list, nav_labels, mut telemetry_widgets) = build_sidebar(initial_zh);
    let command_bar = mount_navigation_pages(
        &split_view,
        &sidebar_box,
        &stack,
        &nav_list,
        initial_zh,
        runtime,
        &toast_overlay,
        &theme_pref,
        &on_apply_theme,
        &on_state_changed,
    );
    telemetry_widgets.command_bar = Some(command_bar);
    let telemetry_widgets = Rc::new(telemetry_widgets);

    select_initial_look_tab(&nav_list);

    toast_overlay.set_child(Some(&split_view));
    window.set_content(Some(&toast_overlay));

    let tray_handle = spawn_tray(runtime);
    let update_chrome = build_chrome_updater(
        runtime,
        &stack,
        &nav_labels,
        &telemetry_widgets,
        &tray_handle,
        &theme_pref,
    );
    let refresh_all = build_active_tab_refresher(&stack, &update_chrome, state_refreshers);
    *refresh_all_slot.borrow_mut() = Some(Rc::clone(&refresh_all));
    refresh_all();

    let on_telemetry_tick: Rc<dyn Fn()> = {
        let chrome = Rc::clone(&update_chrome);
        let stack_c = stack.clone();
        let win_weak = window.downgrade();
        Rc::new(move || {
            chrome();
            if win_weak.upgrade().is_none_or(|win| !win.is_visible()) {
                return;
            }
            match stack_c.visible_child_name().as_deref() {
                Some(id) if id == WorkspaceTab::Nodes.id() => nodes_tick(),
                Some(id) if id == WorkspaceTab::Activity.id() => activity_tick(),
                _ => {}
            }
        })
    };

    install_close_to_tray(&window, &tray_handle);
    install_background_timers(
        app,
        &window,
        runtime,
        single_instance,
        &tray_handle,
        &toast_overlay,
        &refresh_all,
        &on_telemetry_tick,
    );
    window.present();
}

fn build_application_window(app: &adw::Application) -> adw::ApplicationWindow {
    let title = if env::var_os("MANIS_STORE_DIR").is_some() {
        "Manis (Preview)"
    } else {
        "Manis"
    };
    adw::ApplicationWindow::builder()
        .application(app)
        .title(title)
        .default_width(1160)
        .default_height(760)
        .width_request(360)
        .height_request(520)
        .build()
}

fn select_initial_look_tab(nav_list: &gtk4::ListBox) {
    if let Ok(tab_id) = env::var("MANIS_LOOK_TAB")
        && let Some(tab) = WorkspaceTab::from_id(&tab_id)
        && let Some(idx) = WorkspaceTab::ALL.iter().position(|t| *t == tab)
        && let Ok(row_idx) = i32::try_from(idx)
        && let Some(row) = nav_list.row_at_index(row_idx)
    {
        nav_list.select_row(Some(&row));
    }
}

fn install_theme_listener(
    window: &adw::ApplicationWindow,
    theme_pref: &Rc<RefCell<ThemePreference>>,
) {
    let win_weak = window.downgrade();
    let pref_c = Rc::clone(theme_pref);
    adw::StyleManager::default().connect_dark_notify(move |_| {
        if let Some(win) = win_weak.upgrade()
            && *pref_c.borrow() == ThemePreference::System
        {
            apply_theme(&win, ThemePreference::System);
        }
    });
}

fn build_split_view(window: &adw::ApplicationWindow) -> adw::NavigationSplitView {
    let split_view = adw::NavigationSplitView::builder()
        .min_sidebar_width(196.0)
        .max_sidebar_width(228.0)
        .build();
    let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        760.0,
        adw::LengthUnit::Sp,
    ));
    breakpoint.add_setter(&split_view, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(breakpoint);
    split_view
}

fn mount_workspace_views(
    stack: &gtk4::Stack,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    theme_pref: &Rc<RefCell<ThemePreference>>,
    on_apply_theme: &Rc<dyn Fn(ThemePreference)>,
    on_state_changed: &Rc<dyn Fn()>,
) -> MountedViews {
    let (nodes_w, r_nodes, tick_nodes) =
        views::nodes::build_nodes_view(runtime, toast_overlay, on_state_changed);
    let (rules_w, r_rules) = views::rules::build_rules_view(
        Rc::clone(runtime),
        toast_overlay.clone(),
        Rc::clone(on_state_changed),
    );
    let (activity_w, r_activity, tick_activity) =
        views::activity::build_activity_view(runtime, toast_overlay, on_state_changed);
    let (diag_w, r_diag) = views::diagnostics::build_diagnostics_view(runtime, toast_overlay);
    let (settings_w, r_settings) = views::settings::build_settings_view(
        Rc::clone(runtime),
        toast_overlay.clone(),
        Rc::clone(theme_pref),
        Rc::clone(on_apply_theme),
        Rc::clone(on_state_changed),
    );

    stack.add_named(&nodes_w, Some(WorkspaceTab::Nodes.id()));
    stack.add_named(&rules_w, Some(WorkspaceTab::Rules.id()));
    stack.add_named(&activity_w, Some(WorkspaceTab::Activity.id()));
    stack.add_named(&diag_w, Some(WorkspaceTab::Diagnostics.id()));
    stack.add_named(&settings_w, Some(WorkspaceTab::Settings.id()));

    (
        vec![
            (WorkspaceTab::Nodes, r_nodes),
            (WorkspaceTab::Rules, r_rules),
            (WorkspaceTab::Activity, r_activity),
            (WorkspaceTab::Diagnostics, r_diag),
            (WorkspaceTab::Settings, r_settings),
        ],
        tick_nodes,
        tick_activity,
    )
}

fn build_sidebar(
    initial_zh: bool,
) -> (gtk4::Box, gtk4::ListBox, NavLabels, SidebarTelemetryWidgets) {
    let sidebar_box = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(6)
        .build();
    sidebar_box.add_css_class("manis-sidebar");

    let sidebar_header = adw::HeaderBar::builder()
        .show_end_title_buttons(false)
        .build();
    sidebar_header.add_css_class("manis-flat-header");
    let brand_row = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(7)
        .margin_start(6)
        .build();
    if let Some(tex) = brand_mark_texture(20) {
        let img = gtk4::Picture::for_paintable(&tex);
        img.set_size_request(20, 20);
        img.set_can_shrink(true);
        img.set_valign(gtk4::Align::Center);
        brand_row.append(&img);
    }

    let brand_title = gtk4::Label::new(Some("Manis"));
    brand_title.add_css_class("manis-section-title");
    brand_row.append(&brand_title);

    let ver_pill = views::make_pill("3.0", "manis-pill-muted");
    ver_pill.add_css_class("manis-mono");
    brand_row.append(&ver_pill);

    sidebar_header.pack_start(&brand_row);
    sidebar_header.set_title_widget(Some(&gtk4::Box::new(gtk4::Orientation::Horizontal, 0)));
    sidebar_box.append(&sidebar_header);

    let nav_list = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::Single)
        .vexpand(true)
        .build();
    nav_list.add_css_class("manis-nav-list");

    let nav_labels: NavLabels = Rc::new(RefCell::new(Vec::new()));
    let activity_badge = views::make_pill("0", "manis-pill-muted");
    activity_badge.add_css_class("manis-mono");
    activity_badge.set_visible(false);

    for tab in WorkspaceTab::ALL {
        let row_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(10)
            .build();
        row_box.append(&gtk4::Image::from_icon_name(tab.icon_name()));
        let label = gtk4::Label::new(Some(tab.title(initial_zh)));
        label.set_halign(gtk4::Align::Start);
        label.set_hexpand(true);
        row_box.append(&label);
        if tab == WorkspaceTab::Activity {
            row_box.append(&activity_badge);
        }
        let row = gtk4::ListBoxRow::builder().child(&row_box).build();
        row.set_widget_name(tab.id());
        nav_list.append(&row);
        nav_labels.borrow_mut().push((tab, label));
    }
    if let Some(first) = nav_list.row_at_index(0) {
        nav_list.select_row(Some(&first));
    }
    sidebar_box.append(&nav_list);

    let (status_card, dot, mode_label, route_pill, global_exit_label, rates_label, core_label) =
        build_sidebar_status_card(initial_zh);
    sidebar_box.append(&status_card);

    let telemetry = SidebarTelemetryWidgets {
        dot,
        mode_label,
        route_pill,
        global_exit_label,
        rates_label,
        core_label,
        activity_badge,
        command_bar: None,
    };
    (sidebar_box, nav_list, nav_labels, telemetry)
}

type SidebarCardTuple = (
    gtk4::Box,
    gtk4::Box,
    gtk4::Label,
    gtk4::Label,
    gtk4::Label,
    gtk4::Label,
    gtk4::Label,
);

fn build_sidebar_status_card(initial_zh: bool) -> SidebarCardTuple {
    let card = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(3)
        .margin_start(8)
        .margin_end(8)
        .margin_bottom(10)
        .build();
    card.add_css_class("manis-subtle-panel");

    let top = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    dot.set_valign(gtk4::Align::Center);
    dot.add_css_class("manis-status-dot-off");
    top.append(&dot);

    let mode_label = gtk4::Label::new(Some(tr(initial_zh, "未接管", "Standby")));
    mode_label.set_halign(gtk4::Align::Start);
    mode_label.set_hexpand(true);
    mode_label.add_css_class("manis-caption");
    top.append(&mode_label);

    let route_pill = views::make_pill("RULE", "manis-pill-accent");
    route_pill.add_css_class("manis-mono");
    top.append(&route_pill);
    card.append(&top);

    let global_exit_label =
        gtk4::Label::new(Some(tr(initial_zh, "未选择全局出口", "No global exit")));
    global_exit_label.set_halign(gtk4::Align::Start);
    global_exit_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    global_exit_label.add_css_class("manis-row-title");
    card.append(&global_exit_label);

    let rates_label = gtk4::Label::new(Some("↓ 0 B/s   ↑ 0 B/s"));
    rates_label.set_halign(gtk4::Align::Start);
    rates_label.add_css_class("manis-caption");
    rates_label.add_css_class("manis-mono");
    card.append(&rates_label);

    let core_label = gtk4::Label::new(Some("Mihomo"));
    core_label.set_halign(gtk4::Align::Start);
    core_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    core_label.add_css_class("manis-caption");
    core_label.add_css_class("manis-mono");
    card.append(&core_label);

    (
        card,
        dot,
        mode_label,
        route_pill,
        global_exit_label,
        rates_label,
        core_label,
    )
}

#[allow(clippy::too_many_arguments)]
fn mount_navigation_pages(
    split_view: &adw::NavigationSplitView,
    sidebar_box: &gtk4::Box,
    stack: &gtk4::Stack,
    nav_list: &gtk4::ListBox,
    initial_zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    theme_pref: &Rc<RefCell<ThemePreference>>,
    on_apply_theme: &Rc<dyn Fn(ThemePreference)>,
    on_state_changed: &Rc<dyn Fn()>,
) -> CommandBarWidgets {
    let header_bar = adw::HeaderBar::new();
    header_bar.add_css_class("manis-command-bar");
    header_bar.set_title_widget(Some(&gtk4::Box::new(gtk4::Orientation::Horizontal, 0)));

    let left_box = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .margin_start(6)
        .build();
    let title_label = gtk4::Label::new(Some(WorkspaceTab::Nodes.title(initial_zh)));
    title_label.add_css_class("manis-section-title");
    left_box.append(&title_label);

    let meta_pill = gtk4::Label::new(None);
    meta_pill.add_css_class("manis-caption");
    meta_pill.add_css_class("manis-mono");
    meta_pill.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    left_box.append(&meta_pill);
    header_bar.pack_start(&left_box);

    let syncing = Arc::new(AtomicBool::new(false));
    let (proxy_bar, proxy_buttons) = build_command_proxy_bar(
        initial_zh,
        runtime,
        toast_overlay,
        on_state_changed,
        &syncing,
    );
    let (routing_bar, routing_buttons) = build_command_routing_bar(
        initial_zh,
        runtime,
        toast_overlay,
        on_state_changed,
        &syncing,
    );
    let theme_btn =
        build_command_theme_button(initial_zh, theme_pref, on_apply_theme, on_state_changed);

    let right_box = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(6)
        .build();
    right_box.append(&proxy_bar);
    right_box.append(&routing_bar);
    right_box.append(&theme_btn);
    header_bar.pack_end(&right_box);

    let content_toolbar = adw::ToolbarView::new();
    content_toolbar.add_css_class("manis-content-page");
    content_toolbar.add_top_bar(&header_bar);
    content_toolbar.set_content(Some(stack));

    let sidebar_page = adw::NavigationPage::builder()
        .title("Manis")
        .child(sidebar_box)
        .build();
    let content_page = adw::NavigationPage::builder()
        .title(WorkspaceTab::Nodes.title(initial_zh))
        .child(&content_toolbar)
        .build();

    split_view.set_sidebar(Some(&sidebar_page));
    split_view.set_content(Some(&content_page));

    let stack_c = stack.clone();
    let split_c = split_view.clone();
    let cb_c = Rc::clone(on_state_changed);
    let title_c = title_label.clone();
    let rt_c = Rc::clone(runtime);
    nav_list.connect_row_selected(move |_, row| {
        if let Some(row) = row {
            let id = row.widget_name();
            if stack_c.visible_child_name().as_deref() != Some(id.as_str()) {
                stack_c.set_visible_child_name(&id);
            }
            let zh = rt_c.borrow().is_chinese();
            if let Some(tab) = WorkspaceTab::ALL.iter().find(|t| t.id() == id.as_str()) {
                let label = tab.title(zh);
                content_page.set_title(label);
                set_label_if_changed(&title_c, label);
            }
            split_c.set_show_content(true);
            cb_c();
        }
    });

    CommandBarWidgets {
        title_label,
        meta_pill,
        proxy_bar,
        proxy_buttons,
        routing_buttons,
        theme_btn,
        syncing,
    }
}

fn build_command_proxy_bar(
    initial_zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
    syncing: &Arc<AtomicBool>,
) -> (gtk4::Box, Vec<(ProxyMode, gtk4::ToggleButton)>) {
    let bar = views::make_segmented_box();
    bar.add_css_class("manis-segmented-compact");
    let mut first: Option<gtk4::ToggleButton> = None;
    let mut buttons = Vec::new();
    for (mode, label) in [
        (ProxyMode::Off, tr(initial_zh, "关闭", "Off")),
        (ProxyMode::System, tr(initial_zh, "系统代理", "System")),
        (ProxyMode::Tun, "TUN"),
    ] {
        let btn = gtk4::ToggleButton::with_label(label);
        if let Some(ref head) = first {
            btn.set_group(Some(head));
        } else {
            first = Some(btn.clone());
        }
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        let guard = Arc::clone(syncing);
        btn.connect_toggled(move |b| {
            if guard.load(Ordering::Relaxed) || !b.is_active() || rt.borrow().proxy_mode() == mode {
                return;
            }
            trigger_proxy_mode_switch(mode, &rt, &toast, &cb);
        });
        bar.append(&btn);
        buttons.push((mode, btn));
    }
    (bar, buttons)
}

fn build_command_routing_bar(
    initial_zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
    syncing: &Arc<AtomicBool>,
) -> (gtk4::Box, Vec<(RoutingMode, gtk4::ToggleButton)>) {
    let bar = views::make_segmented_box();
    bar.add_css_class("manis-segmented-compact");
    let mut first: Option<gtk4::ToggleButton> = None;
    let mut buttons = Vec::new();
    for (mode, label) in [
        (RoutingMode::Rule, tr(initial_zh, "规则", "Rule")),
        (RoutingMode::Global, tr(initial_zh, "全局", "Global")),
        (RoutingMode::Direct, tr(initial_zh, "直连", "Direct")),
    ] {
        let btn = gtk4::ToggleButton::with_label(label);
        if let Some(ref head) = first {
            btn.set_group(Some(head));
        } else {
            first = Some(btn.clone());
        }
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        let guard = Arc::clone(syncing);
        btn.connect_toggled(move |b| {
            if guard.load(Ordering::Relaxed) || !b.is_active() {
                return;
            }
            let current = parse_routing_mode(&rt.borrow().snapshot().status.routing_mode);
            if current == mode {
                return;
            }
            let resp = rt.borrow().set_routing_mode(mode);
            if !resp.ok
                && let Some(err) = resp.error
            {
                toast.add_toast(crate::views::make_toast(&err.message));
            }
            cb();
        });
        bar.append(&btn);
        buttons.push((mode, btn));
    }
    (bar, buttons)
}

fn build_command_theme_button(
    initial_zh: bool,
    theme_pref: &Rc<RefCell<ThemePreference>>,
    on_apply_theme: &Rc<dyn Fn(ThemePreference)>,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Button {
    let theme_btn = gtk4::Button::builder()
        .icon_name("weather-clear-night-symbolic")
        .tooltip_text(tr(initial_zh, "切换外观配色", "Cycle Theme Palette"))
        .valign(gtk4::Align::Center)
        .build();
    theme_btn.add_css_class("manis-quiet-icon-btn");
    let pref_c = Rc::clone(theme_pref);
    let apply_c = Rc::clone(on_apply_theme);
    let refresh_c = Rc::clone(on_state_changed);
    theme_btn.connect_clicked(move |_| {
        let next = pref_c.borrow().next();
        apply_c(next);
        refresh_c();
    });
    theme_btn
}

fn spawn_tray(runtime: &Rc<RefCell<LinuxRuntime>>) -> Rc<RefCell<Option<LinuxTrayHandle>>> {
    if env::var_os("MANIS_STORE_DIR").is_some() {
        return Rc::new(RefCell::new(None));
    }
    let initial_tray = {
        let rt = runtime.borrow();
        let snap = rt.snapshot();
        TrayState {
            zh: is_chinese_language(&snap.language),
            proxy_mode: rt.proxy_mode(),
            routing_mode: parse_routing_mode(&snap.status.routing_mode),
        }
    };
    Rc::new(RefCell::new(LinuxTrayHandle::spawn(initial_tray).ok()))
}

fn build_chrome_updater(
    runtime: &Rc<RefCell<LinuxRuntime>>,
    stack: &gtk4::Stack,
    nav_labels: &NavLabels,
    telemetry: &Rc<SidebarTelemetryWidgets>,
    tray_handle: &Rc<RefCell<Option<LinuxTrayHandle>>>,
    theme_pref: &Rc<RefCell<ThemePreference>>,
) -> Rc<dyn Fn()> {
    let rt = Rc::clone(runtime);
    let stack_c = stack.clone();
    let labels = Rc::clone(nav_labels);
    let tel = Rc::clone(telemetry);
    let tray = Rc::clone(tray_handle);
    let pref = Rc::clone(theme_pref);

    Rc::new(move || {
        let (snap, proxy_mode, switching_proxy, rates) = {
            let r = rt.borrow();
            (
                r.snapshot(),
                r.proxy_mode(),
                r.is_switching_proxy(),
                r.live_rates(),
            )
        };
        let zh = is_chinese_language(&snap.language);
        let routing_mode = parse_routing_mode(&snap.status.routing_mode);
        let connected = proxy_mode != ProxyMode::Off;

        for (tab, label) in labels.borrow().iter() {
            set_label_if_changed(label, tab.title(zh));
        }

        if connected {
            tel.dot.remove_css_class("manis-status-dot-off");
            tel.dot.add_css_class("manis-status-dot-ok");
        } else {
            tel.dot.remove_css_class("manis-status-dot-ok");
            tel.dot.add_css_class("manis-status-dot-off");
        }

        set_label_if_changed(
            &tel.mode_label,
            proxy_mode_label(&snap.status.proxy_mode, zh),
        );
        set_label_if_changed(&tel.route_pill, &snap.status.routing_mode.to_uppercase());
        set_label_if_changed(
            &tel.global_exit_label,
            snap.policies
                .global_target
                .as_deref()
                .unwrap_or_else(|| tr(zh, "未选择全局出口", "No global exit")),
        );
        set_label_if_changed(
            &tel.rates_label,
            &format!("↓ {}   ↑ {}", format_rate(rates.0), format_rate(rates.1)),
        );
        let core_ver = snap.status.core_version.as_deref().unwrap_or("Mihomo");
        set_label_if_changed(
            &tel.core_label,
            &format!(
                "{core_ver} · {} {}",
                snap.status.active_connections,
                tr(zh, "连接", "conns")
            ),
        );

        let conns = snap.status.active_connections;
        tel.activity_badge.set_visible(conns > 0);
        if conns > 0 {
            set_label_if_changed(&tel.activity_badge, &conns.to_string());
        }

        if let Some(bar) = tel.command_bar.as_ref() {
            sync_command_bar(
                bar,
                &stack_c,
                &snap,
                proxy_mode,
                switching_proxy,
                routing_mode,
                *pref.borrow(),
                zh,
            );
        }

        if let Some(t) = tray.borrow().as_ref() {
            t.sync(TrayState {
                zh,
                proxy_mode,
                routing_mode,
            });
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn sync_command_bar(
    bar: &CommandBarWidgets,
    stack: &gtk4::Stack,
    snap: &manis_service::service::ServiceWorkspaceSnapshot,
    proxy_mode: ProxyMode,
    switching_proxy: bool,
    routing_mode: RoutingMode,
    theme: ThemePreference,
    zh: bool,
) {
    let active_tab = stack
        .visible_child_name()
        .as_deref()
        .and_then(WorkspaceTab::from_id)
        .unwrap_or(WorkspaceTab::Nodes);
    set_label_if_changed(&bar.title_label, active_tab.title(zh));

    let total_nodes: usize = snap.node_sources.iter().map(|s| s.nodes.len()).sum();
    let meta = match active_tab {
        WorkspaceTab::Nodes => format!(
            "{} {} · {} {} · {} {}",
            snap.policies.groups.len(),
            tr(zh, "策略组", "groups"),
            snap.node_sources.len(),
            tr(zh, "来源", "sources"),
            total_nodes,
            tr(zh, "节点", "nodes"),
        ),
        WorkspaceTab::Rules => format!(
            "{} {} · FINAL {}",
            snap.rules.group_order.len(),
            tr(zh, "规则组", "groups"),
            if snap.rules.final_target.is_empty() {
                "DIRECT"
            } else {
                snap.rules.final_target.as_str()
            },
        ),
        WorkspaceTab::Activity => format!(
            "{} {}",
            snap.status.active_connections,
            tr(zh, "活跃连接", "active connections")
        ),
        WorkspaceTab::Diagnostics => "Explain · DNS · Audit · Logs".to_owned(),
        WorkspaceTab::Settings => format!(
            "{} · {}",
            theme.label(zh),
            snap.status.core_version.as_deref().unwrap_or("Mihomo")
        ),
    };
    set_label_if_changed(&bar.meta_pill, &meta);
    bar.meta_pill.set_visible(!meta.is_empty());

    bar.syncing.store(true, Ordering::Relaxed);
    bar.proxy_bar.set_sensitive(!switching_proxy);
    for (mode, btn) in &bar.proxy_buttons {
        let label = match mode {
            ProxyMode::Off => tr(zh, "关闭", "Off"),
            ProxyMode::System => tr(zh, "系统代理", "System"),
            ProxyMode::Tun => "TUN",
        };
        if btn.label().as_deref() != Some(label) {
            btn.set_label(label);
        }
        if btn.is_active() != (*mode == proxy_mode) {
            btn.set_active(*mode == proxy_mode);
        }
    }
    for (mode, btn) in &bar.routing_buttons {
        let label = match mode {
            RoutingMode::Rule => tr(zh, "规则", "Rule"),
            RoutingMode::Global => tr(zh, "全局", "Global"),
            RoutingMode::Direct => tr(zh, "直连", "Direct"),
        };
        if btn.label().as_deref() != Some(label) {
            btn.set_label(label);
        }
        if btn.is_active() != (*mode == routing_mode) {
            btn.set_active(*mode == routing_mode);
        }
    }
    bar.syncing.store(false, Ordering::Relaxed);

    bar.theme_btn.set_tooltip_text(Some(&format!(
        "{}: {}",
        tr(zh, "当前配色", "Theme"),
        theme.label(zh)
    )));
}

fn set_label_if_changed(label: &gtk4::Label, next: &str) {
    if label.text().as_str() != next {
        label.set_text(next);
    }
}

fn build_active_tab_refresher(
    stack: &gtk4::Stack,
    update_chrome: &Rc<dyn Fn()>,
    view_refreshers: TabRefreshers,
) -> Rc<dyn Fn()> {
    let stack_c = stack.clone();
    let chrome = Rc::clone(update_chrome);
    Rc::new(move || {
        chrome();
        let active_tab = stack_c
            .visible_child_name()
            .as_deref()
            .and_then(WorkspaceTab::from_id)
            .unwrap_or(WorkspaceTab::Nodes);
        for (tab, refresh_view) in &view_refreshers {
            if *tab == active_tab {
                refresh_view();
                break;
            }
        }
    })
}

fn install_close_to_tray(
    window: &adw::ApplicationWindow,
    tray_handle: &Rc<RefCell<Option<LinuxTrayHandle>>>,
) {
    let tray_c = Rc::clone(tray_handle);
    window.connect_close_request(move |win| {
        let has_tray = tray_c
            .borrow()
            .as_ref()
            .is_some_and(LinuxTrayHandle::host_available);
        if has_tray {
            win.set_visible(false);
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn install_background_timers(
    app: &adw::Application,
    window: &adw::ApplicationWindow,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    single_instance: &Rc<RefCell<Option<SingleInstance>>>,
    tray_handle: &Rc<RefCell<Option<LinuxTrayHandle>>>,
    toast_overlay: &adw::ToastOverlay,
    refresh_all: &Rc<dyn Fn()>,
    on_telemetry_tick: &Rc<dyn Fn()>,
) {
    let raise_requested = Arc::new(AtomicBool::new(false));
    let instance_guard: Option<SingleInstanceGuard> =
        single_instance.borrow_mut().take().and_then(|inst| {
            let flag = Arc::clone(&raise_requested);
            inst.spawn_watcher(move || {
                flag.store(true, Ordering::Release);
            })
        });

    {
        let tray_c = Rc::clone(tray_handle);
        let rt_c = Rc::clone(runtime);
        let toast_c = toast_overlay.clone();
        let refresh_c = Rc::clone(refresh_all);
        let win_weak = window.downgrade();
        let app_weak = app.downgrade();
        let raise_flag = Arc::clone(&raise_requested);
        glib::timeout_add_local(Duration::from_millis(250), move || {
            let _keep_guard = &instance_guard;
            let Some(win) = win_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if raise_flag.swap(false, Ordering::AcqRel) {
                present_from_tray(&win, None, &refresh_c);
            }
            let actions: Vec<TrayAction> = tray_c
                .borrow()
                .as_ref()
                .map(LinuxTrayHandle::drain_events)
                .unwrap_or_default();
            for action in actions {
                handle_tray_action(action, &win, &app_weak, &rt_c, &toast_c, &refresh_c);
            }
            glib::ControlFlow::Continue
        });
    }

    {
        let rt_c = Rc::clone(runtime);
        let tick_c = Rc::clone(on_telemetry_tick);
        let refresh_c = Rc::clone(refresh_all);
        let win_weak = window.downgrade();
        glib::timeout_add_local(Duration::from_secs(2), move || {
            if win_weak.upgrade().is_none() {
                return glib::ControlFlow::Break;
            }
            if rt_c.borrow().take_ui_refresh_needed() {
                rt_c.borrow().invalidate_snapshot_cache();
                refresh_c();
            }
            if let Some(rx) = rt_c.borrow().spawn_live_poll() {
                let rt_done = Rc::clone(&rt_c);
                let tick_done = Rc::clone(&tick_c);
                let refresh_done = Rc::clone(&refresh_c);
                let win_done = win_weak.clone();
                glib::MainContext::default().spawn_local(async move {
                    if let Ok((down, up)) = rx.recv().await
                        && win_done.upgrade().is_some()
                    {
                        rt_done.borrow_mut().apply_polled_totals(down, up);
                        if rt_done.borrow().take_ui_refresh_needed() {
                            refresh_done();
                        } else {
                            tick_done();
                        }
                    }
                });
            }
            glib::ControlFlow::Continue
        });
    }
}

fn present_from_tray(
    win: &adw::ApplicationWindow,
    activation_token: Option<&str>,
    refresh: &Rc<dyn Fn()>,
) {
    if let Some(token) = activation_token
        && !token.is_empty()
    {
        win.set_startup_id(token);
    }
    win.set_visible(true);
    win.present();
    refresh();
}

fn handle_tray_action(
    action: TrayAction,
    win: &adw::ApplicationWindow,
    app_weak: &glib::WeakRef<adw::Application>,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    refresh: &Rc<dyn Fn()>,
) {
    match action {
        TrayAction::ToggleWindow(token) => {
            if win.is_visible() {
                win.set_visible(false);
            } else {
                present_from_tray(win, token.as_deref(), refresh);
            }
        }
        TrayAction::ShowWindow(token) => {
            present_from_tray(win, token.as_deref(), refresh);
        }
        TrayAction::SetProxyMode(mode) => {
            trigger_proxy_mode_switch(mode, runtime, toast_overlay, refresh);
        }
        TrayAction::SetRoutingMode(mode) => {
            let _ = runtime.borrow().set_routing_mode(mode);
            refresh();
        }
        TrayAction::Quit => {
            if let Some(app_inst) = app_weak.upgrade() {
                app_inst.quit();
            }
        }
    }
}

fn trigger_proxy_mode_switch(
    mode: ProxyMode,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let rx_opt = runtime.borrow().spawn_set_proxy_mode(mode);
    let Some(rx) = rx_opt else {
        on_state_changed();
        return;
    };
    on_state_changed();
    let rt_done = Rc::clone(runtime);
    let toast_done = toast_overlay.clone();
    let cb_done = Rc::clone(on_state_changed);
    glib::MainContext::default().spawn_local(async move {
        if let Ok(result) = rx.recv().await {
            rt_done.borrow_mut().reset_rate_counters();
            match result {
                Ok(msg) => toast_done.add_toast(crate::views::make_toast(&msg)),
                Err(err) => toast_done.add_toast(crate::views::make_toast(&err)),
            }
        } else {
            rt_done.borrow().invalidate_snapshot_cache();
        }
        cb_done();
    });
}

fn parse_routing_mode(wire: &str) -> RoutingMode {
    match wire.trim().to_ascii_lowercase().as_str() {
        "global" => RoutingMode::Global,
        "direct" => RoutingMode::Direct,
        _ => RoutingMode::Rule,
    }
}
