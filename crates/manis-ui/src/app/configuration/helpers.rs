use std::path::Path;

use gpui::{Div, KeyDownEvent, ParentElement, Styled, div, px};

use super::{
    ConfigurationSection, ImportQxRuleError, ImportQxRuleSuccess, QxRuleList, QxRuleSaveRequest,
    SourceRuntimeApply,
};
use crate::{
    localization::{Language, LanguagePreference, copy},
    mihomo::{self, RemoteSourceRefreshInterval},
    rule_source::download_qx_rule_document,
    subscription::SourceKind,
    theme::{Space, TextRole, Theme},
};

pub(super) fn save_qx_rule_source(
    runtime: &crate::app::KernelRuntime,
    store_dir: &Path,
    request: &QxRuleSaveRequest,
) -> crate::app::QxRuleImportResult {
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
    runtime: &crate::app::KernelRuntime,
    store_dir: &Path,
    id: &str,
    request: &QxRuleSaveRequest,
    content: &str,
    last_success: u64,
) -> crate::app::QxRuleImportResult {
    let transaction = crate::app::mutate_saved_sources(runtime, store_dir, |store_dir| {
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
        crate::app::SourceMutation::Committed {
            value: stored,
            apply,
        } => ImportQxRuleSuccess::Imported { stored, apply },
        crate::app::SourceMutation::RollbackAttempted {
            apply,
            rollback_error,
        } => ImportQxRuleSuccess::RolledBack {
            apply,
            rollback_error,
        },
    })
}

fn create_qx_rule_source(
    runtime: &crate::app::KernelRuntime,
    store_dir: &Path,
    url: &str,
    name: &str,
    target: &str,
    content: &str,
    refresh_interval: RemoteSourceRefreshInterval,
) -> crate::app::QxRuleImportResult {
    let transaction = crate::app::mutate_saved_sources(runtime, store_dir, |store_dir| {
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
        crate::app::SourceMutation::Committed {
            value: mihomo::SaveQxRuleSourceOutcome::Created(stored),
            apply,
        } => ImportQxRuleSuccess::Imported { stored, apply },
        crate::app::SourceMutation::Committed {
            value: mihomo::SaveQxRuleSourceOutcome::Existing(stored),
            ..
        } => ImportQxRuleSuccess::AlreadyExists { stored },
        crate::app::SourceMutation::RollbackAttempted {
            apply,
            rollback_error,
        } => ImportQxRuleSuccess::RolledBack {
            apply,
            rollback_error,
        },
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ManualRuleKeyboardAction {
    Edit,
    Toggle,
    Delete,
}

pub(super) fn manual_rule_keyboard_action(
    event: &KeyDownEvent,
) -> Option<ManualRuleKeyboardAction> {
    manual_rule_keyboard_action_for(
        event.keystroke.key.as_str(),
        event.keystroke.modifiers.modified(),
        event.is_held,
    )
}

pub(super) fn manual_rule_keyboard_action_for(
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

pub(super) fn rule_group_is_open(workspace: &manis_core::NodeWorkspaceState, key: &str) -> bool {
    !workspace.is_group_collapsed(key)
}

pub(super) fn field_label(label: impl Into<gpui::SharedString>, theme: Theme) -> Div {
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
pub(super) fn footer_feedback(text: impl Into<gpui::SharedString>, color: gpui::Rgba) -> Div {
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

pub(super) fn manual_rule_placeholder(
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

pub(super) fn manual_rule_kind_detail(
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

pub(super) fn manual_rule_error_label(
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

pub(super) fn source_kind_label(kind: SourceKind, language: Language) -> &'static str {
    match kind {
        SourceKind::HttpSubscription => language.localized(copy::common::HTTP_SUBSCRIPTION),
        SourceKind::HttpsSubscription => language.localized(copy::common::HTTPS_SUBSCRIPTION),
        SourceKind::SingleNode => language.localized(copy::configuration::SINGLE_NODE),
    }
}

pub(super) fn source_update_label(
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

pub(super) fn rule_source_expansion_key(source_id: &str) -> String {
    format!("routing-rule-source:{source_id}")
}

pub(super) fn refresh_interval_label(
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

pub(super) fn language_preference_label(
    preference: LanguagePreference,
    language: Language,
) -> &'static str {
    match preference {
        LanguagePreference::FollowSystem => language.localized(copy::configuration::FOLLOW_SYSTEM),
        LanguagePreference::English => "English",
        LanguagePreference::SimplifiedChinese => "中文",
    }
}

pub(super) fn configuration_section_label(
    section: ConfigurationSection,
    language: Language,
) -> &'static str {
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
