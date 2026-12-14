use gpui::{
    Div, ElementId, FontWeight, IntoElement, ParentElement, Role, SharedString, Stateful, Styled,
    Window, div, prelude::*, px,
};
use gpui_component::{Icon, IconName, Sizable as _, button::Button, popover::Popover};

use super::primary_button_interaction;
#[cfg(feature = "snapshot-fixtures")]
use super::{ActionRole, action_button, style_action_button};
#[cfg(feature = "snapshot-fixtures")]
use crate::theme::ControlSize;
use crate::theme::{Space, TextRole, Theme};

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
#[expect(
    clippy::too_many_lines,
    reason = "Keep the native button-state fixture in one view"
)]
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
