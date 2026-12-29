use std::time::Duration;

use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, Entity, Global, QuitMode, TitlebarOptions,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, px, size,
};
use manis_core::ProxyMode;
#[cfg(not(target_os = "linux"))]
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
};

use crate::{
    ManisApp,
    app::ProxyModeBlock,
    assets,
    diagnostics::{LogLevel, record_event},
    localization::{Language, Localizer, copy},
    mihomo,
    theme::LayoutMetric,
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux::ManisTray;

#[cfg(not(target_os = "linux"))]
const SHOW_MENU_ID: &str = "manis.tray.show";
#[cfg(not(target_os = "linux"))]
const ABOUT_MENU_ID: &str = "manis.tray.about";
#[cfg(not(target_os = "linux"))]
const QUIT_MENU_ID: &str = "manis.tray.quit";
#[cfg(not(target_os = "linux"))]
const SYSTEM_PROXY_MENU_ID: &str = "manis.tray.proxy.system";
#[cfg(not(target_os = "linux"))]
const TUN_PROXY_MENU_ID: &str = "manis.tray.proxy.tun";
const TRAY_EVENT_INTERVAL: Duration = Duration::from_millis(100);
// 44px matches 2x Retina at tray-icon's 22pt macOS menu bar cap (`MAX_ICON_HEIGHT`).
#[cfg(target_os = "macos")]
const TRAY_ICON_SIZE: u32 = 44;
#[cfg(not(target_os = "macos"))]
const TRAY_ICON_SIZE: u32 = 64;

#[cfg(not(target_os = "linux"))]
struct ManisTray {
    _icon: TrayIcon,
    show_id: MenuId,
    about: MenuItem,
    quit_id: MenuId,
    system_proxy: CheckMenuItem,
    tun_proxy: CheckMenuItem,
    synced: Option<TrayProxySnapshot>,
}

/// Everything the tray check items render, so an unchanged tick costs one comparison instead of
/// four platform menu calls.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TrayProxySnapshot {
    language: Language,
    active: ProxyMode,
    system_block: Option<ProxyModeBlock>,
    tun_block: Option<ProxyModeBlock>,
}

impl Global for ManisTray {}

/// Keeps the product state alive while the native window is closed to the status item.
///
/// A window owns only a presentation of this entity. The application-global handle continues to
/// own the managed kernel and proxy lifecycle until the user explicitly quits Manis.
struct GlobalManisApp(Entity<ManisApp>);

impl Global for GlobalManisApp {}

fn manis_app(cx: &mut App) -> Entity<ManisApp> {
    if let Some(app) = cx.try_global::<GlobalManisApp>() {
        return app.0.clone();
    }
    let app = cx.new(ManisApp::new_with_lifecycle);
    cx.set_global(GlobalManisApp(app.clone()));
    app
}

struct ControlApiGuard {
    _handle: crate::control_api::ControlServerHandle,
    _dispatch_task: gpui::Task<()>,
}

impl Global for ControlApiGuard {}

/// Installs the local same-user Control API server backed by the global `ManisApp`.
pub fn install_control_api(cx: &mut App) {
    if let Some(directory) = crate::control_api::default_store_dir() {
        let app = manis_app(cx);
        let (req_tx, req_rx) = async_channel::bounded::<(
            crate::control_api::ControlRequest,
            async_channel::Sender<crate::control_api::ControlResponse>,
        )>(64);
        let Some(handle) = crate::control_api::start_server(&directory, move |request| {
            let (reply_tx, reply_rx) = async_channel::bounded(1);
            if req_tx.send_blocking((request, reply_tx)).is_err() {
                return crate::control_api::ControlResponse::err(
                    crate::control_api::ResponseSource::LiveDaemon,
                    "daemon_shutting_down",
                    "Manis daemon is shutting down",
                );
            }
            reply_rx.recv_blocking().unwrap_or_else(|_| {
                crate::control_api::ControlResponse::err(
                    crate::control_api::ResponseSource::LiveDaemon,
                    "daemon_shutting_down",
                    "Manis daemon stopped before answering request",
                )
            })
        }) else {
            return;
        };
        let dispatch_task = cx.spawn(async move |cx| {
            while let Ok((request, reply_tx)) = req_rx.recv().await {
                let response = cx
                    .update(|cx| app.update(cx, |app, cx| app.handle_control_request(request, cx)));
                let _ = reply_tx.send(response).await;
            }
        });
        cx.set_global(ControlApiGuard {
            _handle: handle,
            _dispatch_task: dispatch_task,
        });
    }
}

