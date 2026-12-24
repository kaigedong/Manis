package dev.manis.app.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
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
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import dev.manis.app.R
import dev.manis.app.core.ControllerApi
import dev.manis.app.core.CoreController
import dev.manis.app.core.ManisServiceClient
import dev.manis.app.core.ServiceManagedPolicy
import dev.manis.app.core.ServiceRedactedSubscription
import dev.manis.app.data.PerAppVpnPrefs
import kotlinx.coroutines.launch

/**
 * Home workspace (`节点`):
 * 1. Compact Hero Connection Cockpit (status, active exit, live sparkline, Per-App chip, routing mode).
 * 2. Policy Groups (`策略组`) — collapsed by default, expanding candidates in-place with group latency test & CRUD.
 * 3. Node Sources (`节点来源`) — all subscriptions (with per-subscription DoH badge, refresh & edit) & single nodes,
 *    collapsed by default, expanding in-place.
 */
@Composable
fun NodesWorkspace(
    connected: Boolean,
    mode: String,
    darkTheme: Boolean,
    onToggleTheme: () -> Unit,
    onToggleConnection: () -> Unit,
    onModeSelect: (String) -> Unit,
    onMessage: (String) -> Unit,
    @Suppress("UNUSED_PARAMETER") onOpenConfiguration: () -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val serviceSnap by ManisServiceClient.snapshot.collectAsState()
    val liveSnap = RuntimeState.snapshot
    val perAppConfig by PerAppVpnPrefs.state.collectAsState()

    var delays by remember { mutableStateOf<Map<String, Int>>(emptyMap()) }
    // Both zones strictly start collapsed by default (matching Linux v3 finalized UX).
    var expandedGroups by remember { mutableStateOf(emptySet<String>()) }
    var expandedSources by remember { mutableStateOf(emptySet<String>()) }
    var groupSearchQueries by remember { mutableStateOf<Map<String, String>>(emptyMap()) }

    var showGroupSheet by remember { mutableStateOf(false) }
    var editingGroup by remember { mutableStateOf<ServiceManagedPolicy?>(null) }
    var showSubSheet by remember { mutableStateOf(false) }
    var editingSub by remember { mutableStateOf<ServiceRedactedSubscription?>(null) }
    var showNodeSheet by remember { mutableStateOf(false) }
    var showPerAppSheet by remember { mutableStateOf(false) }
    var refreshingSubId by remember { mutableStateOf<String?>(null) }

    val managedByName = remember(serviceSnap.managedPolicies) {
        serviceSnap.managedPolicies.associateBy { it.name }
    }
    val subById = remember(serviceSnap.config.subscriptions) {
        serviceSnap.config.subscriptions.associateBy { it.id }
    }
    val dnsBySubId = remember(serviceSnap.subscriptionDns) {
        serviceSnap.subscriptionDns.associateBy { it.id }
    }
    val visiblePolicyGroups = remember(serviceSnap.policyGroups) {
        serviceSnap.policyGroups.filterNot { isInternalProxyGroup(it.name) }
    }
    val managedPolicyOrder = remember(serviceSnap.managedPolicies) {
        serviceSnap.managedPolicies.map { it.id }
    }
    val policyCardSlots = remember { mutableStateMapOf<String, Pair<Float, Int>>() }
    var draggingPolicyId by remember { mutableStateOf<String?>(null) }
    var policyDragOffset by remember { mutableFloatStateOf(0f) }
    var policyDropIndex by remember { mutableStateOf<Int?>(null) }
    var policyDropTargetId by remember { mutableStateOf<String?>(null) }

    fun trackPolicyDrop() {
        val dragged = draggingPolicyId ?: return
        val startBounds = policyCardSlots[dragged] ?: return
        val others = managedPolicyOrder.filterNot { it == dragged }
        val centre = startBounds.first + startBounds.second / 2f + policyDragOffset
        var slot = others.size
        var targetId: String? = others.lastOrNull()
        for ((index, key) in others.withIndex()) {
            val info = policyCardSlots[key] ?: continue
            if (centre < info.first + info.second / 2f) {
                slot = index
                targetId = key
                break
            }
            slot = index + 1
            targetId = key
        }
        policyDropIndex = slot
        policyDropTargetId = targetId
    }

    fun cancelPolicyDrag() {
        draggingPolicyId = null
        policyDragOffset = 0f
        policyDropIndex = null
        policyDropTargetId = null
    }

    fun dropPolicy() {
        val id = draggingPolicyId
        val slot = policyDropIndex
        cancelPolicyDrag()
        if (id == null || slot == null) return
        val next = managedPolicyOrder.toMutableList()
        val from = next.indexOf(id)
        if (from < 0 || from == slot) return
        next.add(slot.coerceIn(0, next.size - 1), next.removeAt(from))
        scope.launch {
            val res = ManisServiceClient.reorderPolicyGroups(next)
            if (!res.ok) {
                onMessage(res.errorMessage ?: tr("策略组排序保存失败", "Failed to save policy order"))
            }
        }
    }

    val activeNode = remember(liveSnap, serviceSnap.globalTarget) {
        liveSnap?.groups?.firstOrNull { it.name == MANIS_GLOBAL_GROUP_NAME }?.now
            ?: serviceSnap.globalTarget
    }
    val exitDelay = activeNode?.let { delays[it] ?: liveSnap?.nodes?.get(it)?.delay }

    fun probeExitIp(manual: Boolean = false) {
        if (!connected || RuntimeState.probingExitIp) return
        RuntimeState.probingExitIp = true
        scope.launch {
            runCatching { ControllerApi.probeExitIp(CoreController.activeMixedPort) }
                .onSuccess { info ->
                    RuntimeState.exitIp = info
                    if (manual) onMessage(tr("出口 IP：${info.label}", "Exit IP: ${info.label}"))
                }
                .onFailure { err ->
                    if (manual) onMessage(tr("出口 IP 探测失败：${err.message}", "Exit IP probe failed: ${err.message}"))
                }
            RuntimeState.probingExitIp = false
        }
    }

    LaunchedEffect(connected, activeNode) {
        if (connected && activeNode != null && RuntimeState.exitIp == null) {
            probeExitIp(manual = false)
        }
    }

    fun selectInGroup(groupName: String, nodeName: String) {
        scope.launch {
            val res = ManisServiceClient.selectPolicy(groupName, nodeName)
            if (connected) {
                runCatching {
                    ControllerApi.configure(CoreController.secret)
                    ControllerApi.select(groupName, nodeName)
                    val global = liveSnap?.groups?.firstOrNull {
                        it.name == MANIS_GLOBAL_GROUP_NAME && nodeName in it.all
                    }
                    if (global != null && global.name != groupName && global.now != nodeName) {
                        runCatching { ControllerApi.select(global.name, nodeName) }
                    }
                    ControllerApi.snapshot()
                }.onSuccess { RuntimeState.snapshot = it }
            }
            if (res.ok) {
                onMessage(tr("已切换到 $nodeName", "Switched to $nodeName"))
            } else {
                onMessage(res.errorMessage ?: tr("切换节点失败", "Failed to switch node"))
            }
        }
    }

    fun selectGlobal(sourceId: String, nodeName: String) {
        scope.launch {
            val res = ManisServiceClient.selectGlobalNode(sourceId, nodeName)
            if (connected) {
                runCatching {
                    ControllerApi.configure(CoreController.secret)
                    ControllerApi.select(MANIS_GLOBAL_GROUP_NAME, nodeName)
                    ControllerApi.snapshot()
                }.onSuccess { RuntimeState.snapshot = it }
            }
            if (res.ok) {
                onMessage(tr("全局出口：$nodeName", "Global exit: $nodeName"))
            } else {
                onMessage(res.errorMessage ?: tr("选择全局出口失败", "Failed to select global exit"))
            }
        }
    }

    fun testNode(node: String) {
        if (!connected) {
            onMessage(tr("请先连接 VPN 后测速", "Connect VPN first to test latency"))
            return
        }
        scope.launch {
            ControllerApi.configure(CoreController.secret)
            runCatching { ControllerApi.testNode(node) }
                .onSuccess { delay ->
                    if (delay != null) delays = delays + (node to delay)
                    onMessage(if (delay == null) "$node 测速失败" else "$node：$delay ms")
                }
                .onFailure { onMessage("测速失败：${it.message ?: "内核没有响应"}") }
        }
    }

    fun testGroup(group: String) {
        if (!connected) {
            onMessage(tr("请先连接 VPN 后测速", "Connect VPN first to test latency"))
            return
        }
        scope.launch {
            ControllerApi.configure(CoreController.secret)
            runCatching { ControllerApi.testGroup(group) }
                .onSuccess {
                    delays = delays + it
                    onMessage(tr("测速完成（${it.size} 节点）", "Tested ${it.size} nodes"))
                }
                .onFailure { onMessage("测速失败：${it.message ?: "内核没有响应"}") }
        }
    }

    fun toggleSet(set: Set<String>, key: String): Set<String> =
        if (key in set) set - key else set + key

    val scroll = rememberScrollState()
    var nodesViewMode by rememberSaveable { mutableIntStateOf(0) } // 0 = List, 1 = Topology
    var heroHeight by remember { mutableStateOf(0) }
    val showMiniBar by remember { derivedStateOf { heroHeight > 0 && scroll.value > heroHeight } }

    Column(Modifier.fillMaxSize()) {
        ManisPageHeader(
            title = "Manis",
            brand = true,
            trailing = { ManisThemeToggle(darkTheme, onToggleTheme) },
        )
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = ManisDimens.spaceLg, vertical = ManisDimens.spaceXs),
        ) {
            ManisSegmented(
                options = listOf(
                    tr("列表", "List"),
                    tr("拓扑", "Topology"),
                ),
                selectedIndex = nodesViewMode,
                onSelect = { nodesViewMode = it },
            )
        }
        if (nodesViewMode == 1) {
            NodesTopologyPane(
                snapshot = serviceSnap,
                delays = delays,
                connected = connected,
                onSelectInGroup = ::selectInGroup,
                onSelectGlobal = ::selectGlobal,
                onTestGroup = ::testGroup,
                onTestNode = ::testNode,
                onAddPolicyGroup = {
                    editingGroup = null
                    showGroupSheet = true
                },
                onMessage = onMessage,
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .padding(horizontal = ManisDimens.spaceLg, vertical = ManisDimens.spaceXs),
            )
        } else {
        Box(Modifier.fillMaxWidth().weight(1f)) {
            Column(
                Modifier
                    .fillMaxSize()
                    .verticalScroll(scroll)
                    .padding(horizontal = ManisDimens.spaceLg)
                    .padding(top = ManisDimens.spaceXs, bottom = ManisDimens.spaceXl),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                HeroCockpit(
                    connected = connected,
                    mode = mode,
                    exit = activeNode,
                    delay = exitDelay,
                    unreachable = RuntimeState.unreachable,
                    perAppSummary = perAppSummaryLabel(perAppConfig.mode, perAppConfig.activeCount),
                    onToggle = onToggleConnection,
                    onModeSelect = onModeSelect,
                    onProbeExitIp = { probeExitIp(manual = true) },
                    onOpenPerApp = { showPerAppSheet = true },
                    modifier = Modifier.onSizeChanged { heroHeight = it.height },
                )

                // Zone 1: Policy Groups (collapsed by default, in-place expansion)
                ManisSectionBar(tr("策略组 (${visiblePolicyGroups.size})", "Policy Groups (${visiblePolicyGroups.size})")) {
                    ManisSectionAction(tr("+ 新建", "+ New")) {
                        editingGroup = null
                        showGroupSheet = true
                    }
                }
                if (visiblePolicyGroups.isEmpty()) {
                    ManisCard {
                        Text(tr("还没有策略组", "No policy groups yet"), style = ManisType.label, color = colors.textPrimary)
                        ManisMeta(tr("可直接展开下方节点来源选择出口，或新建策略组按规则分流。", "Expand a source below to choose an exit, or create policy groups."))
                        ManisButton(tr("新建策略组", "New Policy Group"), primary = true, onClick = {
                            editingGroup = null
                            showGroupSheet = true
                        })
                    }
                } else {
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        for (group in visiblePolicyGroups) {
                            val liveGroup = liveSnap?.groups?.firstOrNull { it.name == group.name }
                            val managed = managedByName[group.name]
                            val currentExit = liveGroup?.now ?: group.current ?: group.savedTarget
                            val candidateNames = if (liveGroup != null && liveGroup.all.isNotEmpty()) {
                                liveGroup.all
                            } else {
                                group.candidates.map { it.name }
                            }
                            val candidateLatencies = remember(group.candidates, delays, liveSnap) {
                                group.candidates.associate { cand ->
                                    val ms = delays[cand.name]
                                        ?: liveSnap?.nodes?.get(cand.name)?.delay
                                        ?: cand.latencyMs?.toInt()
                                    cand.name to ms
                                }
                            }
                            val expanded = group.name in expandedGroups
                            val searchQuery = groupSearchQueries[group.name].orEmpty()
                            val isDragging = managed != null && draggingPolicyId == managed.id
                            val isDropTarget = managed != null && !isDragging && policyDropTargetId == managed.id
                            PolicyGroupInsetCard(
                                title = displayProxyName(group.name) ?: group.name,
                                strategy = group.strategy,
                                current = currentExit,
                                currentDelay = currentExit?.let {
                                    delays[it] ?: liveSnap?.nodes?.get(it)?.delay ?: group.latencyMs?.toInt()
                                },
                                members = candidateNames,
                                latencies = candidateLatencies,
                                expanded = expanded,
                                searchQuery = searchQuery,
                                onSearchChange = { q -> groupSearchQueries = groupSearchQueries + (group.name to q) },
                                canTest = connected && liveGroup != null,
                                isDropTarget = isDropTarget,
                                dragKey = managed?.id,
                                onDragStart = managed?.let { m ->
                                    {
                                        draggingPolicyId = m.id
                                        policyDragOffset = 0f
                                        policyDropIndex = managedPolicyOrder.indexOf(m.id).takeIf { it >= 0 }
                                        policyDropTargetId = null
                                    }
                                },
                                onDrag = { dy ->
                                    policyDragOffset += dy
                                    trackPolicyDrop()
                                },
                                onDragEnd = ::dropPolicy,
                                onDragCancel = ::cancelPolicyDrag,
                                onToggle = { expandedGroups = toggleSet(expandedGroups, group.name) },
                                onTest = { testGroup(group.name) },
                                onSelect = { node -> selectInGroup(group.name, node) },
                                onEdit = managed?.let { m ->
                                    {
                                        editingGroup = m
                                        showGroupSheet = true
                                    }
                                },
                                modifier = Modifier
                                    .zIndex(if (isDragging) 1f else 0f)
                                    .onGloballyPositioned { coords ->
                                        if (managed != null) {
                                            policyCardSlots[managed.id] = coords.positionInParent().y to coords.size.height
                                        }
                                    }
                                    .graphicsLayer {
                                        if (isDragging) {
                                            translationY = policyDragOffset
                                            alpha = 0.90f
                                            shadowElevation = 10f
                                        }
                                    },
                            )
                        }
                    }
                }

                // Zone 2: Node Sources (All Subscriptions & Saved Single Nodes, collapsed by default)
                ManisSectionBar(tr("节点来源", "Node Sources")) {
                    ManisSectionAction(tr("+ 单节点", "+ Node")) { showNodeSheet = true }
                    ManisSectionAction(tr("+ 订阅", "+ Sub")) {
                        editingSub = null
                        showSubSheet = true
                    }
                }
                if (serviceSnap.nodeSources.isEmpty() && serviceSnap.config.subscriptions.isEmpty()) {
                    ManisCard {
                        Text(tr("还没有节点来源", "No subscriptions or nodes yet"), style = ManisType.label, color = colors.textPrimary)
                        ManisMeta(tr("添加订阅链接、VLESS 单节点，或在「设置」中直接导入 Linux 导出的 config.jsonc。", "Add a subscription, VLESS node, or import config.jsonc in Settings."))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            ManisButton(tr("添加订阅", "Add Sub"), primary = true, onClick = {
                                editingSub = null
                                showSubSheet = true
                            })
                            ManisButton(tr("添加单节点", "Add Node"), onClick = { showNodeSheet = true })
                        }
                    }
                } else {
                    for (source in serviceSnap.nodeSources) {
                        val sub = source.subscriptionId?.let { subById[it] }
                        val expanded = source.id in expandedSources
                        val isRefreshing = source.subscriptionId != null && refreshingSubId == source.subscriptionId
                        val dohBadge = when {
                            sub == null -> null
                            sub.customProxyDns -> tr("DoH 自定义", "Custom DoH")
                            sub.proxyDnsCount > 0 -> tr("DoH 订阅 ${sub.proxyDnsCount}", "Sub DoH ${sub.proxyDnsCount}")
                            else -> null
                        }
                        SourceInsetCard(
                            title = source.name,
                            meta = "${source.nodes.size} ${tr("节点", "nodes")} · ${source.vehicle}",
                            dohBadge = dohBadge,
                            expanded = expanded,
                            refreshing = isRefreshing,
                            onToggle = { expandedSources = toggleSet(expandedSources, source.id) },
                            onRefresh = source.subscriptionId?.let { subId ->
                                {
                                    if (!isRefreshing) {
                                        refreshingSubId = subId
                                        scope.launch {
                                            val res = ManisServiceClient.refreshSubscription(subId)
                                            refreshingSubId = null
                                            if (res.ok) {
                                                reloadVpnIfActive(context)
                                                onMessage(tr("已刷新订阅「${source.name}」", "Refreshed ${source.name}"))
                                            } else {
                                                onMessage(res.errorMessage ?: tr("刷新订阅失败", "Refresh failed"))
                                            }
                                        }
                                    }
                                }
                            },
                            onEdit = sub?.let { s ->
                                {
                                    editingSub = s
                                    showSubSheet = true
                                }
                            },
                        ) {
                            if (source.nodes.isEmpty()) {
                                ManisMeta(tr("尚未拉取节点列表，点击右上角「刷新」下载缓存。", "No cached nodes yet; tap Refresh to fetch."))
                            } else {
                                source.nodes.forEachIndexed { idx, node ->
                                    val nodeDelay = delays[node.name]
                                        ?: liveSnap?.nodes?.get(node.name)?.delay
                                        ?: node.latencyMs?.toInt()
                                    NodeRow(
                                        region = node.region.ifBlank { regionCode(node.name) },
                                        name = node.name,
                                        protocol = node.protocol,
                                        delay = nodeDelay,
                                        selected = node.selectedGlobal || activeNode == node.name,
                                        onSelect = { selectGlobal(node.sourceId, node.name) },
                                        onTest = if (connected) {
                                            { testNode(node.name) }
                                        } else {
                                            null
                                        },
                                    )
                                    if (idx != source.nodes.lastIndex) ManisDivider()
                                }
                            }
                        }
                    }
                }

                ManisMeta(
                    when {
                        connected -> tr("展开策略组或来源点选节点；「测速」实时检测组内延迟。", "Expand any group or source to switch exits or run latency tests.")
                        else -> tr("未连接时也可预设出口与策略，连接后自动应用。", "You can pre-select exits offline; they apply automatically on connect.")
                    },
                )
            }
            MiniBarOverlay(
                visible = showMiniBar,
                connected = connected,
                exit = activeNode,
                unreachable = RuntimeState.unreachable,
                onToggle = onToggleConnection,
                modifier = Modifier.align(Alignment.TopCenter),
            )
        }
        }
    }

    if (showGroupSheet) {
        ManagedPolicyGroupSheet(
            snapshot = serviceSnap,
            existing = editingGroup,
            onDismiss = {
                showGroupSheet = false
                editingGroup = null
            },
            onSaved = { msg ->
                showGroupSheet = false
                editingGroup = null
                onMessage(msg)
            },
        )
    }

    if (showSubSheet) {
        val currentSub = editingSub
        SubscriptionEditorSheet(
            existing = currentSub,
            dnsInfo = currentSub?.let { dnsBySubId[it.id] },
            onDismiss = {
                showSubSheet = false
                editingSub = null
            },
            onSaved = { msg ->
                showSubSheet = false
                editingSub = null
                onMessage(msg)
            },
        )
    }

    if (showNodeSheet) {
        SingleNodeEditorSheet(
            existing = null,
            onDismiss = { showNodeSheet = false },
            onSaved = { msg ->
                showNodeSheet = false
                onMessage(msg)
            },
        )
    }

    if (showPerAppSheet) {
        PerAppProxySheet(
            onDismiss = { showPerAppSheet = false },
            onApplied = onMessage,
        )
    }
}

