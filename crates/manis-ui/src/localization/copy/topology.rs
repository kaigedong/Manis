//! Localized copy for the policy-tree and routing-topology workspace views.

use crate::localization::{CountNoun, Language, LocalizedText};

// Shared topology badges and tooltips
pub(crate) const PINNED: LocalizedText = LocalizedText::new("Pinned", "已锁定");
pub(crate) const BADGE_SWITCH: LocalizedText = LocalizedText::new("Switch", "点击切换");
pub(crate) const DOUBLE_CLICK_TEST_LATENCY: LocalizedText =
    LocalizedText::new("Double-click name to test latency", "双击名称测速");
pub(crate) const DOUBLE_CLICK_TEST_LATENCY_AND_IP: LocalizedText = LocalizedText::new(
    "Double-click name to test latency & IP",
    "双击名称测速并检测 IP",
);

// Nodes tree (policy-to-nodes hierarchy)
pub(crate) const NO_EXIT: LocalizedText = LocalizedText::new("No exit", "无可用出口");
pub(crate) const PINNED_EDIT_MEMBERS_HINT: LocalizedText = LocalizedText::new(
    "Pinned · Hover right tiers to + / − members",
    "已锁定 · 悬停右侧层级可 + 添加或 − 移除成员",
);
pub(crate) const PINNED_SWITCH_EXIT_HINT: LocalizedText = LocalizedText::new(
    "Pinned · Click a highlighted group or node to switch",
    "已锁定 · 点击高亮策略组或节点即可切换出口",
);
pub(crate) const PINNED_AUTO_POLICY_HINT: LocalizedText = LocalizedText::new(
    "Pinned · Automatic policy (read-only)",
    "已锁定 · 自动策略（只读）",
);
pub(crate) const NODES_LEGEND_ACTIVE_EXIT: LocalizedText =
    LocalizedText::new("Active exit", "当前激活出口");
pub(crate) const NODES_LEGEND_GROUP_MEMBER: LocalizedText =
    LocalizedText::new("Group member", "策略组成员节点");
pub(crate) const BADGE_ACTIVE_EXIT: LocalizedText = LocalizedText::new("Active", "当前出口");
pub(crate) const BADGE_PARENT: LocalizedText = LocalizedText::new("Parent", "上级策略组");
pub(crate) const BADGE_CANDIDATE: LocalizedText = LocalizedText::new("Candidate", "候选成员");
pub(crate) const BADGE_ACTIVE_NODE: LocalizedText = LocalizedText::new("Active", "已激活");
pub(crate) const BADGE_STANDBY: LocalizedText = LocalizedText::new("Standby", "备用");
pub(crate) const BUILTIN_DIRECT_LABEL: LocalizedText = LocalizedText::new("Direct", "本地直连");
pub(crate) const BUILTIN_REJECT_LABEL: LocalizedText = LocalizedText::new("Reject", "拒绝连接");
pub(crate) const CONFIRM_ADD: LocalizedText = LocalizedText::new("Confirm add", "确认添加");
pub(crate) const CONFIRM_REMOVE: LocalizedText = LocalizedText::new("Confirm", "确认移除");

// Rules tree (rules-to-policy-to-exit flow)
pub(crate) const FINAL_FALLBACK_TITLE: LocalizedText =
    LocalizedText::new("FINAL · Default fallback", "FINAL · 默认兜底");
pub(crate) const FINAL_FALLBACK_SUBTITLE: LocalizedText = LocalizedText::new(
    "Traffic that matched no rule above",
    "未命中以上规则的其余流量",
);
pub(crate) const BUILTIN_STRATEGY: LocalizedText = LocalizedText::new("Built-in", "内置策略");
pub(crate) const GLOBAL_STRATEGY: LocalizedText = LocalizedText::new("Global", "全局出口");
pub(crate) const MANUAL_RULES_EXPANDED_HINT: LocalizedText = LocalizedText::new(
    "Manual rules expanded · showing manual wires only",
    "手动规则已展开 · 仅展示手动规则连线",
);
pub(crate) const PINNED_RULE_RETARGET_HINT: LocalizedText = LocalizedText::new(
    "Pinned · Click a policy group to switch target",
    "已锁定 · 点击右侧策略组切换目标",
);
pub(crate) const RULES_LEGEND_RULE_MATCH: LocalizedText =
    LocalizedText::new("Rule match", "规则命中");
