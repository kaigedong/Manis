//! 120Hz smooth mouse-wheel scrolling, `gpui-base` `ScrollBounce`, and scrollbars for Manis.
//!
//! Pixel-precise scrolling (trackpads, Magic Mouse, and macOS smooth-scrolling mice) is owned
//! directly by [`gpui_base::ScrollBounce`] using its default `scroll_wheel(true)` `Overscroll`
//! engine (`NSScrollView`-style rubber-band bounce, clean edge stops for phaseless smooth mice,
//! and nested `ScrollOwner` arbitration).
//!
//! Discrete notched mouse wheels arrive as low-rate `ScrollDelta::Lines` ticks (~10–30 Hz);
//! without interpolation GPUI jumps `scroll_offset` once per notch by a single text `line_height`.
//! [`SmoothScrollDriver`] intercepts those `Lines` events in the **Capture** phase before any
//! other listener mutates `scroll_offset` (avoiding any `line_height` mismatch or edge jitter),
//! amplifies them to a comfortable distance per notch, and advances the underlying [`ScrollHandle`]
//! smoothly across every 120Hz display-link frame.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, DispatchPhase, Div, Element, ElementId, EntityId, GlobalElementId,
    Hitbox, HitboxBehavior, InspectorElementId, InteractiveElement, IntoElement, LayoutId,
    ParentElement, Pixels, Refineable as _, RenderOnce, ScrollDelta, ScrollEvent, ScrollHandle,
    Stateful, StatefulInteractiveElement, StyleRefinement, Styled, TouchPhase, UniformList,
    UniformListScrollHandle, Window, div, point, prelude::FluentBuilder as _, px,
};
use gpui_base::ScrollBounce;
use gpui_component::scroll::Scrollbar;

/// Target pixels traveled per discrete mouse-wheel line notch (`ScrollDelta::Lines`).
pub(crate) const WHEEL_PIXELS_PER_LINE: f32 = 40.0;

/// Exponential decay rate (1/s) governing 120Hz smooth wheel glide (`1 - e^(-rate * dt)`).
/// At 120Hz (`8.33ms`) each frame advances ~14%, reaching 90% in ~128ms and settling crisply.
const SMOOTH_DECAY_RATE: f32 = 18.0;

/// Initial frame step applied immediately on the first discrete wheel notch to avoid 1-frame lag.
const INITIAL_STEP_DT_SECS: f32 = 1.0 / 120.0;

/// Minimum and maximum clamped `dt` per frame so pauses or window switches never overshoot.
const MIN_FRAME_DT_SECS: f32 = 0.001;
const MAX_FRAME_DT_SECS: f32 = 0.05;

/// Remaining distance threshold below which the animation snaps cleanly to target and stops.
const SETTLE_EPSILON_PX: f32 = 0.35;

/// Offset drift threshold used to detect external scroll changes (scrollbar drag, programmatic
/// `scroll_to_item`, or trackpad takeover) and cancel the wheel animation immediately.
const EXTERNAL_DRIFT_EPSILON_PX: f32 = 0.75;

/// Shared per-viewport state for 120Hz discrete mouse-wheel interpolation.
#[derive(Clone, Default)]
pub(crate) struct SmoothScrollState {
    inner: Rc<RefCell<SmoothWheelInner>>,
}

#[derive(Default)]
struct SmoothWheelInner {
    active: bool,
    target_y: f32,
    last_applied_y: f32,
    sampled_at: Option<Instant>,
}

/// Outcome of inspecting a `ScrollDelta::Lines` event for a scrollable viewport.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WheelOutcome {
    /// Viewport is already at its boundary or cannot scroll in the requested direction;
    /// allow the scroll event to continue bubbling to any enclosing scroll container.
    PassThrough,
    /// Viewport consumed the wheel notch (and optionally started/updated smooth animation).
    Consumed { animate: bool },
}

