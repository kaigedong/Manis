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
import dev.manis.app.i18n.RemoteRulesCopy
import dev.manis.app.i18n.t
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
            title = t(RemoteRulesCopy.TITLE),
            onBack = onBack,
            trailing = {
                ManisButton(
                    t(RemoteRulesCopy.ADD_ACTION),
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
                        header = t(RemoteRulesCopy.SUBSCRIBED_HEADER),
                        footer = t(RemoteRulesCopy.SUBSCRIBED_FOOTER),
                        headerAction = {
                            if (config.remoteRuleSources.any { it.enabled }) {
                                ManisSectionAction(
                                    if (refreshingAll) t(RemoteRulesCopy.REFRESHING) else t(RemoteRulesCopy.REFRESH_ALL),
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
                                                result.failures.isEmpty() -> RemoteRulesCopy.updatedAll(
                                                    result.updated,
                                                    result.totalRules,
                                                )
                                                result.updated > 0 -> RemoteRulesCopy.updatedPartial(
                                                    result.updated,
                                                    result.failures.size,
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
                                    t(RemoteRulesCopy.EMPTY_HINT),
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
                                            label = RemoteRulesCopy.ruleCountPill(source.ruleCount),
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
                                            label = if (busy) t(RemoteRulesCopy.REFRESHING) else t(RemoteRulesCopy.REFRESH),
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
                                                        onMessage(RemoteRulesCopy.updatedOne(source.name, count))
                                                    }.onFailure { err ->
                                                        onMessage(RemoteRulesCopy.refreshFailed(err.message))
                                                    }
                                                }
                                            },
                                        )
                                        SmallChipAction(
                                            label = t(RemoteRulesCopy.EDIT),
                                            danger = false,
                                            onClick = {
                                                creating = false
                                                editing = source
                                            },
                                        )
                                        Spacer(Modifier.weight(1f))
                                        SmallChipAction(
                                            label = t(RemoteRulesCopy.DELETE),
                                            danger = true,
                                            onClick = {
                                                RemoteRuleCache.deleteCache(context, source.id)
                                                Workspace.update { current ->
                                                    current.copy(
                                                        remoteRuleSources = current.remoteRuleSources.filterNot { it.id == source.id },
                                                        ruleGroupOrder = current.ruleGroupOrder.filterNot { it == source.id },
                                                    )
                                                }
                                                onMessage(t(RemoteRulesCopy.DELETED))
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
                    onMessage(t(RemoteRulesCopy.SAVED_DOWNLOADING))
                    scope.launch {
                        val res = withContext(Dispatchers.IO) {
                            RemoteRuleCache.refreshOne(context, saved)
                        }
                        res.onSuccess { count ->
                            applyWorkspace(context)
                            onMessage(RemoteRulesCopy.readyAndApplied(count))
                        }.onFailure { err ->
                            onMessage(RemoteRulesCopy.savedDownloadFailed(err.message))
                        }
                    }
                } else {
                    onMessage(t(RemoteRulesCopy.UPDATED_APPLY_HINT))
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
        title = if (initial == null) t(RemoteRulesCopy.DIALOG_ADD_TITLE) else t(RemoteRulesCopy.DIALOG_EDIT_TITLE),
        subtitle = t(RemoteRulesCopy.DIALOG_SUBTITLE),
        onDismiss = onDismiss,
        actions = {
            Spacer(Modifier.weight(1f))
            ManisButton(t(RemoteRulesCopy.CANCEL), onClick = onDismiss)
            ManisButton(t(RemoteRulesCopy.SAVE), primary = true, onClick = {
                val trimmedUrl = url.trim()
                if (!trimmedUrl.startsWith("https://", true) && !trimmedUrl.startsWith("http://", true)) {
                    error = t(RemoteRulesCopy.INVALID_URL)
                    return@ManisButton
                }
                val finalName = name.trim().ifBlank {
                    trimmedUrl.substringAfterLast('/').substringBefore('?').ifBlank { t(RemoteRulesCopy.DEFAULT_NAME) }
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
            placeholder = t(RemoteRulesCopy.NAME_PLACEHOLDER),
        )
        ManisTextField(
            value = url,
            onValueChange = { url = it; error = null },
            placeholder = "https://raw.githubusercontent.com/…",
        )
        ManisSelect(
            label = t(RemoteRulesCopy.TARGET_POLICY),
            options = policies,
            selected = target,
            display = { displayProxyName(it) ?: it },
            onSelect = { target = it },
        )
        ManisSelect(
            label = t(RemoteRulesCopy.AUTO_REFRESH),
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
