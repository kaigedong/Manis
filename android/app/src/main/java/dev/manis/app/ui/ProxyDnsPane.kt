package dev.manis.app.ui

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.manis.app.data.EffectiveProxyDnsEntry
import dev.manis.app.data.MAX_PROXY_DNS_SERVERS
import dev.manis.app.data.PROXY_DNS_DOH
import dev.manis.app.data.PROXY_DNS_SYSTEM
import dev.manis.app.data.ProxyDnsEntry
import dev.manis.app.data.ProxyDnsSourceKind
import dev.manis.app.data.SubscriptionDns
import dev.manis.app.data.Workspace
import dev.manis.app.data.effectiveProxyDns
import dev.manis.app.data.isValidProxyDnsUrl
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Full desktop-parity Proxy DNS (DoH) management subpage:
 * - Lists every active DoH endpoint (custom, subscription-discovered, or built-in default)
 * - Shows origin tags, individual enable/disable checkboxes, inline Add / Edit / Remove
 * - Supports resetting custom overrides back to subscription-discovered / defaults
 * - Supports re-extracting `proxy-server-nameserver` from enabled subscriptions on demand
 * - Keeps DoH vs System DNS fallback selection
 */
@Composable
internal fun ProxyDnsSubpage(
    onBack: () -> Unit,
    onMessage: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val config = Workspace.config.value
    val effective = remember(config.proxyDnsEntries, config.subscriptions, config.discoveredDns) {
        effectiveProxyDns(config)
    }

    var editingIndex by remember { mutableStateOf<Int?>(null) }
    var adding by remember { mutableStateOf(false) }
    var draftUrl by remember { mutableStateOf("") }
    var draftError by remember { mutableStateOf<String?>(null) }
    var extracting by remember { mutableStateOf(false) }

    /** Materializes the current effective list into editable custom entries, matching desktop. */
    fun commitEntries(next: List<ProxyDnsEntry>, message: String) {
        Workspace.update { it.copy(proxyDnsEntries = next.take(MAX_PROXY_DNS_SERVERS)) }
        applyWorkspace(context)
        onMessage(message)
    }

    fun materialize(): MutableList<ProxyDnsEntry> = effective.entries
        .map { ProxyDnsEntry(url = it.url, enabled = it.enabled) }
        .toMutableList()

    fun openAdd() {
        editingIndex = null
        adding = true
        draftUrl = ""
        draftError = null
    }

    fun openEdit(index: Int, currentUrl: String) {
        adding = false
        editingIndex = index
        draftUrl = currentUrl
        draftError = null
    }

    fun closeEditor() {
        adding = false
        editingIndex = null
        draftUrl = ""
        draftError = null
    }

    fun saveEditor() {
        val url = draftUrl.trim()
        if (!isValidProxyDnsUrl(url)) {
            draftError = tr("请输入合法的 https:// DoH 地址", "Enter a valid https:// DoH URL")
            return
        }
        val list = materialize()
        val editIdx = editingIndex
        if (editIdx != null && editIdx in list.indices) {
            if (list.indices.any { it != editIdx && list[it].url == url }) {
                draftError = tr("该 DoH 地址已存在", "This DoH server already exists")
                return
            }
            list[editIdx] = list[editIdx].copy(url = url)
            closeEditor()
            commitEntries(list, tr("已更新 DoH 服务器", "DoH server updated"))
        } else {
            if (list.any { it.url == url }) {
                draftError = tr("该 DoH 地址已存在", "This DoH server already exists")
                return
            }
            if (list.size >= MAX_PROXY_DNS_SERVERS) {
                draftError = tr(
                    "最多支持 $MAX_PROXY_DNS_SERVERS 条 DoH 服务器",
                    "Up to $MAX_PROXY_DNS_SERVERS DoH servers supported",
                )
                return
            }
            list.add(ProxyDnsEntry(url = url, enabled = true))
            closeEditor()
            commitEntries(list, tr("已添加 DoH 服务器", "DoH server added"))
        }
    }

    val sourceLabel = when (effective.source) {
        ProxyDnsSourceKind.Custom -> tr("自定义", "Custom")
        ProxyDnsSourceKind.Subscription -> tr("订阅自动发现", "From subscription")
        ProxyDnsSourceKind.Default -> tr("内置默认", "Built-in default")
    }
    val summaryText = tr(
        "${effective.enabledCount} / ${effective.entries.size} 条生效 · $sourceLabel",
        "${effective.enabledCount} / ${effective.entries.size} active · $sourceLabel",
    )

    Column(Modifier.fillMaxSize()) {
        SettingsTopBar(
            title = tr("节点域名解析 (DoH)", "Proxy DNS (DoH)"),
            onBack = onBack,
            trailing = {
                if (effective.entries.size < MAX_PROXY_DNS_SERVERS && !adding) {
                    ManisButton(
                        tr("+ 添加 DoH", "+ Add DoH"),
                        primary = true,
                        onClick = ::openAdd,
                    )
                }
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
                item(key = "doh-list") {
                    SettingsGroup(
                        header = tr("生效 DoH 列表", "Active DoH Servers"),
                        footer = tr(
                            "用于解析代理节点服务器域名。勾选或编辑任意条目会转为自定义列表；可随时恢复订阅自动发现或内置默认。",
                            "Used to resolve proxy node server hostnames. Editing any entry saves a custom list; you can reset back to subscription or built-in defaults anytime.",
                        ),
                        headerAction = {
                            ManisMeta(summaryText)
                        },
                    ) {
                        effective.entries.forEachIndexed { index, entry ->
                            if (index > 0) SettingsInsetDivider(startIndent = 52.dp)
                            if (editingIndex == index) {
                                InlineDoHEditorRow(
                                    value = draftUrl,
                                    error = draftError,
                                    onValueChange = {
                                        draftUrl = it
                                        draftError = null
                                    },
                                    onCancel = ::closeEditor,
                                    onSave = ::saveEditor,
                                )
                            } else {
                                ProxyDnsEntryRow(
                                    entry = entry,
                                    source = effective.source,
                                    onToggle = { checked ->
                                        val list = materialize()
                                        if (index in list.indices) {
                                            list[index] = list[index].copy(enabled = checked)
                                            commitEntries(
                                                list,
                                                if (checked) tr("已启用 DoH", "DoH enabled")
                                                else tr("已停用 DoH", "DoH disabled"),
                                            )
                                        }
                                    },
                                    onCopy = {
                                        val cm = context.getSystemService(ClipboardManager::class.java)
                                        cm?.setPrimaryClip(ClipData.newPlainText("DoH URL", entry.url))
                                        onMessage(tr("已复制 DoH 地址", "DoH URL copied"))
                                    },
                                    onEdit = { openEdit(index, entry.url) },
                                    onRemove = {
                                        val list = materialize()
                                        if (index in list.indices) {
                                            list.removeAt(index)
                                            commitEntries(list, tr("已移除 DoH 服务器", "DoH server removed"))
                                        }
                                    },
                                )
                            }
                        }

                        if (adding) {
                            if (effective.entries.isNotEmpty()) {
                                SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                            }
                            InlineDoHEditorRow(
                                value = draftUrl,
                                error = draftError,
                                onValueChange = {
                                    draftUrl = it
                                    draftError = null
                                },
                                onCancel = ::closeEditor,
                                onSave = ::saveEditor,
                            )
                        }
                    }
                }

                item(key = "doh-actions") {
                    SettingsGroup(header = tr("快捷操作", "Actions")) {
                        if (config.subscriptions.any { it.enabled }) {
                            SettingsActionRow(
                                title = if (extracting) {
                                    tr("正在从订阅提取…", "Extracting from subscriptions…")
                                } else {
                                    tr("重新从订阅提取 DoH", "Re-extract DoH from subscriptions")
                                },
                                subtitle = tr(
                                    "扫描已启用订阅中的 dns.proxy-server-nameserver",
                                    "Scan dns.proxy-server-nameserver in enabled subscriptions",
                                ),
                                accent = true,
                                enabled = !extracting,
                                onClick = {
                                    extracting = true
                                    scope.launch {
                                        val changed = withContext(Dispatchers.IO) {
                                            SubscriptionDns.refresh(context, force = true)
                                        }
                                        extracting = false
                                        val count = Workspace.config.value.discoveredDns.size
                                        if (changed) {
                                            applyWorkspace(context)
                                            onMessage(tr("已从订阅发现 $count 条 DoH", "Discovered $count DoH servers"))
                                        } else if (count > 0) {
                                            onMessage(tr("当前已有 $count 条订阅 DoH", "$count subscription DoH servers already up to date"))
                                        } else {
                                            onMessage(tr("订阅未提供自定义 DoH，继续使用当前解析器", "No private DoH found in subscriptions"))
                                        }
                                    }
                                },
                            )
                        }
                        if (config.proxyDnsEntries.isNotEmpty()) {
                            if (config.subscriptions.any { it.enabled }) {
                                SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                            }
                            SettingsActionRow(
                                title = tr("恢复自动发现 / 默认列表", "Reset to subscription / default"),
                                subtitle = tr(
                                    "清除自定义覆盖，自动跟随订阅发现或内置默认 DoH",
                                    "Clear custom list and follow subscription or built-in defaults",
                                ),
                                accent = false,
                                enabled = true,
                                onClick = {
                                    closeEditor()
                                    Workspace.update { it.copy(proxyDnsEntries = emptyList()) }
                                    applyWorkspace(context)
                                    onMessage(tr("已恢复默认 DoH 解析列表", "Reset to default DoH list"))
                                },
                            )
                        }
                    }
                }

                item(key = "doh-fallback-mode") {
                    SettingsGroup(
                        header = tr("默认解析策略", "Fallback Resolution Mode"),
                        footer = tr(
                            "仅当没有自定义 DoH 且订阅未声明私有 DoH 时生效。",
                            "Applies only when no custom or subscription-discovered DoH servers are active.",
                        ),
                    ) {
                        SettingsChoiceRow(
                            title = tr("加密 DNS（DoH）", "Encrypted DNS (DoH)"),
                            subtitle = tr("通过内置 DoH 解析节点域名，减少 DNS 污染", "Resolve proxy domains over built-in DoH"),
                            selected = config.proxyDns == PROXY_DNS_DOH,
                            onClick = {
                                if (config.proxyDns != PROXY_DNS_DOH) {
                                    Workspace.update { it.copy(proxyDns = PROXY_DNS_DOH) }
                                    applyWorkspace(context)
                                    onMessage(tr("已切换为加密 DNS", "Switched to encrypted DNS"))
                                }
                            },
                        )
                        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                        SettingsChoiceRow(
                            title = tr("本机 DNS", "System DNS"),
                            subtitle = tr("使用当前 Android 网络提供的 DNS 服务器", "Use active Android network DNS servers"),
                            selected = config.proxyDns == PROXY_DNS_SYSTEM,
                            onClick = {
                                if (config.proxyDns != PROXY_DNS_SYSTEM) {
                                    Workspace.update { it.copy(proxyDns = PROXY_DNS_SYSTEM) }
                                    applyWorkspace(context)
                                    onMessage(tr("已切换为本机 DNS", "Switched to System DNS"))
                                }
                            },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun ProxyDnsEntryRow(
    entry: EffectiveProxyDnsEntry,
    source: ProxyDnsSourceKind,
    onToggle: (Boolean) -> Unit,
    onCopy: () -> Unit,
    onEdit: () -> Unit,
    onRemove: () -> Unit,
) {
    val colors = LocalManisColors.current
    val tag = when {
        !entry.origin.isNullOrBlank() -> entry.origin
        source == ProxyDnsSourceKind.Custom -> tr("自定义", "Custom")
        source == ProxyDnsSourceKind.Subscription -> tr("订阅", "Subscription")
        else -> tr("默认", "Default")
    }
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onCopy)
            .padding(horizontal = ManisDimens.spaceMd, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Checkbox(
                checked = entry.enabled,
                onCheckedChange = onToggle,
                modifier = Modifier.size(36.dp),
            )
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = entry.url,
                    style = ManisType.data.copy(fontSize = 12.5.sp),
                    color = if (entry.enabled) colors.textPrimary else colors.textTertiary,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Row(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    ManisPill(
                        label = tag,
                        tone = if (entry.origin != null) ManisTone.Accent else ManisTone.Neutral,
                    )
                    ManisPill(
                        label = if (entry.enabled) tr("生效中", "Active") else tr("已停用", "Disabled"),
                        tone = if (entry.enabled) ManisTone.Success else ManisTone.Neutral,
                    )
                }
            }
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 44.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            SmallChipAction(label = tr("编辑", "Edit"), danger = false, onClick = onEdit)
            SmallChipAction(label = tr("复制", "Copy"), danger = false, onClick = onCopy)
            Spacer(Modifier.weight(1f))
            SmallChipAction(label = tr("移除", "Remove"), danger = true, onClick = onRemove)
        }
    }
}

@Composable
private fun InlineDoHEditorRow(
    value: String,
    error: String?,
    onValueChange: (String) -> Unit,
    onCancel: () -> Unit,
    onSave: () -> Unit,
) {
    val colors = LocalManisColors.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(ManisDimens.spaceLg),
        verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
    ) {
        ManisTextField(
            value = value,
            onValueChange = onValueChange,
            placeholder = "https://dns.example/dns-query",
        )
        if (error != null) {
            Text(error, style = ManisType.metadata, color = colors.statusError)
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm, Alignment.End),
        ) {
            ManisButton(tr("取消", "Cancel"), onClick = onCancel)
            ManisButton(tr("保存", "Save"), primary = true, onClick = onSave)
        }
    }
}

@Composable
internal fun SmallChipAction(
    label: String,
    danger: Boolean,
    onClick: () -> Unit,
) {
    val colors = LocalManisColors.current
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(ManisDimens.radiusControl))
            .background(if (danger) colors.statusErrorSoft else colors.surfaceLow)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 5.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            style = ManisType.metadata.copy(fontWeight = FontWeight.Medium),
            color = if (danger) colors.statusError else colors.textSecondary,
        )
    }
}

@Composable
internal fun SettingsActionRow(
    title: String,
    subtitle: String,
    accent: Boolean,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val colors = LocalManisColors.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .clickable(enabled = enabled, onClick = onClick)
            .padding(horizontal = ManisDimens.spaceLg, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        Text(
            text = title,
            style = ManisType.body.copy(fontWeight = FontWeight.Medium),
            color = when {
                !enabled -> colors.textTertiary
                accent -> colors.actionPrimary
                else -> colors.textPrimary
            },
        )
        ManisMeta(subtitle, maxLines = 2)
    }
}