impl SmoothScrollState {
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Cancels any active wheel glide (for example when trackpad input or drag scrolling takes over).
    pub(crate) fn cancel(&self) {
        let mut inner = self.inner.borrow_mut();
        inner.active = false;
        inner.sampled_at = None;
    }

    /// Shifts both the animation target and last-applied watermark when content is prepended
    /// above the viewport (scroll anchoring) so an in-flight glide stays anchored smoothly.
    pub(crate) fn shift_by(&self, delta_y: f32) {
        let mut inner = self.inner.borrow_mut();
        if inner.active {
            inner.target_y += delta_y;
            inner.last_applied_y += delta_y;
        }
    }

    /// Returns whether a discrete mouse-wheel animation is currently active.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn is_active(&self) -> bool {
        self.inner.borrow().active
    }

    /// Returns the active wheel target offset in pixels, if animating.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn target_y(&self) -> Option<f32> {
        let inner = self.inner.borrow();
        inner.active.then_some(inner.target_y)
    }

    /// Core wheel-line update shared by both top-level and nested scroll containers.
    ///
    /// Runs in the **Capture** phase before any other scroll listener touches `handle.offset()`,
    /// so `handle.offset().y` is always the exact pre-event position with no `line_height`
    /// reconstruction drift.
    pub(crate) fn apply_wheel_lines(
        &self,
        handle: &ScrollHandle,
        lines_y: f32,
        reduce_motion: bool,
    ) -> WheelOutcome {
        let max_y = f32::from(handle.max_offset().y);
        let offset = handle.offset();
        if max_y <= 0.0 {
            self.cancel();
            return WheelOutcome::PassThrough;
        }

        let current_y = f32::from(offset.y).clamp(-max_y, 0.0);
        let wheel_dy = lines_y * WHEEL_PIXELS_PER_LINE;
        if wheel_dy.abs() <= f32::EPSILON {
            return WheelOutcome::PassThrough;
        }

        let has_room = if wheel_dy > 0.0 {
            current_y < -0.25
        } else {
            current_y > -max_y + 0.25
        };
        if !has_room {
            self.cancel();
            return WheelOutcome::PassThrough;
        }

        if reduce_motion {
            let next_y = (current_y + wheel_dy).clamp(-max_y, 0.0);
            self.cancel();
            handle.set_offset(point(offset.x, px(next_y)));
            return WheelOutcome::Consumed { animate: false };
        }

        let mut inner = self.inner.borrow_mut();
        let continuing_same_dir = inner.active
            && (inner.target_y - current_y).abs() > SETTLE_EPSILON_PX
            && (inner.target_y - current_y).signum() == wheel_dy.signum();
        let base_target = if continuing_same_dir {
            inner.target_y
        } else {
            current_y
        };
        let target_y = (base_target + wheel_dy).clamp(-max_y, 0.0);

        if (target_y - current_y).abs() <= SETTLE_EPSILON_PX {
            inner.active = false;
            inner.sampled_at = None;
            inner.last_applied_y = target_y;
            handle.set_offset(point(offset.x, px(target_y)));
            return WheelOutcome::Consumed { animate: false };
        }

        if inner.active {
            // Keep current position intact and extend the target; the next VSync prepaint
            // continues gliding smoothly without any step discontinuity.
            inner.target_y = target_y;
            inner.last_applied_y = current_y;
        } else {
            // Advance one 120Hz frame immediately so the first notch responds with zero delay.
            let alpha = decay_alpha(INITIAL_STEP_DT_SECS);
            let next_y = (current_y + (target_y - current_y) * alpha).clamp(-max_y, 0.0);
            inner.active = true;
            inner.target_y = target_y;
            inner.last_applied_y = next_y;
            inner.sampled_at = Some(Instant::now());
            handle.set_offset(point(offset.x, px(next_y)));
        }
        WheelOutcome::Consumed { animate: true }
    }

    /// Advances the active wheel glide by one display-link frame. Returns `true` if the scroll
    /// offset changed during this step.
    fn step_frame(&self, handle: &ScrollHandle, window: &Window, reduce_motion: bool) -> bool {
        let mut inner = self.inner.borrow_mut();
        if !inner.active {
            return false;
        }
        let max_y = f32::from(handle.max_offset().y);
        let offset = handle.offset();
        let current_y = f32::from(offset.y);
        if max_y <= 0.0 || (current_y - inner.last_applied_y).abs() > EXTERNAL_DRIFT_EPSILON_PX {
            inner.active = false;
            inner.sampled_at = None;
            return false;
        }

        inner.target_y = inner.target_y.clamp(-max_y, 0.0);
        let remaining = inner.target_y - current_y;
        if reduce_motion || remaining.abs() <= SETTLE_EPSILON_PX {
            let final_y = inner.target_y;
            inner.active = false;
            inner.sampled_at = None;
            inner.last_applied_y = final_y;
            handle.set_offset(point(offset.x, px(final_y)));
            return remaining.abs() > f32::EPSILON;
        }

        let now = Instant::now();
        let dt = inner
            .sampled_at
            .replace(now)
            .map_or(INITIAL_STEP_DT_SECS, |prev| {
                now.duration_since(prev)
                    .as_secs_f32()
                    .clamp(MIN_FRAME_DT_SECS, MAX_FRAME_DT_SECS)
            });
        let next_y = (current_y + remaining * decay_alpha(dt)).clamp(-max_y, 0.0);
        if (inner.target_y - next_y).abs() <= SETTLE_EPSILON_PX {
            let final_y = inner.target_y;
            inner.active = false;
            inner.sampled_at = None;
            inner.last_applied_y = final_y;
            handle.set_offset(point(offset.x, px(final_y)));
        } else {
            inner.last_applied_y = next_y;
            handle.set_offset(point(offset.x, px(next_y)));
            window.request_animation_frame();
        }
        true
    }
}

