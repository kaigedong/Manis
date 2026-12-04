package dev.manis.app.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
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
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.manis.app.R
import dev.manis.app.core.ControllerApi
import dev.manis.app.data.GroupEntry
import dev.manis.app.data.SubscriptionCache
import dev.manis.app.data.Workspace
import dev.manis.app.i18n.CommonCopy
import dev.manis.app.i18n.NodesCopy
import dev.manis.app.i18n.t
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The home page read top to bottom: the hero connection cockpit, the groups that pick an exit, then
 * the sources that carry the nodes. The state, the exit, the route mode and the one action that
 * starts or ends the session all live in the hero card, so nothing is pinned over the list; once the
 * hero scrolls away a 52dp mini bar keeps the same state and the same button within thumb reach.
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
    onOpenConfiguration: () -> Unit,
) {
    val openSources = {
        Workspace.requestSection("proxy")
        onOpenConfiguration()
    }
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val snapshot = RuntimeState.snapshot
    val config = Workspace.config.value
    var delays by remember { mutableStateOf<Map<String, Int>>(emptyMap()) }
    var addingGroup by remember { mutableStateOf(false) }
    var editingGroup by remember { mutableStateOf<GroupEntry?>(null) }
    var deleting by remember { mutableStateOf<GroupEntry?>(null) }
    // The sources open on arrival, so the page is a node list and not a wall of collapsed rows.
    // Groups stay closed: their rows already name the current pick.
    var expandedSources by remember {
        mutableStateOf(
            buildSet {
                if (config.subscriptions.isNotEmpty()) add("subscription-0")
                if (config.nodes.any { it.enabled }) add("manual")
            },
        )
    }
    var expandedGroups by remember { mutableStateOf(emptySet<String>()) }

    // The core keeps an internal selector for global-mode exits and the exit-IP probe; neither is
    // a user policy group, so the phone never lists them.
    val groups = remember(snapshot) {
        snapshot?.groups
            ?.filter {
                !it.hidden &&
                    it.name != "__MANIS_GLOBAL__" &&
                    it.name != "__MANIS_EXIT_IP_PROBE__" &&
                    it.name != "GLOBAL"
            }
            ?: emptyList()
    }

    val subscriptions = config.subscriptions.filter { it.enabled }
    var cachedNodes by remember { mutableStateOf<Map<String, List<SubscriptionCache.CachedNode>>>(emptyMap()) }
    LaunchedEffect(config.subscriptions) {
        cachedNodes = withContext(Dispatchers.IO) {
            config.subscriptions.associate { it.url to SubscriptionCache.cachedNodes(context, it.url) }
        }
    }
    // The source list marks the one node the all-node selector points at; a url-test group picks
    // its own exit, and showing both read as two active nodes.
    val activeNode = remember(snapshot) {
        snapshot?.groups?.firstOrNull { it.name == "__MANIS_GLOBAL__" }?.now
    }
    // Runtime groups come from the core; saved groups fill in while it is off.
    val groupNames = remember(groups, config.groups) {
        (groups.map { it.name } + config.groups.map { it.name }).distinct()
    }
    val exitDelay = activeNode?.let { delays[it] ?: snapshot?.nodes?.get(it)?.delay }

    fun probeExitIp(manual: Boolean = false) {
        if (!connected || RuntimeState.probingExitIp) return
        RuntimeState.probingExitIp = true
        scope.launch {
            runCatching { ControllerApi.probeExitIp(config.mixedPort) }
                .onSuccess { info ->
                    RuntimeState.exitIp = info
                    if (manual) onMessage(NodesCopy.exitIpValue(info.label))
                }
                .onFailure { err ->
                    if (manual) onMessage(NodesCopy.exitIpProbeFailed(err.message))
                }
            RuntimeState.probingExitIp = false
        }
    }

    LaunchedEffect(connected, activeNode) {
        if (connected && activeNode != null && RuntimeState.exitIp == null) {
            probeExitIp(manual = false)
        }
    }

    fun savedMembers(group: GroupEntry?): List<String> {
        if (group == null) return emptyList()
        val picked = group.selectedNames.toSet()
        val fromSubscriptions = group.subscriptionIndexes.flatMap { index ->
            val subscription = config.subscriptions.getOrNull(index) ?: return@flatMap emptyList()
            cachedNodes[subscription.url].orEmpty().map { it.name }
        }
        val manual = group.nodeIndexes.mapNotNull { config.nodes.getOrNull(it)?.displayName }
        return (fromSubscriptions + manual)
            .filter { picked.isEmpty() || it in picked }
            .distinct()
    }

    fun select(group: String, node: String) {
        scope.launch {
            runCatching {
                ControllerApi.select(group, node)
                // The hidden selector keeps the global-mode exit; mirror the pick so the source
                // list never shows two nodes as active at once.
                val global = snapshot?.groups
                    ?.firstOrNull { it.name == "__MANIS_GLOBAL__" && node in it.all }
                if (global != null && global.name != group && global.now != node) {
                    runCatching { ControllerApi.select(global.name, node) }
                }
            }
                .onSuccess { onMessage(NodesCopy.switchedToNode(node)) }
                .onFailure { onMessage(NodesCopy.switchNodeFailed(it.message)) }
        }
    }

    fun switchTo(name: String) {
        scope.launch {
            // Use the cached snapshot when it has the group; otherwise ask the core once so a
            // slow first snapshot does not push the user into the offline path.
            val snap = snapshot ?: runCatching { ControllerApi.snapshot() }.getOrNull()
            val global = snap?.groups?.firstOrNull {
                it.name == "__MANIS_GLOBAL__" && name in it.all
            }
            val group = snap?.groups
                ?.firstOrNull { name in it.all && it.type.contains("select", ignoreCase = true) }
                ?: global
                ?: snap?.groups?.firstOrNull { name in it.all }
            if (group == null) {
                Workspace.setPendingNode(name)
                onMessage(NodesCopy.selectedPendingNode(name))
                return@launch
            }
            Workspace.setPendingNode(null)
            runCatching {
                ControllerApi.select(group.name, name)
                if (global != null && global.name != group.name && global.now != name) {
                    runCatching { ControllerApi.select(global.name, name) }
                }
            }
                .onSuccess { onMessage(NodesCopy.switchedToNode(name)) }
                .onFailure { onMessage(NodesCopy.switchNodeFailed(it.message)) }
        }
    }

    fun testNode(node: String) {
        scope.launch {
            runCatching { ControllerApi.testNode(node) }
                .onSuccess { delay ->
                    if (delay != null) delays = delays + (node to delay)
                    onMessage(
                        if (delay == null) NodesCopy.nodeTestFailed(node)
                        else NodesCopy.nodeTestResult(node, delay),
                    )
                }
                .onFailure { onMessage(NodesCopy.latencyTestFailed(it.message)) }
        }
    }

    fun testGroup(group: String) {
        scope.launch {
            runCatching { ControllerApi.testGroup(group) }
                .onSuccess {
                    delays = delays + it
                    onMessage(t(NodesCopy.LATENCY_TEST_DONE))
                }
                .onFailure { onMessage(NodesCopy.latencyTestFailed(it.message)) }
        }
    }

    fun toggle(set: Set<String>, key: String): Set<String> =
        if (key in set) set - key else set + key

    val scroll = rememberScrollState()
    var heroHeight by remember { mutableStateOf(0) }
    // The mini bar is the hero's own state and button once the hero has slid under the header, so
    // it appears exactly when the card stops being visible and never twice at the same time.
    val showMiniBar by remember { derivedStateOf { heroHeight > 0 && scroll.value > heroHeight } }

    Column(Modifier.fillMaxSize()) {
        ManisPageHeader(
            title = "Manis",
            brand = true,
            trailing = { ManisThemeToggle(darkTheme, onToggleTheme) },
        )
        Box(Modifier.fillMaxWidth().weight(1f)) {
            Column(
                Modifier
                    .fillMaxSize()
                    .verticalScroll(scroll)
                    .padding(horizontal = ManisDimens.spaceLg)
                    .padding(top = ManisDimens.spaceXs, bottom = ManisDimens.spaceXl),
                verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
            ) {
                HeroCockpit(
                    connected = connected,
                    mode = mode,
                    exit = activeNode,
                    delay = exitDelay,
                    unreachable = RuntimeState.unreachable,
                    onToggle = onToggleConnection,
                    onModeSelect = onModeSelect,
                    onProbeExitIp = { probeExitIp(manual = true) },
                    modifier = Modifier.onSizeChanged { heroHeight = it.height },
                )
                // Groups first: they decide which node carries the traffic, and the sources below
                // are the pool they choose from.
                ManisSectionBar(t(NodesCopy.SECTION_POLICY_GROUPS)) {
                    ManisSectionAction(t(NodesCopy.ACTION_NEW_GROUP)) { addingGroup = true }
                }
                if (groups.isEmpty() && config.groups.isEmpty()) {
                    ManisCard {
                        Text(t(NodesCopy.EMPTY_GROUPS_TITLE), style = ManisType.label, color = colors.textPrimary)
                        ManisMeta(t(NodesCopy.EMPTY_GROUPS_BODY))
                        ManisButton(t(NodesCopy.ACTION_ADD_GROUP), primary = true, onClick = { addingGroup = true })
                    }
                }
                for (name in groupNames) {
                    val runtime = groups.firstOrNull { it.name == name }
                    val saved = config.groups.firstOrNull { it.name == name }
                    val iconBadge = saved?.let { policyIconBadge(it.icon) }.orEmpty()
                    val baseTitle = displayProxyName(name) ?: name
                    PolicyGroupCard(
                        title = if (iconBadge.isNotEmpty()) "$iconBadge $baseTitle" else baseTitle,
                        strategy = runtime?.type ?: saved?.strategy ?: "select",
                        current = runtime?.now,
                        members = runtime?.all ?: savedMembers(saved),
                        delays = delays,
                        expanded = name in expandedGroups,
                        canTest = runtime != null,
                        onToggle = { expandedGroups = toggle(expandedGroups, name) },
                        onTest = { testGroup(name) },
                        onSelect = { node -> select(name, node) },
                        onEdit = saved?.let { entry -> { editingGroup = entry } },
                        onDelete = saved?.let { entry -> { deleting = entry } },
                    )
                }
                ManisSectionBar(t(NodesCopy.SECTION_SUBSCRIPTIONS_AND_NODES)) {}
                if (subscriptions.isEmpty() && config.nodes.isEmpty()) {
                    ManisCard {
                        Text(t(NodesCopy.EMPTY_SOURCES_TITLE), style = ManisType.label, color = colors.textPrimary)
                        ManisMeta(t(NodesCopy.EMPTY_SOURCES_BODY))
                        ManisButton(t(NodesCopy.ACTION_OPEN_SETTINGS), primary = true, onClick = openSources)
                    }
                }
                subscriptions.forEachIndexed { index, subscription ->
                    val key = "subscription-${index}"
                    val nodes = cachedNodes[subscription.url].orEmpty()
                    val expanded = key in expandedSources
                    SourceCard(
                        title = subscription.name.ifBlank { NodesCopy.subscriptionFallbackName(index + 1) },
                        meta = NodesCopy.subscriptionMeta(
                            nodeCount = nodes.size,
                            scheme = if (subscription.url.startsWith("https")) "HTTPS" else "HTTP",
                            host = sourceHost(subscription.url),
                        ),
                        expanded = expanded,
                        onToggle = { expandedSources = toggle(expandedSources, key) },
                    ) {
                        SubscriptionQuotaStrip(entry = subscription)
                        if (nodes.isEmpty()) {
                            ManisMeta(t(NodesCopy.NO_CACHED_NODES))
                        } else {
                            for ((position, node) in nodes.withIndex()) {
                                NodeRow(
                                    name = node.name,
                                    protocol = node.type,
                                    delay = delays[node.name] ?: snapshot?.nodes?.get(node.name)?.delay,
                                    selected = activeNode == node.name ||
                                        config.pendingNode == node.name,
                                    onSelect = { switchTo(node.name) },
                                    onTest = if (snapshot != null) {
                                        { testNode(node.name) }
                                    } else {
                                        null
                                    },
                                )
                                if (position != nodes.lastIndex) ManisDivider()
                            }
                        }
                    }
                }
                if (config.nodes.isNotEmpty()) {
                    val key = "manual"
                    val expanded = key in expandedSources
                    SourceCard(
                        title = t(NodesCopy.MANUAL_NODES_TITLE),
                        meta = NodesCopy.manualNodesEnabledMeta(config.nodes.count { it.enabled }),
                        expanded = expanded,
                        onToggle = { expandedSources = toggle(expandedSources, key) },
                    ) {
                        for ((position, node) in config.nodes.withIndex()) {
                            NodeRow(
                                name = node.displayName,
                                protocol = "VLESS",
                                delay = delays[node.displayName]
                                    ?: snapshot?.nodes?.get(node.displayName)?.delay,
                                selected = activeNode == node.displayName ||
                                    config.pendingNode == node.displayName,
                                onSelect = { switchTo(node.displayName) },
                                onTest = if (snapshot != null) {
                                    { testNode(node.displayName) }
                                } else {
                                    null
                                },
                            )
                            if (position != config.nodes.lastIndex) ManisDivider()
                        }
                    }
                }
                ManisMeta(
                    t(
                        when {
                            snapshot != null -> NodesCopy.FOOTER_CONNECTED_HINT
                            RuntimeState.active -> NodesCopy.FOOTER_LOADING_HINT
                            else -> NodesCopy.FOOTER_DISCONNECTED_HINT
                        },
                    ),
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

    val pendingDelete = deleting
    if (pendingDelete != null) {
        ManisDialog(
            title = t(NodesCopy.DELETE_GROUP_TITLE),
            subtitle = pendingDelete.name,
            onDismiss = { deleting = null },
            actions = {
                Spacer(Modifier.weight(1f))
                ManisButton(t(CommonCopy.CANCEL), onClick = { deleting = null })
                ManisButton(t(CommonCopy.DELETE), primary = true, onClick = {
                    Workspace.update { current ->
                        current.copy(groups = current.groups.filter { it.name != pendingDelete.name })
                    }
                    deleting = null
                    onMessage(t(NodesCopy.GROUP_DELETED_MESSAGE))
                })
            },
        ) {
            ManisMeta(t(NodesCopy.DELETE_GROUP_BODY))
        }
    }

    if (addingGroup || editingGroup != null) {
        val currentEdit = editingGroup
        GroupEditorDialog(
            config = config,
            initial = currentEdit,
            onDismiss = {
                addingGroup = false
                editingGroup = null
            },
            onSave = { group ->
                Workspace.update { current ->
                    val nextGroups = if (currentEdit != null) {
                        current.groups.map { if (it.name == currentEdit.name) group else it }
                    } else {
                        current.groups + group
                    }
                    current.copy(groups = nextGroups)
                }
                addingGroup = false
                editingGroup = null
                onMessage(
                    if (currentEdit != null) NodesCopy.groupUpdated(group.name)
                    else NodesCopy.groupAdded(group.name),
                )
            },
        )
    }
}

/**
 * The hero connection cockpit: the state and its exit on the left, the power pill on the right, the
 * session telemetry under them, and the route mode across the full width of the card.
 */
@Composable
private fun HeroCockpit(
    connected: Boolean,
    mode: String,
    exit: String?,
    delay: Int?,
    unreachable: Boolean,
    onToggle: () -> Unit,
    onModeSelect: (String) -> Unit,
    onProbeExitIp: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalManisColors.current
    val degraded = connected && unreachable
    val title = when {
        !connected -> t(NodesCopy.STATUS_DISCONNECTED)
        degraded -> t(NodesCopy.STATUS_PROTECTED_UNREACHABLE)
        else -> NodesCopy.statusProtectedMode(mode)
    }
    val dot = when {
        !connected -> colors.textTertiary
        degraded -> colors.statusWarning
        else -> colors.statusSuccess
    }
    ManisCard(
        modifier = modifier,
        borderColor = if (connected) colors.statusSuccess.copy(alpha = 0.35f) else null,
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
                            displayProxyName(exit) ?: t(NodesCopy.NO_EXIT_SELECTED)
                        } else {
                            NodesCopy.standbyExit(displayProxyName(exit) ?: t(CommonCopy.NOT_SELECTED))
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
            TelemetryStrip(onProbeExitIp = onProbeExitIp)
        }
        RouteModeControl(mode = mode, onSelect = onModeSelect)
    }
}

/**
 * The page's one action: a cobalt pill while the tunnel is down, a success-soft pill with the power
 * glyph while it is up. The pill is 44dp as drawn; the touch target around it is the 48dp minimum.
 */
@Composable
private fun PowerPill(connected: Boolean, onToggle: () -> Unit, compact: Boolean = false) {
    val colors = LocalManisColors.current
    val container = if (connected) colors.statusSuccessSoft else colors.actionPrimary
    val content = if (connected) colors.statusSuccess else colors.actionOnPrimary
    Box(
        Modifier
            .height(ManisDimens.minTouch)
            .clip(CircleShape)
            .clickable(onClick = onToggle),
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier
                .height(if (compact) 34.dp else 44.dp)
                .clip(CircleShape)
                .background(container)
                .then(
                    if (connected) {
                        Modifier.border(
                            1.dp,
                            colors.statusSuccess.copy(alpha = 0.35f),
                            CircleShape,
                        )
                    } else {
                        Modifier
                    },
                )
                .padding(
                    horizontal = if (compact) ManisDimens.spaceMd else ManisDimens.spaceLg,
                ),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(7.dp),
        ) {
            Icon(
                painter = painterResource(R.drawable.ic_power),
                contentDescription = null,
                modifier = Modifier.size(if (compact) 14.dp else 16.dp),
                tint = content,
            )
            Text(
                t(if (connected) NodesCopy.ACTION_DISCONNECT else NodesCopy.ACTION_CONNECT),
                style = if (compact) {
                    ManisType.metadata.copy(fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                } else {
                    ManisType.label.copy(fontWeight = FontWeight.SemiBold)
                },
                color = content,
                maxLines = 1,
            )
        }
    }
}

/** The session line under the hero's state: traffic, connection count, and tappable Exit IP probe. */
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
            .padding(horizontal = ManisDimens.spaceMd, vertical = ManisDimens.spaceSm),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                "↓ ${formatTraffic(RuntimeState.downloadTotal)} · " +
                    "↑ ${formatTraffic(RuntimeState.uploadTotal)}",
                style = ManisType.data,
                color = colors.textSecondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                NodesCopy.activeConnections(RuntimeState.connectionCount),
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
                    probing -> t(NodesCopy.EXIT_IP_PROBING)
                    exitIp != null -> NodesCopy.exitIpValue(exitIp.label)
                    else -> t(NodesCopy.EXIT_IP_TAP_TO_PROBE)
                },
                style = ManisType.data.copy(fontSize = 11.5.sp),
                color = if (exitIp != null) colors.actionPrimary else colors.textTertiary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                if (probing) "…" else t(CommonCopy.REFRESH),
                style = ManisType.metadata,
                color = colors.textTertiary,
            )
        }
    }
}