@Composable
private fun HeroCockpit(
    connected: Boolean,
    mode: String,
    exit: String?,
    delay: Int?,
    unreachable: Boolean,
    perAppSummary: String,
    onToggle: () -> Unit,
    onModeSelect: (String) -> Unit,
    onProbeExitIp: () -> Unit,
    onOpenPerApp: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalManisColors.current
    val degraded = connected && unreachable
    val title = when {
        !connected -> tr("未连接", "Disconnected")
        degraded -> tr("已保护 · 节点不可达", "Protected · Unreachable")
        else -> tr("已保护 · ${modeWord(mode)}", "Protected · ${routeModeLabel(mode)}")
    }
    val dot = when {
        !connected -> colors.textTertiary
        degraded -> colors.statusWarning
        else -> colors.statusSuccess
    }
    ManisCard(
        modifier = modifier,
        borderColor = if (connected) colors.statusSuccess.copy(alpha = 0.38f) else null,
    ) {
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
        ) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(7.dp),
                ) {
                    Box(Modifier.size(8.dp).clip(CircleShape).background(dot))
                    Text(
                        title,
                        style = ManisType.sectionTitle,
                        color = if (degraded) colors.statusWarning else colors.textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceXs),
                ) {
                    Text(
                        if (connected) {
                            displayProxyName(exit) ?: tr("未选择出口", "No exit")
                        } else {
                            tr("待命出口：${displayProxyName(exit) ?: "未选择"}", "Standby: ${displayProxyName(exit) ?: "None"}")
                        },
                        modifier = Modifier.weight(1f, fill = false),
                        style = ManisType.body,
                        color = colors.textSecondary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (connected) ManisLatency(delay)
                }
            }
            PowerPill(connected = connected, onToggle = onToggle)
        }
        if (connected) {
            ThroughputSparkline(
                samples = RuntimeState.throughputHistory,
                downloadRateBps = RuntimeState.downloadRateBps,
                uploadRateBps = RuntimeState.uploadRateBps,
            )
            TelemetryStrip(onProbeExitIp = onProbeExitIp)
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(ManisDimens.radiusControl))
                    .background(colors.surfaceLow)
                    .clickable(onClick = onOpenPerApp)
                    .padding(horizontal = 9.dp, vertical = 5.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(
                    painter = painterResource(R.drawable.ic_apps),
                    contentDescription = null,
                    tint = colors.actionPrimary,
                    modifier = Modifier.size(13.dp),
                )
                Text(
                    tr("分应用", "Apps") + " · " + perAppSummary,
                    style = ManisType.metadata.copy(fontWeight = FontWeight.Medium),
                    color = colors.textPrimary,
                )
            }
            Text(
                tr("设置", "Configure"),
                style = ManisType.metadata,
                color = colors.actionPrimary,
                modifier = Modifier.clickable(onClick = onOpenPerApp),
            )
        }
        RouteModeControl(mode = mode, onSelect = onModeSelect)
    }
}

