package dev.manis.app.i18n

/**
 * Bilingual copy for the application shell lifecycle (`App.kt`) and the Nodes workspace
 * (`NodesWorkspace.kt`).
 */
object NodesCopy {
    // App-level toasts and connection status notifications
    val ALL_NODES_UNREACHABLE = LocalizedText(
        en = "All nodes are unreachable: connection to subscription nodes timed out",
        zh = "所有节点都连不上：手机网络到订阅节点的链路超时",
    )
    val VPN_PERMISSION_CANCELLED = LocalizedText(
        en = "VPN permission cancelled",
        zh = "已取消 VPN 授权",
    )
    val ADD_SOURCE_BEFORE_CONNECT = LocalizedText(
        en = "Add a subscription, manual node, or enable Tailscale in Settings first",
        zh = "先在配置里添加订阅、节点或启用 Tailscale",
    )
    val ROUTE_MODE_SWITCH_FAILED = LocalizedText(
        en = "Failed to switch routing mode",
        zh = "切换路由模式失败",
    )

    // Core & node operation feedback
    val CORE_NO_RESPONSE = LocalizedText(en = "core did not respond", zh = "内核没有响应")
    val LATENCY_TEST_DONE = LocalizedText(en = "Latency test complete", zh = "测速完成")

    // Hero cockpit & mini bar
    val STATUS_DISCONNECTED = LocalizedText(en = "Disconnected", zh = "未连接")
    val STATUS_PROTECTED_UNREACHABLE = LocalizedText(
        en = "Protected · Node unreachable",
        zh = "已保护 · 节点不可达",
    )
    val MODE_DIRECT = LocalizedText(en = "Direct mode", zh = "直连模式")
    val MODE_GLOBAL = LocalizedText(en = "Global mode", zh = "全局模式")
    val MODE_RULE = LocalizedText(en = "Rule routing", zh = "规则分流")
    val NO_EXIT_SELECTED = LocalizedText(en = "No exit selected", zh = "未选择出口")
    val ACTION_CONNECT = LocalizedText(en = "Connect", zh = "连接")
    val ACTION_DISCONNECT = LocalizedText(en = "Disconnect", zh = "断开")
    val EXIT_IP_PROBING = LocalizedText(en = "Exit IP: probing…", zh = "出口 IP：探测中…")
    val EXIT_IP_TAP_TO_PROBE = LocalizedText(en = "Exit IP: tap to probe", zh = "出口 IP：点击探测")

    // Policy groups section
    val SECTION_POLICY_GROUPS = LocalizedText(en = "Policy Groups", zh = "策略组")
    val ACTION_NEW_GROUP = LocalizedText(en = "+ New", zh = "+ 新建")
    val EMPTY_GROUPS_TITLE = LocalizedText(en = "No policy groups yet", zh = "还没有策略组")
    val EMPTY_GROUPS_BODY = LocalizedText(
        en = "Pick a node below directly, or create policy groups to route different rules.",
        zh = "没有策略组时，直接选下面的节点；建组后可以在组内切换。",
    )
    val ACTION_ADD_GROUP = LocalizedText(en = "Add Policy Group", zh = "添加策略组")
    val EMPTY_GROUP_MEMBERS = LocalizedText(
        en = "This policy group has no members yet.",
        zh = "这个策略组还没有成员。",
    )
    val ACTION_EDIT_GROUP = LocalizedText(en = "Edit Group", zh = "编辑策略组")
    val ACTION_DELETE_GROUP = LocalizedText(en = "Delete Group", zh = "删除策略组")
    val DELETE_GROUP_TITLE = LocalizedText(en = "Delete Policy Group", zh = "删除策略组")
    val DELETE_GROUP_BODY = LocalizedText(
        en = "This removes the group from your configuration. While connected, tap Apply to reload the core.",
        zh = "删除后这一组从配置里移除；正在连接时需要点「应用」才会让内核重新加载。",
    )
    val GROUP_DELETED_MESSAGE = LocalizedText(
        en = "Policy group deleted; tap Apply to take effect",
        zh = "策略组已删除，点「应用」后生效",
    )

