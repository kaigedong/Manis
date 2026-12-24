//! Shared Cairo cubic Bézier overlay, port-dot renderer, and peer-column auto-scroll helpers
//! powering both Linux GTK4 Topology workbenches (`Nodes` DAG & `Rules` 3-column Flow Lens).

use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::TAU;
use std::rc::Rc;

use gtk4::prelude::*;
use manis_service::topology::{TopoEdge, TopoEdgeTone};

use crate::theme::{CairoPalette, active_cairo_palette};

/// Which side of a topology card carries an anchor port dot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortSide {
    Left,
    Right,
}

/// Live GTK4 widget pair registered for a logical port key (`p:<id>`, `n:<name>`, `r:<id>`, etc.).
#[derive(Clone)]
pub struct PortAnchor {
    pub card: gtk4::Widget,
    pub viewport: gtk4::Widget,
}

/// Specification for one left/right edge anchor dot drawn by Cairo so dots join Bézier ends
/// with sub-pixel accuracy.
#[derive(Clone, Debug)]
pub struct PortDotSpec {
    pub key: String,
    pub side: PortSide,
    pub tone: TopoEdgeTone,
    pub filled: bool,
    pub emphasized: bool,
    pub dimmed: bool,
}

/// Frame-synchronized geometry & edge state rendered by the non-pickable Cairo overlay.
#[derive(Default)]
pub struct TopologyCanvasData {
    pub ports: HashMap<String, PortAnchor>,
    pub edges: Vec<TopoEdge>,
    pub dots: Vec<PortDotSpec>,
}

fn tone_rgb(tone: TopoEdgeTone, pal: CairoPalette) -> (f64, f64, f64) {
    match tone {
        TopoEdgeTone::Idle | TopoEdgeTone::Dimmed => pal.border_strong,
        TopoEdgeTone::Candidate => pal.accent,
        TopoEdgeTone::ParentRoute | TopoEdgeTone::RouteMatch => pal.route,
        TopoEdgeTone::ActiveExit | TopoEdgeTone::PendingAdd => pal.ok,
        TopoEdgeTone::NeutralBuiltin => pal.text_primary,
        TopoEdgeTone::PendingRemove => pal.err,
    }
}

fn endpoint_visibility(y: f64, vp_top: f64, vp_bottom: f64) -> f64 {
    if y <= vp_top || y >= vp_bottom {
        return 0.0;
    }
    let dist = (y - vp_top).min(vp_bottom - y);
    (dist / 12.0).clamp(0.0, 1.0)
}