@Composable
private fun ThroughputSparkline(
    samples: List<Pair<Long, Long>>,
    downloadRateBps: Long,
    uploadRateBps: Long,
) {
    val colors = LocalManisColors.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(ManisDimens.radiusControl))
            .background(colors.surfaceLow)
            .padding(horizontal = ManisDimens.spaceMd, vertical = ManisDimens.spaceSm),
        verticalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                tr("实时吞吐", "Live Throughput"),
                style = ManisType.metadata,
                color = colors.textSecondary,
            )
            Text(
                "↓ ${formatTraffic(downloadRateBps)}/s  ↑ ${formatTraffic(uploadRateBps)}/s",
                style = ManisType.data,
                color = colors.textPrimary,
            )
        }
        Canvas(
            modifier = Modifier
                .fillMaxWidth()
                .height(30.dp),
        ) {
            val data = if (samples.size >= 2) samples else listOf(0L to 0L, 0L to 0L)
            val maxVal = data.maxOf { maxOf(it.first, it.second) }.coerceAtLeast(1024L).toFloat()
            val stepX = size.width / (data.size - 1).coerceAtLeast(1)

            val downPath = Path()
            val upPath = Path()
            data.forEachIndexed { idx, (down, up) ->
                val x = idx * stepX
                val yDown = size.height - (down.toFloat() / maxVal) * (size.height - 4f) - 2f
                val yUp = size.height - (up.toFloat() / maxVal) * (size.height - 4f) - 2f
                if (idx == 0) {
                    downPath.moveTo(x, yDown)
                    upPath.moveTo(x, yUp)
                } else {
                    downPath.lineTo(x, yDown)
                    upPath.lineTo(x, yUp)
                }
            }
            drawPath(
                path = downPath,
                color = colors.actionPrimary,
                style = Stroke(width = 2.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round),
            )
            drawPath(
                path = upPath,
                color = colors.statusSuccess.copy(alpha = 0.8f),
                style = Stroke(width = 1.5.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round),
            )
        }
    }
}

