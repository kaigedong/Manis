package dev.manis.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.manis.app.data.AppLogBuffer
import dev.manis.app.data.RuleEntry
import dev.manis.app.data.Workspace
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import java.io.File

/** Structured view of a Mihomo traffic routing log line, mirroring desktop `logs/parser.rs`. */
internal data class ParsedTrafficLog(
    val protocol: String,
    val sourceAddr: String,
    val process: String?,
    val targetHost: String,
    val targetPort: String?,
    val ruleKind: String?,
    val rulePayload: String?,
    val group: String?,
    val exit: String,
) {
    val targetDisplay: String
        get() = when {
            !targetPort.isNullOrBlank() && targetHost.contains(':') && !targetHost.startsWith('[') ->
                "[$targetHost]:$targetPort"
            !targetPort.isNullOrBlank() -> "$targetHost:$targetPort"
            else -> targetHost
        }

    val ruleDisplay: String
        get() = when {
            !ruleKind.isNullOrBlank() && !rulePayload.isNullOrBlank() -> "$ruleKind $rulePayload"
            !ruleKind.isNullOrBlank() -> ruleKind
            else -> "Match"
        }
}

internal enum class LogSourceFilter { All, Kernel, App }

/** One unified log line from either Mihomo kernel or Manis app lifecycle events. */
internal data class LogEntry(
    val time: String,
    val level: String,
    val message: String,
    val source: LogSourceFilter,
    val parsedTraffic: ParsedTrafficLog? = null,
)

private val LogFilterPills = listOf("ALL", "TRAFFIC", "ERROR", "WARN", "INFO", "DEBUG")
private val LevelTagWidth = 48.dp

/**
 * Full Desktop-parity Logs workspace:
 * - Kernel & App log sources (All / Kernel / App)
 * - Structured traffic routing cards (`target -> rule -> group -> exit`)
 * - Tap any log for detail sheet + one-tap "Create Rule" prefilled from traffic logs
 * - Pause / Resume live tailing, Clear view, and Copy filtered logs
 */
