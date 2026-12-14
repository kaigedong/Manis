use std::path::Path;

#[cfg(feature = "snapshot-fixtures")]
use super::AppUpdateState;
#[cfg(feature = "snapshot-fixtures")]
use gpui_component::WindowExt as _;

use gpui::{
    AnyElement, Context, Div, Entity, KeyDownEvent, ParentElement, Styled, Window, div, prelude::*,
    px,
};
use manis_core::WindowSizeClass;

use super::{
    ConfigurationSection, ImportedSubscriptionState, ManisApp, QxRuleList, SourceRuntimeApply,
};
use crate::{
    localization::{Language, LanguagePreference, copy},
    mihomo::{self, RemoteSourceRefreshInterval},
    rule_source::download_qx_rule_document,
    subscription::SourceKind,
    subscription_input::SubscriptionTextInput,
    theme::{Space, TextRole, Theme},
};

mod editor;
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
mod transfer;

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

fn save_qx_rule_source(
    runtime: &super::KernelRuntime,
    store_dir: &Path,
    request: &QxRuleSaveRequest,
) -> super::QxRuleImportResult {
    let existing = if let Some(id) = request.editing_id.as_ref() {
        mihomo::load_qx_rule_sources_in(store_dir)
            .map_err(ImportQxRuleError::Store)?
            .into_iter()
            .find(|source| &source.id == id)
    } else {
        None
    };
    if let Some(source) = existing.as_ref()
        && source.source.expose_to(|url| url == request.url)
        && source.target_policy.as_str() == request.target
        && source.refresh_interval == request.refresh_interval
    {
        let stored = mihomo::update_qx_rule_source_name_in(store_dir, &source.id, &request.name)
            .map_err(ImportQxRuleError::Store)?;
        return Ok(ImportQxRuleSuccess::Imported {
            stored,
            apply: SourceRuntimeApply::MetadataOnly,
        });
    }
    // Editing metadata must also work offline and must not count as a rule refresh.
    let (content, last_success) = match existing {
        Some(source) if source.source.expose_to(|url| url == request.url) => {
            (source.content, source.last_successful_update_unix_secs)
        }
        _ => (
            download_qx_rule_document(&request.url).map_err(ImportQxRuleError::Download)?,
            mihomo::current_unix_secs(),
        ),
    };
    if QxRuleList::parse(&content).rules.is_empty() {
        return Err(ImportQxRuleError::InvalidDocument);
    }
    if let Some(editing_id) = request.editing_id.as_ref() {
        return replace_qx_rule_source(
            runtime,
            store_dir,
            editing_id,
            request,
            &content,
            last_success,
        );
    }
    create_qx_rule_source(
        runtime,
        store_dir,
        &request.url,
        &request.name,
        &request.target,
        &content,
        request.refresh_interval,
    )
}

fn replace_qx_rule_source(
    runtime: &super::KernelRuntime,
    store_dir: &Path,
    id: &str,
    request: &QxRuleSaveRequest,
    content: &str,
    last_success: u64,
) -> super::QxRuleImportResult {
    let transaction = super::mutate_saved_sources(runtime, store_dir, |store_dir| {
        mihomo::replace_qx_rule_source_definition_in(
            store_dir,
            id,
            mihomo::QxRuleSourceDefinitionUpdate {
                name: &request.name,
                url_input: &request.url,
                target_policy: &request.target,
                content,
                refresh_interval: request.refresh_interval,
                last_successful_update_unix_secs: last_success,
            },
        )
    })
    .map_err(ImportQxRuleError::Store)?;
    Ok(match transaction {
        super::SourceMutation::Committed {
            value: stored,
            apply,
        } => ImportQxRuleSuccess::Imported { stored, apply },
        super::SourceMutation::RollbackAttempted {
            apply,
            rollback_error,
        } => ImportQxRuleSuccess::RolledBack {
            apply,
            rollback_error,
        },
    })
}