#[inline]
fn decay_alpha(dt_secs: f32) -> f32 {
    1.0 - (-SMOOTH_DECAY_RATE * dt_secs).exp()
}

/// Optional per-frame notification hook invoked whenever [`SmoothScrollDriver`] advances the
/// scroll offset during a 120Hz mouse-wheel glide.
pub(crate) type SmoothAnimateCallback = Rc<dyn Fn(&mut Window, &mut App)>;

/// Low-level GPUI `Element` that steps [`SmoothScrollState`] during `prepaint` before painting
/// its scrollable child and (when enabled) intercepts discrete `ScrollDelta::Lines` events in
/// Capture phase before `ScrollBounce` or GPUI's built-in scroll listener runs.
pub(crate) struct SmoothScrollDriver {
    handle: ScrollHandle,
    state: SmoothScrollState,
    on_animate: Option<SmoothAnimateCallback>,
    capture_lines: bool,
    child: AnyElement,
}

impl SmoothScrollDriver {
    pub(crate) fn new(
        handle: ScrollHandle,
        state: SmoothScrollState,
        on_animate: Option<SmoothAnimateCallback>,
        child: impl IntoElement,
    ) -> Self {
        Self {
            handle,
            state,
            on_animate,
            capture_lines: true,
            child: child.into_any_element(),
        }
    }

    /// Creates a driver that only advances active 120Hz wheel animations during `prepaint`
    /// without registering its own Capture listener (used when the caller owns Capture dispatch).
    pub(crate) fn without_capture(
        handle: ScrollHandle,
        state: SmoothScrollState,
        on_animate: Option<SmoothAnimateCallback>,
        child: impl IntoElement,
    ) -> Self {
        Self {
            handle,
            state,
            on_animate,
            capture_lines: false,
            child: child.into_any_element(),
        }
    }
}

