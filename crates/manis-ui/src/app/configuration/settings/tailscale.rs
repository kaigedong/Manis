use std::time::Duration;

use gpui::{
    ClipboardItem, Context, Div, Entity, FontWeight, InteractiveElement, ParentElement,
    SharedString, Stateful, Styled, Subscription, Window, div, prelude::*, px,
};
use gpui_component::{Disableable, Icon, IconName};
use manis_core::PrimaryWorkspace;
use manis_profile::{
    MAX_TAILSCALE_SUBNETS, SecretAuthKey, TAILSCALE_IPV4_CIDR, TAILSCALE_IPV6_CIDR,
    default_tailscale_hostname, normalize_ip_cidr, normalize_tailscale_control_url,
    normalize_tailscale_exit_node, normalize_tailscale_hostname,
};

use crate::app::{
    ControllerState, ManisApp, SourceMutation, SubscriptionStoreError,
    activity::ActivityWorkspaceTab, mutate_saved_sources,
};
use crate::{
    components::{ActionRole, action_button, row_action_button, toggle_switch},
    localization::{Language, Message, copy},
    mihomo::{self, StoredTailscaleConfig, TailscaleConnectionPhase},
    subscription_input::{
        SubscriptionInputChanged, SubscriptionInputSubmitted, SubscriptionTextInput, TextInputSpec,
    },
    theme::{ControlSize, MONO_FAMILY, Radius, Space, Theme},
};

use super::{
    settings_group_card, settings_icon_badge, settings_inset_divider, settings_section_header,
};