/// Opens the main Manis window, or activates it if it is already open.
pub fn show_or_open_window(cx: &mut App) {
    if let Err(error) = try_show_or_open_window(cx) {
        record_event(
            LogLevel::Error,
            "tray.window.open_failed",
            error.to_string(),
        );
    }
}

fn try_show_or_open_window(cx: &mut App) -> gpui::Result<()> {
    open_window(cx)?;
    cx.activate(true);
    Ok(())
}

fn main_window(cx: &mut App) -> Option<AnyWindowHandle> {
    cx.windows().into_iter().find(|window| {
        window.downcast::<gpui_component::Root>().is_some()
            && !crate::app::windows::is_auxiliary(*window, cx)
    })
}

fn log_tray_error(event: &'static str, error: impl std::fmt::Display) {
    record_event(LogLevel::Error, event, error.to_string());
}

/// Opens the Manis main window, focusing it when it already exists.
///
/// # Errors
/// Returns the GPUI platform error when the native window cannot be created.
pub fn open_window(cx: &mut App) -> gpui::Result<()> {
    if let Some(window) = main_window(cx)
        && window
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        cx.activate(true);
        return Ok(());
    }
    let window_size = size(px(1420.0), px(900.0));
    let bounds = Bounds::centered(None, window_size, cx);
    let app = manis_app(cx);
    cx.open_window(main_window_options(bounds), move |window, cx| {
        cx.new(|cx| crate::root(app, window, cx))
    })?;
    Ok(())
}

fn main_window_options(bounds: Bounds<gpui::Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(crate::brand::PRODUCT_NAME.into()),
            // Integrate the title bar with our opaque chrome; this does not enable blur.
            appears_transparent: true,
            ..Default::default()
        }),
        window_background: WindowBackgroundAppearance::Opaque,
        window_min_size: Some(size(
            LayoutMetric::MinWindowWidth.px(),
            LayoutMetric::MinWindowHeight.px(),
        )),
        is_resizable: true,
        focus: true,
        ..Default::default()
    }
}

/// Installs the native status icon and its menu.
///
/// The icon is created after GPUI's platform event loop has started, which is required by
/// `tray-icon` on macOS and by the native event-loop integration on Windows. Linux uses a
/// D-Bus `StatusNotifierItem` service instead of a GTK event loop.
///
/// # Errors
/// Returns a redacted message when the platform tray cannot be initialized.
pub fn install(cx: &mut App) -> Result<(), &'static str> {
    let store = mihomo::imported_subscription_store_dir().ok();
    install_with_language(cx, Localizer::load(store.as_deref()).language())
}

