mod badges;
mod popovers;
#[cfg(test)]
mod tests;

use gpui::{
    Div, ElementId, FontWeight, ParentElement, Rgba, SharedString, Stateful, Styled, Window, div,
    prelude::*, px,
};
use gpui_component::{
    Disableable as _, Icon, IconName, Selectable as _, Sizable as _,
    button::{Button, ButtonVariant, ButtonVariants as _},
    dialog::Dialog,
    switch::Switch,
};

#[cfg(test)]
pub(crate) use badges::page_heading;
pub(crate) use badges::{
    RouteSegmentKind, StatusTone, compact_latency_badge, empty_state, latency_pill_with_tooltip,
    region_code_badge, route_segment, section_header, status_badge, usage_meter,
};
#[cfg(feature = "snapshot-fixtures")]
pub use popovers::button_gallery_fixture;
pub(crate) use popovers::{anchored_popover, popover_menu_list, popover_menu_option};

pub(crate) use crate::smooth_scroll::{NestedUniformListScroll, nested_uniform_list_viewport};

use crate::theme::{ControlSize, MONO_FAMILY, Radius, TextRole, Theme};

/// The one opaque content card treatment: elevated fill, 1px warm hairline, card radius.
pub(crate) fn card_surface(theme: Theme) -> Div {
    div()
        .rounded(Radius::Card.px())
        .border_1()
        .border_color(theme.outline_subtle)
        .bg(theme.surface_elevated)
}

/// A mono data run: latency, traffic, IPs, rule numbers and timestamps never jitter.
pub(crate) fn mono_text(value: impl Into<SharedString>, color: Rgba) -> Div {
    div()
        .font_family(MONO_FAMILY)
        .text_size(TextRole::Data.size())
        .line_height(TextRole::Data.line_height())
        .font_weight(TextRole::Data.weight())
        .text_color(color)
        .child(value.into())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ActionRole {
    Primary,
    Secondary,
    Danger,
    /// Restrained outlined destructive action for inline rows and cards.
    SubtleDanger,
}

impl ActionRole {
    pub(crate) fn variant(self) -> ButtonVariant {
        match self {
            Self::Primary => ButtonVariant::Primary,
            Self::Secondary => ButtonVariant::Secondary,
            Self::Danger | Self::SubtleDanger => ButtonVariant::Danger,
        }
    }
}

pub(crate) fn action_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    role: ActionRole,
    size: ControlSize,
) -> Button {
    style_action_button(Button::new(id).label(label), role, size)
}

/// A row action owns its mouse target without blocking scrolling of the list.
/// Keep ordinary buttons transparent to parent popover triggers.
pub(crate) fn row_action_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    role: ActionRole,
    size: ControlSize,
) -> Button {
    action_button(id, label, role, size).block_mouse_except_scroll()
}

pub(crate) fn style_action_button(button: Button, role: ActionRole, size: ControlSize) -> Button {
    let is_compact = size == ControlSize::Compact;
    let is_icon = size == ControlSize::Icon;
    primary_button_interaction(button)
        .cursor_pointer()
        .with_variant(role.variant())
        .when(role == ActionRole::SubtleDanger, Button::outline)
        .with_size(gpui_component::Size::Small)
        .h(size.height())
        .min_w(size.min_pointer_target())
        .px(if is_compact { px(10.0) } else { px(12.0) })
        .py_0()
        .border_1()
        .rounded(Radius::Control.px())
        .text_size(if is_compact {
            px(12.5)
        } else {
            TextRole::Label.size()
        })
        .line_height(gpui::relative(1.0))
        .font_weight(FontWeight::MEDIUM)
        .when(is_icon, |button| button.px_0().w(size.height()))
}

/// Styles a dropdown/select trigger as a crisp desktop field rather than a solid push button.
pub(crate) fn style_select_trigger(button: Button, size: ControlSize) -> Button {
    let is_compact = size == ControlSize::Compact;
    primary_button_interaction(button)
        .cursor_pointer()
        .with_variant(ButtonVariant::Secondary)
        .outline()
        .with_size(gpui_component::Size::Small)
        .h(size.height())
        .min_w(size.min_pointer_target())
        .px(if is_compact { px(9.0) } else { px(10.0) })
        .py_0()
        .border_1()
        .rounded(Radius::Control.px())
        .text_size(if is_compact {
            px(12.5)
        } else {
            TextRole::Label.size()
        })
        .line_height(gpui::relative(1.0))
        .font_weight(TextRole::Label.weight())
}

