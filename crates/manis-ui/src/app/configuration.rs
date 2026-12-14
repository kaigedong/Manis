#[cfg(feature = "snapshot-fixtures")]
use super::AppUpdateState;
#[cfg(feature = "snapshot-fixtures")]
use gpui_component::WindowExt as _;

use gpui::{AnyElement, Context, Div, Entity, ParentElement, Styled, Window, div, prelude::*, px};
use manis_core::WindowSizeClass;

use super::{
    ConfigurationSection, ImportedSubscriptionState, ManisApp, QxRuleList, SourceRuntimeApply,
};
use crate::{
    localization::Language, mihomo::RemoteSourceRefreshInterval, subscription::SourceKind,
    subscription_input::SubscriptionTextInput, theme::Theme,
};

mod editor;
mod helpers;
mod manual_rules;
mod proxy_sources;
mod rule_sources;
mod settings;
mod source_mutations;
pub(in crate::app) use manual_rules::{
    LocalRuleGroupDraft, LocalRuleGroupEditorState, ManualRuleConditionEditor,
    ManualRuleEditorState, ManualRuleInsert, ManualRulePopover, ManualRulePrefill, RuleGroupDrag,
    RuleGroupDragPlaceholder, RuleRowScope,
};
pub(in crate::app) use proxy_sources::ProxySourceEditorState;
pub(in crate::app) use source_mutations::{
    ImportQxRuleError, ImportQxRuleSuccess, QxRuleEditorPopover, QxRuleImportFeedback,
    QxRuleImportResult, QxRuleSourceRefreshState, RuleSourceState,
};
#[cfg(test)]
mod tests;
mod transfer;

#[cfg(test)]
use helpers::manual_rule_keyboard_action_for;
use helpers::{
    ManualRuleKeyboardAction, configuration_section_label, field_label, footer_feedback,
    language_preference_label, manual_rule_error_label, manual_rule_keyboard_action,
    manual_rule_kind_detail, manual_rule_placeholder, refresh_interval_label, rule_group_is_open,
    rule_source_expansion_key, save_qx_rule_source, source_kind_label, source_update_label,
};

pub(super) use settings::{ProxyDnsEditorState, SettingsDisclosureState, TailscaleEditorState};
pub(super) use transfer::ConfigurationTransfer;

const MAX_MANUAL_RULE_INPUT_BYTES: usize = 1_024;
const MANUAL_RULES_EXPANSION_KEY: &str = "routing-manual-rules";

struct QxRuleSaveRequest {
    url: String,
    name: String,
    target: String,
    editing_id: Option<String>,
    refresh_interval: RemoteSourceRefreshInterval,
}

struct SubscriptionToggleCompletion {
    id: String,
    generation: u64,
    kind: SourceKind,
    previous_state: ImportedSubscriptionState,
    previous_enabled: bool,
}

struct SubscriptionCardPresentation {
    state: String,
    activity: SubscriptionCardActivity,
    controls_enabled: bool,
    updated: String,
}

#[derive(Clone, Copy)]
enum SubscriptionCardActivity {
    Idle { healthy: bool },
    Busy,
}

#[derive(Clone, Copy)]
struct ProxySourceEditorView {
    direct_input: bool,
    editing: bool,
    activity: ProxySourceEditorActivity,
    enabled: bool,
    dialog_width: f32,
}

#[derive(Clone, Copy)]
enum ProxySourceEditorActivity {
    Idle,
    Busy,
}

impl ProxySourceEditorView {
    const fn busy(self) -> bool {
        matches!(self.activity, ProxySourceEditorActivity::Busy)
    }
}

struct ProxySourceEditorInputs {
    source: Entity<SubscriptionTextInput>,
    name: Entity<SubscriptionTextInput>,
    interval_select: AnyElement,
}

#[derive(Clone, Copy)]
struct QxRuleEditorView {
    editing: bool,
    busy: bool,
    dialog_width: f32,
}

struct RuleSourceCardPresentation {
    name: String,
    refresh: RuleSourceRefreshPresentation,
    duplicate: bool,
    controls_enabled: bool,
    target_policy: String,
    last_update: String,
}

enum RuleSourceRefreshPresentation {
    Idle,
    Refreshing,
    Failed(String),
}

#[derive(Clone, Copy)]
struct RuleGroupRenderContext {
    position: usize,
    group_count: usize,
    compact: bool,
    language: Language,
    theme: Theme,
}

impl RuleSourceRefreshPresentation {
    const fn is_refreshing(&self) -> bool {
        matches!(self, Self::Refreshing)
    }
}