/// Installs the native status icon and its menu with labels for the selected language.
///
/// # Errors
/// Returns a redacted message when the platform tray cannot be initialized.
pub(crate) fn install_with_language(cx: &mut App, language: Language) -> Result<(), &'static str> {
    #[cfg(target_os = "linux")]
    let tray = ManisTray::new(language)?;
    #[cfg(not(target_os = "linux"))]
    let tray = create_native_tray(language)?;

    cx.set_global(tray);
    // Only hide on close while a status item is actually shown. A native tray that was created
    // successfully always is; the Linux item may be installed before the desktop's
    // `StatusNotifierWatcher` exists (the login-time launch), so its close behavior follows the
    // host instead of the install result.
    #[cfg(target_os = "linux")]
    apply_close_to_tray(cx);
    #[cfg(not(target_os = "linux"))]
    cx.set_quit_mode(QuitMode::Explicit);

    let timer = cx.background_executor().clone();
    cx.spawn(async move |cx| {
        loop {
            timer.timer(TRAY_EVENT_INTERVAL).await;
            let should_quit = cx.update(drain_menu_events);
            if should_quit {
                break;
            }
        }
    })
    .detach();
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn create_native_tray(language: Language) -> Result<ManisTray, &'static str> {
    let show = MenuItem::with_id(
        SHOW_MENU_ID,
        language.localized(copy::tray::OPEN_MANIS),
        true,
        None,
    );
    let status = MenuItem::new(
        language.localized(copy::tray::RULE_ROUTING_STATUS_IS_AVAILABLE_IN_THE_MAIN_WINDOW),
        false,
        None,
    );
    // Both entries start disabled and unchecked; the event loop enables them once a controller is
    // connected, so the tray never offers a switch that would be rejected.
    let system_proxy = CheckMenuItem::with_id(
        SYSTEM_PROXY_MENU_ID,
        proxy_mode_menu_label(language, ProxyMode::System),
        false,
        false,
        None,
    );
    let tun_proxy = CheckMenuItem::with_id(
        TUN_PROXY_MENU_ID,
        proxy_mode_menu_label(language, ProxyMode::Tun),
        false,
        false,
        None,
    );
    let separator = PredefinedMenuItem::separator();
    let proxy_separator = PredefinedMenuItem::separator();
    let about = MenuItem::with_id(
        ABOUT_MENU_ID,
        language.localized(copy::tray::ABOUT_MANIS),
        true,
        None,
    );
    let quit = MenuItem::with_id(
        QUIT_MENU_ID,
        language.localized(copy::tray::QUIT_MANIS),
        true,
        None,
    );
    let menu = Menu::with_items(&[
        &show,
        &status,
        &proxy_separator,
        &system_proxy,
        &tun_proxy,
        &separator,
        &about,
        &quit,
    ])
    .map_err(|_error| language.localized(copy::tray::COULD_NOT_CREATE_THE_SYSTEM_TRAY_MENU))?;
    let icon = Icon::from_rgba(manis_icon_rgba(), TRAY_ICON_SIZE, TRAY_ICON_SIZE)
        .map_err(|_error| language.localized(copy::tray::COULD_NOT_CREATE_THE_SYSTEM_TRAY_ICON))?;
    let tray = TrayIconBuilder::new()
        .with_id("manis.status")
        .with_tooltip(language.localized(copy::tray::MANIS_RULE_ROUTING))
        .with_menu(Box::new(menu));
    #[cfg(target_os = "macos")]
    let tray = tray.with_icon_templated(icon);
    #[cfg(not(target_os = "macos"))]
    let tray = tray.with_icon(icon);
    let tray = tray
        .build()
        .map_err(|_error| language.localized(copy::tray::SYSTEM_TRAY_IS_UNAVAILABLE))?;

    Ok(ManisTray {
        _icon: tray,
        show_id: show.id().clone(),
        about,
        quit_id: quit.id().clone(),
        system_proxy,
        tun_proxy,
        synced: None,
    })
}

#[cfg(not(target_os = "linux"))]
fn drain_menu_events(cx: &mut App) -> bool {
    let (show_id, about_id, quit_id, system_id, tun_id) = {
        let tray = cx.global::<ManisTray>();
        (
            tray.show_id.clone(),
            tray.about.id().clone(),
            tray.quit_id.clone(),
            tray.system_proxy.id().clone(),
            tray.tun_proxy.id().clone(),
        )
    };
    let mut should_quit = false;
    while let Ok(event) = MenuEvent::receiver().try_recv() {
        if event.id == show_id {
            show_or_open_window(cx);
        } else if event.id == about_id {
            open_about_dialog(cx);
        } else if event.id == quit_id {
            should_quit = true;
        } else if event.id == system_id {
            request_proxy_mode(cx, ProxyMode::System);
        } else if event.id == tun_id {
            request_proxy_mode(cx, ProxyMode::Tun);
        }
    }
    if should_quit {
        cx.quit();
        return true;
    }
    sync_proxy_menu(cx);
    false
}

