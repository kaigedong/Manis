use std::time::Duration;

use gpui::{
    AnyElement, ClipboardItem, Context, Div, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, Stateful, Styled, Subscription, Window, div, prelude::*, px,
};
use gpui_component::{Disableable, IconName, checkbox::Checkbox};
use manis_profile::{
    MAX_TAILSCALE_SUBNETS, SecretAuthKey, TAILSCALE_IPV4_CIDR, TAILSCALE_IPV6_CIDR,
    default_tailscale_hostname, normalize_ip_cidr, normalize_tailscale_exit_node,
    normalize_tailscale_hostname,
};

use crate::app::{
    ControllerState, ManisApp, SourceMutation, SubscriptionStoreError, mutate_saved_sources,
};
use crate::{
    components::{ActionRole, action_button, row_action_button},
    localization::{Language, Message, copy},
    mihomo::{self, StoredTailscaleConfig, TailscaleConnectionPhase},
    subscription_input::{
        SubscriptionInputChanged, SubscriptionInputSubmitted, SubscriptionTextInput, TextInputSpec,
    },
    theme::{ControlSize, MONO_FAMILY, Radius, Space, Theme},
};

use super::{SettingsDisclosureHeader, SettingsDisclosureSection, settings_inset_divider};

const MAX_AUTH_KEY_INPUT_BYTES: usize = 1_024;
const MAX_HOSTNAME_INPUT_BYTES: usize = 63;
const MAX_CIDR_INPUT_BYTES: usize = 64;
const MAX_EXIT_NODE_INPUT_BYTES: usize = 128;
const TAILSCALE_PROBE_ATTEMPTS: u8 = 5;
const TAILSCALE_PROBE_INTERVAL: Duration = Duration::from_millis(1_500);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::app) enum TailscaleValidationError {
    InvalidAuthKey,
    InvalidHostname,
    InvalidCidr,
    DuplicateCidr,
    TooManySubnets,
    InvalidExitNode,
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
    pub(super) _subscriptions: Vec<Subscription>,
}

#[derive(Default)]
pub(in crate::app) struct TailscaleEditorState {
    pub(super) phase: TailscaleEditorPhase,
    pub(super) probing: bool,
    pub(super) draft_enabled: bool,
    pub(super) draft_clear_saved_auth_key: bool,
    pub(super) draft_subnets: Vec<String>,
    pub(super) inputs: Option<TailscaleEditorInputs>,
    pub(super) error: Option<TailscaleValidationError>,
}

impl TailscaleEditorState {
    pub(in crate::app) fn sync_from_stored(&mut self, stored: &StoredTailscaleConfig) {
        self.draft_enabled = stored.enabled;
        self.draft_clear_saved_auth_key = false;
        self.draft_subnets.clone_from(&stored.subnet_cidrs);
        self.phase = TailscaleEditorPhase::Idle;
        self.error = None;
    }

    const fn is_busy(&self) -> bool {
        matches!(self.phase, TailscaleEditorPhase::Busy)
    }

    const fn is_confirming_reset(&self) -> bool {
        matches!(self.phase, TailscaleEditorPhase::ConfirmingReset)
    }
}

impl ManisApp {
    pub(in crate::app) fn tailscale_panel(
        &mut self,
        theme: Theme,
        _compact: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let language = self.language();
        if self.is_settings_disclosure_expanded(SettingsDisclosureSection::Tailscale) {
            self.ensure_tailscale_editor_inputs(theme, window, cx);
        }
        let summary = self.tailscale_header_summary(language);
        let has_issue = self.tailscale_config.enabled
            && matches!(
                self.tailscale_status.phase,
                TailscaleConnectionPhase::NeedsAuth | TailscaleConnectionPhase::Error
            );
        self.settings_disclosure_card(
            SettingsDisclosureHeader {
                section: SettingsDisclosureSection::Tailscale,
                icon: IconName::Globe,
                title: language
                    .localized(copy::configuration::TAILSCALE_TITLE)
                    .into(),
                summary: summary.into(),
                has_issue,
                expanded_action: None,
            },
            |cx| self.tailscale_body(language, theme, cx),
            theme,
            cx,
        )
    }