/// Builds a non-targetable (`can_target = false`) Cairo `DrawingArea` that paints cubic Bézier
/// wires and port anchor dots across independently scrollable columns in real time.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn build_topology_drawing_area(data: Rc<RefCell<TopologyCanvasData>>) -> gtk4::DrawingArea {
    let area = gtk4::DrawingArea::builder()
        .hexpand(true)
        .vexpand(true)
        .can_target(false)
        .can_focus(false)
        .build();

    area.set_draw_func(move |widget, cr, _width, _height| {
        if widget.root().is_none() {
            return;
        }
        let state = data.borrow();
        let pal = active_cairo_palette();

        // Sort indices by visual layer so highlighted/active wires always paint on top.
        let mut order: Vec<usize> = (0..state.edges.len()).collect();
        order.sort_by_key(|&i| state.edges[i].layer);

        cr.set_line_cap(gtk4::cairo::LineCap::Round);
        for idx in order {
            let edge = &state.edges[idx];
            let (Some(from_anchor), Some(to_anchor)) = (
                state.ports.get(&edge.from_key),
                state.ports.get(&edge.to_key),
            ) else {
                continue;
            };
            if from_anchor.card.root().is_none() || to_anchor.card.root().is_none() {
                continue;
            }
            let (Some(from_rect), Some(to_rect), Some(from_vp), Some(to_vp)) = (
                from_anchor.card.compute_bounds(widget),
                to_anchor.card.compute_bounds(widget),
                from_anchor.viewport.compute_bounds(widget),
                to_anchor.viewport.compute_bounds(widget),
            ) else {
                continue;
            };

            let x1 = f64::from(from_rect.x() + from_rect.width());
            let y1 = f64::from(from_rect.y() + from_rect.height() * 0.5);
            let x2 = f64::from(to_rect.x());
            let y2 = f64::from(to_rect.y() + to_rect.height() * 0.5);

            let vis1 = endpoint_visibility(
                y1,
                f64::from(from_vp.y()),
                f64::from(from_vp.y() + from_vp.height()),
            );
            let vis2 = endpoint_visibility(
                y2,
                f64::from(to_vp.y()),
                f64::from(to_vp.y() + to_vp.height()),
            );
            let vis = vis1.min(vis2);
            if vis <= 0.01 {
                continue;
            }

            let dx = ((x2 - x1) * 0.48).max(28.0);
            let (r, g, b) = tone_rgb(edge.tone, pal);
            let alpha = (f64::from(edge.alpha) * vis).clamp(0.0, 1.0);
            cr.set_source_rgba(r, g, b, alpha);
            cr.set_line_width(f64::from(edge.width));
            if edge.dashed {
                cr.set_dash(&[5.0, 4.0], 0.0);
            } else {
                cr.set_dash(&[], 0.0);
            }
            cr.move_to(x1, y1);
            cr.curve_to(x1 + dx, y1, x2 - dx, y2, x2, y2);
            let _ = cr.stroke();
        }

        // Paint crisp circular anchor port dots directly on card edges.
        cr.set_dash(&[], 0.0);
        for dot in &state.dots {
            let Some(anchor) = state.ports.get(&dot.key) else {
                continue;
            };
            if anchor.card.root().is_none() {
                continue;
            }
            let (Some(rect), Some(vp)) = (
                anchor.card.compute_bounds(widget),
                anchor.viewport.compute_bounds(widget),
            ) else {
                continue;
            };
            let cx = match dot.side {
                PortSide::Left => f64::from(rect.x()),
                PortSide::Right => f64::from(rect.x() + rect.width()),
            };
            let cy = f64::from(rect.y() + rect.height() * 0.5);
            let vis = endpoint_visibility(cy, f64::from(vp.y()), f64::from(vp.y() + vp.height()));
            if vis <= 0.05 {
                continue;
            }
            let radius = if dot.emphasized { 4.3 } else { 3.5 };
            let opacity = (if dot.dimmed { 0.30 } else { 1.0 }) * vis;
            let (sr, sg, sb) = tone_rgb(dot.tone, pal);
            let (fr, fg, fb) = if dot.filled {
                (sr, sg, sb)
            } else {
                pal.card_bg
            };

            cr.arc(cx, cy, radius, 0.0, TAU);
            cr.set_source_rgba(fr, fg, fb, opacity);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(sr, sg, sb, opacity);
            cr.set_line_width(1.6);
            let _ = cr.stroke();
        }
    });

    area
}

/// Connects both vertical and horizontal scroll adjustments of `scroller` to repaint `area`.
pub fn wire_scroller_redraw(scroller: &gtk4::ScrolledWindow, area: &gtk4::DrawingArea) {
    let area_v = area.clone();
    scroller.vadjustment().connect_value_changed(move |_| {
        area_v.queue_draw();
    });
    let area_h = area.clone();
    scroller.hadjustment().connect_value_changed(move |_| {
        area_h.queue_draw();
    });
}

/// Adjusts `scroller.vadjustment()` so that the first/central target widget in `targets`
/// becomes comfortably visible when a peer column card is pinned.
pub fn auto_scroll_scroller_to_widgets(scroller: &gtk4::ScrolledWindow, targets: &[gtk4::Widget]) {
    if targets.is_empty() || scroller.root().is_none() {
        return;
    }
    let vadj = scroller.vadjustment();
    let page = vadj.page_size();
    let cur = vadj.value();
    let max_val = (vadj.upper() - page).max(0.0);
    if max_val <= 1.0 || page <= 1.0 {
        return;
    }

    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for w in targets {
        if w.root().is_none() {
            continue;
        }
        if let Some(rect) = w.compute_bounds(scroller) {
            let top = f64::from(rect.y());
            let bottom = top + f64::from(rect.height());
            min_y = min_y.min(top);
            max_y = max_y.max(bottom);
        }
    }
    if !min_y.is_finite() || !max_y.is_finite() {
        return;
    }
    // Already comfortably visible inside the viewport.
    if min_y >= 12.0 && max_y <= page - 12.0 {
        return;
    }
    let center_rel = f64::midpoint(min_y, max_y);
    let desired = (cur + center_rel - page * 0.45).clamp(0.0, max_val);
    vadj.set_value(desired);
}

/// Helper building a color legend swatch + label for the Topology Inspector Bar.
#[must_use]
pub fn make_legend_entry(swatch_class: &str, label: &str) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    row.set_valign(gtk4::Align::Center);
    let swatch = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    swatch.add_css_class("manis-topo-legend-swatch");
    swatch.add_css_class(swatch_class);
    swatch.set_valign(gtk4::Align::Center);
    row.append(&swatch);

    let lbl = gtk4::Label::new(Some(label));
    lbl.add_css_class("manis-caption");
    row.append(&lbl);
    row
}
