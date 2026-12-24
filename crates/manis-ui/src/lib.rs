// A rendering token set is intentionally a small `Copy` value threaded through every view
// builder. Passing it by value keeps those builders readable and matches gpui's own style.
#![allow(clippy::trivially_copy_pass_by_ref)]

mod app;
mod assets;
mod components;
mod smooth_scroll;
mod subscription_input;
mod theme;
mod tray;

#[cfg(test)]
pub(crate) use manis_service::config_jsonc;
#[cfg(target_os = "macos")]
pub(crate) use manis_service::macos_privileged;
pub(crate) use manis_service::{
    app_update, auto_connect, autostart, brand, config_backup, control_api, core_update,
    diagnostics, kernel, localization, manual_rule, memory, mihomo, rule_source, subscription,
    system_proxy, telemetry,
};

pub use app::ManisApp;
#[cfg(feature = "snapshot-fixtures")]
pub use app::windows::{
    AuxiliaryKind as UtilityWindowFixture, fixture_root as utility_window_fixture_root,
};
pub use assets::Assets;
#[cfg(feature = "snapshot-fixtures")]
pub use components::button_gallery_fixture;
pub use manis_cli::try_run_from_env as try_run_cli;
pub use tray::{install as install_tray, install_control_api, open_window, show_or_open_window};

/// GPUI wrapper around `manis_service::single_instance::SingleInstance`.
pub struct SingleInstance(manis_service::single_instance::SingleInstance);

struct GpuiInstanceLock {
    _file: std::fs::File,
}

impl gpui::Global for GpuiInstanceLock {}

impl SingleInstance {
    /// Whether this process should continue starting the application.
    #[must_use]
    pub const fn is_primary(&self) -> bool {
        self.0.is_primary()
    }

    /// Moves the single-instance lock into the GPUI application and listens for activation
    /// requests from secondary launches.
    pub fn install(self, cx: &mut gpui::App) {
        let Some((directory, lock)) = self.0.into_parts() else {
            return;
        };
        cx.set_global(GpuiInstanceLock { _file: lock });
        let executor = cx.background_executor().clone();
        cx.spawn(async move |cx| {
            loop {
                executor
                    .timer(manis_service::single_instance::POLL_INTERVAL)
                    .await;
                let directory_for_check = directory.clone();
                let activated = executor
                    .spawn(async move {
                        manis_service::single_instance::take_activation_request(
                            &directory_for_check,
                        )
                    })
                    .await;
                if activated {
                    cx.update(tray::show_or_open_window);
                }
            }
        })
        .detach();
    }
}

/// Claims the application-wide single-instance lock.
#[must_use]
pub fn claim_single_instance() -> SingleInstance {
    SingleInstance(manis_service::single_instance::claim())
}

/// Returns the version embedded by the packaging workflow.
#[must_use]
pub fn version() -> &'static str {
    manis_service::version()
}

struct ManisRootView {
    app: gpui::Entity<ManisApp>,
    focus: gpui::FocusHandle,
    _drag_escape: gpui::Subscription,
}

impl gpui::Render for ManisRootView {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{InteractiveElement as _, ParentElement as _, Styled as _, div};

        div()
            .id("manis-main-window")
            .key_context("ManisWindow")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    if cx.stop_active_drag(window) {
                        cx.stop_propagation();
                        return;
                    }
                    if this.app.update(cx, app::ManisApp::clear_topology_pins) {
                        cx.stop_propagation();
                    }
                } else if event.keystroke.key == "v"
                    && !event.keystroke.modifiers.modified()
                    && this.focus.is_focused(window)
                    && this
                        .app
                        .update(cx, app::ManisApp::toggle_active_workspace_view)
                {
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &app::windows::ShowSettings, _, cx| {
                this.app.update(cx, app::ManisApp::open_settings);
            }))
            .relative()
            .size_full()
            .child(self.app.clone())
    }
}

/// Builds the common application host used by both native windows and visual tests.
pub fn root(
    app: gpui::Entity<ManisApp>,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<gpui_component::Root>,
) -> gpui_component::Root {
    use gpui::AppContext as _;

    app.update(cx, |app, cx| app.attach_window(window, cx));
    let view = cx.new(|cx| {
        let drag_escape_app = app.clone();
        let drag_escape = cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key == "escape" && cx.stop_active_drag(window) {
                drag_escape_app.update(cx, app::ManisApp::cancel_rule_group_drag);
                cx.stop_propagation();
            }
        });
        ManisRootView {
            app,
            focus: cx.focus_handle(),
            _drag_escape: drag_escape,
        }
    });
    let focus = view.read(cx).focus.clone();
    window.focus(&focus, cx);
    gpui_component::Root::new(view, window, cx)
}

pub fn init(cx: &mut gpui::App) {
    gpui_component::init(cx);
    app::windows::init(cx);
    theme::sync_component_theme(theme::Theme::light(), false, None, cx);
}
