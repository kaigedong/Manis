use std::time::Duration;

use gpui::{
    AnyElement, Context, Div, Entity, FontWeight, ParentElement, Stateful, Styled, Subscription,
    Window, div, prelude::*, px,
};
use gpui_component::Icon;

use crate::{
    app::ManisApp,
    components::toggle_switch,
    localization::{Language, copy},
    mihomo::{StoredTailscaleConfig, TailscaleConnectionPhase},
    subscription_input::{
        SubscriptionInputChanged, SubscriptionInputSubmitted, SubscriptionTextInput, TextInputSpec,
    },
    theme::Theme,
};

use super::{SettingsDisclosureHeader, SettingsDisclosureSection, settings_inset_divider};

mod actions;
mod form;
mod info;

const MAX_AUTH_KEY_INPUT_BYTES: usize = 1_024;
const MAX_HOSTNAME_INPUT_BYTES: usize = 63;
const MAX_CIDR_INPUT_BYTES: usize = 64;
const MAX_EXIT_NODE_INPUT_BYTES: usize = 128;
const MAX_CONTROL_URL_INPUT_BYTES: usize = 512;
const TAILSCALE_ADMIN_KEYS_URL: &str = "https://login.tailscale.com/admin/settings/keys";
const TAILSCALE_PROBE_MAX_ATTEMPTS: u8 = 24;
const TAILSCALE_PROBE_DEADLINE: Duration = Duration::from_secs(60);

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

impl ManisApp {
    pub(in crate::app) fn tailscale_panel(
        &mut self,
        theme: Theme,
        compact: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let language = self.language();
        if self.is_settings_disclosure_expanded(SettingsDisclosureSection::Tailscale) {
            self.ensure_tailscale_editor_inputs(theme, window, cx);
        }
        let (_, status_label) = self.tailscale_status_appearance(language, theme);
        let has_issue = self.tailscale.config.enabled
            && matches!(
                self.tailscale.status.phase,
                TailscaleConnectionPhase::Error | TailscaleConnectionPhase::NeedsAuth
            );

        self.settings_disclosure_card(
            SettingsDisclosureHeader {
                section: SettingsDisclosureSection::Tailscale,
                icon: Icon::new(gpui_component_assets::IconName::Network),
                title: language
                    .localized(copy::configuration::TAILSCALE_TITLE)
                    .into(),
                summary: status_label.into(),
                has_issue,
                expanded_action: None,
            },
            |cx| self.tailscale_body(language, theme, compact, cx),
            theme,
            cx,
        )
    }

    fn tailscale_body(
        &self,
        language: Language,
        theme: Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = self.tailscale.editor.is_busy() || self.configuration_transfer.active;
        let controls_enabled = self.subscription_store_dir.is_some() && !busy;
        let active_tab = self.tailscale.editor.resolved_tab(&self.tailscale.config);
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(self.tailscale_top_bar(language, theme, controls_enabled, cx))
            .child(settings_inset_divider(theme, 16.0))
            .child(Self::tailscale_tab_bar(active_tab, language, theme, cx))
            .child(settings_inset_divider(theme, 16.0))
            .child(match active_tab {
                TailscaleTab::Info => self.tailscale_info_body(language, theme, compact, cx),
                TailscaleTab::Settings => {
                    self.tailscale_settings_body(language, theme, busy, controls_enabled, cx)
                }
            })
            .into_any_element()
    }

    fn ensure_tailscale_editor_inputs(
        &mut self,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = self.language();
        if self.tailscale.editor.inputs.is_none() {
            let stored = self.tailscale.config.clone();
            self.tailscale.editor.sync_from_stored(&stored);
            self.tailscale.editor.inputs =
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
                    this.tailscale.editor.error = None;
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
        let Some(inputs) = self.tailscale.editor.inputs.as_ref() else {
            return;
        };
        let dark = self.dark;
        let enabled = self.subscription_store_dir.is_some()
            && !self.tailscale.editor.is_busy()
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
        if self.tailscale.config.enabled {
            match self.tailscale.status.phase {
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
        let enabled = self.tailscale.config.enabled;
        div()
            .w_full()
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(14.0))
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
                                    .text_size(px(13.0))
                                    .line_height(px(18.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text_primary)
                                    .child(
                                        language.localized(copy::configuration::TAILSCALE_ENABLED),
                                    ),
                            )
                            .child(Self::tailscale_status_pill(dot_color, status_label, theme)),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(17.0))
                            .text_color(theme.text_tertiary)
                            .child(language.localized(copy::configuration::TAILSCALE_SUBTITLE)),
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
            crate::components::segmented_track(theme)
                .w_full()
                .p(px(3.0))
                .gap(px(3.0))
                .border_color(gpui::Hsla::from(theme.outline_subtle).opacity(0.65))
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
        crate::components::segmented_pill(id, selected, theme)
            .flex_1()
            .h(px(30.0))
            .rounded(px(7.0))
            .text_size(px(12.5))
            .line_height(px(18.0))
            .when(selected && !theme.is_dark(), gpui::Styled::shadow_xs)
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.tailscale.editor.active_tab = Some(tab);
                this.tailscale.editor.error = None;
                if tab == TailscaleTab::Info {
                    this.maybe_probe_tailscale_status(cx);
                }
                cx.notify();
            }))
    }
}
