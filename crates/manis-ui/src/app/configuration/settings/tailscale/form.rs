use gpui::{
    Context, Div, FontWeight, InteractiveElement, ParentElement, Stateful, Styled, div, prelude::*,
    px,
};
use gpui_component::{Disableable, Icon, IconName};
use manis_profile::default_tailscale_hostname;

use super::super::settings_inset_divider;
use super::{TAILSCALE_ADMIN_KEYS_URL, TailscaleEditorPhase, TailscaleValidationError};
use crate::{
    app::ManisApp,
    components::{ActionRole, action_button, row_action_button},
    localization::{Language, Message, copy},
    theme::{ControlSize, MONO_FAMILY, Space, Theme},
};

impl ManisApp {
    pub(super) fn tailscale_settings_body(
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
        let has_saved_key = self.tailscale.config.auth_key.is_some();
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
            .when_some(self.tailscale.editor.inputs.as_ref(), |col, inputs| {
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
            .when_some(self.tailscale.editor.inputs.as_ref(), |col, inputs| {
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
        for (index, cidr) in self.tailscale.editor.draft_subnets.iter().enumerate() {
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
                            if index < this.tailscale.editor.draft_subnets.len() {
                                this.tailscale.editor.draft_subnets.remove(index);
                                this.tailscale.editor.error = None;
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
            .when(!self.tailscale.editor.draft_subnets.is_empty(), |col| {
                col.child(self.tailscale_subnet_chips(language, theme, controls_enabled, cx))
            })
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when_some(self.tailscale.editor.inputs.as_ref(), |row, inputs| {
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
            self.tailscale.editor.advanced_expanded || self.tailscale.editor.is_confirming_reset();
        let confirming = self.tailscale.editor.is_confirming_reset();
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
                        this.tailscale.editor.advanced_expanded =
                            !this.tailscale.editor.advanced_expanded;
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
            .when_some(self.tailscale.editor.inputs.as_ref(), |col, inputs| {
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
            .when_some(self.tailscale.editor.inputs.as_ref(), |col, inputs| {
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
                        this.tailscale.editor.phase = TailscaleEditorPhase::Idle;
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
                    this.tailscale.editor.phase = TailscaleEditorPhase::ConfirmingReset;
                    cx.notify();
                })),
            );
        }
        actions
    }

    fn tailscale_error_text(&self, language: Language) -> Option<&'static str> {
        self.tailscale.editor.error.map(|error| match error {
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
        let Some(inputs) = self.tailscale.editor.inputs.as_ref() else {
            return false;
        };
        let auth_key_typed = !inputs.auth_key.read(cx).value().trim().is_empty();
        let subnet_typed = !inputs.subnet.read(cx).value().trim().is_empty();
        let hostname = inputs.hostname.read(cx).value().trim().to_ascii_lowercase();
        let saved_hostname = self
            .tailscale
            .config
            .hostname
            .as_deref()
            .unwrap_or_default();
        let exit_node = inputs.exit_node.read(cx).value().trim().to_owned();
        let saved_exit_node = self
            .tailscale
            .config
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
            .tailscale
            .config
            .control_url
            .as_deref()
            .unwrap_or_default();

        auth_key_typed
            || subnet_typed
            || hostname != saved_hostname
            || exit_node != saved_exit_node
            || control_url != saved_control_url
            || self.tailscale.editor.draft_subnets != self.tailscale.config.subnet_cidrs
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
        let save_label = if self.tailscale.config.enabled {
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
                    self.tailscale.editor.error,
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
                        .disabled(!controls_enabled || (!dirty && self.tailscale.config.enabled))
                        .loading(busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.save_tailscale_settings(cx);
                        })),
                    ),
            )
    }
}
