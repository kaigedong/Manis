//! Native Linux `StatusNotifierItem` (`ksni`) system tray for GNOME, KDE, Waybar, and Hyprland.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use ksni::blocking::{Handle, TrayMethods as _};
use ksni::menu::{CheckmarkItem, MenuItem, StandardItem};
use ksni::{Icon, OfflineReason};
use manis_core::{ProxyMode, RoutingMode};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Resolvers, Tree};

use crate::model::tr;

const TRAY_SVG: &[u8] = include_bytes!("../../../assets/brand/manis-tray-template.svg");
const TRAY_ICON_SIZE: u32 = 48;

/// User actions emitted from the `StatusNotifierItem` tray menu back to the GTK main loop.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TrayAction {
    ToggleWindow(Option<String>),
    ShowWindow(Option<String>),
    SetProxyMode(ProxyMode),
    SetRoutingMode(RoutingMode),
    Quit,
}

/// Snapshot mirrored into the Linux tray menu.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TrayState {
    pub zh: bool,
    pub proxy_mode: ProxyMode,
    pub routing_mode: RoutingMode,
}

/// Handle to the running Linux `ksni` tray item.
pub struct LinuxTrayHandle {
    handle: Handle<ManisTrayItem>,
    events: Receiver<TrayAction>,
    host_available: Arc<AtomicBool>,
}

impl LinuxTrayHandle {
    /// Spawns the `StatusNotifierItem` service on the session D-Bus.
    ///
    /// # Errors
    ///
    /// Returns an error message if D-Bus tray registration fails.
    pub fn spawn(initial: TrayState) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        // `ksni` 0.3 does NOT call `watcher_online()` when `StatusNotifierWatcher` is already
        // running at startup — it only invokes `watcher_offline()` if registration fails with
        // `ServiceUnknown` or the watcher disappears later. Start as `true` so close-to-tray
        // works immediately whenever a tray host is present.
        let host_available = Arc::new(AtomicBool::new(true));
        let item = ManisTrayItem {
            events: tx,
            host_available: Arc::clone(&host_available),
            state: initial,
            icon_pixmap: render_tray_argb_icon(TRAY_ICON_SIZE),
        };
        let handle = item
            .assume_sni_available(true)
            .spawn()
            .map_err(|error| format!("system tray unavailable: {error}"))?;
        Ok(Self {
            handle,
            events: rx,
            host_available,
        })
    }

    /// Returns `true` if a `StatusNotifierWatcher` (e.g. Waybar, Quickshell, `AppIndicator`) is active.
    #[must_use]
    pub fn host_available(&self) -> bool {
        self.host_available.load(Ordering::Relaxed)
    }

    /// Drains pending tray menu actions without blocking the GTK main thread.
    pub fn drain_events(&self) -> Vec<TrayAction> {
        self.events.try_iter().collect()
    }

    /// Updates menu checkmarks and labels when proxy or routing mode changes.
    pub fn sync(&self, state: TrayState) {
        self.handle.update(|tray| tray.state = state);
    }
}

impl Drop for LinuxTrayHandle {
    fn drop(&mut self) {
        self.handle.shutdown();
    }
}

struct ManisTrayItem {
    events: Sender<TrayAction>,
    host_available: Arc<AtomicBool>,
    state: TrayState,
    icon_pixmap: Vec<Icon>,
}

impl ManisTrayItem {
    fn emit(&self, action: TrayAction) {
        let _ = self.events.send(action);
    }
}

impl ksni::Tray for ManisTrayItem {
    fn id(&self) -> String {
        "dev.manis.app".to_owned()
    }

    fn title(&self) -> String {
        "Manis".to_owned()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.icon_pixmap.clone()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.emit(TrayAction::ToggleWindow(
            ksni::current_xdg_activation_token(),
        ));
    }

    fn watcher_online(&self) {
        self.host_available.store(true, Ordering::Relaxed);
    }

    fn watcher_offline(&self, _reason: OfflineReason) -> bool {
        self.host_available.store(false, Ordering::Relaxed);
        true
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let zh = self.state.zh;
        vec![
            StandardItem {
                label: tr(zh, "打开 Manis 主窗口", "Open Manis").to_owned(),
                activate: Box::new(|tray: &mut Self| {
                    tray.emit(TrayAction::ShowWindow(ksni::current_xdg_activation_token()));
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            CheckmarkItem {
                label: tr(zh, "代理：关闭", "Proxy: Off").to_owned(),
                checked: self.state.proxy_mode == ProxyMode::Off,
                activate: Box::new(|tray: &mut Self| {
                    tray.emit(TrayAction::SetProxyMode(ProxyMode::Off));
                }),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: tr(zh, "代理：系统代理", "Proxy: System").to_owned(),
                checked: self.state.proxy_mode == ProxyMode::System,
                activate: Box::new(|tray: &mut Self| {
                    tray.emit(TrayAction::SetProxyMode(ProxyMode::System));
                }),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: tr(zh, "代理：TUN 接管", "Proxy: TUN").to_owned(),
                checked: self.state.proxy_mode == ProxyMode::Tun,
                activate: Box::new(|tray: &mut Self| {
                    tray.emit(TrayAction::SetProxyMode(ProxyMode::Tun));
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            CheckmarkItem {
                label: tr(zh, "分流：规则模式", "Routing: Rule").to_owned(),
                checked: self.state.routing_mode == RoutingMode::Rule,
                activate: Box::new(|tray: &mut Self| {
                    tray.emit(TrayAction::SetRoutingMode(RoutingMode::Rule));
                }),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: tr(zh, "分流：全局模式", "Routing: Global").to_owned(),
                checked: self.state.routing_mode == RoutingMode::Global,
                activate: Box::new(|tray: &mut Self| {
                    tray.emit(TrayAction::SetRoutingMode(RoutingMode::Global));
                }),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: tr(zh, "分流：直连模式", "Routing: Direct").to_owned(),
                checked: self.state.routing_mode == RoutingMode::Direct,
                activate: Box::new(|tray: &mut Self| {
                    tray.emit(TrayAction::SetRoutingMode(RoutingMode::Direct));
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: tr(zh, "退出 Manis", "Quit Manis").to_owned(),
                activate: Box::new(|tray: &mut Self| tray.emit(TrayAction::Quit)),
                ..Default::default()
            }
            .into(),
        ]
    }
}

fn render_tray_argb_icon(size_px: u32) -> Vec<Icon> {
    let Ok(tree) = Tree::from_data(TRAY_SVG, &Options::default(), &Resolvers::default()) else {
        return Vec::new();
    };
    let Some(mut pixmap) = Pixmap::new(size_px, size_px) else {
        return Vec::new();
    };
    let svg_size = tree.size();
    #[allow(clippy::cast_precision_loss)]
    let target = size_px as f32;
    let sx = target / svg_size.width().max(1.0);
    let sy = target / svg_size.height().max(1.0);
    resvg::render(&tree, Transform::from_scale(sx, sy), &mut pixmap.as_mut());

    // ksni expects network-byte-order ARGB32 (A, R, G, B).
    let mut argb = Vec::with_capacity(pixmap.data().len());
    for pixel in pixmap.pixels() {
        let c = pixel.demultiply();
        argb.push(c.alpha());
        argb.push(c.red());
        argb.push(c.green());
        argb.push(c.blue());
    }
    let Ok(dim) = i32::try_from(size_px) else {
        return Vec::new();
    };
    vec![Icon {
        width: dim,
        height: dim,
        data: argb,
    }]
}