fn create_qx_rule_source(
    runtime: &super::KernelRuntime,
    store_dir: &Path,
    url: &str,
    name: &str,
    target: &str,
    content: &str,
    refresh_interval: RemoteSourceRefreshInterval,
) -> super::QxRuleImportResult {
    let transaction = super::mutate_saved_sources(runtime, store_dir, |store_dir| {
        let outcome = mihomo::save_named_qx_rule_source_in(store_dir, url, name, target, content)?;
        let mihomo::SaveQxRuleSourceOutcome::Created(mut stored) = outcome else {
            return Ok(outcome);
        };
        if refresh_interval != RemoteSourceRefreshInterval::Manual {
            stored = mihomo::update_qx_rule_source_refresh_interval_in(
                store_dir,
                &stored.id,
                refresh_interval,
            )?;
        }
        Ok(mihomo::SaveQxRuleSourceOutcome::Created(stored))
    })
    .map_err(ImportQxRuleError::Store)?;
    Ok(match transaction {
        super::SourceMutation::Committed {
            value: mihomo::SaveQxRuleSourceOutcome::Created(stored),
            apply,
        } => ImportQxRuleSuccess::Imported { stored, apply },
        super::SourceMutation::Committed {
            value: mihomo::SaveQxRuleSourceOutcome::Existing(stored),
            ..
        } => ImportQxRuleSuccess::AlreadyExists { stored },
        super::SourceMutation::RollbackAttempted {
            apply,
            rollback_error,
        } => ImportQxRuleSuccess::RolledBack {
            apply,
            rollback_error,
        },
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ManualRuleKeyboardAction {
    Edit,
    Toggle,
    Delete,
}

fn manual_rule_keyboard_action(event: &KeyDownEvent) -> Option<ManualRuleKeyboardAction> {
    manual_rule_keyboard_action_for(
        event.keystroke.key.as_str(),
        event.keystroke.modifiers.modified(),
        event.is_held,
    )
}

fn manual_rule_keyboard_action_for(
    key: &str,
    modified: bool,
    held: bool,
) -> Option<ManualRuleKeyboardAction> {
    if held || modified {
        return None;
    }
    match key {
        "enter" => Some(ManualRuleKeyboardAction::Edit),
        "space" => Some(ManualRuleKeyboardAction::Toggle),
        "backspace" | "delete" => Some(ManualRuleKeyboardAction::Delete),
        _ => None,
    }
}

fn rule_group_is_open(workspace: &manis_core::NodeWorkspaceState, key: &str) -> bool {
    !workspace.is_group_collapsed(key)
}

fn field_label(label: impl Into<gpui::SharedString>, theme: Theme) -> Div {
    let label = label.into();
    div()
        .mb(Space::Xs.px())
        .text_size(TextRole::Label.size())
        .line_height(TextRole::Label.line_height())
        .font_weight(TextRole::Label.weight())
        .text_color(theme.text_secondary)
        .child(label)
}

/// Editor footers keep their live feedback on the left and their actions on the right.
fn footer_feedback(text: impl Into<gpui::SharedString>, color: gpui::Rgba) -> Div {
    div()
        .mr_auto()
        .min_w(px(0.0))
        .overflow_hidden()
        .text_ellipsis()
        .text_size(TextRole::Metadata.size())
        .line_height(TextRole::Metadata.line_height())
        .text_color(color)
        .child(text.into())
}

fn manual_rule_placeholder(
    kind: crate::manual_rule::ManualRuleKind,
    language: Language,
) -> &'static str {
    use crate::manual_rule::ManualRuleKind;
    match kind {
        ManualRuleKind::Host
        | ManualRuleKind::HostSuffix
        | ManualRuleKind::HostWildcard
        | ManualRuleKind::HostKeyword => "example.com",
        ManualRuleKind::UserAgent => "*abc?",
        ManualRuleKind::IpCidr => "192.168.0.1/24",
        ManualRuleKind::Ip6Cidr => "2001:4860:4860::8888/32",
        ManualRuleKind::GeoIp => language.localized(copy::configuration::US),
        ManualRuleKind::IpAsn => "6185",
        ManualRuleKind::DstPort => "22",
        ManualRuleKind::ProcessName => "agy",
        ManualRuleKind::ProcessPath => "/Applications/Example.app/Contents/MacOS/Example",
        ManualRuleKind::Final => "",
    }
}

fn manual_rule_kind_detail(
    kind: crate::manual_rule::ManualRuleKind,
    language: Language,
) -> &'static str {
    use crate::manual_rule::ManualRuleKind;
    match kind {
        ManualRuleKind::Host => language.localized(copy::configuration::EXACT_DOMAIN),
        ManualRuleKind::HostSuffix => language.localized(copy::configuration::DOMAIN_SUFFIX),
        ManualRuleKind::HostWildcard => language.localized(copy::configuration::WILDCARD_DOMAIN),
        ManualRuleKind::HostKeyword => {
            language.localized(copy::configuration::DOMAIN_CONTAINS_KEYWORD)
        }
        ManualRuleKind::UserAgent => language.localized(copy::configuration::BROWSER_USER_AGENT),
        ManualRuleKind::IpCidr => language.localized(copy::configuration::IPV4_ADDRESS_RANGE),
        ManualRuleKind::Ip6Cidr => language.localized(copy::configuration::IPV6_ADDRESS_RANGE),
        ManualRuleKind::GeoIp => language.localized(copy::configuration::COUNTRY_OR_REGION),
        ManualRuleKind::IpAsn => language.localized(copy::configuration::AUTONOMOUS_SYSTEM),
        ManualRuleKind::DstPort => language.localized(copy::configuration::DESTINATION_PORT),
        ManualRuleKind::ProcessName => language.localized(copy::configuration::PROCESS_NAME),
        ManualRuleKind::ProcessPath => language.localized(copy::configuration::PROCESS_PATH),
        ManualRuleKind::Final => {
            language.localized(copy::configuration::FALLBACK_FOR_TRAFFIC_NOT_MATCHED_ABOVE)
        }
    }
}

fn manual_rule_error_label(
    error: crate::manual_rule::ManualRuleError,
    language: Language,
) -> &'static str {
    use crate::manual_rule::ManualRuleError;
    match error {
        ManualRuleError::Empty => language.localized(copy::configuration::ENTER_A_MATCH_PARAMETER),
        ManualRuleError::InvalidDomain => {
            language.localized(copy::configuration::ENTER_A_PLAIN_DOMAIN_SUCH_AS_EXAMPLE_COM)
        }
        ManualRuleError::InvalidWildcard => {
            language.localized(copy::configuration::ENTER_A_DOMAIN_PATTERN_SUCH_AS_EXAMPLE_COM)
        }
        ManualRuleError::InvalidKeyword => language.localized(
            copy::configuration::THE_PARAMETER_CANNOT_CONTAIN_COMMAS_TABS_OR_LINE_BREAKS,
        ),
        ManualRuleError::InvalidIpv4Cidr => {
            language.localized(copy::configuration::ENTER_AN_IPV4_CIDR_SUCH_AS_192_168_0_1)
        }
        ManualRuleError::InvalidIpv6Cidr => {
            language.localized(copy::configuration::ENTER_AN_IPV6_CIDR_SUCH_AS_2001_4860_4860_8888)
        }
        ManualRuleError::InvalidGeoIp => {
            language.localized(copy::configuration::ENTER_A_TWO_LETTER_COUNTRY_CODE_SUCH_AS_US)
        }
        ManualRuleError::InvalidAsn => {
            language.localized(copy::configuration::ENTER_AN_ASN_NUMBER_SUCH_AS_6185)
        }
        ManualRuleError::InvalidDestinationPort => {
            language.localized(copy::configuration::ENTER_A_DESTINATION_PORT_BETWEEN_1_AND_65535)
        }
        ManualRuleError::InvalidProcessName => {
            language.localized(copy::configuration::ENTER_A_PROCESS_NAME_SUCH_AS_AGY)
        }
        ManualRuleError::InvalidProcessPath => language.localized(
            copy::configuration::ENTER_A_FULL_PROCESS_PATH_SUCH_AS_APPLICATIONS_EXAMPLE_APP,
        ),
        ManualRuleError::InvalidPolicy => {
            language.localized(copy::configuration::CHOOSE_AN_EXISTING_POLICY_GROUP)
        }
        ManualRuleError::UnsupportedByKernel => language.localized(
            copy::configuration::THIS_RULE_TYPE_CANNOT_BE_MATCHED_EXACTLY_BY_THE_CURRENT,
        ),
        ManualRuleError::Duplicate => {
            language.localized(copy::configuration::THIS_MANUAL_RULE_ALREADY_EXISTS)
        }
        ManualRuleError::DuplicateCondition => {
            language.localized(copy::configuration::THE_SAME_CONDITION_APPEARS_MORE_THAN_ONCE)
        }
        ManualRuleError::TooManyConditions => {
            language.localized(copy::configuration::A_RULE_CAN_CONTAIN_AT_MOST_FOUR_CONDITIONS)
        }
        ManualRuleError::FinalMustStandAlone => {
            language.localized(copy::configuration::FINAL_CANNOT_BE_COMBINED_WITH_ANOTHER_CONDITION)
        }
        ManualRuleError::FinalHasNoParameter => {
            language.localized(copy::configuration::FINAL_DOES_NOT_NEED_A_MATCH_PARAMETER)
        }
        ManualRuleError::FinalAlreadyExists => {
            language.localized(copy::configuration::ONLY_ONE_FINAL_RULE_CAN_BE_CONFIGURED)
        }
        ManualRuleError::FinalOnlyInManualList => {
            language.localized(copy::configuration::FINAL_IS_ONLY_AVAILABLE_IN_THE_MANUAL_RULE_LIST)
        }
    }
}

