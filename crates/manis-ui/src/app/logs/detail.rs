use gpui::{ClipboardItem, Div, FontWeight, ParentElement, Styled, div, px};
use gpui_component::IconName;

use super::{
    LogEntryDetail, LogLevel, display_log_text, format_local_time_ms, log_level_badge,
    parser::{ParsedTrafficLog, parse_mihomo_traffic_log, rule_draft_from_traffic_log},
};
use crate::{
    app::ManisApp,
    components::{ActionRole, action_button, style_action_button},
    localization::Language,
    theme::{ControlSize, MONO_FAMILY, Radius, Space, TextRole, Theme},
};

pub(super) fn log_detail_drawer(
    detail: &LogEntryDetail,
    offset_seconds: i32,
    language: Language,
    theme: Theme,
    cx: &mut gpui::Context<ManisApp>,
) -> Div {
    let raw_display = detail.raw_display(language);
    let parsed_traffic = detail
        .is_kernel()
        .then(|| parse_mihomo_traffic_log(&raw_display))
        .flatten();
    let actions = detail_drawer_actions(
        parsed_traffic.as_ref(),
        detail.copy_line(language, offset_seconds),
        language,
        cx,
    );
    let header = detail_drawer_header(detail, offset_seconds, actions, language, theme);

    let mut drawer = div()
        .flex_shrink_0()
        .w_full()
        .px(Space::Lg.px())
        .py(Space::Md.px())
        .rounded_b(Radius::Card.px() - px(1.0))
        .bg(theme.surface_low)
        .border_t_1()
        .border_color(theme.outline_subtle)
        .flex()
        .flex_col()
        .gap(Space::Sm.px())
        .child(header);

    if let Some(parsed) = parsed_traffic.as_ref() {
        drawer = drawer.child(traffic_detail_fields(parsed, language, theme));
    }

    let raw_box = div()
        .w_full()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(Radius::Control.px())
        .bg(theme.surface_base)
        .border_1()
        .border_color(theme.outline_subtle)
        .font_family(MONO_FAMILY)
        .text_size(px(11.5))
        .line_height(px(17.0))
        .text_color(match LogLevel::classify(detail.level()) {
            LogLevel::Error => theme.status_error,
            LogLevel::Warn => theme.status_warning,
            _ => theme.text_primary,
        })
        .child(raw_display);

    drawer.child(raw_box)
}

fn detail_drawer_actions(
    parsed_traffic: Option<&ParsedTrafficLog<'_>>,
    copy_text: String,
    language: Language,
    cx: &mut gpui::Context<ManisApp>,
) -> Div {
    let copied_notice = match language {
        Language::SimplifiedChinese => "已复制该条日志。",
        Language::English => "Log entry copied.",
    };
    let mut actions = div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(Space::Xs.px());
    if let Some(parsed) = parsed_traffic {
        let draft = rule_draft_from_traffic_log(parsed);
        let create_label = match language {
            Language::SimplifiedChinese => "创建分流规则",
            Language::English => "Create Rule",
        };
        actions = actions.child(
            action_button(
                "log-detail-create-rule",
                create_label,
                ActionRole::Secondary,
                ControlSize::Compact,
            )
            .icon(IconName::Plus)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_manual_rule_editor_for_connection(
                    draft.kind,
                    draft.value.clone(),
                    draft.policy_hint.clone(),
                    draft.prefills.clone(),
                    window,
                    cx,
                );
            })),
        );
    }

    let copy_label = match language {
        Language::SimplifiedChinese => "复制此条",
        Language::English => "Copy",
    };
    actions
        .child(
            action_button(
                "log-detail-copy",
                copy_label,
                ActionRole::Secondary,
                ControlSize::Compact,
            )
            .icon(IconName::Copy)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                copied_notice.clone_into(&mut this.status);
                cx.notify();
            })),
        )
        .child(
            style_action_button(
                gpui_component::button::Button::new("log-detail-close").icon(IconName::Close),
                ActionRole::Secondary,
                ControlSize::Icon,
            )
            .accessibility_label(match language {
                Language::SimplifiedChinese => "关闭日志详情",
                Language::English => "Close log details",
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.telemetry.logs_state.selected = None;
                cx.notify();
            })),
        )
}

