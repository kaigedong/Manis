package dev.manis.app.ui

import android.content.Context
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.manis.app.R
import dev.manis.app.core.ControllerApi
import dev.manis.app.core.CoreController
import dev.manis.app.data.GroupEntry
import dev.manis.app.data.MobileConfig
import dev.manis.app.data.NodeEntry
import dev.manis.app.data.POLICY_GROUP_ICONS
import dev.manis.app.data.REFRESH_INTERVALS
import dev.manis.app.data.SubscriptionCache
import dev.manis.app.data.SubscriptionEntry
import dev.manis.app.data.Workspace
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

internal enum class SourceEditor { Subscription, Node, Group }

private data class ActiveSourceEdit(
    val kind: SourceEditor,
    val index: Int? = null,
)

/** The proxy-sources subpage content: subscriptions, manual nodes and policy groups (full add + edit). */
@Composable
fun ProxySourcesContent(
    onMessage: (String) -> Unit,
    showPendingBanner: Boolean = true,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val config = Workspace.config.value
    var editor by remember { mutableStateOf<ActiveSourceEdit?>(null) }
    var refreshing by remember { mutableStateOf(false) }

    Column(
        Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        if (showPendingBanner && Workspace.pending.value) {
            SettingsInsetCard {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = ManisDimens.spaceLg, vertical = ManisDimens.spaceMd),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        tr("有未应用的更改", "Unapplied changes"),
                        style = ManisType.label,
                        color = colors.textPrimary,
                        modifier = Modifier.weight(1f),
                    )
                    ManisButton(tr("应用", "Apply"), primary = true, onClick = {
                        applyWorkspace(context)
                        onMessage(tr("已应用工作区", "Workspace applied"))
                    })
                }
            }
        }
        SettingsGroup(
            header = tr("订阅", "Subscriptions"),
            headerAction = {
                ManisSectionAction(
                    if (refreshing) tr("刷新中…", "Refreshing…") else tr("刷新", "Refresh"),
                    onClick = {
                        if (refreshing || config.subscriptions.none { it.enabled }) return@ManisSectionAction
                        refreshing = true
                        scope.launch {
                            onMessage(refreshSubscriptions(context, Workspace.config.value))
                            refreshing = false
                        }
                    },
                )
                ManisSectionAction(tr("添加", "Add"), onClick = {
                    editor = ActiveSourceEdit(SourceEditor.Subscription)
                })
            },
        ) {
            if (config.subscriptions.isEmpty()) {
                Box(Modifier.padding(horizontal = ManisDimens.spaceLg, vertical = ManisDimens.spaceLg)) {
                    ManisMeta(tr("粘贴 Clash 订阅地址，添加后立即下载。", "Paste a Clash subscription URL to download immediately."))
                }
            } else {
                config.subscriptions.forEachIndexed { index, entry ->
                    if (index > 0) SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                    Column(Modifier.fillMaxWidth()) {
                        SourceRow(
                            title = entry.name.ifBlank { tr("订阅 ${index + 1}", "Subscription ${index + 1}") },
                            subtitle = buildString {
                                append(maskUrl(entry.url))
                                if (entry.refreshInterval != "manual") {
                                    append(" · ")
                                    append(refreshIntervalLabel(entry.refreshInterval))
                                }
                            },
                            checked = entry.enabled,
                            onEdit = { editor = ActiveSourceEdit(SourceEditor.Subscription, index) },
                            onToggle = { enabled ->
                                Workspace.update { current ->
                                    current.copy(
                                        subscriptions = current.subscriptions.mapIndexed { at, item ->
                                            if (at == index) item.copy(enabled = enabled) else item
                                        },
                                    )
                                }
                            },
                            onDelete = { Workspace.removeSubscription(index) },
                        )
                        SubscriptionQuotaStrip(
                            entry = entry,
                            modifier = Modifier.padding(
                                start = ManisDimens.spaceLg,
                                end = ManisDimens.spaceLg,
                                bottom = 10.dp,
                            ),
                        )
                    }
                }
            }
        }
        SettingsGroup(
            header = tr("手动节点", "Manual Nodes"),
            headerAction = {
                ManisSectionAction(tr("添加", "Add"), onClick = {
                    editor = ActiveSourceEdit(SourceEditor.Node)
                })
            },
        ) {
            if (config.nodes.isEmpty()) {
                Box(Modifier.padding(horizontal = ManisDimens.spaceLg, vertical = ManisDimens.spaceLg)) {
                    ManisMeta(tr("粘贴 vless:// 分享链接。", "Paste a vless:// share link."))
                }
            } else {
                config.nodes.forEachIndexed { index, entry ->
                    if (index > 0) SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                    SourceRow(
                        title = entry.displayName,
                        subtitle = "VLESS",
                        checked = entry.enabled,
                        onEdit = { editor = ActiveSourceEdit(SourceEditor.Node, index) },
                        onToggle = { enabled ->
                            Workspace.update { current ->
                                current.copy(
                                    nodes = current.nodes.mapIndexed { at, item ->
                                        if (at == index) item.copy(enabled = enabled) else item
                                    },
                                )
                            }
                        },
                        onDelete = { Workspace.removeNode(index) },
                    )
                }
            }
        }
        SettingsGroup(
            header = tr("策略组", "Policy Groups"),
            footer = tr(
                "点击任意条目可编辑；点「应用」后内核重载配置，VPN 不会断开。",
                "Tap any item to edit; tap Apply to reload the core without dropping the VPN.",
            ),
            headerAction = {
                ManisSectionAction(tr("添加", "Add"), onClick = {
                    editor = ActiveSourceEdit(SourceEditor.Group)
                })
            },
        ) {
            if (config.groups.isEmpty()) {
                Box(Modifier.padding(horizontal = ManisDimens.spaceLg, vertical = ManisDimens.spaceLg)) {
                    ManisMeta(tr("没有策略组时，直接使用来源里选中的节点。", "Without policy groups, traffic uses your selected node directly."))
                }
            } else {
                config.groups.forEachIndexed { index, group ->
                    if (index > 0) SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                    val badge = policyIconBadge(group.icon)
                    val displayName = if (badge.isNotEmpty()) "$badge ${group.name}" else group.name
                    val strategySummary = if (group.strategy == "urltest") {
                        tr("自动测速 (${group.tolerance}ms / ${group.intervalSecs}s)", "Auto (${group.tolerance}ms / ${group.intervalSecs}s)")
                    } else {
                        tr("手动选择", "Manual")
                    }
                    val memberSummary = buildString {
                        append(strategySummary)
                        append(" · ")
                        append(group.scopeSummary())
                        if (group.directPolicies.isNotEmpty()) {
                            append(" + ")
                            append(tr("${group.directPolicies.size} 子策略", "${group.directPolicies.size} policies"))
                        }
                    }
                    SourceRow(
                        title = displayName,
                        subtitle = memberSummary,
                        checked = null,
                        onEdit = { editor = ActiveSourceEdit(SourceEditor.Group, index) },
                        onToggle = null,
                        onDelete = {
                            Workspace.update { current ->
                                current.copy(groups = current.groups.filterIndexed { at, _ -> at != index })
                            }
                        },
                    )
                }
            }
        }
    }

    val open = editor
    if (open != null) {
        val editingIndex = open.index
        val initialSub = if (open.kind == SourceEditor.Subscription && editingIndex != null) {
            config.subscriptions.getOrNull(editingIndex)
        } else {
            null
        }
        val initialNode = if (open.kind == SourceEditor.Node && editingIndex != null) {
            config.nodes.getOrNull(editingIndex)
        } else {
            null
        }
        val initialGroup = if (open.kind == SourceEditor.Group && editingIndex != null) {
            config.groups.getOrNull(editingIndex)
        } else {
            null
        }
        SourceEditorPane(
            editor = open.kind,
            config = config,
            initialSubscription = initialSub,
            initialNode = initialNode,
            initialGroup = initialGroup,
            onCancel = { editor = null },
            onSaveSubscription = { name, url, refreshInterval ->
                val urlChanged = initialSub == null || initialSub.url != url.trim()
                Workspace.update { current ->
                    val updated = if (editingIndex != null && editingIndex in current.subscriptions.indices) {
                        current.subscriptions.mapIndexed { at, item ->
                            if (at == editingIndex) {
                                item.copy(
                                    name = name.trim(),
                                    url = url.trim(),
                                    refreshInterval = refreshInterval,
                                )
                            } else {
                                item
                            }
                        }
                    } else {
                        current.subscriptions + SubscriptionEntry(
                            name = name.trim(),
                            url = url.trim(),
                            refreshInterval = refreshInterval,
                        )
                    }
                    current.copy(subscriptions = updated)
                }
                editor = null
                if (urlChanged) {
                    onMessage(tr("订阅已保存，正在下载…", "Subscription saved, downloading…"))
                    scope.launch {
                        refreshing = true
                        onMessage(refreshSubscriptions(context, Workspace.config.value))
                        refreshing = false
                    }
                } else {
                    onMessage(tr("订阅已更新", "Subscription updated"))
                }
            },
            onSaveNode = { link ->
                Workspace.update { current ->
                    val updated = if (editingIndex != null && editingIndex in current.nodes.indices) {
                        current.nodes.mapIndexed { at, item ->
                            if (at == editingIndex) item.copy(link = link.trim()) else item
                        }
                    } else {
                        current.nodes + NodeEntry(link.trim())
                    }
                    current.copy(nodes = updated)
                }
                editor = null
                onMessage(tr("节点已保存，点「应用」生效", "Node saved"))
            },
            onSaveGroup = { group ->
                Workspace.update { current ->
                    val updated = if (editingIndex != null && editingIndex in current.groups.indices) {
                        current.groups.mapIndexed { at, item ->
                            if (at == editingIndex) group else item
                        }
                    } else {
                        current.groups + group
                    }
                    current.copy(groups = updated)
                }
                editor = null
                onMessage(tr("策略组已保存，点「应用」生效", "Policy group saved"))
            },
        )
    }
}