@Composable
private fun PowerPill(connected: Boolean, onToggle: () -> Unit, compact: Boolean = false) {
    val colors = LocalManisColors.current
    val container = if (connected) colors.statusSuccessSoft else colors.actionPrimary
    val content = if (connected) colors.statusSuccess else colors.actionOnPrimary
    Box(
        Modifier
            .height(if (compact) 36.dp else 40.dp)
            .clip(RoundedCornerShape(ManisDimens.radiusControl))
            .clickable(onClick = onToggle),
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier
                .height(if (compact) 30.dp else 36.dp)
                .clip(RoundedCornerShape(ManisDimens.radiusControl))
                .background(container)
                .then(
                    if (connected) {
                        Modifier.border(
                            1.dp,
                            colors.statusSuccess.copy(alpha = 0.35f),
                            RoundedCornerShape(ManisDimens.radiusControl),
                        )
                    } else {
                        Modifier
                    },
                )
                .padding(horizontal = if (compact) 10.dp else 14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Icon(
                painter = painterResource(R.drawable.ic_power),
                contentDescription = null,
                modifier = Modifier.size(if (compact) 13.dp else 15.dp),
                tint = content,
            )
            Text(
                if (connected) tr("断开", "Stop") else tr("连接", "Connect"),
                style = ManisType.label.copy(fontSize = if (compact) 12.5.sp else 13.5.sp, fontWeight = FontWeight.SemiBold),
                color = content,
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun TelemetryStrip(onProbeExitIp: () -> Unit) {
    val colors = LocalManisColors.current
    val exitIp = RuntimeState.exitIp
    val probing = RuntimeState.probingExitIp
    Column(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(ManisDimens.radiusControl))
            .background(colors.surfaceLow)
            .padding(horizontal = ManisDimens.spaceMd, vertical = 7.dp),
        verticalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                "↓ ${formatTraffic(RuntimeState.downloadTotal)} · ↑ ${formatTraffic(RuntimeState.uploadTotal)}",
                style = ManisType.data,
                color = colors.textSecondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                tr("${RuntimeState.connectionCount} 活动连接", "${RuntimeState.connectionCount} active"),
                style = ManisType.data,
                color = colors.textSecondary,
                maxLines = 1,
            )
        }
        Row(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(ManisDimens.radiusBadge))
                .clickable(enabled = !probing, onClick = onProbeExitIp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                when {
                    probing -> tr("出口 IP：探测中…", "Exit IP: probing…")
                    exitIp != null -> tr("出口 IP：${exitIp.label}", "Exit IP: ${exitIp.label}")
                    else -> tr("出口 IP：点击探测", "Exit IP: tap to probe")
                },
                style = ManisType.data.copy(fontSize = 11.5.sp),
                color = if (exitIp != null) colors.actionPrimary else colors.textTertiary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                if (probing) "…" else tr("刷新", "Refresh"),
                style = ManisType.metadata,
                color = colors.textTertiary,
            )
        }
    }
}