/**
 * The route mode as three equal segments across the card, 44dp tall: a recessed track, an elevated
 * thumb on the active segment, and one tap per mode. [ManisSegmented] owns a fixed 40dp height, so
 * the hero carries this 44dp variant instead of squeezing the shared control.
 */
@Composable
private fun RouteModeControl(mode: String, onSelect: (String) -> Unit) {
    val colors = LocalManisColors.current
    val dark = colors.surfaceBase.luminance() < 0.5f
    Row(
        Modifier
            .fillMaxWidth()
            .height(44.dp)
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
                    .clip(RoundedCornerShape(7.dp))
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
                    style = ManisType.label,
                    color = if (selected) colors.textPrimary else colors.textSecondary,
                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                    maxLines = 1,
                )
            }
        }
    }
}

/**
 * The bar that takes over once the hero is out of sight: the same state dot, the same exit and the
 * same button, at 52dp. It sits over the top of the scrolling list, so the bottom bar never moves.
 */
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
        enter = fadeIn(tween(220)) + slideInVertically(tween(220)) { -it / 2 },
        exit = fadeOut(tween(140)) + slideOutVertically(tween(140)) { -it / 2 },
    ) {
        MiniConnectionBar(
            connected = connected,
            exit = exit,
            unreachable = unreachable,
            onToggle = onToggle,
        )
    }
}

