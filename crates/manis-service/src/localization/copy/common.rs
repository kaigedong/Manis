use crate::localization::{Language, LocalizedText};

pub const COLLAPSE: LocalizedText = LocalizedText::new("Collapse", "收起");
pub const DIRECT: LocalizedText = LocalizedText::new("Direct", "直连");
pub const EDIT_POLICY_GROUP: LocalizedText = LocalizedText::new("Edit policy group", "编辑策略组");
pub const EXPAND: LocalizedText = LocalizedText::new("Expand", "展开");
pub const FOR_EXAMPLE_HONG_KONG: LocalizedText =
    LocalizedText::new("For example: Hong Kong", "例如：Hong Kong");
pub const FOR_EXAMPLE_HONG_KONG_AUTO: LocalizedText =
    LocalizedText::new("For example: Hong Kong Auto", "例如：香港自动优选");
pub const FOR_EXAMPLE_MY_SUBSCRIPTION: LocalizedText =
    LocalizedText::new("For example: My subscription", "例如：我的订阅");
pub const HTTPS_SUBSCRIPTION: LocalizedText =
    LocalizedText::new("HTTPS subscription", "HTTPS 订阅");
pub const HTTP_SUBSCRIPTION: LocalizedText = LocalizedText::new("HTTP subscription", "HTTP 订阅");
pub const MANUAL_RULES: LocalizedText = LocalizedText::new("Manual rules", "手动规则");
pub const MIHOMO_DID_NOT_RETURN_A_RESULT: LocalizedText =
    LocalizedText::new("The core did not return a result", "内核未返回结果");
pub const OFF: LocalizedText = LocalizedText::new("Pause", "暂停");
pub const SAVED: LocalizedText = LocalizedText::new("Saved", "已保存");
pub const SYSTEM_PROXY: LocalizedText = LocalizedText::new("System proxy", "系统代理");
pub const TUN_PROXY: LocalizedText = LocalizedText::new("TUN proxy", "TUN 代理");

#[must_use]
pub fn numbered_rule_source(language: Language, index: usize) -> String {
    match language {
        Language::English => format!("Rule source {index}"),
        Language::SimplifiedChinese => format!("规则源 {index}"),
    }
}
