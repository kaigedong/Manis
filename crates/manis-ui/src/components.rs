use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, DispatchPhase, Div, Element, ElementId, EntityId, FontWeight,
    GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, IntoElement, LayoutId,
    ParentElement, Pixels, Rgba, Role, SharedString, Stateful, Styled, TouchPhase, UniformList,
    UniformListScrollHandle, Window, div, point, prelude::*, px,
};
use gpui_component::{
    Disableable as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariant, ButtonVariants as _},
    dialog::Dialog,
    popover::Popover,
    scroll::Scrollbar,
    switch::Switch,
};

use crate::{
    localization::{Language, copy},
    theme::{ControlSize, MONO_FAMILY, Radius, Space, TextRole, Theme},
};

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StatusTone {
    Neutral,
    Success,
    Route,
    Danger,
}

impl StatusTone {
    fn colors(self, theme: Theme) -> (gpui::Rgba, gpui::Rgba) {
        match self {
            Self::Neutral => (theme.text_secondary, theme.surface_low),
            Self::Success => (theme.status_success, theme.status_success_soft),
            Self::Route => (theme.route_trace, theme.route_soft),
            Self::Danger => (theme.status_error, theme.status_error_soft),
        }
    }
}

/// A badge: 11px medium label, 6px radius, soft tone fill. Never a raw surface for status.
pub(crate) fn status_badge(label: impl Into<SharedString>, tone: StatusTone, theme: Theme) -> Div {
    let (foreground, background) = tone.colors(theme);
    div()
        .flex()
        .items_center()
        .flex_shrink_0()
        .h(px(20.0))
        .px(Space::Sm.px())
        .rounded(Radius::Badge.px())
        .bg(background)
        .text_color(foreground)
        .text_size(TextRole::Metadata.size())
        .line_height(TextRole::Metadata.line_height())
        .font_weight(TextRole::Label.weight())
        .child(label.into())
}

/// The crisp 2-letter ISO region square used beside every node name.
pub(crate) fn region_code_badge(code: impl Into<SharedString>, theme: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .w(px(26.0))
        .h(px(20.0))
        .rounded(Radius::Badge.px() - px(1.0))
        .border_1()
        .border_color(theme.outline_subtle)
        .bg(theme.surface_low)
        .font_family(MONO_FAMILY)
        .text_size(px(10.5))
        .line_height(px(14.0))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.text_secondary)
        .child(code.into())
}

/// A measured latency: mono number plus three signal bars, coloured by the design bands.
pub(crate) fn latency_pill(milliseconds: Option<u64>, theme: Theme) -> Div {
    let color = theme.latency_color(milliseconds);
    let label = milliseconds.map_or_else(|| "—".to_owned(), |value| format!("{value} ms"));
    let active_bars = match milliseconds {
        Some(value) if value < 120 => 3,
        Some(value) if value <= 350 => 2,
        Some(_) => 1,
        None => 0,
    };
    div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(6.0))
        .flex_shrink_0()
        .text_color(color)
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(2.0))
                .h(px(11.0))
                .children((0..3).map(|index| {
                    let height = [4.0, 7.0, 11.0][index];
                    div()
                        .w(px(2.5))
                        .h(px(height))
                        .rounded(px(1.0))
                        .bg(if index < active_bars {
                            color
                        } else {
                            color.opacity(0.22)
                        })
                })),
        )
        .child(
            div()
                .font_family(MONO_FAMILY)
                .text_size(TextRole::Data.size())
                .line_height(TextRole::Data.line_height())
                .font_weight(TextRole::Data.weight())
                .child(label),
        )
}

/// A measured latency with an interactive hover tooltip describing when the measurement was taken.
pub(crate) fn latency_pill_with_tooltip(
    id: impl Into<ElementId>,
    milliseconds: Option<u64>,
    measured_at_epoch_secs: Option<u64>,
    language: Language,
    theme: Theme,
) -> Stateful<Div> {
    latency_pill(milliseconds, theme)
        .id(id)
        .tooltip(move |window, cx| {
            let text = copy::app::latency_tooltip(
                language,
                milliseconds,
                measured_at_epoch_secs,
                crate::app::benchmark_timestamp(),
            );
            gpui_component::tooltip::Tooltip::new(text).build(window, cx)
        })
}

/// Compact mono latency text (used inside policy chips and topology cards) with the same hover
/// tooltip showing when the latency was measured.
pub(crate) fn compact_latency_badge(
    id: impl Into<ElementId>,
    milliseconds: Option<u64>,
    measured_at_epoch_secs: Option<u64>,
    label: impl Into<SharedString>,
    color: Rgba,
    text_size: gpui::Pixels,
    language: Language,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .font_family(MONO_FAMILY)
        .text_size(text_size)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(label.into())
        .tooltip(move |window, cx| {
            let text = copy::app::latency_tooltip(
                language,
                milliseconds,
                measured_at_epoch_secs,
                crate::app::benchmark_timestamp(),
            );
            gpui_component::tooltip::Tooltip::new(text).build(window, cx)
        })
}

/// A subscription quota meter. The fill is the primary accent; the track is a recessed well.
pub(crate) fn usage_meter(fraction: f32, width: f32, theme: Theme) -> Div {
    let fraction = fraction.clamp(0.0, 1.0);
    div()
        .w(px(width))
        .h(px(5.0))
        .flex_shrink_0()
        .rounded(px(9999.0))
        .bg(theme.surface_high)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(px(width * fraction))
                .rounded(px(9999.0))
                .bg(theme.action_primary),
        )
}

/// One segment of the Route Truth Chain.
#[derive(Clone, Copy)]
pub(crate) enum RouteSegmentKind {
    Rule,
    Group,
    Exit,
    Direct,
    Reject,
}