const MAX_AUTH_KEY_INPUT_BYTES: usize = 1_024;
const MAX_HOSTNAME_INPUT_BYTES: usize = 63;
const MAX_CIDR_INPUT_BYTES: usize = 64;
const MAX_EXIT_NODE_INPUT_BYTES: usize = 128;
const MAX_CONTROL_URL_INPUT_BYTES: usize = 512;
const TAILSCALE_ADMIN_KEYS_URL: &str = "https://login.tailscale.com/admin/settings/keys";
const TAILSCALE_PROBE_MAX_ATTEMPTS: u8 = 24;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum TailscaleTab {
    #[default]
    Info,
    Settings,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::app) enum TailscaleValidationError {
    AuthKeyRequiredForFirstEnable,
    InvalidAuthKey,
    InvalidHostname,
    InvalidCidr,
    DuplicateCidr,
    TooManySubnets,
    InvalidExitNode,
    InvalidControlUrl,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum TailscaleEditorPhase {
    #[default]
    Idle,
    ConfirmingReset,
    Busy,
}

pub(super) struct TailscaleEditorInputs {
    pub(super) auth_key: Entity<SubscriptionTextInput>,
    pub(super) hostname: Entity<SubscriptionTextInput>,
    pub(super) subnet: Entity<SubscriptionTextInput>,
    pub(super) exit_node: Entity<SubscriptionTextInput>,
    pub(super) control_url: Entity<SubscriptionTextInput>,
    pub(super) _subscriptions: Vec<Subscription>,
}

#[derive(Default)]
pub(in crate::app) struct TailscaleEditorState {
    pub(super) active_tab: Option<TailscaleTab>,
    pub(super) phase: TailscaleEditorPhase,
    pub(super) draft_subnets: Vec<String>,
    pub(super) advanced_expanded: bool,
    pub(super) probing: bool,
    pub(super) inputs: Option<TailscaleEditorInputs>,
    pub(super) error: Option<TailscaleValidationError>,
}

impl TailscaleEditorState {
    pub(in crate::app) fn sync_from_stored(&mut self, stored: &StoredTailscaleConfig) {
        self.draft_subnets.clone_from(&stored.subnet_cidrs);
        self.error = None;
        self.phase = TailscaleEditorPhase::Idle;
    }

    pub(super) fn resolved_tab(&self, stored: &StoredTailscaleConfig) -> TailscaleTab {
        self.active_tab.unwrap_or_else(|| {
            if stored.enabled || stored.auth_key.is_some() {
                TailscaleTab::Info
            } else {
                TailscaleTab::Settings
            }
        })
    }

    pub(super) const fn is_busy(&self) -> bool {
        matches!(self.phase, TailscaleEditorPhase::Busy)
    }

    pub(super) const fn is_confirming_reset(&self) -> bool {
        matches!(self.phase, TailscaleEditorPhase::ConfirmingReset)
    }

    pub(in crate::app) const fn is_probing(&self) -> bool {
        self.probing
    }
}

const fn tailscale_probe_retry_delay(attempt_index: u8) -> Duration {
    match attempt_index {
        0 => Duration::from_secs(1),
        1 => Duration::from_secs(2),
        2 => Duration::from_secs(3),
        _ => Duration::from_secs(5),
    }
}

impl ManisApp {
    pub(in crate::app) fn tailscale_panel(
        &mut self,
        theme: Theme,
        compact: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let language = self.language();
        self.ensure_tailscale_editor_inputs(theme, window, cx);
        let busy = self.tailscale_editor.is_busy() || self.configuration_transfer.active;
        let controls_enabled = self.subscription_store_dir.is_some() && !busy;
        let active_tab = self.tailscale_editor.resolved_tab(&self.tailscale_config);

        div()
            .id("configuration-tailscale-section")
            .w_full()
            .child(settings_section_header(
                language.localized(copy::configuration::TAILSCALE_TITLE),
                None,
                None,
                theme,
            ))
            .child(
                settings_group_card("configuration-tailscale", theme)
                    .child(self.tailscale_top_bar(language, theme, controls_enabled, cx))
                    .child(settings_inset_divider(theme, 16.0))
                    .child(Self::tailscale_tab_bar(active_tab, language, theme, cx))
                    .child(settings_inset_divider(theme, 16.0))
                    .child(match active_tab {
                        TailscaleTab::Info => {
                            self.tailscale_info_body(language, theme, compact, cx)
                        }
                        TailscaleTab::Settings => self.tailscale_settings_body(
                            language,
                            theme,
                            busy,
                            controls_enabled,
                            cx,
                        ),
                    }),
            )
    }

    fn ensure_tailscale_editor_inputs(
        &mut self,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = self.language();
        if self.tailscale_editor.inputs.is_none() {
            let stored = self.tailscale_config.clone();
            self.tailscale_editor.sync_from_stored(&stored);
            self.tailscale_editor.inputs =
                Some(self.create_tailscale_editor_inputs(&stored, language, theme, window, cx));
        }
        self.sync_tailscale_input_presentation(language, theme, cx);
    }

    fn new_tailscale_text_field(
        spec: TextInputSpec,
        initial: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SubscriptionTextInput> {
        cx.new(|cx| {
            let mut input = SubscriptionTextInput::new_field(spec, window, cx);
            if let Some(value) = initial {
                input.set_value_without_event(value, cx);
            }
            input
        })
    }

    fn create_tailscale_editor_inputs(
        &mut self,
        stored: &StoredTailscaleConfig,
        language: Language,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TailscaleEditorInputs {
        let dark = self.dark;
        let auth_key = Self::new_tailscale_text_field(
            TextInputSpec::new(
                "tailscale-auth-key-input",
                language.localized(copy::configuration::TAILSCALE_AUTH_KEY_PLACEHOLDER),
                MAX_AUTH_KEY_INPUT_BYTES,
                theme,
                dark,
            )
            .masked(true),
            None,
            window,
            cx,
        );
        let hostname = Self::new_tailscale_text_field(
            TextInputSpec::new(
                "tailscale-hostname-input",
                language.localized(copy::configuration::TAILSCALE_HOSTNAME_PLACEHOLDER),
                MAX_HOSTNAME_INPUT_BYTES,
                theme,
                dark,
            ),
            stored.hostname.as_deref(),
            window,
            cx,
        );
        let subnet = Self::new_tailscale_text_field(
            TextInputSpec::new(
                "tailscale-subnet-input",
                language.localized(copy::configuration::TAILSCALE_SUBNET_PLACEHOLDER),
                MAX_CIDR_INPUT_BYTES,
                theme,
                dark,
            ),
            None,
            window,
            cx,
        );
        let exit_node = Self::new_tailscale_text_field(
            TextInputSpec::new(
                "tailscale-exit-node-input",
                language.localized(copy::configuration::TAILSCALE_EXIT_NODE_PLACEHOLDER),
                MAX_EXIT_NODE_INPUT_BYTES,
                theme,
                dark,
            ),
            stored.exit_node.as_deref(),
            window,
            cx,
        );
        let control_url = Self::new_tailscale_text_field(
            TextInputSpec::new(
                "tailscale-control-url-input",
                language.localized(copy::configuration::TAILSCALE_CONTROL_URL_PLACEHOLDER),
                MAX_CONTROL_URL_INPUT_BYTES,
                theme,
                dark,
            ),
            stored.control_url.as_deref(),
            window,
            cx,
        );

        let mut subscriptions = Vec::new();
        for entity in [&auth_key, &hostname, &subnet, &exit_node, &control_url] {
            subscriptions.push(cx.subscribe(
                entity,
                |this, _, _: &SubscriptionInputChanged, cx| {
                    this.tailscale_editor.error = None;
                    cx.notify();
                },
            ));
        }
        subscriptions.push(
            cx.subscribe(&subnet, |this, _, _: &SubscriptionInputSubmitted, cx| {
                this.add_tailscale_subnet_from_input(cx);
            }),
        );
        TailscaleEditorInputs {
            auth_key,
            hostname,
            subnet,
            exit_node,
            control_url,
            _subscriptions: subscriptions,
        }
    }

    fn sync_tailscale_input_presentation(
        &self,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) {
        let Some(inputs) = self.tailscale_editor.inputs.as_ref() else {
            return;
        };
        let dark = self.dark;
        let enabled = self.subscription_store_dir.is_some()
            && !self.tailscale_editor.is_busy()
            && !self.configuration_transfer.active;
        for (input, placeholder) in [
            (
                &inputs.auth_key,
                language.localized(copy::configuration::TAILSCALE_AUTH_KEY_PLACEHOLDER),
            ),
            (
                &inputs.hostname,
                language.localized(copy::configuration::TAILSCALE_HOSTNAME_PLACEHOLDER),
            ),
            (
                &inputs.subnet,
                language.localized(copy::configuration::TAILSCALE_SUBNET_PLACEHOLDER),
            ),
            (
                &inputs.exit_node,
                language.localized(copy::configuration::TAILSCALE_EXIT_NODE_PLACEHOLDER),
            ),
            (
                &inputs.control_url,
                language.localized(copy::configuration::TAILSCALE_CONTROL_URL_PLACEHOLDER),
            ),
        ] {
            input.update(cx, |input, cx| {
                input.set_theme(theme, dark, cx);
                input.set_placeholder(placeholder, cx);
                input.set_enabled(enabled, cx);
            });
        }
    }

    fn tailscale_status_appearance(
        &self,
        language: Language,
        theme: Theme,
    ) -> (gpui::Rgba, &'static str) {
        if self.tailscale_config.enabled {
            match self.tailscale_status.phase {
                TailscaleConnectionPhase::Disabled | TailscaleConnectionPhase::Connecting => (
                    theme.action_primary,
                    language.localized(copy::configuration::TAILSCALE_STATUS_CONNECTING),
                ),
                TailscaleConnectionPhase::Connected => (
                    theme.status_success,
                    language.localized(copy::configuration::TAILSCALE_STATUS_CONNECTED),
                ),
                TailscaleConnectionPhase::NeedsAuth => (
                    theme.status_warning,
                    language.localized(copy::configuration::TAILSCALE_STATUS_NEEDS_AUTH),
                ),
                TailscaleConnectionPhase::Error => (
                    theme.status_error,
                    language.localized(copy::configuration::TAILSCALE_STATUS_ERROR),
                ),
            }
        } else {
            (
                theme.text_tertiary,
                language.localized(copy::configuration::TAILSCALE_STATUS_DISABLED),
            )
        }
    }

    fn tailscale_top_bar(
        &self,
        language: Language,
        theme: Theme,
        controls_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let (dot_color, status_label) = self.tailscale_status_appearance(language, theme);
        let enabled = self.tailscale_config.enabled;
        div()
            .w_full()
            .px(px(16.0))
            .py(px(14.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(14.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(settings_icon_badge(
                        gpui_component_assets::IconName::Network,
                        theme,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .line_height(px(20.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text_primary)
                                            .child(
                                                language.localized(
                                                    copy::configuration::TAILSCALE_TITLE,
                                                ),
                                            ),
                                    )
                                    .child(Self::tailscale_status_pill(
                                        dot_color,
                                        status_label,
                                        theme,
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .line_height(px(17.0))
                                    .text_color(theme.text_tertiary)
                                    .child(
                                        language.localized(copy::configuration::TAILSCALE_SUBTITLE),
                                    ),
                            ),
                    ),
            )
            .child(div().flex_shrink_0().child(toggle_switch(
                "tailscale-enable-switch",
                enabled,
                !controls_enabled,
                language.localized(copy::configuration::TAILSCALE_ENABLED),
                cx.listener(|this, checked: &bool, _, cx| {
                    this.toggle_tailscale_enabled(*checked, cx);
                }),
            )))
    }

    fn tailscale_status_pill(dot_color: gpui::Rgba, label: &'static str, theme: Theme) -> Div {
        div()
            .px(px(8.0))
            .py(px(2.0))
            .rounded_full()
            .bg(gpui::Hsla::from(dot_color).opacity(if theme.is_dark() { 0.18 } else { 0.12 }))
            .flex()
            .items_center()
            .gap(px(5.0))
            .child(div().size(px(6.0)).rounded_full().bg(dot_color))
            .child(
                div()
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(dot_color)
                    .child(label),
            )
    }

    fn tailscale_tab_bar(
        active_tab: TailscaleTab,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        div().w_full().px(px(16.0)).py(px(10.0)).child(
            div()
                .w_full()
                .p(px(3.0))
                .rounded(Radius::Control.px())
                .bg(theme.surface_low)
                .border_1()
                .border_color(gpui::Hsla::from(theme.outline_subtle).opacity(0.65))
                .flex()
                .items_center()
                .gap(px(3.0))
                .child(Self::tailscale_tab_button(
                    "tailscale-tab-info",
                    TailscaleTab::Info,
                    active_tab == TailscaleTab::Info,
                    language.localized(copy::configuration::TAILSCALE_TAB_INFO),
                    theme,
                    cx,
                ))
                .child(Self::tailscale_tab_button(
                    "tailscale-tab-settings",
                    TailscaleTab::Settings,
                    active_tab == TailscaleTab::Settings,
                    language.localized(copy::configuration::TAILSCALE_TAB_SETTINGS),
                    theme,
                    cx,
                )),
        )
    }

    fn tailscale_tab_button(
        id: &'static str,
        tab: TailscaleTab,
        selected: bool,
        label: &'static str,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active_bg = if theme.is_dark() {
            theme.surface_high
        } else {
            theme.surface_elevated
        };
        div()
            .id(id)
            .flex_1()
            .h(px(30.0))
            .rounded(px(7.0))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .bg(if selected {
                active_bg
            } else {
                gpui::rgba(0x0000_0000)
            })
            .when(selected && !theme.is_dark(), gpui::Styled::shadow_xs)
            .text_size(px(12.5))
            .line_height(px(18.0))
            .font_weight(if selected {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(if selected {
                theme.text_primary
            } else {
                theme.text_secondary
            })
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.tailscale_editor.active_tab = Some(tab);
                this.tailscale_editor.error = None;
                if tab == TailscaleTab::Info {
                    this.maybe_probe_tailscale_status(cx);
                }
                cx.notify();
            }))
    }

    fn tailscale_info_body(
        &self,
        language: Language,
        theme: Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let ip_text = self.tailscale_status.tailscale_ip.clone();
        let hostname = self.tailscale_config.effective_hostname();
        let exit_node_label: SharedString = self.tailscale_config.exit_node.clone().map_or_else(
            || {
                language
                    .localized(copy::configuration::TAILSCALE_EXIT_NODE_OFF)
                    .into()
            },
            Into::into,
        );
        let control_url = self.tailscale_config.control_url.clone();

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
                self.tailscale_config.exit_node.is_some(),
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
            .when_some(self.tailscale_status.detail.as_ref(), |col, detail| {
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
        } else if self.tailscale_config.enabled {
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
            .when(!self.tailscale_config.subnet_cidrs.is_empty(), |col| {
                col.child(div().flex().flex_wrap().gap(px(6.0)).children(
                    self.tailscale_config.subnet_cidrs.iter().map(|cidr| {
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
        let tone = if self.tailscale_status.phase == TailscaleConnectionPhase::Error {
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
                    this.tailscale_editor.active_tab = Some(TailscaleTab::Settings);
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
            .when(self.tailscale_editor.probing, |row| {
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

    fn tailscale_settings_body(
        &self,
        language: Language,
        theme: Theme,
        busy: bool,
        controls_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id("configuration-tailscale-settings")
            .w_full()
            .flex()
            .flex_col()
            .child(self.tailscale_hostname_section(language, theme))
            .child(settings_inset_divider(theme, 16.0))
            .child(self.tailscale_auth_key_section(language, theme))
            .child(settings_inset_divider(theme, 16.0))
            .child(self.tailscale_subnets_section(language, theme, controls_enabled, cx))
            .child(settings_inset_divider(theme, 16.0))
            .child(self.tailscale_advanced_section(language, theme, controls_enabled, cx))
            .child(settings_inset_divider(theme, 16.0))
            .child(self.tailscale_settings_footer(language, theme, busy, controls_enabled, cx))
    }

    fn tailscale_auth_key_section(&self, language: Language, theme: Theme) -> Div {
        let has_saved_key = self.tailscale_config.auth_key.is_some();
        div()
            .w_full()
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .line_height(px(18.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_primary)
                            .child(language.localized(copy::configuration::TAILSCALE_AUTH_KEY)),
                    )
                    .child(
                        row_action_button(
                            "tailscale-get-key",
                            language.localized(copy::configuration::TAILSCALE_GET_KEY),
                            ActionRole::Secondary,
                            ControlSize::Compact,
                        )
                        .icon(IconName::ExternalLink)
                        .on_click(|_, _, cx| cx.open_url(TAILSCALE_ADMIN_KEYS_URL)),
                    ),
            )
            .when_some(self.tailscale_editor.inputs.as_ref(), |col, inputs| {
                col.child(inputs.auth_key.clone())
            })
            .when(has_saved_key, |col| {
                col.child(
                    div()
                        .text_size(px(11.5))
                        .line_height(px(16.0))
                        .text_color(theme.text_tertiary)
                        .child(
                            language.localized(copy::configuration::TAILSCALE_AUTH_KEY_SAVED_HINT),
                        ),
                )
            })
    }

    fn tailscale_hostname_section(&self, language: Language, theme: Theme) -> Div {
        let placeholder_hint = format!(
            "{} ({})",
            language.localized(copy::configuration::TAILSCALE_HOSTNAME),
            default_tailscale_hostname()
        );
        div()
            .w_full()
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .line_height(px(18.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_primary)
                    .child(placeholder_hint),
            )
            .when_some(self.tailscale_editor.inputs.as_ref(), |col, inputs| {
                col.child(inputs.hostname.clone())
            })
    }

    fn tailscale_subnet_chips(
        &self,
        language: Language,
        theme: Theme,
        controls_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut chips = div().flex().flex_wrap().gap(px(6.0));
        for (index, cidr) in self.tailscale_editor.draft_subnets.iter().enumerate() {
            let cidr_label = cidr.clone();
            chips = chips.child(
                div()
                    .id(("tailscale-subnet-chip", index))
                    .px(px(9.0))
                    .py(px(4.0))
                    .rounded_full()
                    .bg(theme.surface_low)
                    .border_1()
                    .border_color(theme.outline_subtle)
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .font_family(MONO_FAMILY)
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(theme.text_primary)
                            .child(cidr_label),
                    )
                    .child(
                        row_action_button(
                            format!("tailscale-subnet-remove-{index}"),
                            "",
                            ActionRole::SubtleDanger,
                            ControlSize::Icon,
                        )
                        .disabled(!controls_enabled)
                        .icon(IconName::Delete)
                        .tooltip(language.localized(copy::configuration::REMOVE))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if index < this.tailscale_editor.draft_subnets.len() {
                                this.tailscale_editor.draft_subnets.remove(index);
                                this.tailscale_editor.error = None;
                                cx.notify();
                            }
                        })),
                    ),
            );
        }
        chips
    }

    fn tailscale_subnets_section(
        &self,
        language: Language,
        theme: Theme,
        controls_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .w_full()
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .line_height(px(18.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_primary)
                    .child(language.localized(copy::configuration::TAILSCALE_SUBNETS)),
            )
            .child(
                div()
                    .font_family(MONO_FAMILY)
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .text_color(theme.text_tertiary)
                    .child(language.localized(copy::configuration::TAILSCALE_BUILTIN_ROUTES)),
            )
            .when(!self.tailscale_editor.draft_subnets.is_empty(), |col| {
                col.child(self.tailscale_subnet_chips(language, theme, controls_enabled, cx))
            })
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when_some(self.tailscale_editor.inputs.as_ref(), |row, inputs| {
                        row.child(div().flex_1().min_w(px(0.0)).child(inputs.subnet.clone()))
                    })
                    .child(
                        action_button(
                            "tailscale-subnet-add",
                            language.localized(copy::configuration::TAILSCALE_SUBNET_ADD),
                            ActionRole::Secondary,
                            ControlSize::Compact,
                        )
                        .disabled(!controls_enabled)
                        .icon(IconName::Plus)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.add_tailscale_subnet_from_input(cx);
                        })),
                    ),
            )
    }

    fn tailscale_advanced_section(
        &self,
        language: Language,
        theme: Theme,
        controls_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let expanded =
            self.tailscale_editor.advanced_expanded || self.tailscale_editor.is_confirming_reset();
        let confirming = self.tailscale_editor.is_confirming_reset();
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("tailscale-advanced-toggle")
                    .w_full()
                    .px(px(16.0))
                    .py(px(11.0))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .line_height(px(18.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_secondary)
                            .child(language.localized(copy::configuration::TAILSCALE_ADVANCED)),
                    )
                    .child(
                        Icon::new(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(px(14.0))
                        .text_color(theme.text_tertiary),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.tailscale_editor.advanced_expanded =
                            !this.tailscale_editor.advanced_expanded;
                        cx.notify();
                    })),
            )
            .when(expanded, |col| {
                col.child(self.tailscale_exit_node_section(language, theme))
                    .child(self.tailscale_control_url_section(language, theme))
                    .child(Self::tailscale_reset_section(
                        language,
                        theme,
                        confirming,
                        controls_enabled,
                        cx,
                    ))
            })
    }

    fn tailscale_exit_node_section(&self, language: Language, theme: Theme) -> Div {
        div()
            .w_full()
            .px(px(16.0))
            .pb(px(12.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .line_height(px(18.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_primary)
                    .child(language.localized(copy::configuration::TAILSCALE_EXIT_NODE)),
            )
            .when_some(self.tailscale_editor.inputs.as_ref(), |col, inputs| {
                col.child(inputs.exit_node.clone())
            })
    }

    fn tailscale_control_url_section(&self, language: Language, theme: Theme) -> Div {
        div()
            .w_full()
            .px(px(16.0))
            .pb(px(12.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .line_height(px(18.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_primary)
                    .child(language.localized(copy::configuration::TAILSCALE_CONTROL_URL)),
            )
            .when_some(self.tailscale_editor.inputs.as_ref(), |col, inputs| {
                col.child(inputs.control_url.clone())
            })
    }

    fn tailscale_reset_section(
        language: Language,
        theme: Theme,
        confirming: bool,
        controls_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .w_full()
            .px(px(16.0))
            .pb(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(12.0))
                            .line_height(px(17.0))
                            .text_color(if confirming {
                                theme.status_warning
                            } else {
                                theme.text_tertiary
                            })
                            .child(
                                language.localized(copy::configuration::TAILSCALE_RESET_WARNING),
                            ),
                    )
                    .child(Self::tailscale_reset_controls(
                        language,
                        confirming,
                        controls_enabled,
                        cx,
                    )),
            )
    }

    fn tailscale_reset_controls(
        language: Language,
        confirming: bool,
        controls_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut actions = div().flex().items_center().gap(px(8.0)).flex_shrink_0();
        if confirming {
            actions = actions
                .child(
                    action_button(
                        "tailscale-reset-confirm",
                        language.localized(copy::configuration::TAILSCALE_RESET_CONFIRM),
                        ActionRole::Danger,
                        ControlSize::Compact,
                    )
                    .disabled(!controls_enabled)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reset_tailscale_device_identity(cx);
                    })),
                )
                .child(
                    action_button(
                        "tailscale-reset-cancel",
                        language.message(Message::Cancel),
                        ActionRole::Secondary,
                        ControlSize::Compact,
                    )
                    .disabled(!controls_enabled)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.tailscale_editor.phase = TailscaleEditorPhase::Idle;
                        cx.notify();
                    })),
                );
        } else {
            actions = actions.child(
                action_button(
                    "tailscale-reset-device",
                    language.localized(copy::configuration::TAILSCALE_RESET_DEVICE),
                    ActionRole::SubtleDanger,
                    ControlSize::Compact,
                )
                .disabled(!controls_enabled)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.tailscale_editor.phase = TailscaleEditorPhase::ConfirmingReset;
                    cx.notify();
                })),
            );
        }
        actions
    }

    fn tailscale_error_text(&self, language: Language) -> Option<&'static str> {
        self.tailscale_editor.error.map(|error| match error {
            TailscaleValidationError::AuthKeyRequiredForFirstEnable => {
                language.localized(copy::configuration::TAILSCALE_FIRST_SETUP_HINT)
            }
            TailscaleValidationError::InvalidAuthKey => {
                language.localized(copy::configuration::TAILSCALE_INVALID_AUTH_KEY)
            }
            TailscaleValidationError::InvalidHostname => {
                language.localized(copy::configuration::TAILSCALE_INVALID_HOSTNAME)
            }
            TailscaleValidationError::InvalidCidr => {
                language.localized(copy::configuration::TAILSCALE_INVALID_CIDR)
            }
            TailscaleValidationError::DuplicateCidr => {
                language.localized(copy::configuration::TAILSCALE_DUPLICATE_CIDR)
            }
            TailscaleValidationError::TooManySubnets => {
                language.localized(copy::configuration::TAILSCALE_TOO_MANY_SUBNETS)
            }
            TailscaleValidationError::InvalidExitNode => {
                language.localized(copy::configuration::TAILSCALE_INVALID_EXIT_NODE)
            }
            TailscaleValidationError::InvalidControlUrl => {
                language.localized(copy::configuration::TAILSCALE_INVALID_CONTROL_URL)
            }
        })
    }

    fn tailscale_settings_dirty(&self, cx: &gpui::App) -> bool {
        let Some(inputs) = self.tailscale_editor.inputs.as_ref() else {
            return false;
        };
        let auth_key_typed = !inputs.auth_key.read(cx).value().trim().is_empty();
        let subnet_typed = !inputs.subnet.read(cx).value().trim().is_empty();
        let hostname = inputs.hostname.read(cx).value().trim().to_ascii_lowercase();
        let saved_hostname = self
            .tailscale_config
            .hostname
            .as_deref()
            .unwrap_or_default();
        let exit_node = inputs.exit_node.read(cx).value().trim().to_owned();
        let saved_exit_node = self
            .tailscale_config
            .exit_node
            .as_deref()
            .unwrap_or_default();
        let control_url = inputs
            .control_url
            .read(cx)
            .value()
            .trim()
            .trim_end_matches('/')
            .to_owned();
        let saved_control_url = self
            .tailscale_config
            .control_url
            .as_deref()
            .unwrap_or_default();

        auth_key_typed
            || subnet_typed
            || hostname != saved_hostname
            || exit_node != saved_exit_node
            || control_url != saved_control_url
            || self.tailscale_editor.draft_subnets != self.tailscale_config.subnet_cidrs
    }

    fn tailscale_settings_footer(
        &self,
        language: Language,
        theme: Theme,
        busy: bool,
        controls_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let error_text = self.tailscale_error_text(language);
        let dirty = self.tailscale_settings_dirty(cx);
        let save_label = if self.tailscale_config.enabled {
            language.localized(copy::configuration::TAILSCALE_SAVE_APPLY)
        } else {
            language.localized(copy::configuration::TAILSCALE_SAVE_CONNECT)
        };

        div()
            .w_full()
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .when_some(error_text, |col, text| {
                let is_hint = matches!(
                    self.tailscale_editor.error,
                    Some(TailscaleValidationError::AuthKeyRequiredForFirstEnable)
                );
                col.child(
                    div()
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(if is_hint {
                            theme.action_primary
                        } else {
                            theme.status_error
                        })
                        .child(text),
                )
            })
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(Space::Sm.px())
                    .child(
                        action_button(
                            "tailscale-save-apply",
                            save_label,
                            ActionRole::Primary,
                            ControlSize::Compact,
                        )
                        .disabled(!controls_enabled || (!dirty && self.tailscale_config.enabled))
                        .loading(busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.save_tailscale_settings(cx);
                        })),
                    ),
            )
    }

    fn toggle_tailscale_enabled(&mut self, next_enabled: bool, cx: &mut Context<Self>) {
        if self.tailscale_editor.is_busy() || self.configuration_transfer.active {
            return;
        }
        if next_enabled {
            let typed_auth_key = self
                .tailscale_editor
                .inputs
                .as_ref()
                .is_some_and(|inputs| !inputs.auth_key.read(cx).value().trim().is_empty());
            if self.tailscale_config.auth_key.is_none()
                && self.tailscale_config.is_empty_default()
                && !typed_auth_key
            {
                self.tailscale_editor.active_tab = Some(TailscaleTab::Settings);
                self.tailscale_editor.error =
                    Some(TailscaleValidationError::AuthKeyRequiredForFirstEnable);
                cx.notify();
                return;
            }
            if typed_auth_key {
                self.save_tailscale_settings(cx);
                return;
            }
        }
        let mut next = self.tailscale_config.clone();
        next.enabled = next_enabled;
        self.commit_tailscale_config(next, Some(next_enabled), cx);
    }

    fn open_tailscale_activity(&mut self, cx: &mut Context<Self>) {
        self.activity_tab = ActivityWorkspaceTab::Live;
        if let Some(input) = self.inputs.activity_search.clone() {
            input.update(cx, |input, cx| {
                input.set_value_without_event("Tailscale", cx);
            });
        }
        self.open_primary_workspace(PrimaryWorkspace::Activity, cx);
    }

    fn open_tailscale_logs(&mut self, cx: &mut Context<Self>) {
        if let Some(input) = self.inputs.logs_search.clone() {
            input.update(cx, |input, cx| {
                input.set_value_without_event("[Tailscale]", cx);
            });
        }
        self.open_primary_workspace(PrimaryWorkspace::Logs, cx);
    }

    fn add_tailscale_subnet_from_input(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self
            .tailscale_editor
            .inputs
            .as_ref()
            .map(|inputs| inputs.subnet.clone())
        else {
            return;
        };
        let raw = input.read(cx).value().trim().to_owned();
        if raw.is_empty() {
            return;
        }
        let Ok(normalized) = normalize_ip_cidr(&raw) else {
            self.tailscale_editor.error = Some(TailscaleValidationError::InvalidCidr);
            cx.notify();
            return;
        };
        if normalized == TAILSCALE_IPV4_CIDR
            || normalized == TAILSCALE_IPV6_CIDR
            || self.tailscale_editor.draft_subnets.contains(&normalized)
        {
            self.tailscale_editor.error = Some(TailscaleValidationError::DuplicateCidr);
            cx.notify();
            return;
        }
        if self.tailscale_editor.draft_subnets.len() >= MAX_TAILSCALE_SUBNETS {
            self.tailscale_editor.error = Some(TailscaleValidationError::TooManySubnets);
            cx.notify();
            return;
        }
        self.tailscale_editor.draft_subnets.push(normalized);
        self.tailscale_editor.error = None;
        input.update(cx, SubscriptionTextInput::clear_without_event);
        cx.notify();
    }

    fn collect_tailscale_draft(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Result<StoredTailscaleConfig, TailscaleValidationError> {
        if let Some(subnet_input) = self
            .tailscale_editor
            .inputs
            .as_ref()
            .map(|inputs| inputs.subnet.clone())
            && !subnet_input.read(cx).value().trim().is_empty()
        {
            self.add_tailscale_subnet_from_input(cx);
            if let Some(error) = self.tailscale_editor.error {
                return Err(error);
            }
        }

        let (auth_key_raw, hostname_raw, exit_node_raw, control_url_raw) = self
            .tailscale_editor
            .inputs
            .as_ref()
            .map(|inputs| {
                (
                    inputs.auth_key.read(cx).value().trim().to_owned(),
                    inputs.hostname.read(cx).value().trim().to_owned(),
                    inputs.exit_node.read(cx).value().trim().to_owned(),
                    inputs.control_url.read(cx).value().trim().to_owned(),
                )
            })
            .unwrap_or_default();

        let auth_key = if auth_key_raw.is_empty() {
            self.tailscale_config.auth_key.clone()
        } else {
            let Ok(key) = SecretAuthKey::parse(&auth_key_raw) else {
                return Err(TailscaleValidationError::InvalidAuthKey);
            };
            Some(key)
        };

        let hostname = if hostname_raw.is_empty() {
            None
        } else {
            let Ok(value) = normalize_tailscale_hostname(Some(&hostname_raw)) else {
                return Err(TailscaleValidationError::InvalidHostname);
            };
            Some(value)
        };

        let Ok(exit_node) = normalize_tailscale_exit_node(Some(&exit_node_raw)) else {
            return Err(TailscaleValidationError::InvalidExitNode);
        };
        let Ok(control_url) = normalize_tailscale_control_url(Some(&control_url_raw)) else {
            return Err(TailscaleValidationError::InvalidControlUrl);
        };

        Ok(StoredTailscaleConfig {
            enabled: true,
            auth_key,
            hostname,
            control_url,
            subnet_cidrs: self.tailscale_editor.draft_subnets.clone(),
            exit_node,
        })
    }

    fn save_tailscale_settings(&mut self, cx: &mut Context<Self>) {
        if self.tailscale_editor.is_busy() || self.configuration_transfer.active {
            return;
        }
        let next = match self.collect_tailscale_draft(cx) {
            Ok(config) => config,
            Err(error) => {
                self.tailscale_editor.error = Some(error);
                cx.notify();
                return;
            }
        };
        self.commit_tailscale_config(next, None, cx);
    }

    fn commit_tailscale_config(
        &mut self,
        next: StoredTailscaleConfig,
        toggled_to: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let language = self.language();
        let Some(store_dir) = self.subscription_store_dir.clone() else {
            language
                .localized(copy::configuration::TAILSCALE_STORE_UNAVAILABLE)
                .clone_into(&mut self.status);
            cx.notify();
            return;
        };

        self.tailscale_editor.phase = TailscaleEditorPhase::Busy;
        self.tailscale_editor.error = None;
        language
            .localized(copy::configuration::TAILSCALE_APPLYING)
            .clone_into(&mut self.status);

        let runtime = self.runtime.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let result = executor
                .spawn(async move {
                    mutate_saved_sources(&runtime, &store_dir, |store_dir| {
                        mihomo::save_tailscale_config_in(store_dir, &next)?;
                        mihomo::load_tailscale_config_in(store_dir)
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                this.finish_tailscale_save(result, toggled_to, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn finish_tailscale_save(
        &mut self,
        result: Result<SourceMutation<StoredTailscaleConfig>, SubscriptionStoreError>,
        toggled_to: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let language = self.language();
        self.tailscale_editor.phase = TailscaleEditorPhase::Idle;
        match result {
            Ok(SourceMutation::Committed {
                value: saved,
                apply,
            }) => {
                let enabled = saved.enabled;
                self.tailscale_config = saved.clone();
                self.tailscale_editor.sync_from_stored(&saved);
                if let Some(inputs) = self.tailscale_editor.inputs.as_ref() {
                    inputs
                        .auth_key
                        .update(cx, SubscriptionTextInput::clear_without_event);
                }
                self.tailscale_status.reset_for_config(enabled);
                apply.reconcile_proxy_mode(&mut self.proxy_mode);
                let headline = match toggled_to {
                    Some(true) => {
                        language.localized(copy::configuration::TAILSCALE_CONNECTED_TOAST)
                    }
                    Some(false) => {
                        language.localized(copy::configuration::TAILSCALE_DISABLED_TOAST)
                    }
                    None => language.localized(copy::configuration::TAILSCALE_SAVED),
                };
                self.status = format!("{headline}{}", apply.status_suffix(language));
                if enabled {
                    self.tailscale_editor.active_tab = Some(TailscaleTab::Info);
                    self.schedule_tailscale_status_probe(cx);
                }
            }
            Ok(SourceMutation::RollbackAttempted {
                apply,
                rollback_error,
            }) => {
                self.status = format!(
                    "{}{}",
                    language.localized(copy::configuration::TAILSCALE_SAVE_FAILED),
                    apply.status_suffix_after_rollback_attempt(language, rollback_error.as_ref())
                );
            }
            Err(_) => {
                language
                    .localized(copy::configuration::TAILSCALE_SAVE_FAILED)
                    .clone_into(&mut self.status);
            }
        }
        cx.notify();
    }

    fn reset_tailscale_device_identity(&mut self, cx: &mut Context<Self>) {
        if self.tailscale_editor.is_busy() || self.configuration_transfer.active {
            return;
        }
        let language = self.language();
        let Some(store_dir) = self.subscription_store_dir.clone() else {
            language
                .localized(copy::configuration::TAILSCALE_STORE_UNAVAILABLE)
                .clone_into(&mut self.status);
            cx.notify();
            return;
        };

        self.tailscale_editor.phase = TailscaleEditorPhase::Busy;
        let runtime = self.runtime.clone();
        let enabled = self.tailscale_config.enabled;
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let result = executor
                .spawn(async move {
                    mihomo::reset_tailscale_device_state(&runtime)?;
                    if enabled {
                        runtime
                            .apply_saved_sources(&store_dir)
                            .map_err(|error| error.to_string())?;
                    }
                    Ok::<(), String>(())
                })
                .await;
            this.update(cx, |this, cx| {
                this.tailscale_editor.phase = TailscaleEditorPhase::Idle;
                match result {
                    Ok(()) => {
                        this.tailscale_status
                            .reset_for_config(this.tailscale_config.enabled);
                        this.language()
                            .localized(copy::configuration::TAILSCALE_RESET_SUCCEEDED)
                            .clone_into(&mut this.status);
                        if this.tailscale_config.enabled {
                            this.tailscale_editor.active_tab = Some(TailscaleTab::Info);
                            this.schedule_tailscale_status_probe(cx);
                        }
                    }
                    Err(error) => {
                        this.tailscale_status.phase = TailscaleConnectionPhase::Error;
                        this.tailscale_status.detail = Some(error);
                        this.language()
                            .localized(copy::configuration::TAILSCALE_RESET_FAILED)
                            .clone_into(&mut this.status);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(in crate::app) fn maybe_probe_tailscale_status(&mut self, cx: &mut Context<Self>) {
        if self.tailscale_config.enabled
            && self.tailscale_status.tailscale_ip.is_none()
            && !self.tailscale_editor.probing
        {
            self.schedule_tailscale_status_probe(cx);
        }
    }

    pub(in crate::app) fn schedule_tailscale_status_probe(&mut self, cx: &mut Context<Self>) {
        if !self.tailscale_config.enabled
            || self.runtime.is_fixture()
            || !matches!(self.controller, ControllerState::Connected { .. })
        {
            return;
        }
        self.tailscale_probe_generation = self.tailscale_probe_generation.wrapping_add(1);
        let generation = self.tailscale_probe_generation;
        self.tailscale_editor.probing = true;
        self.spawn_tailscale_probe_attempt(generation, 0, cx);
    }

    fn spawn_tailscale_probe_attempt(&self, generation: u64, attempt: u8, cx: &mut Context<Self>) {
        if attempt >= TAILSCALE_PROBE_MAX_ATTEMPTS {
            return;
        }
        let runtime = self.runtime.clone();
        let hostname = self.tailscale_config.effective_hostname();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let probe = executor
                .spawn(async move { mihomo::probe_tailscale_ip(&runtime, &hostname) })
                .await;
            let should_retry = this
                .update(cx, |this, cx| {
                    if generation != this.tailscale_probe_generation
                        || !this.tailscale_config.enabled
                    {
                        this.tailscale_editor.probing = false;
                        return false;
                    }
                    if let Ok(Some(ip)) = probe {
                        if let Ok(parsed) = ip.parse() {
                            this.tailscale_status.apply_dns_probe(&[parsed]);
                        }
                        this.tailscale_editor.probing = false;
                        cx.notify();
                        false
                    } else {
                        let terminal = matches!(
                            this.tailscale_status.phase,
                            TailscaleConnectionPhase::NeedsAuth | TailscaleConnectionPhase::Error
                        );
                        if terminal || attempt + 1 >= TAILSCALE_PROBE_MAX_ATTEMPTS {
                            this.tailscale_editor.probing = false;
                            cx.notify();
                            false
                        } else {
                            true
                        }
                    }
                })
                .unwrap_or(false);
            if should_retry {
                cx.background_executor()
                    .timer(tailscale_probe_retry_delay(attempt))
                    .await;
                this.update(cx, |this, cx| {
                    if generation == this.tailscale_probe_generation
                        && this.tailscale_config.enabled
                    {
                        this.spawn_tailscale_probe_attempt(generation, attempt + 1, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }
}