impl Element for SmoothScrollDriver {
    type RequestLayoutState = ();
    type PrepaintState = Option<Hitbox>;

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
        if self
            .state
            .step_frame(&self.handle, window, cx.reduce_motion())
            && let Some(on_animate) = self.on_animate.as_ref()
        {
            on_animate(window, cx);
        }
        let hitbox = self
            .capture_lines
            .then(|| window.insert_hitbox(bounds, HitboxBehavior::Normal));
        self.child.prepaint(window, cx);
        hitbox
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
        if let Some(hitbox) = prepaint.clone() {
            let handle = self.handle.clone();
            let state = self.state.clone();
            let on_animate = self.on_animate.clone();
            let view = window.current_view();
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || !hitbox.should_handle_scroll(window) {
                    return;
                }
                let ScrollDelta::Lines(lines) = event.delta else {
                    state.cancel();
                    return;
                };
                let outcome = state.apply_wheel_lines(&handle, lines.y, cx.reduce_motion());
                if let WheelOutcome::Consumed { animate } = outcome {
                    cx.stop_propagation();
                    cx.notify(view);
                    if let Some(callback) = on_animate.as_ref() {
                        callback(window, cx);
                    }
                    if animate {
                        window.refresh();
                    }
                }
            });
        }
    }
}

/// Builder for a vertical scroll viewport backed by an explicit [`ScrollHandle`].
///
/// Wraps a `Stateful<Div>` (which should already have `.overflow_y_scroll()`) with:
/// - 120Hz smooth mouse-wheel interpolation (native trackpad pixels pass straight through),
/// - macOS-style `ScrollBounce` (enabled by default; disable for SVG-connected topology columns),
/// - themed overlay vertical `Scrollbar`.
#[derive(IntoElement)]
pub(crate) struct SmoothScrollViewport {
    id: ElementId,
    handle: ScrollHandle,
    scroll_area: Stateful<Div>,
    state: Option<SmoothScrollState>,
    bounce: bool,
    scrollbar: bool,
    on_animate: Option<SmoothAnimateCallback>,
    style: StyleRefinement,
}

impl SmoothScrollViewport {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        handle: &ScrollHandle,
        scroll_area: Stateful<Div>,
    ) -> Self {
        Self {
            id: id.into(),
            handle: handle.clone(),
            scroll_area,
            state: None,
            bounce: true,
            scrollbar: true,
            on_animate: None,
            style: StyleRefinement::default(),
        }
    }

    /// Enables or disables boundary rubber-band bounce.
    pub(crate) const fn bounce(mut self, enabled: bool) -> Self {
        self.bounce = enabled;
        self
    }

    /// Enables or disables the overlay vertical scrollbar.
    pub(crate) const fn scrollbar(mut self, enabled: bool) -> Self {
        self.scrollbar = enabled;
        self
    }

    /// Invoked on each 120Hz frame where smooth wheel interpolation advances the scroll offset.
    pub(crate) fn on_animate(mut self, callback: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_animate = Some(Rc::new(callback));
        self
    }
}

impl Styled for SmoothScrollViewport {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SmoothScrollViewport {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state.unwrap_or_else(|| {
            window
                .use_keyed_state((self.id.clone(), "smooth-wheel"), cx, |_, _| {
                    SmoothScrollState::new()
                })
                .read(cx)
                .clone()
        });
        let handle = self.handle;
        let scroll_area = self.scroll_area.track_scroll(&handle);
        let bounce_on_scroll = self.on_animate.clone();
        let driven = SmoothScrollDriver::new(handle.clone(), state, self.on_animate, scroll_area);
        let content = ScrollBounce::new((self.id.clone(), "bounce"), &handle, driven)
            .enabled(self.bounce)
            .when_some(bounce_on_scroll, |bounce, callback| {
                bounce.on_scroll(move |window, cx| callback(window, cx))
            });

        let mut wrapper = div()
            .id(self.id.clone())
            .relative()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(content)
            .when(self.scrollbar, |el| {
                el.child(
                    div().absolute().inset_0().child(
                        Scrollbar::vertical(&handle)
                            .id((self.id.clone(), "scrollbar"))
                            .viewport_from_layout(),
                    ),
                )
            });
        wrapper.style().refine(&self.style);
        wrapper
    }
}

