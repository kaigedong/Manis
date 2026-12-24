package dev.manis.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.manis.app.core.AuditResultModel
import dev.manis.app.core.DnsQueryResultModel
import dev.manis.app.core.ExplainResultModel
import dev.manis.app.core.ManisServiceClient
import kotlinx.coroutines.launch

/**
 * Manis 3.0 Diagnostics Center — 100% desktop parity on Android:
 *
 * 1. **Explain**: Full `Rule Source -> Matched Expression -> Policy Group -> Resolved Exit` trace
 * 2. **DNS**: Live Mihomo `/dns/query` lookup with Fake-IP detection badge
 * 3. **Audit**: Split-routing and unexpected `DIRECT` leak scanner across live connections & logs
 * 4. **Logs**: Structured kernel & app diagnostic logs (zero secrets)
 */
@Composable
fun DiagnosticsWorkspace(onMessage: (String) -> Unit) {
    val colors = LocalManisColors.current
    var activeTab by rememberSaveable { mutableIntStateOf(0) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(colors.surfaceBase),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = ManisDimens.spaceLg, vertical = ManisDimens.spaceMd),
            verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
        ) {
            Text(
                tr("诊断中心", "Diagnostics"),
                style = ManisType.pageTitle,
                color = colors.textPrimary,
            )
            ManisSegmented(
                options = listOf(
                    tr("路由解释", "Explain"),
                    "DNS",
                    tr("分流审计", "Audit"),
                    tr("日志", "Logs"),
                ),
                selectedIndex = activeTab,
                onSelect = { activeTab = it },
            )
        }

        Box(Modifier.weight(1f).fillMaxWidth()) {
            when (activeTab) {
                0 -> ExplainPane(onMessage = onMessage)
                1 -> DnsProbePane(onMessage = onMessage)
                2 -> AuditPane(onMessage = onMessage)
                else -> LogsWorkspace(onMessage = onMessage)
            }
        }
    }
}

