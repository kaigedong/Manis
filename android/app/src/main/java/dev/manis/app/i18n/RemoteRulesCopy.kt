package dev.manis.app.i18n

/**
 * Bilingual copy for the Remote Rule Sources settings subpage and editor dialog.
 */
object RemoteRulesCopy {
    val TITLE = LocalizedText("Remote Rule Sources", "远程规则集")
    val ADD_ACTION = LocalizedText("+ Add", "+ 添加")
    val SUBSCRIBED_HEADER = LocalizedText("Subscribed Rule Sources", "已订阅规则源")
    val SUBSCRIBED_FOOTER = LocalizedText(
        "Supports Quantumult X and Clash rule lists. Downloaded automatically and reorderable alongside local rule groups on the Rules tab.",
        "支持 Quantumult X 与 Clash 规则列表。添加后会自动下载缓存，可在「规则」页调整与本地规则组的匹配优先级。",
    )
    val REFRESHING = LocalizedText("Refreshing…", "刷新中…")
    val REFRESH_ALL = LocalizedText("Refresh All", "全部刷新")
    val REFRESH = LocalizedText("Refresh", "刷新")
    val EDIT = LocalizedText("Edit", "编辑")
    val DELETE = LocalizedText("Delete", "删除")
    val EMPTY_HINT = LocalizedText(
        "No remote rule sources yet. Tap + Add to import a QX or Clash rule list URL.",
        "暂无远程规则集。点右上角「+ 添加」导入 QX 或 Clash 规则订阅链接。",
    )
    val DELETED = LocalizedText("Remote rule source deleted", "已删除远程规则集")
    val SAVED_DOWNLOADING = LocalizedText("Saved, downloading rule list…", "已保存，正在下载规则集…")
    val UPDATED_APPLY_HINT = LocalizedText("Remote rule source updated", "远程规则集已更新，点「应用」生效")

    val DIALOG_ADD_TITLE = LocalizedText("Add Remote Rule Source", "添加远程规则集")
    val DIALOG_EDIT_TITLE = LocalizedText("Edit Remote Rule Source", "编辑远程规则集")
    val DIALOG_SUBTITLE = LocalizedText(
        "Supports QX (.list) and Clash rule-provider URLs",
        "支持 QX (.list) 与 Clash 规则集链接",
    )
    val CANCEL = LocalizedText("Cancel", "取消")
    val SAVE = LocalizedText("Save", "保存")
    val INVALID_URL = LocalizedText("Enter an http:// or https:// URL", "请输入 http:// 或 https:// 链接")
    val DEFAULT_NAME = LocalizedText("Remote Rules", "远程规则集")
    val NAME_PLACEHOLDER = LocalizedText(
        "Name (e.g. AI Platforms / Streaming)",
        "名称（例如：AI 平台 / 流媒体）",
    )
    val TARGET_POLICY = LocalizedText("Target Policy", "目标策略")
    val AUTO_REFRESH = LocalizedText("Auto Refresh", "自动刷新周期")

    fun ruleCountPill(count: Int): String = selectText(
        en = "$count rules",
        zh = "$count 条",
    )

    fun updatedAll(updated: Int, totalRules: Int): String = selectText(
        en = "Updated $updated rule sets ($totalRules rules)",
        zh = "已更新 $updated 个规则集（$totalRules 条）",
    )

    fun updatedPartial(updated: Int, failed: Int): String = selectText(
        en = "Updated $updated, failed $failed",
        zh = "已更新 $updated 个，失败 $failed 个",
    )

    fun updatedOne(name: String, count: Int): String = selectText(
        en = "Updated $name ($count rules)",
        zh = "已更新「$name」（$count 条）",
    )

    fun refreshFailed(detail: String?): String = selectText(
        en = "Refresh failed: $detail",
        zh = "刷新失败：$detail",
    )

    fun readyAndApplied(count: Int): String = selectText(
        en = "Rule set ready ($count rules) and applied",
        zh = "规则集已就绪（$count 条）并应用",
    )

    fun savedDownloadFailed(detail: String?): String = selectText(
        en = "Saved, download failed: $detail",
        zh = "已保存但下载失败：$detail",
    )
}
