package dev.manis.app.i18n

/**
 * Bilingual copy for the Proxy Sources subpage (subscriptions, manual nodes, and policy groups).
 */
object ProxySourcesCopy {
    // Pending banner
    val UNAPPLIED_CHANGES = LocalizedText("Unapplied changes", "有未应用的更改")
    val APPLY = LocalizedText("Apply", "应用")
    val WORKSPACE_APPLIED = LocalizedText("Workspace applied", "已应用工作区")

    // Section headers & actions
    val SECTION_SUBSCRIPTIONS = LocalizedText("Subscriptions", "订阅")
    val SECTION_MANUAL_NODES = LocalizedText("Manual Nodes", "手动节点")
    val SECTION_POLICY_GROUPS = LocalizedText("Policy Groups", "策略组")
    val REFRESHING = LocalizedText("Refreshing…", "刷新中…")
    val ADD = LocalizedText("Add", "添加")
    val SAVE = LocalizedText("Save", "保存")

    // Empty hints & footers
    val EMPTY_SUBSCRIPTIONS = LocalizedText(
        "Paste a Clash subscription URL to download immediately.",
        "粘贴 Clash 订阅地址，添加后立即下载。",
    )
    val EMPTY_NODES = LocalizedText(
        "Paste a vless:// share link.",
        "粘贴 vless:// 分享链接。",
    )
    val EMPTY_GROUPS = LocalizedText(
        "Without policy groups, traffic uses your selected node directly.",
        "没有策略组时，直接使用来源里选中的节点。",
    )
    val POLICY_GROUPS_FOOTER = LocalizedText(
        "Tap any item to edit; tap Apply to reload the core without dropping the VPN.",
        "点击任意条目可编辑；点「应用」后内核重载配置，VPN 不会断开。",
    )

    // Save status messages
    val SUBSCRIPTION_SAVED_DOWNLOADING = LocalizedText(
        "Subscription saved, downloading…",
        "订阅已保存，正在下载…",
    )
    val SUBSCRIPTION_UPDATED = LocalizedText("Subscription updated", "订阅已更新")
    val NODE_SAVED = LocalizedText("Node saved", "节点已保存，点「应用」生效")
    val GROUP_SAVED = LocalizedText("Policy group saved", "策略组已保存，点「应用」生效")

    // Strategy & scope labels
    val STRATEGY_MANUAL = LocalizedText("Manual", "手动选择")
    val STRATEGY_AUTO_LATENCY = LocalizedText("Auto Latency", "自动测速")
    val SCOPE_ALL = LocalizedText("All", "全部节点")
    val SCOPE_KEYWORD = LocalizedText("Keyword", "按名称")
    val SCOPE_PICK = LocalizedText("Pick", "手动挑选")

    // Validation errors
    val ERROR_SUBSCRIPTION_URL_REQUIRED = LocalizedText(
        "Subscription URL is required",
        "订阅地址不能为空",
    )
    val ERROR_INVALID_VLESS_LINK = LocalizedText(
        "Enter a vless:// share link",
        "请输入 vless:// 分享链接",
    )
    val ERROR_GROUP_NAME_REQUIRED = LocalizedText("Group name is required", "请填写组名")
    val ERROR_DUPLICATE_GROUP_NAME = LocalizedText(
        "A policy group with this name already exists",
        "已存在同名策略组",
    )
    val ERROR_KEYWORD_REQUIRED = LocalizedText(
        "Enter a name keyword",
        "请填写要匹配的名称关键字",
    )
    val ERROR_PICK_REQUIRED = LocalizedText(
        "Select at least one node or sub-policy",
        "请至少选择一个节点或子策略",
    )

    // Editor dialog titles & subtitles
    val DIALOG_EDIT_SUBSCRIPTION = LocalizedText("Edit Subscription", "编辑订阅")
    val DIALOG_ADD_SUBSCRIPTION = LocalizedText("Add Subscription", "添加订阅")
    val DIALOG_SUBTITLE_SUBSCRIPTION = LocalizedText(
        "Clash subscription URL and auto-refresh schedule",
        "支持 Clash 订阅链接与自动刷新周期",
    )
    val DIALOG_EDIT_NODE = LocalizedText("Edit VLESS Node", "编辑 VLESS 节点")
    val DIALOG_ADD_NODE = LocalizedText("Add VLESS Node", "添加 VLESS 节点")
    val DIALOG_SUBTITLE_NODE = LocalizedText(
        "Supports TLS / WebSocket / Reality links",
        "支持 TLS / WebSocket / Reality 分享链接",
    )
    val DIALOG_EDIT_GROUP = LocalizedText("Edit Policy Group", "编辑策略组")
    val DIALOG_ADD_GROUP = LocalizedText("Add Policy Group", "添加策略组")
    val DIALOG_SUBTITLE_GROUP = LocalizedText(
        "Configure strategy, icon, candidates, and sub-policies",
        "配置策略、图标、候选节点范围与嵌套子策略",
    )