#[cfg(target_os = "linux")]
fn drain_menu_events(cx: &mut App) -> bool {
    // The desktop's StatusNotifier host can appear or disappear at any time: it is usually still
    // starting when a login-time instance installs the item, and a shell restart drops it again.
    apply_close_to_tray(cx);
    let events = cx.global::<ManisTray>().events();
    for event in events {
        match event {
            linux::TrayAction::Show => show_or_open_window(cx),
            linux::TrayAction::About => open_about_dialog(cx),
            linux::TrayAction::Quit => {
                cx.quit();
                return true;
            }
            linux::TrayAction::ProxyMode(mode) => request_proxy_mode(cx, mode),
        }
    }
    sync_proxy_menu(cx);
    false
}

/// Keeps GPUI's close behavior in step with whether the item is actually shown.
///
/// Hiding into an unreachable tray would strand the application, so a missing host keeps the normal
/// "closing the last window quits" behavior until the host registers the item.
#[cfg(target_os = "linux")]
fn apply_close_to_tray(cx: &mut App) {
    let available = cx.global::<ManisTray>().host_available();
    let changed = {
        let tray = cx.global_mut::<ManisTray>();
        if tray.close_to_tray == Some(available) {
            false
        } else {
            tray.close_to_tray = Some(available);
            true
        }
    };
    if !changed {
        return;
    }
    cx.set_quit_mode(if available {
        QuitMode::Explicit
    } else {
        QuitMode::Default
    });
    if available {
        record_event(
            LogLevel::Info,
            "tray.host.available",
            "the status item host is showing Manis; closing the window hides it",
        );
    } else {
        record_event(
            LogLevel::Warn,
            "tray.host.unavailable",
            "no status item host is reachable yet; closing the last window quits Manis",
        );
    }
}

/// Applies the mode a tray check item stands for, clearing it when it is already active.
///
/// `muda` flips the check mark as soon as the item is clicked. The following sync pass restores
/// the mark to the mode that is actually in effect, so a switch that fails or is still running
/// never reads as applied.
fn request_proxy_mode(cx: &mut App, selected: ProxyMode) {
    let app = manis_app(cx);
    app.update(cx, |app, cx| app.toggle_proxy_mode(selected, cx));
}

fn open_about_dialog(cx: &mut App) {
    if let Err(error) = try_open_about_dialog(cx) {
        log_tray_error("tray.about.open_failed", error);
    }
}

fn try_open_about_dialog(cx: &mut App) -> gpui::Result<()> {
    let app = manis_app(cx);
    if let Some(window) = main_window(cx)
        && open_about_dialog_in_window(window, &app, cx).is_ok()
    {
        cx.activate(true);
        return Ok(());
    }

    let window_size = size(px(1420.0), px(900.0));
    let bounds = Bounds::centered(None, window_size, cx);
    let root_app = app.clone();
    let window = cx.open_window(main_window_options(bounds), move |window, cx| {
        cx.new(|cx| crate::root(root_app, window, cx))
    })?;
    let window: AnyWindowHandle = window.into();
    open_about_dialog_in_window(window, &app, cx)?;
    cx.activate(true);
    Ok(())
}

fn open_about_dialog_in_window(
    window: AnyWindowHandle,
    app: &Entity<ManisApp>,
    cx: &mut App,
) -> gpui::Result<()> {
    window.update(cx, |_, window, cx| {
        window.activate_window();
        app.update(cx, |app, cx| app.open_about_dialog(window, cx));
    })?;
    Ok(())
}

