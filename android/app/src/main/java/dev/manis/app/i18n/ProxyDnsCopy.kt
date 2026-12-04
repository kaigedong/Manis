package dev.manis.app.i18n

/**
 * Bilingual copy for the Proxy DNS (DoH) settings subpage.
 */
object ProxyDnsCopy {
    val TITLE = LocalizedText("Proxy DNS (DoH)", "节点域名解析 (DoH)")
    val ADD_DOH = LocalizedText("+ Add DoH", "+ 添加 DoH")
    val INVALID_DOH_URL = LocalizedText("Enter a valid https:// DoH URL", "请输入合法的 https:// DoH 地址")
    val DUPLICATE_DOH_URL = LocalizedText("This DoH server already exists", "该 DoH 地址已存在")
    val DOH_UPDATED = LocalizedText("DoH server updated", "已更新 DoH 服务器")
    val DOH_ADDED = LocalizedText("DoH server added", "已添加 DoH 服务器")
    val DOH_ENABLED = LocalizedText("DoH enabled", "已启用 DoH")
    val DOH_DISABLED = LocalizedText("DoH disabled", "已停用 DoH")
    val DOH_COPIED = LocalizedText("DoH URL copied", "已复制 DoH 地址")
    val DOH_REMOVED = LocalizedText("DoH server removed", "已移除 DoH 服务器")

    val SOURCE_CUSTOM = LocalizedText("Custom", "自定义")
    val SOURCE_SUBSCRIPTION_LONG = LocalizedText("From subscription", "订阅自动发现")
    val SOURCE_DEFAULT_LONG = LocalizedText("Built-in default", "内置默认")
    val SOURCE_SUBSCRIPTION_SHORT = LocalizedText("Subscription", "订阅")
    val SOURCE_DEFAULT_SHORT = LocalizedText("Default", "默认")

    val ACTIVE_LIST_HEADER = LocalizedText("Active DoH Servers", "生效 DoH 列表")
    val ACTIVE_LIST_FOOTER = LocalizedText(
        "Used to resolve proxy node server hostnames. Editing any entry saves a custom list; you can reset back to subscription or built-in defaults anytime.",
        "用于解析代理节点服务器域名。勾选或编辑任意条目会转为自定义列表；可随时恢复订阅自动发现或内置默认。",
    )
    val ACTIONS_HEADER = LocalizedText("Actions", "快捷操作")
    val EXTRACTING_FROM_SUBSCRIPTIONS = LocalizedText("Extracting from subscriptions…", "正在从订阅提取…")
    val REEXTRACT_FROM_SUBSCRIPTIONS = LocalizedText("Re-extract DoH from subscriptions", "重新从订阅提取 DoH")
    val REEXTRACT_SUBTITLE = LocalizedText(
        "Scan dns.proxy-server-nameserver in enabled subscriptions",
        "扫描已启用订阅中的 dns.proxy-server-nameserver",
    )
    val NO_PRIVATE_DOH_FOUND = LocalizedText(
        "No private DoH found in subscriptions",
        "订阅未提供自定义 DoH，继续使用当前解析器",
    )
    val RESET_TO_DEFAULT_TITLE = LocalizedText("Reset to subscription / default", "恢复自动发现 / 默认列表")
    val RESET_TO_DEFAULT_SUBTITLE = LocalizedText(
        "Clear custom list and follow subscription or built-in defaults",
        "清除自定义覆盖，自动跟随订阅发现或内置默认 DoH",
    )
    val RESET_TO_DEFAULT_DONE = LocalizedText("Reset to default DoH list", "已恢复默认 DoH 解析列表")

    val FALLBACK_MODE_HEADER = LocalizedText("Fallback Resolution Mode", "默认解析策略")
    val FALLBACK_MODE_FOOTER = LocalizedText(
        "Applies only when no custom or subscription-discovered DoH servers are active.",
        "仅当没有自定义 DoH 且订阅未声明私有 DoH 时生效。",
    )
    val MODE_DOH_TITLE = LocalizedText("Encrypted DNS (DoH)", "加密 DNS（DoH）")
    val MODE_DOH_SUBTITLE = LocalizedText(
        "Resolve proxy domains over built-in DoH",
        "通过内置 DoH 解析节点域名，减少 DNS 污染",
    )
    val SWITCHED_TO_DOH = LocalizedText("Switched to encrypted DNS", "已切换为加密 DNS")
    val MODE_SYSTEM_TITLE = LocalizedText("System DNS", "本机 DNS")
    val MODE_SYSTEM_SUBTITLE = LocalizedText(
        "Use active Android network DNS servers",
        "使用当前 Android 网络提供的 DNS 服务器",
    )
    val SWITCHED_TO_SYSTEM = LocalizedText("Switched to System DNS", "已切换为本机 DNS")

    val STATUS_ACTIVE = LocalizedText("Active", "生效中")
    val STATUS_DISABLED = LocalizedText("Disabled", "已停用")
    val ACTION_EDIT = LocalizedText("Edit", "编辑")
    val ACTION_COPY = LocalizedText("Copy", "复制")
    val ACTION_REMOVE = LocalizedText("Remove", "移除")
    val ACTION_CANCEL = LocalizedText("Cancel", "取消")
    val ACTION_SAVE = LocalizedText("Save", "保存")

    fun maxServersSupported(max: Int): String = selectText(
        en = "Up to $max DoH servers supported",
        zh = "最多支持 $max 条 DoH 服务器",
    )

    fun summary(enabled: Int, total: Int, sourceLabel: String): String = selectText(
        en = "$enabled / $total active · $sourceLabel",
        zh = "$enabled / $total 条生效 · $sourceLabel",
    )

    fun discoveredCount(count: Int): String = selectText(
        en = "Discovered $count DoH servers",
        zh = "已从订阅发现 $count 条 DoH",
    )

    fun alreadyUpToDateCount(count: Int): String = selectText(
        en = "$count subscription DoH servers already up to date",
        zh = "当前已有 $count 条订阅 DoH",
    )
}