@Composable
fun LogsWorkspace(onMessage: (String) -> Unit) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current
    val config = Workspace.config.value
    val policies = remember(config.groups) { policyOptions(config) }

    var rawKernel by remember { mutableStateOf(emptyList<String>()) }
    var query by rememberSaveable { mutableStateOf("") }
    var levelFilter by rememberSaveable { mutableStateOf("ALL") }
    var sourceFilter by rememberSaveable { mutableStateOf(LogSourceFilter.All) }
    var paused by rememberSaveable { mutableStateOf(false) }
    var clearedKernelLines by remember { mutableStateOf(0) }
    var loading by remember { mutableStateOf(true) }
    var selectedLog by remember { mutableStateOf<LogEntry?>(null) }
    var ruleDraft by remember { mutableStateOf<RuleEditor?>(null) }

    val appLogs = AppLogBuffer.snapshot.value

    // Tail the kernel log file while not paused.
    LaunchedEffect(paused) {
        if (paused) return@LaunchedEffect
        var stamp = Long.MIN_VALUE
        while (!paused) {
            val file = File(context.filesDir, "mihomo/core.log")
            val current = if (file.isFile) file.length() xor file.lastModified() else 0L
            if (current != stamp) {
                stamp = current
                rawKernel = withContext(Dispatchers.IO) { readKernelLog(context) }
                loading = false
            }
            delay(2_000)
        }
    }

    val filtered = remember(rawKernel, clearedKernelLines, appLogs, query, levelFilter, sourceFilter) {
        val kernelEntries = if (sourceFilter == LogSourceFilter.App) {
            emptyList()
        } else {
            val visibleRaw = if (clearedKernelLines in 1..rawKernel.size) {
                rawKernel.drop(clearedKernelLines)
            } else {
                rawKernel
            }
            visibleRaw.map(::parseKernelLogLine)
        }
        val appEntries = if (sourceFilter == LogSourceFilter.Kernel) {
            emptyList()
        } else {
            appLogs.map { item ->
                LogEntry(
                    time = item.time,
                    level = item.level,
                    message = item.message,
                    source = LogSourceFilter.App,
                    parsedTraffic = null,
                )
            }
        }
        val combined = when (sourceFilter) {
            LogSourceFilter.Kernel -> kernelEntries
            LogSourceFilter.App -> appEntries
            LogSourceFilter.All -> kernelEntries + appEntries
        }
        val matched = combined.filter { entry ->
            matchesFilter(entry, levelFilter) &&
                (query.isBlank() ||
                    entry.message.contains(query, ignoreCase = true) ||
                    entry.level.contains(query, ignoreCase = true) ||
                    (entry.parsedTraffic?.targetHost?.contains(query, ignoreCase = true) == true) ||
                    (entry.parsedTraffic?.exit?.contains(query, ignoreCase = true) == true))
        }
        matched.asReversed().take(250)
    }

    val draft = ruleDraft
    if (draft != null) {
        RuleEditorPane(
            initial = draft.entry,
            editingIndex = null,
            existing = config.ruleEntries,
            policies = policies,
            groups = config.ruleGroups,
            onCancel = { ruleDraft = null },
            onDelete = { ruleDraft = null },
            onConfirm = { entry ->
                Workspace.update { it.copy(ruleEntries = listOf(entry) + it.ruleEntries) }
                ruleDraft = null
                onMessage(tr("已从日志创建规则，点「应用」生效", "Rule created from log; tap Apply"))
            },
        )
    }

    val detail = selectedLog
    if (detail != null) {
        LogDetailDialog(
            entry = detail,
            onDismiss = { selectedLog = null },
            onCopy = {
                clipboard.setText(AnnotatedString("[${detail.time}] [${detail.level.uppercase()}] ${detail.message}"))
                onMessage(tr("已复制该条日志", "Log entry copied"))
            },
            onCreateRule = detail.parsedTraffic?.let { traffic ->
                {
                    selectedLog = null
                    ruleDraft = RuleEditor(null, ruleEntryFromTrafficLog(traffic, policies))
                }
            },
        )
    }

    Column(Modifier.fillMaxSize().background(colors.surfaceBase)) {
        ManisPageHeader(
            title = tr("日志", "Logs"),
            trailing = {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    ManisSectionAction(if (paused) tr("继续", "Resume") else tr("暂停", "Pause")) {
                        paused = !paused
                        onMessage(if (paused) tr("已暂停实时刷新", "Live tail paused") else tr("已恢复实时刷新", "Live tail resumed"))
                    }
                    ManisSectionAction(tr("清空", "Clear")) {
                        clearedKernelLines = rawKernel.size
                        AppLogBuffer.clear()
                        onMessage(tr("已清空当前日志视图", "Log view cleared"))
                    }
                    ManisSectionAction(tr("复制", "Copy")) {
                        val exported = filtered.joinToString("\n") { "[${it.time}] [${it.level.uppercase()}] ${it.message}" }
                        clipboard.setText(AnnotatedString(exported))
                        onMessage(tr("已复制 ${filtered.size} 条日志", "Copied ${filtered.size} log lines"))
                    }
                }
            },
        )
        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(
                start = ManisDimens.spaceLg,
                end = ManisDimens.spaceLg,
                bottom = ManisDimens.spaceXl,
            ),
            verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
        ) {
            item(key = "logs-source") {
                val sources = listOf(LogSourceFilter.All, LogSourceFilter.Kernel, LogSourceFilter.App)
                ManisSegmented(
                    options = listOf(tr("全部", "All"), tr("内核", "Kernel"), tr("应用", "App")),
                    selectedIndex = sources.indexOf(sourceFilter).coerceAtLeast(0),
                    onSelect = { sourceFilter = sources[it] },
                )
            }
            item(key = "logs-search") {
                ManisSearchField(
                    value = query,
                    onValueChange = { query = it },
                    placeholder = tr("搜索域名、出口、规则或关键字", "Search host, exit, rule, or keyword"),
                )
            }
            item(key = "logs-levels") {
                Row(
                    Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceXs),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    for (option in LogFilterPills) {
                        val label = when (option) {
                            "ALL" -> tr("全部", "All")
                            "TRAFFIC" -> tr("分流", "Traffic")
                            else -> option
                        }
                        ManisChip(
                            label = label,
                            selected = option == levelFilter,
                            onClick = { levelFilter = option },
                        )
                    }
                }
            }
            item(key = "logs-meta") {
                ManisMeta(
                    when {
                        loading && sourceFilter != LogSourceFilter.App -> tr("正在读取日志…", "Loading logs…")
                        paused -> tr("${filtered.size} 条 · 已暂停 · 点击日志查看详情或建规则", "${filtered.size} entries · Paused · Tap for details")
                        else -> tr("${filtered.size} 条 · 最新在最上 · 点击查看详情或建规则", "${filtered.size} entries · Newest first · Tap for details")
                    },
                )
            }
            if (filtered.isEmpty()) {
                item(key = "logs-empty") {
                    ManisCard {
                        ManisMeta(
                            when {
                                loading && sourceFilter != LogSourceFilter.App -> tr("正在读取日志…", "Loading logs…")
                                rawKernel.isEmpty() && appLogs.isEmpty() -> tr("暂无日志：连接一次 VPN 后生成。", "No logs yet; connect VPN to start logging.")
                                else -> tr("没有符合当前筛选的结果", "No logs match the current filter.")
                            },
                        )
                    }
                }
            } else {
                itemsIndexed(filtered, key = { index, entry -> "$index-${entry.time}-${entry.message.hashCode()}" }) { _, entry ->
                    LogLineCard(entry = entry, onClick = { selectedLog = entry })
                }
            }
        }
    }
}

