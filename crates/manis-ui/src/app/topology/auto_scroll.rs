use std::time::Duration;

use gpui::{Bounds, Context, Pixels, point, px};

use crate::app::ManisApp;

const AUTO_SCROLL_FRAME_MS: u16 = 16;
const AUTO_SCROLL_DWELL_MS: u16 = 200;
const AUTO_SCROLL_VIEWPORT_PAD: f32 = 16.0;

#[derive(Clone, Copy)]
struct ScrollSegment {
    from_y: f32,
    to_y: f32,
    duration_ms: u16,
}

/// Smooth auto-scroll trajectory for one overflowing tree column so connected items outside the
/// viewport glide smoothly into view (sweeping from the first connected item to the last when
/// their span exceeds one viewport height).
pub(super) struct ColumnAutoScrollTrack {
    scroll_handle: gpui::ScrollHandle,
    segments: Vec<ScrollSegment>,
    total_ms: u16,
    last_applied_y: Option<f32>,
    cancelled: bool,
}

impl ColumnAutoScrollTrack {
    fn sample(&self, elapsed_ms: u16) -> f32 {
        let mut cursor = 0u16;
        for segment in &self.segments {
            if segment.duration_ms == 0 {
                continue;
            }
            let end = cursor.saturating_add(segment.duration_ms);
            if elapsed_ms < end {
                let raw = f32::from(elapsed_ms - cursor) / f32::from(segment.duration_ms);
                let eased = ease_in_out_cubic(raw);
                return segment.from_y + (segment.to_y - segment.from_y) * eased;
            }
            cursor = end;
        }
        self.segments.last().map_or(0.0, |segment| segment.to_y)
    }
}

fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

fn scroll_duration_ms(distance: f32, min_ms: u16, max_ms: u16, px_per_sec: f32) -> u16 {
    let clamped_ms =
        ((distance.max(0.0) / px_per_sec) * 1000.0).clamp(f32::from(min_ms), f32::from(max_ms));
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped_ms is bounded within [min_ms, max_ms] where both are u16"
    )]
    {
        clamped_ms.round() as u16
    }
}

pub(super) fn build_column_auto_scroll_track(
    scroll_handle: gpui::ScrollHandle,
    viewport: Bounds<Pixels>,
    active_bounds: &[Bounds<Pixels>],
) -> Option<ColumnAutoScrollTrack> {
    let max_y = scroll_handle.max_offset().y.as_f32();
    let vp_h = viewport.size.height.as_f32();
    if max_y <= 1.0 || vp_h <= 1.0 || active_bounds.is_empty() {
        return None;
    }

    let cur_offset_y = scroll_handle.offset().y.as_f32();
    let cur_y = (-cur_offset_y).clamp(0.0, max_y);

    let mut first_top = f32::INFINITY;
    let mut last_bottom = f32::NEG_INFINITY;
    for bounds in active_bounds {
        let top = (bounds.top() - viewport.top()).as_f32() - cur_offset_y;
        let bottom = (bounds.bottom() - viewport.top()).as_f32() - cur_offset_y;
        first_top = first_top.min(top);
        last_bottom = last_bottom.max(bottom);
    }
    if !first_top.is_finite() || !last_bottom.is_finite() {
        return None;
    }

    // All connected items are already completely inside the visible viewport.
    if first_top >= cur_y - 1.0 && last_bottom <= cur_y + vp_h + 1.0 {
        return None;
    }

    let first_y = (first_top - AUTO_SCROLL_VIEWPORT_PAD).clamp(0.0, max_y);
    let last_y = (last_bottom + AUTO_SCROLL_VIEWPORT_PAD - vp_h).clamp(0.0, max_y);

    let mut segments = Vec::new();
    if last_y > first_y + 1.0 {
        // Active items exceed a single viewport: glide to the first active item (if needed),
        // hold briefly so its connection registers, then sweep smoothly to the last active item.
        if (cur_y - first_y).abs() > 2.0 {
            segments.push(ScrollSegment {
                from_y: cur_y,
                to_y: first_y,
                duration_ms: scroll_duration_ms((first_y - cur_y).abs(), 220, 560, 1200.0),
            });
        }
        segments.push(ScrollSegment {
            from_y: first_y,
            to_y: first_y,
            duration_ms: AUTO_SCROLL_DWELL_MS,
        });
        segments.push(ScrollSegment {
            from_y: first_y,
            to_y: last_y,
            duration_ms: scroll_duration_ms(last_y - first_y, 700, 2400, 480.0),
        });
    } else {
        // All active items fit within a single viewport, but at least one is currently off-screen:
        // glide smoothly so the active span sits centered in the column viewport.
        let target_y = (f32::midpoint(first_top, last_bottom) - vp_h * 0.5).clamp(0.0, max_y);
        if (target_y - cur_y).abs() <= 1.0 {
            return None;
        }
        segments.push(ScrollSegment {
            from_y: cur_y,
            to_y: target_y,
            duration_ms: scroll_duration_ms((target_y - cur_y).abs(), 260, 680, 950.0),
        });
    }

    let total_ms = segments
        .iter()
        .fold(0u16, |acc, seg| acc.saturating_add(seg.duration_ms));
    (total_ms > 0).then_some(ColumnAutoScrollTrack {
        scroll_handle,
        segments,
        total_ms,
        last_applied_y: Some(cur_y),
        cancelled: false,
    })
}