/// Builder for a virtualized `gpui::UniformList` viewport with 120Hz smooth mouse-wheel
/// interpolation, boundary `ScrollBounce`, and a themed overlay vertical `Scrollbar`.
#[derive(IntoElement)]
pub(crate) struct SmoothUniformListViewport {
    id: ElementId,
    handle: UniformListScrollHandle,
    list: UniformList,
    state: Option<SmoothScrollState>,
    bounce: bool,
    scrollbar: bool,
    style: StyleRefinement,
}

impl SmoothUniformListViewport {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        handle: &UniformListScrollHandle,
        list: UniformList,
    ) -> Self {
        Self {
            id: id.into(),
            handle: handle.clone(),
            list,
            state: None,
            bounce: true,
            scrollbar: true,
            style: StyleRefinement::default(),
        }
    }

    /// Uses an explicit [`SmoothScrollState`] (for example when the caller also performs scroll
    /// anchoring and shifts active wheel targets on prepend).
    pub(crate) fn smooth_state(mut self, state: &SmoothScrollState) -> Self {
        self.state = Some(state.clone());
        self
    }

    /// Enables or disables boundary rubber-band bounce.
    pub(crate) const fn bounce(mut self, enabled: bool) -> Self {
        self.bounce = enabled;
        self
    }

    /// Enables or disables the overlay vertical scrollbar.
    pub(crate) const fn scrollbar(mut self, enabled: bool) -> Self {
        self.scrollbar = enabled;
        self
    }
}

impl Styled for SmoothUniformListViewport {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SmoothUniformListViewport {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let base_handle = self.handle.0.borrow().base_handle.clone();
        let state = self.state.unwrap_or_else(|| {
            window
                .use_keyed_state((self.id.clone(), "smooth-wheel"), cx, |_, _| {
                    SmoothScrollState::new()
                })
                .read(cx)
                .clone()
        });
        let list = self.list.track_scroll(&self.handle).size_full();
        let driven = SmoothScrollDriver::new(base_handle.clone(), state, None, list);
        let content = ScrollBounce::new((self.id.clone(), "bounce"), &self.handle, driven)
            .enabled(self.bounce);

        let mut wrapper = div()
            .id(self.id.clone())
            .relative()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(content)
            .when(self.scrollbar, |el| {
                el.child(
                    div().absolute().inset_0().child(
                        Scrollbar::vertical(&base_handle)
                            .id((self.id.clone(), "scrollbar"))
                            .viewport_from_layout(),
                    ),
                )
            });
        wrapper.style().refine(&self.style);
        wrapper
    }
}

/// Self-managed vertical scroll viewport for pages, dialogs, and popovers that do not need to
/// store a [`ScrollHandle`] on `ManisApp`. Persists its [`ScrollHandle`] and [`SmoothScrollState`]
/// automatically per `id`.
#[derive(IntoElement)]
pub(crate) struct SmoothVerticalScroll {
    id: ElementId,
    scroll_area: Stateful<Div>,
    bounce: bool,
    scrollbar: bool,
    style: StyleRefinement,
}

impl SmoothVerticalScroll {
    pub(crate) fn new(id: impl Into<ElementId>, scroll_area: Stateful<Div>) -> Self {
        Self {
            id: id.into(),
            scroll_area,
            bounce: true,
            scrollbar: true,
            style: StyleRefinement::default(),
        }
    }

    /// Enables or disables the overlay vertical scrollbar.
    pub(crate) const fn scrollbar(mut self, enabled: bool) -> Self {
        self.scrollbar = enabled;
        self
    }
}

impl Styled for SmoothVerticalScroll {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SmoothVerticalScroll {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (handle, state) = window
            .use_keyed_state((self.id.clone(), "smooth-scroll-area"), cx, |_, _| {
                (ScrollHandle::new(), SmoothScrollState::new())
            })
            .read(cx)
            .clone();
        let scroll_area = self.scroll_area.overflow_y_scroll().track_scroll(&handle);
        let driven = SmoothScrollDriver::new(handle.clone(), state, None, scroll_area);
        let content =
            ScrollBounce::new((self.id.clone(), "bounce"), &handle, driven).enabled(self.bounce);

