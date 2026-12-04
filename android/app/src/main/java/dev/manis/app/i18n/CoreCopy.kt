package dev.manis.app.i18n

import org.json.JSONObject

/**
 * Bilingual copy for Android VPN service, Mihomo core lifecycle, controller API, caches,
 * config transfer, updates, and structured native compile warnings.
 */
object CoreCopy {
    // VPN Service
    val VPN_ADD_SOURCE_FIRST = LocalizedText(
        "Add a subscription, node, or enable built-in Tailscale first",
        "先添加一个订阅、节点，或启用内置 Tailscale",
    )
    val VPN_INTERFACE_UNAVAILABLE = LocalizedText("VPN interface unavailable", "VPN 接口不可用")
    val VPN_CORE_START_FAILED = LocalizedText("Failed to start core", "内核启动失败")
    val VPN_START_FAILED = LocalizedText("Failed to start VPN", "VPN 启动失败")
    val VPN_APPLY_FAILED = LocalizedText("Failed to apply configuration", "配置应用失败")
    val VPN_PERMISSION_REVOKED = LocalizedText("VPN permission was revoked by the system", "系统撤销了 VPN 授权")
    val VPN_INTERFACE_NOT_CREATED = LocalizedText("Android did not establish a VPN interface", "Android 未建立 VPN 接口")
    val VPN_NOTIFICATION_TITLE = LocalizedText("Manis is routing traffic", "Manis 正在接管网络")
    val VPN_NOTIFICATION_TEXT = LocalizedText("VPN routing is active", "VPN 路由已启用")

    // CoreController
    val TAILSCALE_NEEDS_AUTH = LocalizedText(
        "Authentication required: save a valid Tailscale Auth Key or reset device state to re-register.",
        "需要认证：请输入有效的 Tailscale Auth Key 后保存，或重置设备状态重新注册。",
    )
    val TAILSCALE_EXIT_NODE_FAILED = LocalizedText("Exit Node configuration failed", "Exit Node 配置失败")
    val CORE_FAILED_TO_START = LocalizedText("Mihomo failed to start", "Mihomo 未能启动")
    val CORE_LOG_FAILED_TO_START = LocalizedText("Mihomo core failed to start", "Mihomo 内核未能启动")

    // ControllerApi
    val NO_REFRESHABLE_SUBSCRIPTIONS = LocalizedText(
        "No refreshable subscriptions in the core",
        "内核里没有可刷新的订阅",
    )
    val EXIT_IP_EMPTY = LocalizedText("No exit IP returned", "未返回出口 IP")
    val EXIT_IP_PROBE_FAILED = LocalizedText("Exit IP probe failed", "出口 IP 探测失败")

    // Data / caches / transfer / updates
    val CONFIG_CONTENT_EMPTY = LocalizedText("Configuration content is empty", "配置内容为空")
    val UNNAMED_NODE = LocalizedText("Unnamed Node", "未命名节点")
    val NO_VALID_RULES_PARSED = LocalizedText("No valid rules parsed", "未解析到有效规则")
    val NETWORK_ERROR = LocalizedText("Network error", "网络错误")
    val DOWNLOAD_FAILED = LocalizedText("Download failed", "下载失败")
    val REMOTE_RULES_TOO_LARGE = LocalizedText("Rule set exceeds 4 MB", "规则集超过 4 MB")
    val SUBSCRIPTION_TOO_LARGE = LocalizedText("Subscription exceeds 8 MB", "订阅超过 8 MB")
    val UPDATE_CHECKSUM_MISMATCH = LocalizedText(
        "Update package verification failed; please try again later",
        "更新包校验失败，请稍后重试",
    )
    val UPDATE_REPLACE_FAILED = LocalizedText("Could not replace previous update package", "无法替换旧的更新包")
    val UPDATE_MISSING_CHECKSUM = LocalizedText(
        "Update package is missing its SHA-256 checksum file",
        "更新包缺少 SHA-256 校验文件",
    )
    val UPDATE_CHECK_FAILED = LocalizedText("Failed to check for updates", "检查更新失败")

    fun tailscaleExitNodeFailed(reason: String): String =
        if (reason.isEmpty()) t(TAILSCALE_EXIT_NODE_FAILED)
        else selectText(en = "Exit Node failed: $reason", zh = "Exit Node 失败：$reason")