/// Unified desktop toggle switch (`28x16px` spring-animated track).
pub(crate) fn toggle_switch(
    id: impl Into<ElementId>,
    checked: bool,
    disabled: bool,
    label: impl Into<SharedString>,
    on_change: impl Fn(&bool, &mut Window, &mut gpui::App) + 'static,
) -> Switch {
    Switch::new(id)
        .small()
        .checked(checked)
        .disabled(disabled)
        .accessibility_label(label)
        .when(!disabled, Styled::cursor_pointer)
        .on_change(on_change)
}

/// Active segment surface color inside a recessed segmented control track.
pub(crate) fn segment_selected_fill(theme: Theme) -> Rgba {
    if theme.surface_elevated == theme.surface_base {
        theme.surface_high
    } else {
        theme.surface_elevated
    }
}

/// Recessed outer track shared by segmented tab, mode, and filter controls.
pub(crate) fn segmented_track(theme: Theme) -> Div {
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(Radius::Control.px())
        .border_1()
        .border_color(theme.outline_subtle)
        .bg(theme.surface_low)
}

/// Styled segment button inside [`segmented_track`] for controls built on `gpui_component::Button`.
pub(crate) fn segmented_button(
    id: impl Into<SharedString>,
    accessibility_label: impl Into<SharedString>,
    selected: bool,
    theme: Theme,
) -> Button {
    let id: SharedString = id.into();
    let selector = id.clone();
    let selected_fill = segment_selected_fill(theme);
    Button::new(id)
        .map(primary_button_interaction)
        .debug_selector(move || selector.to_string())
        .accessibility_label(accessibility_label)
        .selected(selected)
        .with_variant(ButtonVariant::Ghost)
        .with_size(gpui_component::Size::Small)
        .h_full()
        .px(px(9.0))
        .rounded(px(6.0))
        .text_size(TextRole::Metadata.size())
        .line_height(TextRole::Metadata.line_height())
        .font_weight(if selected {
            FontWeight::SEMIBOLD
        } else {
            TextRole::Label.weight()
        })
        .cursor_pointer()
        .when(selected, |button| {
            button.bg(selected_fill).text_color(theme.text_primary)
        })
        .when(!selected, |button| button.text_color(theme.text_secondary))
}

/// Styled div-based segment pill inside [`segmented_track`].
pub(crate) fn segmented_pill(id: &'static str, selected: bool, theme: Theme) -> Stateful<Div> {
    let selected_fill = segment_selected_fill(theme);
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .h(px(24.0))
        .px(px(9.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.0))
        .line_height(px(16.0))
        .font_weight(if selected {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if selected {
            theme.text_primary
        } else {
            theme.text_secondary
        })
        .when(selected, |el| el.bg(selected_fill))
        .when(!selected, |el| {
            el.hover(move |style| style.bg(theme.surface_high))
        })
}

/// Secondary presses must not focus or depress ordinary controls. Do not stop
/// propagation: rows with a context menu still need to receive the right click.
pub(crate) fn primary_button_interaction<E: gpui::InteractiveElement>(element: E) -> E {
    element.capture_any_mouse_down(|event, window, _| {
        if event.button != gpui::MouseButton::Left {
            window.prevent_default();
        }
    })
}

pub(crate) fn disclosure_icon(expanded: bool, theme: Theme) -> Icon {
    Icon::new(if expanded {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    })
    .xsmall()
    .flex_shrink_0()
    .text_color(theme.action_primary)
}

pub(crate) fn surface_dialog(dialog: Dialog, theme: Theme, window: &Window) -> Dialog {
    dialog
        .p_0()
        .max_h(px((window.viewport_size().height.as_f32() - 32.0).max(1.0)))
        .rounded(Radius::Sheet.px())
        .border_1()
        .border_color(theme.outline_subtle)
        .bg(theme.surface_overlay)
        .overflow_hidden()
}

pub(crate) fn dialog_header_surface(theme: Theme) -> Div {
    // GPUI's `overflow_hidden` clips to a rectangle, not border-radius; `surface_dialog`
    // and `AuxiliaryView` already paint `surface_overlay`, so keep this band transparent.
    div()
        .flex_shrink_0()
        .px_5()
        .py_4()
        .border_b_1()
        .border_color(theme.outline_subtle)
}

pub(crate) fn dialog_footer_surface(theme: Theme) -> Div {
    // Same as `dialog_header_surface`: omit the redundant opaque fill so square corners
    // cannot bleed across the 16px rounded dialog border.
    div()
        .flex_shrink_0()
        .px_5()
        .py_3()
        .border_t_1()
        .border_color(theme.outline_subtle)
        .flex()
        .items_center()
        .justify_end()
        .gap_2()
}