fn source_kind_label(kind: SourceKind, language: Language) -> &'static str {
    match kind {
        SourceKind::HttpSubscription => language.localized(copy::common::HTTP_SUBSCRIPTION),
        SourceKind::HttpsSubscription => language.localized(copy::common::HTTPS_SUBSCRIPTION),
        SourceKind::SingleNode => language.localized(copy::configuration::SINGLE_NODE),
    }
}

fn source_update_label(
    last_successful_update_unix_secs: u64,
    now_unix_secs: u64,
    language: Language,
) -> String {
    if last_successful_update_unix_secs == 0 {
        return language
            .localized(copy::configuration::NEVER_UPDATED)
            .to_owned();
    }
    let elapsed = now_unix_secs.saturating_sub(last_successful_update_unix_secs);
    match elapsed {
        0..=59 => language
            .localized(copy::configuration::UPDATED_JUST_NOW)
            .to_owned(),
        60..=3_599 => {
            let minutes = elapsed / 60;
            copy::configuration::updated_minutes_ago(language, minutes)
        }
        3_600..=86_399 => {
            let hours = elapsed / 3_600;
            copy::configuration::updated_hours_ago(language, hours)
        }
        _ => {
            let days = elapsed / 86_400;
            copy::configuration::updated_days_ago(language, days)
        }
    }
}

fn rule_source_expansion_key(source_id: &str) -> String {
    format!("routing-rule-source:{source_id}")
}

fn refresh_interval_label(
    interval: RemoteSourceRefreshInterval,
    language: Language,
) -> &'static str {
    match interval {
        RemoteSourceRefreshInterval::Manual => language.localized(copy::configuration::MANUAL),
        RemoteSourceRefreshInterval::Hourly => {
            language.localized(copy::configuration::EVERY_1_HOUR)
        }
        RemoteSourceRefreshInterval::SixHours => {
            language.localized(copy::configuration::EVERY_6_HOURS)
        }
        RemoteSourceRefreshInterval::TwelveHours => {
            language.localized(copy::configuration::EVERY_12_HOURS)
        }
        RemoteSourceRefreshInterval::Daily => language.localized(copy::configuration::DAILY),
    }
}

fn language_preference_label(preference: LanguagePreference, language: Language) -> &'static str {
    match preference {
        LanguagePreference::FollowSystem => language.localized(copy::configuration::FOLLOW_SYSTEM),
        LanguagePreference::English => "English",
        LanguagePreference::SimplifiedChinese => "中文",
    }
}