fn detail_drawer_header(
    detail: &LogEntryDetail,
    offset_seconds: i32,
    actions: Div,
    language: Language,
    theme: Theme,
) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(Space::Sm.px())
        .child(
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(Space::Sm.px())
                .child(log_level_badge(detail.level(), theme))
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(Radius::Badge.px() - px(1.0))
                        .bg(theme.surface_base)
                        .border_1()
                        .border_color(theme.outline_subtle)
                        .font_family(MONO_FAMILY)
                        .text_size(px(11.0))
                        .line_height(px(16.0))
                        .text_color(theme.text_secondary)
                        .child(detail.source_reference(language)),
                )
                .child(
                    div()
                        .font_family(MONO_FAMILY)
                        .text_size(TextRole::Metadata.size())
                        .line_height(TextRole::Metadata.line_height())
                        .text_color(theme.text_tertiary)
                        .child(format_local_time_ms(detail.timestamp_ms(), offset_seconds)),
                ),
        )
        .child(actions)
}

fn traffic_detail_fields(parsed: &ParsedTrafficLog<'_>, language: Language, theme: Theme) -> Div {
    let target = match parsed.target_port {
        Some(port) => format!("{}:{port}", parsed.target_host),
        None => parsed.target_host.to_owned(),
    };
    let rule = match (parsed.rule_kind, parsed.rule_payload) {
        (Some(kind), Some(payload)) => format!("{kind}({payload})"),
        (Some(kind), None) => kind.to_owned(),
        (None, _) => match language {
            Language::SimplifiedChinese => "无规则",
            Language::English => "None",
        }
        .to_owned(),
    };
    let route = match parsed.group {
        Some(group) => format!("{group} → {}", parsed.exit),
        None => parsed.exit.to_owned(),
    };
    let (src_label, proc_label, target_label, rule_label, route_label) = match language {
        Language::SimplifiedChinese => ("来源", "完整进程", "目标", "命中规则", "出口路径"),
        Language::English => ("Source", "Process", "Target", "Rule", "Route"),
    };

    let mut fields = div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(Space::Lg.px())
        .gap_y(px(4.0))
        .child(detail_field(
            src_label,
            format!("{} {}", parsed.protocol, parsed.source_addr),
            theme,
        ));
    if let Some(process) = parsed.process {
        fields = fields.child(detail_field(proc_label, process.to_owned(), theme));
    }
    fields
        .child(detail_field(target_label, target, theme))
        .child(detail_field(rule_label, rule, theme))
        .child(detail_field(route_label, route, theme))
}

fn detail_field(label: &'static str, value: String, theme: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(5.0))
        .child(
            div()
                .text_size(px(11.0))
                .line_height(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_tertiary)
                .child(label),
        )
        .child(
            div()
                .font_family(MONO_FAMILY)
                .text_size(px(11.5))
                .line_height(px(16.0))
                .text_color(theme.text_primary)
                .child(value),
        )
}

impl LogEntryDetail {
    fn raw_display(&self, language: Language) -> String {
        match self {
            Self::Kernel(entry) => display_log_text(&entry.payload, language).into_owned(),
            Self::Ui(entry) => match entry.detail.as_deref() {
                Some(detail) if !detail.is_empty() => format!(
                    "{}\n{}",
                    display_log_text(&entry.event, language),
                    display_log_text(detail, language),
                ),
                _ => display_log_text(&entry.event, language).into_owned(),
            },
        }
    }

    fn source_reference(&self, language: Language) -> String {
        match self {
            Self::Kernel(entry) => match language {
                Language::SimplifiedChinese => format!("内核 · K#{:04}", entry.sequence),
                Language::English => format!("Kernel · K#{:04}", entry.sequence),
            },
            Self::Ui(entry) => {
                let prefix = match language {
                    Language::SimplifiedChinese => "应用",
                    Language::English => "App",
                };
                entry.operation_id.map_or_else(
                    || format!("{prefix} · #{:04}", entry.sequence),
                    |operation| format!("{prefix} · #{:04} · OP-{operation:04}", entry.sequence),
                )
            }
        }
    }
}