@Composable
private fun ExplainPane(onMessage: (String) -> Unit) {
    val colors = LocalManisColors.current
    val scope = rememberCoroutineScope()
    var target by rememberSaveable { mutableStateOf("") }
    var process by rememberSaveable { mutableStateOf("") }
    var portText by rememberSaveable { mutableStateOf("") }
    var loading by remember { mutableStateOf(false) }
    var result by remember { mutableStateOf<ExplainResultModel?>(null) }
    var error by remember { mutableStateOf<String?>(null) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = ManisDimens.spaceLg, vertical = ManisDimens.spaceSm),
        verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
    ) {
        ManisCard {
            Text(
                tr("路由真值解释器", "Route Truth Explainer"),
                style = ManisType.sectionTitle,
                color = colors.textPrimary,
            )
            Text(
                tr(
                    "输入任意域名或 IP（可选应用进程名和端口），实时演算命中的规则源、策略组与最终出口。",
                    "Enter any domain or IP (plus optional process/port) to trace exact rule match, policy group, and exit node.",
                ),
                style = ManisType.body,
                color = colors.textSecondary,
            )
            ManisTextField(
                value = target,
                onValueChange = { target = it; error = null },
                placeholder = tr("目标域名或 IP，例如 api.openai.com", "Target host or IP, e.g. api.openai.com"),
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
            ) {
                Box(Modifier.weight(1.4f)) {
                    ManisTextField(
                        value = process,
                        onValueChange = { process = it },
                        placeholder = tr("进程/包名（可选）", "Process / Pkg (optional)"),
                    )
                }
                Box(Modifier.weight(0.8f)) {
                    ManisTextField(
                        value = portText,
                        onValueChange = { portText = it.filter(Char::isDigit).take(5) },
                        placeholder = tr("端口", "Port"),
                    )
                }
            }
            ManisPrimaryButton(
                label = if (loading) tr("演算中…", "Tracing…") else tr("解释路由", "Explain Route"),
                enabled = !loading && target.trim().isNotEmpty(),
                onClick = {
                    val host = target.trim()
                    if (host.isEmpty()) return@ManisPrimaryButton
                    loading = true
                    error = null
                    scope.launch {
                        val res = ManisServiceClient.explainRoute(
                            target = host,
                            process = process.trim().ifBlank { null },
                            port = portText.toIntOrNull(),
                        )
                        loading = false
                        if (res.ok && res.data != null) {
                            result = res.data
                        } else {
                            error = res.errorMessage ?: tr("路由解释失败", "Route explain failed")
                            onMessage(error!!)
                        }
                    }
                },
                modifier = Modifier.fillMaxWidth(),
            )
            error?.let {
                Text(it, style = ManisType.metadata, color = colors.statusError)
            }
        }

        result?.let { explain ->
            ManisCard(borderColor = colors.routeTrace.copy(alpha = 0.45f)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        explain.target,
                        style = ManisType.data.copy(fontWeight = FontWeight.SemiBold),
                        color = colors.textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Box(
                        modifier = Modifier
                            .clip(RoundedCornerShape(ManisDimens.radiusBadge))
                            .background(colors.routeSoft)
                            .padding(horizontal = 8.dp, vertical = 4.dp),
                    ) {
                        Text(
                            explain.routingMode.uppercase(),
                            style = ManisType.metadata.copy(fontWeight = FontWeight.SemiBold),
                            color = colors.routeTrace,
                        )
                    }
                }

                // 3-segment Route Truth Chain
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(ManisDimens.radiusControl))
                        .background(colors.surfaceLow)
                        .padding(ManisDimens.spaceMd),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    TruthStepRow(
                        step = tr("1. 命中规则", "1. Matched Rule"),
                        value = explain.matchedRule ?: explain.matchedSource,
                        highlight = colors.routeTrace,
                    )
                    HorizontalDivider(thickness = 1.dp, color = colors.outlineSubtle)
                    TruthStepRow(
                        step = tr("2. 目标策略", "2. Policy Group"),
                        value = explain.targetPolicy.ifBlank { "DIRECT" },
                        highlight = colors.actionPrimary,
                    )
                    HorizontalDivider(thickness = 1.dp, color = colors.outlineSubtle)
                    TruthStepRow(
                        step = tr("3. 最终出口", "3. Resolved Exit"),
                        value = explain.resolvedExit ?: explain.targetPolicy.ifBlank { "DIRECT" },
                        highlight = colors.statusSuccess,
                    )
                }

                if (explain.resolvedIps.isNotEmpty()) {
                    Text(
                        tr("解析 IP", "Resolved IPs") + ": " + explain.resolvedIps.joinToString(", "),
                        style = ManisType.data,
                        color = colors.textSecondary,
                    )
                }
                for (note in explain.notes) {
                    Text(note, style = ManisType.metadata, color = colors.textSecondary)
                }
            }
        }
        Spacer(Modifier.height(ManisDimens.spaceXl))
    }
}

