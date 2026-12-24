use crate::localization::Language;

/// The privacy notice beside the log toolbar. The record count lives in the command bar.
#[must_use]
pub fn summary(language: Language) -> String {
    language
        .select("Sensitive data hidden", "敏感信息已隐藏")
        .to_owned()
}

#[must_use]
pub fn pause_resume_label(language: Language, paused: bool, pending_while_paused: u64) -> String {
    match (language, paused, pending_while_paused) {
        (Language::SimplifiedChinese, false, _) => "暂停".to_owned(),
        (Language::SimplifiedChinese, true, 0) => "继续".to_owned(),
        (Language::SimplifiedChinese, true, n) => format!("继续 +{n}"),
        (Language::English, false, _) => "Pause".to_owned(),
        (Language::English, true, 0) => "Resume".to_owned(),
        (Language::English, true, n) => format!("Resume +{n}"),
    }
}

#[must_use]
pub const fn table_headers(
    language: Language,
) -> (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
) {
    match language {
        Language::SimplifiedChinese => ("时间", "级别", "目标 / 内容", "规则", "出口"),
        Language::English => ("TIME", "LEVEL", "TARGET / MESSAGE", "RULE", "EXIT"),
    }
}

#[must_use]
pub const fn traffic_detail_labels(
    language: Language,
) -> (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
) {
    match language {
        Language::SimplifiedChinese => ("来源", "完整进程", "目标", "命中规则", "出口路径"),
        Language::English => ("Source", "Process", "Target", "Rule", "Route"),
    }
}

#[must_use]
pub fn kernel_source_reference(language: Language, sequence: u64) -> String {
    match language {
        Language::SimplifiedChinese => format!("内核 · K#{sequence:04}"),
        Language::English => format!("Kernel · K#{sequence:04}"),
    }
}
