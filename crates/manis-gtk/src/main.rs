//! Manis 3.0 native Linux desktop application (`GTK4` + `Libadwaita`) and headless Agent CLI.

#[cfg(any(target_os = "linux", test))]
mod model;
#[cfg(target_os = "linux")]
mod runtime;
#[cfg(target_os = "linux")]
mod theme;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(target_os = "linux")]
mod views;
#[cfg(target_os = "linux")]
mod window;

use std::process::ExitCode;

fn main() -> ExitCode {
    // Always dispatch headless Agent CLI & MCP subcommands before initializing any display server.
    if let Some(code) = manis_cli::try_run_from_env() {
        return code;
    }

    #[cfg(target_os = "linux")]
    {
        run_linux_gtk()
    }

    #[cfg(not(target_os = "linux"))]
    {
        eprintln!("manis-gtk GUI is only supported on Linux; use CLI subcommands on this OS.");
        ExitCode::FAILURE
    }
}

#[cfg(target_os = "linux")]
fn run_linux_gtk() -> ExitCode {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::PoisonError;

    use gtk4::prelude::*;
    use libadwaita as adw;
    use manis_service::control_api::start_server;
    use manis_service::single_instance;

    let isolated_test_dir = std::env::var_os("MANIS_STORE_DIR").is_some();
    let instance = if isolated_test_dir {
        None
    } else {
        let claimed = single_instance::claim();
        if !claimed.is_primary() {
            return ExitCode::SUCCESS;
        }
        Some(claimed)
    };

    let Some(store_dir) = runtime::resolve_store_dir() else {
        eprintln!("manis-gtk: unable to resolve configuration directory");
        return ExitCode::FAILURE;
    };

    let linux_runtime = match runtime::LinuxRuntime::open(store_dir.clone()) {
        Ok(rt) => Rc::new(RefCell::new(rt)),
        Err(error) => {
            eprintln!("manis-gtk: failed to open ManisService: {error}");
            return ExitCode::FAILURE;
        }
    };

    // Start local same-user Control API server backed directly by the live ManisService.
    let service_for_api = linux_runtime.borrow().service_handle();
    let _control_server = start_server(&store_dir, move |request| {
        let mut guard = service_for_api
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.handle_control_request(request)
    });

    let app = if isolated_test_dir {
        adw::Application::builder()
            .application_id("dev.manis.app.preview")
            .flags(gtk4::gio::ApplicationFlags::NON_UNIQUE)
            .build()
    } else {
        adw::Application::builder()
            .application_id("dev.manis.app")
            .build()
    };

    let runtime_for_activate = Rc::clone(&linux_runtime);
    let instance_cell = Rc::new(RefCell::new(instance));
    let instance_for_activate = Rc::clone(&instance_cell);

    app.connect_activate(move |app| {
        if let Some(existing) = app
            .active_window()
            .or_else(|| app.windows().into_iter().next())
        {
            existing.set_visible(true);
            existing.present();
            return;
        }
        theme::install_css();
        window::build_main_window(app, &runtime_for_activate, &instance_for_activate);
    });

    let runtime_for_shutdown = Rc::clone(&linux_runtime);
    app.connect_shutdown(move |_| {
        runtime_for_shutdown.borrow_mut().shutdown();
    });

    install_unix_signal_shutdown(&app);

    let status = app.run_with_args::<&str>(&[]);
    if status == gtk4::glib::ExitCode::SUCCESS {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(target_os = "linux")]
fn install_unix_signal_shutdown(app: &libadwaita::Application) {
    use async_signal::{Signal, Signals};
    use gtk4::glib;
    use gtk4::glib::object::ObjectExt as _;
    use gtk4::prelude::ApplicationExt as _;
    use smol::stream::StreamExt as _;

    let Ok(mut signals) = Signals::new([Signal::Term, Signal::Int, Signal::Hup]) else {
        return;
    };
    let (tx, rx) = async_channel::bounded::<()>(1);
    let _ = std::thread::Builder::new()
        .name("manis-gtk-signals".to_owned())
        .spawn(move || {
            let _ = smol::block_on(signals.next());
            let _ = tx.send_blocking(());
        });
    let app_weak = app.downgrade();
    glib::MainContext::default().spawn_local(async move {
        if rx.recv().await.is_ok()
            && let Some(application) = app_weak.upgrade()
        {
            application.quit();
        }
    });
}