/// The signature Manis visual grammar: observed `rule -> policy group -> exit`.
///
/// Royal Violet is reserved for the rule segment; a neutral raised surface carries the policy
/// group; the exit segment takes the measured status colour, or neutral `DIRECT` / red `REJECT`.
pub(crate) fn route_segment(
    label: impl Into<SharedString>,
    kind: RouteSegmentKind,
    latency: Option<u64>,
    theme: Theme,
) -> Div {
    let (foreground, background) = match kind {
        RouteSegmentKind::Rule => (theme.route_trace, theme.route_soft),
        RouteSegmentKind::Group => (theme.text_primary, theme.surface_low),
        RouteSegmentKind::Exit => {
            let color = theme.latency_color(latency);
            (color, theme.status_success_soft)
        }
        RouteSegmentKind::Direct => (theme.text_secondary, theme.surface_low),
        RouteSegmentKind::Reject => (theme.status_error, theme.status_error_soft),
    };
    let mono = matches!(
        kind,
        RouteSegmentKind::Rule | RouteSegmentKind::Direct | RouteSegmentKind::Reject
    );
    div()
        .flex()
        .items_center()
        .gap(px(5.0))
        .flex_shrink_0()
        .h(px(22.0))
        .px(px(8.0))
        .rounded(Radius::Badge.px())
        .border_1()
        .border_color(if matches!(kind, RouteSegmentKind::Group) {
            theme.outline_subtle
        } else {
            gpui::rgba(0x0000_0000)
        })
        .bg(background)
        .text_color(foreground)
        .text_size(if mono {
            px(11.0)
        } else {
            TextRole::Metadata.size()
        })
        .line_height(px(16.0))
        .font_weight(TextRole::Label.weight())
        .when(mono, |segment| segment.font_family(MONO_FAMILY))
        .when(matches!(kind, RouteSegmentKind::Exit), |segment| {
            segment.child(div().size(px(6.0)).rounded_full().bg(foreground))
        })
        .child(label.into())
}

/// A section header: 15px title, tertiary sub-line, trailing actions.
pub(crate) fn section_header(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    action: Option<AnyElement>,
    theme: Theme,
) -> Div {
    let detail = detail.into();
    div()
        .flex()
        .flex_wrap()
        .w_full()
        .items_center()
        .justify_between()
        .gap(Space::Md.px())
        .child(
            div()
                .flex_1()
                .min_w(px(180.0))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(TextRole::SectionTitle.size())
                        .line_height(TextRole::SectionTitle.line_height())
                        .font_weight(TextRole::SectionTitle.weight())
                        .child(title.into()),
                )
                .when(!detail.as_ref().is_empty(), |this| {
                    this.child(
                        div()
                            .mt(px(1.0))
                            .text_color(theme.text_tertiary)
                            .text_size(TextRole::Data.size())
                            .line_height(TextRole::Data.line_height())
                            .child(detail),
                    )
                }),
        )
        .when_some(action, |this, action| {
            this.child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(Space::Sm.px())
                    .child(action),
            )
        })
}

#[cfg(test)]
pub(crate) fn page_heading(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    action: Option<AnyElement>,
    theme: Theme,
) -> Div {
    heading(
        title,
        detail,
        action,
        theme,
        TextRole::PageTitle,
        TextRole::Body,
    )
}

#[cfg(test)]
fn heading(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    action: Option<AnyElement>,
    theme: Theme,
    title_role: TextRole,
    detail_role: TextRole,
) -> Div {
    let detail = detail.into();
    div()
        .flex()
        .flex_wrap()
        .w_full()
        .items_start()
        .justify_between()
        .gap(Space::Lg.px())
        .child(
            div()
                .flex_1()
                // Actions wrap before explanatory text becomes a narrow column.
                .min_w(px(180.0))
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .text_size(title_role.size())
                        .line_height(title_role.line_height())
                        .font_weight(title_role.weight())
                        .child(title.into()),
                )
                .when(!detail.as_ref().is_empty(), |this| {
                    this.child(
                        div()
                            .mt(Space::Xs.px())
                            .text_color(theme.text_secondary)
                            .text_size(detail_role.size())
                            .line_height(detail_role.line_height())
                            .child(detail),
                    )
                }),
        )
        .when_some(action, |this, action| this.flex_none().child(action))
}

pub(crate) fn empty_state(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    action: Option<AnyElement>,
    theme: Theme,
) -> Div {
    let detail = detail.into();
    div()
        .w_full()
        .p(Space::Xl.px())
        .child(
            div()
                .text_color(theme.text_primary)
                .text_size(TextRole::SectionTitle.size())
                .line_height(TextRole::SectionTitle.line_height())
                .font_weight(TextRole::SectionTitle.weight())
                .child(title.into()),
        )
        .when(!detail.as_ref().is_empty(), |this| {
            this.child(
                div()
                    .mt(Space::Sm.px())
                    .max_w(px(520.0))
                    .text_color(theme.text_secondary)
                    .text_size(TextRole::Body.size())
                    .line_height(TextRole::Body.line_height())
                    .child(detail),
            )
        })
        .when_some(action, |this, action| {
            this.child(div().mt(Space::Lg.px()).flex().items_center().child(action))
        })
}

/// Builds a dropdown whose position is measured from its trigger bounds.
///
/// Business screens still own their option rows, while `gpui-component` owns
/// trigger interaction, focus/dismissal, window-edge collision, and popup
/// placement. Keeping that boundary here prevents screens from reintroducing
/// guessed pixel offsets.
pub(crate) fn anchored_popover(
    id: impl Into<ElementId>,
    trigger: Button,
    content: impl IntoElement,
    width: f32,
    max_height: f32,
) -> Popover {
    Popover::new(id)
        .trigger(trigger)
        .w(px(width))
        .p_0()
        .rounded(px(10.0))
        .shadow_md()
        .overflow_hidden()
        .child(
            crate::smooth_scroll::smooth_vertical_scroll(
                "component-popover-scroll-viewport",
                gpui::div()
                    .id("component-popover-scroll")
                    .w_full()
                    .max_h(px(max_height))
                    .child(content),
            )
            .w_full()
            .max_h(px(max_height)),
        )
}

