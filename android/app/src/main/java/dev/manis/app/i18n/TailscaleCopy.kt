package dev.manis.app.i18n

/**
 * Bilingual copy for the built-in Tailscale settings subpage.
 */
object TailscaleCopy {
    // Titles & tabs
    const val TOP_BAR_TITLE = "Tailscale"
    val HEADER_TITLE = LocalizedText("Tailscale", "Tailscale 内网")
    val HEADER_DESCRIPTION = LocalizedText(
        "Connects directly to your Tailnet inside Mihomo without affecting proxy rules.",
        "在内核内部直连 Tailscale 内网，不影响全局代理与国内直连。",
    )
    val TAB_INFO = LocalizedText("Info", "信息")
    val TAB_SETTINGS = LocalizedText("Settings", "设置")

    // Status badges
    val STATUS_OFF = LocalizedText("Off", "未启用")
    val STATUS_WAITING_VPN = LocalizedText("Waiting for VPN", "待连接 VPN")
    val STATUS_NEEDS_AUTH = LocalizedText("Needs auth", "需要认证")
    val STATUS_ERROR = LocalizedText("Error", "异常")
    val STATUS_CONNECTED = LocalizedText("Connected", "已连接")
    val STATUS_CONNECTING = LocalizedText("Connecting…", "连接中…")

    // Info tab
    val LABEL_DEVICE_IP = LocalizedText("This device IP", "本机 IP")
    val WAITING_FOR_IP = LocalizedText("Waiting for Tailscale IP…", "正在自动获取本机 IP…")
    val NOT_CONNECTED = LocalizedText("Not connected", "尚未连接")
    val COPY = LocalizedText("Copy", "复制")
    val IP_COPIED = LocalizedText("Tailscale IP copied", "已复制 Tailscale IP")
    val LABEL_DEVICE_NAME = LocalizedText("Device name", "设备名称")
    val LABEL_ACTIVE_ROUTES = LocalizedText("Active routes", "生效分流")
    val LABEL_EXIT_NODE = LocalizedText("Exit Node", "出口节点")
    val EXIT_NODE_NOT_USED = LocalizedText("Not used", "未启用")
    val LABEL_CONTROL_URL = LocalizedText("Control URL", "登录服务器")
    val GO_TO_SETTINGS = LocalizedText("Settings", "前往设置")
    val VIEW_LOGS = LocalizedText("View Logs", "查看内核日志")
    val CHECKING_STATUS = LocalizedText("Checking status…", "自动检测状态中…")

    // Auth section
    val SECTION_AUTH = LocalizedText("Authentication", "基础认证")
    val SECTION_AUTH_FOOTER = LocalizedText(
        "Generate an Auth Key in Tailscale Admin Console → Settings → Keys. Leave blank to keep the saved key.",
        "前往 Tailscale Admin Console → Settings → Keys 生成 Auth Key。留空保存会保留已保存的密钥；状态保存在本地，重启无需重复登录。",
    )
    val FIELD_DEVICE_NAME_OPTIONAL = LocalizedText("Device name (optional)", "设备名称（可选）")
    val FIELD_AUTH_KEY = LocalizedText("Auth Key", "Auth Key")
    val FIELD_AUTH_KEY_SAVED = LocalizedText("Auth Key (saved)", "Auth Key（已保存）")
    val SHOW = LocalizedText("Show", "显示")
    val HIDE = LocalizedText("Hide", "隐藏")
    val GET_KEY = LocalizedText("Get Key ↗", "获取 Key ↗")
    val AUTH_KEY_KEEP_PLACEHOLDER = LocalizedText(
        "Leave empty to keep saved key",
        "留空保留已保存密钥",
    )

    // Subnets section
    val SECTION_SUBNETS = LocalizedText("LAN Subnet Routes (CIDR)", "内网网段分流（CIDR）")
    val REMOVE = LocalizedText("Remove", "移除")
    val ADD = LocalizedText("Add", "添加")