/** Displays subscription traffic quota bar and expiration date when provided by `Subscription-Userinfo`. */
@Composable
internal fun SubscriptionQuotaStrip(
    entry: SubscriptionEntry,
    modifier: Modifier = Modifier,
) {
    val used = entry.usedBytes
    val total = entry.totalBytes?.takeIf { it > 0L }
    val expire = entry.expireEpochSecs?.takeIf { it > 0L }
    if (used == null && total == null && expire == null) return

    val colors = LocalManisColors.current
    val ratio = if (used != null && total != null) {
        (used.toFloat() / total.toFloat()).coerceIn(0f, 1f)
    } else {
        null
    }
    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (used != null && total != null) {
                Text(
                    "${formatTraffic(used)} / ${formatTraffic(total)}",
                    style = ManisType.data.copy(fontSize = 11.sp),
                    color = colors.textSecondary,
                )
            } else if (used != null) {
                Text(
                    tr("已用 ${formatTraffic(used)}", "Used ${formatTraffic(used)}"),
                    style = ManisType.data.copy(fontSize = 11.sp),
                    color = colors.textSecondary,
                )
            } else {
                Spacer(Modifier.width(1.dp))
            }
            if (expire != null) {
                val date = remember(expire) {
                    SimpleDateFormat("yyyy-MM-dd", Locale.US).format(Date(expire * 1_000L))
                }
                val expired = expire * 1_000L < System.currentTimeMillis()
                Text(
                    if (expired) tr("已到期 $date", "Expired $date") else tr("到期 $date", "Expires $date"),
                    style = ManisType.data.copy(fontSize = 11.sp),
                    color = if (expired) colors.statusError else colors.textTertiary,
                )
            }
        }
        if (ratio != null) {
            val barColor = when {
                ratio >= 0.9f -> colors.statusError
                ratio >= 0.75f -> colors.statusWarning
                else -> colors.actionPrimary
            }
            LinearProgressIndicator(
                progress = { ratio },
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(999.dp)),
                color = barColor,
                trackColor = colors.surfaceLow,
            )
        }
    }
}

