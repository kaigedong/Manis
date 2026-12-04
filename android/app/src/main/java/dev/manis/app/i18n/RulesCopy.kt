package dev.manis.app.i18n

/**
 * Bilingual copy for the Routing Rules workspace, rule editor, and rule group editor.
 */
object RulesCopy {
    val TITLE = LocalizedText("Routing Rules", "分流规则")
    val ACTION_REMOTE = LocalizedText("Remote", "远程")
    val ACTION_NEW_GROUP = LocalizedText("New Group", "新建组")
    val ACTION_APPLY = LocalizedText("Apply", "应用")
    val WORKSPACE_APPLIED = LocalizedText("Workspace applied", "已应用工作区")
    val PRIORITY_HINT = LocalizedText("Top-to-bottom priority", "自上而下依次匹配")

    val MANUAL_RULES = LocalizedText("Manual Rules", "手动规则")
    val GROUP_EMPTY = LocalizedText("No rules in this group yet.", "这个组还没有规则。")
    val MANUAL_EMPTY = LocalizedText("No manual rules yet.", "还没有手动规则。")
    val GROUP_SETTINGS = LocalizedText("Group Settings", "组设置")

    val RULES_PIPELINE_HELP = LocalizedText(
        "Matched top-to-bottom across local groups, remote rule sets, and manual rules, falling back to FINAL.",
        "从上到下依次匹配本地规则组、远程规则集与手动规则，未命中的流量落入底部 FINAL 兜底。",
    )
    val COMPILER_NOTICES = LocalizedText("Compiler Notices", "解析提示")

    val RULE_DELETED = LocalizedText("Rule deleted", "规则已删除")
    val RULE_SAVED = LocalizedText("Rule saved; tap Apply to activate", "规则已保存，点「应用」生效")
    val GROUP_DELETED = LocalizedText("Rule group deleted", "规则组已删除")
    val GROUP_SAVED = LocalizedText("Rule group saved", "规则组已保存，点「应用」生效")
    val REMOTE_SAVED_DOWNLOADING = LocalizedText("Saved, downloading rule list…", "已保存，正在下载规则集…")
    val REMOTE_UPDATED = LocalizedText("Remote rule source updated", "远程规则集已更新，点「应用」生效")

    val COLLAPSE = LocalizedText("Collapse", "收起")
    val EXPAND = LocalizedText("Expand", "展开")
    val DRAG_REORDER_DESC = LocalizedText(
        "Drag to reorder, or tap to open the reorder menu",
        "拖动排序，或点按打开排序菜单",
    )
    val MOVE_UP_PRIORITY = LocalizedText("Move up", "上移优先级")
    val MOVE_DOWN_PRIORITY = LocalizedText("Move down", "下移优先级")

    val NOT_DOWNLOADED_YET = LocalizedText("Not downloaded yet", "尚未下载缓存")
    val REFRESHING = LocalizedText("Refreshing…", "刷新中…")
    val REFRESH = LocalizedText("Refresh", "刷新")
    val EDIT_SOURCE = LocalizedText("Edit", "编辑源")
    val TAP_REFRESH_REMOTE = LocalizedText(
        "Tap Refresh to download this rule set.",
        "点击「刷新」下载此远程规则集内容。",
    )

    val FALLBACK_TITLE = LocalizedText("FINAL · Default Fallback", "FINAL · 默认兜底")
    val FALLBACK_SUBTITLE = LocalizedText(
        "Tap to change fallback policy for unmatched traffic",
        "点击切换未命中规则时的默认策略",
    )
    val FINAL_ALL_REMAINING = LocalizedText("All remaining traffic", "所有剩余流量")
    val ADD_RULE_ROW = LocalizedText("+ Add rule", "＋ 添加规则")
    val EMPTY_RULES_HINT = LocalizedText(
        "No rules yet. Add a DOMAIN-SUFFIX or IP-CIDR rule to get started.",
        "还没有规则。添加一条 DOMAIN-SUFFIX 或 IP-CIDR 规则即可开始。",
    )
    val ADD_RULE = LocalizedText("Add Rule", "添加规则")
    val EDIT_RULE = LocalizedText("Edit Rule", "编辑规则")
    val RULE_SUBTITLE = LocalizedText("Rules match from top to bottom", "规则按顺序匹配")
    val CLOSE = LocalizedText("Close", "关闭")
    val DELETE = LocalizedText("Delete", "删除")
    val CANCEL = LocalizedText("Cancel", "取消")
    val SAVE = LocalizedText("Save", "保存")
    val CANCEL_DELETE = LocalizedText("Keep", "取消删除")
    val CONFIRM_DELETE = LocalizedText("Delete", "确认删除")

    val ERROR_VALUE_REQUIRED = LocalizedText("Enter a match value", "请填写匹配内容")
    val ERROR_SINGLE_FINAL = LocalizedText("Only one enabled FINAL rule is allowed", "只能有一条启用的最终规则")
    val LABEL_RULE_GROUP = LocalizedText("Rule Group", "规则组")
    val LABEL_KIND = LocalizedText("Kind", "类型")
    val LABEL_MATCH = LocalizedText("Match", "匹配")
    val LABEL_POLICY = LocalizedText("Policy", "策略")

