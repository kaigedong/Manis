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
import dev.manis.app.i18n.ProxyDnsCopy
import dev.manis.app.i18n.t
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
            draftError = t(ProxyDnsCopy.INVALID_DOH_URL)
            return
        }
        val list = materialize()
        val editIdx = editingIndex
        if (editIdx != null && editIdx in list.indices) {
            if (list.indices.any { it != editIdx && list[it].url == url }) {
                draftError = t(ProxyDnsCopy.DUPLICATE_DOH_URL)
                return
            }
            list[editIdx] = list[editIdx].copy(url = url)
            closeEditor()
            commitEntries(list, t(ProxyDnsCopy.DOH_UPDATED))
        } else {
            if (list.any { it.url == url }) {
                draftError = t(ProxyDnsCopy.DUPLICATE_DOH_URL)
                return
            }
            if (list.size >= MAX_PROXY_DNS_SERVERS) {
                draftError = ProxyDnsCopy.maxServersSupported(MAX_PROXY_DNS_SERVERS)
                return
            }
            list.add(ProxyDnsEntry(url = url, enabled = true))
            closeEditor()
            commitEntries(list, t(ProxyDnsCopy.DOH_ADDED))
        }
    }

    val sourceLabel = when (effective.source) {
        ProxyDnsSourceKind.Custom -> t(ProxyDnsCopy.SOURCE_CUSTOM)
        ProxyDnsSourceKind.Subscription -> t(ProxyDnsCopy.SOURCE_SUBSCRIPTION_LONG)
        ProxyDnsSourceKind.Default -> t(ProxyDnsCopy.SOURCE_DEFAULT_LONG)
    }
    val summaryText = ProxyDnsCopy.summary(effective.enabledCount, effective.entries.size, sourceLabel)

    Column(Modifier.fillMaxSize()) {
        SettingsTopBar(
            title = t(ProxyDnsCopy.TITLE),
            onBack = onBack,
            trailing = {
                if (effective.entries.size < MAX_PROXY_DNS_SERVERS && !adding) {
                    ManisButton(
                        t(ProxyDnsCopy.ADD_DOH),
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
                        header = t(ProxyDnsCopy.ACTIVE_LIST_HEADER),
                        footer = t(ProxyDnsCopy.ACTIVE_LIST_FOOTER),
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
                                                if (checked) t(ProxyDnsCopy.DOH_ENABLED)
                                                else t(ProxyDnsCopy.DOH_DISABLED),
                                            )
                                        }
                                    },
                                    onCopy = {
                                        val cm = context.getSystemService(ClipboardManager::class.java)
                                        cm?.setPrimaryClip(ClipData.newPlainText("DoH URL", entry.url))
                                        onMessage(t(ProxyDnsCopy.DOH_COPIED))
                                    },
                                    onEdit = { openEdit(index, entry.url) },
                                    onRemove = {
                                        val list = materialize()
                                        if (index in list.indices) {
                                            list.removeAt(index)
                                            commitEntries(list, t(ProxyDnsCopy.DOH_REMOVED))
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
                    SettingsGroup(header = t(ProxyDnsCopy.ACTIONS_HEADER)) {
                        if (config.subscriptions.any { it.enabled }) {
                            SettingsActionRow(
                                title = if (extracting) {
                                    t(ProxyDnsCopy.EXTRACTING_FROM_SUBSCRIPTIONS)
                                } else {
                                    t(ProxyDnsCopy.REEXTRACT_FROM_SUBSCRIPTIONS)
                                },
                                subtitle = t(ProxyDnsCopy.REEXTRACT_SUBTITLE),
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
                                            onMessage(ProxyDnsCopy.discoveredCount(count))
                                        } else if (count > 0) {
                                            onMessage(ProxyDnsCopy.alreadyUpToDateCount(count))
                                        } else {
                                            onMessage(t(ProxyDnsCopy.NO_PRIVATE_DOH_FOUND))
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
                                title = t(ProxyDnsCopy.RESET_TO_DEFAULT_TITLE),
                                subtitle = t(ProxyDnsCopy.RESET_TO_DEFAULT_SUBTITLE),
                                accent = false,
                                enabled = true,
                                onClick = {
                                    closeEditor()
                                    Workspace.update { it.copy(proxyDnsEntries = emptyList()) }
                                    applyWorkspace(context)
                                    onMessage(t(ProxyDnsCopy.RESET_TO_DEFAULT_DONE))
                                },
                            )
                        }
                    }
                }

                item(key = "doh-fallback-mode") {
                    SettingsGroup(
                        header = t(ProxyDnsCopy.FALLBACK_MODE_HEADER),
                        footer = t(ProxyDnsCopy.FALLBACK_MODE_FOOTER),
                    ) {
                        SettingsChoiceRow(
                            title = t(ProxyDnsCopy.MODE_DOH_TITLE),
                            subtitle = t(ProxyDnsCopy.MODE_DOH_SUBTITLE),
                            selected = config.proxyDns == PROXY_DNS_DOH,
                            onClick = {
                                if (config.proxyDns != PROXY_DNS_DOH) {
                                    Workspace.update { it.copy(proxyDns = PROXY_DNS_DOH) }
                                    applyWorkspace(context)
                                    onMessage(t(ProxyDnsCopy.SWITCHED_TO_DOH))
                                }
                            },
                        )
                        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                        SettingsChoiceRow(
                            title = t(ProxyDnsCopy.MODE_SYSTEM_TITLE),
                            subtitle = t(ProxyDnsCopy.MODE_SYSTEM_SUBTITLE),
                            selected = config.proxyDns == PROXY_DNS_SYSTEM,
                            onClick = {
                                if (config.proxyDns != PROXY_DNS_SYSTEM) {
                                    Workspace.update { it.copy(proxyDns = PROXY_DNS_SYSTEM) }
                                    applyWorkspace(context)
                                    onMessage(t(ProxyDnsCopy.SWITCHED_TO_SYSTEM))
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
        source == ProxyDnsSourceKind.Custom -> t(ProxyDnsCopy.SOURCE_CUSTOM)
        source == ProxyDnsSourceKind.Subscription -> t(ProxyDnsCopy.SOURCE_SUBSCRIPTION_SHORT)
        else -> t(ProxyDnsCopy.SOURCE_DEFAULT_SHORT)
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
                        label = if (entry.enabled) t(ProxyDnsCopy.STATUS_ACTIVE) else t(ProxyDnsCopy.STATUS_DISABLED),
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
            SmallChipAction(label = t(ProxyDnsCopy.ACTION_EDIT), danger = false, onClick = onEdit)
            SmallChipAction(label = t(ProxyDnsCopy.ACTION_COPY), danger = false, onClick = onCopy)
            Spacer(Modifier.weight(1f))
            SmallChipAction(label = t(ProxyDnsCopy.ACTION_REMOVE), danger = true, onClick = onRemove)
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
            ManisButton(t(ProxyDnsCopy.ACTION_CANCEL), onClick = onCancel)
            ManisButton(t(ProxyDnsCopy.ACTION_SAVE), primary = true, onClick = onSave)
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
