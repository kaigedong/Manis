package dev.manis.app.i18n

/**
 * Shared bilingual copy for navigation chrome, common components, formatting helpers, and labels
 * reused across workspaces.
 */
object CommonCopy {
    // Language display labels
    val LANGUAGE_SYSTEM = LocalizedText(en = "System", zh = "跟随系统")
    const val LANGUAGE_ENGLISH = "English"
    const val LANGUAGE_SIMPLIFIED_CHINESE = "简体中文"

    // Refresh interval labels
    val REFRESH_1H = LocalizedText(en = "Every 1h", zh = "每 1 小时")
    val REFRESH_6H = LocalizedText(en = "Every 6h", zh = "每 6 小时")
    val REFRESH_12H = LocalizedText(en = "Every 12h", zh = "每 12 小时")
    val REFRESH_24H = LocalizedText(en = "Every 24h", zh = "每 24 小时")
    val REFRESH_7D = LocalizedText(en = "Every 7d", zh = "每 7 天")
    val REFRESH_MANUAL = LocalizedText(en = "Manual only", zh = "仅手动")

    // Policy icon labels
    val POLICY_ICON_BOLT = LocalizedText(en = "Bolt", zh = "闪电")
    val POLICY_ICON_GLOBE = LocalizedText(en = "Globe", zh = "地球")
    val POLICY_ICON_SHIELD = LocalizedText(en = "Shield", zh = "盾牌")
    val POLICY_ICON_COMPASS = LocalizedText(en = "Compass", zh = "指南针")
    val POLICY_ICON_NONE = LocalizedText(en = "None", zh = "无图标")

    // Internal proxy group display names
    val GROUP_GLOBAL = LocalizedText(en = "Global", zh = "全局")
    val GROUP_EXIT_PROBE = LocalizedText(en = "Exit Probe", zh = "出口探测")

    // Policy group scope summaries
    val GROUP_SCOPE_CUSTOM_FILTER = LocalizedText(en = "Custom filter", zh = "自定义过滤")
    val GROUP_SCOPE_ALL_NODES = LocalizedText(en = "All nodes", zh = "全部节点")

    // Routing mode labels
    val ROUTE_MODE_GLOBAL = LocalizedText(en = "Global", zh = "全局")
    val ROUTE_MODE_DIRECT = LocalizedText(en = "Direct", zh = "直连")
    val ROUTE_MODE_RULE = LocalizedText(en = "Rule", zh = "规则")

    // Primary navigation labels
    val NAV_NODES = LocalizedText(en = "Nodes", zh = "节点")
    val NAV_RULES = LocalizedText(en = "Rules", zh = "规则")
    val NAV_ACTIVITY = LocalizedText(en = "Activity", zh = "活动")
    val NAV_LOGS = LocalizedText(en = "Logs", zh = "日志")
    val NAV_SETTINGS = LocalizedText(en = "Settings", zh = "设置")

    // Common buttons, placeholders, and accessibility labels
    val BACK = LocalizedText(en = "Back", zh = "返回")
    val SEARCH = LocalizedText(en = "Search", zh = "搜索")
    val CLEAR = LocalizedText(en = "Clear", zh = "清除")
    val CANCEL = LocalizedText(en = "Cancel", zh = "取消")
    val DELETE = LocalizedText(en = "Delete", zh = "删除")
    val REFRESH = LocalizedText(en = "Refresh", zh = "刷新")
    val EXPAND = LocalizedText(en = "Expand", zh = "展开")
    val COLLAPSE = LocalizedText(en = "Collapse", zh = "收起")
    val NOT_SELECTED = LocalizedText(en = "Not selected", zh = "未选择")
    val NO_OPTIONS = LocalizedText(en = "No options", zh = "没有可选项")
    val DIRECT = LocalizedText(en = "Direct", zh = "直连")
    val NO_ROUTE_INFO = LocalizedText(en = "No route info", zh = "无路由信息")
    val THEME_LIGHT = LocalizedText(en = "Light", zh = "浅色")
    val THEME_DARK = LocalizedText(en = "Dark", zh = "深色")
    val LIST_SEPARATOR = LocalizedText(en = ", ", zh = "、")

    fun languageDisplayLabel(pref: String): String = when (pref) {
        "en" -> LANGUAGE_ENGLISH
        "zh", "zh-Hans", "zh-CN" -> LANGUAGE_SIMPLIFIED_CHINESE
        else -> t(LANGUAGE_SYSTEM)
    }

    fun refreshIntervalLabel(key: String): String = t(
        when (key.trim().lowercase()) {
            "1h" -> REFRESH_1H
            "6h" -> REFRESH_6H
            "12h" -> REFRESH_12H
            "24h" -> REFRESH_24H
            "7d" -> REFRESH_7D
            else -> REFRESH_MANUAL
        },
    )

    fun policyIconLabel(icon: String): String = t(
        when (icon.trim().lowercase()) {
            "bolt" -> POLICY_ICON_BOLT
            "globe" -> POLICY_ICON_GLOBE
            "shield" -> POLICY_ICON_SHIELD
            "compass" -> POLICY_ICON_COMPASS
            else -> POLICY_ICON_NONE
        },
    )

    fun routeModeLabel(mode: String): String = t(
        when (mode) {
            "global" -> ROUTE_MODE_GLOBAL
            "direct" -> ROUTE_MODE_DIRECT
            else -> ROUTE_MODE_RULE
        },
    )

    fun groupScopeContains(keyword: String): String = selectText(
        en = "Name contains $keyword",
        zh = "名称包含 $keyword",
    )

    fun groupScopeSelectedCount(count: Int): String = selectText(
        en = if (count == 1) "1 node" else "$count nodes",
        zh = "$count 个节点",
    )
}