/// Mirrors the live proxy mode onto the tray check items.
fn sync_proxy_menu(cx: &mut App) {
    let Some(app) = cx.try_global::<GlobalManisApp>().map(|app| app.0.clone()) else {
        return;
    };
    let snapshot = {
        let app = app.read(cx);
        let active = app.active_proxy_mode();
        TrayProxySnapshot {
            language: app.language(),
            active,
            // Each reason is read for the switch that click would actually request, so turning a
            // mode off stays available even when turning it on would not be.
            system_block: app.proxy_mode_block(active.toggled(ProxyMode::System)),
            tun_block: app.proxy_mode_block(active.toggled(ProxyMode::Tun)),
        }
    };

    let tray = cx.global_mut::<ManisTray>();
    if tray.synced == Some(snapshot) {
        return;
    }
    tray.synced = Some(snapshot);
    #[cfg(target_os = "linux")]
    tray.sync(snapshot);
    #[cfg(not(target_os = "linux"))]
    {
        tray.about
            .set_text(snapshot.language.localized(copy::tray::ABOUT_MANIS));
        for (item, mode, block) in [
            (&tray.system_proxy, ProxyMode::System, snapshot.system_block),
            (&tray.tun_proxy, ProxyMode::Tun, snapshot.tun_block),
        ] {
            item.set_checked(snapshot.active == mode);
            item.set_enabled(block.is_none());
            item.set_text(tray_menu_label(snapshot.language, mode, block));
        }
    }
}

fn proxy_mode_menu_label(language: Language, mode: ProxyMode) -> &'static str {
    match mode {
        ProxyMode::Off => language.localized(copy::common::OFF),
        ProxyMode::System => language.localized(copy::common::SYSTEM_PROXY),
        ProxyMode::Tun => language.localized(copy::common::TUN_PROXY),
    }
}

fn tray_menu_label(language: Language, mode: ProxyMode, block: Option<ProxyModeBlock>) -> String {
    let label = proxy_mode_menu_label(language, mode);
    match block {
        None => label.to_owned(),
        Some(block) => format!("{label} — {}", block.tray_reason(language)),
    }
}

fn manis_icon_rgba() -> Vec<u8> {
    #[cfg(target_os = "macos")]
    let svg = assets::TRAY_TEMPLATE;
    #[cfg(not(target_os = "macos"))]
    let svg = assets::BRAND_MARK;
    render_svg_rgba(svg, TRAY_ICON_SIZE)
}

fn render_svg_rgba(svg: &[u8], size: u32) -> Vec<u8> {
    let options = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_data(svg, &options, &resolvers)
        .expect("embedded Manis brand SVG should parse");
    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(size, size).expect("tray icon dimensions should be non-zero");
    let source = tree.size();
    let target = f32::from(u16::try_from(size).expect("tray icon size fits in u16"));
    let transform =
        resvg::tiny_skia::Transform::from_scale(target / source.width(), target / source.height());
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for pixel in pixmap.pixels() {
        let color = pixel.demultiply();
        rgba.extend_from_slice(&[color.red(), color.green(), color.blue(), color.alpha()]);
    }
    rgba
}

#[cfg(test)]
mod tests {
    use gpui::{AnyWindowHandle, AppContext as _, WindowHandle};
    use gpui_component::WindowExt as _;

    use super::{
        GlobalManisApp, TRAY_ICON_SIZE, main_window_options, manis_icon_rgba, open_about_dialog,
        render_svg_rgba,
    };
    use crate::{ManisApp, assets};

    fn fixture_window(cx: &mut gpui::TestAppContext) -> (gpui::Entity<ManisApp>, AnyWindowHandle) {
        cx.update(crate::init);
        let mut app = None;
        let window: WindowHandle<gpui_component::Root> = cx.add_window(|window, cx| {
            let entity = cx.new(|_| ManisApp::with_fixture_controller("http://127.0.0.1:9090"));
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.expect("fixture app");
        cx.set_global(GlobalManisApp(app.clone()));
        (app, window.into())
    }

    fn fixture_app(cx: &mut gpui::TestAppContext) -> gpui::Entity<ManisApp> {
        cx.update(crate::init);
        let app =
            cx.update(|cx| cx.new(|_| ManisApp::with_fixture_controller("http://127.0.0.1:9090")));
        cx.set_global(GlobalManisApp(app.clone()));
        app
    }

    fn assert_global_app(cx: &gpui::TestAppContext, expected: &gpui::Entity<ManisApp>) {
        cx.read_global::<GlobalManisApp, _>(|global, _| {
            assert_eq!(&global.0, expected);
        });
    }

    fn assert_single_about_dialog(window: AnyWindowHandle, cx: &mut gpui::TestAppContext) {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        let mut window_cx = gpui::VisualTestContext::from_window(window, cx);
        window_cx.run_until_parked();
        window_cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(window_cx.debug_bounds("manis-about-content").is_some());

        window_cx.simulate_keystrokes("escape");
        window_cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert!(!window.has_active_dialog(cx), "one Escape closes About");
        });
    }

