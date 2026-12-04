package dev.manis.app.i18n

/**
 * Bilingual copy for the Settings root screen, status hero, Runtime subpage, and preference sheets.
 */
object ConfigCopy {
    // Settings page titles
    val PAGE_SETTINGS = LocalizedText("Settings", "设置")
    val PAGE_PROXY_SOURCES = LocalizedText("Subscriptions & Nodes", "订阅与节点")
    val PAGE_REMOTE_RULES = LocalizedText("Remote Rule Sources", "远程规则集")
    val PAGE_RUNTIME = LocalizedText("Routing & Core", "路由与内核")
    val PAGE_PROXY_DNS = LocalizedText("Proxy DNS (DoH)", "节点域名解析 (DoH)")
    val PAGE_TAILSCALE = LocalizedText("Tailscale", "Tailscale 内网")
    val PAGE_CONFIG_EDITOR = LocalizedText("Config Backup & Editor", "配置备份与编辑")
    val PAGE_UPDATES = LocalizedText("App Updates", "应用更新")

    // Common status & labels
    val UNKNOWN_VERSION = LocalizedText("Unknown", "未知")
    val SOURCES_PENDING = LocalizedText("Unapplied changes", "有未应用更改")
    val NONE_ADDED = LocalizedText("None", "未添加")
    val APPLIED_CHANGES = LocalizedText("Configuration changes applied", "已应用配置更改")
    val WORKSPACE_APPLIED = LocalizedText("Workspace applied", "已应用工作区")
    val ACTION_APPLY = LocalizedText("Apply", "应用")

    // Root settings groups
    val SECTION_PROXY_AND_NETWORK = LocalizedText("Proxy & Network", "代理与网络")
    val SECTION_PROXY_AND_NETWORK_FOOTER = LocalizedText(
        "Manage subscriptions, remote rule sets, and proxy DoH resolvers; adjust rule priority in Rules.",
        "支持订阅节点、远程规则集与节点 DoH 解析；规则匹配顺序可在「规则」页调整。",
    )
    val TAILSCALE_OFF = LocalizedText("Off", "未启用")
    val TAILSCALE_ON = LocalizedText("On", "已启用")
    val SECTION_APPEARANCE_AND_PREFS = LocalizedText("Appearance & Preferences", "外观与偏好")
    val APPEARANCE = LocalizedText("Appearance", "外观")
    val LANGUAGE = LocalizedText("Language", "语言")
    val SECTION_DATA_AND_DIAGNOSTICS = LocalizedText("Data & Diagnostics", "数据与诊断")
    val BACKUP_AND_RESTORE = LocalizedText("Backup & Restore", "备份与恢复")
    val CORE_LOGS = LocalizedText("Logs", "内核日志")
    val SECTION_ABOUT = LocalizedText("About", "关于")
    val ABOUT_MANIS = LocalizedText("About Manis", "关于 Manis")

    // Status hero card
    val HERO_CONNECTED = LocalizedText("Manis Connected", "Manis 已连接")
    val HERO_DISCONNECTED = LocalizedText("Manis Disconnected", "Manis 未连接")
    val LOCAL_VPN = LocalizedText("Local VPN", "本机 VPN")
    val HERO_TAILSCALE_READY = LocalizedText("Tailscale is ready", "Tailscale 内网已就绪")
    val HERO_EMPTY_SUBTITLE = LocalizedText("Add a subscription or node to connect", "添加订阅或节点后开启")
    val ACTION_DISCONNECT = LocalizedText("Disconnect", "断开")
    val ACTION_CONNECT = LocalizedText("Connect", "开启")
    val ACTION_ADD_SOURCES = LocalizedText("Add", "去添加")

    // Pending banner
    val PENDING_CHANGES_BANNER = LocalizedText("Configuration has unapplied changes", "配置有未应用的更改")

