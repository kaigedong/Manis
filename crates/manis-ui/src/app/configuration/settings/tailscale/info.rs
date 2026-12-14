use gpui::{
    ClipboardItem, Context, Div, FontWeight, InteractiveElement, ParentElement, SharedString,
    Stateful, Styled, div, prelude::*, px,
};
use gpui_component::IconName;

use super::super::settings_inset_divider;
use super::TailscaleTab;
use crate::{
    app::ManisApp,
    components::{ActionRole, row_action_button},
    localization::{Language, copy},
    mihomo::TailscaleConnectionPhase,
    theme::{ControlSize, MONO_FAMILY, Theme},
};

impl ManisApp {
    pub(super) fn tailscale_info_body(
        &self,
        language: Language,
        theme: Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let ip_text = self.tailscale.status.tailscale_ip.clone();
        let hostname = self.tailscale.config.effective_hostname();
        let exit_node_label: SharedString = self.tailscale.config.exit_node.clone().map_or_else(
            || {
                language
                    .localized(copy::configuration::TAILSCALE_EXIT_NODE_OFF)
                    .into()
            },
            Into::into,
        );
        let control_url = self.tailscale.config.control_url.clone();

        div()
            .id("configuration-tailscale-info")
            .w_full()
            .flex()
            .flex_col()
            .child(self.tailscale_info_ip_row(ip_text, language, theme, cx))
            .child(settings_inset_divider(theme, 16.0))
            .child(Self::tailscale_info_kv_row(
                language.localized(copy::configuration::TAILSCALE_HOSTNAME),
                hostname.into(),
                true,
                theme,
            ))
            .child(settings_inset_divider(theme, 16.0))
            .child(self.tailscale_info_routes_row(language, theme))
            .child(settings_inset_divider(theme, 16.0))
            .child(Self::tailscale_info_kv_row(
                language.localized(copy::configuration::TAILSCALE_EXIT_NODE),
                exit_node_label,
                self.tailscale.config.exit_node.is_some(),
                theme,
            ))
            .when_some(control_url, |col, url| {
                col.child(settings_inset_divider(theme, 16.0))
                    .child(Self::tailscale_info_kv_row(
                        language.localized(copy::configuration::TAILSCALE_CONTROL_URL),
                        url.into(),
                        true,
                        theme,
                    ))
            })
            .when_some(self.tailscale.status.detail.as_ref(), |col, detail| {
                col.child(settings_inset_divider(theme, 16.0))
                    .child(self.tailscale_alert_banner(detail, language, theme, cx))
            })
            .child(settings_inset_divider(theme, 16.0))
            .child(self.tailscale_quick_links_row(language, theme, compact, cx))
    }