pub(crate) const RULES_LEGEND_ACTIVE_EXIT: LocalizedText =
    LocalizedText::new("Active exit", "激活出口");
pub(crate) const DOUBLE_CLICK_TEST_TARGET_NODES: LocalizedText = LocalizedText::new(
    "Double-click name to test target nodes",
    "双击名称测速对应节点",
);
pub(crate) const PER_RULE_TARGETS: LocalizedText =
    LocalizedText::new("Per-rule targets", "独立分流组");
pub(crate) const DOUBLE_CLICK_TEST_TARGET_LATENCY: LocalizedText = LocalizedText::new(
    "Double-click name to test target latency",
    "双击名称测速对应节点",
);
pub(crate) const DIRECT_EXIT_DESCRIPTION: LocalizedText =
    LocalizedText::new("Bypass proxy directly", "跳过代理直连本地网络");
pub(crate) const REJECT_EXIT_DESCRIPTION: LocalizedText =
    LocalizedText::new("Drop matching traffic", "拒绝命中连接");
pub(crate) const BADGE_CURRENT_TARGET: LocalizedText = LocalizedText::new("Current", "当前目标");
pub(crate) const DIRECT_EXIT_TITLE: LocalizedText =
    LocalizedText::new("Direct exit", "本地直连出口");
pub(crate) const REJECT_EXIT_TITLE: LocalizedText = LocalizedText::new("Reject", "拒绝出口");

#[must_use]
pub(crate) fn policy_groups_column(language: Language, col_number: usize, count: usize) -> String {
    match language {
        Language::English => format!("{col_number:02} · POLICY GROUPS ({count})"),
        Language::SimplifiedChinese => format!("{col_number:02} · 策略组（{count}）"),
    }
}

#[must_use]
pub(crate) fn composite_policies_column(
    language: Language,
    col_number: usize,
    count: usize,
) -> String {
    match language {
        Language::English => format!("{col_number:02} · COMPOSITE POLICIES ({count})"),
        Language::SimplifiedChinese => format!("{col_number:02} · 复合策略组（{count}）"),
    }
}

#[must_use]
pub(crate) fn all_nodes_column(language: Language, col_number: usize, count: usize) -> String {
    match language {
        Language::English => format!("{col_number:02} · ALL NODES ({count})"),
        Language::SimplifiedChinese => format!("{col_number:02} · 全部节点（{count}）"),
    }
}

#[must_use]
pub(crate) fn routing_rules_column(language: Language, count: usize) -> String {
    match language {
        Language::English => format!("01 · ROUTING RULES ({count})"),
        Language::SimplifiedChinese => format!("01 · 分流规则（{count}）"),
    }
}

#[must_use]
pub(crate) fn active_exits_column(language: Language, count: usize) -> String {
    match language {
        Language::English => format!("03 · ACTIVE EXITS ({count})"),
        Language::SimplifiedChinese => format!("03 · 当前激活出口（{count}）"),
    }
}

#[must_use]
pub(crate) fn confirm_add_member_banner(
    language: Language,
    target_label: &str,
    parent_policy_name: &str,
) -> String {
    match language {
        Language::English => format!("Confirm add “{target_label}” to “{parent_policy_name}”"),
        Language::SimplifiedChinese => {
            format!("二次确认：将「{target_label}」添加到「{parent_policy_name}」")
        }
    }
}

#[must_use]
pub(crate) fn confirm_remove_member_banner(
    language: Language,
    target_label: &str,
    parent_policy_name: &str,
) -> String {
    match language {
        Language::English => {
            format!("Confirm remove “{target_label}” from “{parent_policy_name}”")
        }
        Language::SimplifiedChinese => {
            format!("二次确认：从「{parent_policy_name}」移除「{target_label}」")
        }
    }
}