        let mut wrapper = div()
            .id(self.id.clone())
            .relative()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(content)
            .when(self.scrollbar, |el| {
                el.child(
                    div().absolute().inset_0().child(
                        Scrollbar::vertical(&handle)
                            .id((self.id.clone(), "scrollbar"))
                            .viewport_from_layout(),
                    ),
                )
            });
        wrapper.style().refine(&self.style);
        wrapper
    }
}

/// Convenience constructor for [`SmoothScrollViewport`].
pub(crate) fn smooth_scroll_viewport(
    id: impl Into<ElementId>,
    handle: &ScrollHandle,
    scroll_area: Stateful<Div>,
) -> SmoothScrollViewport {
    SmoothScrollViewport::new(id, handle, scroll_area)
}

/// Convenience constructor for [`SmoothUniformListViewport`].
pub(crate) fn smooth_uniform_list_viewport(
    id: impl Into<ElementId>,
    handle: &UniformListScrollHandle,
    list: UniformList,
) -> SmoothUniformListViewport {
    SmoothUniformListViewport::new(id, handle, list)
}

/// Convenience constructor for [`SmoothVerticalScroll`].
pub(crate) fn smooth_vertical_scroll(
    id: impl Into<ElementId>,
    scroll_area: Stateful<Div>,
) -> SmoothVerticalScroll {
    SmoothVerticalScroll::new(id, scroll_area)
}

const NESTED_SCROLL_GESTURE_GAP: Duration = Duration::from_millis(350);

/// Persistent scroll handle and gesture-ownership state for a `gpui::UniformList` nested inside
/// an outer vertically scrollable page.
#[derive(Clone, Default)]
pub(crate) struct NestedUniformListScroll {
    handle: UniformListScrollHandle,
    gesture: Rc<Cell<NestedScrollGesture>>,
    smooth: SmoothScrollState,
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

    pub(crate) fn base_handle(&self) -> ScrollHandle {
        self.handle.0.borrow().base_handle.clone()
    }

    #[cfg(test)]
    pub(crate) fn is_smooth_active(&self) -> bool {
        self.smooth.is_active()
    }
}

/// Wraps a nested `gpui::UniformList` in a fixed-height viewport with a themed vertical scrollbar,
/// 120Hz smooth mouse-wheel interpolation, and capture-phase scroll-event containment that stops
/// propagation while the list can scroll (or during an active continuous gesture's momentum tail)
/// and cleanly chains to the outer page once a new scroll starts at the top or bottom boundary.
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
    let driven = SmoothScrollDriver::without_capture(driver_handle, driver_smooth, None, list);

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
    handle: ScrollHandle,
    gesture: Rc<Cell<NestedScrollGesture>>,
    smooth: SmoothScrollState,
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
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || !hitbox.should_handle_scroll(window) {
                return;
            }
            handle_nested_vertical_scroll(&handle, &gesture, &smooth, event, window, view, cx);
        });
    }
}