    fn tailscale_header_summary(&self, language: Language) -> String {
        if !self.tailscale_config.enabled {
            return language
                .localized(copy::configuration::TAILSCALE_STATUS_DISABLED)
                .to_owned();
        }
        match self.tailscale_status.phase {
            TailscaleConnectionPhase::Disabled | TailscaleConnectionPhase::Connecting => language
                .localized(copy::configuration::TAILSCALE_STATUS_CONNECTING)
                .to_owned(),
            TailscaleConnectionPhase::Connected => {
                let connected = language.localized(copy::configuration::TAILSCALE_STATUS_CONNECTED);
                self.tailscale_status
                    .tailscale_ip
                    .as_deref()
                    .map_or_else(|| connected.to_owned(), |ip| format!("{connected} · {ip}"))
            }
            TailscaleConnectionPhase::NeedsAuth => language
                .localized(copy::configuration::TAILSCALE_STATUS_NEEDS_AUTH)
                .to_owned(),
            TailscaleConnectionPhase::Error => language
                .localized(copy::configuration::TAILSCALE_STATUS_ERROR)
                .to_owned(),
        }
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

    fn create_tailscale_editor_inputs(
        &self,
        stored: &StoredTailscaleConfig,
        language: Language,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TailscaleEditorInputs {
        let dark = self.dark;
        let auth_key = cx.new(|cx| {
            SubscriptionTextInput::new_field(
                TextInputSpec::new(
                    "tailscale-auth-key-input",
                    language.localized(copy::configuration::TAILSCALE_AUTH_KEY_PLACEHOLDER),
                    MAX_AUTH_KEY_INPUT_BYTES,
                    theme,
                    dark,
                )
                .masked(true),
                window,
                cx,
            )
        });
        let hostname = cx.new(|cx| {
            let mut input = SubscriptionTextInput::new_field(
                TextInputSpec::new(
                    "tailscale-hostname-input",
                    language.localized(copy::configuration::TAILSCALE_HOSTNAME_PLACEHOLDER),
                    MAX_HOSTNAME_INPUT_BYTES,
                    theme,
                    dark,
                ),
                window,
                cx,
            );
            if let Some(value) = stored.hostname.as_deref() {
                input.set_value_without_event(value.to_owned(), cx);
            }
            input
        });
        let subnet = cx.new(|cx| {
            SubscriptionTextInput::new_field(
                TextInputSpec::new(
                    "tailscale-subnet-input",
                    language.localized(copy::configuration::TAILSCALE_SUBNET_PLACEHOLDER),
                    MAX_CIDR_INPUT_BYTES,
                    theme,
                    dark,
                ),
                window,
                cx,
            )
        });
        let exit_node = cx.new(|cx| {
            let mut input = SubscriptionTextInput::new_field(
                TextInputSpec::new(
                    "tailscale-exit-node-input",
                    language.localized(copy::configuration::TAILSCALE_EXIT_NODE_PLACEHOLDER),
                    MAX_EXIT_NODE_INPUT_BYTES,
                    theme,
                    dark,
                ),
                window,
                cx,
            );
            if let Some(value) = stored.exit_node.as_deref() {
                input.set_value_without_event(value.to_owned(), cx);
            }
            input
        });

        let mut subscriptions = Vec::with_capacity(5);
        for input in [&auth_key, &hostname, &subnet, &exit_node] {
            subscriptions.push(
                cx.subscribe(input, |this, _, _: &SubscriptionInputChanged, cx| {
                    if this.tailscale_editor.error.take().is_some() {
                        cx.notify();
                    }
                }),
            );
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
        ] {
            input.update(cx, |input, cx| {
                input.set_theme(theme, dark, cx);
                input.set_placeholder(placeholder, cx);
                input.set_enabled(enabled, cx);
            });
        }
    }

    fn tailscale_body(
        &self,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = self.tailscale_editor.is_busy() || self.configuration_transfer.active;
        let controls_enabled = self.subscription_store_dir.is_some() && !busy;

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(self.tailscale_enable_row(language, theme, controls_enabled, cx))
            .child(settings_inset_divider(theme, 16.0))
            .child(self.tailscale_status_row(language, theme, controls_enabled, cx))
            .child(settings_inset_divider(theme, 16.0))
            .child(self.tailscale_auth_key_section(language, theme, controls_enabled, cx))
            .child(settings_inset_divider(theme, 16.0))
            .child(self.tailscale_hostname_section(language, theme))
            .child(settings_inset_divider(theme, 16.0))
            .child(self.tailscale_subnets_section(language, theme, controls_enabled, cx))
            .child(settings_inset_divider(theme, 16.0))
            .child(self.tailscale_exit_node_section(language, theme))
            .child(settings_inset_divider(theme, 16.0))
            .child(self.tailscale_actions_footer(language, theme, busy, controls_enabled, cx))
            .into_any_element()
    }

    fn tailscale_enable_row(
        &self,
        language: Language,
        theme: Theme,
        controls_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let checked = self.tailscale_editor.draft_enabled;
        div()
            .w_full()
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .items_start()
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
                            .text_size(px(13.5))
                            .line_height(px(19.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_primary)
                            .child(language.localized(copy::configuration::TAILSCALE_ENABLED)),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(17.0))
                            .text_color(theme.text_tertiary)
                            .child(
                                language.localized(copy::configuration::TAILSCALE_ENABLED_SUBTITLE),
                            ),
                    ),
            )
            .child(
                div().pt(px(2.0)).flex_shrink_0().child(
                    Checkbox::new("tailscale-enable-toggle")
                        .checked(checked)
                        .disabled(!controls_enabled)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.tailscale_editor.draft_enabled = *checked;
                            this.tailscale_editor.error = None;
                            cx.notify();
                        })),
                ),
            )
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

    fn tailscale_status_row(
        &self,
        language: Language,
        theme: Theme,
        controls_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let (dot_color, status_label) = self.tailscale_status_appearance(language, theme);
        let ip_text = self.tailscale_status.tailscale_ip.clone();
        let can_refresh = controls_enabled
            && self.tailscale_config.enabled
            && !self.tailscale_editor.probing
            && matches!(self.controller, ControllerState::Connected { .. });

        div()
            .w_full()
            .px(px(16.0))
            .py(px(11.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(div().size(px(8.0)).rounded_full().bg(dot_color))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text_primary)
                                    .child(format!(
                                        "{}: {status_label}",
                                        language
                                            .localized(copy::configuration::TAILSCALE_STATUS_LABEL)
                                    )),
                            )
                            .when(self.tailscale_config.enabled, |row| {
                                row.child(
                                    div()
                                        .font_family(MONO_FAMILY)
                                        .text_size(px(12.0))
                                        .text_color(if ip_text.is_some() {
                                            theme.text_secondary
                                        } else {
                                            theme.text_tertiary
                                        })
                                        .child(ip_text.clone().unwrap_or_else(|| {
                                            language
                                                .localized(
                                                    copy::configuration::TAILSCALE_IP_UNASSIGNED,
                                                )
                                                .to_owned()
                                        })),
                                )
                            }),
                    )
                    .child(self.tailscale_status_actions(language, ip_text, can_refresh, cx)),
            )
            .when_some(self.tailscale_status.detail.as_ref(), |col, detail| {
                col.child(
                    div()
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(theme.status_error)
                        .child(detail.clone()),
                )
            })
    }

    fn tailscale_status_actions(
        &self,
        language: Language,
        ip_text: Option<String>,
        can_refresh: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .when_some(ip_text, |actions, ip| {
                actions.child(
                    action_button(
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
            .when(self.tailscale_config.enabled, |actions| {
                actions.child(
                    action_button(
                        "tailscale-refresh-status",
                        language.localized(copy::configuration::TAILSCALE_REFRESH_STATUS),
                        ActionRole::Secondary,
                        ControlSize::Compact,
                    )
                    .disabled(!can_refresh)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.schedule_tailscale_status_probe(cx);
                    })),
                )
            })
    }

    fn tailscale_auth_key_section(
        &self,
        language: Language,
        theme: Theme,
        controls_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let has_saved_key = self.tailscale_config.auth_key.is_some()
            && !self.tailscale_editor.draft_clear_saved_auth_key;
        div()
            .w_full()
            .px(px(16.0))
            .py(px(11.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_primary)
                            .child(language.localized(copy::configuration::TAILSCALE_AUTH_KEY)),
                    )
                    .when(has_saved_key, |row| {
                        row.child(
                            action_button(
                                "tailscale-clear-saved-auth-key",
                                language.localized(copy::configuration::REMOVE),
                                ActionRole::SubtleDanger,
                                ControlSize::Compact,
                            )
                            .disabled(!controls_enabled)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.tailscale_editor.draft_clear_saved_auth_key = true;
                                cx.notify();
                            })),
                        )
                    }),
            )
            .when_some(self.tailscale_editor.inputs.as_ref(), |col, inputs| {
                col.child(inputs.auth_key.clone())
            })
            .child(
                div()
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .text_color(theme.text_tertiary)
                    .child(if has_saved_key {
                        language.localized(copy::configuration::TAILSCALE_AUTH_KEY_SAVED_HINT)
                    } else {
                        language.localized(copy::configuration::TAILSCALE_AUTH_KEY_PLACEHOLDER)
                    }),
            )
    }

    fn tailscale_hostname_section(&self, language: Language, theme: Theme) -> Div {
        div()
            .w_full()
            .px(px(16.0))
            .py(px(11.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_primary)
                    .child(language.localized(copy::configuration::TAILSCALE_HOSTNAME)),
            )
            .when_some(self.tailscale_editor.inputs.as_ref(), |col, inputs| {
                col.child(inputs.hostname.clone())
            })
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.text_tertiary)
                    .child(format!(
                        "{}: {}",
                        language.localized(copy::configuration::PROXY_DNS_TAG_DEFAULT),
                        default_tailscale_hostname()
                    )),
            )
    }

    fn tailscale_subnets_section(
        &self,
        language: Language,
        theme: Theme,
        controls_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut list = div().w_full().flex().flex_col().gap(px(6.0));
        for (index, cidr) in self.tailscale_editor.draft_subnets.iter().enumerate() {
            list = list.child(
                div()
                    .id(SharedString::from(format!("tailscale-subnet-row-{index}")))
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(Radius::Row.px())
                    .bg(theme.surface_low)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .font_family(MONO_FAMILY)
                            .text_size(px(12.5))
                            .text_color(theme.text_primary)
                            .child(cidr.clone()),
                    )
                    .child(
                        row_action_button(
                            SharedString::from(format!("tailscale-remove-subnet-{index}")),
                            language.localized(copy::configuration::REMOVE),
                            ActionRole::SubtleDanger,
                            ControlSize::Compact,
                        )
                        .icon(IconName::Delete)
                        .disabled(!controls_enabled)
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

        div()
            .w_full()
            .px(px(16.0))
            .py(px(11.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(13.0))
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
                col.child(list)
            })
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(Space::Sm.px())
                    .when_some(self.tailscale_editor.inputs.as_ref(), |row, inputs| {
                        row.child(div().flex_1().min_w(px(0.0)).child(inputs.subnet.clone()))
                    })
                    .child(
                        action_button(
                            "tailscale-add-subnet",
                            language.localized(copy::configuration::TAILSCALE_SUBNET_ADD),
                            ActionRole::Secondary,
                            ControlSize::Standard,
                        )
                        .icon(IconName::Plus)
                        .disabled(!controls_enabled)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.add_tailscale_subnet_from_input(cx);
                        })),
                    ),
            )
    }

    fn tailscale_exit_node_section(&self, language: Language, theme: Theme) -> Div {
        div()
            .w_full()
            .px(px(16.0))
            .py(px(11.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_primary)
                    .child(language.localized(copy::configuration::TAILSCALE_EXIT_NODE)),
            )
            .when_some(self.tailscale_editor.inputs.as_ref(), |col, inputs| {
                col.child(inputs.exit_node.clone())
            })
    }

    fn tailscale_validation_message(&self, language: Language) -> Option<&'static str> {
        self.tailscale_editor.error.map(|error| match error {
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
        })
    }

    fn tailscale_actions_footer(
        &self,
        language: Language,
        theme: Theme,
        busy: bool,
        controls_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let confirming = self.tailscale_editor.is_confirming_reset();
        let reset_controls =
            Self::tailscale_reset_controls(language, confirming, busy, controls_enabled, cx);

        div()
            .w_full()
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .when_some(self.tailscale_validation_message(language), |col, text| {
                col.child(
                    div()
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(theme.status_error)
                        .child(text),
                )
            })
            .when(confirming, |col| {
                col.child(
                    div()
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(theme.status_warning)
                        .child(language.localized(copy::configuration::TAILSCALE_RESET_WARNING)),
                )
            })
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(reset_controls)
                    .child(
                        action_button(
                            "tailscale-save-apply",
                            if busy {
                                language.localized(copy::configuration::PROXY_DNS_SAVING)
                            } else {
                                language.localized(copy::configuration::TAILSCALE_SAVE_APPLY)
                            },
                            ActionRole::Primary,
                            ControlSize::Compact,
                        )
                        .disabled(!controls_enabled)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.save_tailscale_settings(cx);
                        })),
                    ),
            )
    }

    fn tailscale_reset_controls(
        language: Language,
        confirming: bool,
        busy: bool,
        controls_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(if confirming {
                action_button(
                    "tailscale-confirm-reset-device",
                    language.localized(copy::configuration::TAILSCALE_RESET_CONFIRM),
                    ActionRole::Danger,
                    ControlSize::Compact,
                )
                .disabled(!controls_enabled)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.reset_tailscale_device_identity(cx);
                }))
            } else {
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
                }))
            })
            .when(confirming, |row| {
                row.child(
                    action_button(
                        "tailscale-cancel-reset-device",
                        language.message(Message::Cancel),
                        ActionRole::Secondary,
                        ControlSize::Compact,
                    )
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.tailscale_editor.phase = TailscaleEditorPhase::Idle;
                        cx.notify();
                    })),
                )
            })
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

        let (auth_key_raw, hostname_raw, exit_node_raw) = self
            .tailscale_editor
            .inputs
            .as_ref()
            .map(|inputs| {
                (
                    inputs.auth_key.read(cx).value().trim().to_owned(),
                    inputs.hostname.read(cx).value().trim().to_owned(),
                    inputs.exit_node.read(cx).value().trim().to_owned(),
                )
            })
            .unwrap_or_default();

        let auth_key = if !auth_key_raw.is_empty() {
            let Ok(key) = SecretAuthKey::parse(&auth_key_raw) else {
                return Err(TailscaleValidationError::InvalidAuthKey);
            };
            Some(key)
        } else if self.tailscale_editor.draft_clear_saved_auth_key {
            None
        } else {
            self.tailscale_config.auth_key.clone()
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

        Ok(StoredTailscaleConfig {
            enabled: self.tailscale_editor.draft_enabled,
            auth_key,
            hostname,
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
                this.finish_tailscale_save(result, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn finish_tailscale_save(
        &mut self,
        result: Result<SourceMutation<StoredTailscaleConfig>, SubscriptionStoreError>,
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
                self.status = format!(
                    "{}{}",
                    language.localized(copy::configuration::TAILSCALE_SAVED),
                    apply.status_suffix(language)
                );
                if enabled {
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
        self.spawn_tailscale_probe_attempt(generation, TAILSCALE_PROBE_ATTEMPTS, cx);
    }

    fn spawn_tailscale_probe_attempt(
        &self,
        generation: u64,
        remaining: u8,
        cx: &mut Context<Self>,
    ) {
        if remaining == 0 {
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
                    match probe {
                        Ok(Some(ip)) => {
                            if let Ok(parsed) = ip.parse() {
                                this.tailscale_status.apply_dns_probe(&[parsed]);
                            }
                            this.tailscale_editor.probing = false;
                            cx.notify();
                            false
                        }
                        Ok(None) | Err(_) => {
                            if remaining == 1 {
                                this.tailscale_editor.probing = false;
                                cx.notify();
                                false
                            } else {
                                true
                            }
                        }
                    }
                })
                .unwrap_or(false);
            if should_retry {
                cx.background_executor()
                    .timer(TAILSCALE_PROBE_INTERVAL)
                    .await;
                this.update(cx, |this, cx| {
                    if generation == this.tailscale_probe_generation
                        && this.tailscale_config.enabled
                    {
                        this.spawn_tailscale_probe_attempt(generation, remaining - 1, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }
}