    // Runtime subpage
    val SECTION_ROUTING_MODE = LocalizedText("Routing Mode", "路由模式")
    val ROUTING_RULE_TITLE = LocalizedText("Rule Routing", "规则分流")
    val ROUTING_RULE_SUBTITLE = LocalizedText(
        "Route traffic as direct or proxy by rules (Recommended)",
        "按规则匹配直连或代理（推荐）",
    )
    val ROUTING_GLOBAL_TITLE = LocalizedText("Global Proxy", "全局代理")
    val ROUTING_GLOBAL_SUBTITLE = LocalizedText(
        "Forward all traffic through the selected exit node",
        "所有流量经所选出口节点转发",
    )
    val ROUTING_DIRECT_TITLE = LocalizedText("Direct Mode", "直连模式")
    val ROUTING_DIRECT_SUBTITLE = LocalizedText(
        "Connect all traffic directly without using proxy nodes",
        "全部流量直接连接，不经过代理节点",
    )
    val SECTION_RUNTIME_STATUS = LocalizedText("Runtime Status", "运行状态")
    val RUNTIME_STATUS_EMPTY_FOOTER = LocalizedText(
        "Core runtime summary will appear here once connected.",
        "开启代理后将在此展示内核运行摘要。",
    )
    val LABEL_CONNECTION_STATUS = LocalizedText("Connection", "连接状态")
    val STATUS_CONNECTED = LocalizedText("Connected", "已连接")
    val STATUS_DISCONNECTED = LocalizedText("Disconnected", "未连接")
    val LABEL_CORE_VERSION = LocalizedText("Core Version", "内核版本")
    val LABEL_WORKSPACE = LocalizedText("Workspace", "工作区")
    val LABEL_POLICY_GROUPS = LocalizedText("Policy Groups", "策略组")
    val LABEL_DEVICE_ABI = LocalizedText("Device ABI", "设备 ABI")
    val LABEL_DATA_DIR = LocalizedText("Data Directory", "数据目录")
    val SECTION_ACTIONS = LocalizedText("Actions", "操作")
    val CONFIG_RELOADED = LocalizedText("Configuration reloaded", "已重新载入配置")
    val ACTION_RELOAD_CONFIG = LocalizedText("Reload Configuration", "重新载入配置")

    // Appearance & language sheets
    val APPEARANCE_SUBTITLE = LocalizedText(
        "Saved locally and preserved across restarts",
        "本地保存，重启后自动保持",
    )
    val APPEARANCE_SYSTEM = LocalizedText("System", "跟随系统")
    val APPEARANCE_SYSTEM_SUBTITLE = LocalizedText(
        "Automatically match system light and dark mode",
        "自动匹配系统浅色与深色模式",
    )
    val LANGUAGE_SUBTITLE = LocalizedText(
        "Applies immediately and persists across restarts",
        "即时生效，重启后保持",
    )
    val LANGUAGE_SYSTEM_SUBTITLE = LocalizedText(
        "Follow Android system language",
        "自动跟随 Android 系统语言",
    )

    // Accessibility content descriptions
    val SELECTED_CONTENT_DESC = LocalizedText("Selected", "已选中")
    val CLOSE_CONTENT_DESC = LocalizedText("Close", "关闭")

    // Proxy DNS short summary
    val PROXY_DNS_SYSTEM = LocalizedText("System DNS", "本机 DNS")

    // Update status summary
    val UPDATE_CHECKING = LocalizedText("Checking…", "检查中…")
    val UPDATE_UP_TO_DATE = LocalizedText("Up to date", "已是最新")
    val UPDATE_READY = LocalizedText("Ready to install", "可安装")
    val UPDATE_FAILED = LocalizedText("Check failed", "检查失败")

    fun sourcesCount(subscriptions: Int, nodes: Int): String = selectText(
        en = "${if (subscriptions == 1) "1 sub" else "$subscriptions subs"} · ${if (nodes == 1) "1 node" else "$nodes nodes"}",
        zh = "$subscriptions 订阅 · $nodes 节点",
    )

    fun heroSourcesSubtitle(enabledSubs: Int, enabledNodes: Int): String = selectText(
        en = "${if (enabledSubs == 1) "1 subscription" else "$enabledSubs subscriptions"} · ${if (enabledNodes == 1) "1 node" else "$enabledNodes nodes"}",
        zh = "$enabledSubs 个订阅 · $enabledNodes 个节点",
    )

    fun modeRoutingLabel(mode: String): String = when (mode) {
        "global" -> selectText(en = "Global proxy", zh = "全局分流")
        "direct" -> selectText(en = "Direct mode", zh = "直连分流")
        else -> selectText(en = "Rule routing", zh = "规则分流")
    }

    fun heroConnectedSubtitle(mode: String, activeExit: String?): String =
        "${modeRoutingLabel(mode)} · ${activeExit ?: t(LOCAL_VPN)}"

    fun remoteRulesSummary(enabled: Int, total: Int): String = selectText(
        en = "$enabled / $total active",
        zh = "$enabled / $total 启用",
    )

    fun tailscaleOnWithSubnets(count: Int): String = selectText(
        en = if (count == 1) "On · 1 subnet" else "On · $count subnets",
        zh = "已启用 · $count 个子网",
    )

    fun groupCount(count: Int): String = selectText(
        en = if (count == 1) "1 group" else "$count groups",
        zh = "$count 组",
    )

    fun proxyDnsActiveCustom(count: Int): String = selectText(
        en = "$count active · Custom",
        zh = "$count 条生效 · 自定义",
    )

    fun proxyDnsActive(count: Int): String = selectText(
        en = "$count active",
        zh = "$count 条生效",
    )

    fun updateAvailable(version: String): String = selectText(
        en = "Update $version",
        zh = "新版本 $version",
    )

    fun updateDownloading(progress: Int): String = selectText(
        en = "Downloading $progress%",
        zh = "下载中 $progress%",
    )
}