@Composable
private fun RouteModeControl(mode: String, onSelect: (String) -> Unit) {
    val colors = LocalManisColors.current
    val dark = colors.surfaceBase.luminance() < 0.5f
    Row(
        Modifier
            .fillMaxWidth()
            .height(38.dp)
            .clip(RoundedCornerShape(ManisDimens.radiusControl))
            .background(colors.surfaceLow)
            .border(1.dp, colors.outlineSubtle, RoundedCornerShape(ManisDimens.radiusControl))
            .padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        for (value in routeModes) {
            val selected = mode == value
            Box(
                Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .clip(RoundedCornerShape(6.dp))
                    .background(
                        if (selected) {
                            if (dark) colors.surfaceHigh else colors.surfaceElevated
                        } else {
                            Color.Transparent
                        },
                    )
                    .clickable { onSelect(value) },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    routeModeLabel(value),
                    style = ManisType.label.copy(fontSize = 13.sp),
                    color = if (selected) colors.textPrimary else colors.textSecondary,
                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                    maxLines = 1,
                )
            }
        }
    }
}

@Composable
private fun MiniBarOverlay(
    visible: Boolean,
    connected: Boolean,
    exit: String?,
    unreachable: Boolean,
    onToggle: () -> Unit,
    modifier: Modifier = Modifier,
) {
    AnimatedVisibility(
        visible = visible,
        modifier = modifier,
        enter = fadeIn(tween(200)) + slideInVertically(tween(200)) { -it / 2 },
        exit = fadeOut(tween(140)) + slideOutVertically(tween(140)) { -it / 2 },
    ) {
        val colors = LocalManisColors.current
        val degraded = connected && unreachable
        Column(Modifier.fillMaxWidth().background(colors.surfaceChrome)) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .height(48.dp)
                    .padding(horizontal = ManisDimens.spaceLg),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
            ) {
                Box(
                    Modifier
                        .size(8.dp)
                        .clip(CircleShape)
                        .background(
                            when {
                                !connected -> colors.textTertiary
                                degraded -> colors.statusWarning
                                else -> colors.statusSuccess
                            },
                        ),
                )
                Text(
                    when {
                        !connected -> tr("未连接", "Offline") + " · ${displayProxyName(exit) ?: tr("未选择出口", "No exit")}"
                        degraded -> tr("已保护 · 节点不可达", "Protected · Unreachable")
                        else -> tr("已保护", "Protected") + " · ${displayProxyName(exit) ?: tr("未选择出口", "No exit")}"
                    },
                    modifier = Modifier.weight(1f),
                    style = ManisType.label,
                    color = if (degraded) colors.statusWarning else colors.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                PowerPill(connected = connected, onToggle = onToggle, compact = true)
            }
            ManisDivider()
        }
    }
}

