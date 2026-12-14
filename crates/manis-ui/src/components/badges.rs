use gpui::{
    AnyElement, Div, ElementId, FontWeight, ParentElement, Rgba, SharedString, Stateful, Styled,
    div, prelude::*, px,
};

use crate::{
    localization::{Language, copy},
    theme::{MONO_FAMILY, Radius, Space, TextRole, Theme},
};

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