    // Policy group strategies
    val STRATEGY_MANUAL = LocalizedText(en = "Manual", zh = "手动选择")
    val STRATEGY_AUTO = LocalizedText(en = "Auto", zh = "自动测速")
    val STRATEGY_FALLBACK = LocalizedText(en = "Fallback", zh = "故障转移")
    val STRATEGY_LOAD_BALANCE = LocalizedText(en = "Load Balance", zh = "负载均衡")
    val STRATEGY_RELAY = LocalizedText(en = "Relay", zh = "链式代理")

    // Subscriptions & manual nodes section
    val SECTION_SUBSCRIPTIONS_AND_NODES = LocalizedText(
        en = "Subscriptions & Nodes",
        zh = "订阅节点",
    )
    val EMPTY_SOURCES_TITLE = LocalizedText(
        en = "No subscriptions or nodes yet",
        zh = "还没有订阅或手动节点",
    )
    val EMPTY_SOURCES_BODY = LocalizedText(
        en = "Manage subscriptions and manual nodes in Settings.",
        zh = "订阅和手动节点都在设置里管理。",
    )
    val ACTION_OPEN_SETTINGS = LocalizedText(en = "Open Settings", zh = "打开设置")
    val NO_CACHED_NODES = LocalizedText(
        en = "No cached nodes yet; refresh subscription in Settings.",
        zh = "还没有缓存节点，在「设置」里刷新订阅。",
    )
    val MANUAL_NODES_TITLE = LocalizedText(en = "Manual Nodes", zh = "手动节点")
    val ACTION_TEST = LocalizedText(en = "Test", zh = "测速")

    // Footer hints
    val FOOTER_CONNECTED_HINT = LocalizedText(
        en = "Tap any node to switch; Test checks all members in a group.",
        zh = "点节点即可切换；「测速」会检测组内全部成员。",
    )
    val FOOTER_LOADING_HINT = LocalizedText(
        en = "Reading core state; node switching and testing will be available shortly.",
        zh = "正在读取内核状态，稍后即可切换节点和测速。",
    )
    val FOOTER_DISCONNECTED_HINT = LocalizedText(
        en = "You can pick a node while disconnected; it will switch automatically once connected.",
        zh = "未连接时也可以先选节点，连接后会自动切换。",
    )

    fun autoSwitchedNode(node: String): String = selectText(
        en = "Current node unavailable, switched to $node",
        zh = "当前节点不可用，已切换到 $node",
    )

    fun routeModeSwitched(modeLabel: String): String = selectText(
        en = "Routing mode: $modeLabel",
        zh = "路由模式：$modeLabel",
    )

    fun exitIpValue(label: String): String = selectText(
        en = "Exit IP: $label",
        zh = "出口 IP：$label",
    )

    fun exitIpProbeFailed(reason: String?): String = selectText(
        en = if (reason.isNullOrBlank()) "Exit IP probe failed" else "Exit IP probe failed: $reason",
        zh = if (reason.isNullOrBlank()) "出口 IP 探测失败" else "出口 IP 探测失败：$reason",
    )

    fun switchedToNode(node: String): String = selectText(
        en = "Switched to $node",
        zh = "已切换到 $node",
    )

    fun switchNodeFailed(reason: String?): String {
        val detail = reason?.takeIf { it.isNotBlank() } ?: t(CORE_NO_RESPONSE)
        return selectText(
            en = "Failed to switch node: $detail",
            zh = "切换节点失败：$detail",
        )
    }

    fun selectedPendingNode(node: String): String = selectText(
        en = "Selected $node; will switch automatically once connected",
        zh = "已选中 $node，连接后自动切换",
    )

    fun nodeTestFailed(node: String): String = selectText(
        en = "$node latency test failed",
        zh = "$node 测速失败",
    )

    fun nodeTestResult(node: String, delayMs: Int): String = selectText(
        en = "$node: $delayMs ms",
        zh = "$node：$delayMs ms",
    )

    fun latencyTestFailed(reason: String?): String {
        val detail = reason?.takeIf { it.isNotBlank() } ?: t(CORE_NO_RESPONSE)
        return selectText(
            en = "Latency test failed: $detail",
            zh = "测速失败：$detail",
        )
    }

    fun subscriptionFallbackName(index: Int): String = selectText(
        en = "Subscription $index",
        zh = "订阅 $index",
    )

    fun subscriptionMeta(nodeCount: Int, scheme: String, host: String): String = selectText(
        en = "${if (nodeCount == 1) "1 node" else "$nodeCount nodes"} · $scheme · $host",
        zh = "$nodeCount 节点 · $scheme · $host",
    )