/**
 * Policy group inset card matching Linux v3 finalized design:
 * collapsed by default, clean neutral strategy badge, active exit + latency on right,
 * and in-place candidate expansion with inline search for large groups.
 */
@Composable
private fun PolicyGroupInsetCard(
    title: String,
    strategy: String,
    current: String?,
    currentDelay: Int?,
    members: List<String>,
    latencies: Map<String, Int?>,
    expanded: Boolean,
    searchQuery: String,
    onSearchChange: (String) -> Unit,
    canTest: Boolean,
    isDropTarget: Boolean = false,
    dragKey: String? = null,
    onDragStart: (() -> Unit)? = null,
    onDrag: (Float) -> Unit = {},
    onDragEnd: () -> Unit = {},
    onDragCancel: () -> Unit = {},
    onToggle: () -> Unit,
    onTest: () -> Unit,
    onSelect: (String) -> Unit,
    onEdit: (() -> Unit)?,
    modifier: Modifier = Modifier,
) {
    val colors = LocalManisColors.current
    val filteredMembers = remember(members, searchQuery) {
        val q = searchQuery.trim().lowercase()
        if (q.isEmpty()) members else members.filter { it.lowercase().contains(q) }
    }
    val borderOverride = when {
        isDropTarget -> colors.actionPrimary
        expanded -> colors.actionPrimary.copy(alpha = 0.45f)
        else -> null
    }
    Box(modifier = modifier) {
    ManisCard(borderColor = borderOverride) {
        Column(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(ManisDimens.radiusRow))
                .clickable(onClick = onToggle),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (dragKey != null && onDragStart != null) {
                    val ds by rememberUpdatedState(onDragStart)
                    val dd by rememberUpdatedState(onDrag)
                    val de by rememberUpdatedState(onDragEnd)
                    val dc by rememberUpdatedState(onDragCancel)
                    Box(
                        Modifier
                            .size(28.dp)
                            .clip(RoundedCornerShape(ManisDimens.radiusControl))
                            .pointerInput(dragKey) {
                                detectDragGestures(
                                    onDragStart = { ds() },
                                    onDragEnd = { de() },
                                    onDragCancel = { dc() },
                                    onDrag = { change, amount ->
                                        change.consume()
                                        dd(amount.y)
                                    },
                                )
                            },
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            painter = painterResource(R.drawable.ic_drag_handle),
                            contentDescription = tr("拖动排序", "Drag to reorder"),
                            modifier = Modifier.size(16.dp),
                            tint = colors.textTertiary,
                        )
                    }
                }
                Text(
                    title,
                    modifier = Modifier.weight(1f, fill = false),
                    style = ManisType.label.copy(fontWeight = FontWeight.SemiBold),
                    color = colors.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                ManisPill(strategyLabel(strategy), ManisTone.Neutral)
                Text(
                    "${members.size}",
                    style = ManisType.data.copy(fontSize = 11.sp),
                    color = colors.textTertiary,
                )
                Spacer(Modifier.weight(1f))
                if (canTest) {
                    ManisTextAction(tr("测速", "Ping"), onClick = onTest)
                }
                if (onEdit != null) {
                    ManisTextAction(tr("编辑", "Edit"), onClick = onEdit)
                }
            }
            Row(
                Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(ManisDimens.radiusControl))
                    .background(colors.surfaceLow)
                    .padding(horizontal = 10.dp, vertical = 7.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Box(
                    Modifier
                        .size(6.dp)
                        .clip(CircleShape)
                        .background(if (current == null) colors.textTertiary else colors.statusSuccess),
                )
                Text(
                    displayProxyName(current) ?: tr("未选择", "None"),
                    modifier = Modifier.weight(1f),
                    style = ManisType.body.copy(fontSize = 13.5.sp, fontWeight = FontWeight.Medium),
                    color = colors.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                ManisLatency(currentDelay)
            }
        }
        if (expanded) {
            ManisDivider()
            if (members.size > 10) {
                ManisTextField(
                    value = searchQuery,
                    onValueChange = onSearchChange,
                    placeholder = tr("搜索候选节点…", "Filter candidates…"),
                )
            }
            if (filteredMembers.isEmpty()) {
                ManisMeta(tr("没有匹配的候选节点。", "No matching candidates."))
            } else {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    for (node in filteredMembers) {
                        val selected = node == current
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .heightIn(min = 40.dp)
                                .clip(RoundedCornerShape(ManisDimens.radiusControl))
                                .background(if (selected) colors.actionSoft else colors.surfaceBase)
                                .border(
                                    1.dp,
                                    if (selected) colors.actionPrimary else colors.outlineSubtle,
                                    RoundedCornerShape(ManisDimens.radiusControl),
                                )
                                .clickable { onSelect(node) }
                                .padding(horizontal = 10.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Box(
                                Modifier
                                    .size(6.dp)
                                    .clip(CircleShape)
                                    .background(if (selected) colors.actionPrimary else colors.outlineStrong),
                            )
                            Text(
                                displayProxyName(node) ?: node,
                                modifier = Modifier.weight(1f),
                                style = ManisType.body.copy(
                                    fontSize = 13.5.sp,
                                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                                ),
                                color = if (selected) colors.actionPrimary else colors.textPrimary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            ManisLatency(latencies[node])
                        }
                    }
                }
            }
        }
    }
    }
}

