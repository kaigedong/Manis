package dev.manis.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.manis.app.data.REFRESH_INTERVALS
import dev.manis.app.data.RemoteRuleCache
import dev.manis.app.data.RemoteRuleSourceEntry
import dev.manis.app.data.Workspace
import dev.manis.app.data.nextRemoteRuleSourceId
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Full Desktop-parity Remote Rule Sources management subpage:
 * - Add / edit / delete QX or Clash rule-provider URLs
 * - Assign target policy, toggle enabled, pick auto-refresh interval
 * - Refresh single or all sources and display cached rule count & last update time
 */
@Composable
internal fun RemoteRulesSubpage(
    onBack: () -> Unit,
    onMessage: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val config = Workspace.config.value
    val policies = remember(config.groups) { policyOptions(config) }

    var editing by remember { mutableStateOf<RemoteRuleSourceEntry?>(null) }
    var creating by remember { mutableStateOf(false) }
    var refreshingAll by remember { mutableStateOf(false) }
    var refreshingId by remember { mutableStateOf<String?>(null) }

    Column(Modifier.fillMaxSize()) {
        SettingsTopBar(
            title = tr("远程规则集", "Remote Rule Sources"),
            onBack = onBack,
            trailing = {
                ManisButton(
                    tr("+ 添加", "+ Add"),
                    primary = true,
                    onClick = {
                        editing = null
                        creating = true
                    },
                )
            },
        )
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
            LazyColumn(
                modifier = Modifier
                    .fillMaxSize()
                    .widthIn(max = 640.dp),
                contentPadding = PaddingValues(
                    start = ManisDimens.spaceLg,
                    end = ManisDimens.spaceLg,
                    top = ManisDimens.spaceSm,
                    bottom = ManisDimens.space2xl,
                ),
                verticalArrangement = Arrangement.spacedBy(20.dp),
            ) {
                item(key = "remote-rules-list") {
                    SettingsGroup(
                        header = tr("已订阅规则源", "Subscribed Rule Sources"),
                        footer = tr(
                            "支持 Quantumult X 与 Clash 规则列表。添加后会自动下载缓存，可在「规则」页调整与本地规则组的匹配优先级。",
                            "Supports Quantumult X and Clash rule lists. Downloaded automatically and reorderable alongside local rule groups on the Rules tab.",
                        ),
                        headerAction = {
                            if (config.remoteRuleSources.any { it.enabled }) {
                                ManisSectionAction(
                                    if (refreshingAll) tr("刷新中…", "Refreshing…") else tr("全部刷新", "Refresh All"),
                                ) {
                                    if (refreshingAll) return@ManisSectionAction
                                    refreshingAll = true
                                    scope.launch {
                                        val result = withContext(Dispatchers.IO) {
                                            RemoteRuleCache.refreshAll(context, Workspace.config.value)
                                        }
                                        refreshingAll = false
                                        if (result.updated > 0) applyWorkspace(context)
                                        onMessage(
                                            when {
                                                result.failures.isEmpty() -> tr(
                                                    "已更新 ${result.updated} 个规则集（${result.totalRules} 条）",
                                                    "Updated ${result.updated} rule sets (${result.totalRules} rules)",
                                                )
                                                result.updated > 0 -> tr(
                                                    "已更新 ${result.updated} 个，失败 ${result.failures.size} 个",
                                                    "Updated ${result.updated}, failed ${result.failures.size}",
                                                )
                                                else -> result.failures.first()
                                            },
                                        )
                                    }
                                }
                            }
                        },
                    ) {
                        if (config.remoteRuleSources.isEmpty()) {
                            Box(Modifier.padding(ManisDimens.spaceLg)) {
                                ManisMeta(
                                    tr(
                                        "暂无远程规则集。点右上角「+ 添加」导入 QX 或 Clash 规则订阅链接。",
                                        "No remote rule sources yet. Tap + Add to import a QX or Clash rule list URL.",
                                    ),
                                    maxLines = 3,
                                )
                            }
                        } else {
                            config.remoteRuleSources.forEachIndexed { index, source ->
                                if (index > 0) SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                                val busy = refreshingAll || refreshingId == source.id
                                Column(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(horizontal = ManisDimens.spaceLg, vertical = 12.dp),
                                    verticalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                                    ) {
                                        Column(
                                            modifier = Modifier.weight(1f),
                                            verticalArrangement = Arrangement.spacedBy(3.dp),
                                        ) {
                                            Text(
                                                text = source.name,
                                                style = ManisType.label,
                                                color = if (source.enabled) colors.textPrimary else colors.textTertiary,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                            Text(
                                                text = maskRemoteUrl(source.url),
                                                style = ManisType.data.copy(fontSize = 11.5.sp),
                                                color = colors.textTertiary,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                        }
                                        ManisToggle(
                                            checked = source.enabled,
                                            onCheckedChange = { enabled ->
                                                Workspace.update { current ->
                                                    current.copy(
                                                        remoteRuleSources = current.remoteRuleSources.map {
                                                            if (it.id == source.id) it.copy(enabled = enabled) else it
                                                        },
                                                    )
                                                }
                                            },
                                        )
                                    }
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        ManisPill(
                                            label = "→ ${displayProxyName(source.target) ?: source.target}",
                                            tone = ManisTone.Route,
                                        )
                                        ManisPill(
                                            label = tr("${source.ruleCount} 条", "${source.ruleCount} rules"),
                                            tone = ManisTone.Neutral,
                                        )
                                        source.updatedAtEpochSecs?.let { epoch ->
                                            ManisMeta(formatShortUpdatedTime(epoch))
                                        }
                                    }
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        SmallChipAction(
                                            label = if (busy) tr("刷新中…", "Refreshing…") else tr("刷新", "Refresh"),
                                            danger = false,
                                            onClick = {
                                                if (busy) return@SmallChipAction
                                                refreshingId = source.id
                                                scope.launch {
                                                    val res = withContext(Dispatchers.IO) {
                                                        RemoteRuleCache.refreshOne(context, source)
                                                    }
                                                    refreshingId = null
                                                    res.onSuccess { count ->
                                                        applyWorkspace(context)
                                                        onMessage(tr("已更新「${source.name}」（$count 条）", "Updated ${source.name} ($count rules)"))
                                                    }.onFailure { err ->
                                                        onMessage(tr("刷新失败：${err.message}", "Refresh failed: ${err.message}"))
                                                    }
                                                }
                                            },
                                        )
                                        SmallChipAction(
                                            label = tr("编辑", "Edit"),
                                            danger = false,
                                            onClick = {
                                                creating = false
                                                editing = source
                                            },
                                        )
                                        Spacer(Modifier.weight(1f))
                                        SmallChipAction(
                                            label = tr("删除", "Delete"),
                                            danger = true,
                                            onClick = {
                                                RemoteRuleCache.deleteCache(context, source.id)
                                                Workspace.update { current ->
                                                    current.copy(
                                                        remoteRuleSources = current.remoteRuleSources.filterNot { it.id == source.id },
                                                        ruleGroupOrder = current.ruleGroupOrder.filterNot { it == source.id },
                                                    )
                                                }
                                                onMessage(tr("已删除远程规则集", "Remote rule source deleted"))
                                            },
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if (creating || editing != null) {
        RemoteRuleSourceEditorDialog(
            initial = editing,
            policies = policies,
            onDismiss = {
                creating = false
                editing = null
            },
            onSave = { saved, urlChanged ->
                val isEdit = editing != null
                Workspace.update { current ->
                    val list = if (isEdit) {
                        current.remoteRuleSources.map { if (it.id == saved.id) saved else it }
                    } else {
                        current.remoteRuleSources + saved
                    }
                    val order = if (!isEdit && saved.id !in current.ruleGroupOrder) {
                        val base = current.normalizedRuleBlockOrder().toMutableList()
                        val manualIdx = base.indexOf("manual")
                        if (manualIdx >= 0) base.add(manualIdx, saved.id) else base.add(saved.id)
                        base
                    } else {
                        current.ruleGroupOrder
                    }
                    current.copy(remoteRuleSources = list, ruleGroupOrder = order)
                }
                creating = false
                editing = null
                if (!isEdit || urlChanged) {
                    onMessage(tr("已保存，正在下载规则集…", "Saved, downloading rule list…"))
                    scope.launch {
                        val res = withContext(Dispatchers.IO) {
                            RemoteRuleCache.refreshOne(context, saved)
                        }
                        res.onSuccess { count ->
                            applyWorkspace(context)
                            onMessage(tr("规则集已就绪（$count 条）并应用", "Rule set ready ($count rules) and applied"))
                        }.onFailure { err ->
                            onMessage(tr("已保存但下载失败：${err.message}", "Saved, download failed: ${err.message}"))
                        }
                    }
                } else {
                    onMessage(tr("远程规则集已更新，点「应用」生效", "Remote rule source updated"))
                }
            },
        )
    }
}

@Composable
internal fun RemoteRuleSourceEditorDialog(
    initial: RemoteRuleSourceEntry?,
    policies: List<String>,
    onDismiss: () -> Unit,
    onSave: (RemoteRuleSourceEntry, Boolean) -> Unit,
) {
    val colors = LocalManisColors.current
    var name by remember(initial) { mutableStateOf(initial?.name.orEmpty()) }
    var url by remember(initial) { mutableStateOf(initial?.url.orEmpty()) }
    var target by remember(initial) { mutableStateOf(initial?.target ?: (policies.firstOrNull() ?: "__MANIS_GLOBAL__")) }
    var refreshInterval by remember(initial) { mutableStateOf(initial?.refreshInterval ?: "24h") }
    var error by remember { mutableStateOf<String?>(null) }

    ManisDialog(
        title = if (initial == null) tr("添加远程规则集", "Add Remote Rule Source") else tr("编辑远程规则集", "Edit Remote Rule Source"),
        subtitle = tr("支持 QX (.list) 与 Clash 规则集链接", "Supports QX (.list) and Clash rule-provider URLs"),
        onDismiss = onDismiss,
        actions = {
            Spacer(Modifier.weight(1f))
            ManisButton(tr("取消", "Cancel"), onClick = onDismiss)
            ManisButton(tr("保存", "Save"), primary = true, onClick = {
                val trimmedUrl = url.trim()
                if (!trimmedUrl.startsWith("https://", true) && !trimmedUrl.startsWith("http://", true)) {
                    error = tr("请输入 http:// 或 https:// 链接", "Enter an http:// or https:// URL")
                    return@ManisButton
                }
                val finalName = name.trim().ifBlank {
                    trimmedUrl.substringAfterLast('/').substringBefore('?').ifBlank { tr("远程规则集", "Remote Rules") }
                }
                val entry = (initial ?: RemoteRuleSourceEntry(
                    id = nextRemoteRuleSourceId(),
                    name = finalName,
                    url = trimmedUrl,
                    target = target,
                )).copy(
                    name = finalName,
                    url = trimmedUrl,
                    target = target,
                    refreshInterval = refreshInterval,
                )
                onSave(entry, initial == null || initial.url != trimmedUrl)
            })
        },
    ) {
        ManisTextField(
            value = name,
            onValueChange = { name = it; error = null },
            placeholder = tr("名称（例如：AI 平台 / 流媒体）", "Name (e.g. AI Platforms / Streaming)"),
        )
        ManisTextField(
            value = url,
            onValueChange = { url = it; error = null },
            placeholder = "https://raw.githubusercontent.com/…",
        )
        ManisSelect(
            label = tr("目标策略", "Target Policy"),
            options = policies,
            selected = target,
            display = { displayProxyName(it) ?: it },
            onSelect = { target = it },
        )
        ManisSelect(
            label = tr("自动刷新周期", "Auto Refresh"),
            options = REFRESH_INTERVALS,
            selected = refreshInterval,
            display = ::refreshIntervalLabel,
            onSelect = { refreshInterval = it },
        )
        if (error != null) {
            Text(error.orEmpty(), style = ManisType.metadata, color = colors.statusError)
        }
    }
}

private fun maskRemoteUrl(url: String): String {
    val host = url.substringAfter("://", url).substringBefore('/')
    val tail = url.substringAfterLast('/', "").substringBefore('?')
    return if (tail.isNotEmpty() && tail != host) "$host/…/$tail" else host
}

internal fun formatShortUpdatedTime(epochSecs: Long): String =
    SimpleDateFormat("MM-dd HH:mm", Locale.US).format(Date(epochSecs * 1_000L))