    fun manualNodesEnabledMeta(enabledCount: Int): String = selectText(
        en = if (enabledCount == 1) "1 enabled manual node" else "$enabledCount enabled manual nodes",
        zh = "$enabledCount 个已启用的手动节点",
    )

    fun groupUpdated(name: String): String = selectText(
        en = "Policy group $name updated; tap Apply to take effect",
        zh = "策略组 $name 已更新，点「应用」生效",
    )

    fun groupAdded(name: String): String = selectText(
        en = "Added policy group $name",
        zh = "已添加策略组 $name",
    )

    fun modeWord(mode: String): String = t(
        when (mode) {
            "direct" -> MODE_DIRECT
            "global" -> MODE_GLOBAL
            else -> MODE_RULE
        },
    )

    fun statusProtectedMode(mode: String): String = selectText(
        en = "Protected · ${modeWord(mode)}",
        zh = "已保护 · ${modeWord(mode)}",
    )

    fun standbyExit(exitLabel: String): String = selectText(
        en = "Standby exit: $exitLabel",
        zh = "待命出口：$exitLabel",
    )

    fun activeConnections(count: Int): String = selectText(
        en = "$count active",
        zh = "$count 活动连接",
    )

    fun miniBarDisconnected(exitLabel: String): String = selectText(
        en = "Disconnected · $exitLabel",
        zh = "未连接 · $exitLabel",
    )

    fun miniBarProtected(exitLabel: String): String = selectText(
        en = "Protected · $exitLabel",
        zh = "已保护 · $exitLabel",
    )

    fun strategyLabel(type: String): String = when (type.lowercase()) {
        "select", "selector" -> t(STRATEGY_MANUAL)
        "urltest" -> t(STRATEGY_AUTO)
        "fallback" -> t(STRATEGY_FALLBACK)
        "loadbalance" -> t(STRATEGY_LOAD_BALANCE)
        "relay" -> t(STRATEGY_RELAY)
        else -> type
    }

    /**
     * Infers the 2-letter region code from bilingual region hints inside a node name, falling back
     * to its first two ASCII letters.
     */
    fun regionCode(name: String): String {
        val upper = name.uppercase()
        for ((code, hints) in regionHints) {
            if (hints.any { upper.contains(it) }) return code
        }
        return upper.filter { it in 'A'..'Z' }.take(2).ifEmpty { "--" }
    }

    private val regionHints = listOf(
        "HK" to listOf("香港", "HK", "HONG KONG", "HONGKONG"),
        "TW" to listOf("台湾", "臺灣", "TW", "TAIWAN"),
        "SG" to listOf("新加坡", "狮城", "SG", "SINGAPORE"),
        "JP" to listOf("日本", "东京", "大阪", "JP", "JAPAN", "TOKYO"),
        "KR" to listOf("韩国", "首尔", "KR", "KOREA", "SEOUL"),
        "US" to listOf("美国", "洛杉矶", "圣何塞", "西雅图", "US", "USA", "UNITED STATES"),
        "CA" to listOf("加拿大", "CA", "CANADA"),
        "GB" to listOf("英国", "伦敦", "GB", "UK", "UNITED KINGDOM", "LONDON"),
        "DE" to listOf("德国", "法兰克福", "DE", "GERMANY", "FRANKFURT"),
        "NL" to listOf("荷兰", "阿姆斯特丹", "NL", "NETHERLANDS"),
        "FR" to listOf("法国", "巴黎", "FR", "FRANCE", "PARIS"),
        "RU" to listOf("俄罗斯", "RU", "RUSSIA"),
        "TR" to listOf("土耳其", "TR", "TURKEY"),
        "IN" to listOf("印度", "IN", "INDIA"),
        "AU" to listOf("澳大利亚", "悉尼", "AU", "AUSTRALIA", "SYDNEY"),
        "BR" to listOf("巴西", "BR", "BRAZIL"),
        "AR" to listOf("阿根廷", "AR", "ARGENTINA"),
        "MY" to listOf("马来西亚", "MY", "MALAYSIA"),
        "TH" to listOf("泰国", "TH", "THAILAND"),
        "VN" to listOf("越南", "VN", "VIETNAM"),
        "PH" to listOf("菲律宾", "PH", "PHILIPPINES"),
        "ID" to listOf("印尼", "印度尼西亚", "ID", "INDONESIA"),
    )
}