fn configuration_section_label(section: ConfigurationSection, language: Language) -> &'static str {
    match section {
        ConfigurationSection::General => language.localized(copy::configuration::GENERAL),
        ConfigurationSection::Runtime => language.localized(copy::configuration::RUNTIME),
        ConfigurationSection::Tailscale => language.localized(copy::configuration::TAILSCALE_TITLE),
        ConfigurationSection::ProxySources => {
            language.localized(copy::configuration::PROXY_SOURCES)
        }
        ConfigurationSection::RuleSources => language.localized(copy::configuration::RULE_SOURCES),
        ConfigurationSection::Updates => language.localized(copy::app_update::ABOUT_AND_UPDATES),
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

#[cfg(test)]
mod tests {
    use manis_core::NodeWorkspaceState;

    use super::{
        ConfigurationSection, Language, MANUAL_RULES_EXPANSION_KEY, ManualRuleKeyboardAction,
        manual_rule_keyboard_action_for, rule_group_is_open, rule_source_expansion_key,
        source_update_label,
    };

    #[gpui::test]
    fn rule_group_secondary_click_does_not_focus_expand_or_edit(cx: &mut gpui::TestAppContext) {
        use crate::manual_rule::{ManualRule, ManualRuleKind};
        use gpui::{AppContext as _, MouseButton, MouseDownEvent, MouseUpEvent};
        cx.update(crate::init);
        let mut app = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| {
                let mut app = super::ManisApp::with_fixture_controller("http://127.0.0.1:1");
                app.primary_workspace = manis_core::PrimaryWorkspace::RoutingRules;
                app.topology.rules_view = crate::app::WorkspaceViewMode::List;
                app.manual_rules =
                    vec![ManualRule::parse(ManualRuleKind::Host, "example.com", "DIRECT").unwrap()];
                app.node_workspace.toggle_group(MANUAL_RULES_EXPANSION_KEY);
                app
            });
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.unwrap();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let bounds = cx
            .debug_bounds("rule-group-toggle-routing-manual-rules")
            .unwrap();
        let initial_focus = cx.update(|window, cx| window.focused(cx));
        for button in [MouseButton::Right, MouseButton::Middle] {
            cx.simulate_event(MouseDownEvent {
                button,
                position: bounds.center(),
                ..Default::default()
            });
            cx.simulate_event(MouseUpEvent {
                button,
                position: bounds.center(),
                ..Default::default()
            });
        }
        cx.update(|window, cx| assert_eq!(window.focused(cx), initial_focus));
        app.read_with(cx, |app, _| {
            assert!(
                app.node_workspace
                    .is_group_collapsed(MANUAL_RULES_EXPANSION_KEY)
            );
            assert!(!app.manual_rule_editor.state.is_open());
        });
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        app.read_with(cx, |app, _| {
            assert!(
                !app.node_workspace
                    .is_group_collapsed(MANUAL_RULES_EXPANSION_KEY)
            );
        });
    }

    #[gpui::test]
    fn a_local_rule_group_renders_its_own_header_controls_and_rules(cx: &mut gpui::TestAppContext) {
        use crate::manual_rule::{ManualRule, ManualRuleKind};
        use gpui::AppContext as _;
        cx.update(crate::init);
        let mut app = None;
        let group = crate::mihomo::LocalRoutingRuleGroup {
            id: "local-rule-test".to_owned(),
            name: "Streaming".to_owned(),
            target_policy: manis_profile::Name::parse("DIRECT").expect("target"),
            enabled: true,
            rules: vec![
                ManualRule::parse(ManualRuleKind::HostSuffix, "stream.example", "DIRECT")
                    .expect("rule"),
            ],
        };
        let (_, cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| {
                let mut app = super::ManisApp::with_fixture_controller("http://127.0.0.1:1");
                app.primary_workspace = manis_core::PrimaryWorkspace::RoutingRules;
                app.topology.rules_view = crate::app::WorkspaceViewMode::List;
                app.local_rule_groups = vec![group];
                app
            });
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.unwrap();
        cx.update(|window, cx| window.draw(cx).clear(cx));

        for selector in [
            "rule-group-toggle-routing-rule-source:local-rule-test",
            "drag-rule-group-local-rule-test",
            "local-rule-group-enabled-local-rule-test",
            "local-rule-group-edit-0",
            "local-rule-group-remove-0",
            "local-routing-rule-0-0",
            "local-rule-group-add-rule-0",
        ] {
            assert!(cx.debug_bounds(selector).is_some(), "{selector}");
        }
        app.read_with(cx, |app, _| {
            assert!(
                !app.node_workspace
                    .is_group_collapsed("routing-rule-source:local-rule-test")
            );
        });
    }

    #[test]
    fn configuration_starts_at_the_first_directory_section() {
        assert_eq!(
            ConfigurationSection::default(),
            ConfigurationSection::ALL[0]
        );
    }

    #[test]
    fn rule_source_rename_saves_offline_and_survives_restart() {
        let store =
            std::env::temp_dir().join(format!("manis-rule-source-rename-{}", std::process::id()));
        let url = "https://127.0.0.1:1/rules.list";
        let source = crate::mihomo::save_qx_rule_source_in(
            &store,
            url,
            "DIRECT",
            "DOMAIN-SUFFIX,example.com,DIRECT\n",
        )
        .expect("save source fixture")
        .into_source();
        let app = super::ManisApp::with_fixture_controller_and_subscription_store(
            "http://127.0.0.1:1",
            store.clone(),
        );
        let outcome = super::save_qx_rule_source(
            &app.runtime,
            &store,
            &super::QxRuleSaveRequest {
                url: url.to_owned(),
                name: "  工作规则  ".to_owned(),
                target: "DIRECT".to_owned(),
                editing_id: Some(source.id.clone()),
                refresh_interval: source.refresh_interval,
            },
        )
        .unwrap_or_else(|_| {
            panic!("renaming cached rules must not access the closed network port")
        });
        let super::ImportQxRuleSuccess::Imported { stored, .. } = outcome else {
            panic!("rename must save successfully");
        };
        assert_eq!(stored.name.as_deref(), Some("工作规则"));
        assert_eq!(stored.id, source.id);
        assert_eq!(stored.content, source.content);
        assert_eq!(
            stored.last_successful_update_unix_secs,
            source.last_successful_update_unix_secs
        );
        let restored = super::ManisApp::with_fixture_controller_and_subscription_store(
            "http://127.0.0.1:1",
            store.clone(),
        );
        assert_eq!(restored.rule_sources.sources, vec![stored.clone()]);
        assert_eq!(
            super::ManisApp::qx_rule_source_name(&stored, 0, Language::SimplifiedChinese),
            "工作规则"
        );
        std::fs::remove_dir_all(store).expect("remove fixture");
    }

    #[gpui::test]
    fn rule_source_name_editor_prefills_and_discards_unsaved_changes(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::AppContext as _;
        let store =
            std::env::temp_dir().join(format!("manis-rule-name-editor-{}", std::process::id()));
        let source = crate::mihomo::save_qx_rule_source_in(
            &store,
            "https://127.0.0.1:1/rules.list",
            "DIRECT",
            "DOMAIN,example.com,DIRECT\n",
        )
        .expect("save fixture")
        .into_source();
        crate::mihomo::update_qx_rule_source_name_in(&store, &source.id, "我的规则")
            .expect("name fixture");
        cx.update(crate::init);
        let mut app = None;
        let (_, window_cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| {
                super::ManisApp::with_fixture_controller_and_subscription_store(
                    "http://127.0.0.1:1",
                    store.clone(),
                )
            });
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.expect("fixture app");
        window_cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            app.update(cx, |app, cx| {
                app.open_qx_rule_editor(source.id.clone(), cx);
                let name = app.inputs.qx_rule_name.clone().expect("name input");
                assert_eq!(name.read(cx).value(), "我的规则");
                name.update(cx, |input, cx| {
                    input.set_value_without_event("未保存名称", cx);
                });
                app.close_qx_rule_editor(cx);
                app.open_qx_rule_editor(source.id.clone(), cx);
                assert_eq!(name.read(cx).value(), "我的规则");
                app.open_new_qx_rule_editor(cx);
                assert_eq!(name.read(cx).value(), "");
                assert_eq!(
                    app.rule_sources.sources[0].name.as_deref(),
                    Some("我的规则")
                );
            });
        });
        std::fs::remove_dir_all(store).expect("remove fixture");
    }

    #[test]
    fn configuration_directory_follows_variable_height_sections_in_both_directions() {
        use super::settings::navigation::configuration_section_at_scroll;
        use gpui::px;

        let tops = [120.0, 480.0, 720.0, 960.0, 1_450.0, 1_900.0].map(px);
        for (offset, expected) in [
            (120.0, ConfigurationSection::General),
            (478.0, ConfigurationSection::General),
            (480.0, ConfigurationSection::Runtime),
            (720.0, ConfigurationSection::Tailscale),
            (1_200.0, ConfigurationSection::ProxySources),
            (1_500.0, ConfigurationSection::RuleSources),
            (1_900.0, ConfigurationSection::Updates),
            (500.0, ConfigurationSection::Runtime),
            (120.0, ConfigurationSection::General),
        ] {
            assert_eq!(
                configuration_section_at_scroll(&tops, px(offset), false),
                expected
            );
        }
        assert_eq!(
            configuration_section_at_scroll(&tops, px(1_600.0), true),
            ConfigurationSection::Updates,
            "the last short section is active when the viewport reaches the bottom",
        );
    }

    #[gpui::test]
    fn configuration_renders_one_scroll_document_and_directory_jumps_to_sections(
        cx: &mut gpui::TestAppContext,
    ) {
        use super::ManisApp;
        use gpui::{AppContext as _, ScrollDelta, ScrollEvent, point, px};
        use manis_core::PrimaryWorkspace;

        cx.update(crate::init);
        let mut app = None;
        let (_, window_cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| ManisApp::with_fixture_controller("http://127.0.0.1:9090"));
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.expect("fixture app");
        window_cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                assert_eq!(app.primary_workspace, PrimaryWorkspace::Nodes);
                app.primary_workspace = PrimaryWorkspace::Configuration;
                // Expand both collapsible source cards so the 5-section document overflows the
                // default test viewport and exercises directory jumping + wheel scrolling.
                app.expand_settings_disclosure(
                    super::settings::SettingsDisclosureSection::ProxySources,
                );
                app.expand_settings_disclosure(
                    super::settings::SettingsDisclosureSection::RuleSources,
                );
                cx.notify();
            });
            window.draw(cx).clear(cx);
            app.read_with(cx, |app, _| {
                assert_eq!(app.configuration_section, ConfigurationSection::General);
                assert_eq!(
                    app.scrolls.configuration.children_count(),
                    ConfigurationSection::ALL.len()
                );
                assert_eq!(app.scrolls.configuration.offset().y, px(0.0));
            });

            app.update(cx, |app, cx| {
                app.scroll_to_configuration_section(ConfigurationSection::Tailscale, cx);
            });
            window.draw(cx).clear(cx);
            app.read_with(cx, |app, _| {
                assert_eq!(app.configuration_section, ConfigurationSection::Tailscale);
            });

            app.update(cx, |app, cx| {
                app.scroll_to_configuration_section(ConfigurationSection::Runtime, cx);
            });
            window.draw(cx).clear(cx);
            app.read_with(cx, |app, _| {
                let scroll = &app.scrolls.configuration;
                let runtime = scroll.bounds_for_item(1).expect("runtime anchor");
                let target_scroll =
                    (runtime.top() - scroll.bounds().top()).min(scroll.max_offset().y);
                assert!(
                    target_scroll > px(0.0),
                    "expected configuration document to scroll toward Runtime (max_offset {:?})",
                    scroll.max_offset().y,
                );
                assert!(
                    (scroll.offset().y + target_scroll).abs() <= px(1.0),
                    "scroll offset {:?} did not reach expected target -{:?} (max_offset {:?})",
                    scroll.offset().y,
                    target_scroll,
                    scroll.max_offset().y,
                );
            });

            app.update(cx, |app, cx| {
                app.scrolls
                    .configuration
                    .set_offset(point(px(0.0), -app.scrolls.configuration.max_offset().y));
                app.sync_configuration_directory(cx);
                assert_eq!(app.configuration_section, ConfigurationSection::Updates);
                app.scroll_to_configuration_section(ConfigurationSection::General, cx);
            });
            window.draw(cx).clear(cx);
            app.read_with(cx, |app, _| {
                assert_eq!(app.scrolls.configuration.offset().y, px(0.0));
                assert_eq!(
                    app.scrolls.configuration.children_count(),
                    ConfigurationSection::ALL.len()
                );
            });
        });

        let position = window_cx.update(|_, cx| {
            app.read_with(cx, |app, _| app.scrolls.configuration.bounds().center())
        });
        for (delta, expected) in [
            (-10_000.0, ConfigurationSection::Updates),
            (10_000.0, ConfigurationSection::General),
        ] {
            window_cx.simulate_event(ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.0), px(delta))),
                ..Default::default()
            });
            window_cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                app.read_with(cx, |app, _| assert_eq!(app.configuration_section, expected));
            });
        }
    }

    #[gpui::test]
    fn configuration_wheel_at_bottom_does_not_jitter_or_jump_to_general(
        cx: &mut gpui::TestAppContext,
    ) {
        use super::ManisApp;
        use gpui::{AppContext as _, Modifiers, ScrollDelta, ScrollEvent, point, px};
        use manis_core::PrimaryWorkspace;

        cx.update(crate::init);
        let mut app = None;
        let (_, window_cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| {
                let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:9090");
                app.primary_workspace = PrimaryWorkspace::Configuration;
                app
            });
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.expect("fixture app");
        window_cx.update(|window, cx| window.draw(cx).clear(cx));

        // Scroll to the bottom of the collapsed Settings document (General's bottom card is still
        // near the top of the viewport, so any upward jitter off `-max_offset` would flip the
        // directory highlight back to General).
        let (position, max_y) = window_cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                let max_y = app.scrolls.configuration.max_offset().y;
                assert!(max_y > px(0.0), "collapsed settings page should overflow");
                app.scrolls.configuration.set_offset(point(px(0.0), -max_y));
                app.sync_configuration_directory(cx);
                assert_eq!(app.configuration_section, ConfigurationSection::Updates);
            });
            window.draw(cx).clear(cx);
            app.read_with(cx, |app, _| {
                (
                    app.scrolls.configuration.bounds().center(),
                    app.scrolls.configuration.max_offset().y,
                )
            })
        });
        window_cx.simulate_mouse_move(position, None, Modifiers::none());

        // Repeatedly scrolling further down with both discrete wheel lines and smooth pixel
        // deltas must keep the scroll offset clamped at `-max_y` and keep Updates selected.
        for _ in 0..5 {
            window_cx.simulate_event(ScrollEvent {
                position,
                delta: ScrollDelta::Lines(point(0.0, -3.0)),
                ..Default::default()
            });
            window_cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                app.read_with(cx, |app, _| {
                    assert_eq!(app.scrolls.configuration.offset().y, -max_y);
                    assert_eq!(app.configuration_section, ConfigurationSection::Updates);
                });
            });
        }
        for _ in 0..5 {
            window_cx.simulate_event(ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.0), px(-30.0))),
                ..Default::default()
            });
            window_cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                app.read_with(cx, |app, _| {
                    assert_eq!(app.scrolls.configuration.offset().y, -max_y);
                    assert_eq!(app.configuration_section, ConfigurationSection::Updates);
                });
            });
        }
    }

    #[test]
    fn app_update_checks_only_announce_new_versions_and_keep_known_releases() {
        use crate::app::{AppUpdateState, ManisApp};
        use crate::app_update::{AppUpdateError, AvailableUpdate};
        let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:9090");
        let available = AvailableUpdate {
            version: "0.2.0".to_owned(),
        };
        app.finish_app_update_check(Ok(Some(available.clone())), AppUpdateState::Idle);
        assert_eq!(
            app.updates.app,
            AppUpdateState::Available(available.clone())
        );
        assert!(app.status.contains("0.2.0"));
        app.status = "unrelated status".to_owned();
        app.finish_app_update_check(Ok(Some(available.clone())), app.updates.app.clone());
        assert_eq!(app.status, "unrelated status");
        app.finish_app_update_check(
            Err(AppUpdateError::NetworkUnavailable),
            app.updates.app.clone(),
        );
        assert_eq!(app.updates.app, AppUpdateState::Available(available));
        app.updates.app = AppUpdateState::Checking;
        assert!(
            !app.configuration_mutation_busy(),
            "read-only checks must not block configuration editing"
        );
        app.finish_app_update_check(Ok(None), AppUpdateState::Checking);
        assert_eq!(app.updates.app, AppUpdateState::Current);
    }

    #[gpui::test]
    fn app_update_link_stays_available_without_shifting_the_panel(cx: &mut gpui::TestAppContext) {
        use crate::app::{AppUpdateState, ManisApp};
        use crate::app_update::{self, AppUpdateError, AvailableUpdate};
        use gpui::{AppContext as _, Modifiers};
        use manis_core::PrimaryWorkspace;
        cx.update(crate::init);
        let mut app = None;
        let (_, window_cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| ManisApp::with_fixture_controller("http://127.0.0.1:9090"));
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.expect("fixture app");
        let mut expected_height = None;
        for state in [
            AppUpdateState::Idle,
            AppUpdateState::Checking,
            AppUpdateState::Current,
            AppUpdateState::Available(AvailableUpdate {
                version: "0.2.0".to_owned(),
            }),
            AppUpdateState::Failed(AppUpdateError::NetworkUnavailable),
        ] {
            window_cx.update(|window, cx| {
                app.update(cx, |app, cx| {
                    app.primary_workspace = PrimaryWorkspace::Configuration;
                    app.updates.app = state.clone();
                    app.scroll_to_configuration_section(ConfigurationSection::Updates, cx);
                });
                window.draw(cx).clear(cx);
            });
            let panel = window_cx
                .debug_bounds("app-update-panel")
                .expect("update panel renders");
            assert_eq!(
                *expected_height.get_or_insert(panel.size.height),
                panel.size.height
            );
            assert!(
                window_cx.debug_bounds("app-update-check").is_some(),
                "inline refresh button renders next to version"
            );
            let button = window_cx
                .debug_bounds("app-update-github")
                .expect("GitHub action renders");
            window_cx.update(|_, cx| cx.open_url("https://example.invalid/reset"));
            window_cx.simulate_click(button.center(), Modifiers::none());
            assert_eq!(
                window_cx.opened_url().as_deref(),
                Some(app_update::REPOSITORY_URL)
            );
            window_cx.update(|_, cx| {
                app.read_with(cx, |app, _| assert_eq!(app.updates.app, state));
            });
        }
    }

    #[gpui::test]
    fn source_settings_start_collapsed_and_toggle_on_click_or_navigation(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::app::ManisApp;
        use gpui::{AppContext as _, Modifiers};
        use manis_core::PrimaryWorkspace;

        cx.update(crate::init);
        let mut app = None;
        let (_, window_cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| {
                let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:9090");
                app.primary_workspace = PrimaryWorkspace::Configuration;
                app
            });
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.expect("fixture app");

        // Both proxy sources and rule sources start collapsed by default.
        window_cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            window_cx
                .debug_bounds("configuration-source-body")
                .is_none()
        );
        assert!(
            window_cx
                .debug_bounds("configuration-rule-sources-body")
                .is_none()
        );

        // Scrolling down keeps both collapsed; clicking ProxySources expands it in place.
        window_cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                let max_y = app.scrolls.configuration.max_offset().y;
                app.scrolls
                    .configuration
                    .set_offset(gpui::point(gpui::px(0.0), -max_y));
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        assert!(
            window_cx
                .debug_bounds("configuration-source-body")
                .is_none()
        );
        let proxy_toggle = window_cx
            .debug_bounds("settings-disclosure-proxy-sources")
            .expect("collapsed proxy sources disclosure row renders");
        window_cx.simulate_click(proxy_toggle.center(), Modifiers::none());
        window_cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            window_cx
                .debug_bounds("configuration-source-body")
                .is_some()
        );

        // Clicking "+ Add source" inside the expanded header opens the editor without collapsing.
        if let Some(add_button) = window_cx.debug_bounds("configuration-add-proxy-source") {
            window_cx.simulate_click(add_button.center(), Modifiers::none());
            window_cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                assert!(gpui_component::WindowExt::has_active_dialog(window, cx));
                gpui_component::WindowExt::close_dialog(window, cx);
                window.draw(cx).clear(cx);
            });
            assert!(
                window_cx
                    .debug_bounds("configuration-source-body")
                    .is_some()
            );
        }

        // Second header click collapses ProxySources again.
        let proxy_toggle = window_cx
            .debug_bounds("settings-disclosure-proxy-sources")
            .expect("expanded proxy sources disclosure row stays visible");
        window_cx.simulate_click(proxy_toggle.center(), Modifiers::none());
        window_cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            window_cx
                .debug_bounds("configuration-source-body")
                .is_none()
        );

        // Sidebar jump to RuleSources expands it; clicking its header collapses it back.
        window_cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.scroll_to_configuration_section(ConfigurationSection::RuleSources, cx);
            });
            window.draw(cx).clear(cx);
        });
        assert!(
            window_cx
                .debug_bounds("configuration-rule-sources-body")
                .is_some()
        );
        let rule_toggle = window_cx
            .debug_bounds("settings-disclosure-rule-sources")
            .expect("rule sources disclosure header renders");
        window_cx.simulate_click(rule_toggle.center(), Modifiers::none());
        window_cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            window_cx
                .debug_bounds("configuration-rule-sources-body")
                .is_none()
        );
    }

    #[gpui::test]
    fn tailscale_settings_start_collapsed_and_toggle_on_click_or_navigation(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::app::ManisApp;
        use gpui::{AppContext as _, Modifiers};
        use manis_core::PrimaryWorkspace;

        cx.update(crate::init);
        let mut app = None;
        let (_, window_cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| {
                let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:9090");
                app.primary_workspace = PrimaryWorkspace::Configuration;
                app
            });
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.expect("fixture app");

        // Tailscale starts collapsed by default.
        window_cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            window_cx
                .debug_bounds("configuration-tailscale-body")
                .is_none()
        );

        // Sidebar jump to Tailscale expands it; clicking its header collapses and re-expands it.
        window_cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.scroll_to_configuration_section(ConfigurationSection::Tailscale, cx);
            });
            window.draw(cx).clear(cx);
        });
        assert!(
            window_cx
                .debug_bounds("configuration-tailscale-body")
                .is_some()
        );
        let tailscale_toggle = window_cx
            .debug_bounds("settings-disclosure-tailscale")
            .expect("tailscale disclosure header renders");
        window_cx.simulate_click(tailscale_toggle.center(), Modifiers::none());
        window_cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            window_cx
                .debug_bounds("configuration-tailscale-body")
                .is_none()
        );
        let tailscale_toggle = window_cx
            .debug_bounds("settings-disclosure-tailscale")
            .expect("collapsed tailscale disclosure header stays visible");
        window_cx.simulate_click(tailscale_toggle.center(), Modifiers::none());
        window_cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            window_cx
                .debug_bounds("configuration-tailscale-body")
                .is_some()
        );
    }

    #[gpui::test]
    fn header_update_controls_track_available_downloading_ready_and_dismiss(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::app::{AppUpdateState, ManisApp};
        use crate::app_update::{AvailableUpdate, DownloadProgress};
        use gpui::{AppContext as _, Modifiers};
        cx.update(crate::init);
        let mut app = None;
        let (_, window_cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| ManisApp::with_fixture_controller("http://127.0.0.1:9090"));
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        let app = app.expect("fixture app");
        let update = AvailableUpdate {
            version: "0.2.0".to_owned(),
        };

        // Idle: no update check icon or pill appears in the top command bar.
        window_cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(window_cx.debug_bounds("header-update-check").is_none());
        assert!(window_cx.debug_bounds("header-update-action").is_none());
        assert!(window_cx.debug_bounds("header-update-progress").is_none());

        // Available: shows the primary update pill with dismiss badge; dismissing hides only the pill.
        window_cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.updates.app = AppUpdateState::Available(update.clone());
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        assert!(window_cx.debug_bounds("header-update-action").is_some());
        let dismiss = window_cx
            .debug_bounds("header-update-dismiss")
            .expect("dismiss badge renders on available pill");
        window_cx.simulate_click(dismiss.center(), Modifiers::none());
        window_cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(window_cx.debug_bounds("header-update-action").is_none());
        window_cx.update(|_, cx| {
            app.read_with(cx, |app, _| {
                assert_eq!(app.updates.app, AppUpdateState::Available(update.clone()));
            });
        });

        // Downloading: shows the soft progress pill with live percent + speed and no dismiss badge.
        window_cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.updates.app = AppUpdateState::Downloading {
                    update: update.clone(),
                    progress: DownloadProgress {
                        downloaded_bytes: 800_000,
                        total_bytes: Some(10_000_000),
                        bytes_per_second: 2_306_867,
                    },
                };
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        assert!(window_cx.debug_bounds("header-update-progress").is_some());
        assert!(window_cx.debug_bounds("header-update-dismiss").is_none());

        // Ready: clears dismissal and shows the install pill again.
        window_cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.updates.dismissed_app_version = None;
                app.updates.app = AppUpdateState::Ready {
                    update: update.clone(),
                    package: std::path::PathBuf::from("/tmp/Manis-0.2.0.zip"),
                };
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        assert!(window_cx.debug_bounds("header-update-action").is_some());
        assert!(window_cx.debug_bounds("header-update-dismiss").is_some());
        assert!(window_cx.debug_bounds("header-update-progress").is_none());
    }

    #[test]
    fn download_progress_pill_formats_percent_and_speed() {
        use crate::app_update::DownloadProgress;
        use crate::localization::{Language, copy};

        let progress = DownloadProgress {
            downloaded_bytes: 800_000,
            total_bytes: Some(10_000_000),
            bytes_per_second: 2_306_867,
        };
        assert_eq!(
            copy::app_update::downloading_progress_pill(Language::SimplifiedChinese, progress),
            "正在下载... 8% · 2.2 MB/s"
        );
        assert_eq!(
            copy::app_update::downloading_progress_pill(Language::English, progress),
            "Downloading... 8% · 2.2 MB/s"
        );

        let unknown_total = DownloadProgress {
            downloaded_bytes: 1_572_864,
            total_bytes: None,
            bytes_per_second: 512 * 1024,
        };
        assert_eq!(
            copy::app_update::downloading_progress_pill(Language::SimplifiedChinese, unknown_total,),
            "正在下载... 1.5 MB · 512 KB/s"
        );
    }

    #[test]
    fn remote_rule_sources_start_open_and_remember_collapse() {
        let mut workspace = NodeWorkspaceState::default();
        let key = rule_source_expansion_key("qx-rule-deadbeef");

        assert!(!workspace.is_group_collapsed(&key));
        assert!(rule_group_is_open(&workspace, &key));
        workspace.toggle_group(&key);
        assert!(workspace.is_group_collapsed(&key));
        assert!(!rule_group_is_open(&workspace, &key));
        assert_eq!(key, "routing-rule-source:qx-rule-deadbeef");
    }

    #[test]
    fn manual_rules_use_the_same_collapsible_group_state() {
        let mut workspace = NodeWorkspaceState::default();

        assert!(!workspace.is_group_collapsed(MANUAL_RULES_EXPANSION_KEY));
        assert!(rule_group_is_open(&workspace, MANUAL_RULES_EXPANSION_KEY));
        workspace.toggle_group(MANUAL_RULES_EXPANSION_KEY);
        assert!(workspace.is_group_collapsed(MANUAL_RULES_EXPANSION_KEY));
        assert!(!rule_group_is_open(&workspace, MANUAL_RULES_EXPANSION_KEY));
    }

    #[test]
    fn manual_rule_rows_expose_keyboard_edit_toggle_and_delete_actions() {
        assert_eq!(
            manual_rule_keyboard_action_for("enter", false, false),
            Some(ManualRuleKeyboardAction::Edit)
        );
        assert_eq!(
            manual_rule_keyboard_action_for("space", false, false),
            Some(ManualRuleKeyboardAction::Toggle)
        );
        assert_eq!(
            manual_rule_keyboard_action_for("delete", false, false),
            Some(ManualRuleKeyboardAction::Delete)
        );
        assert_eq!(manual_rule_keyboard_action_for("enter", true, false), None);
        assert_eq!(manual_rule_keyboard_action_for("delete", false, true), None);
    }

    #[test]
    fn source_update_time_is_compact_and_handles_clock_rollback() {
        assert_eq!(
            source_update_label(0, 10_000, Language::SimplifiedChinese),
            "从未更新"
        );
        assert_eq!(
            source_update_label(9_980, 10_000, Language::SimplifiedChinese),
            "刚刚更新"
        );
        assert_eq!(
            source_update_label(6_400, 10_000, Language::SimplifiedChinese),
            "1 小时前更新"
        );
        assert_eq!(
            source_update_label(10_100, 10_000, Language::SimplifiedChinese),
            "刚刚更新"
        );
        assert_eq!(
            source_update_label(6_400, 10_000, Language::English),
            "Updated 1 hr ago"
        );
    }
}
