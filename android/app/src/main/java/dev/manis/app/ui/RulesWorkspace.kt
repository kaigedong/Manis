package dev.manis.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.manis.app.R
import dev.manis.app.core.ManisServiceClient
import dev.manis.app.core.ServiceLocalRuleGroup
import dev.manis.app.core.ServiceRemoteRuleSource
import dev.manis.app.data.RuleEntry
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/** Kept for compatibility with traffic log draft creation. */
internal data class RuleEditor(val index: Int?, val entry: RuleEntry)

private const val MANUAL_BLOCK_KEY = "manual"
private val PipelineHeaderHeight = 52.dp
private val PipelineGap = 8.dp

/**
 * Routing Rules workspace (`分流规则`) aligned 1:1 with Linux v3 finalized UX:
 * - Backed 100% by Rust `ManisService` (`config.jsonc` v2) with instant save + VPN hot-reload.
 * - Drag handle reorders rule groups directly (no up/down buttons, no trailing expand chevron).
 * - All groups (`手动规则`, Local Rule Groups, Remote Rule Sources) start **collapsed by default**
 *   and expand their rules **in-place** inside the pipeline.
 * - Compact single-line `FINAL` fallback bar at the bottom + `优先级管道 | 流向拓扑` switcher.
 */
@Composable
fun RulesWorkspace(onMessage: (String) -> Unit) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val serviceSnap by ManisServiceClient.snapshot.collectAsState()
    val rules = serviceSnap.rules
    val policies = remember(serviceSnap) { servicePolicyOptions(serviceSnap) }

    val localById = remember(rules.localGroups) { rules.localGroups.associateBy { it.id } }
    val remoteById = remember(rules.remoteSources) { rules.remoteSources.associateBy { it.id } }
    val blockOrder = remember(rules.groupOrder, rules.localGroups, rules.remoteSources) {
        val out = LinkedHashSet<String>()
        for (id in rules.groupOrder) {
            if (id == MANUAL_BLOCK_KEY || id in localById || id in remoteById) out += id
        }
        if (MANUAL_BLOCK_KEY !in out) out += MANUAL_BLOCK_KEY
        rules.localGroups.forEach { out += it.id }
        rules.remoteSources.forEach { out += it.id }
        out.toList()
    }
    val nonFinalManualRules = remember(rules.manualRules) {
        rules.manualRules.filterNot { it.isFinal }
    }

    var viewMode by rememberSaveable { mutableIntStateOf(0) } // 0 = Pipeline, 1 = Flow Lens
    // Strictly collapsed by default on launch.
    var expandedBlocks by rememberSaveable { mutableStateOf(emptyList<String>()) }
    var showAddManualSheet by remember { mutableStateOf(false) }
    var editingLocalGroup by remember { mutableStateOf<ServiceLocalRuleGroup?>(null) }
    var showLocalGroupSheet by remember { mutableStateOf(false) }
    var showRemoteSourceSheet by remember { mutableStateOf(false) }
    var refreshingRemotes by remember { mutableStateOf(false) }

    var draggingBlockKey by remember { mutableStateOf<String?>(null) }
    var groupDragOffset by remember { mutableFloatStateOf(0f) }
    var groupDropIndex by remember { mutableStateOf<Int?>(null) }
    var groupDropLineY by remember { mutableStateOf<Float?>(null) }
    val pillHeightPx = with(LocalDensity.current) { PipelineHeaderHeight.toPx() }
    val listState = rememberLazyListState()

    fun toggleExpanded(key: String) {
        expandedBlocks = if (key in expandedBlocks) expandedBlocks - key else expandedBlocks + key
    }

    fun blockHeader(key: String) =
        listState.layoutInfo.visibleItemsInfo.firstOrNull { it.key == "block-$key" }

    fun trackGroupDrop() {
        val id = draggingBlockKey ?: return
        val header = blockHeader(id) ?: return
        val others = blockOrder.filterNot { it == id }
        val centre = header.offset + header.size / 2f + groupDragOffset
        var slot = others.size
        var line: Float? = null
        for ((index, key) in others.withIndex()) {
            val info = blockHeader(key) ?: continue
            if (centre < info.offset + info.size / 2f) {
                slot = index
                line = info.offset.toFloat()
                break
            }
            slot = index + 1
            line = (info.offset + info.size).toFloat()
        }
        val padding = listState.layoutInfo.beforeContentPadding
        groupDropIndex = slot
        groupDropLineY = line?.let { it + padding }
    }

    fun cancelGroupDrag() {
        draggingBlockKey = null
        groupDragOffset = 0f
        groupDropIndex = null
        groupDropLineY = null
    }

    fun dropGroup() {
        val id = draggingBlockKey
        val slot = groupDropIndex
        cancelGroupDrag()
        if (id == null || slot == null) return
        val next = blockOrder.toMutableList()
        val from = next.indexOf(id)
        if (from < 0 || from == slot) return
        next.add(slot.coerceIn(0, next.size - 1), next.removeAt(from))
        scope.launch {
            val res = ManisServiceClient.reorderRulePipeline(next)
            if (res.ok) {
                reloadVpnIfActive(context)
            } else {
                onMessage(res.errorMessage ?: tr("排序保存失败", "Failed to save order"))
            }
        }
    }

    Column(Modifier.fillMaxSize().background(colors.surfaceBase)) {
        ManisPageHeader(
            title = tr("分流规则", "Routing Rules"),
            trailing = {
                CompositionLocalProvider(LocalManisTightActions provides true) {
                    ManisButton(
                        tr("+ 远程", "+ Remote"),
                        onClick = { showRemoteSourceSheet = true },
                    )
                    Spacer(Modifier.width(6.dp))
                    ManisButton(
                        tr("+ 本地组", "+ Group"),
                        primary = true,
                        onClick = {
                            editingLocalGroup = null
                            showLocalGroupSheet = true
                        },
                    )
                }
            },
        )

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = ManisDimens.spaceLg, vertical = ManisDimens.spaceXs),
        ) {
            ManisSegmented(
                options = listOf(
                    tr("优先级管道", "Pipeline"),
                    tr("流向拓扑", "Flow Lens"),
                ),
                selectedIndex = viewMode,
                onSelect = { viewMode = it },
            )
        }

        if (viewMode == 1) {
            RulesFlowLensPane(
                snapshot = serviceSnap,
                blockOrder = blockOrder,
                onMessage = onMessage,
                modifier = Modifier.weight(1f),
            )
        } else {
            Box(Modifier.fillMaxSize()) {
                val totalRemoteRules = rules.remoteSources.sumOf { it.ruleCount }
                LazyColumn(
                    state = listState,
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(
                        start = ManisDimens.spaceLg,
                        end = ManisDimens.spaceLg,
                        top = 4.dp,
                        bottom = ManisDimens.spaceXl,
                    ),
                    verticalArrangement = Arrangement.spacedBy(PipelineGap),
                ) {
                    item(key = "rules-meta") {
                        val meta = buildString {
                            append(tr("${rules.localGroups.size} 本地组", "${rules.localGroups.size} local"))
                            if (rules.remoteSources.isNotEmpty()) {
                                append(" · ")
                                append(tr("${rules.remoteSources.size} 远程集 ($totalRemoteRules)", "${rules.remoteSources.size} remote ($totalRemoteRules)"))
                            }
                            append(" · ")
                            append(tr("${nonFinalManualRules.size} 条手动", "${nonFinalManualRules.size} manual"))
                        }
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .padding(bottom = 2.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(meta, style = ManisType.data, color = colors.textSecondary, maxLines = 1)
                            Spacer(Modifier.weight(1f))
                            Text(
                                tr("拖动左侧手柄调整优先级", "Drag handle to reorder"),
                                style = ManisType.metadata,
                                color = colors.textTertiary,
                                maxLines = 1,
                            )
                        }
                    }

                    blockOrder.forEachIndexed { blockIndex, blockKey ->
                        val localGroup = localById[blockKey]
                        val remoteSource = remoteById[blockKey]
                        val expanded = blockKey in expandedBlocks

                        when {
                            blockKey == MANUAL_BLOCK_KEY -> {
                                item(key = "block-$MANUAL_BLOCK_KEY") {
                                    PipelineGroupCard(
                                        order = orderLabel(blockIndex + 1),
                                        title = tr("手动规则", "Manual Rules"),
                                        target = null,
                                        subtitle = tr("${nonFinalManualRules.size} 条规则（含复合 AND）", "${nonFinalManualRules.size} rules"),
                                        enabled = true,
                                        expanded = expanded,
                                        dragging = draggingBlockKey == MANUAL_BLOCK_KEY,
                                        modifier = if (draggingBlockKey == null) Modifier.animateItem() else Modifier,
                                        onToggleExpanded = { toggleExpanded(MANUAL_BLOCK_KEY) },
                                        grip = {
                                            PipelineGrip(
                                                key = MANUAL_BLOCK_KEY,
                                                onDragStart = {
                                                    draggingBlockKey = MANUAL_BLOCK_KEY
                                                    groupDragOffset = 0f
                                                    groupDropIndex = null
                                                    groupDropLineY = null
                                                },
                                                onDrag = { delta ->
                                                    groupDragOffset += delta
                                                    trackGroupDrop()
                                                },
                                                onDragEnd = ::dropGroup,
                                                onDragCancel = ::cancelGroupDrag,
                                            )
                                        },
                                        trailing = {
                                            ManisTextAction(tr("+ 添加", "+ Add")) {
                                                showAddManualSheet = true
                                            }
                                        },
                                    ) {
                                        if (nonFinalManualRules.isEmpty()) {
                                            ManisMeta(tr("暂无手动规则，点击「+ 添加」创建单条或复合 AND 规则。", "No manual rules yet; tap + Add to create one."))
                                        } else {
                                            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                                for (rule in nonFinalManualRules) {
                                                    Row(
                                                        Modifier
                                                            .fillMaxWidth()
                                                            .clip(RoundedCornerShape(ManisDimens.radiusControl))
                                                            .background(colors.surfaceLow)
                                                            .padding(horizontal = 10.dp, vertical = 6.dp),
                                                        verticalAlignment = Alignment.CenterVertically,
                                                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                                                    ) {
                                                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                                            Text(
                                                                rule.expression,
                                                                style = ManisType.data.copy(fontSize = 12.sp),
                                                                color = if (rule.enabled) colors.textPrimary else colors.textTertiary,
                                                                maxLines = 2,
                                                                overflow = TextOverflow.Ellipsis,
                                                            )
                                                            ManisPill(
                                                                "→ ${displayProxyName(rule.target) ?: rule.target}",
                                                                ManisTone.Route,
                                                            )
                                                        }
                                                        ManisToggle(
                                                            checked = rule.enabled,
                                                            onCheckedChange = { next ->
                                                                scope.launch {
                                                                    val res = ManisServiceClient.toggleManualRule(rule.index, next)
                                                                    if (res.ok) reloadVpnIfActive(context)
                                                                }
                                                            },
                                                        )
                                                        ManisTextAction(
                                                            tr("删", "Del"),
                                                            tone = colors.statusError,
                                                            onClick = {
                                                                scope.launch {
                                                                    val res = ManisServiceClient.removeManualRule(rule.index)
                                                                    if (res.ok) {
                                                                        reloadVpnIfActive(context)
                                                                        onMessage(tr("已删除手动规则", "Removed manual rule"))
                                                                    }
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

                            localGroup != null -> {
                                item(key = "block-${localGroup.id}") {
                                    PipelineGroupCard(
                                        order = orderLabel(blockIndex + 1),
                                        title = localGroup.name,
                                        target = displayProxyName(localGroup.targetPolicy) ?: localGroup.targetPolicy,
                                        subtitle = tr("${localGroup.ruleCount} 条本地规则", "${localGroup.ruleCount} local rules"),
                                        enabled = localGroup.enabled,
                                        expanded = expanded,
                                        dragging = draggingBlockKey == localGroup.id,
                                        modifier = if (draggingBlockKey == null) Modifier.animateItem() else Modifier,
                                        onToggleExpanded = { toggleExpanded(localGroup.id) },
                                        grip = {
                                            PipelineGrip(
                                                key = localGroup.id,
                                                onDragStart = {
                                                    draggingBlockKey = localGroup.id
                                                    groupDragOffset = 0f
                                                    groupDropIndex = null
                                                    groupDropLineY = null
                                                },
                                                onDrag = { delta ->
                                                    groupDragOffset += delta
                                                    trackGroupDrop()
                                                },
                                                onDragEnd = ::dropGroup,
                                                onDragCancel = ::cancelGroupDrag,
                                            )
                                        },
                                        trailing = {
                                            ManisToggle(
                                                checked = localGroup.enabled,
                                                onCheckedChange = { next ->
                                                    scope.launch {
                                                        val res = ManisServiceClient.toggleRuleBlock(localGroup.id, next)
                                                        if (res.ok) reloadVpnIfActive(context)
                                                    }
                                                },
                                            )
                                        },
                                    ) {
                                        if (localGroup.rules.isEmpty()) {
                                            ManisMeta(tr("该规则组内还没有条目。", "No rules in this group yet."))
                                        } else {
                                            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                                localGroup.rules.take(40).forEach { r ->
                                                    Text(
                                                        r.expression,
                                                        style = ManisType.data.copy(fontSize = 12.sp),
                                                        color = if (r.enabled) colors.textSecondary else colors.textTertiary,
                                                        maxLines = 1,
                                                        overflow = TextOverflow.Ellipsis,
                                                    )
                                                }
                                                if (localGroup.rules.size > 40) {
                                                    ManisMeta(tr("其余 ${localGroup.rules.size - 40} 条请点击「编辑」查看", "+${localGroup.rules.size - 40} more in Edit"))
                                                }
                                            }
                                        }
                                        Row(
                                            Modifier.fillMaxWidth(),
                                            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                                        ) {
                                            ManisTextAction(tr("编辑规则组", "Edit Group")) {
                                                editingLocalGroup = localGroup
                                                showLocalGroupSheet = true
                                            }
                                            ManisTextAction(tr("删除", "Delete"), tone = colors.statusError) {
                                                scope.launch {
                                                    val res = ManisServiceClient.removeLocalRuleGroup(localGroup.id)
                                                    if (res.ok) {
                                                        reloadVpnIfActive(context)
                                                        onMessage(tr("已删除规则组", "Local rule group removed"))
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            remoteSource != null -> {
                                item(key = "block-${remoteSource.id}") {
                                    PipelineGroupCard(
                                        order = orderLabel(blockIndex + 1),
                                        title = remoteSource.name,
                                        target = displayProxyName(remoteSource.targetPolicy) ?: remoteSource.targetPolicy,
                                        subtitle = tr("远程 · ${remoteSource.ruleCount} 条", "Remote · ${remoteSource.ruleCount}"),
                                        enabled = remoteSource.enabled,
                                        expanded = expanded,
                                        dragging = draggingBlockKey == remoteSource.id,
                                        modifier = if (draggingBlockKey == null) Modifier.animateItem() else Modifier,
                                        onToggleExpanded = { toggleExpanded(remoteSource.id) },
                                        grip = {
                                            PipelineGrip(
                                                key = remoteSource.id,
                                                onDragStart = {
                                                    draggingBlockKey = remoteSource.id
                                                    groupDragOffset = 0f
                                                    groupDropIndex = null
                                                    groupDropLineY = null
                                                },
                                                onDrag = { delta ->
                                                    groupDragOffset += delta
                                                    trackGroupDrop()
                                                },
                                                onDragEnd = ::dropGroup,
                                                onDragCancel = ::cancelGroupDrag,
                                            )
                                        },
                                        trailing = {
                                            ManisToggle(
                                                checked = remoteSource.enabled,
                                                onCheckedChange = { next ->
                                                    scope.launch {
                                                        val res = ManisServiceClient.toggleRuleBlock(remoteSource.id, next)
                                                        if (res.ok) reloadVpnIfActive(context)
                                                    }
                                                },
                                            )
                                        },
                                    ) {
                                        if (remoteSource.previewRules.isEmpty()) {
                                            ManisMeta(tr("尚未拉取预览条目，点击「刷新」同步远程规则集。", "No cached preview; tap Sync to fetch."))
                                        } else {
                                            Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                                                remoteSource.previewRules.take(24).forEach { line ->
                                                    Text(
                                                        line,
                                                        style = ManisType.data.copy(fontSize = 11.5.sp),
                                                        color = colors.textSecondary,
                                                        maxLines = 1,
                                                        overflow = TextOverflow.Ellipsis,
                                                    )
                                                }
                                            }
                                        }
                                        Row(
                                            Modifier.fillMaxWidth(),
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                                        ) {
                                            TargetPolicyMenuAction(
                                                current = remoteSource.targetPolicy,
                                                policies = policies,
                                                onSelect = { nextTarget ->
                                                    scope.launch {
                                                        val res = ManisServiceClient.retargetRuleBlock(remoteSource.id, nextTarget)
                                                        if (res.ok) {
                                                            reloadVpnIfActive(context)
                                                            onMessage(tr("目标策略已设为 $nextTarget", "Target set to $nextTarget"))
                                                        }
                                                    }
                                                },
                                            )
                                            ManisTextAction(
                                                if (refreshingRemotes) tr("刷新中…", "Syncing…") else tr("刷新", "Sync"),
                                                onClick = {
                                                    if (refreshingRemotes) return@ManisTextAction
                                                    refreshingRemotes = true
                                                    scope.launch {
                                                        val res = ManisServiceClient.refreshRemoteRuleSources()
                                                        refreshingRemotes = false
                                                        if (res.ok && res.data != null) {
                                                            reloadVpnIfActive(context)
                                                            onMessage(tr("已刷新 ${res.data.refreshed} 个远程规则源", "Refreshed ${res.data.refreshed} remote sources"))
                                                        } else {
                                                            onMessage(res.errorMessage ?: tr("刷新失败", "Refresh failed"))
                                                        }
                                                    }
                                                },
                                            )
                                            ManisTextAction(tr("删除", "Delete"), tone = colors.statusError) {
                                                scope.launch {
                                                    val res = ManisServiceClient.removeRemoteRuleSource(remoteSource.id)
                                                    if (res.ok) {
                                                        reloadVpnIfActive(context)
                                                        onMessage(tr("已删除远程规则源", "Remote rule source removed"))
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Compact single-line FINAL fallback bar
                    item(key = "rules-fallback") {
                        CompactFallbackRow(
                            target = rules.fallbackTarget ?: "DIRECT",
                            policies = policies,
                            onSelect = { next ->
                                scope.launch {
                                    val res = ManisServiceClient.setFallbackPolicy(next)
                                    if (res.ok) {
                                        reloadVpnIfActive(context)
                                        onMessage(tr("默认兜底已设为 ${displayProxyName(next) ?: next}", "Fallback set to $next"))
                                    }
                                }
                            },
                        )
                    }

                    if (RuntimeState.warnings.isNotEmpty()) {
                        item(key = "rules-warnings") {
                            ManisCard {
                                Text(tr("解析提示", "Compiler Notices"), style = ManisType.label, color = colors.textPrimary)
                                RuntimeState.warnings.take(8).forEach { warning ->
                                    ManisMeta(warning, color = colors.statusWarning)
                                }
                            }
                        }
                    }
                }

                val dropLineY = groupDropLineY
                if (dropLineY != null) {
                    Spacer(
                        Modifier
                            .fillMaxWidth()
                            .height(2.dp)
                            .offset { IntOffset(0, dropLineY.roundToInt()) }
                            .background(colors.actionPrimary),
                    )
                }

                val draggedTitle = when (val key = draggingBlockKey) {
                    null -> null
                    MANUAL_BLOCK_KEY -> tr("手动规则", "Manual Rules") to null
                    else -> localById[key]?.let { it.name to (displayProxyName(it.targetPolicy) ?: it.targetPolicy) }
                        ?: remoteById[key]?.let { it.name to (displayProxyName(it.targetPolicy) ?: it.targetPolicy) }
                }
                val draggedHeader = draggingBlockKey?.let(::blockHeader)
                if (draggedTitle != null && draggedHeader != null) {
                    val padding = listState.layoutInfo.beforeContentPadding
                    val maxY = (listState.layoutInfo.viewportEndOffset + padding - pillHeightPx).coerceAtLeast(0f)
                    val pillY = (draggedHeader.offset + padding + groupDragOffset).coerceIn(0f, maxY)
                    Surface(
                        modifier = Modifier
                            .padding(horizontal = ManisDimens.spaceLg)
                            .fillMaxWidth()
                            .offset { IntOffset(0, pillY.roundToInt()) },
                        shape = RoundedCornerShape(ManisDimens.radiusCard),
                        color = colors.surfaceOverlay,
                        border = BorderStroke(1.dp, colors.actionPrimary),
                        shadowElevation = 6.dp,
                    ) {
                        Row(
                            Modifier
                                .height(PipelineHeaderHeight)
                                .padding(horizontal = ManisDimens.spaceMd),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                        ) {
                            Text(
                                draggedTitle.first,
                                style = ManisType.label,
                                color = colors.textPrimary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            draggedTitle.second?.let { target ->
                                ManisPill("→ $target", ManisTone.Route)
                            }
                        }
                    }
                }
            }
        }
    }

    if (showAddManualSheet) {
        ManualRuleBuilderSheet(
            policyOptions = policies,
            onDismiss = { showAddManualSheet = false },
            onSaved = { msg ->
                showAddManualSheet = false
                onMessage(msg)
            },
        )
    }

    if (showLocalGroupSheet) {
        LocalRuleGroupEditorSheet(
            existing = editingLocalGroup,
            policies = policies,
            onDismiss = {
                showLocalGroupSheet = false
                editingLocalGroup = null
            },
            onSaved = { msg ->
                showLocalGroupSheet = false
                editingLocalGroup = null
                onMessage(msg)
            },
        )
    }

    if (showRemoteSourceSheet) {
        RemoteRuleSourceAddSheet(
            policies = policies,
            onDismiss = { showRemoteSourceSheet = false },
            onSaved = { msg ->
                showRemoteSourceSheet = false
                onMessage(msg)
            },
        )
    }
}

private fun orderLabel(position: Int): String = position.toString().padStart(2, '0')

/**
 * Collapsible pipeline card with NO trailing expand chevron and NO up/down arrow buttons.
 * Tap the card header to expand/collapse rules in-place; drag the left grip to reorder.
 */
@Composable
private fun PipelineGroupCard(
    order: String,
    title: String,
    target: String?,
    subtitle: String,
    enabled: Boolean,
    expanded: Boolean,
    dragging: Boolean,
    modifier: Modifier = Modifier,
    onToggleExpanded: () -> Unit,
    grip: @Composable () -> Unit,
    trailing: @Composable () -> Unit,
    content: @Composable () -> Unit,
) {
    val colors = LocalManisColors.current
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(ManisDimens.radiusCard),
        color = if (dragging) colors.actionSoft else colors.surfaceElevated,
        border = BorderStroke(1.dp, if (expanded) colors.actionPrimary.copy(alpha = 0.4f) else colors.outlineSubtle),
        shadowElevation = if (dragging) 5.dp else 0.dp,
    ) {
        Column(Modifier.fillMaxWidth()) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = PipelineHeaderHeight)
                    .padding(start = 8.dp, end = 10.dp, top = 6.dp, bottom = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Box(
                    Modifier
                        .widthIn(min = 24.dp)
                        .height(22.dp)
                        .clip(RoundedCornerShape(ManisDimens.radiusBadge))
                        .background(colors.surfaceLow)
                        .padding(horizontal = 5.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        order,
                        style = ManisType.data.copy(fontSize = 11.sp, fontWeight = FontWeight.SemiBold),
                        color = colors.textSecondary,
                    )
                }
                grip()
                Column(
                    Modifier
                        .weight(1f)
                        .clip(RoundedCornerShape(ManisDimens.radiusRow))
                        .clickable(onClick = onToggleExpanded)
                        .padding(vertical = 2.dp, horizontal = 2.dp),
                    verticalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    Text(
                        title,
                        style = ManisType.label.copy(fontWeight = FontWeight.SemiBold),
                        color = if (enabled) colors.textPrimary else colors.textTertiary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        if (target != null) {
                            ManisPill("→ $target", ManisTone.Route)
                        }
                        Text(
                            subtitle,
                            style = ManisType.metadata,
                            color = colors.textTertiary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                trailing()
            }
            if (expanded) {
                ManisDivider()
                Column(
                    Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    content()
                }
            }
        }
    }
}

@Composable
private fun PipelineGrip(
    key: String,
    onDragStart: () -> Unit,
    onDrag: (Float) -> Unit,
    onDragEnd: () -> Unit,
    onDragCancel: () -> Unit,
) {
    val colors = LocalManisColors.current
    val dragStart by rememberUpdatedState(onDragStart)
    val drag by rememberUpdatedState(onDrag)
    val dragEnd by rememberUpdatedState(onDragEnd)
    val dragCancel by rememberUpdatedState(onDragCancel)

    Box(
        Modifier
            .size(34.dp)
            .clip(RoundedCornerShape(ManisDimens.radiusControl))
            .pointerInput(key) {
                detectDragGestures(
                    onDragStart = { dragStart() },
                    onDragEnd = { dragEnd() },
                    onDragCancel = { dragCancel() },
                    onDrag = { change, amount ->
                        change.consume()
                        drag(amount.y)
                    },
                )
            },
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            painter = painterResource(R.drawable.ic_drag_handle),
            contentDescription = tr("拖动排序", "Drag to reorder"),
            modifier = Modifier.size(18.dp),
            tint = colors.textTertiary,
        )
    }
}

@Composable
private fun TargetPolicyMenuAction(
    current: String,
    policies: List<String>,
    onSelect: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    var open by remember { mutableStateOf(false) }
    Box {
        ManisTextAction(tr("改目标", "Retarget")) { open = true }
        DropdownMenu(
            expanded = open,
            onDismissRequest = { open = false },
            containerColor = colors.surfaceOverlay,
        ) {
            for (policy in policies) {
                DropdownMenuItem(
                    text = {
                        Text(
                            displayProxyName(policy) ?: policy,
                            style = ManisType.body,
                            color = if (policy == current) colors.actionPrimary else colors.textPrimary,
                        )
                    },
                    onClick = {
                        open = false
                        onSelect(policy)
                    },
                )
            }
        }
    }
}

@Composable
private fun CompactFallbackRow(
    target: String,
    policies: List<String>,
    onSelect: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    var open by remember { mutableStateOf(false) }
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(ManisDimens.radiusCard),
        color = colors.surfaceElevated,
        border = BorderStroke(1.dp, colors.outlineSubtle),
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            ManisPill("FINAL", ManisTone.Neutral)
            Text(
                tr("未命中流量兜底", "Fallback for unmatched traffic"),
                style = ManisType.label,
                color = colors.textPrimary,
                modifier = Modifier.weight(1f),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Box {
                Box(
                    Modifier
                        .clip(RoundedCornerShape(ManisDimens.radiusControl))
                        .background(colors.routeSoft)
                        .clickable { open = true }
                        .padding(horizontal = 10.dp, vertical = 5.dp),
                ) {
                    Text(
                        "→ ${displayProxyName(target) ?: target}",
                        style = ManisType.data.copy(fontWeight = FontWeight.SemiBold),
                        color = colors.routeTrace,
                    )
                }
                DropdownMenu(
                    expanded = open,
                    onDismissRequest = { open = false },
                    containerColor = colors.surfaceOverlay,
                ) {
                    for (policy in policies) {
                        DropdownMenuItem(
                            text = {
                                Text(
                                    displayProxyName(policy) ?: policy,
                                    style = ManisType.body,
                                    color = if (policy == target) colors.actionPrimary else colors.textPrimary,
                                )
                            },
                            onClick = {
                                open = false
                                onSelect(policy)
                            },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun LocalRuleGroupEditorSheet(
    existing: ServiceLocalRuleGroup?,
    policies: List<String>,
    onDismiss: () -> Unit,
    onSaved: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val isEdit = existing != null
    var name by remember(existing) { mutableStateOf(existing?.name.orEmpty()) }
    var targetPolicy by remember(existing, policies) {
        mutableStateOf(existing?.targetPolicy ?: policies.firstOrNull() ?: "DIRECT")
    }
    var lines by remember(existing) {
        mutableStateOf(existing?.rules?.joinToString("\n") { it.expression }.orEmpty())
    }
    var saving by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    fun save() {
        val trimmed = name.trim()
        if (trimmed.isEmpty()) {
            error = tr("请输入规则组名称", "Enter a group name")
            return
        }
        val parsed = ManisServiceClient.parseLocalRuleLines(lines)
        saving = true
        scope.launch {
            val res = ManisServiceClient.upsertLocalRuleGroup(
                id = existing?.id,
                name = trimmed,
                targetPolicy = targetPolicy,
                enabled = existing?.enabled ?: true,
                rules = parsed,
            )
            saving = false
            if (res.ok) {
                reloadVpnIfActive(context)
                onSaved(if (isEdit) tr("本地规则组已更新", "Local rule group updated") else tr("本地规则组已创建", "Local rule group created"))
            } else {
                error = res.errorMessage ?: tr("保存失败", "Save failed")
            }
        }
    }

    EditorSheet(
        title = if (isEdit) tr("编辑本地规则组", "Edit Local Rule Group") else tr("新建本地规则组", "New Local Rule Group"),
        subtitle = tr("每行一条规则，支持直接写域名后缀（如 github.com）或 DOMAIN,foo.com / IP-CIDR,10.0.0.0/8", "One rule per line: bare domain suffix or DOMAIN,foo.com / IP-CIDR,10.0.0.0/8"),
        onDismiss = onDismiss,
        footer = {
            Spacer(Modifier.weight(1f))
            ManisButton(tr("取消", "Cancel"), enabled = !saving, onClick = onDismiss)
            ManisButton(
                if (saving) tr("保存中…", "Saving…") else tr("保存", "Save"),
                primary = true,
                enabled = !saving,
                onClick = ::save,
            )
        },
    ) {
        ManisTextField(
            value = name,
            onValueChange = { name = it; error = null },
            placeholder = tr("规则组名称，例如 公司内网直连", "Group name, e.g. Corp Direct"),
        )
        ManisSelect(
            label = tr("目标策略", "Target Policy"),
            options = policies,
            selected = targetPolicy,
            display = { displayProxyName(it) ?: it },
            onSelect = { targetPolicy = it },
        )
        OutlinedTextField(
            value = lines,
            onValueChange = { lines = it; error = null },
            placeholder = {
                Text(
                    "github.com\nDOMAIN,api.openai.com\nIP-CIDR,10.0.0.0/8",
                    style = ManisType.data.copy(fontSize = 12.sp),
                    color = colors.textTertiary,
                )
            },
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 140.dp, max = 260.dp),
            textStyle = ManisType.data.copy(fontSize = 12.sp),
            shape = RoundedCornerShape(ManisDimens.radiusControl),
            colors = OutlinedTextFieldDefaults.colors(
                focusedContainerColor = colors.surfaceBase,
                unfocusedContainerColor = colors.surfaceBase,
                focusedBorderColor = colors.actionPrimary,
                unfocusedBorderColor = colors.outlineSubtle,
                focusedTextColor = colors.textPrimary,
                unfocusedTextColor = colors.textPrimary,
            ),
        )
        error?.let { Text(it, style = ManisType.metadata, color = colors.statusError) }
    }
}

@Composable
internal fun RemoteRuleSourceAddSheet(
    policies: List<String>,
    onDismiss: () -> Unit,
    onSaved: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var name by remember { mutableStateOf("") }
    var url by remember { mutableStateOf("") }
    var targetPolicy by remember(policies) { mutableStateOf(policies.firstOrNull() ?: "DIRECT") }
    var saving by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    fun save() {
        val trimmedName = name.trim()
        val trimmedUrl = url.trim()
        if (trimmedName.isEmpty() || !trimmedUrl.startsWith("https://", ignoreCase = true)) {
            error = tr("请填写名称和有效的 https:// 规则集链接", "Enter name and valid https:// URL")
            return
        }
        saving = true
        scope.launch {
            val res = ManisServiceClient.upsertRemoteRuleSource(
                id = null,
                name = trimmedName,
                url = trimmedUrl,
                targetPolicy = targetPolicy,
                enabled = true,
            )
            saving = false
            if (res.ok) {
                reloadVpnIfActive(context)
                onSaved(tr("远程规则源已下载并保存", "Remote rule source saved"))
            } else {
                error = res.errorMessage ?: tr("下载或保存失败", "Failed to save remote rule source")
            }
        }
    }

    EditorSheet(
        title = tr("添加远程规则源", "Add Remote Rule Source"),
        subtitle = tr("支持 Quantumult X 与 Clash 规则列表链接", "Supports Quantumult X & Clash rule list URLs"),
        onDismiss = onDismiss,
        footer = {
            Spacer(Modifier.weight(1f))
            ManisButton(tr("取消", "Cancel"), enabled = !saving, onClick = onDismiss)
            ManisButton(
                if (saving) tr("下载中…", "Downloading…") else tr("保存", "Save"),
                primary = true,
                enabled = !saving,
                onClick = ::save,
            )
        },
    ) {
        ManisTextField(
            value = name,
            onValueChange = { name = it; error = null },
            placeholder = tr("规则集名称，例如 AI 服务", "Name, e.g. AI Services"),
        )
        ManisTextField(
            value = url,
            onValueChange = { url = it; error = null },
            placeholder = "https://raw.githubusercontent.com/.../rules.list",
        )
        ManisSelect(
            label = tr("目标策略", "Target Policy"),
            options = policies,
            selected = targetPolicy,
            display = { displayProxyName(it) ?: it },
            onSelect = { targetPolicy = it },
        )
        error?.let { Text(it, style = ManisType.metadata, color = colors.statusError) }
    }
}