    fun runtimeSummary(providers: Int, nodes: Int, rules: Int): String = selectText(
        en = "$providers sub · $nodes nodes · $rules rules",
        zh = "$providers 个订阅 · $nodes 个节点 · $rules 条规则",
    )

    fun coreBinaryMissing(binary: String): String = selectText(
        en = "Bundled Mihomo core is missing ($binary)",
        zh = "打包的 Mihomo 内核缺失（$binary）",
    )

    fun logCoreReloaded(summary: String): String = selectText(
        en = "Reloaded core configuration ($summary)",
        zh = "已重载内核配置（$summary）",
    )

    fun logCoreStarted(pid: Int, summary: String): String = selectText(
        en = "Mihomo core started (PID $pid · $summary)",
        zh = "Mihomo 内核已启动（PID $pid · $summary）",
    )

    fun logCoreRenderOrStartFailed(detail: String?): String = selectText(
        en = "Core config render or launch failed: $detail",
        zh = "内核配置渲染或启动失败：$detail",
    )

    fun subscriptionRefreshFailure(name: String, detail: String?): String = selectText(
        en = "$name: $detail",
        zh = "$name：$detail",
    )

    fun subscriptionsRefreshed(count: Int): String = selectText(
        en = "Refreshed $count subscriptions",
        zh = "已重新拉取 $count 个订阅",
    )

    fun subscriptionsPartialFailure(firstFailure: String): String = selectText(
        en = "Some subscriptions failed to refresh: $firstFailure",
        zh = "部分订阅刷新失败：$firstFailure",
    )

    fun controllerError(code: Int, detail: String?): String = selectText(
        en = detail?.let { "Controller returned $code: $it" } ?: "Controller returned $code",
        zh = detail?.let { "控制器返回 $code：$it" } ?: "控制器返回 $code",
    )

    fun unsupportedConfigFormat(format: String): String = selectText(
        en = "Unsupported configuration format: $format",
        zh = "不支持的配置格式：$format",
    )

    fun defaultSubscriptionName(number: Int): String = selectText(
        en = "Subscription $number",
        zh = "订阅 $number",
    )

    fun defaultRemoteRuleSetName(number: Int): String = selectText(
        en = "Remote rule set $number",
        zh = "远程规则集 $number",
    )

    fun logRemoteRuleUpdated(name: String, count: Int): String = selectText(
        en = "Updated remote rule set \"$name\": $count rules",
        zh = "已更新远程规则集「$name」：$count 条规则",
    )

    fun logRemoteRuleFailed(name: String, detail: String?): String = selectText(
        en = "Remote rule set \"$name\" refresh failed: ${detail ?: t(NETWORK_ERROR)}",
        zh = "远程规则集「$name」刷新失败：${detail ?: t(NETWORK_ERROR)}",
    )

    fun remoteRuleFailure(name: String, detail: String?): String = selectText(
        en = "$name: ${detail ?: t(DOWNLOAD_FAILED)}",
        zh = "$name：${detail ?: t(DOWNLOAD_FAILED)}",
    )

    fun subscriptionFailure(label: String, detail: String?): String = selectText(
        en = "$label: ${detail ?: t(DOWNLOAD_FAILED)}",
        zh = "$label：${detail ?: t(DOWNLOAD_FAILED)}",
    )

    fun logSubscriptionFailed(label: String, detail: String?): String = selectText(
        en = "Subscription \"$label\" refresh failed: ${detail ?: t(DOWNLOAD_FAILED)}",
        zh = "订阅「$label」刷新失败：${detail ?: t(DOWNLOAD_FAILED)}",
    )

    fun subscriptionNotClash(label: String): String = selectText(
        en = "$label: not a Clash subscription (missing proxies)",
        zh = "$label：不是 Clash 订阅（未找到 proxies）",
    )

    fun logSubscriptionUpdated(label: String, nodeCount: Int, dohCount: Int): String = selectText(
        en = "Updated subscription \"$label\": $nodeCount nodes" +
            if (dohCount > 0) " · $dohCount DoH" else "",
        zh = "已更新订阅「$label」：$nodeCount 个节点" +
            if (dohCount > 0) " · $dohCount 条 DoH" else "",
    )

    fun logDiscoveredSubscriptionDns(count: Int): String = selectText(
        en = "Discovered $count proxy DoH resolvers from subscriptions",
        zh = "已从订阅发现 $count 条节点 DoH 解析器",
    )