@Composable
private fun NodeRow(
    region: String,
    name: String,
    protocol: String,
    delay: Int?,
    selected: Boolean,
    onSelect: () -> Unit,
    onTest: (() -> Unit)?,
) {
    val colors = LocalManisColors.current
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .clip(RoundedCornerShape(ManisDimens.radiusRow))
            .background(if (selected) colors.actionSoft else Color.Transparent)
            .clickable(onClick = onSelect)
            .padding(horizontal = 8.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        ManisRegionBadge(region)
        Column(Modifier.weight(1f)) {
            Text(
                name,
                style = ManisType.body.copy(fontSize = 13.5.sp),
                color = if (selected) colors.actionPrimary else colors.textPrimary,
                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                protocol.uppercase(),
                style = ManisType.metadata.copy(fontSize = 11.sp),
                color = colors.textTertiary,
                maxLines = 1,
            )
        }
        ManisLatency(delay)
        if (onTest != null) ManisTextAction(tr("测速", "Ping"), onClick = onTest)
    }
}

/** Source card (collapsed by default): shows node count, vehicle, DoH tag, refresh & edit. */
@Composable
private fun SourceInsetCard(
    title: String,
    meta: String,
    dohBadge: String?,
    expanded: Boolean,
    refreshing: Boolean,
    onToggle: () -> Unit,
    onRefresh: (() -> Unit)?,
    onEdit: (() -> Unit)?,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = LocalManisColors.current
    ManisCard(borderColor = if (expanded) colors.actionPrimary.copy(alpha = 0.4f) else null) {
        Row(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(ManisDimens.radiusRow))
                .clickable(onClick = onToggle),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        title,
                        style = ManisType.label.copy(fontWeight = FontWeight.SemiBold),
                        color = colors.textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    if (dohBadge != null) {
                        ManisPill(dohBadge, ManisTone.Neutral)
                    }
                }
                Text(
                    meta,
                    style = ManisType.metadata,
                    color = colors.textTertiary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (onRefresh != null) {
                ManisTextAction(
                    if (refreshing) "…" else tr("刷新", "Sync"),
                    onClick = onRefresh,
                )
            }
            if (onEdit != null) {
                ManisTextAction(tr("编辑", "Edit"), onClick = onEdit)
            }
        }
        if (expanded) {
            ManisDivider()
            content()
        }
    }
}