/// Padded list container for dropdown popover menus.
pub(crate) fn popover_menu_list(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .p(px(4.0))
        .flex()
        .flex_col()
        .gap(px(2.0))
}

/// One selectable option inside a dropdown popover menu.
pub(crate) fn popover_menu_option(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    detail: Option<SharedString>,
    selected: bool,
    enabled: bool,
    theme: Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let aria_label = label.clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(aria_label)
        .tab_stop(enabled)
        .focusable()
        .map(primary_button_interaction)
        .when(enabled, Styled::cursor_pointer)
        .min_h(px(28.0))
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .bg(if selected {
            theme.action_soft
        } else {
            gpui::rgba(0x0000_0000)
        })
        .when(enabled && !selected, |row| {
            row.hover(move |style| style.bg(theme.button_hover))
                .active(move |style| style.bg(theme.button_active))
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(Space::Sm.px())
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_x_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(12.5))
                .line_height(px(18.0))
                .font_weight(if selected {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if !enabled {
                    theme.text_tertiary
                } else if selected {
                    theme.action_primary
                } else {
                    theme.text_primary
                })
                .child(label),
        )
        .when_some(detail, |row, detail| {
            row.child(
                div()
                    .flex_shrink_0()
                    .text_size(TextRole::Metadata.size())
                    .line_height(TextRole::Metadata.line_height())
                    .text_color(theme.text_tertiary)
                    .child(detail),
            )
        })
        .when(selected, |row| {
            row.child(
                Icon::new(IconName::Check)
                    .xsmall()
                    .flex_shrink_0()
                    .text_color(theme.action_primary),
            )
        })
        .on_click(on_click)
}

/// Synthetic controls for native state screenshots; never reads application data.
#[cfg(feature = "snapshot-fixtures")]
#[doc(hidden)]
pub fn button_gallery_fixture(dark: bool, cx: &mut gpui::App) -> impl gpui::Render + use<> {
    struct Gallery(bool);
    impl gpui::Render for Gallery {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            render_button_gallery(self.0)
        }
    }
    crate::theme::sync_component_theme(
        if dark { Theme::dark() } else { Theme::light() },
        dark,
        None,
        cx,
    );
    Gallery(dark)
}

#[cfg(feature = "snapshot-fixtures")]
#[allow(clippy::too_many_lines)] // Keep the native button-state fixture in one view.
fn render_button_gallery(dark: bool) -> Div {
    use gpui_component::{Disableable as _, Selectable as _};
    let theme = if dark { Theme::dark() } else { Theme::light() };
    let mut gallery = div()
        .size_full()
        .p(px(24.0))
        .bg(theme.surface_base)
        .text_color(theme.text_primary)
        .flex()
        .flex_col()
        .gap(px(20.0));
    for (index, (size, label)) in [
        (ControlSize::Standard, "Standard · 标准"),
        (ControlSize::Compact, "Compact · 紧凑"),
    ]
    .into_iter()
    .enumerate()
    {
        gallery = gallery.child(
            div()
                .h(px(80.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(div().h(px(18.0)).text_size(px(12.0)).child(label))
                .child(
                    div().flex().items_center().gap(px(12.0)).children(
                        [
                            ("primary", "保存 Save", ActionRole::Primary),
                            ("secondary", "刷新 Refresh", ActionRole::Secondary),
                            ("danger", "删除 Delete", ActionRole::Danger),
                        ]
                        .map(|(id, label, role)| {
                            action_button(format!("gallery-{id}-{index}"), label, role, size)
                                .w(px(112.0))
                                .when(role == ActionRole::Secondary, |button| {
                                    button.icon(IconName::Redo2).w(px(136.0))
                                })
                        }),
                    ),
                ),
        );
    }
    gallery
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    action_button(
                        "gallery-selected",
                        "已选择 Selected",
                        ActionRole::Secondary,
                        ControlSize::Compact,
                    )
                    .selected(true)
                    .w(px(150.0)),
                )
                .child(
                    action_button(
                        "gallery-disabled",
                        "不可用 Disabled",
                        ActionRole::Secondary,
                        ControlSize::Compact,
                    )
                    .disabled(true)
                    .cursor_default()
                    .w(px(150.0)),
                )
                .child(
                    action_button(
                        "gallery-loading",
                        "加载中 Loading",
                        ActionRole::Secondary,
                        ControlSize::Compact,
                    )
                    .icon(IconName::Redo2)
                    .loading(true)
                    .cursor_default()
                    .w(px(164.0)),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(style_action_button(
                    Button::new("gallery-icon")
                        .icon(IconName::Plus)
                        .accessibility_label("Add"),
                    ActionRole::Secondary,
                    ControlSize::Icon,
                ))
                .child(
                    action_button(
                        "gallery-menu",
                        "自动选择 Automatic",
                        ActionRole::Secondary,
                        ControlSize::Standard,
                    )
                    .dropdown_caret(true)
                    .w(px(220.0)),
                ),
        )
}

const NESTED_SCROLL_GESTURE_GAP: Duration = Duration::from_millis(350);

/// Persistent scroll handle and gesture-ownership state for a `gpui::UniformList` nested inside
/// an outer vertically scrollable page.
///
/// GPUI's built-in scroll listener updates `scroll_offset` without calling `cx.stop_propagation()`,
/// so scrolling inside a nested `uniform_list` would otherwise scroll both the inner list and the
/// outer page simultaneously (for example, scrolling upward inside a node list would pull the outer
/// page up before the list could return to its top items).
#[derive(Clone, Default)]
pub(crate) struct NestedUniformListScroll {
    handle: UniformListScrollHandle,
    gesture: Rc<Cell<NestedScrollGesture>>,
    smooth: crate::smooth_scroll::SmoothScrollState,
}

#[derive(Clone, Copy, Default)]
struct NestedScrollGesture {
    /// Non-zero (`+1` scrolling up / `-1` scrolling down) while the current continuous gesture
    /// (including trackpad momentum tail) is owned by this nested list.
    locked_dir: i8,
    last_event_at: Option<Instant>,
}

impl NestedUniformListScroll {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn base_handle(&self) -> gpui::ScrollHandle {
        self.handle.0.borrow().base_handle.clone()
    }
}

/// Wraps a nested `gpui::UniformList` in a fixed-height viewport with a themed vertical scrollbar,
/// 120Hz smooth mouse-wheel interpolation, and scroll-event containment that stops propagation
/// while the list can scroll (or during an active continuous gesture's momentum tail) and cleanly
/// chains to the outer page once a new scroll starts at the top or bottom boundary.
pub(crate) fn nested_uniform_list_viewport(
    wrapper_id: impl Into<ElementId>,
    scrollbar_id: impl Into<ElementId>,
    height: Pixels,
    list: UniformList,
    scroll: &NestedUniformListScroll,
) -> Stateful<Div> {
    let base_handle = scroll.base_handle();
    let scrollbar_handle = base_handle.clone();
    let driver_handle = base_handle.clone();
    let capture_handle = base_handle;
    let gesture = scroll.gesture.clone();
    let smooth = scroll.smooth.clone();
    let driver_smooth = smooth.clone();
    let list = list.track_scroll(&scroll.handle).size_full();
    let driven = crate::smooth_scroll::SmoothScrollDriver::without_capture(
        driver_handle,
        driver_smooth,
        None,
        list,
    );

    div()
        .id(wrapper_id)
        .relative()
        .w_full()
        .h(height)
        .flex_shrink_0()
        .child(NestedScrollCapture {
            handle: capture_handle,
            gesture,
            smooth,
            child: driven.into_any_element(),
        })
        .child(
            div().absolute().inset_0().child(
                Scrollbar::vertical(&scrollbar_handle)
                    .id(scrollbar_id)
                    .viewport_from_layout(),
            ),
        )
}

struct NestedScrollCapture {
    handle: gpui::ScrollHandle,
    gesture: Rc<Cell<NestedScrollGesture>>,
    smooth: crate::smooth_scroll::SmoothScrollState,
    child: AnyElement,
}

impl Element for NestedScrollCapture {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        self.child.prepaint(window, cx);
        hitbox
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
        let hitbox = hitbox.clone();
        let handle = self.handle.clone();
        let gesture = self.gesture.clone();
        let smooth = self.smooth.clone();
        let view = window.current_view();
        window.on_mouse_event(move |event: &gpui::ScrollEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || !hitbox.should_handle_scroll(window) {
                return;
            }
            handle_nested_vertical_scroll(&handle, &gesture, &smooth, event, window, view, cx);
        });
    }
}