    // Editor fields & hints
    val FIELD_NAME = LocalizedText("Name", "名称")
    val FIELD_AUTO_REFRESH = LocalizedText("Auto Refresh", "自动刷新")
    val FIELD_GROUP_NAME = LocalizedText("Group name", "组名")
    val FIELD_ICON = LocalizedText("Icon", "图标")
    val FIELD_TOLERANCE_MS = LocalizedText("Tolerance (ms)", "容差 (ms)")
    val FIELD_INTERVAL_SECONDS = LocalizedText("Interval (s)", "测速间隔 (秒)")
    val FIELD_KEYWORD_PLACEHOLDER = LocalizedText(
        "Keyword (e.g. HK, US, JP)",
        "节点名关键字（例如：香港、HK、日本）",
    )
    val KEYWORD_HINT = LocalizedText(
        "Matches nodes containing this keyword.",
        "匹配所有名称包含该关键字的节点。",
    )
    val MANUAL_NODE_BADGE = LocalizedText("Manual node", "手动节点")
    val NO_NODES_AVAILABLE = LocalizedText(
        "No nodes yet; add a subscription or manual node first.",
        "还没有节点：先添加订阅或手动节点。",
    )
    val SCOPE_ALL_HINT = LocalizedText(
        "Uses all enabled subscriptions and manual nodes.",
        "使用全部启用的订阅和手动节点。",
    )
    val NESTED_POLICIES_LABEL = LocalizedText(
        "Nested Sub-Policies / Built-ins (optional)",
        "附加子策略 / 内置出口（可选）",
    )

    // Subscription refresh summary
    val REFRESH_CORE_FALLBACK = LocalizedText(
        "Core refresh failed; reloaded from local cache",
        "内核刷新失败，已用本地缓存重新载入",
    )
    val NO_ENABLED_SUBSCRIPTIONS = LocalizedText(
        "No enabled subscriptions",
        "没有启用的订阅",
    )
    val SUMMARY_SEPARATOR = LocalizedText("; ", "；")

    fun subscriptionFallbackName(number: Int): String = selectText(
        en = "Subscription $number",
        zh = "订阅 $number",
    )

    fun strategyAutoSummary(toleranceMs: Int, intervalSecs: Int): String = selectText(
        en = "Auto (${toleranceMs}ms / ${intervalSecs}s)",
        zh = "自动测速 (${toleranceMs}ms / ${intervalSecs}s)",
    )

    fun subPoliciesCount(count: Int): String = selectText(
        en = if (count == 1) "1 policy" else "$count policies",
        zh = "$count 子策略",
    )

    fun quotaUsed(formatted: String): String = selectText(
        en = "Used $formatted",
        zh = "已用 $formatted",
    )

    fun quotaExpired(date: String): String = selectText(
        en = "Expired $date",
        zh = "已到期 $date",
    )

    fun quotaExpires(date: String): String = selectText(
        en = "Expires $date",
        zh = "到期 $date",
    )

    fun deleteContentDescription(title: String): String = selectText(
        en = "Delete $title",
        zh = "删除 $title",
    )

    fun errorNoMatchingNodes(keyword: String): String = selectText(
        en = "No node names match \"$keyword\"",
        zh = "没有节点的名称包含「$keyword」",
    )

    fun matchedNodesCount(count: Int): String = selectText(
        en = if (count == 1) "Matches 1 node" else "Matches $count nodes",
        zh = "当前匹配 $count 个节点",
    )

    fun selectedNodesCount(count: Int): String = selectText(
        en = if (count == 1) "1 node selected" else "$count nodes selected",
        zh = "已选 $count 个节点",
    )

    fun refreshDownloaded(subscriptions: Int, nodes: Int): String = selectText(
        en = "Downloaded ${if (subscriptions == 1) "1 subscription" else "$subscriptions subscriptions"} (${if (nodes == 1) "1 node" else "$nodes nodes"})",
        zh = "已下载 $subscriptions 个订阅（$nodes 个节点）",
    )

    fun refreshLocalCache(nodes: Int): String = selectText(
        en = "Using local cache (${if (nodes == 1) "1 node" else "$nodes nodes"})",
        zh = "沿用本地缓存（$nodes 个节点）",
    )

    fun refreshFailed(detail: String): String = selectText(
        en = "Failed: $detail",
        zh = "失败：$detail",
    )

    fun refreshMoreFailed(count: Int): String = selectText(
        en = "$count more failed",
        zh = "另有 $count 个订阅失败",
    )
}