fn handle_nested_vertical_scroll(
    handle: &ScrollHandle,
    gesture: &Cell<NestedScrollGesture>,
    smooth: &SmoothScrollState,
    event: &ScrollEvent,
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
    if let ScrollDelta::Lines(lines) = event.delta {
        gesture.set(NestedScrollGesture {
            locked_dir: 0,
            last_event_at: Some(now),
        });
        let lines_y = if lines.y == 0.0 { lines.x } else { lines.y };
        let reduce_motion = cx.reduce_motion();
        if let WheelOutcome::Consumed { animate } =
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

    let ScrollDelta::Pixels(delta) = event.delta else {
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
    use gpui::{
        Context, Div, InteractiveElement as _, IntoElement, Modifiers, ParentElement as _, Render,
        ScrollDelta, ScrollEvent, ScrollHandle, StatefulInteractiveElement as _, Styled as _,
        UniformListScrollHandle, Window, div, point, px,
    };

    use super::{
        SmoothScrollState, WHEEL_PIXELS_PER_LINE, smooth_scroll_viewport,
        smooth_uniform_list_viewport, smooth_vertical_scroll,
    };

    struct SmoothScrollHarness {
        handle: ScrollHandle,
        state: SmoothScrollState,
    }

    impl Render for SmoothScrollHarness {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let mut viewport = smooth_scroll_viewport(
                "smooth-harness-viewport",
                &self.handle,
                div()
                    .id("smooth-harness-scroll")
                    .debug_selector(|| "smooth-harness-scroll".to_owned())
                    .size_full()
                    .overflow_y_scroll()
                    .child(div().w_full().h(px(2_400.0))),
            );
            viewport.state = Some(self.state.clone());
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(viewport.flex_1().min_h_0().w_full())
        }
    }

    #[gpui::test]
    fn mouse_wheel_smoothly_glides_and_trackpad_cancels_animation(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let handle = ScrollHandle::new();
        let state = SmoothScrollState::new();
        let (_, cx) = cx.add_window_view(|_, _| SmoothScrollHarness {
            handle: handle.clone(),
            state: state.clone(),
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let center = cx
            .debug_bounds("smooth-harness-scroll")
            .expect("scroll area renders")
            .center();
        cx.simulate_mouse_move(center, None, Modifiers::none());

        // Single mouse wheel notch down schedules an amplified smooth glide and immediately moves
        // partway on the first frame so there is zero 1-frame input lag.
        cx.simulate_event(ScrollEvent {
            position: center,
            delta: ScrollDelta::Lines(point(0.0, -3.0)),
            ..Default::default()
        });
        let expected_target = -3.0 * WHEEL_PIXELS_PER_LINE;
        assert!(state.is_active(), "wheel notch should start smooth glide");
        assert_eq!(state.target_y(), Some(expected_target));
        let first_offset = f32::from(handle.offset().y);
        assert!(
            first_offset < 0.0 && first_offset > expected_target,
            "first frame should advance smoothly partway ({first_offset} vs {expected_target})"
        );

        // Subsequent prepaint frames converge smoothly to the target and stop automatically.
        for _ in 0..80 {
            if !state.is_active() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(4));
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(!state.is_active(), "animation should settle and pause");
        assert!(
            (f32::from(handle.offset().y) - expected_target).abs() < 1.0,
            "settled offset {} should match target {expected_target}",
            f32::from(handle.offset().y)
        );

        // Starting a new mouse-wheel glide and then sending a trackpad Pixels event must cancel
        // the wheel glide immediately and preserve native trackpad movement.
        cx.simulate_event(ScrollEvent {
            position: center,
            delta: ScrollDelta::Lines(point(0.0, -4.0)),
            ..Default::default()
        });
        assert!(state.is_active());
        let before_trackpad = handle.offset().y;
        cx.simulate_event(ScrollEvent {
            position: center,
            delta: ScrollDelta::Pixels(point(px(0.0), px(-12.0))),
            ..Default::default()
        });
        assert!(
            !state.is_active(),
            "trackpad gesture must cancel active mouse-wheel glide"
        );
        assert_eq!(handle.offset().y, before_trackpad - px(12.0));
    }

    #[gpui::test]
    fn external_offset_jump_cancels_active_wheel_glide(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let handle = ScrollHandle::new();
        let state = SmoothScrollState::new();
        let (_, cx) = cx.add_window_view(|_, _| SmoothScrollHarness {
            handle: handle.clone(),
            state: state.clone(),
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let center = cx
            .debug_bounds("smooth-harness-scroll")
            .expect("scroll area renders")
            .center();
        cx.simulate_mouse_move(center, None, Modifiers::none());
        cx.simulate_event(ScrollEvent {
            position: center,
            delta: ScrollDelta::Lines(point(0.0, -5.0)),
            ..Default::default()
        });
        assert!(state.is_active());

        // Simulate scrollbar drag / programmatic scroll_to_item jumping to -500px.
        handle.set_offset(point(px(0.0), px(-500.0)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            !state.is_active(),
            "external scroll jump must cancel smooth wheel animation"
        );
        assert_eq!(handle.offset().y, px(-500.0));
    }

    #[test]
    fn smooth_viewports_allow_disabling_overlay_scrollbar() {
        let scroll = smooth_scroll_viewport(
            "no-scrollbar-viewport",
            &ScrollHandle::new(),
            div().id("no-scrollbar-inner"),
        )
        .scrollbar(false);
        assert!(!scroll.scrollbar);

        let vertical =
            smooth_vertical_scroll("no-scrollbar-vertical", div().id("no-scrollbar-v-inner"))
                .scrollbar(false);
        assert!(!vertical.scrollbar);

        let list = smooth_uniform_list_viewport(
            "no-scrollbar-list",
            &UniformListScrollHandle::new(),
            gpui::uniform_list("no-scrollbar-list-inner", 0, |_, _, _| Vec::<Div>::new()),
        )
        .scrollbar(false);
        assert!(!list.scrollbar);
    }

    #[gpui::test]
    fn boundary_wheel_scrolling_never_jumps_back_under_non_default_text_size(
        cx: &mut gpui::TestAppContext,
    ) {
        struct StyledHarness {
            handle: ScrollHandle,
            state: SmoothScrollState,
        }

        impl Render for StyledHarness {
            fn render(
                &mut self,
                _window: &mut Window,
                _cx: &mut Context<Self>,
            ) -> impl IntoElement {
                let mut viewport = smooth_scroll_viewport(
                    "styled-harness-viewport",
                    &self.handle,
                    div()
                        .id("styled-harness-scroll")
                        .debug_selector(|| "styled-harness-scroll".to_owned())
                        .size_full()
                        .overflow_y_scroll()
                        .child(div().w_full().h(px(2_400.0))),
                );
                viewport.state = Some(self.state.clone());
                div()
                    .size_full()
                    .text_size(px(13.0))
                    .flex()
                    .flex_col()
                    .child(viewport.flex_1().min_h_0().w_full())
            }
        }

        cx.update(crate::init);
        let handle = ScrollHandle::new();
        let state = SmoothScrollState::new();
        let (_, cx) = cx.add_window_view(|_, _| StyledHarness {
            handle: handle.clone(),
            state: state.clone(),
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let center = cx
            .debug_bounds("styled-harness-scroll")
            .expect("scroll area renders")
            .center();
        cx.simulate_mouse_move(center, None, Modifiers::none());

        // Scrolling UP at the very top must never pull the viewport downward or start an animation.
        for _ in 0..4 {
            cx.simulate_event(ScrollEvent {
                position: center,
                delta: ScrollDelta::Lines(point(0.0, 3.0)),
                ..Default::default()
            });
            assert!(!state.is_active());
            assert_eq!(handle.offset().y, px(0.0));
        }

        // Scroll to the bottom edge and keep scrolling DOWN: offset must stay pinned at `-max_y`.
        let max_y = handle.max_offset().y;
        assert!(max_y > px(0.0));
        handle.set_offset(point(px(0.0), -max_y));
        cx.update(|window, cx| window.draw(cx).clear(cx));

        for _ in 0..4 {
            cx.simulate_event(ScrollEvent {
                position: center,
                delta: ScrollDelta::Lines(point(0.0, -3.0)),
                ..Default::default()
            });
            assert!(
                !state.is_active(),
                "downward wheel at bottom must not restart smooth glide"
            );
            assert_eq!(
                handle.offset().y,
                -max_y,
                "downward wheel at bottom must not jump upward off -max_y"
            );
        }
    }
}