@Composable
private fun TruthStepRow(
    step: String,
    value: String,
    highlight: androidx.compose.ui.graphics.Color,
) {
    val colors = LocalManisColors.current
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(step, style = ManisType.metadata, color = colors.textSecondary)
        Text(
            value,
            style = ManisType.data.copy(fontWeight = FontWeight.SemiBold),
            color = highlight,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun DnsProbePane(onMessage: (String) -> Unit) {
    val colors = LocalManisColors.current
    val scope = rememberCoroutineScope()
    val types = listOf("A", "AAAA", "HTTPS", "CNAME")
    var host by rememberSaveable { mutableStateOf("") }
    var recordTypeIndex by rememberSaveable { mutableIntStateOf(0) }
    var loading by remember { mutableStateOf(false) }
    var result by remember { mutableStateOf<DnsQueryResultModel?>(null) }
    var error by remember { mutableStateOf<String?>(null) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = ManisDimens.spaceLg, vertical = ManisDimens.spaceSm),
        verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
    ) {
        ManisCard {
            Text(
                tr("实时 DNS 与 Fake-IP 探测", "Live DNS & Fake-IP Probe"),
                style = ManisType.sectionTitle,
                color = colors.textPrimary,
            )
            Text(
                tr(
                    "通过运行中的 Mihomo 内核 /dns/query 接口实时解析域名，自动识别 Fake-IP 段。",
                    "Queries the running Mihomo /dns/query endpoint and flags Fake-IP answers automatically.",
                ),
                style = ManisType.body,
                color = colors.textSecondary,
            )
            ManisTextField(
                value = host,
                onValueChange = { host = it; error = null },
                placeholder = tr("输入域名，例如 github.com", "Domain name, e.g. github.com"),
            )
            ManisSegmented(
                options = types,
                selectedIndex = recordTypeIndex,
                onSelect = { recordTypeIndex = it },
            )
            ManisPrimaryButton(
                label = if (loading) tr("查询中…", "Querying…") else tr("查询 DNS", "Query DNS"),
                enabled = !loading && host.trim().isNotEmpty(),
                onClick = {
                    val trimmed = host.trim()
                    if (trimmed.isEmpty()) return@ManisPrimaryButton
                    loading = true
                    error = null
                    scope.launch {
                        val res = ManisServiceClient.queryDns(trimmed, types[recordTypeIndex])
                        loading = false
                        if (res.ok && res.data != null) {
                            result = res.data
                        } else {
                            error = res.errorMessage ?: tr(
                                "DNS 探测需要 VPN 处于连接状态",
                                "Live DNS query requires an active VPN connection",
                            )
                            onMessage(error!!)
                        }
                    }
                },
                modifier = Modifier.fillMaxWidth(),
            )
            error?.let {
                Text(it, style = ManisType.metadata, color = colors.statusError)
            }
        }

        result?.let { dns ->
            ManisCard {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        "${dns.host} (${dns.recordType})",
                        style = ManisType.data.copy(fontWeight = FontWeight.SemiBold),
                        color = colors.textPrimary,
                        modifier = Modifier.weight(1f),
                    )
                    Box(
                        modifier = Modifier
                            .clip(RoundedCornerShape(ManisDimens.radiusBadge))
                            .background(if (dns.containsFakeIp) colors.routeSoft else colors.statusSuccessSoft)
                            .padding(horizontal = 8.dp, vertical = 4.dp),
                    ) {
                        Text(
                            if (dns.containsFakeIp) "FAKE-IP" else tr("真实解析", "REAL IP"),
                            style = ManisType.metadata.copy(fontWeight = FontWeight.SemiBold),
                            color = if (dns.containsFakeIp) colors.routeTrace else colors.statusSuccess,
                        )
                    }
                }
                if (dns.answers.isEmpty()) {
                    Text(
                        tr("无返回记录（RCODE ${dns.status}）", "No records returned (RCODE ${dns.status})"),
                        style = ManisType.body,
                        color = colors.textSecondary,
                    )
                } else {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(ManisDimens.radiusControl))
                            .background(colors.surfaceLow)
                            .padding(ManisDimens.spaceMd),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        dns.answers.forEachIndexed { idx, ans ->
                            if (idx > 0) HorizontalDivider(thickness = 1.dp, color = colors.outlineSubtle)
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    ans.data,
                                    style = ManisType.data,
                                    color = colors.textPrimary,
                                    modifier = Modifier.weight(1f),
                                )
                                Text(
                                    "TTL ${ans.ttl}s",
                                    style = ManisType.metadata,
                                    color = colors.textTertiary,
                                )
                            }
                        }
                    }
                }
            }
        }
        Spacer(Modifier.height(ManisDimens.spaceXl))
    }
}

