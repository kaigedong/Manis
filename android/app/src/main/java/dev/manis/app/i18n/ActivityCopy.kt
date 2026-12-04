package dev.manis.app.i18n

/**
 * Bilingual copy for the Network Activity workspace (live connections and traffic analytics).
 */
object ActivityCopy {
    val TITLE = LocalizedText("Activity", "网络活动")
    val LOAD_FAILED = LocalizedText("Failed to load connections", "读取连接失败")
    val RULE_ADDED = LocalizedText("Rule added; tap Apply to activate", "已添加规则，点「应用」后生效")
    val CLOSE_ALL = LocalizedText("Close All", "全部断开")
    val CLOSED_ALL = LocalizedText("Closed all connections", "已断开全部连接")
    val TAB_CONNECTIONS = LocalizedText("Connections", "实时连接")
    val TAB_TRAFFIC = LocalizedText("Traffic", "流量统计")
    val SEARCH_PLACEHOLDER = LocalizedText(
        "Search host, rule, group, or exit",
        "搜索域名、规则、分组或出口",
    )
    val REFRESHING = LocalizedText("Refreshing…", "刷新中…")
    val REFRESH = LocalizedText("Refresh", "刷新")
    val CONNECT_VPN_FIRST = LocalizedText("Connect VPN first", "先连接 VPN")
    val CONNECTIONS_REFRESHED = LocalizedText("Connections refreshed", "已刷新连接")
    val NO_ACTIVE_CONNECTIONS = LocalizedText("No active connections", "暂无活动连接")
    val NO_ACTIVE_CONNECTIONS_HINT = LocalizedText(
        "Connect VPN to inspect live connections, rules, and traffic.",
        "连接 VPN 后，这里会显示每条连接的域名、规则与流量。",
    )
    val NO_CONNECTIONS_YET = LocalizedText(
        "No connections yet; active traffic will appear here.",
        "还没有连接；有流量经过内核时会出现在这里。",
    )
    val NO_MATCHING_CONNECTIONS = LocalizedText("No matching connections", "没有匹配的连接")
    val NO_MATCHING_CONNECTIONS_HINT = LocalizedText(
        "Try searching by domain, IP, rule, group, or exit.",
        "试试搜索目标域名、IP、规则名称、规则组或出口节点。",
    )
    val CONNECTION_CLOSED = LocalizedText("Connection closed", "已断开连接")
    val CLOSE = LocalizedText("Close", "断开")

    val INCLUDE_DIRECT = LocalizedText("Incl. DIRECT", "含直连")
    val PROXY_ONLY = LocalizedText("Proxy Only", "仅代理")
    val BY_DOMAIN = LocalizedText("By Domain", "按域名")
    val BY_RULE = LocalizedText("By Rule", "按规则")
    val BY_EXIT = LocalizedText("By Exit", "按出口")
    val DOWNLOAD = LocalizedText("Download", "总下载")
    val UPLOAD = LocalizedText("Upload", "总上传")
    val TRAFFIC_EMPTY = LocalizedText(
        "No traffic samples in this window yet; data appears automatically while connected.",
        "暂无该时间段的流量记录；连接 VPN 并产生流量后会自动统计。",
    )
    val DIRECT_PILL = LocalizedText("DIRECT", "直连")

    val MANUAL_RULES = LocalizedText("Manual rules", "手动规则")
    val DEFAULT_FALLBACK = LocalizedText("Default fallback", "默认兜底")
    val UNKNOWN_TARGET = LocalizedText("Unknown target", "未知目标")
    val UNMATCHED_RULE = LocalizedText("Unmatched rule", "未匹配规则")
    val LOADING_CONNECTIONS = LocalizedText("Loading connections…", "正在读取连接…")

    fun closeFailed(detail: String?): String = selectText(
        en = "Close failed: $detail",
        zh = "断开失败：$detail",
    )

    fun trafficTrend(rangeKey: String): String = selectText(
        en = "Traffic Trend ($rangeKey)",
        zh = "流量趋势 ($rangeKey)",
    )

    fun rankingHeader(count: Int, showDirect: Boolean): String = selectText(
        en = "Top breakdown ($count items${if (!showDirect) " · DIRECT hidden" else ""})",
        zh = "排行（共 $count 项${if (!showDirect) " · 已隐藏直连" else ""}）",
    )

    fun unknownTargetPort(port: String): String = selectText(
        en = "Unknown target · port $port",
        zh = "未知目标 · 端口 $port",
    )

    fun summaryIdle(): String = selectText(
        en = "0 connections · ↓ 0 B · ↑ 0 B",
        zh = "0 个连接 · ↓ 0 B · ↑ 0 B",
    )

    fun summaryTotal(total: Int, downloadText: String, uploadText: String): String = selectText(
        en = "$total ${if (total == 1) "connection" else "connections"} · ↓ $downloadText · ↑ $uploadText",
        zh = "$total 个连接 · ↓ $downloadText · ↑ $uploadText",
    )

    fun summaryFiltered(shown: Int, total: Int, downloadText: String, uploadText: String): String = selectText(
        en = "$shown/$total connections · ↓ $downloadText · ↑ $uploadText",
        zh = "$shown/$total 个连接 · ↓ $downloadText · ↑ $uploadText",
    )

    fun directSearchTerms(): List<String> = listOf("DIRECT", DIRECT_PILL.en, DIRECT_PILL.zh)
}