private val routeModes = listOf("direct", "rule", "global")

private fun modeWord(mode: String): String = when (mode) {
    "direct" -> "直连模式"
    "global" -> "全局模式"
    else -> "规则分流"
}

internal fun regionCode(name: String): String {
    val upper = name.uppercase()
    for ((code, hints) in regionHints) {
        if (hints.any { upper.contains(it) }) return code
    }
    return upper.filter { it in 'A'..'Z' }.take(2).ifEmpty { "--" }
}

private val regionHints = listOf(
    "HK" to listOf("香港", "HK", "HONG KONG", "HONGKONG"),
    "TW" to listOf("台湾", "臺灣", "TW", "TAIWAN"),
    "SG" to listOf("新加坡", "狮城", "SG", "SINGAPORE"),
    "JP" to listOf("日本", "东京", "大阪", "JP", "JAPAN", "TOKYO"),
    "KR" to listOf("韩国", "首尔", "KR", "KOREA", "SEOUL"),
    "US" to listOf("美国", "洛杉矶", "圣何塞", "西雅图", "US", "USA", "UNITED STATES"),
    "CA" to listOf("加拿大", "CA", "CANADA"),
    "GB" to listOf("英国", "伦敦", "GB", "UK", "UNITED KINGDOM", "LONDON"),
    "DE" to listOf("德国", "法兰克福", "DE", "GERMANY", "FRANKFURT"),
    "NL" to listOf("荷兰", "阿姆斯特丹", "NL", "NETHERLANDS"),
    "FR" to listOf("法国", "巴黎", "FR", "FRANCE", "PARIS"),
    "RU" to listOf("俄罗斯", "RU", "RUSSIA"),
    "TR" to listOf("土耳其", "TR", "TURKEY"),
    "IN" to listOf("印度", "IN", "INDIA"),
    "AU" to listOf("澳大利亚", "悉尼", "AU", "AUSTRALIA", "SYDNEY"),
    "BR" to listOf("巴西", "BR", "BRAZIL"),
    "AR" to listOf("阿根廷", "AR", "ARGENTINA"),
    "MY" to listOf("马来西亚", "MY", "MALAYSIA"),
    "TH" to listOf("泰国", "TH", "THAILAND"),
    "VN" to listOf("越南", "VN", "VIETNAM"),
    "PH" to listOf("菲律宾", "PH", "PHILIPPINES"),
    "ID" to listOf("印尼", "印度尼西亚", "ID", "INDONESIA"),
)

private fun strategyLabel(type: String): String = when (type.lowercase()) {
    "select", "selector", "manual" -> tr("手动", "Manual")
    "urltest", "url-test", "latency" -> tr("自动测速", "Auto")
    "fallback" -> tr("故障转移", "Fallback")
    "loadbalance" -> tr("负载均衡", "Balance")
    else -> type
}
