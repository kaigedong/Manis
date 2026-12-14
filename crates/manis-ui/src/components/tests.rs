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
        if !inner_scroll.is_smooth_active() {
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