/** One source row: tappable to edit, optional toggle, and delete action. */
@Composable
private fun SourceRow(
    title: String,
    subtitle: String,
    checked: Boolean?,
    onEdit: () -> Unit,
    onToggle: ((Boolean) -> Unit)?,
    onDelete: () -> Unit,
) {
    val colors = LocalManisColors.current
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 58.dp)
            .clickable(onClick = onEdit)
            .padding(
                start = ManisDimens.spaceLg,
                end = ManisDimens.spaceSm,
                top = 8.dp,
                bottom = 8.dp,
            ),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                title,
                style = ManisType.label,
                color = colors.textPrimary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                subtitle,
                style = ManisType.data.copy(fontSize = 11.5.sp),
                color = colors.textTertiary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (checked != null && onToggle != null) {
            ManisToggle(checked = checked, onCheckedChange = onToggle)
        }
        Box(
            Modifier
                .size(ManisDimens.minTouch)
                .clip(CircleShape)
                .clickable(onClick = onDelete),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                painter = painterResource(R.drawable.ic_delete),
                contentDescription = tr("删除 $title", "Delete $title"),
                modifier = Modifier.size(20.dp),
                tint = colors.textTertiary,
            )
        }
    }
}

/** The group editor, shared with NodesWorkspace for both creating and editing policy groups. */
@Composable
fun GroupEditorDialog(
    config: MobileConfig,
    initial: GroupEntry? = null,
    onDismiss: () -> Unit,
    onSave: (GroupEntry) -> Unit,
) {
    SourceEditorPane(
        editor = SourceEditor.Group,
        config = config,
        initialGroup = initial,
        onCancel = onDismiss,
        onSaveSubscription = { _, _, _ -> },
        onSaveNode = { },
        onSaveGroup = onSave,
    )
}

