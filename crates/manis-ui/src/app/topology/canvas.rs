use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, ContentMask, Div, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, PathBuilder, Pixels, Point, Rgba, SharedString, StatefulInteractiveElement,
    Styled, canvas, div, point, px,
};

use crate::theme::{Radius, Theme};

/// Frame-local registry mapping logical row keys to their laid-out window bounds.
pub(super) type PortRegistry = Rc<RefCell<HashMap<String, Bounds<Pixels>>>>;

/// Frame-local topology layout tracking each card's window bounds alongside its owning column's
/// visible scroll viewport so Bézier edges stay anchored during per-column scrolling and smoothly
/// fade out when a card scrolls past its column viewport.
///
/// GPUI runs every element's `prepaint` pass before any element's `paint` pass, so columns and
/// cards record their exact laid-out rectangles during `prepaint` and the Bézier canvas reads them
/// during `paint` with zero one-frame lag.
#[derive(Default)]
pub(super) struct TopologyLayout {
    ports: HashMap<String, (Bounds<Pixels>, String)>,
    viewports: HashMap<String, Bounds<Pixels>>,
}

impl TopologyLayout {
    pub(super) fn viewport(&self, column_key: &str) -> Option<Bounds<Pixels>> {
        self.viewports.get(column_key).copied()
    }

    pub(super) fn port_bounds(&self, port_key: &str) -> Option<Bounds<Pixels>> {
        self.ports.get(port_key).map(|(bounds, _)| *bounds)
    }
}

pub(super) type LayoutRegistry = Rc<RefCell<TopologyLayout>>;

pub(super) fn new_layout_registry() -> LayoutRegistry {
    Rc::new(RefCell::new(TopologyLayout::default()))
}