impl ManisApp {
    pub(super) fn start_topology_auto_scroll(
        &mut self,
        mut tracks: Vec<ColumnAutoScrollTrack>,
        cx: &mut Context<Self>,
    ) {
        self.topology.cancel_auto_scroll();
        if tracks.is_empty() {
            return;
        }
        let generation = self.topology.auto_scroll_generation;
        let max_total_ms = tracks.iter().map(|track| track.total_ms).max().unwrap_or(0);
        if max_total_ms == 0 {
            return;
        }

        let task = cx.spawn(async move |this, cx| {
            let mut elapsed_ms = 0u16;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(u64::from(AUTO_SCROLL_FRAME_MS)))
                    .await;
                elapsed_ms = elapsed_ms.saturating_add(AUTO_SCROLL_FRAME_MS);

                let Some(entity) = this.upgrade() else {
                    break;
                };
                let keep_going = entity.update(cx, |this, cx| {
                    if this.topology.auto_scroll_generation != generation {
                        return false;
                    }
                    let mut any_changed = false;
                    let mut any_active = false;
                    for track in &mut tracks {
                        if track.cancelled {
                            continue;
                        }
                        let current_max = track.scroll_handle.max_offset().y.as_f32().max(0.0);
                        let current_offset = track.scroll_handle.offset();
                        let actual_y = -current_offset.y.as_f32();
                        if let Some(expected_y) = track.last_applied_y {
                            let clamped_expected = expected_y.clamp(0.0, current_max);
                            if (actual_y - clamped_expected).abs() > 1.5 {
                                // Yield immediately when the user manually scrolls this column.
                                track.cancelled = true;
                                continue;
                            }
                        }

                        let next_y = track.sample(elapsed_ms).clamp(0.0, current_max);
                        if (actual_y - next_y).abs() > 0.25 {
                            track
                                .scroll_handle
                                .set_offset(point(current_offset.x, px(-next_y)));
                            any_changed = true;
                        }
                        track.last_applied_y = Some(next_y);
                        if elapsed_ms < track.total_ms {
                            any_active = true;
                        }
                    }

                    if any_changed {
                        cx.notify();
                    }
                    if !any_active || elapsed_ms >= max_total_ms {
                        if this.topology.auto_scroll_generation == generation {
                            this.topology.auto_scroll_task = None;
                        }
                        return false;
                    }
                    true
                });

                if !keep_going {
                    break;
                }
            }
        });
        self.topology.auto_scroll_task = Some(task);
    }
}