@Composable
private fun SourceEditorPane(
    editor: SourceEditor,
    config: MobileConfig,
    initialSubscription: SubscriptionEntry? = null,
    initialNode: NodeEntry? = null,
    initialGroup: GroupEntry? = null,
    onCancel: () -> Unit,
    onSaveSubscription: (String, String, String) -> Unit,
    onSaveNode: (String) -> Unit,
    onSaveGroup: (GroupEntry) -> Unit,
) {
    val colors = LocalManisColors.current
    var name by remember(editor, initialSubscription, initialGroup) {
        mutableStateOf(
            when (editor) {
                SourceEditor.Subscription -> initialSubscription?.name.orEmpty()
                SourceEditor.Group -> initialGroup?.name.orEmpty()
                SourceEditor.Node -> ""
            },
        )
    }
    var url by remember(editor, initialSubscription) { mutableStateOf(initialSubscription?.url.orEmpty()) }
    var refreshInterval by remember(editor, initialSubscription) {
        mutableStateOf(initialSubscription?.refreshInterval ?: "manual")
    }
    var link by remember(editor, initialNode) { mutableStateOf(initialNode?.link.orEmpty()) }
    var icon by remember(editor, initialGroup) { mutableStateOf(initialGroup?.icon ?: "none") }
    var strategy by remember(editor, initialGroup) { mutableStateOf(initialGroup?.strategy ?: "select") }
    var tolerance by remember(editor, initialGroup) { mutableStateOf((initialGroup?.tolerance ?: 50).toString()) }
    var intervalSecs by remember(editor, initialGroup) { mutableStateOf((initialGroup?.intervalSecs ?: 300).toString()) }
    var scope by remember(editor, initialGroup) { mutableStateOf(initialGroup?.scope ?: "all") }
    var contains by remember(editor, initialGroup) { mutableStateOf(initialGroup?.keyword.orEmpty()) }
    var picked by remember(editor, initialGroup) { mutableStateOf(initialGroup?.selectedNames?.toSet().orEmpty()) }
    var directPolicies by remember(editor, initialGroup) { mutableStateOf(initialGroup?.directPolicies?.toSet().orEmpty()) }
    var available by remember { mutableStateOf(emptyList<Pair<String, Boolean>>()) }
    var error by remember { mutableStateOf<String?>(null) }
    val context = LocalContext.current

    LaunchedEffect(editor) {
        if (editor == SourceEditor.Group) {
            available = withContext(Dispatchers.IO) {
                val fromSubscriptions = config.subscriptions.flatMap { subscription ->
                    SubscriptionCache.cachedNodes(context, subscription.url).map { it.name to false }
                }
                val manual = config.nodes.map { it.displayName to true }
                (fromSubscriptions + manual).distinctBy { it.first }
            }
        }
    }

    val otherPolicies = remember(config.groups, initialGroup) {
        listOf("DIRECT", "REJECT") + config.groups
            .map { it.name }
            .filter { it != initialGroup?.name }
    }

    fun submit() {
        when (editor) {
            SourceEditor.Subscription -> {
                if (url.isBlank()) {
                    error = tr("订阅地址不能为空", "Subscription URL is required")
                    return
                }
                onSaveSubscription(name, url, refreshInterval)
            }
            SourceEditor.Node -> {
                if (!link.trim().startsWith("vless://")) {
                    error = tr("请输入 vless:// 分享链接", "Enter a vless:// share link")
                    return
                }
                onSaveNode(link)
            }
            SourceEditor.Group -> {
                val trimmedName = name.trim()
                if (trimmedName.isBlank()) {
                    error = tr("请填写组名", "Group name is required")
                    return
                }
                if (config.groups.any { it.name.equals(trimmedName, true) && it.name != initialGroup?.name }) {
                    error = tr("已存在同名策略组", "A policy group with this name already exists")
                    return
                }
                if (scope == "contains" && contains.isBlank()) {
                    error = tr("请填写要匹配的名称关键字", "Enter a name keyword")
                    return
                }
                if (scope == "pick" && picked.isEmpty() && directPolicies.isEmpty()) {
                    error = tr("请至少选择一个节点或子策略", "Select at least one node or sub-policy")
                    return
                }
                val parsedTolerance = tolerance.trim().toIntOrNull()?.coerceIn(10, 5000) ?: 50
                val parsedInterval = intervalSecs.trim().toIntOrNull()?.coerceIn(60, 86400) ?: 300
                val subscriptions = config.subscriptions.withIndex()
                    .filter { it.value.enabled }
                    .map { it.index }
                val manual = config.nodes.withIndex()
                val keyword = contains.trim()
                val matched = if (scope == "contains") {
                    available.filter { it.first.contains(keyword, ignoreCase = true) }
                } else {
                    emptyList()
                }
                if (scope == "contains" && available.isNotEmpty() && matched.isEmpty()) {
                    error = tr("没有节点的名称包含「$keyword」", "No node names match \"$keyword\"")
                    return
                }
                val directList = directPolicies.filterNot { it.equals(trimmedName, true) }.sorted()
                val group = when (scope) {
                    "contains" -> {
                        val fromProviders = matched.filter { !it.second }.map { it.first }
                        val fromManual = matched.filter { it.second }.map { it.first }
                        GroupEntry(
                            name = trimmedName,
                            icon = icon,
                            strategy = strategy,
                            subscriptionIndexes = subscriptions,
                            nodeIndexes = manual
                                .filter { fromManual.contains(it.value.displayName) }
                                .map { it.index },
                            directPolicies = directList,
                            filter = if (fromProviders.isEmpty()) {
                                keyword
                            } else {
                                fromProviders.joinToString("|", prefix = "^(", postfix = ")$") {
                                    escapeRegexLiteral(it)
                                }
                            },
                            selectedNames = matched.map { it.first },
                            scope = "contains",
                            keyword = keyword,
                            tolerance = parsedTolerance,
                            intervalSecs = parsedInterval,
                        )
                    }
                    "pick" -> {
                        val pickedSubs = picked.any { pickedName -> available.any { it.first == pickedName && !it.second } }
                        GroupEntry(
                            name = trimmedName,
                            icon = icon,
                            strategy = strategy,
                            subscriptionIndexes = if (pickedSubs) subscriptions else emptyList(),
                            nodeIndexes = manual
                                .filter { picked.contains(it.value.displayName) }
                                .map { it.index },
                            directPolicies = directList,
                            filter = picked
                                .filter { pickedName -> available.any { it.first == pickedName && !it.second } }
                                .takeIf { it.isNotEmpty() }
                                ?.let { names ->
                                    names.joinToString("|", prefix = "^(", postfix = ")$") {
                                        escapeRegexLiteral(it)
                                    }
                                },
                            selectedNames = picked.sorted(),
                            scope = "pick",
                            tolerance = parsedTolerance,
                            intervalSecs = parsedInterval,
                        )
                    }
                    else -> GroupEntry(
                        name = trimmedName,
                        icon = icon,
                        strategy = strategy,
                        subscriptionIndexes = subscriptions,
                        nodeIndexes = manual.filter { it.value.enabled }.map { it.index },
                        directPolicies = directList,
                        tolerance = parsedTolerance,
                        intervalSecs = parsedInterval,
                    )
                }
                onSaveGroup(group)
            }
        }
    }

    val isEditing = initialSubscription != null || initialNode != null || initialGroup != null
    EditorSheet(
        title = when (editor) {
            SourceEditor.Subscription -> if (isEditing) tr("编辑订阅", "Edit Subscription") else tr("添加订阅", "Add Subscription")
            SourceEditor.Node -> if (isEditing) tr("编辑 VLESS 节点", "Edit VLESS Node") else tr("添加 VLESS 节点", "Add VLESS Node")
            SourceEditor.Group -> if (isEditing) tr("编辑策略组", "Edit Policy Group") else tr("添加策略组", "Add Policy Group")
        },
        subtitle = when (editor) {
            SourceEditor.Subscription -> tr("支持 Clash 订阅链接与自动刷新周期", "Clash subscription URL and auto-refresh schedule")
            SourceEditor.Node -> tr("支持 TLS / WebSocket / Reality 分享链接", "Supports TLS / WebSocket / Reality links")
            SourceEditor.Group -> tr("配置策略、图标、候选节点范围与嵌套子策略", "Configure strategy, icon, candidates, and sub-policies")
        },
        onDismiss = onCancel,
        footer = {
            Spacer(Modifier.weight(1f))
            ManisButton(tr("取消", "Cancel"), onClick = onCancel)
            ManisButton(tr("保存", "Save"), primary = true, onClick = ::submit)
        },
    ) {
        when (editor) {
            SourceEditor.Subscription -> {
                ManisTextField(value = name, onValueChange = { name = it }, placeholder = tr("名称", "Name"))
                ManisTextField(value = url, onValueChange = { url = it; error = null }, placeholder = "https://…")
                ManisSelect(
                    label = tr("自动刷新", "Auto Refresh"),
                    options = REFRESH_INTERVALS,
                    selected = refreshInterval,
                    display = ::refreshIntervalLabel,
                    onSelect = { refreshInterval = it },
                )
            }
            SourceEditor.Node -> {
                ManisTextField(value = link, onValueChange = { link = it; error = null }, placeholder = "vless://…")
            }
            SourceEditor.Group -> {
                ManisTextField(value = name, onValueChange = { name = it; error = null }, placeholder = tr("组名", "Group name"))
                ManisSelect(
                    label = tr("图标", "Icon"),
                    options = POLICY_GROUP_ICONS,
                    selected = icon,
                    display = { key ->
                        val badge = policyIconBadge(key)
                        val label = policyIconLabel(key)
                        if (badge.isNotEmpty()) "$badge $label" else label
                    },
                    onSelect = { icon = it },
                )
                val strategyKeys = listOf("select", "urltest")
                ManisSegmented(
                    options = listOf(tr("手动选择", "Manual"), tr("自动测速", "Auto Latency")),
                    selectedIndex = if (strategy == "urltest") 1 else 0,
                    onSelect = { idx -> strategy = strategyKeys[idx] },
                )
                if (strategy == "urltest") {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                    ) {
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            ManisMeta(tr("容差 (ms)", "Tolerance (ms)"))
                            ManisTextField(
                                value = tolerance,
                                onValueChange = { tolerance = it.filter(Char::isDigit) },
                                placeholder = "50",
                            )
                        }
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            ManisMeta(tr("测速间隔 (秒)", "Interval (s)"))
                            ManisTextField(
                                value = intervalSecs,
                                onValueChange = { intervalSecs = it.filter(Char::isDigit) },
                                placeholder = "300",
                            )
                        }
                    }
                }
                val scopeKeys = listOf("all", "contains", "pick")
                ManisSegmented(
                    options = listOf(tr("全部节点", "All"), tr("按名称", "Keyword"), tr("手动挑选", "Pick")),
                    selectedIndex = scopeKeys.indexOf(scope).coerceAtLeast(0),
                    onSelect = { idx ->
                        scope = scopeKeys[idx]
                        error = null
                    },
                )
                when (scope) {
                    "contains" -> {
                        ManisTextField(
                            value = contains,
                            onValueChange = { contains = it; error = null },
                            placeholder = tr("节点名关键字（例如：香港、HK、日本）", "Keyword (e.g. HK, US, JP)"),
                        )
                        val count = if (contains.isBlank()) {
                            0
                        } else {
                            available.count { it.first.contains(contains.trim(), ignoreCase = true) }
                        }
                        ManisMeta(
                            if (contains.isBlank()) tr("匹配所有名称包含该关键字的节点。", "Matches nodes containing this keyword.")
                            else tr("当前匹配 $count 个节点", "Matches $count nodes"),
                        )
                    }
                    "pick" -> {
                        ManisMeta(tr("已选 ${picked.size} 个节点", "${picked.size} nodes selected"))
                        Column(
                            Modifier
                                .fillMaxWidth()
                                .heightIn(max = 220.dp)
                                .verticalScroll(rememberScrollState()),
                        ) {
                            for ((nodeName, manualNode) in available) {
                                Row(
                                    Modifier
                                        .fillMaxWidth()
                                        .clip(RoundedCornerShape(ManisDimens.radiusRow))
                                        .clickable {
                                            picked = if (nodeName in picked) picked - nodeName else picked + nodeName
                                        }
                                        .padding(vertical = ManisDimens.spaceXs),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Checkbox(checked = nodeName in picked, onCheckedChange = null)
                                    Spacer(Modifier.width(ManisDimens.spaceSm))
                                    Column(Modifier.weight(1f)) {
                                        Text(
                                            nodeName,
                                            style = ManisType.body,
                                            color = colors.textPrimary,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        if (manualNode) ManisMeta(tr("手动节点", "Manual node"))
                                    }
                                }
                            }
                            if (available.isEmpty()) {
                                ManisMeta(tr("还没有节点：先添加订阅或手动节点。", "No nodes yet; add a subscription or manual node first."))
                            }
                        }
                    }
                    else -> ManisMeta(tr("使用全部启用的订阅和手动节点。", "Uses all enabled subscriptions and manual nodes."))
                }
                if (otherPolicies.isNotEmpty()) {
                    ManisMeta(tr("附加子策略 / 内置出口（可选）", "Nested Sub-Policies / Built-ins (optional)"))
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            otherPolicies.chunked(3).forEach { rowItems ->
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    for (item in rowItems) {
                                        ManisChip(
                                            label = item,
                                            selected = item in directPolicies,
                                            onClick = {
                                                directPolicies = if (item in directPolicies) {
                                                    directPolicies - item
                                                } else {
                                                    directPolicies + item
                                                }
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
        error?.let { Text(it, style = ManisType.metadata, color = colors.statusError) }
    }
}

/** Go (RE2) has no \Q...\E, so the anchor filter escapes metacharacters by hand. */
private fun escapeRegexLiteral(value: String): String {
    val specials = ".+*?()[]{}^$|\\"
    return buildString {
        for (character in value) {
            if (specials.contains(character)) append('\\')
            append(character)
        }
    }
}

private fun maskUrl(url: String): String {
    val scheme = url.substringBefore("://", "")
    val rest = url.substringAfter("://", url)
    val host = rest.substringBefore('/').substringBefore('?')
    return if (scheme.isBlank()) host else "$scheme://$host/…"
}

internal suspend fun refreshSubscriptions(context: Context, config: MobileConfig): String {
    val cached = withContext(Dispatchers.IO) { SubscriptionCache.refresh(context, config) }
    val parts = mutableListOf<String>()
    if (cached.downloaded > 0) {
        parts += tr("已下载 ${cached.downloaded} 个订阅（${cached.nodes} 个节点）", "Downloaded ${cached.downloaded} subscriptions (${cached.nodes} nodes)")
    } else if (cached.nodes > 0) {
        parts += tr("沿用本地缓存（${cached.nodes} 个节点）", "Using local cache (${cached.nodes} nodes)")
    }
    if (cached.failures.isNotEmpty()) {
        parts += tr("失败：${cached.failures.first()}", "Failed: ${cached.failures.first()}")
        if (cached.failures.size > 1) parts += tr("另有 ${cached.failures.size - 1} 个订阅失败", "${cached.failures.size - 1} more failed")
    }
    if (RuntimeState.active) {
        ControllerApi.configure(CoreController.secret)
        runCatching { ControllerApi.refreshSubscriptions() }
            .onSuccess { parts += it }
            .onFailure {
                applyWorkspace(context)
                parts += tr("内核刷新失败，已用本地缓存重新载入", "Core refresh failed; reloaded from local cache")
            }
    }
    return parts.joinToString("；").ifBlank { tr("没有启用的订阅", "No enabled subscriptions") }
}
