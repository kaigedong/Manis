package dev.manis.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.rememberCoroutineScope
import dev.manis.app.R
import dev.manis.app.data.MANUAL_RULE_BLOCK_KEY
import dev.manis.app.data.MobileConfig
import dev.manis.app.data.ParsedRemoteRule
import dev.manis.app.data.RULE_KINDS
import dev.manis.app.data.RemoteRuleCache
import dev.manis.app.data.RemoteRuleSourceEntry
import dev.manis.app.data.RuleEntry
import dev.manis.app.data.RuleGroupEntry
import dev.manis.app.data.Workspace
import dev.manis.app.data.nextRuleGroupId
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/** An open rule editor: a new rule for [entry]'s group, or the rule at [index] in the flat list. */
internal data class RuleEditor(val index: Int?, val entry: RuleEntry)

/** An open group editor. [saved] separates a group already in the workspace from a new draft. */
private data class GroupEditor(val group: RuleGroupEntry, val saved: Boolean)

/** The manual section is one more pipeline step, under a key no generated group id can take. */
private const val ManualSectionKey = "manual"
private const val ManualSectionTitle = "手动规则"

private const val RulesHelp = "从上到下匹配：先规则组，后手动规则，最后落到兜底。"

/** One pipeline header, and the 8dp list gap under every row. */
private val PipelineHeaderHeight = ManisDimens.rowHeight
private val PipelineRuleHeight = 52.dp
private val PipelineGap = ManisDimens.spaceSm

/** The distance between one rule row's top and the next, once the list spacing is added. */
private val RuleRowStep = PipelineRuleHeight + PipelineGap

/**
 * The routing-rules workspace: a priority pipeline of rule groups, then the manual rules, then the
 * FINAL fallback every unmatched connection lands on.
 *
 * Each header carries its 2-digit order, an immediate drag grip, the royal-violet target pill, an
 * enable switch and the expand arrow. Dragging the grip reorders the groups themselves; tapping it
 * opens the same reorder as two plain buttons, which is the single-pointer alternative WCAG 2.2
 * asks for. Rule rows reorder by dragging anywhere on the row, only inside their own section.
 * Both editors are 20dp bottom sheets, so the list stays visible behind the form.
 */