impl SubscriptionCardActivity {
    const fn is_busy(self) -> bool {
        matches!(self, Self::Busy)
    }

    const fn is_healthy(self) -> bool {
        matches!(self, Self::Idle { healthy: true } | Self::Busy)
    }
}

impl ManisApp {
    pub(super) fn configuration_workspace(
        &mut self,
        theme: Theme,
        size_class: WindowSizeClass,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let compact = size_class == WindowSizeClass::Compact;
        let rule_busy = self.rule_sources.feedback == QxRuleImportFeedback::Importing
            || self.source_refresh_busy();
        let sections = [
            div()
                .flex()
                .flex_col()
                .gap(px(20.0))
                .child(self.language_panel(theme, compact, cx))
                .child(self.startup_panel(theme, compact, cx))
                .child(self.configuration_transfer_panel(theme, compact, cx))
                .into_any_element(),
            div()
                .flex()
                .flex_col()
                .gap(px(20.0))
                .child(self.kernel_panel(theme, compact, cx))
                .child(self.proxy_dns_panel(theme, compact, cx))
                .into_any_element(),
            self.tailscale_panel(theme, compact, window, cx)
                .into_any_element(),
            self.source_panel(theme, compact, cx).into_any_element(),
            self.rule_source_manager(rule_busy, theme, compact, cx)
                .into_any_element(),
            self.app_update_panel(theme, compact, cx).into_any_element(),
        ];
        let navigation = self.configuration_navigation(theme, compact, cx);
        let scroll_entity = cx.entity().downgrade();
        let content_scroll = div()
            .id("configuration-detail-scroll")
            .size_full()
            .overflow_y_scroll()
            .px(if compact { px(12.0) } else { px(32.0) })
            .pb(px(64.0))
            .children(ConfigurationSection::ALL.into_iter().zip(sections).map(
                |(section, detail)| {
                    div()
                        .id(format!("configuration-section-{}", section.key()))
                        .w_full()
                        .max_w(px(740.0))
                        .mx_auto()
                        .pt(if compact { px(16.0) } else { px(24.0) })
                        .child(detail)
                },
            ))
            .on_scroll(cx.listener(|_, _, window, cx| {
                // Read the offset after GPUI applies the wheel event, including momentum.
                cx.defer_in(window, |this, _, cx| {
                    this.sync_configuration_directory(cx);
                });
            }));
        let content = crate::smooth_scroll::smooth_scroll_viewport(
            "configuration-detail-scroll-viewport",
            &self.scrolls.configuration,
            content_scroll,
        )
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .on_animate(move |window, cx| {
            let scroll_entity = scroll_entity.clone();
            window.defer(cx, move |_, cx| {
                if let Some(entity) = scroll_entity.upgrade() {
                    entity.update(cx, |this, cx| {
                        this.sync_configuration_directory(cx);
                    });
                }
            });
        });
        // The command bar already names this page, so the workspace opens straight on the
        // directory card and the section document.
        div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.surface_base)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .when(compact, gpui::Styled::flex_col)
                    .child(navigation)
                    .child(content),
            )
    }
}

#[cfg(feature = "snapshot-fixtures")]
impl ManisApp {
    #[doc(hidden)]
    pub fn show_proxy_source_dialog_fixture(
        &mut self,
        interval_open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.runtime.is_fixture() {
            if !window.has_active_dialog(cx) {
                self.open_new_subscription_editor(cx);
                self.open_proxy_source_dialog(window, cx);
            }
            self.proxy_source_editor.interval_popover = interval_open;
            cx.notify();
        }
    }

    #[doc(hidden)]
    pub fn show_app_update_fixture(&mut self, failed: bool, cx: &mut Context<Self>) {
        if self.runtime.is_fixture() {
            self.primary_workspace = manis_core::PrimaryWorkspace::Configuration;
            self.updates.app = if failed {
                AppUpdateState::Failed(crate::app_update::AppUpdateError::NetworkUnavailable)
            } else {
                AppUpdateState::Available(crate::app_update::AvailableUpdate {
                    version: "0.2.0".to_owned(),
                })
            };
            self.scroll_to_configuration_section(ConfigurationSection::Updates, cx);
        }
    }

    #[doc(hidden)]
    pub fn show_configuration_sources_fixture(&mut self, rules: bool, cx: &mut Context<Self>) {
        if self.runtime.is_fixture() {
            self.scroll_to_configuration_section(
                if rules {
                    ConfigurationSection::RuleSources
                } else {
                    ConfigurationSection::ProxySources
                },
                cx,
            );
        }
    }
}