    val ERROR_GROUP_NAME_REQUIRED = LocalizedText("Enter a rule group name", "请填写规则组名称")
    val ERROR_GROUP_NAME_TAKEN = LocalizedText("A rule group with this name already exists", "已有同名规则组")
    val EDIT_GROUP_TITLE = LocalizedText("Edit Rule Group", "编辑规则组")
    val NEW_GROUP_TITLE = LocalizedText("New Rule Group", "新建规则组")
    val NEW_GROUP_SUBTITLE = LocalizedText(
        "All rules in a group share one target policy",
        "组内规则统一走同一个目标",
    )
    val LABEL_NAME = LocalizedText("Name", "名称")
    val GROUP_NAME_PLACEHOLDER = LocalizedText("e.g. Work", "例如：工作")
    val LABEL_TARGET = LocalizedText("Target", "目标")
    val LABEL_ENABLED = LocalizedText("Enabled", "启用")
    val GLOBAL_POLICY = LocalizedText("Global", "全局")
    val DEFAULT_MATCH_PLACEHOLDER = LocalizedText("Match value", "匹配内容")

    fun isReservedManualSectionTitle(name: String): Boolean =
        name.equals(MANUAL_RULES.en, ignoreCase = true) || name == MANUAL_RULES.zh

    fun localGroupCount(count: Int): String = selectText(
        en = "$count local",
        zh = "$count 本地组",
    )

    fun remoteSourceCount(sources: Int, totalRules: Int): String = selectText(
        en = "$sources remote ($totalRules)",
        zh = "$sources 远程集 ($totalRules)",
    )

    fun ruleCount(count: Int): String = selectText(
        en = "$count rules",
        zh = "$count 条",
    )

    fun remoteMeta(count: Int): String = selectText(
        en = "Remote · $count",
        zh = "远程 · $count 条",
    )

    fun targetWithOptionalCount(target: String, count: Int): String =
        if (count > 0) selectText(en = "→ $target · $count", zh = "→ $target · $count 条")
        else "→ $target"

    fun updatedRemote(name: String, count: Int): String = selectText(
        en = "Updated $name ($count rules)",
        zh = "已更新「$name」（$count 条）",
    )

    fun refreshFailed(detail: String?): String = selectText(
        en = "Refresh failed: $detail",
        zh = "刷新失败：$detail",
    )

    fun fallbackUpdated(policy: String): String = selectText(
        en = "Fallback set to $policy",
        zh = "默认兜底已设为 $policy，点「应用」生效",
    )

    fun remoteReady(count: Int): String = selectText(
        en = "Rule set ready ($count rules)",
        zh = "规则集已就绪（$count 条）并应用",
    )

    fun downloadFailed(detail: String?): String = selectText(
        en = "Download failed: $detail",
        zh = "下载失败：$detail",
    )

    fun updatedAt(formatted: String): String = selectText(
        en = "Updated $formatted",
        zh = "更新于 $formatted",
    )

    fun previewTruncated(shown: Int, total: Int): String = selectText(
        en = "Showing first $shown of $total active rules",
        zh = "仅预览前 $shown 条（共 $total 条已全部生效）",
    )

    fun controlledByGroup(groupName: String, policy: String): String = selectText(
        en = "Controlled by group \"$groupName\": $policy",
        zh = "由规则组「$groupName」决定：$policy",
    )

    fun confirmDeleteGroup(groupName: String, ruleCount: Int): String = selectText(
        en = "Deleting rule group \"$groupName\" will also remove its $ruleCount rules.",
        zh = "删除规则组「$groupName」后，组内 $ruleCount 条规则也会一起删除。",
    )

    fun groupPolicyNote(policy: String): String = selectText(
        en = "Every rule in this group routes to \"$policy\"; individual rule policies are ignored.",
        zh = "组内每条规则都走「$policy」，规则自己的策略不参与匹配。",
    )

    fun kindHelp(kind: String): String = when (kind) {
        "DOMAIN" -> selectText(
            en = "Matches an exact domain name.",
            zh = "精确匹配一个域名。",
        )
        "DOMAIN-SUFFIX" -> selectText(
            en = "Matches a domain and all of its subdomains.",
            zh = "匹配域名及其所有子域名。",
        )
        "DOMAIN-KEYWORD" -> selectText(
            en = "Matches traffic whose domain contains this keyword.",
            zh = "匹配域名中包含该关键词的流量。",
        )
        "DOMAIN-WILDCARD" -> selectText(
            en = "Matches domains using * and ? wildcards.",
            zh = "用 * 和 ? 通配域名。",
        )
        "IP-CIDR", "IP6-CIDR" -> selectText(
            en = "Matches destination IP addresses inside the CIDR range.",
            zh = "匹配目标地址所在网段。",
        )
        "GEOIP" -> selectText(
            en = "Matches by country or region code, e.g. CN.",
            zh = "按国家/地区代码匹配，例如 CN。",
        )
        "IP-ASN" -> selectText(
            en = "Matches by Autonomous System Number (ASN).",
            zh = "按自治系统号匹配。",
        )
        "FINAL" -> selectText(
            en = "Fallback rule applied to all traffic unmatched by earlier rules.",
            zh = "兜底规则，所有未命中的流量都走这里的策略。",
        )
        else -> ""
    }
}