@Composable
fun RulesWorkspace(onMessage: (String) -> Unit) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val config = Workspace.config.value
    val pending = Workspace.pending.value
    val blockOrder = remember(config.ruleGroups, config.remoteRuleSources, config.ruleGroupOrder) {
        config.normalizedRuleBlockOrder()
    }
    var ruleEditor by remember { mutableStateOf<RuleEditor?>(null) }
    var groupEditor by remember { mutableStateOf<GroupEditor?>(null) }
    var remoteEditor by remember { mutableStateOf<RemoteRuleSourceEntry?>(null) }
    var creatingRemote by remember { mutableStateOf(false) }
    var refreshingRemoteId by remember { mutableStateOf<String?>(null) }
    var collapsed by rememberSaveable { mutableStateOf(emptyList<String>()) }
    var expandedRemotes by rememberSaveable { mutableStateOf(emptyList<String>()) }
    var draggingId by remember { mutableStateOf<Long?>(null) }
    var draggingIndex by remember { mutableStateOf(-1) }
    var dragOffset by remember { mutableFloatStateOf(0f) }
    var draggingBlockKey by remember { mutableStateOf<String?>(null) }
    var groupDragOffset by remember { mutableFloatStateOf(0f) }
    var groupDropIndex by remember { mutableStateOf<Int?>(null) }
    var groupDropLineY by remember { mutableStateOf<Float?>(null) }
    val rowHeightPx = with(LocalDensity.current) { RuleRowStep.toPx() }
    val pillHeightPx = with(LocalDensity.current) { PipelineHeaderHeight.toPx() }
    val listState = rememberLazyListState()

    fun saveEntries(entries: List<RuleEntry>) {
        Workspace.update { it.copy(ruleEntries = entries) }
    }

    fun sectionRules(groupId: String?): List<RuleEntry> =
        Workspace.config.value.ruleEntries.filter { it.groupId == groupId }

    fun toggleRule(rule: RuleEntry, enabled: Boolean) {
        saveEntries(
            Workspace.config.value.ruleEntries.map {
                if (it.id == rule.id) it.copy(enabled = enabled) else it
            },
        )
    }

    fun moveRule(groupId: String?, from: Int, to: Int) {
        val section = sectionRules(groupId).toMutableList()
        if (from !in section.indices || to !in section.indices) return
        section.add(to, section.removeAt(from))
        val ordered = section.iterator()
        saveEntries(
            Workspace.config.value.ruleEntries.map {
                if (it.groupId == groupId) ordered.next() else it
            },
        )
    }

    fun moveBlock(index: Int, delta: Int) {
        Workspace.update { current ->
            val order = current.normalizedRuleBlockOrder().toMutableList()
            val to = index + delta
            if (index !in order.indices || to !in order.indices) {
                current
            } else {
                order.add(to, order.removeAt(index))
                val localById = current.ruleGroups.associateBy { it.id }
                current.copy(ruleGroupOrder = order, ruleGroups = order.mapNotNull { localById[it] })
            }
        }
    }

    fun dragRule(groupId: String?, delta: Float) {
        val lastIndex = sectionRules(groupId).lastIndex
        if (draggingIndex !in 0..lastIndex) return
        dragOffset += delta
        val target = (draggingIndex + (dragOffset / rowHeightPx).roundToInt()).coerceIn(0, lastIndex)
        if (target != draggingIndex) {
            moveRule(groupId, draggingIndex, target)
            dragOffset += (draggingIndex - target) * rowHeightPx
            draggingIndex = target
        }
    }

    fun blockHeader(key: String) =
        listState.layoutInfo.visibleItemsInfo.firstOrNull { it.key == "block-$key" }

    fun trackGroupDrop() {
        val id = draggingBlockKey ?: return
        val header = blockHeader(id) ?: return
        val others = Workspace.config.value.normalizedRuleBlockOrder().filterNot { it == id }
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
        Workspace.update { current ->
            val order = current.normalizedRuleBlockOrder().toMutableList()
            val from = order.indexOf(id)
            if (from < 0 || from == slot) return@update current
            order.add(slot, order.removeAt(from))
            val localById = current.ruleGroups.associateBy { it.id }
            current.copy(ruleGroupOrder = order, ruleGroups = order.mapNotNull { localById[it] })
        }
    }

    fun editRule(rule: RuleEntry) {
        val index = Workspace.config.value.ruleEntries.indexOfFirst { it.id == rule.id }
        ruleEditor = RuleEditor(index.takeIf { it >= 0 }, rule)
    }

    Column(Modifier.fillMaxSize().background(colors.surfaceBase)) {
        ManisPageHeader(
            title = tr("分流规则", "Routing Rules"),
            trailing = {
                CompositionLocalProvider(LocalManisTightActions provides true) {
                    ManisButton(
                        tr("远程", "Remote"),
                        modifier = Modifier.widthIn(min = 56.dp),
                        onClick = {
                            remoteEditor = null
                            creatingRemote = true
                        },
                    )
                    Spacer(Modifier.width(ManisDimens.spaceXs))
                    ManisButton(
                        tr("新建组", "New Group"),
                        modifier = Modifier.widthIn(min = 64.dp),
                        onClick = {
                            groupEditor = GroupEditor(
                                group = RuleGroupEntry(
                                    id = nextRuleGroupId(),
                                    name = "",
                                    policy = config.groups.firstOrNull()?.name ?: "__MANIS_GLOBAL__",
                                ),
                                saved = false,
                            )
                        },
                    )
                    Spacer(Modifier.width(ManisDimens.spaceXs))
                    RulesApplyAction(
                        pending = pending,
                        onApply = {
                            applyWorkspace(context)
                            onMessage(tr("已应用工作区", "Workspace applied"))
                        },
                    )
                }
            },
        )

        Box(Modifier.fillMaxSize()) {
            val localById = remember(config.ruleGroups) { config.ruleGroups.associateBy { it.id } }
            val remoteById = remember(config.remoteRuleSources) { config.remoteRuleSources.associateBy { it.id } }
            val manualRules = remember(config.ruleEntries) { config.ruleEntries.filter { it.groupId == null } }
            val pageEmpty = config.ruleGroups.isEmpty() && config.remoteRuleSources.isEmpty() && config.ruleEntries.isEmpty()
            val totalRemoteRules = config.remoteRuleSources.sumOf { it.ruleCount }

            LazyColumn(
                state = listState,
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(
                    start = ManisDimens.spaceLg,
                    end = ManisDimens.spaceLg,
                    top = 0.dp,
                    bottom = ManisDimens.spaceXl,
                ),
                verticalArrangement = Arrangement.spacedBy(PipelineGap),
            ) {
                item(key = "rules-meta") {
                    val meta = buildString {
                        append(tr("${config.ruleGroups.size} 本地组", "${config.ruleGroups.size} local"))
                        if (config.remoteRuleSources.isNotEmpty()) {
                            append(" · ")
                            append(tr("${config.remoteRuleSources.size} 远程集 ($totalRemoteRules)", "${config.remoteRuleSources.size} remote ($totalRemoteRules)"))
                        }
                        append(" · ")
                        append(tr("${config.ruleEntries.size} 条", "${config.ruleEntries.size} rules"))
                    }
                    PipelineMeta(
                        meta = meta,
                        hint = tr("自上而下依次匹配", "Top-to-bottom priority"),
                    )
                }

                blockOrder.forEachIndexed { blockIndex, blockKey ->
                    val localGroup = localById[blockKey]
                    val remoteSource = remoteById[blockKey]
                    when {
                        localGroup != null -> {
                            val rules = config.ruleEntries.filter { it.groupId == localGroup.id }
                            val expanded = localGroup.id !in collapsed
                            item(key = "block-${localGroup.id}") {
                                PipelineCard(
                                    order = orderLabel(blockIndex + 1),
                                    title = localGroup.name,
                                    target = policyLabel(localGroup.policy),
                                    count = rules.size,
                                    titleColor = if (localGroup.enabled) colors.textPrimary else colors.textTertiary,
                                    expanded = expanded,
                                    dragging = draggingBlockKey == localGroup.id,
                                    modifier = if (draggingBlockKey == null) Modifier.animateItem() else Modifier,
                                    onToggleExpanded = {
                                        collapsed = if (expanded) collapsed + localGroup.id else collapsed - localGroup.id
                                    },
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
                                            menu = { dismiss ->
                                                ReorderMenu(
                                                    canMoveUp = blockIndex > 0,
                                                    canMoveDown = blockIndex < blockOrder.lastIndex,
                                                    onMoveUp = {
                                                        dismiss()
                                                        moveBlock(blockIndex, -1)
                                                    },
                                                    onMoveDown = {
                                                        dismiss()
                                                        moveBlock(blockIndex, 1)
                                                    },
                                                    onSettings = {
                                                        dismiss()
                                                        groupEditor = GroupEditor(localGroup, saved = true)
                                                    },
                                                )
                                            },
                                        )
                                    },
                                    switch = {
                                        ManisToggle(checked = localGroup.enabled, onCheckedChange = { enabled ->
                                            Workspace.update { current ->
                                                current.copy(
                                                    ruleGroups = current.ruleGroups.map {
                                                        if (it.id == localGroup.id) it.copy(enabled = enabled) else it
                                                    },
                                                )
                                            }
                                        })
                                    },
                                )
                            }
                            if (expanded) {
                                if (rules.isEmpty()) {
                                    item(key = "group-empty-${localGroup.id}") {
                                        PipelineNote(tr("这个组还没有规则。", "No rules in this group yet."))
                                    }
                                } else {
                                    ruleRows(
                                        rules = rules,
                                        target = localGroup.policy,
                                        draggingId = draggingId,
                                        dragOffset = dragOffset,
                                        onToggle = ::toggleRule,
                                        onEdit = ::editRule,
                                        onDragStart = { at ->
                                            draggingId = rules[at].id
                                            draggingIndex = at
                                            dragOffset = 0f
                                        },
                                        onDrag = { delta -> dragRule(localGroup.id, delta) },
                                        onDragEnd = {
                                            draggingId = null
                                            draggingIndex = -1
                                            dragOffset = 0f
                                        },
                                    )
                                }
                                item(key = "group-add-${localGroup.id}") {
                                    PipelineAddRow(
                                        onClick = {
                                            ruleEditor = RuleEditor(null, RuleEntry(groupId = localGroup.id))
                                        },
                                        extraLabel = tr("组设置", "Group Settings"),
                                        onExtra = { groupEditor = GroupEditor(localGroup, saved = true) },
                                    )
                                }
                            }
                        }

                        remoteSource != null -> {
                            val expanded = remoteSource.id in expandedRemotes
                            val refreshing = refreshingRemoteId == remoteSource.id
                            item(key = "block-${remoteSource.id}") {
                                PipelineCard(
                                    order = orderLabel(blockIndex + 1),
                                    title = remoteSource.name,
                                    target = policyLabel(remoteSource.target),
                                    meta = tr("远程 · ${remoteSource.ruleCount} 条", "Remote · ${remoteSource.ruleCount}"),
                                    titleColor = if (remoteSource.enabled) colors.textPrimary else colors.textTertiary,
                                    expanded = expanded,
                                    dragging = draggingBlockKey == remoteSource.id,
                                    modifier = if (draggingBlockKey == null) Modifier.animateItem() else Modifier,
                                    onToggleExpanded = {
                                        expandedRemotes = if (expanded) {
                                            expandedRemotes - remoteSource.id
                                        } else {
                                            expandedRemotes + remoteSource.id
                                        }
                                    },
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
                                            menu = { dismiss ->
                                                ReorderMenu(
                                                    canMoveUp = blockIndex > 0,
                                                    canMoveDown = blockIndex < blockOrder.lastIndex,
                                                    onMoveUp = {
                                                        dismiss()
                                                        moveBlock(blockIndex, -1)
                                                    },
                                                    onMoveDown = {
                                                        dismiss()
                                                        moveBlock(blockIndex, 1)
                                                    },
                                                    onSettings = {
                                                        dismiss()
                                                        creatingRemote = false
                                                        remoteEditor = remoteSource
                                                    },
                                                )
                                            },
                                        )
                                    },
                                    switch = {
                                        ManisToggle(checked = remoteSource.enabled, onCheckedChange = { enabled ->
                                            Workspace.update { current ->
                                                current.copy(
                                                    remoteRuleSources = current.remoteRuleSources.map {
                                                        if (it.id == remoteSource.id) it.copy(enabled = enabled) else it
                                                    },
                                                )
                                            }
                                        })
                                    },
                                )
                            }
                            if (expanded) {
                                item(key = "remote-preview-${remoteSource.id}") {
                                    RemoteRulePreviewCard(
                                        source = remoteSource,
                                        refreshing = refreshing,
                                        onRefresh = {
                                            if (refreshing) return@RemoteRulePreviewCard
                                            refreshingRemoteId = remoteSource.id
                                            scope.launch {
                                                val res = withContext(Dispatchers.IO) {
                                                    RemoteRuleCache.refreshOne(context, remoteSource)
                                                }
                                                refreshingRemoteId = null
                                                res.onSuccess { count ->
                                                    applyWorkspace(context)
                                                    onMessage(tr("已更新「${remoteSource.name}」（$count 条）", "Updated ${remoteSource.name} ($count rules)"))
                                                }.onFailure { err ->
                                                    onMessage(tr("刷新失败：${err.message}", "Refresh failed: ${err.message}"))
                                                }
                                            }
                                        },
                                        onEdit = {
                                            creatingRemote = false
                                            remoteEditor = remoteSource
                                        },
                                    )
                                }
                            }
                        }

                        blockKey == MANUAL_RULE_BLOCK_KEY -> {
                            val manualExpanded = ManualSectionKey !in collapsed
                            item(key = "block-$MANUAL_RULE_BLOCK_KEY") {
                                PipelineCard(
                                    order = orderLabel(blockIndex + 1),
                                    title = tr(ManualSectionTitle, "Manual Rules"),
                                    target = null,
                                    meta = tr("${manualRules.size} 条", "${manualRules.size} rules"),
                                    expanded = manualExpanded,
                                    dragging = draggingBlockKey == MANUAL_RULE_BLOCK_KEY,
                                    modifier = if (draggingBlockKey == null) Modifier.animateItem() else Modifier,
                                    onToggleExpanded = {
                                        collapsed = if (manualExpanded) {
                                            collapsed + ManualSectionKey
                                        } else {
                                            collapsed - ManualSectionKey
                                        }
                                    },
                                    grip = {
                                        PipelineGrip(
                                            key = MANUAL_RULE_BLOCK_KEY,
                                            onDragStart = {
                                                draggingBlockKey = MANUAL_RULE_BLOCK_KEY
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
                                            menu = { dismiss ->
                                                ReorderMenu(
                                                    canMoveUp = blockIndex > 0,
                                                    canMoveDown = blockIndex < blockOrder.lastIndex,
                                                    onMoveUp = {
                                                        dismiss()
                                                        moveBlock(blockIndex, -1)
                                                    },
                                                    onMoveDown = {
                                                        dismiss()
                                                        moveBlock(blockIndex, 1)
                                                    },
                                                    onSettings = {
                                                        dismiss()
                                                        ruleEditor = RuleEditor(null, RuleEntry())
                                                    },
                                                )
                                            },
                                        )
                                    },
                                )
                            }
                            if (manualExpanded) {
                                if (manualRules.isEmpty()) {
                                    if (pageEmpty) {
                                        item(key = "rules-empty") {
                                            EmptyRules(onAdd = { ruleEditor = RuleEditor(null, RuleEntry()) })
                                        }
                                    } else {
                                        item(key = "rules-manual-empty") {
                                            PipelineNote(tr("还没有手动规则。", "No manual rules yet."))
                                        }
                                    }
                                } else {
                                    ruleRows(
                                        rules = manualRules,
                                        target = null,
                                        draggingId = draggingId,
                                        dragOffset = dragOffset,
                                        onToggle = ::toggleRule,
                                        onEdit = ::editRule,
                                        onDragStart = { at ->
                                            draggingId = manualRules[at].id
                                            draggingIndex = at
                                            dragOffset = 0f
                                        },
                                        onDrag = { delta -> dragRule(null, delta) },
                                        onDragEnd = {
                                            draggingId = null
                                            draggingIndex = -1
                                            dragOffset = 0f
                                        },
                                    )
                                }
                                if (!pageEmpty) {
                                    item(key = "rules-manual-add") {
                                        PipelineAddRow(onClick = { ruleEditor = RuleEditor(null, RuleEntry()) })
                                    }
                                }
                            }
                        }
                    }
                }

                item(key = "rules-fallback") {
                    FallbackCard(
                        target = config.defaultRuleTarget,
                        policies = policyOptions(config),
                        onSelectTarget = { selected ->
                            Workspace.update { it.copy(defaultRuleTarget = selected) }
                            onMessage(tr("默认兜底已设为 ${policyLabel(selected)}，点「应用」生效", "Fallback set to ${policyLabel(selected)}"))
                        },
                    )
                }
                item(key = "rules-help") {
                    ManisMeta(
                        tr(
                            "从上到下依次匹配本地规则组、远程规则集与手动规则，未命中的流量落入底部 FINAL 兜底。",
                            "Matched top-to-bottom across local groups, remote rule sets, and manual rules, falling back to FINAL.",
                        ),
                        maxLines = 2,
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
                MANUAL_RULE_BLOCK_KEY -> tr(ManualSectionTitle, "Manual Rules") to null
                else -> localById[key]?.let { it.name to policyLabel(it.policy) }
                    ?: remoteById[key]?.let { it.name to policyLabel(it.target) }
            }
            val draggedHeader = draggingBlockKey?.let(::blockHeader)
            if (draggedTitle != null && draggedHeader != null) {
                val padding = listState.layoutInfo.beforeContentPadding
                val maxY = (listState.layoutInfo.viewportEndOffset + padding - pillHeightPx)
                    .coerceAtLeast(0f)
                val pillY = (draggedHeader.offset + padding + groupDragOffset).coerceIn(0f, maxY)
                Surface(
                    modifier = Modifier
                        .padding(horizontal = ManisDimens.spaceLg)
                        .fillMaxWidth()
                        .offset { IntOffset(0, pillY.roundToInt()) },
                    shape = RoundedCornerShape(ManisDimens.radiusCard),
                    color = colors.surfaceOverlay,
                    border = androidx.compose.foundation.BorderStroke(1.dp, colors.outlineSubtle),
                    shadowElevation = 8.dp,
                ) {
                    Row(
                        Modifier
                            .height(PipelineHeaderHeight)
                            .padding(horizontal = ManisDimens.spaceLg),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                    ) {
                        Column(Modifier.weight(1f)) {
                            Text(
                                draggedTitle.first,
                                style = ManisType.label,
                                color = colors.textPrimary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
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

    val state = ruleEditor
    if (state != null) {
        RuleEditorPane(
            initial = state.entry,
            editingIndex = state.index,
            existing = config.ruleEntries,
            policies = policyOptions(config),
            groups = config.ruleGroups,
            onCancel = { ruleEditor = null },
            onDelete = {
                val existingRules = Workspace.config.value.ruleEntries
                saveEntries(existingRules.filterNot { it.id == state.entry.id })
                ruleEditor = null
                onMessage("规则已删除")
            },
            onConfirm = { entry ->
                val existingRules = Workspace.config.value.ruleEntries
                saveEntries(
                    if (state.index == null) {
                        existingRules + entry
                    } else {
                        existingRules.map { if (it.id == state.entry.id) entry.copy(id = it.id) else it }
                    },
                )
                ruleEditor = null
                onMessage("规则已保存，点「应用」生效")
            },
        )
    }

    val openGroup = groupEditor
    if (openGroup != null) {
        RuleGroupEditorPane(
            initial = openGroup.group,
            saved = openGroup.saved,
            siblings = config.ruleGroups,
            ruleCount = config.ruleEntries.count { it.groupId == openGroup.group.id },
            policies = policyOptions(config),
            onCancel = { groupEditor = null },
            onDelete = {
                Workspace.update { current ->
                    current.copy(
                        ruleGroups = current.ruleGroups.filterNot { it.id == openGroup.group.id },
                        ruleEntries = current.ruleEntries.filterNot { it.groupId == openGroup.group.id },
                    )
                }
                groupEditor = null
                onMessage("规则组已删除")
            },
            onConfirm = { group ->
                Workspace.update { current ->
                    val isNew = current.ruleGroups.none { it.id == group.id }
                    val nextGroups = if (isNew) {
                        current.ruleGroups + group
                    } else {
                        current.ruleGroups.map { if (it.id == group.id) group else it }
                    }
                    val nextOrder = if (isNew && group.id !in current.ruleGroupOrder) {
                        val base = current.normalizedRuleBlockOrder().toMutableList()
                        val manualIdx = base.indexOf(MANUAL_RULE_BLOCK_KEY)
                        if (manualIdx >= 0) base.add(manualIdx, group.id) else base.add(group.id)
                        base
                    } else {
                        current.ruleGroupOrder
                    }
                    current.copy(ruleGroups = nextGroups, ruleGroupOrder = nextOrder)
                }
                groupEditor = null
                onMessage(tr("规则组已保存，点「应用」生效", "Rule group saved"))
            },
        )
    }

    if (creatingRemote || remoteEditor != null) {
        RemoteRuleSourceEditorDialog(
            initial = remoteEditor,
            policies = policyOptions(config),
            onDismiss = {
                creatingRemote = false
                remoteEditor = null
            },
            onSave = { saved, urlChanged ->
                val isEdit = remoteEditor != null
                Workspace.update { current ->
                    val list = if (isEdit) {
                        current.remoteRuleSources.map { if (it.id == saved.id) saved else it }
                    } else {
                        current.remoteRuleSources + saved
                    }
                    val order = if (!isEdit && saved.id !in current.ruleGroupOrder) {
                        val base = current.normalizedRuleBlockOrder().toMutableList()
                        val manualIdx = base.indexOf(MANUAL_RULE_BLOCK_KEY)
                        if (manualIdx >= 0) base.add(manualIdx, saved.id) else base.add(saved.id)
                        base
                    } else {
                        current.ruleGroupOrder
                    }
                    current.copy(remoteRuleSources = list, ruleGroupOrder = order)
                }
                creatingRemote = false
                remoteEditor = null
                if (!isEdit || urlChanged) {
                    onMessage(tr("已保存，正在下载规则集…", "Saved, downloading rule list…"))
                    scope.launch {
                        val res = withContext(Dispatchers.IO) {
                            RemoteRuleCache.refreshOne(context, saved)
                        }
                        res.onSuccess { count ->
                            applyWorkspace(context)
                            onMessage(tr("规则集已就绪（$count 条）并应用", "Rule set ready ($count rules)"))
                        }.onFailure { err ->
                            onMessage(tr("下载失败：${err.message}", "Download failed: ${err.message}"))
                        }
                    }
                } else {
                    onMessage(tr("远程规则集已更新，点「应用」生效", "Remote rule source updated"))
                }
            },
        )
    }
}

/** `01`, `02`, …: the priority position that reads as a pipeline step. */
private fun orderLabel(position: Int): String = position.toString().padStart(2, '0')

/** The rows of one section, with drag targets clamped to it. */
private fun LazyListScope.ruleRows(
    rules: List<RuleEntry>,
    /** The group's policy, or null in the manual section where rows state their own. */
    target: String?,
    draggingId: Long?,
    dragOffset: Float,
    onToggle: (RuleEntry, Boolean) -> Unit,
    onEdit: (RuleEntry) -> Unit,
    onDragStart: (Int) -> Unit,
    onDrag: (Float) -> Unit,
    onDragEnd: () -> Unit,
) {
    itemsIndexed(items = rules, key = { _, rule -> rule.id }) { index, rule ->
        val dragging = draggingId == rule.id
        PipelineRuleRow(
            rule = rule,
            groupTarget = target,
            dragging = dragging,
            offset = if (dragging) dragOffset else 0f,
            modifier = if (dragging) Modifier else Modifier.animateItem(),
            onToggle = { enabled -> onToggle(rule, enabled) },
            onEdit = { onEdit(rule) },
            onDragStart = { onDragStart(index) },
            onDrag = onDrag,
            onDragEnd = onDragEnd,
        )
    }
}

/** The page's own meta line: how many steps there are, and which way they run. */
@Composable
private fun PipelineMeta(meta: String, hint: String) {
    val colors = LocalManisColors.current
    Row(
        Modifier
            .fillMaxWidth()
            .padding(top = ManisDimens.spaceXs, bottom = ManisDimens.spaceXs),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
    ) {
        Text(meta, style = ManisType.data, color = colors.textSecondary, maxLines = 1)
        Spacer(Modifier.weight(1f))
        Text(
            hint,
            style = ManisType.metadata,
            color = colors.textTertiary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** The 2-digit mono order badge that opens every pipeline step. */
@Composable
private fun OrderBadge(text: String) {
    val colors = LocalManisColors.current
    Box(
        Modifier
            .widthIn(min = 26.dp)
            .height(24.dp)
            .clip(RoundedCornerShape(ManisDimens.radiusBadge))
            .background(colors.surfaceLow)
            .padding(horizontal = ManisDimens.spaceXs),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text,
            style = ManisType.data.copy(fontSize = 11.sp, fontWeight = FontWeight.SemiBold),
            color = colors.textSecondary,
            maxLines = 1,
        )
    }
}

/**
 * One pipeline step: order badge, grip, name over its route pill, enable switch and expand arrow.
 * The grip slot is held open even where there is nothing to drag, so every step keeps one x grid.
 */
@Composable
private fun PipelineCard(
    order: String,
    title: String,
    modifier: Modifier = Modifier,
    /** The royal-violet route target; null in the manual section, which routes per rule. */
    target: String? = null,
    count: Int = 0,
    meta: String? = null,
    titleColor: Color? = null,
    expanded: Boolean = true,
    dragging: Boolean = false,
    grip: (@Composable () -> Unit)? = null,
    switch: (@Composable () -> Unit)? = null,
    onToggleExpanded: (() -> Unit)? = null,
) {
    val colors = LocalManisColors.current
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(ManisDimens.radiusCard),
        color = if (dragging) colors.actionSoft else colors.surfaceElevated,
        border = androidx.compose.foundation.BorderStroke(1.dp, colors.outlineSubtle),
        shadowElevation = if (dragging) 6.dp else 0.dp,
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .height(PipelineHeaderHeight)
                .padding(start = ManisDimens.spaceSm, end = ManisDimens.spaceXs),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceXs),
        ) {
            OrderBadge(order)
            if (grip != null) {
                Box(Modifier.size(ManisDimens.minTouch), contentAlignment = Alignment.Center) {
                    grip()
                }
            } else {
                // The manual step cannot be dragged, so its slot stays empty rather than collapsing.
                Spacer(Modifier.width(ManisDimens.minTouch))
            }
            Column(
                Modifier
                    .weight(1f)
                    .then(
                        if (onToggleExpanded != null) {
                            Modifier.clickable(onClick = onToggleExpanded)
                        } else {
                            Modifier
                        },
                    )
                    .padding(vertical = ManisDimens.spaceXs),
                verticalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                Text(
                    title,
                    style = ManisType.label,
                    color = titleColor ?: colors.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                when {
                    target != null -> ManisPill(
                        if (count > 0) "→ $target · $count 条" else "→ $target",
                        ManisTone.Route,
                    )
                    meta != null -> Text(
                        meta,
                        style = ManisType.metadata,
                        color = colors.textTertiary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Box(
                Modifier
                    .width(ManisDimens.switchWidth)
                    .height(ManisDimens.minTouch),
                contentAlignment = Alignment.Center,
            ) {
                switch?.invoke()
            }
            if (onToggleExpanded != null) {
                ManisIconButton(
                    icon = Icons.Filled.KeyboardArrowDown,
                    contentDescription = if (expanded) "收起" else "展开",
                    onClick = onToggleExpanded,
                    rotationDegrees = if (expanded) 180f else 0f,
                )
            } else {
                Spacer(Modifier.width(ManisDimens.iconTarget))
            }
        }
    }
}

/**
 * The grip: drag it to reorder, or tap it for the 上移 / 下移 menu. Both paths end in the same
 * order state, and the menu is what makes the reorder reachable with a single pointer.
 */
@Composable
private fun PipelineGrip(
    key: String,
    onDragStart: () -> Unit,
    onDrag: (Float) -> Unit,
    onDragEnd: () -> Unit,
    onDragCancel: () -> Unit,
    menu: @Composable (dismiss: () -> Unit) -> Unit,
) {
    val colors = LocalManisColors.current
    var menuOpen by remember { mutableStateOf(false) }
    val dragStart by rememberUpdatedState(onDragStart)
    val drag by rememberUpdatedState(onDrag)
    val dragEnd by rememberUpdatedState(onDragEnd)
    val dragCancel by rememberUpdatedState(onDragCancel)

    Box {
        Box(
            Modifier
                .size(ManisDimens.minTouch)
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
                }
                .pointerInput(key) { detectTapGestures { menuOpen = true } },
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                painter = painterResource(R.drawable.ic_drag_handle),
                contentDescription = "拖动排序，或点按打开排序菜单",
                modifier = Modifier.size(24.dp),
                tint = colors.textTertiary,
            )
        }
        DropdownMenu(
            expanded = menuOpen,
            onDismissRequest = { menuOpen = false },
            containerColor = colors.surfaceOverlay,
            shape = RoundedCornerShape(ManisDimens.radiusCard),
        ) {
            menu { menuOpen = false }
        }
    }
}

/** The single-pointer reorder: the same two moves the drag produces, plus the group's own settings. */
@Composable
private fun ReorderMenu(
    canMoveUp: Boolean,
    canMoveDown: Boolean,
    onMoveUp: () -> Unit,
    onMoveDown: () -> Unit,
    onSettings: () -> Unit,
) {
    val colors = LocalManisColors.current
    DropdownMenuItem(
        text = {
            Text(
                "上移优先级",
                style = ManisType.body,
                color = if (canMoveUp) colors.textPrimary else colors.textTertiary,
            )
        },
        enabled = canMoveUp,
        onClick = onMoveUp,
    )
    DropdownMenuItem(
        text = {
            Text(
                "下移优先级",
                style = ManisType.body,
                color = if (canMoveDown) colors.textPrimary else colors.textTertiary,
            )
        },
        enabled = canMoveDown,
        onClick = onMoveDown,
    )
    DropdownMenuItem(
        text = { Text("组设置", style = ManisType.body, color = colors.textPrimary) },
        onClick = onSettings,
    )
}

/** Expandable preview of cached remote rules plus refresh/edit actions. */
@Composable
private fun RemoteRulePreviewCard(
    source: RemoteRuleSourceEntry,
    refreshing: Boolean,
    onRefresh: () -> Unit,
    onEdit: () -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    var preview by remember(source.id, source.updatedAtEpochSecs, source.ruleCount) {
        mutableStateOf<List<ParsedRemoteRule>>(emptyList())
    }
    LaunchedEffect(source.id, source.updatedAtEpochSecs, source.ruleCount) {
        preview = withContext(Dispatchers.IO) {
            RemoteRuleCache.previewRules(context, source.id, limit = 40)
        }
    }

    ManisCard {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Box(Modifier.weight(1f)) {
                ManisMeta(
                    source.updatedAtEpochSecs?.let {
                        tr("更新于 ${formatShortUpdatedTime(it)}", "Updated ${formatShortUpdatedTime(it)}")
                    } ?: tr("尚未下载缓存", "Not downloaded yet"),
                )
            }
            SmallChipAction(
                label = if (refreshing) tr("刷新中…", "Refreshing…") else tr("刷新", "Refresh"),
                danger = false,
                onClick = onRefresh,
            )
            SmallChipAction(
                label = tr("编辑源", "Edit"),
                danger = false,
                onClick = onEdit,
            )
        }
        if (preview.isEmpty()) {
            ManisMeta(tr("点击「刷新」下载此远程规则集内容。", "Tap Refresh to download this rule set."))
        } else {
            preview.forEachIndexed { idx, rule ->
                if (idx > 0) ManisDivider()
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = rule.kind,
                        style = ManisType.data.copy(fontSize = 11.sp),
                        color = colors.routeTrace,
                        maxLines = 1,
                    )
                    Text(
                        text = rule.value,
                        style = ManisType.data.copy(fontSize = 12.sp),
                        color = colors.textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
            if (source.ruleCount > preview.size) {
                ManisMeta(
                    tr(
                        "仅预览前 ${preview.size} 条（共 ${source.ruleCount} 条已全部生效）",
                        "Showing first ${preview.size} of ${source.ruleCount} active rules",
                    ),
                )
            }
        }
    }
}

/** The last step: everything the rules above did not match. Dashed, clickable to change target. */
@Composable
private fun FallbackCard(
    target: String,
    policies: List<String>,
    onSelectTarget: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    var menuOpen by remember { mutableStateOf(false) }
    Box(Modifier.fillMaxWidth()) {
        Row(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(ManisDimens.radiusCard))
                .background(colors.surfaceLow)
                .clickable { menuOpen = true }
                .drawBehind {
                    drawRoundRect(
                        color = colors.outlineStrong,
                        cornerRadius = CornerRadius(ManisDimens.radiusCard.toPx()),
                        style = Stroke(
                            width = 1.dp.toPx(),
                            pathEffect = PathEffect.dashPathEffect(
                                floatArrayOf(6.dp.toPx(), 4.dp.toPx()),
                            ),
                        ),
                    )
                }
                .padding(horizontal = ManisDimens.spaceLg, vertical = ManisDimens.spaceMd),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
        ) {
            OrderBadge("END")
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(
                    tr("FINAL · 默认兜底", "FINAL · Default Fallback"),
                    style = ManisType.label,
                    color = colors.textPrimary,
                    maxLines = 1,
                )
                Text(
                    tr("点击切换未命中规则时的默认策略", "Tap to change fallback policy for unmatched traffic"),
                    style = ManisType.metadata,
                    color = colors.textTertiary,
                    maxLines = 2,
                )
            }
            ManisPill("→ ${policyLabel(target)}", ManisTone.Route)
        }
        DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
            for (policy in policies) {
                DropdownMenuItem(
                    text = {
                        Text(
                            policyLabel(policy),
                            style = ManisType.body,
                            fontWeight = if (policy == target) FontWeight.SemiBold else FontWeight.Normal,
                            color = if (policy == target) colors.actionPrimary else colors.textPrimary,
                        )
                    },
                    onClick = {
                        menuOpen = false
                        if (policy != target) onSelectTarget(policy)
                    },
                )
            }
        }
    }
}

/** A rule row: its kind, what it matches, and the switch that keeps it in force. */
@Composable
private fun PipelineRuleRow(
    rule: RuleEntry,
    /** The group's policy, or null in the manual section where the rule's own policy applies. */
    groupTarget: String?,
    dragging: Boolean,
    offset: Float,
    modifier: Modifier = Modifier,
    onToggle: (Boolean) -> Unit,
    onEdit: () -> Unit,
    onDragStart: () -> Unit,
    onDrag: (Float) -> Unit,
    onDragEnd: () -> Unit,
) {
    val colors = LocalManisColors.current
    val dragStart by rememberUpdatedState(onDragStart)
    val drag by rememberUpdatedState(onDrag)
    val dragEnd by rememberUpdatedState(onDragEnd)
    Surface(
        onClick = onEdit,
        modifier = modifier
            .fillMaxWidth()
            // One step in from the header so the rows read as the body of the step above them.
            .padding(start = ManisDimens.spaceLg)
            .height(PipelineRuleHeight)
            .zIndex(if (dragging) 1f else 0f)
            .graphicsLayer { translationY = offset },
        shape = RoundedCornerShape(ManisDimens.radiusControl),
        color = if (dragging) colors.actionSoft else colors.surfaceElevated,
        border = androidx.compose.foundation.BorderStroke(1.dp, colors.outlineSubtle),
        shadowElevation = if (dragging) 6.dp else 0.dp,
    ) {
        Row(
            Modifier
                .fillMaxSize()
                .pointerInput(rule.id) {
                    detectDragGestures(
                        onDragStart = { dragStart() },
                        onDragEnd = { dragEnd() },
                        onDragCancel = { dragEnd() },
                        onDrag = { change, amount ->
                            change.consume()
                            drag(amount.y)
                        },
                    )
                }
                .padding(start = ManisDimens.spaceMd, end = ManisDimens.spaceXs),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
        ) {
            ManisPill(rule.kind, ManisTone.Neutral)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                Text(
                    if (rule.kind == "FINAL") "所有剩余流量" else rule.value,
                    style = ManisType.data,
                    color = if (rule.enabled) colors.textPrimary else colors.textTertiary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                // A group header states the target for all its rows; a manual rule states its own.
                if (groupTarget == null) {
                    Text(
                        "→ ${policyLabel(rule.policy)}",
                        style = ManisType.metadata,
                        color = colors.textTertiary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Box(
                Modifier
                    .width(ManisDimens.switchWidth)
                    .height(ManisDimens.minTouch),
                contentAlignment = Alignment.Center,
            ) {
                ManisToggle(checked = rule.enabled, onCheckedChange = onToggle)
            }
        }
    }
}

/** A section's placeholder, indented to the rows so it reads as part of that step. */
@Composable
private fun PipelineNote(text: String) {
    Text(
        text,
        style = ManisType.metadata,
        color = LocalManisColors.current.textTertiary,
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = ManisDimens.spaceLg + ManisDimens.spaceMd),
    )
}

/** The one way to add a rule to a section, under its last row. */
@Composable
private fun PipelineAddRow(
    onClick: () -> Unit,
    extraLabel: String? = null,
    onExtra: (() -> Unit)? = null,
) {
    val colors = LocalManisColors.current
    Row(
        Modifier
            .fillMaxWidth()
            .height(ManisDimens.minTouch)
            .clip(RoundedCornerShape(ManisDimens.radiusControl))
            .clickable(onClick = onClick)
            .padding(start = ManisDimens.spaceLg + ManisDimens.spaceMd, end = ManisDimens.spaceSm),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("＋ 添加规则", style = ManisType.metadata, color = colors.textSecondary, maxLines = 1)
        if (extraLabel != null && onExtra != null) {
            Spacer(Modifier.weight(1f))
            // The group's own settings sit with its content, so a header tap means one thing.
            ManisTextAction(extraLabel, onClick = onExtra)
        }
    }
}

/** The page with nothing in it: one sentence and one filled way to start. */
@Composable
private fun EmptyRules(onAdd: () -> Unit) {
    ManisCard {
        ManisMeta("还没有规则。添加一条 DOMAIN-SUFFIX 或 IP-CIDR 规则即可开始。")
        ManisButton("添加规则", primary = true, onClick = onAdd)
    }
}

/** The cobalt apply action: filled only while the workspace has changes waiting. */
@Composable
private fun RulesApplyAction(pending: Boolean, onApply: () -> Unit) {
    val colors = LocalManisColors.current
    Row(
        Modifier
            .height(ManisDimens.controlCompact)
            .clip(CircleShape)
            .background(if (pending) colors.actionPrimary else colors.buttonBg)
            .clickable(enabled = pending, onClick = onApply)
            .padding(horizontal = ManisDimens.spaceLg),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        // The amber dot is the pending-change mark: colour alone never carries the state.
        if (pending) {
            Box(Modifier.size(6.dp).clip(CircleShape).background(colors.statusWarning))
        }
        Text(
            "应用",
            style = ManisType.label,
            color = if (pending) colors.actionOnPrimary else colors.textTertiary,
            maxLines = 1,
        )
    }
}

/**
 * The 20dp editor sheet: drag handle, scrolling body and a 48dp submit bar that rides the keyboard
 * via `imePadding`. Shared by the rule and rule-group editors.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun EditorSheet(
    title: String,
    onDismiss: () -> Unit,
    footer: @Composable RowScope.() -> Unit,
    subtitle: String? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = LocalManisColors.current
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        shape = RoundedCornerShape(
            topStart = ManisDimens.radiusSheet,
            topEnd = ManisDimens.radiusSheet,
        ),
        containerColor = colors.surfaceOverlay,
        scrimColor = colors.scrim,
        dragHandle = {
            Box(
                Modifier
                    .padding(top = ManisDimens.spaceMd, bottom = ManisDimens.spaceXs)
                    .size(width = 36.dp, height = 4.dp)
                    .clip(RoundedCornerShape(9999.dp))
                    .background(colors.outlineStrong.copy(alpha = 0.45f)),
            )
        },
    ) {
        Column(
            Modifier
                .fillMaxWidth()
                .windowInsetsPadding(WindowInsets.ime.union(WindowInsets.navigationBars)),
        ) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .padding(start = ManisDimens.spaceXl, end = ManisDimens.spaceSm),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text(title, style = ManisType.dialogTitle, color = colors.textPrimary)
                    if (subtitle != null) ManisMeta(subtitle, maxLines = 2)
                }
                Box(
                    Modifier
                        .size(ManisDimens.minTouch)
                        .clip(CircleShape)
                        .clickable(onClick = onDismiss),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        painter = painterResource(R.drawable.ic_close),
                        contentDescription = "关闭",
                        modifier = Modifier.size(20.dp),
                        tint = colors.textSecondary,
                    )
                }
            }
            Column(
                Modifier
                    .fillMaxWidth()
                    .weight(1f, fill = false)
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = ManisDimens.spaceXl, vertical = ManisDimens.spaceMd),
                verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
                content = content,
            )
            ManisDivider()
            Row(
                Modifier
                    .fillMaxWidth()
                    .height(ManisDimens.minTouch)
                    .padding(horizontal = ManisDimens.spaceLg),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                content = footer,
            )
        }
    }
}

@Composable
internal fun RuleEditorPane(
    initial: RuleEntry,
    editingIndex: Int?,
    existing: List<RuleEntry>,
    policies: List<String>,
    groups: List<RuleGroupEntry> = emptyList(),
    onCancel: () -> Unit,
    onDelete: () -> Unit,
    onConfirm: (RuleEntry) -> Unit,
) {
    val colors = LocalManisColors.current
    // The picker lists the manual group plus every saved group, and maps names back to ids.
    val groupChoices = listOf<Pair<String?, String>>(null to ManualSectionTitle) +
        groups.map { it.id to it.name }
    var kind by remember { mutableStateOf(initial.kind) }
    var value by remember { mutableStateOf(initial.value) }
    // Untouched while the rule sits in a group, so moving it back to manual restores its policy.
    var policy by remember { mutableStateOf(initial.policy) }
    var groupId by remember { mutableStateOf(initial.groupId) }
    var error by remember { mutableStateOf<String?>(null) }
    val group = groups.firstOrNull { it.id == groupId }

    fun submit() {
        if (kind != "FINAL" && value.isBlank()) {
            error = "请填写匹配内容"
            return
        }
        val anotherFinal = existing.withIndex().any { (index, rule) ->
            index != editingIndex && rule.enabled && rule.kind == "FINAL" && rule.groupId == null
        }
        if (kind == "FINAL" && anotherFinal) {
            error = "只能有一条启用的最终规则"
            return
        }
        onConfirm(
            RuleEntry(
                kind = kind,
                value = if (kind == "FINAL") "" else value.trim(),
                policy = policy,
                enabled = initial.enabled,
                groupId = groupId,
            ),
        )
    }

    EditorSheet(
        title = if (editingIndex == null) "添加规则" else "编辑规则",
        subtitle = "规则按顺序匹配",
        onDismiss = onCancel,
        footer = {
            if (editingIndex != null) {
                ManisTextAction("删除", tone = colors.statusError, onClick = onDelete)
            }
            Spacer(Modifier.weight(1f))
            ManisButton("取消", onClick = onCancel)
            ManisButton("保存", primary = true, onClick = ::submit)
        },
    ) {
        if (groups.isNotEmpty()) {
            ManisSelect(
                label = "规则组",
                options = groupChoices.map { it.second },
                selected = groupChoices.firstOrNull { it.first == groupId }?.second
                    ?: ManualSectionTitle,
                onSelect = { label ->
                    groupId = groupChoices.firstOrNull { it.second == label }?.first
                    // FINAL is manual-only, so moving such a rule into a group needs a real kind.
                    if (groupId != null && kind == "FINAL") kind = "DOMAIN-SUFFIX"
                },
            )
        }
        ManisSelect(
            label = "类型",
            options = if (groupId == null) RULE_KINDS.toList() else RULE_KINDS - "FINAL",
            selected = kind,
            onSelect = {
                kind = it
                if (it == "FINAL") value = ""
            },
        )
        if (kind != "FINAL") {
            Text("匹配", style = ManisType.label, color = colors.textPrimary)
            ManisTextField(
                value = value,
                onValueChange = { value = it },
                placeholder = kindPlaceholder(kind),
            )
        }
        if (group != null) {
            ManisMeta("由规则组「${group.name}」决定：${policyLabel(group.policy)}")
        } else {
            ManisSelect(
                label = "策略",
                options = policies,
                selected = policy,
                display = ::policyLabel,
                onSelect = { policy = it },
            )
        }
        ManisMeta(kindHelp(kind))
        error?.let { Text(it, style = ManisType.metadata, color = colors.statusError) }
    }
}

@Composable
private fun RuleGroupEditorPane(
    initial: RuleGroupEntry,
    saved: Boolean,
    siblings: List<RuleGroupEntry>,
    ruleCount: Int,
    policies: List<String>,
    onCancel: () -> Unit,
    onDelete: () -> Unit,
    onConfirm: (RuleGroupEntry) -> Unit,
) {
    val colors = LocalManisColors.current
    var name by remember { mutableStateOf(initial.name) }
    var policy by remember { mutableStateOf(initial.policy) }
    var enabled by remember { mutableStateOf(initial.enabled) }
    var error by remember { mutableStateOf<String?>(null) }
    var confirmingDelete by remember { mutableStateOf(false) }

    fun submit() {
        val trimmed = name.trim()
        if (trimmed.isEmpty()) {
            error = "请填写规则组名称"
            return
        }
        val taken = trimmed == ManualSectionTitle ||
            siblings.any { it.id != initial.id && it.name == trimmed }
        if (taken) {
            error = "已有同名规则组"
            return
        }
        onConfirm(initial.copy(name = trimmed, policy = policy, enabled = enabled))
    }

    EditorSheet(
        title = if (saved) "编辑规则组" else "新建规则组",
        subtitle = if (saved) null else "组内规则统一走同一个目标",
        onDismiss = onCancel,
        footer = {
            if (saved && confirmingDelete) {
                ManisButton("取消删除", onClick = { confirmingDelete = false })
                Spacer(Modifier.weight(1f))
                ManisButton("确认删除", primary = true, onClick = onDelete)
            } else {
                if (saved) {
                    ManisTextAction(
                        "删除",
                        tone = colors.statusError,
                        onClick = { confirmingDelete = true },
                    )
                }
                Spacer(Modifier.weight(1f))
                ManisButton("取消", onClick = onCancel)
                ManisButton("保存", primary = true, onClick = ::submit)
            }
        },
    ) {
        if (confirmingDelete) {
            Text(
                "删除规则组「${initial.name}」后，组内 $ruleCount 条规则也会一起删除。",
                style = ManisType.body,
                color = colors.statusError,
            )
        } else {
            Text("名称", style = ManisType.label, color = colors.textPrimary)
            ManisTextField(value = name, onValueChange = { name = it }, placeholder = "例如：工作")
            ManisSelect(
                label = "目标",
                options = policies,
                selected = policy,
                display = ::policyLabel,
                onSelect = { policy = it },
            )
            Row(
                Modifier.fillMaxWidth().height(ManisDimens.minTouch),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
            ) {
                Text(
                    "启用",
                    style = ManisType.label,
                    color = colors.textPrimary,
                    modifier = Modifier.weight(1f),
                )
                ManisToggle(checked = enabled, onCheckedChange = { enabled = it })
            }
            ManisMeta("组内每条规则都走「${policyLabel(policy)}」，规则自己的策略不参与匹配。")
            error?.let { Text(it, style = ManisType.metadata, color = colors.statusError) }
        }
    }
}

internal fun policyOptions(config: MobileConfig): List<String> {
    val options = mutableListOf("DIRECT", "REJECT", "__MANIS_GLOBAL__")
    for (group in config.groups) {
        if (group.name !in options) options += group.name
    }
    return options
}

internal fun policyLabel(policy: String): String = when (policy) {
    "__MANIS_GLOBAL__" -> "全局"
    else -> policy
}

private fun kindPlaceholder(kind: String): String = when (kind) {
    "DOMAIN", "DOMAIN-SUFFIX", "DOMAIN-KEYWORD", "DOMAIN-WILDCARD" -> "example.com"
    "IP-CIDR", "IP6-CIDR" -> "10.0.0.0/8"
    "GEOIP" -> "CN"
    "IP-ASN" -> "4134"
    else -> "匹配内容"
}

private fun kindHelp(kind: String): String = when (kind) {
    "DOMAIN" -> "精确匹配一个域名。"
    "DOMAIN-SUFFIX" -> "匹配域名及其所有子域名。"
    "DOMAIN-KEYWORD" -> "匹配域名中包含该关键词的流量。"
    "DOMAIN-WILDCARD" -> "用 * 和 ? 通配域名。"
    "IP-CIDR", "IP6-CIDR" -> "匹配目标地址所在网段。"
    "GEOIP" -> "按国家/地区代码匹配，例如 CN。"
    "IP-ASN" -> "按自治系统号匹配。"
    "FINAL" -> "兜底规则，所有未命中的流量都走这里的策略。"
    else -> ""
}