@Composable
private fun MiniConnectionBar(
    connected: Boolean,
    exit: String?,
    unreachable: Boolean,
    onToggle: () -> Unit,
) {
    val colors = LocalManisColors.current
    val degraded = connected && unreachable
    Column(Modifier.fillMaxWidth().background(colors.surfaceChrome)) {
        Row(
            Modifier
                .fillMaxWidth()
                .height(52.dp)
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
            val exitLabel = displayProxyName(exit) ?: t(NodesCopy.NO_EXIT_SELECTED)
            Text(
                when {
                    !connected -> NodesCopy.miniBarDisconnected(exitLabel)
                    degraded -> t(NodesCopy.STATUS_PROTECTED_UNREACHABLE)
                    else -> NodesCopy.miniBarProtected(exitLabel)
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

/**
 * One policy group: its name, strategy and current exit, a per-group test, and the members it picks
 * from once expanded. Every member row clears the 48dp touch minimum.
 */
@Composable
private fun PolicyGroupCard(
    title: String,
    strategy: String,
    current: String?,
    members: List<String>,
    delays: Map<String, Int>,
    expanded: Boolean,
    canTest: Boolean,
    onToggle: () -> Unit,
    onTest: () -> Unit,
    onSelect: (String) -> Unit,
    onEdit: (() -> Unit)?,
    onDelete: (() -> Unit)?,
) {
    val colors = LocalManisColors.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val currentDelay = current?.let { delays[it] ?: RuntimeState.snapshot?.nodes?.get(it)?.delay }
    ManisCard {
        Column(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(ManisDimens.radiusRow))
                .background(if (pressed) colors.surfaceLow else Color.Transparent)
                .clickable(
                    interactionSource = interaction,
                    indication = null,
                    onClick = onToggle,
                ),
            verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
        ) {
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
            ) {
                Row(
                    Modifier.weight(1f),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                ) {
                    Text(
                        title,
                        modifier = Modifier.weight(1f, fill = false),
                        style = ManisType.label.copy(fontWeight = FontWeight.SemiBold),
                        color = colors.textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    ManisPill(strategyLabel(strategy), ManisTone.Neutral)
                }
                Icon(
                    imageVector = Icons.Filled.KeyboardArrowDown,
                    contentDescription = t(if (expanded) CommonCopy.COLLAPSE else CommonCopy.EXPAND),
                    modifier = Modifier.size(22.dp).rotate(if (expanded) 180f else 0f),
                    tint = colors.textSecondary,
                )
            }
            // The current exit sits on its own recessed strip, the way the prototype separates a
            // group's choice from its name.
            Row(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = ManisDimens.minTouch)
                    .clip(RoundedCornerShape(ManisDimens.radiusControl))
                    .background(colors.surfaceLow)
                    .padding(start = ManisDimens.spaceMd, end = ManisDimens.spaceXs),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Box(
                    Modifier
                        .size(6.dp)
                        .clip(CircleShape)
                        .background(
                            if (current == null) colors.textTertiary else colors.statusSuccess,
                        ),
                )
                Text(
                    displayProxyName(current) ?: t(CommonCopy.NOT_SELECTED),
                    modifier = Modifier.weight(1f, fill = false),
                    style = ManisType.body,
                    color = colors.textPrimary,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                ManisLatency(currentDelay)
                Spacer(Modifier.weight(1f))
                if (canTest) ManisTextAction(t(NodesCopy.ACTION_TEST), onClick = onTest)
            }
        }
        if (expanded) {
            ManisDivider()
            if (members.isEmpty()) {
                ManisMeta(t(NodesCopy.EMPTY_GROUP_MEMBERS))
            }
            for (node in members) {
                MemberRow(
                    name = displayProxyName(node) ?: node,
                    delay = delays[node] ?: RuntimeState.snapshot?.nodes?.get(node)?.delay,
                    selected = node == current,
                    onSelect = { onSelect(node) },
                )
            }
            if (onEdit != null || onDelete != null) {
                ManisDivider()
                Row(
                    Modifier.fillMaxWidth().padding(vertical = ManisDimens.spaceXs),
                    horizontalArrangement = Arrangement.End,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (onEdit != null) {
                        ManisTextAction(t(NodesCopy.ACTION_EDIT_GROUP), onClick = onEdit)
                    }
                    if (onDelete != null) {
                        ManisTextAction(t(NodesCopy.ACTION_DELETE_GROUP), tone = colors.statusError, onClick = onDelete)
                    }
                }
            }
        }
    }
}

/** One member of a policy group: a 48dp chip with the node's name and its measured latency. */
@Composable
private fun MemberRow(name: String, delay: Int?, selected: Boolean, onSelect: () -> Unit) {
    val colors = LocalManisColors.current
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = ManisDimens.minTouch)
            .clip(RoundedCornerShape(ManisDimens.radiusControl))
            .background(if (selected) colors.actionSoft else colors.surfaceBase)
            .border(
                1.dp,
                if (selected) colors.actionPrimary else colors.outlineSubtle,
                RoundedCornerShape(ManisDimens.radiusControl),
            )
            .clickable(onClick = onSelect)
            .padding(horizontal = ManisDimens.spaceMd),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
    ) {
        Text(
            name,
            modifier = Modifier.weight(1f),
            style = ManisType.body,
            color = if (selected) colors.actionPrimary else colors.textPrimary,
            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        ManisLatency(delay)
    }
}

/** One node inside a source: region code, name, protocol, latency and its own test. */
@Composable
private fun NodeRow(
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
            .heightIn(min = ManisDimens.rowHeight)
            .clip(RoundedCornerShape(ManisDimens.radiusRow))
            .background(if (selected) colors.actionSoft else Color.Transparent)
            .clickable(onClick = onSelect)
            .padding(horizontal = ManisDimens.spaceSm, vertical = ManisDimens.spaceXs),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
    ) {
        ManisRegionBadge(regionCode(name))
        Column(Modifier.weight(1f)) {
            Text(
                name,
                style = ManisType.body,
                color = if (selected) colors.actionPrimary else colors.textPrimary,
                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                protocol.uppercase(),
                style = ManisType.metadata,
                color = colors.textTertiary,
                maxLines = 1,
            )
        }
        ManisLatency(delay)
        if (onTest != null) ManisTextAction(t(NodesCopy.ACTION_TEST), onClick = onTest)
    }
}

/** A source card: its node count, its vehicle and the nodes it carries. */
@Composable
private fun SourceCard(
    title: String,
    meta: String,
    expanded: Boolean,
    onToggle: () -> Unit,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = LocalManisColors.current
    // No usage meter here: the Android subscription model carries no quota or traffic allowance, and
    // a bar drawn from a number the app does not have would be a guess.
    ManisCard {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = ManisDimens.minTouch)
                .clip(RoundedCornerShape(ManisDimens.radiusRow))
                .clickable(onClick = onToggle),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
        ) {
            Column(Modifier.weight(1f)) {
                Text(
                    title,
                    style = ManisType.label.copy(fontWeight = FontWeight.SemiBold),
                    color = colors.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    meta,
                    style = ManisType.metadata,
                    color = colors.textTertiary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Icon(
                imageVector = Icons.Filled.KeyboardArrowDown,
                contentDescription = t(if (expanded) CommonCopy.COLLAPSE else CommonCopy.EXPAND),
                modifier = Modifier.size(22.dp).rotate(if (expanded) 180f else 0f),
                tint = colors.textSecondary,
            )
        }
        if (expanded) {
            ManisDivider()
            content()
        }
    }
}

/** The routing modes in the order the segments read them: cut out, filter, send everything. */
private val routeModes = listOf("direct", "rule", "global")

/**
 * The 2-letter region code the design uses in place of flag emoji: the first hint a node name
 * carries, otherwise its first two ASCII letters.
 */
internal fun regionCode(name: String): String = NodesCopy.regionCode(name)

/** The host of a subscription URL, as the desktop shows the transport target. */
private fun sourceHost(url: String): String {
    val rest = url.substringAfter("://", url)
    return rest.substringBefore('/').substringBefore('?').ifBlank { url }
}

/** The strategy labels for the controller's group types. */
private fun strategyLabel(type: String): String = NodesCopy.strategyLabel(type)