    #[gpui::test]
    fn tray_about_reuses_global_app_with_existing_window(cx: &mut gpui::TestAppContext) {
        let (app, window) = fixture_window(cx);
        cx.update(open_about_dialog);
        cx.update(open_about_dialog);

        assert_eq!(cx.windows(), vec![window]);
        assert_global_app(cx, &app);
        assert_single_about_dialog(window, cx);
    }

    #[gpui::test]
    fn tray_about_reuses_global_app_after_main_window_closed(cx: &mut gpui::TestAppContext) {
        let app = fixture_app(cx);
        assert!(cx.windows().is_empty());

        cx.update(open_about_dialog);
        cx.update(open_about_dialog);

        let windows = cx.windows();
        assert_eq!(windows.len(), 1);
        assert_global_app(cx, &app);
        assert_single_about_dialog(windows[0], cx);
    }

    #[gpui::test]
    fn reopening_the_main_window_creates_a_fresh_window(cx: &mut gpui::TestAppContext) {
        let (app, main) = fixture_window(cx);
        assert_eq!(cx.update(super::main_window), Some(main));
        cx.update_window(main, |_, window, _| window.remove_window())
            .unwrap();
        assert!(cx.windows().is_empty());
        assert!(cx.update(super::main_window).is_none());
        cx.update(super::show_or_open_window);
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 1);
        let reopened = cx.update(super::main_window).expect("reopened main window");
        assert_ne!(reopened.window_id(), main.window_id());
        assert_global_app(cx, &app);
    }

    #[test]
    fn main_window_uses_an_opaque_native_backdrop() {
        let options = main_window_options(gpui::Bounds::default());
        assert!(matches!(
            options.window_background,
            gpui::WindowBackgroundAppearance::Opaque
        ));
        assert!(options.titlebar.unwrap().appears_transparent);
    }

    #[test]
    fn tray_icon_is_rgba_and_contains_transparency() {
        let icon = manis_icon_rgba();
        assert_eq!(icon.len(), (TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4) as usize);
        assert!(icon.iter().skip(3).step_by(4).any(|alpha| *alpha == 0));
        assert!(icon.iter().skip(3).step_by(4).any(|alpha| *alpha == 255));
        // Anti-aliased vector rasterization produces partial alpha edges and/or layered tones.
        assert!(
            icon.iter()
                .skip(3)
                .step_by(4)
                .any(|alpha| (1..255).contains(alpha))
        );
    }

    #[test]
    fn both_tray_svg_variants_rasterize_cleanly() {
        let template = render_svg_rgba(assets::TRAY_TEMPLATE, 44);
        assert_eq!(template.len(), 44 * 44 * 4);
        // Template icon must stay transparent at corners and carry black-tinted pixels only.
        assert_eq!(template[3], 0);
        for pixel in template.as_chunks::<4>().0 {
            if pixel[3] > 0 {
                assert_eq!((pixel[0], pixel[1], pixel[2]), (0, 0, 0));
            }
        }
        assert!(
            template
                .iter()
                .skip(3)
                .step_by(4)
                .any(|alpha| (100..=145).contains(alpha)),
            "template should preserve the layered mountain opacity"
        );

        let full_color = render_svg_rgba(assets::BRAND_MARK, 64);
        assert_eq!(full_color.len(), 64 * 64 * 4);
        assert_eq!(full_color[3], 0);
        assert!(
            full_color
                .iter()
                .skip(3)
                .step_by(4)
                .any(|alpha| *alpha == 255)
        );
    }
}