/** Renders structured routing cards for Mihomo traffic logs and crisp mono rows for other logs. */
@Composable
private fun LogLineCard(
    entry: LogEntry,
    onClick: () -> Unit,
) {
    val colors = LocalManisColors.current
    val traffic = entry.parsedTraffic
    Surface(
        onClick = onClick,
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(ManisDimens.radiusRow),
        color = colors.surfaceElevated,
        border = BorderStroke(0.5.dp, colors.outlineSubtle),
    ) {
        Column(
            Modifier
                .fillMaxWidth()
                .padding(horizontal = ManisDimens.spaceMd, vertical = ManisDimens.spaceSm),
            verticalArrangement = Arrangement.spacedBy(5.dp),
        ) {
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceXs),
            ) {
                Text(
                    entry.time,
                    style = ManisType.data.copy(fontSize = 11.sp),
                    color = colors.textTertiary,
                    maxLines = 1,
                )
                LevelTag(entry.level)
                if (entry.source == LogSourceFilter.App) {
                    ManisPill("APP", ManisTone.Accent)
                }
                if (traffic != null) {
                    ManisPill(traffic.protocol, ManisTone.Neutral)
                    if (!traffic.process.isNullOrBlank()) {
                        ManisPill(traffic.process, ManisTone.Neutral)
                    }
                }
            }
            if (traffic != null) {
                Text(
                    text = traffic.targetDisplay,
                    style = ManisType.data.copy(fontSize = 13.sp, fontWeight = FontWeight.Medium),
                    color = colors.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                ManisRouteChain(
                    rule = traffic.ruleDisplay,
                    group = traffic.group,
                    exit = traffic.exit,
                    latency = null,
                    direct = traffic.exit.equals("DIRECT", ignoreCase = true),
                    rejected = traffic.exit.equals("REJECT", ignoreCase = true),
                )
            } else {
                Text(
                    entry.message,
                    style = ManisType.data.copy(fontSize = 12.sp),
                    color = colors.textSecondary,
                    maxLines = 4,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
private fun LogDetailDialog(
    entry: LogEntry,
    onDismiss: () -> Unit,
    onCopy: () -> Unit,
    onCreateRule: (() -> Unit)?,
) {
    val colors = LocalManisColors.current
    val traffic = entry.parsedTraffic
    ManisDialog(
        title = if (traffic != null) tr("分流日志详情", "Traffic Log Detail") else tr("日志详情", "Log Detail"),
        subtitle = "${entry.time} · ${entry.level.uppercase()}",
        onDismiss = onDismiss,
        actions = {
            ManisButton(tr("复制", "Copy"), onClick = onCopy)
            Spacer(Modifier.weight(1f))
            if (onCreateRule != null) {
                ManisButton(tr("新建规则", "Create Rule"), primary = true, onClick = onCreateRule)
            } else {
                ManisButton(tr("关闭", "Close"), primary = true, onClick = onDismiss)
            }
        },
    ) {
        if (traffic != null) {
            ManisInfoRow(tr("协议", "Protocol"), traffic.protocol)
            ManisInfoRow(tr("目标", "Target"), traffic.targetDisplay)
            ManisInfoRow(tr("来源", "Source"), traffic.sourceAddr)
            traffic.process?.let { ManisInfoRow(tr("进程", "Process"), it) }
            ManisInfoRow(tr("命中规则", "Rule"), traffic.ruleDisplay)
            traffic.group?.let { ManisInfoRow(tr("策略组", "Group"), it) }
            ManisInfoRow(tr("出口", "Exit"), traffic.exit)
            ManisDivider()
        }
        Text(
            text = entry.message,
            style = ManisType.data.copy(fontSize = 12.sp),
            color = colors.textSecondary,
        )
    }
}

@Composable
private fun LevelTag(level: String) {
    val colors = LocalManisColors.current
    val foreground = levelColor(level, colors)
    val background = when (level.lowercase()) {
        "error", "fatal" -> colors.statusErrorSoft
        "warning", "warn" -> colors.statusWarningSoft
        "debug" -> colors.routeSoft
        "trace" -> colors.surfaceLow
        else -> colors.logInfo.copy(alpha = 0.12f)
    }
    Box(
        Modifier
            .width(LevelTagWidth)
            .height(20.dp)
            .clip(RoundedCornerShape(ManisDimens.radiusBadge))
            .background(background),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            level.uppercase().take(5),
            style = ManisType.data.copy(fontSize = 10.5.sp, fontWeight = FontWeight.SemiBold),
            color = foreground,
            maxLines = 1,
            overflow = TextOverflow.Clip,
        )
    }
}

private fun matchesFilter(entry: LogEntry, filter: String): Boolean = when (filter) {
    "ALL" -> true
    "TRAFFIC" -> entry.parsedTraffic != null
    "ERROR" -> entry.level.lowercase() in setOf("error", "fatal")
    "WARN" -> entry.level.lowercase() in setOf("warn", "warning")
    else -> entry.level.equals(filter, ignoreCase = true)
}

private fun levelColor(level: String, colors: ManisColors): Color = when (level.lowercase()) {
    "error", "fatal" -> colors.statusError
    "warning", "warn" -> colors.statusWarning
    "debug" -> colors.logDebug
    "trace" -> colors.logTrace
    else -> colors.logInfo
}

private val LOG_TIME = Regex("time=\"([^\"]*)\"")
private val LOG_LEVEL = Regex("level=\"?([A-Za-z]+)\"?")
private val LOG_MESSAGE = Regex("msg=\"(.*)\"$")

internal fun parseKernelLogLine(line: String): LogEntry = runCatching {
    val time = LOG_TIME.find(line)?.groupValues?.get(1).orEmpty()
    val level = LOG_LEVEL.find(line)?.groupValues?.get(1) ?: "info"
    val rawMessage = LOG_MESSAGE.find(line)?.groupValues?.get(1) ?: line
    val message = displayMessage(rawMessage)
    LogEntry(
        time = formatTime(time),
        level = level,
        message = message,
        source = LogSourceFilter.Kernel,
        parsedTraffic = parseMihomoTrafficLog(message),
    )
}.getOrElse {
    val message = displayMessage(line)
    LogEntry("--:--:--", "info", message, LogSourceFilter.Kernel, parseMihomoTrafficLog(message))
}

/**
 * Parses standard Mihomo routing log lines, mirroring desktop `crates/manis-ui/src/app/logs/parser.rs`:
 * `[TCP] 172.19.0.1:51702 --> api.openai.com:443 match DomainSuffix(openai.com) using AI[US 01]`
 */
internal fun parseMihomoTrafficLog(payload: String): ParsedTrafficLog? {
    val trimmed = payload.trim()
    if (!trimmed.startsWith('[')) return null
    val closeProto = trimmed.indexOf(']')
    if (closeProto <= 1) return null
    val protocol = trimmed.substring(1, closeProto).trim()
    if (protocol != "TCP" && protocol != "UDP") return null

    val afterProto = trimmed.substring(closeProto + 1).trimStart()
    val arrowSep = when {
        " --> " in afterProto -> " --> "
        " -> " in afterProto -> " -> "
        else -> return null
    }
    val srcPart = afterProto.substringBefore(arrowSep).trim()
    val afterArrow = afterProto.substringAfter(arrowSep)
    val (sourceAddr, process) = splitSourceAndProcess(srcPart)
    if (sourceAddr.isEmpty()) return null

    val usingIdx = afterArrow.lastIndexOf(" using ")
    if (usingIdx < 0) return null
    val targetAndRule = afterArrow.substring(0, usingIdx)
    val usingPart = afterArrow.substring(usingIdx + " using ".length).trim()
    if (usingPart.isEmpty()) return null

    val matchIdx = targetAndRule.indexOf(" match ")
    val targetRaw = (if (matchIdx >= 0) targetAndRule.substring(0, matchIdx) else targetAndRule).trim()
    val ruleRaw = if (matchIdx >= 0) targetAndRule.substring(matchIdx + " match ".length).trim() else null
    if (targetRaw.isEmpty()) return null

    val (targetHost, targetPort) = splitHostAndPort(targetRaw)
    if (targetHost.isEmpty()) return null
    val (ruleKind, rulePayload) = parseRuleExpression(ruleRaw)
    val (group, exit) = splitGroupAndExit(usingPart)
    if (exit.isEmpty()) return null

    return ParsedTrafficLog(
        protocol = protocol,
        sourceAddr = sourceAddr,
        process = process,
        targetHost = targetHost,
        targetPort = targetPort,
        ruleKind = ruleKind,
        rulePayload = rulePayload,
        group = group,
        exit = exit,
    )
}

/** Builds a prefilled [RuleEntry] from a parsed traffic log line, mirroring desktop `rule_draft_from_traffic_log`. */
internal fun ruleEntryFromTrafficLog(parsed: ParsedTrafficLog, policies: List<String>): RuleEntry {
    val host = parsed.targetHost.trim('[', ']')
    val (kind, value) = when {
        host.count { it == ':' } >= 2 -> "IP6-CIDR" to "$host/128"
        Regex("^\\d{1,3}(\\.\\d{1,3}){3}$").matches(host) -> "IP-CIDR" to "$host/32"
        else -> "DOMAIN-SUFFIX" to host
    }
    val preferredPolicy = listOfNotNull(parsed.group, parsed.exit)
        .firstOrNull { candidate -> candidate in policies }
        ?: if ("DIRECT" in policies) "DIRECT" else policies.firstOrNull() ?: "DIRECT"
    return RuleEntry(kind = kind, value = value, policy = preferredPolicy)
}

private fun splitSourceAndProcess(src: String): Pair<String, String?> {
    if (src.endsWith(')')) {
        val open = src.indexOf('(')
        if (open > 0) {
            val addr = src.substring(0, open).trim()
            val proc = src.substring(open + 1, src.length - 1).trim()
            if (addr.isNotEmpty() && proc.isNotEmpty()) return addr to proc
        }
    }
    return src to null
}

private fun splitHostAndPort(target: String): Pair<String, String?> {
    if (target.startsWith('[')) {
        val close = target.indexOf(']')
        if (close > 1) {
            val host = target.substring(1, close)
            val port = target.substring(close + 1).removePrefix(":").takeIf { it.isNotEmpty() }
            return host to port
        }
    }
    val colon = target.lastIndexOf(':')
    if (colon > 0) {
        val host = target.substring(0, colon)
        val port = target.substring(colon + 1)
        if (host.isNotEmpty() && port.isNotEmpty() && port.all(Char::isDigit)) {
            return host to port
        }
    }
    return target to null
}

private fun parseRuleExpression(expr: String?): Pair<String?, String?> {
    if (expr.isNullOrBlank()) return null to null
    val open = expr.indexOf('(')
    if (open > 0 && expr.endsWith(')')) {
        val kind = expr.substring(0, open).trim()
        val payload = expr.substring(open + 1, expr.length - 1).trim().takeIf { it.isNotEmpty() }
        return kind to payload
    }
    return expr.trim() to null
}

private fun splitGroupAndExit(usingPart: String): Pair<String?, String> {
    val open = usingPart.indexOf('[')
    if (open > 0 && usingPart.endsWith(']')) {
        val group = usingPart.substring(0, open).trim().takeIf { it.isNotEmpty() && it != "全局" }
        val inner = usingPart.substring(open + 1, usingPart.length - 1).trim()
        if (inner.isNotEmpty()) {
            val exit = inner.substringAfterLast('[').trimEnd(']').trim()
            return group to exit
        }
    }
    return null to usingPart
}

private fun displayMessage(message: String): String =
    TAILSCALE_KEY_REGEX.replace(message, "<redacted-key>")
        .replace(MANIS_GLOBAL_GROUP_NAME, "全局")
        .replace(MANIS_EXIT_IP_PROBE_GROUP_NAME, "出口探测")

private fun formatTime(time: String): String {
    if (time.isBlank()) return "--:--:--"
    val clock = time.substringAfter('T', "")
    return if (clock.length >= 8) clock.take(8) else time.takeLast(8)
}

private val TAILSCALE_KEY_REGEX = Regex("""tskey-[^\s"',)\]]+""", RegexOption.IGNORE_CASE)

private fun readKernelLog(context: android.content.Context): List<String> {
    val file = File(context.filesDir, "mihomo/core.log")
    if (!file.isFile) return emptyList()
    return runCatching {
        val maxBytes = 512 * 1024
        val length = file.length()
        val from = (length - maxBytes).coerceAtLeast(0)
        java.io.RandomAccessFile(file, "r").use { handle ->
            handle.seek(from)
            val bytes = ByteArray((length - from).toInt())
            handle.readFully(bytes)
            bytes.toString(Charsets.UTF_8)
                .lineSequence()
                .drop(if (from > 0) 1 else 0)
                .filter { it.isNotBlank() }
                .map { TAILSCALE_KEY_REGEX.replace(it, "<redacted-key>") }
                .toList()
                .takeLast(300)
        }
    }.getOrDefault(listOf(tr("日志读取失败", "Failed to read logs")))
}