    fun updateDownloadHttpError(code: Int): String = selectText(
        en = "Download failed: HTTP $code",
        zh = "下载失败：HTTP $code",
    )

    fun updateDownloadIncomplete(copied: Long, total: Long): String = selectText(
        en = "Incomplete download: $copied/$total bytes",
        zh = "下载不完整：$copied/$total 字节",
    )

    fun githubHttpError(code: Int): String {
        val rateLimited = code == 403 || code == 429
        return selectText(
            en = if (rateLimited) "GitHub returned HTTP $code (API rate limit may apply)" else "GitHub returned HTTP $code",
            zh = if (rateLimited) "GitHub 返回 HTTP $code（GitHub API 可能已限流）" else "GitHub 返回 HTTP $code",
        )
    }

    /**
     * Localizes a structured warning entry emitted by `crates/manis-android` (`warning_items`).
     *
     * Returns `null` for unrecognized codes so callers can fall back to the English `warnings`
     * string emitted by the native compiler.
     */
    fun formatCompileWarning(item: JSONObject): String? = formatCompileWarning(
        code = item.optString("code"),
        stringArg = { key -> item.optString(key) },
        nullableStringArg = { key -> item.optNullableString(key) },
        intArg = { key -> item.optInt(key) },
    )

    internal fun formatCompileWarning(
        code: String,
        stringArg: (String) -> String = { "" },
        nullableStringArg: (String) -> String? = { null },
        intArg: (String) -> Int = { 0 },
    ): String? {
        return when (code) {
            "invalid_system_dns" -> {
                val value = stringArg("value")
                selectText(
                    en = "System DNS $value is invalid and was ignored",
                    zh = "系统 DNS $value 无效，已忽略",
                )
            }
            "invalid_subscription_url" -> {
                val label = nullableStringArg("name") ?: defaultSubscriptionName(intArg("index"))
                selectText(
                    en = "$label: invalid subscription URL, skipped",
                    zh = "$label：订阅地址无效，已跳过",
                )
            }
            "duplicate_node_name" -> {
                val name = stringArg("name")
                selectText(
                    en = "Node $name: duplicate name, skipped",
                    zh = "节点 $name：名称重复，已跳过",
                )
            }
            "invalid_node_link" -> {
                val index = intArg("index")
                selectText(
                    en = "Node $index: invalid share link, skipped",
                    zh = "节点 $index：分享链接无效，已跳过",
                )
            }
            "policy_group_disabled_subscription" -> {
                val group = stringArg("group")
                val index = intArg("index")
                selectText(
                    en = "Policy group $group: subscription $index is disabled and was ignored",
                    zh = "策略组 $group：订阅 $index 未启用，已忽略",
                )
            }
            "policy_group_disabled_node" -> {
                val group = stringArg("group")
                val index = intArg("index")
                selectText(
                    en = "Policy group $group: node $index is disabled and was ignored",
                    zh = "策略组 $group：节点 $index 未启用，已忽略",
                )
            }
            "policy_group_empty" -> {
                val group = stringArg("group")
                selectText(
                    en = "Policy group $group: no available members",
                    zh = "策略组 $group：没有可用成员",
                )
            }
            "policy_group_self_reference" -> {
                val group = stringArg("group")
                selectText(
                    en = "Policy group $group: cannot reference itself, ignored",
                    zh = "策略组 $group：不能引用自身，已忽略",
                )
            }
            "policy_group_missing_sub_policy" -> {
                val group = stringArg("group")
                val policy = stringArg("policy")
                selectText(
                    en = "Policy group $group: sub-policy $policy does not exist, ignored",
                    zh = "策略组 $group：子策略 $policy 不存在，已忽略",
                )
            }
            "missing_default_rule_target" -> {
                val target = stringArg("target")
                selectText(
                    en = "Default fallback policy $target does not exist; fell back to Global",
                    zh = "默认兜底策略 $target 不存在，已改走全局组",
                )
            }
            "final_rule_ignored_in_rule_group" -> {
                val group = stringArg("group")
                selectText(
                    en = "FINAL rule inside rule group $group was ignored",
                    zh = "规则组 $group 内的最终规则已忽略",
                )
            }
            "incomplete_rule_group" -> {
                val position = intArg("position")
                selectText(
                    en = "Rule group $position: missing name, ID, or policy, ignored",
                    zh = "规则组 $position：名称、ID 或策略为空，已忽略",
                )
            }
            "duplicate_rule_group_name" -> {
                val group = stringArg("group")
                selectText(
                    en = "Rule group $group: duplicate name; rules still apply by ID",
                    zh = "规则组 $group：名称重复，规则仍按 ID 生效",
                )
            }
            "remote_rule_source_empty_id" -> {
                val label = nullableStringArg("name") ?: defaultRemoteRuleSetName(intArg("index"))
                selectText(
                    en = "$label: empty ID, ignored",
                    zh = "$label：ID 为空，已忽略",
                )
            }
            "missing_policy_fallback_global" -> {
                val ownerKind = stringArg("owner_kind")
                val owner = stringArg("owner")
                val policy = stringArg("policy")
                val prefixEn = when (ownerKind) {
                    "rule_group" -> "Rule group $owner"
                    "rule" -> "Rule $owner"
                    else -> owner
                }
                val prefixZh = when (ownerKind) {
                    "rule_group" -> "规则组 $owner"
                    "rule" -> "规则 $owner"
                    else -> owner
                }
                selectText(
                    en = "$prefixEn: policy $policy does not exist; fell back to Global",
                    zh = "$prefixZh：策略 $policy 不存在，已改走全局组",
                )
            }
            "remote_rule_source_no_valid_rules" -> {
                val label = nullableStringArg("name") ?: defaultRemoteRuleSetName(intArg("index"))
                val skipped = intArg("skipped")
                selectText(
                    en = "$label: no valid rules parsed ($skipped lines skipped)",
                    zh = "$label：未解析到有效规则（$skipped 行跳过）",
                )
            }
            "duplicate_final_rule" -> {
                val rule = intArg("rule")
                selectText(
                    en = "Rule $rule: duplicate FINAL rule, ignored",
                    zh = "规则 $rule：最终规则重复，已忽略",
                )
            }
            "rule_after_final" -> {
                val rule = intArg("rule")
                selectText(
                    en = "Rule $rule: placed after FINAL rule and will never match",
                    zh = "规则 $rule：位于最终规则之后，永远不会生效",
                )
            }
            "rule_invalid_value" -> {
                val rule = intArg("rule")
                selectText(
                    en = "Rule $rule: invalid match value, ignored",
                    zh = "规则 $rule：匹配内容无效，已忽略",
                )
            }
            "rule_invalid_cidr" -> {
                val rule = intArg("rule")
                selectText(
                    en = "Rule $rule: invalid CIDR, ignored",
                    zh = "规则 $rule：CIDR 格式无效，已忽略",
                )
            }
            "rule_invalid_country_code" -> {
                val rule = intArg("rule")
                selectText(
                    en = "Rule $rule: invalid country code, ignored",
                    zh = "规则 $rule：国家代码无效，已忽略",
                )
            }
            "rule_invalid_asn" -> {
                val rule = intArg("rule")
                selectText(
                    en = "Rule $rule: invalid ASN, ignored",
                    zh = "规则 $rule：ASN 无效，已忽略",
                )
            }
            "rule_invalid_port" -> {
                val rule = intArg("rule")
                selectText(
                    en = "Rule $rule: invalid port, ignored",
                    zh = "规则 $rule：端口无效，已忽略",
                )
            }
            "rule_invalid_process_path" -> {
                val rule = intArg("rule")
                selectText(
                    en = "Rule $rule: process path missing path separator, ignored",
                    zh = "规则 $rule：进程路径缺少路径分隔符，已忽略",
                )
            }
            "rule_unsupported_kind" -> {
                val rule = intArg("rule")
                val kind = stringArg("kind")
                selectText(
                    en = "Rule $rule: unsupported kind $kind",
                    zh = "规则 $rule：不支持的类型 $kind",
                )
            }
            "qx_rule_line_diagnostic" -> {
                val line = intArg("line")
                val detail = stringArg("detail")
                selectText(
                    en = "Rule line $line: $detail",
                    zh = "规则第 $line 行：$detail",
                )
            }
            "qx_rule_missing_policy" -> {
                val policy = stringArg("policy")
                selectText(
                    en = "Rule policy $policy does not exist; fell back to Global",
                    zh = "规则策略 $policy 不存在，已改走全局组",
                )
            }
            else -> null
        }
    }

    private fun JSONObject.optNullableString(key: String): String? =
        if (isNull(key)) null else optString(key).takeIf { it.isNotBlank() }
}