    fn tailscale_info_ip_row(
        &self,
        ip_text: Option<String>,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let value_text: SharedString = if let Some(ip) = ip_text.as_deref() {
            ip.to_owned().into()
        } else if self.tailscale.config.enabled {
            language
                .localized(copy::configuration::TAILSCALE_IP_UNASSIGNED)
                .into()
        } else {
            language
                .localized(copy::configuration::TAILSCALE_IP_OFF)
                .into()
        };

        div()
            .w_full()
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(theme.text_tertiary)
                            .child(language.localized(copy::configuration::TAILSCALE_LOCAL_IP)),
                    )
                    .child(
                        div()
                            .when(ip_text.is_some(), |el| el.font_family(MONO_FAMILY))
                            .text_size(if ip_text.is_some() {
                                px(14.5)
                            } else {
                                px(13.0)
                            })
                            .line_height(px(20.0))
                            .font_weight(if ip_text.is_some() {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if ip_text.is_some() {
                                theme.text_primary
                            } else {
                                theme.text_tertiary
                            })
                            .child(value_text),
                    ),
            )
            .when_some(ip_text, |row, ip| {
                row.child(
                    row_action_button(
                        "tailscale-copy-ip",
                        language.localized(copy::configuration::PROXY_DNS_COPY),
                        ActionRole::Secondary,
                        ControlSize::Compact,
                    )
                    .icon(IconName::Copy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(ip.clone()));
                        this.language()
                            .localized(copy::configuration::TAILSCALE_IP_COPIED)
                            .clone_into(&mut this.status);
                        cx.notify();
                    })),
                )
            })
    }

    fn tailscale_info_kv_row(
        label: &'static str,
        value: SharedString,
        monospace: bool,
        theme: Theme,
    ) -> Div {
        div()
            .w_full()
            .px(px(16.0))
            .py(px(11.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .line_height(px(18.0))
                    .text_color(theme.text_secondary)
                    .child(label),
            )
            .child(
                div()
                    .when(monospace, |el| el.font_family(MONO_FAMILY))
                    .text_size(px(12.5))
                    .line_height(px(18.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_primary)
                    .child(value),
            )
    }

    fn tailscale_info_routes_row(&self, language: Language, theme: Theme) -> Div {
        div()
            .w_full()
            .px(px(16.0))
            .py(px(11.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .line_height(px(18.0))
                    .text_color(theme.text_secondary)
                    .child(language.localized(copy::configuration::TAILSCALE_ROUTING_LABEL)),
            )
            .child(
                div()
                    .font_family(MONO_FAMILY)
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .text_color(theme.text_tertiary)
                    .child(language.localized(copy::configuration::TAILSCALE_BUILTIN_ROUTES_SHORT)),
            )
            .when(!self.tailscale.config.subnet_cidrs.is_empty(), |col| {
                col.child(div().flex().flex_wrap().gap(px(6.0)).children(
                    self.tailscale.config.subnet_cidrs.iter().map(|cidr| {
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded_full()
                            .bg(theme.surface_low)
                            .border_1()
                            .border_color(theme.outline_subtle)
                            .font_family(MONO_FAMILY)
                            .text_size(px(11.5))
                            .line_height(px(16.0))
                            .text_color(theme.text_primary)
                            .child(cidr.clone())
                    }),
                ))
            })
    }

    fn tailscale_alert_banner(
        &self,
        detail: &str,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let tone = if self.tailscale.status.phase == TailscaleConnectionPhase::Error {
            theme.status_error
        } else {
            theme.status_warning
        };
        div()
            .w_full()
            .px(px(16.0))
            .py(px(11.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(12.0))
                    .line_height(px(17.0))
                    .text_color(tone)
                    .child(detail.to_owned()),
            )
            .child(
                row_action_button(
                    "tailscale-alert-open-settings",
                    language.localized(copy::configuration::TAILSCALE_GO_TO_SETTINGS),
                    ActionRole::Secondary,
                    ControlSize::Compact,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.tailscale.editor.active_tab = Some(TailscaleTab::Settings);
                    cx.notify();
                })),
            )
    }

    fn tailscale_quick_links_row(
        &self,
        language: Language,
        theme: Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .w_full()
            .px(px(16.0))
            .py(px(11.0))
            .flex()
            .when(compact, gpui::Styled::flex_col)
            .when(!compact, gpui::Styled::items_center)
            .gap(px(8.0))
            .child(
                row_action_button(
                    "tailscale-open-activity",
                    language.localized(copy::configuration::TAILSCALE_VIEW_CONNECTIONS),
                    ActionRole::Secondary,
                    ControlSize::Compact,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_tailscale_activity(cx);
                })),
            )
            .child(
                row_action_button(
                    "tailscale-open-logs",
                    language.localized(copy::configuration::TAILSCALE_VIEW_LOGS),
                    ActionRole::Secondary,
                    ControlSize::Compact,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_tailscale_logs(cx);
                })),
            )
            .when(self.tailscale.editor.probing, |row| {
                row.child(
                    div()
                        .ml_auto()
                        .text_size(px(11.5))
                        .line_height(px(16.0))
                        .text_color(theme.text_tertiary)
                        .child(
                            language.localized(copy::configuration::TAILSCALE_STATUS_CONNECTING),
                        ),
                )
            })
    }
}