@Composable
private fun AuditPane(onMessage: (String) -> Unit) {
    val colors = LocalManisColors.current
    val scope = rememberCoroutineScope()
    var domainFilter by rememberSaveable { mutableStateOf("") }
    var processFilter by rememberSaveable { mutableStateOf("") }
    var loading by remember { mutableStateOf(false) }
    var result by remember { mutableStateOf<AuditResultModel?>(null) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = ManisDimens.spaceLg, vertical = ManisDimens.spaceSm),
        verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
    ) {
        ManisCard {
            Text(
                tr("分流与直连泄漏审计", "Split-Routing & DIRECT Leak Audit"),
                style = ManisType.sectionTitle,
                color = colors.textPrimary,
            )
            Text(
                tr(
                    "扫描当前活跃连接与最近内核日志，检测同一应用或域名族是否出现代理与 DIRECT 混走泄漏。",
                    "Scans live connections and recent kernel logs to detect split-routing and unexpected DIRECT leaks.",
                ),
                style = ManisType.body,
                color = colors.textSecondary,
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
            ) {
                Box(Modifier.weight(1f)) {
                    ManisTextField(
                        value = domainFilter,
                        onValueChange = { domainFilter = it },
                        placeholder = tr("域名过滤（可选）", "Domain filter"),
                    )
                }
                Box(Modifier.weight(1f)) {
                    ManisTextField(
                        value = processFilter,
                        onValueChange = { processFilter = it },
                        placeholder = tr("进程/包名（可选）", "Process filter"),
                    )
                }
            }
            ManisPrimaryButton(
                label = if (loading) tr("审计中…", "Auditing…") else tr("运行分流审计", "Run Route Audit"),
                enabled = !loading,
                onClick = {
                    loading = true
                    scope.launch {
                        val res = ManisServiceClient.auditRoutes(
                            process = processFilter.trim().ifBlank { null },
                            domain = domainFilter.trim().ifBlank { null },
                        )
                        loading = false
                        if (res.ok && res.data != null) {
                            result = res.data
                        } else {
                            onMessage(res.errorMessage ?: tr("审计失败", "Audit failed"))
                        }
                    }
                },
                modifier = Modifier.fillMaxWidth(),
            )
        }

        result?.let { audit ->
            ManisCard {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        tr("审计结果", "Audit Summary"),
                        style = ManisType.sectionTitle,
                        color = colors.textPrimary,
                    )
                    Text(
                        tr("${audit.totalObservations} 条观测", "${audit.totalObservations} observations"),
                        style = ManisType.data,
                        color = colors.textSecondary,
                    )
                }

                if (audit.warnings.isEmpty()) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(ManisDimens.radiusControl))
                            .background(colors.statusSuccessSoft)
                            .padding(ManisDimens.spaceMd),
                    ) {
                        Text(
                            tr(
                                "未检测到分流冲突或意外 DIRECT 泄漏。",
                                "No split-routing conflicts or unexpected DIRECT leaks detected.",
                            ),
                            style = ManisType.label,
                            color = colors.statusSuccess,
                        )
                    }
                } else {
                    for (warning in audit.warnings) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(ManisDimens.radiusControl))
                                .background(colors.statusWarningSoft)
                                .border(
                                    1.dp,
                                    colors.statusWarning.copy(alpha = 0.35f),
                                    RoundedCornerShape(ManisDimens.radiusControl),
                                )
                                .padding(ManisDimens.spaceMd),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Text(
                                "${warning.domainFamily.ifBlank { warning.kind }} · ${warning.process.ifBlank { "system" }}",
                                style = ManisType.label.copy(fontWeight = FontWeight.SemiBold),
                                color = colors.statusWarning,
                            )
                            Text(
                                warning.summary,
                                style = ManisType.body,
                                color = colors.textPrimary,
                            )
                            if (warning.exits.isNotEmpty()) {
                                Text(
                                    tr("出口", "Exits") + ": " + warning.exits.joinToString(" / "),
                                    style = ManisType.data,
                                    color = colors.textSecondary,
                                )
                            }
                        }
                    }
                }

                if (audit.hosts.isNotEmpty()) {
                    HorizontalDivider(thickness = 1.dp, color = colors.outlineSubtle)
                    Text(
                        tr("近期观测域名", "Observed Hosts"),
                        style = ManisType.label,
                        color = colors.textSecondary,
                    )
                    audit.hosts.take(15).forEachIndexed { idx, row ->
                        if (idx > 0) HorizontalDivider(thickness = 1.dp, color = colors.outlineSubtle)
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(min = 44.dp)
                                .clickable {}
                                .padding(vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(
                                    row.host,
                                    style = ManisType.data,
                                    color = colors.textPrimary,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                if (row.process.isNotBlank()) {
                                    Text(
                                        row.process,
                                        style = ManisType.metadata,
                                        color = colors.textTertiary,
                                    )
                                }
                            }
                            Text(
                                row.exits.joinToString(", ").ifBlank { "-" },
                                style = ManisType.metadata.copy(fontWeight = FontWeight.Medium),
                                color = colors.routeTrace,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }
        }
        Spacer(Modifier.height(ManisDimens.spaceXl))
    }
}