fn handle_nested_vertical_scroll(
    handle: &gpui::ScrollHandle,
    gesture: &Cell<NestedScrollGesture>,
    smooth: &crate::smooth_scroll::SmoothScrollState,
    event: &gpui::ScrollEvent,
    window: &mut Window,
    view: EntityId,
    cx: &mut App,
) {
    let max_y = handle.max_offset().y;
    let offset = handle.offset();
    if max_y <= px(0.0) {
        smooth.cancel();
        gesture.set(NestedScrollGesture::default());
        return;
    }

    let now = Instant::now();
    if let gpui::ScrollDelta::Lines(lines) = event.delta {
        gesture.set(NestedScrollGesture {
            locked_dir: 0,
            last_event_at: Some(now),
        });
        let lines_y = if lines.y == 0.0 { lines.x } else { lines.y };
        let reduce_motion = cx.reduce_motion();
        if let crate::smooth_scroll::WheelOutcome::Consumed { animate } =
            smooth.apply_wheel_lines(handle, lines_y, reduce_motion)
        {
            cx.stop_propagation();
            cx.notify(view);
            if animate {
                window.refresh();
            }
        }
        return;
    }

    let gpui::ScrollDelta::Pixels(delta) = event.delta else {
        return;
    };
    let delta_y = if delta.y == px(0.0) { delta.x } else { delta.y };

    smooth.cancel();
    let mut state = gesture.get();
    if event.touch_phase == TouchPhase::Started
        || state
            .last_event_at
            .is_some_and(|prev| now.duration_since(prev) > NESTED_SCROLL_GESTURE_GAP)
    {
        state.locked_dir = 0;
    }

    if delta_y == px(0.0) {
        state.last_event_at = Some(now);
        gesture.set(state);
        return;
    }

    let dir: i8 = if delta_y > px(0.0) { 1 } else { -1 };
    if state.locked_dir != 0 && state.locked_dir != dir {
        state.locked_dir = 0;
    }

    let prev_y = offset.y.clamp(-max_y, px(0.0));
    let had_room = if dir > 0 {
        prev_y < px(0.0)
    } else {
        prev_y > -max_y
    };

    if had_room {
        let next_y = (prev_y + delta_y).clamp(-max_y, px(0.0));
        handle.set_offset(point(offset.x, next_y));
        if next_y != offset.y {
            cx.notify(view);
        }
        state.locked_dir = dir;
        state.last_event_at = Some(now);
        gesture.set(state);
        cx.stop_propagation();
    } else if state.locked_dir == dir {
        // Keep absorbing the momentum tail of a continuous gesture that began scrolling this list
        // so hitting the top or bottom edge does not abruptly yank the outer page away.
        state.last_event_at = Some(now);
        gesture.set(state);
        cx.stop_propagation();
    } else {
        state.locked_dir = 0;
        state.last_event_at = Some(now);
        gesture.set(state);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::{
        Context, InteractiveElement as _, IntoElement as _, Modifiers, ParentElement as _, Render,
        Styled as _, Window, div, prelude::FluentBuilder as _, px,
    };
    use gpui_component::button::{Button, ButtonVariant};

    use super::{
        ActionRole, StatusTone, action_button, anchored_popover, empty_state, page_heading,
        status_badge,
    };
    use crate::theme::{ControlSize, Theme};

    #[test]
    fn action_roles_map_to_component_button_variants() {
        assert_eq!(ActionRole::Primary.variant(), ButtonVariant::Primary);
        assert_eq!(ActionRole::Secondary.variant(), ButtonVariant::Secondary);
        assert_eq!(ActionRole::Danger.variant(), ButtonVariant::Danger);
        assert_eq!(ActionRole::SubtleDanger.variant(), ButtonVariant::Danger);
    }

    #[test]
    fn actionable_button_roles_use_the_pointing_hand_cursor() {
        for role in [
            ActionRole::Primary,
            ActionRole::Secondary,
            ActionRole::Danger,
            ActionRole::SubtleDanger,
        ] {
            let mut button = action_button("cursor", "Action", role, ControlSize::Standard);
            assert_eq!(
                button.style().mouse_cursor,
                Some(gpui::CursorStyle::PointingHand)
            );
        }
        let mut select = super::style_select_trigger(
            Button::new("select-cursor").dropdown_caret(true),
            ControlSize::Compact,
        );
        assert_eq!(
            select.style().mouse_cursor,
            Some(gpui::CursorStyle::PointingHand)
        );
    }

    struct PopoverHarness;

    impl Render for PopoverHarness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
            div().size_full().p(px(80.)).child(anchored_popover(
                "positioned-popover",
                action_button(
                    "positioned-trigger",
                    "Open",
                    ActionRole::Secondary,
                    ControlSize::Standard,
                )
                .debug_selector(|| "positioned-trigger".into())
                .w(px(180.))
                .h(px(38.)),
                div()
                    .debug_selector(|| "positioned-content".into())
                    .h(px(80.)),
                180.,
                240.,
            ))
        }
    }

    #[gpui::test]
    fn popup_is_anchored_directly_below_its_trigger(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let (_, cx) = cx.add_window_view(|_, _| PopoverHarness);
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let trigger = cx
            .debug_bounds("positioned-trigger")
            .expect("trigger should render");
        cx.simulate_click(trigger.center(), Modifiers::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.executor().advance_clock(Duration::from_millis(180));
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let content = cx
            .debug_bounds("positioned-content")
            .expect("popover content should render after clicking the trigger");
        let vertical_gap = content.origin.y - (trigger.origin.y + trigger.size.height);
        let horizontal_drift = content.origin.x - trigger.origin.x;

        assert!(
            (px(0.)..=px(8.)).contains(&vertical_gap),
            "popover gap should be the component spacing, got {vertical_gap:?}",
        );
        assert!(
            horizontal_drift.abs() <= px(1.),
            "popover should align with its trigger, drifted by {horizontal_drift:?}",
        );
    }

    struct ButtonHarness {
        clicks: std::rc::Rc<std::cell::Cell<usize>>,
    }

    impl Render for ButtonHarness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
            use gpui_component::Disableable as _;
            div()
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .line_height(px(60.0))
                .children(
                    [
                        ("enabled", false, false),
                        ("disabled", true, false),
                        ("loading", false, true),
                    ]
                    .into_iter()
                    .map(|(id, disabled, loading)| {
                        let clicks = self.clicks.clone();
                        super::style_action_button(
                            Button::new(id).child(
                                div()
                                    .debug_selector(move || format!("{id}-text"))
                                    .child("保存 Save"),
                            ),
                            ActionRole::Secondary,
                            ControlSize::Standard,
                        )
                        .debug_selector(move || id.into())
                        .w(px(160.0))
                        .disabled(disabled)
                        .loading(loading)
                        .when(disabled || loading, gpui::Styled::cursor_default)
                        .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
                    }),
                )
        }
    }

    #[gpui::test]
    fn buttons_center_content_and_keep_disabled_and_loading_actions_inert(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(crate::init);
        let clicks = std::rc::Rc::new(std::cell::Cell::new(0));
        let (_, cx) = cx.add_window_view(|_, _| ButtonHarness {
            clicks: clicks.clone(),
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        for (id, label_id) in [
            ("enabled", "enabled-text"),
            ("disabled", "disabled-text"),
            ("loading", "loading-text"),
        ] {
            let button = cx.debug_bounds(id).expect("button renders");
            let label = cx.debug_bounds(label_id).expect("label renders");
            assert_eq!(button.size.height, ControlSize::Standard.height());
            assert!(
                (button.center().y - label.center().y).abs() <= px(1.0),
                "{id}: inherited line height must not misalign the label"
            );
            cx.simulate_click(button.center(), Modifiers::none());
        }
        assert_eq!(
            clicks.get(),
            1,
            "disabled and loading buttons must not activate"
        );
    }

    #[gpui::test]
    fn secondary_clicks_do_not_focus_or_activate_buttons(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let clicks = std::rc::Rc::new(std::cell::Cell::new(0));
        let (_, cx) = cx.add_window_view(|_, _| ButtonHarness {
            clicks: clicks.clone(),
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let button = cx.debug_bounds("enabled").unwrap();
        for mouse_button in [gpui::MouseButton::Right, gpui::MouseButton::Middle] {
            cx.simulate_event(gpui::MouseDownEvent {
                button: mouse_button,
                position: button.center(),
                ..Default::default()
            });
            cx.simulate_event(gpui::MouseUpEvent {
                button: mouse_button,
                position: button.center(),
                ..Default::default()
            });
            cx.update(|window, cx| {
                assert!(
                    window.focused(cx).is_none(),
                    "secondary click must not take focus"
                );
            });
        }
        assert_eq!(clicks.get(), 0);
        cx.simulate_click(button.center(), Modifiers::none());
        assert_eq!(clicks.get(), 1, "primary click must still activate once");
        cx.update(|window, cx| {
            window.focus_next(cx);
            assert!(
                window.focused(cx).is_some(),
                "keyboard traversal must still work"
            );
            window.draw(cx).clear(cx);
        });
        for key in ["enter", "space"] {
            let keystroke = gpui::Keystroke::parse(key).unwrap();
            cx.simulate_event(gpui::KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            });
            cx.simulate_event(gpui::KeyUpEvent { keystroke });
        }
        assert_eq!(clicks.get(), 3, "keyboard activation must still work");
    }

    struct FoundationHarness;

    struct NestedButtonHarness {
        hovered: std::rc::Rc<std::cell::Cell<bool>>,
        edits: std::rc::Rc<std::cell::Cell<usize>>,
        actions: std::rc::Rc<std::cell::Cell<usize>>,
        scroll: gpui::ScrollHandle,
    }

    impl Render for NestedButtonHarness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
            use gpui::StatefulInteractiveElement as _;
            use gpui_component::Disableable as _;
            let hovered = self.hovered.clone();
            let edits = self.edits.clone();
            div()
                .id("scroll-area")
                .h(px(240.0))
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .p(px(20.0))
                .child(
                    div()
                        .id("editable-row")
                        .debug_selector(|| "editable-row".into())
                        .w(px(400.0))
                        .p(px(16.0))
                        .pb(px(300.0))
                        .cursor_pointer()
                        .hover(|style| style.bg(Theme::light().action_soft))
                        .on_hover(move |value, _, _| hovered.set(*value))
                        .on_click(move |_, _, _| edits.set(edits.get() + 1))
                        .child(div().h(px(40.0)).child("Edit source"))
                        .children(
                            [
                                ("nested-enabled", false, false),
                                ("nested-disabled", true, false),
                                ("nested-loading", false, true),
                            ]
                            .map(|(id, disabled, loading)| {
                                let actions = self.actions.clone();
                                super::row_action_button(
                                    id,
                                    "Update",
                                    ActionRole::Secondary,
                                    ControlSize::Compact,
                                )
                                .debug_selector(move || id.into())
                                .disabled(disabled)
                                .loading(loading)
                                .when(disabled || loading, gpui::Styled::cursor_default)
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    actions.set(actions.get() + 1);
                                })
                            }),
                        ),
                )
        }
    }

    #[gpui::test]
    fn nested_buttons_own_hover_and_do_not_fall_through_to_row_edit(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let hovered = std::rc::Rc::new(std::cell::Cell::new(false));
        let edits = std::rc::Rc::new(std::cell::Cell::new(0));
        let actions = std::rc::Rc::new(std::cell::Cell::new(0));
        let scroll = gpui::ScrollHandle::new();
        let (_, cx) = cx.add_window_view(|_, _| NestedButtonHarness {
            hovered: hovered.clone(),
            edits: edits.clone(),
            actions: actions.clone(),
            scroll: scroll.clone(),
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let row = cx.debug_bounds("editable-row").unwrap();
        let body = row.origin + gpui::point(px(24.0), px(24.0));
        cx.simulate_mouse_move(body, None, Modifiers::none());
        assert!(hovered.get(), "row body must retain its edit hover");
        for id in ["nested-enabled", "nested-disabled", "nested-loading"] {
            let button = cx.debug_bounds(id).unwrap();
            cx.simulate_mouse_move(button.center(), None, Modifiers::none());
            assert!(!hovered.get(), "{id} must not highlight its parent row");
            cx.simulate_click(button.center(), Modifiers::none());
            assert_eq!(edits.get(), 0, "{id} must not trigger row editing");
        }
        assert_eq!(actions.get(), 1);
        cx.simulate_mouse_move(body, None, Modifiers::none());
        assert!(
            hovered.get(),
            "row hover must return after leaving controls"
        );
        cx.simulate_click(body, Modifiers::none());
        assert_eq!(edits.get(), 1);
        let button = cx.debug_bounds("nested-enabled").unwrap();
        cx.simulate_mouse_move(button.center(), None, Modifiers::none());
        cx.simulate_event(gpui::ScrollEvent {
            position: button.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-60.0))),
            ..Default::default()
        });
        assert!(
            scroll.offset().y < px(0.0),
            "scrolling over controls must still move the page"
        );
    }

    struct ContextMenuHarness(std::rc::Rc<std::cell::Cell<usize>>);

    impl Render for ContextMenuHarness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
            use gpui::StatefulInteractiveElement as _;
            use gpui_component::menu::{ContextMenuExt as _, PopupMenuItem};
            let opened = self.0.clone();
            super::primary_button_interaction(
                div()
                    .id("context-row")
                    .debug_selector(|| "context-row".into())
                    .size(px(100.))
                    .focusable()
                    .child("Rule"),
            )
            .context_menu(move |menu, _, _| {
                opened.set(opened.get() + 1);
                menu.item(PopupMenuItem::new("Edit"))
            })
        }
    }

    #[gpui::test]
    fn secondary_click_guard_preserves_explicit_context_menus(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let opened = std::rc::Rc::new(std::cell::Cell::new(0));
        let (_, cx) = cx.add_window_view(|_, _| ContextMenuHarness(opened.clone()));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let bounds = cx.debug_bounds("context-row").unwrap();
        cx.simulate_event(gpui::MouseDownEvent {
            button: gpui::MouseButton::Right,
            position: bounds.center(),
            ..Default::default()
        });
        cx.simulate_event(gpui::MouseUpEvent {
            button: gpui::MouseButton::Right,
            position: bounds.center(),
            ..Default::default()
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(opened.get(), 1, "the explicit menu must still open once");
    }

    impl Render for FoundationHarness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
            let theme = Theme::light();
            div()
                .size_full()
                .p(px(40.0))
                .child(page_heading(
                    "Rules",
                    "Route traffic into policy groups.",
                    Some(
                        action_button(
                            "heading-action",
                            "Add",
                            ActionRole::Primary,
                            ControlSize::Standard,
                        )
                        .debug_selector(|| "heading-action".into())
                        .into_any_element(),
                    ),
                    theme,
                ))
                .child(
                    status_badge("Observed", StatusTone::Route, theme)
                        .debug_selector(|| "route-badge".into()),
                )
                .child(
                    empty_state("No traffic yet", "Connections appear here.", None, theme)
                        .debug_selector(|| "empty-state".into()),
                )
        }
    }

    #[gpui::test]
    fn shared_foundation_components_render_their_required_parts(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let (_, cx) = cx.add_window_view(|_, _| FoundationHarness);
        cx.update(|window, cx| window.draw(cx).clear(cx));

        assert!(cx.debug_bounds("heading-action").is_some());
        assert!(cx.debug_bounds("route-badge").is_some());
        assert!(cx.debug_bounds("empty-state").is_some());
    }

    struct NestedUniformListHarness {
        outer_scroll: gpui::ScrollHandle,
        inner_scroll: super::NestedUniformListScroll,
    }

    impl Render for NestedUniformListHarness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
            use gpui::StatefulInteractiveElement as _;

            let list = gpui::uniform_list("nested-test-list", 40, |range, _, _| {
                range
                    .map(|index| div().h(px(30.0)).w_full().child(format!("Node {index}")))
                    .collect()
            });

            div()
                .id("outer-page-scroll")
                .debug_selector(|| "outer-page-scroll".into())
                .w(px(400.0))
                .h(px(300.0))
                .overflow_y_scroll()
                .track_scroll(&self.outer_scroll)
                .flex()
                .flex_col()
                .child(div().h(px(260.0)).flex_shrink_0().child("Top section"))
                .child(
                    super::nested_uniform_list_viewport(
                        "nested-test-viewport",
                        "nested-test-scrollbar",
                        px(180.0),
                        list,
                        &self.inner_scroll,
                    )
                    .debug_selector(|| "nested-test-viewport".into()),
                )
        }
    }

    #[gpui::test]
    fn nested_uniform_list_scroll_owns_upward_scroll_and_chains_at_edges(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(crate::init);
        let outer_scroll = gpui::ScrollHandle::new();
        let inner_scroll = super::NestedUniformListScroll::new();
        let (_, cx) = cx.add_window_view(|_, _| NestedUniformListHarness {
            outer_scroll: outer_scroll.clone(),
            inner_scroll: inner_scroll.clone(),
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));

        // Scroll outer page down to bring the nested node list fully into view.
        let outer_bounds = cx.debug_bounds("outer-page-scroll").unwrap();
        let outer_top_point = outer_bounds.origin + gpui::point(px(20.0), px(20.0));
        cx.simulate_mouse_move(outer_top_point, None, Modifiers::none());
        cx.simulate_event(gpui::ScrollEvent {
            position: outer_top_point,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-200.0))),
            touch_phase: gpui::TouchPhase::Moved,
            ..Default::default()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let outer_scrolled_y = outer_scroll.offset().y;
        assert!(
            outer_scrolled_y < px(-100.0),
            "outer page should start scrolled down"
        );

        // Move pointer inside the nested list and scroll down into the list.
        let list_bounds = cx.debug_bounds("nested-test-viewport").unwrap();
        let inside_list = list_bounds.center();
        cx.simulate_mouse_move(inside_list, None, Modifiers::none());
        cx.simulate_event(gpui::ScrollEvent {
            position: inside_list,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-180.0))),
            touch_phase: gpui::TouchPhase::Started,
            ..Default::default()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let inner_after_down = inner_scroll.base_handle().offset().y;
        assert!(
            inner_after_down < px(-100.0),
            "inner list must scroll down when pointer is inside it"
        );
        assert_eq!(
            outer_scroll.offset().y,
            outer_scrolled_y,
            "outer page must not move while inner list scrolls down"
        );

        // Scroll UP inside the nested list: inner list must move toward top while outer page stays put.
        cx.simulate_event(gpui::ScrollEvent {
            position: inside_list,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(100.0))),
            touch_phase: gpui::TouchPhase::Started,
            ..Default::default()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            inner_scroll.base_handle().offset().y > inner_after_down,
            "inner list must scroll back up"
        );
        assert_eq!(
            outer_scroll.offset().y,
            outer_scrolled_y,
            "outer page must stay stationary while inner list scrolls up"
        );

        // Continuing the same continuous trackpad gesture past the top edge lands cleanly at 0
        // without yanking the outer page up during momentum.
        cx.simulate_event(gpui::ScrollEvent {
            position: inside_list,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(120.0))),
            touch_phase: gpui::TouchPhase::Moved,
            ..Default::default()
        });
        cx.simulate_event(gpui::ScrollEvent {
            position: inside_list,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(80.0))),
            touch_phase: gpui::TouchPhase::Moved,
            ..Default::default()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(inner_scroll.base_handle().offset().y, px(0.0));
        assert_eq!(
            outer_scroll.offset().y,
            outer_scrolled_y,
            "momentum tail of an inner-list gesture must not yank the outer page"
        );

        // Once the inner list is at the top, a NEW upward scroll gesture chains cleanly to the outer page.
        cx.simulate_event(gpui::ScrollEvent {
            position: inside_list,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(60.0))),
            touch_phase: gpui::TouchPhase::Started,
            ..Default::default()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            outer_scroll.offset().y > outer_scrolled_y,
            "a fresh upward gesture at the top of the inner list should scroll the outer page"
        );
    }

    #[gpui::test]
    fn nested_uniform_list_mouse_wheel_scrolls_inner_up_before_chaining_outer(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(crate::init);
        let outer_scroll = gpui::ScrollHandle::new();
        let inner_scroll = super::NestedUniformListScroll::new();
        let (_, cx) = cx.add_window_view(|_, _| NestedUniformListHarness {
            outer_scroll: outer_scroll.clone(),
            inner_scroll: inner_scroll.clone(),
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let outer_bounds = cx.debug_bounds("outer-page-scroll").unwrap();
        let outer_top = outer_bounds.origin + gpui::point(px(20.0), px(20.0));
        cx.simulate_mouse_move(outer_top, None, Modifiers::none());
        cx.simulate_event(gpui::ScrollEvent {
            position: outer_top,
            delta: gpui::ScrollDelta::Lines(gpui::point(0.0, -10.0)),
            ..Default::default()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let outer_scrolled_y = outer_scroll.offset().y;
        assert!(outer_scrolled_y < px(-100.0));

        let inside_list = cx.debug_bounds("nested-test-viewport").unwrap().center();
        cx.simulate_mouse_move(inside_list, None, Modifiers::none());
        cx.simulate_event(gpui::ScrollEvent {
            position: inside_list,
            delta: gpui::ScrollDelta::Lines(gpui::point(0.0, -4.0)),
            ..Default::default()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(inner_scroll.base_handle().offset().y < px(0.0));
        assert_eq!(outer_scroll.offset().y, outer_scrolled_y);

        // Mouse wheel up smoothly glides inner list back to top while outer page stays put.
        cx.simulate_event(gpui::ScrollEvent {
            position: inside_list,
            delta: gpui::ScrollDelta::Lines(gpui::point(0.0, 10.0)),
            ..Default::default()
        });
        for _ in 0..80 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            if !inner_scroll.smooth.is_active() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        assert_eq!(inner_scroll.base_handle().offset().y, px(0.0));
        assert_eq!(outer_scroll.offset().y, outer_scrolled_y);

        // Next mouse wheel notch up chains cleanly to outer page.
        cx.simulate_event(gpui::ScrollEvent {
            position: inside_list,
            delta: gpui::ScrollDelta::Lines(gpui::point(0.0, 3.0)),
            ..Default::default()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(outer_scroll.offset().y > outer_scrolled_y);
    }

    #[gpui::test]
    fn nested_uniform_list_coexists_with_outer_smooth_scroll_bounce_viewport(
        cx: &mut gpui::TestAppContext,
    ) {
        struct SmoothOuterHarness {
            outer_scroll: gpui::ScrollHandle,
            inner_scroll: super::NestedUniformListScroll,
        }

        impl Render for SmoothOuterHarness {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
                use gpui::StatefulInteractiveElement as _;

                let list = gpui::uniform_list("nested-smooth-list", 40, |range, _, _| {
                    range
                        .map(|index| div().h(px(30.0)).w_full().child(format!("Row {index}")))
                        .collect()
                });
                crate::smooth_scroll::smooth_scroll_viewport(
                    "outer-smooth-viewport",
                    &self.outer_scroll,
                    div()
                        .id("outer-smooth-scroll")
                        .debug_selector(|| "outer-smooth-scroll".into())
                        .size_full()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .child(div().h(px(260.0)).flex_shrink_0().child("Header"))
                        .child(
                            super::nested_uniform_list_viewport(
                                "nested-smooth-viewport",
                                "nested-smooth-scrollbar",
                                px(180.0),
                                list,
                                &self.inner_scroll,
                            )
                            .debug_selector(|| "nested-smooth-viewport".into()),
                        ),
                )
                .w(px(400.0))
                .h(px(300.0))
            }
        }

        cx.update(crate::init);
        let outer_scroll = gpui::ScrollHandle::new();
        let inner_scroll = super::NestedUniformListScroll::new();
        let (_, cx) = cx.add_window_view(|_, _| SmoothOuterHarness {
            outer_scroll: outer_scroll.clone(),
            inner_scroll: inner_scroll.clone(),
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let outer_bounds = cx.debug_bounds("outer-smooth-scroll").unwrap();
        let outer_top = outer_bounds.origin + gpui::point(px(20.0), px(20.0));
        cx.simulate_mouse_move(outer_top, None, Modifiers::none());
        cx.simulate_event(gpui::ScrollEvent {
            position: outer_top,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-200.0))),
            touch_phase: gpui::TouchPhase::Moved,
            ..Default::default()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let outer_scrolled_y = outer_scroll.offset().y;
        assert!(outer_scrolled_y < px(-100.0));

        // Pixel scroll inside the nested list scrolls only the inner list, not outer ScrollBounce.
        let inside_list = cx.debug_bounds("nested-smooth-viewport").unwrap().center();
        cx.simulate_mouse_move(inside_list, None, Modifiers::none());
        cx.simulate_event(gpui::ScrollEvent {
            position: inside_list,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-150.0))),
            touch_phase: gpui::TouchPhase::Started,
            ..Default::default()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(inner_scroll.base_handle().offset().y < px(-100.0));
        assert_eq!(outer_scroll.offset().y, outer_scrolled_y);

        // Once back at top of inner list, a fresh upward pixel gesture chains to outer ScrollBounce.
        inner_scroll
            .base_handle()
            .set_offset(gpui::point(px(0.0), px(0.0)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.simulate_event(gpui::ScrollEvent {
            position: inside_list,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(60.0))),
            touch_phase: gpui::TouchPhase::Started,
            ..Default::default()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(outer_scroll.offset().y > outer_scrolled_y);
    }
}