pub(super) fn column_viewport_tracker(registry: LayoutRegistry, column_key: String) -> AnyElement {
    canvas(
        move |bounds, _, _| {
            registry.borrow_mut().viewports.insert(column_key, bounds);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

pub(super) fn card_port_tracker(
    registry: LayoutRegistry,
    port_key: String,
    column_key: String,
) -> AnyElement {
    canvas(
        move |bounds, _, _| {
            registry
                .borrow_mut()
                .ports
                .insert(port_key, (bounds, column_key));
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

#[derive(Clone, Copy)]
pub(super) enum EdgeOrientation {
    /// Connects right-center of `from` to left-center of `to` (left-to-right tree flow).
    Horizontal,
}

pub(super) struct BezierEdge {
    pub(super) from_key: String,
    pub(super) to_key: String,
    pub(super) orientation: EdgeOrientation,
    pub(super) color: Rgba,
    pub(super) width: f32,
    pub(super) dashed: bool,
    pub(super) layer: u8,
}

pub(super) fn with_alpha(color: Rgba, alpha: f32) -> Rgba {
    Rgba {
        a: alpha.clamp(0.0, 1.0),
        ..color
    }
}

fn endpoint_visibility(y: Pixels, viewport: Bounds<Pixels>) -> f32 {
    let top = viewport.top().as_f32();
    let bottom = viewport.bottom().as_f32();
    let y = y.as_f32();
    if y <= top || y >= bottom {
        return 0.0;
    }
    let dist = (y - top).min(bottom - y);
    (dist / 10.0).clamp(0.0, 1.0)
}

pub(super) fn paint_edges_canvas(
    registry: LayoutRegistry,
    mut edges: Vec<BezierEdge>,
) -> AnyElement {
    edges.sort_by_key(|edge| edge.layer);
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let layout = registry.borrow();
            let clip_mask = layout
                .viewports
                .values()
                .copied()
                .reduce(|acc, next| acc.union(&next))
                .map(|bounds| ContentMask { bounds });
            window.with_content_mask(clip_mask, |window| {
                for edge in &edges {
                    let (Some((from, from_col)), Some((to, to_col))) = (
                        layout.ports.get(&edge.from_key),
                        layout.ports.get(&edge.to_key),
                    ) else {
                        continue;
                    };
                    let (p1, p2, c1, c2) = bezier_anchors(*from, *to, edge.orientation);
                    let vis_from = layout
                        .viewports
                        .get(from_col)
                        .map_or(1.0, |vp| endpoint_visibility(p1.y, *vp));
                    let vis_to = layout
                        .viewports
                        .get(to_col)
                        .map_or(1.0, |vp| endpoint_visibility(p2.y, *vp));
                    let visibility = vis_from.min(vis_to);
                    if visibility <= 0.01 {
                        continue;
                    }
                    let mut builder = PathBuilder::stroke(px(edge.width));
                    if edge.dashed {
                        builder = builder.dash_array(&[px(5.0), px(4.0)]);
                    }
                    builder.move_to(p1);
                    builder.cubic_bezier_to(p2, c1, c2);
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, with_alpha(edge.color, edge.color.a * visibility));
                    }
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

fn bezier_anchors(
    from: Bounds<Pixels>,
    to: Bounds<Pixels>,
    orientation: EdgeOrientation,
) -> (Point<Pixels>, Point<Pixels>, Point<Pixels>, Point<Pixels>) {
    match orientation {
        EdgeOrientation::Horizontal => {
            let p1 = point(from.right(), from.center().y);
            let p2 = point(to.left(), to.center().y);
            let dx = px(((p2.x - p1.x).as_f32() * 0.48).max(32.0));
            (p1, p2, point(p1.x + dx, p1.y), point(p2.x - dx, p2.y))
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum PortSide {
    Left,
    Right,
}

/// Visual anchor dot mounted on the left or right edge of a horizontal tree card.
pub(super) fn port_dot(side: PortSide, fill: Rgba, border: Rgba, emphasized: bool) -> Div {
    let diameter = if emphasized { 10.0 } else { 8.0 };
    let offset = -(diameter / 2.0);
    let dot = div()
        .absolute()
        .size(px(diameter))
        .rounded_full()
        .bg(fill)
        .border_2()
        .border_color(border);
    match side {
        PortSide::Left => dot.left(px(offset)).top(gpui::relative(0.5)).mt(px(offset)),
        PortSide::Right => dot
            .right(px(offset))
            .top(gpui::relative(0.5))
            .mt(px(offset)),
    }
}

/// Colored column-tier badge rendered in each horizontal tree column header.
pub(super) fn col_tag(label: impl Into<SharedString>, fg: Rgba, bg: Rgba) -> Div {
    div()
        .self_start()
        .px(px(8.0))
        .py(px(2.5))
        .rounded(Radius::Badge.px())
        .bg(bg)
        .text_size(px(11.0))
        .line_height(px(16.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .child(label.into())
}

pub(super) const TREE_COL_LEFT_PAD: f32 = 12.0;
pub(super) const TREE_COL_RIGHT_PAD: f32 = 8.0;

fn tree_column_frame(
    column_key: String,
    header: AnyElement,
    body: AnyElement,
    registry: LayoutRegistry,
    min_width: Option<Pixels>,
    body_top_pad: Option<Pixels>,
    theme: Theme,
) -> Div {
    let left_pad = px(TREE_COL_LEFT_PAD);
    let right_pad = px(TREE_COL_RIGHT_PAD);
    let mut viewport = div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(column_viewport_tracker(registry, column_key))
        .child(body);
    if let Some(top_pad) = body_top_pad {
        viewport = viewport.pt(top_pad);
    }
    div()
        .relative()
        .flex_1()
        .min_w(min_width.unwrap_or(px(0.0)))
        .h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .child(
            div()
                .flex_shrink_0()
                .pl(left_pad)
                .pr(right_pad)
                .pb(px(8.0))
                .border_b_1()
                .border_color(theme.outline_subtle)
                .flex()
                .flex_col()
                .child(header),
        )
        .child(viewport)
}

pub(super) struct ScrollableTreeColumn<'a> {
    pub(super) scroll_id: SharedString,
    pub(super) column_key: String,
    pub(super) header: AnyElement,
    pub(super) cards: Vec<AnyElement>,
    pub(super) card_gap: Pixels,
    pub(super) scroll_handle: &'a gpui::ScrollHandle,
    pub(super) registry: LayoutRegistry,
    pub(super) min_width: Option<Pixels>,
    pub(super) card_horizontal_padding: bool,
}

/// A full-height horizontal tree column with a pinned header and an independently scrollable
/// vertical card list (without scrollbar chrome) whose padding preserves left/right ports and
/// left-edge membership `+`/`-` badges.
pub(super) fn scrollable_tree_column(column: ScrollableTreeColumn<'_>, theme: Theme) -> Div {
    let ScrollableTreeColumn {
        scroll_id,
        column_key,
        header,
        cards,
        card_gap,
        scroll_handle,
        registry,
        min_width,
        card_horizontal_padding,
    } = column;
    let debug_selector = scroll_id.to_string();
    let scroll_id = ElementId::Name(scroll_id);
    let left_pad = px(TREE_COL_LEFT_PAD);
    let right_pad = px(TREE_COL_RIGHT_PAD);
    let body = crate::smooth_scroll::smooth_scroll_viewport(
        (scroll_id.clone(), "viewport"),
        scroll_handle,
        div()
            .id(scroll_id)
            .debug_selector(move || debug_selector)
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .pl(if card_horizontal_padding {
                        left_pad
                    } else {
                        px(0.0)
                    })
                    .pr(if card_horizontal_padding {
                        right_pad
                    } else {
                        px(0.0)
                    })
                    .py(px(6.0))
                    .flex()
                    .flex_col()
                    .gap(card_gap)
                    .children(cards),
            ),
    )
    .bounce(false)
    .scrollbar(false)
    .size_full()
    .into_any_element();
    tree_column_frame(column_key, header, body, registry, min_width, None, theme)
}

/// Virtualized variant of `scrollable_tree_column` whose body is already a self-scrolling
/// `uniform_list` element so large node sets stay within the 120Hz frame budget.
pub(super) fn scrollable_virtual_tree_column(
    column_key: String,
    header: AnyElement,
    body: AnyElement,
    registry: LayoutRegistry,
    min_width: Option<Pixels>,
    theme: Theme,
) -> Div {
    tree_column_frame(
        column_key,
        header,
        body,
        registry,
        min_width,
        Some(px(6.0)),
        theme,
    )
}

/// Shared inspector card chrome used by both topology trees.
pub(super) fn topology_inspector_bar(
    id: &'static str,
    active_border: Rgba,
    has_focus: bool,
    summary: Div,
    right: Div,
    theme: Theme,
) -> gpui::Stateful<Div> {
    crate::components::card_surface(theme)
        .id(id)
        .debug_selector(move || id.to_owned())
        .px(px(14.0))
        .py(px(10.0))
        .border_color(if has_focus {
            active_border
        } else {
            theme.outline_subtle
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(crate::theme::Space::Md.px())
        .flex_wrap()
        .child(summary)
        .child(right)
}

/// Shared rounded topology card wrapper with focus/dimming styling.
pub(super) fn topology_card_shell(
    id: impl Into<ElementId>,
    selector: String,
    bg: Rgba,
    border: Rgba,
    dimmed: bool,
) -> gpui::Stateful<Div> {
    let card = div()
        .id(id)
        .debug_selector(move || selector)
        .relative()
        .px(px(11.0))
        .py(px(7.5))
        .rounded(px(10.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .cursor_pointer()
        .flex()
        .flex_col()
        .gap(px(4.0));
    if dimmed { card.opacity(0.28) } else { card }
}

/// Subtle arrow separator between segments in topology inspector breadcrumbs.
pub(super) fn topology_arrow_sep(theme: Theme) -> Div {
    div()
        .text_size(px(11.0))
        .text_color(theme.text_tertiary)
        .child("→")
}

/// Small solid line swatch used in the inspector legend.
pub(super) fn legend_entry(color: Rgba, label: &'static str, text_color: Rgba) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .flex_shrink_0()
        .child(div().w(px(16.0)).h(px(2.5)).rounded_full().bg(color))
        .child(
            div()
                .text_size(px(11.5))
                .line_height(px(16.0))
                .text_color(text_color)
                .child(label),
        )
}

/// Short protocol tag that fits cleanly inside compact node tiles.
pub(super) fn compact_protocol_label(protocol: &str) -> String {
    let trimmed = protocol.trim();
    if trimmed.eq_ignore_ascii_case("hysteria2") {
        "Hy2".to_owned()
    } else if trimmed.eq_ignore_ascii_case("shadowsocks") {
        "SS".to_owned()
    } else if trimmed.eq_ignore_ascii_case("wireguard") {
        "WG".to_owned()
    } else if trimmed.eq_ignore_ascii_case("reality") {
        "REAL".to_owned()
    } else if trimmed.len() > 6 {
        trimmed.chars().take(6).collect()
    } else {
        trimmed.to_owned()
    }
}
