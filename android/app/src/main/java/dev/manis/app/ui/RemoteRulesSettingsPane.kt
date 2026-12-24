package dev.manis.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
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
import dev.manis.app.core.ManisServiceClient
import kotlinx.coroutines.launch

/**
 * Remote Rule Sources settings subpage backed 100% by `ManisServiceClient` (`config.jsonc` v2).
 */
@Composable
internal fun RemoteRulesSubpage(
    onBack: () -> Unit,
    onMessage: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val snap by ManisServiceClient.snapshot.collectAsState()
    val policies = remember(snap) { servicePolicyOptions(snap) }

    var creating by remember { mutableStateOf(false) }
    var refreshingAll by remember { mutableStateOf(false) }

    Column(Modifier.fillMaxSize()) {
        SettingsTopBar(
            title = tr("远程规则集", "Remote Rule Sources"),
            onBack = onBack,
            trailing = {
                ManisButton(
                    tr("+ 添加", "+ Add"),
                    primary = true,
                    onClick = { creating = true },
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
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                item(key = "remote-rules-list") {
                    SettingsGroup(
                        header = tr("已订阅规则源", "Subscribed Rule Sources"),
                        footer = tr(
                            "支持 Quantumult X 与 Clash 规则列表。添加后自动下载缓存，可在「分流」页拖拽调整优先级。",
                            "Supports Quantumult X & Clash rule lists. Reorder priority in the Rules tab.",
                        ),
                        headerAction = {
                            if (snap.rules.remoteSources.any { it.enabled }) {
                                ManisSectionAction(
                                    if (refreshingAll) tr("刷新中…", "Refreshing…") else tr("全部刷新", "Refresh All"),
                                    enabled = !refreshingAll,
                                ) {
                                    refreshingAll = true
                                    scope.launch {
                                        val res = ManisServiceClient.refreshRemoteRuleSources()
                                        refreshingAll = false
                                        if (res.ok && res.data != null) {
                                            reloadVpnIfActive(context)
                                            onMessage(
                                                if (res.data.errors.isEmpty()) {
                                                    tr("已刷新 ${res.data.refreshed} 个远程规则集", "Refreshed ${res.data.refreshed} rule sets")
                                                } else {
                                                    tr("已刷新 ${res.data.refreshed} 个，${res.data.errors.size} 个失败", "Refreshed ${res.data.refreshed}, ${res.data.errors.size} failed")
                                                },
                                            )
                                        } else {
                                            onMessage(res.errorMessage ?: tr("刷新失败", "Refresh failed"))
                                        }
                                    }
                                }
                            }
                        },
                    ) {
                        if (snap.rules.remoteSources.isEmpty()) {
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
                            snap.rules.remoteSources.forEachIndexed { index, source ->
                                if (index > 0) SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(horizontal = ManisDimens.spaceLg, vertical = 10.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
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
                                        Row(
                                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                        ) {
                                            ManisPill("→ ${displayProxyName(source.targetPolicy) ?: source.targetPolicy}", ManisTone.Route)
                                            ManisMeta(tr("${source.ruleCount} 条", "${source.ruleCount} rules"))
                                        }
                                    }
                                    ManisToggle(
                                        checked = source.enabled,
                                        onCheckedChange = { next ->
                                            scope.launch {
                                                val res = ManisServiceClient.toggleRuleBlock(source.id, next)
                                                if (res.ok) reloadVpnIfActive(context)
                                            }
                                        },
                                    )
                                    ManisTextAction(tr("删除", "Del"), tone = colors.statusError) {
                                        scope.launch {
                                            val res = ManisServiceClient.removeRemoteRuleSource(source.id)
                                            if (res.ok) {
                                                reloadVpnIfActive(context)
                                                onMessage(tr("已删除远程规则集", "Removed remote rule source"))
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if (creating) {
        RemoteRuleSourceAddSheet(
            policies = policies,
            onDismiss = { creating = false },
            onSaved = { msg ->
                creating = false
                onMessage(msg)
            },
        )
    }
}
