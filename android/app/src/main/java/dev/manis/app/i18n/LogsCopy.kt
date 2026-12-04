package dev.manis.app.i18n

/**
 * Bilingual copy for the Logs workspace and log detail dialog.
 */
object LogsCopy {
    val TITLE = LocalizedText("Logs", "日志")
    val RULE_CREATED_FROM_LOG = LocalizedText(
        "Rule created from log; tap Apply",
        "已从日志创建规则，点「应用」生效",
    )
    val LOG_ENTRY_COPIED = LocalizedText("Log entry copied", "已复制该条日志")
    val RESUME = LocalizedText("Resume", "继续")
    val PAUSE = LocalizedText("Pause", "暂停")
    val LIVE_TAIL_PAUSED = LocalizedText("Live tail paused", "已暂停实时刷新")
    val LIVE_TAIL_RESUMED = LocalizedText("Live tail resumed", "已恢复实时刷新")
    val CLEAR = LocalizedText("Clear", "清空")
    val LOG_VIEW_CLEARED = LocalizedText("Log view cleared", "已清空当前日志视图")
    val COPY = LocalizedText("Copy", "复制")

    val SOURCE_ALL = LocalizedText("All", "全部")
    val SOURCE_KERNEL = LocalizedText("Kernel", "内核")
    val SOURCE_APP = LocalizedText("App", "应用")
    val FILTER_TRAFFIC = LocalizedText("Traffic", "分流")

    val SEARCH_PLACEHOLDER = LocalizedText(
        "Search host, exit, rule, or keyword",
        "搜索域名、出口、规则或关键字",
    )
    val LOADING_LOGS = LocalizedText("Loading logs…", "正在读取日志…")
    val NO_LOGS_YET = LocalizedText(
        "No logs yet; connect VPN to start logging.",
        "暂无日志：连接一次 VPN 后生成。",
    )
    val NO_MATCHING_LOGS = LocalizedText(
        "No logs match the current filter.",
        "没有符合当前筛选的结果",
    )

    val TRAFFIC_LOG_DETAIL_TITLE = LocalizedText("Traffic Log Detail", "分流日志详情")
    val LOG_DETAIL_TITLE = LocalizedText("Log Detail", "日志详情")
    val CREATE_RULE = LocalizedText("Create Rule", "新建规则")
    val CLOSE = LocalizedText("Close", "关闭")

    val FIELD_PROTOCOL = LocalizedText("Protocol", "协议")
    val FIELD_TARGET = LocalizedText("Target", "目标")
    val FIELD_SOURCE = LocalizedText("Source", "来源")
    val FIELD_PROCESS = LocalizedText("Process", "进程")
    val FIELD_RULE = LocalizedText("Rule", "命中规则")
    val FIELD_GROUP = LocalizedText("Group", "策略组")
    val FIELD_EXIT = LocalizedText("Exit", "出口")

    val READ_LOGS_FAILED = LocalizedText("Failed to read logs", "日志读取失败")

    val GLOBAL_GROUP_DISPLAY = LocalizedText("Global", "全局")
    val EXIT_PROBE_GROUP_DISPLAY = LocalizedText("Exit Probe", "出口探测")

    fun isHiddenGlobalGroup(name: String): Boolean =
        name.equals("GLOBAL", ignoreCase = true) ||
            name.equals(GLOBAL_GROUP_DISPLAY.en, ignoreCase = true) ||
            name == GLOBAL_GROUP_DISPLAY.zh

    fun copiedLogLines(count: Int): String = selectText(
        en = "Copied $count log lines",
        zh = "已复制 $count 条日志",
    )

    fun metaPaused(count: Int): String = selectText(
        en = "$count entries · Paused · Tap for details",
        zh = "$count 条 · 已暂停 · 点击日志查看详情或建规则",
    )

    fun metaLive(count: Int): String = selectText(
        en = "$count entries · Newest first · Tap for details",
        zh = "$count 条 · 最新在最上 · 点击查看详情或建规则",
    )
}