#[must_use]
pub(crate) fn in_policy_groups_count(language: Language, count: usize) -> String {
    match language {
        Language::English => format!("In {count} policy groups"),
        Language::SimplifiedChinese => format!("属于 {count} 个策略组"),
    }
}

#[must_use]
pub(crate) fn active_in_groups_count(language: Language, count: usize) -> String {
    match language {
        Language::English => format!("Active in {count}"),
        Language::SimplifiedChinese => format!("其中 {count} 组当前激活"),
    }
}

#[must_use]
pub(crate) fn all_sources_filter(language: Language, total_count: usize) -> String {
    match language {
        Language::English => format!("All ({total_count})"),
        Language::SimplifiedChinese => format!("全部 ({total_count})"),
    }
}

#[must_use]
pub(crate) fn policy_member_summary(
    language: Language,
    sub_groups: usize,
    leaf_nodes: usize,
) -> String {
    match (sub_groups, leaf_nodes) {
        (0, nodes) => language.count(CountNoun::Node, nodes),
        (groups, 0) => match language {
            Language::English => {
                if groups == 1 {
                    "1 group".to_owned()
                } else {
                    format!("{groups} groups")
                }
            }
            Language::SimplifiedChinese => format!("{groups} 个策略组"),
        },
        (groups, nodes) => match language {
            Language::English => format!("{groups} grp · {nodes} node"),
            Language::SimplifiedChinese => format!("{groups} 组 · {nodes} 节点"),
        },
    }
}

#[must_use]
pub(crate) fn remote_rule_source_subtitle(language: Language, count: usize) -> String {
    match language {
        Language::English => format!("Remote · {count} rules"),
        Language::SimplifiedChinese => format!("远程规则源 · {count} 条"),
    }
}

#[must_use]
pub(crate) fn local_rule_group_subtitle(language: Language, count: usize) -> String {
    match language {
        Language::English => format!("Local · {count} rules"),
        Language::SimplifiedChinese => format!("本地规则组 · {count} 条"),
    }
}

#[must_use]
pub(crate) fn upstream_rules_count(language: Language, count: usize) -> String {
    match language {
        Language::English => format!("{count} upstream rules"),
        Language::SimplifiedChinese => format!("{count} 条上游规则"),
    }
}

#[must_use]
pub(crate) fn exit_policy_groups_count(language: Language, count: usize) -> String {
    match language {
        Language::English => format!("{count} policy groups"),
        Language::SimplifiedChinese => format!("承接 {count} 个策略组"),
    }
}

#[must_use]
pub(crate) fn exit_active_rules_count(language: Language, count: usize) -> String {
    match language {
        Language::English => format!("{count} active rules"),
        Language::SimplifiedChinese => format!("影响 {count} 条生效规则"),
    }
}

#[must_use]
pub(crate) fn manual_group_expanded_subtitle(language: Language, count: usize) -> String {
    match language {
        Language::English => format!("{count} rules · showing manual wires only"),
        Language::SimplifiedChinese => format!("{count} 条独立规则 · 仅展示本组连线"),
    }
}

#[must_use]
pub(crate) fn manual_group_collapsed_subtitle(
    language: Language,
    total: usize,
    enabled: usize,
) -> String {
    match language {
        Language::English => format!("{total} rules ({enabled} active) · wires hidden"),
        Language::SimplifiedChinese => format!("{total} 条规则（{enabled} 生效）· 折叠不连线"),
    }
}

#[must_use]
pub(crate) fn active_exit_label(language: Language, exit: &str) -> String {
    match language {
        Language::English => format!("Active: {exit}"),
        Language::SimplifiedChinese => format!("激活：{exit}"),
    }
}

#[must_use]
pub(crate) fn serves_groups_count(language: Language, count: usize) -> String {
    match language {
        Language::English => format!("Serves {count} groups"),
        Language::SimplifiedChinese => format!("承接 {count} 个策略组"),
    }
}
