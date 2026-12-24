//! The 5 aligned native GTK4 + Libadwaita workspaces for Manis 3.0.

pub mod activity;
pub mod diagnostics;
pub mod nodes;
mod nodes_dialogs;
mod nodes_sources;
mod nodes_topology;
mod policy_group_dialog;
pub mod rules;
pub(crate) mod rules_dialogs;
mod rules_topology;
pub mod settings;
mod settings_transfer;
pub(crate) mod subscription_dialog;
mod topology_canvas;

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;

/// Shared lazy slot holding a reactive view refresh callback.
pub type RefreshSlot = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

/// Return tuple for workspaces that support both state-revision refreshes and lightweight 2s
/// in-place telemetry ticks.
pub type ViewWithTick = (gtk4::Widget, Rc<dyn Fn()>, Rc<dyn Fn()>);

/// Removes all existing children from a `gtk4::Box` before re-rendering a reactive list.
pub fn clear_box(container: &gtk4::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

/// Creates a styled pill badge `gtk4::Label`.
#[must_use]
pub fn make_pill(text: &str, style_class: &str) -> gtk4::Label {
    let label = gtk4::Label::new(Some(text));
    label.add_css_class("manis-pill");
    label.add_css_class(style_class);
    label.set_halign(gtk4::Align::Start);
    label.set_valign(gtk4::Align::Center);
    label
}

/// Builds a Surge/macOS-style inset capsule segmented control (`gtk4::Box` + grouped `ToggleButton`s).
#[must_use]
pub fn make_segmented_box() -> gtk4::Box {
    let bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 2);
    bar.add_css_class("manis-segmented");
    bar.set_valign(gtk4::Align::Center);
    bar
}

/// Creates a crisp Libadwaita toast with a short 2-second auto-dismiss timeout.
#[must_use]
pub fn make_toast(title: &str) -> libadwaita::Toast {
    let toast = libadwaita::Toast::new(title);
    toast.set_timeout(2);
    toast
}