    // Advanced section
    val ADVANCED_SETTINGS = LocalizedText("Advanced Settings", "高级设置")
    val SHOW_ADVANCED = LocalizedText("Show", "展开")
    val HIDE_ADVANCED = LocalizedText("Hide", "收起")
    val FIELD_EXIT_NODE_OPTIONAL = LocalizedText("Exit Node (optional)", "使用出口节点（可选）")
    val FIELD_CONTROL_URL = LocalizedText(
        "Custom Login Server (Control URL)",
        "自定义登录服务器（Control URL）",
    )
    val RESET_WARNING = LocalizedText(
        "Deletes local tailscaled.state and re-authenticates on next start.",
        "将清除本地 tailscaled.state，下次连接会重新向 Tailscale 注册设备。",
    )
    val RESETTING = LocalizedText("Resetting…", "重置中…")
    val CONFIRM_RESET = LocalizedText("Confirm Reset", "确认重置")
    val RESET_SUCCESS = LocalizedText("Tailscale device state cleared", "已重置 Tailscale 设备状态")
    val RESET_FAILED = LocalizedText("Failed to clear Tailscale state", "清除 Tailscale 状态失败")
    val RESET_TITLE = LocalizedText("Reset device state", "重置设备状态 / 退出登录")
    val RESET_DESCRIPTION = LocalizedText(
        "Delete local tailscaled.state when switching accounts or Headscale",
        "删除本地 tailscaled.state（更换账号或自建 Headscale 时使用）",
    )
    val RESET_ACTION = LocalizedText("Reset", "重置")

    // Save & status feedback
    val FIRST_SETUP_NOTICE = LocalizedText(
        "Enter an Auth Key above, then tap Save & Connect.",
        "首次启用请先填写 Auth Key，再点击「保存并连接」。",
    )
    val SAVE_AND_APPLY = LocalizedText("Save & Apply", "保存并应用")
    val SAVE_AND_CONNECT = LocalizedText("Save & Connect", "保存并连接")
    val SAVED_AND_APPLIED = LocalizedText(
        "Tailscale settings saved and applied",
        "Tailscale 配置已保存并应用",
    )
    val ENABLED_MESSAGE = LocalizedText("Built-in Tailscale enabled", "已开启内置 Tailscale")
    val DISABLED_MESSAGE = LocalizedText("Built-in Tailscale disabled", "已关闭内置 Tailscale")

    // Validation errors
    val ERROR_INVALID_CIDR = LocalizedText(
        "Invalid CIDR format (e.g. 192.168.1.0/24)",
        "网段格式无效，请输入合法 CIDR（如 192.168.1.0/24）",
    )
    val ERROR_SUBNET_ALREADY_COVERED = LocalizedText(
        "This subnet is already covered",
        "该子网已在列表中或已默认包含",
    )
    val ERROR_INVALID_AUTH_KEY = LocalizedText(
        "Auth key contains invalid whitespace or control characters",
        "Auth Key 不能包含空白或控制字符",
    )
    val ERROR_INVALID_HOSTNAME = LocalizedText(
        "Hostname must be 1–63 lowercase letters, digits, or hyphens",
        "设备名仅支持小写字母、数字与短横线（1–63 位，不能以 - 开头或结尾）",
    )
    val ERROR_INVALID_EXIT_NODE = LocalizedText("Invalid Exit Node value", "出口节点格式无效")
    val ERROR_INVALID_CONTROL_URL = LocalizedText(
        "Control URL must start with https:// or http:// and include a valid host",
        "自定义登录服务器须为有效的 https:// 或 http:// 地址",
    )

    fun errorMaxSubnets(max: Int): String = selectText(
        en = "Up to $max subnets are supported",
        zh = "最多支持 $max 条内网子网",
    )

    fun defaultRoutesSummary(ipv4Cidr: String, ipv6Cidr: String): String = selectText(
        en = "$ipv4Cidr · $ipv6Cidr · tailnet *.ts.net",
        zh = "$ipv4Cidr · $ipv6Cidr · 本组网 *.ts.net",
    )

    fun subnetsFooter(ipv4Cidr: String, ipv6Cidr: String): String = selectText(
        en = "$ipv4Cidr, $ipv6Cidr, and *.ts.net hosts resolving to Tailscale IPs are routed automatically (public Funnel hosts use normal rules). Add LAN CIDRs like 192.168.1.0/24 below.",
        zh = "开启时 $ipv4Cidr、$ipv6Cidr 及解析到内网 IP 的 *.ts.net 自动置顶分流（外部公网 Funnel 仍走正常分流）；可额外添加家庭或公司子网（如 192.168.1.0/24）。",
    )
}
