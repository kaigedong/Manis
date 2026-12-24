package dev.manis.app.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.manis.app.core.ManisServiceClient
import dev.manis.app.core.ServiceSnapshotModel
import dev.manis.app.core.ServiceSourceNode
import kotlinx.coroutines.launch

// ============================================================================
// Shared Compose Cubic Bézier Overlay & Port Coordinate Tracker
// ============================================================================

private data class ComposeTopoWire(
    val fromKey: String,
    val toKey: String,
    val fromCol: String,
    val toCol: String,
    val color: Color,
    val alpha: Float,
    val widthPx: Float,
    val dashed: Boolean,
    val layer: Int,
)

private data class ComposeTopoDot(
    val key: String,
    val col: String,
    val isLeft: Boolean,
    val color: Color,
    val filled: Boolean,
    val emphasized: Boolean,
    val dimmed: Boolean,
)

@Composable
private fun TopoBezierCanvas(
    rects: Map<String, Rect>,
    wires: List<ComposeTopoWire>,
    dots: List<ComposeTopoDot>,
    cardBg: Color,
    modifier: Modifier = Modifier,
) {
    Canvas(modifier = modifier) {
        fun visibility(y: Float, vp: Rect?): Float {
            if (vp == null) return 1f
            if (y <= vp.top || y >= vp.bottom) return 0f
            val dist = minOf(y - vp.top, vp.bottom - y)
            return (dist / 24f).coerceIn(0f, 1f)
        }

        val dash = PathEffect.dashPathEffect(floatArrayOf(12f, 9f), 0f)
        for (wire in wires.sortedBy { it.layer }) {
            val from = rects[wire.fromKey] ?: continue
            val to = rects[wire.toKey] ?: continue
            val x1 = from.right
            val y1 = (from.top + from.bottom) * 0.5f
            val x2 = to.left
            val y2 = (to.top + to.bottom) * 0.5f
            val vis = minOf(visibility(y1, rects[wire.fromCol]), visibility(y2, rects[wire.toCol]))
            if (vis <= 0.01f) continue

            val dx = ((x2 - x1) * 0.48f).coerceAtLeast(36f)
            val path = Path().apply {
                moveTo(x1, y1)
                cubicTo(x1 + dx, y1, x2 - dx, y2, x2, y2)
            }
            drawPath(
                path = path,
                color = wire.color.copy(alpha = (wire.alpha * vis).coerceIn(0f, 1f)),
                style = Stroke(
                    width = wire.widthPx,
                    cap = StrokeCap.Round,
                    pathEffect = if (wire.dashed) dash else null,
                ),
            )
        }

        for (dot in dots) {
            val rect = rects[dot.key] ?: continue
            val cx = if (dot.isLeft) rect.left else rect.right
            val cy = (rect.top + rect.bottom) * 0.5f
            val vis = visibility(cy, rects[dot.col])
            if (vis <= 0.05f) continue
            val radius = if (dot.emphasized) 9.5f else 7.5f
            val alpha = (if (dot.dimmed) 0.28f else 1f) * vis
            drawCircle(
                color = (if (dot.filled) dot.color else cardBg).copy(alpha = alpha),
                radius = radius,
                center = Offset(cx, cy),
            )
            drawCircle(
                color = dot.color.copy(alpha = alpha),
                radius = radius,
                center = Offset(cx, cy),
                style = Stroke(width = 3.2f),
            )
        }
    }
}

private fun Modifier.trackTopoBounds(
    key: String,
    rootProvider: () -> LayoutCoordinates?,
    rects: MutableMap<String, Rect>,
): Modifier = this.onGloballyPositioned { coords ->
    val root = rootProvider()
    if (root != null && root.isAttached && coords.isAttached) {
        rects[key] = root.localBoundingBoxOf(coords, clipBounds = false)
    }
}

// ============================================================================
// Nodes DAG Topology (`策略组 DAG -> 全部节点`)
// ============================================================================

private sealed interface AndroidNodesFocus {
    data class Policy(val id: String) : AndroidNodesFocus
    data class Node(val name: String) : AndroidNodesFocus
}

private data class AndroidMemberEdit(
    val parentPolicyId: String,
    val parentPolicyName: String,
    val targetKey: String,
    val targetLabel: String,
    val sourceId: String,
    val nodeName: String,
    val isAdd: Boolean,
)

private data class AndroidTopoPolicy(
    val id: String,
    val managedId: String?,
    val name: String,
    val strategy: String,
    val allowsManual: Boolean,
    val currentExit: String?,
    val latencyMs: Int?,
    val members: List<String>,
)

private data class AndroidTopoNode(
    val name: String,
    val region: String,
    val protocol: String,
    val latencyMs: Int?,
    val exitIp: String?,
    val sourceId: String,
    val memberSourceId: String?,
    val activeAnywhere: Boolean,
)

@Composable
internal fun NodesTopologyPane(
    snapshot: ServiceSnapshotModel,
    delays: Map<String, Int>,
    connected: Boolean,
    onSelectInGroup: (String, String) -> Unit,
    onSelectGlobal: (String, String) -> Unit,
    onTestGroup: (String) -> Unit,
    onTestNode: (String) -> Unit,
    onAddPolicyGroup: () -> Unit,
    onMessage: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val liveSnap = RuntimeState.snapshot

    var sourceFilter by remember { mutableStateOf<String?>(null) }
    var pinned by remember { mutableStateOf<AndroidNodesFocus?>(null) }
    var pendingEdit by remember { mutableStateOf<AndroidMemberEdit?>(null) }
    var canvasCoords by remember { mutableStateOf<LayoutCoordinates?>(null) }
    val rects = remember { mutableStateMapOf<String, Rect>() }

    val managedByName = remember(snapshot.managedPolicies) {
        snapshot.managedPolicies.associateBy { it.name }
    }
    val liveGroupsByName = remember(liveSnap) {
        liveSnap?.groups.orEmpty().associateBy { it.name }
    }

    // Build policies & DAG layering
    val policies = remember(snapshot.policyGroups, managedByName, liveGroupsByName, delays) {
        snapshot.policyGroups
            .filterNot { isInternalProxyGroup(it.name) }
            .map { g ->
                val live = liveGroupsByName[g.name]
                val curExit = live?.now ?: g.current ?: g.savedTarget
                val members = if (live != null && live.all.isNotEmpty()) live.all else g.candidates.map { it.name }
                val lat = curExit?.let { delays[it] ?: liveSnap?.nodes?.get(it)?.delay } ?: g.latencyMs?.toInt()
                val mid = managedByName[g.name]?.id
                AndroidTopoPolicy(
                    id = mid ?: g.name,
                    managedId = mid,
                    name = g.name,
                    strategy = g.strategy,
                    allowsManual = g.allowsManualSelection,
                    currentExit = curExit,
                    latencyMs = lat,
                    members = members,
                )
            }
    }

    val nameToIdx = remember(policies) { policies.mapIndexed { i, p -> p.name to i }.toMap() }
    val dag = remember(policies, nameToIdx) { buildPolicyDag(policies, nameToIdx) }

    val activeExits = remember(policies) { policies.mapNotNull { it.currentExit }.toSet() }
    val (allNodes, sourceChips) = remember(snapshot.nodeSources, policies, activeExits, delays, liveSnap) {
        val nodes = mutableListOf<AndroidTopoNode>()
        val seen = HashSet<String>()
        val chips = mutableListOf<Triple<String, String, Int>>()
        for (src in snapshot.nodeSources) {
            var count = 0
            for (n in src.nodes) {
                if (!seen.add(n.name)) continue
                count++
                val ms = delays[n.name] ?: liveSnap?.nodes?.get(n.name)?.delay ?: n.latencyMs?.toInt()
                nodes += AndroidTopoNode(
                    name = n.name,
                    region = n.region,
                    protocol = n.protocol,
                    latencyMs = ms,
                    exitIp = n.exitIp,
                    sourceId = src.id,
                    memberSourceId = n.sourceId.ifBlank { null },
                    activeAnywhere = n.name in activeExits,
                )
            }
            if (count > 0) {
                val label = if (src.id == "saved") tr("单节点", "Saved") else src.name
                chips += Triple(src.id, label, count)
            }
        }
        for (p in policies) {
            for (m in p.members) {
                if (m in nameToIdx || !seen.add(m)) continue
                val isBuiltin = m == "DIRECT" || m == "REJECT"
                nodes += AndroidTopoNode(
                    name = m,
                    region = when (m) {
                        "DIRECT" -> "CN"
                        "REJECT" -> "NO"
                        else -> "--"
                    },
                    protocol = if (isBuiltin) m else "Proxy",
                    latencyMs = null,
                    exitIp = null,
                    sourceId = "runtime",
                    memberSourceId = if (isBuiltin) "builtin" else null,
                    activeAnywhere = m in activeExits,
                )
            }
        }
        nodes to chips
    }

    val visibleNodes = remember(allNodes, sourceFilter) {
        if (sourceFilter == null) allNodes else allNodes.filter { it.sourceId == sourceFilter }
    }

    val pinnedPolicyId = (pinned as? AndroidNodesFocus.Policy)?.id

    // Compute highlights, switches, +/- member edits, wires, dots
    val highlightedPolicies = remember(pinned, policies, dag) {
        val out = HashSet<String>()
        when (val f = pinned) {
            null -> {}
            is AndroidNodesFocus.Policy -> {
                val fIdx = policies.indexOfFirst { it.id == f.id }
                if (fIdx >= 0) {
                    val focused = policies[fIdx]
                    out += focused.id
                    for ((from, to) in dag.edges) {
                        if (from == fIdx) out += policies[to].id
                        if (to == fIdx) out += policies[from].id
                    }
                    var curr = fIdx
                    val seen = hashSetOf(fIdx)
                    while (true) {
                        val exit = policies[curr].currentExit ?: break
                        val next = nameToIdx[exit] ?: break
                        if (!seen.add(next)) break
                        out += policies[next].id
                        curr = next
                    }
                }
            }
            is AndroidNodesFocus.Node -> {
                val queue = ArrayDeque<Int>()
                val visited = HashSet<Int>()
                policies.forEachIndexed { idx, p ->
                    if (f.name in p.members) {
                        out += p.id
                        if (visited.add(idx)) queue.add(idx)
                    }
                }
                while (queue.isNotEmpty()) {
                    val cIdx = queue.removeFirst()
                    for ((pIdx, tIdx) in dag.edges) {
                        if (tIdx == cIdx) {
                            out += policies[pIdx].id
                            if (visited.add(pIdx)) queue.add(pIdx)
                        }
                    }
                }
            }
        }
        out
    }

    val activeChainNodes = remember(pinned, policies, nameToIdx) {
        val out = HashSet<String>()
        val f = pinned as? AndroidNodesFocus.Policy ?: return@remember out
        var curr = policies.indexOfFirst { it.id == f.id }
        if (curr < 0) return@remember out
        val seen = hashSetOf(curr)
        while (true) {
            val exit = policies[curr].currentExit ?: break
            val next = nameToIdx[exit]
            if (next != null) {
                if (!seen.add(next)) break
                curr = next
            } else {
                out += exit
                break
            }
        }
        out
    }

    val memberNodes = remember(pinned, policies) {
        val f = pinned as? AndroidNodesFocus.Policy ?: return@remember emptySet<String>()
        policies.firstOrNull { it.id == f.id }?.members?.filterNot { it in nameToIdx }?.toSet().orEmpty()
    }

    val pinnedSwitches = remember(pinnedPolicyId, policies, visibleNodes) {
        val map = HashMap<String, Pair<String, String>>()
        val pid = pinnedPolicyId ?: return@remember map
        val parent = policies.firstOrNull { it.id == pid } ?: return@remember map
        if (!parent.allowsManual) return@remember map
        for (p in policies) {
            if (p.id != parent.id && p.name in parent.members) map["p:${p.id}"] = parent.name to p.name
        }
        for (n in visibleNodes) {
            if (n.name in parent.members) map["n:${n.name}"] = parent.name to n.name
        }
        map
    }

    val memberEdits = remember(pinnedPolicyId, policies, dag, visibleNodes) {
        val map = HashMap<String, AndroidMemberEdit>()
        val pid = pinnedPolicyId ?: return@remember map
        val parentIdx = policies.indexOfFirst { it.id == pid }
        if (parentIdx < 0) return@remember map
        val parent = policies[parentIdx]
        val parentManagedId = parent.managedId ?: return@remember map
        val parentLayer = dag.layerOf[parentIdx]

        policies.forEachIndexed { idx, target ->
            val targetManagedId = target.managedId ?: return@forEachIndexed
            if (dag.layerOf[idx] <= parentLayer) return@forEachIndexed
            if (idx in dag.ancestorsOf[parentIdx]) return@forEachIndexed
            val isDirect = target.name in parent.members
            if (isDirect && parent.members.size <= 1) return@forEachIndexed
            val key = "p:${target.id}"
            map[key] = AndroidMemberEdit(
                parentPolicyId = parentManagedId,
                parentPolicyName = parent.name,
                targetKey = key,
                targetLabel = target.name,
                sourceId = "policy:$targetManagedId",
                nodeName = target.name,
                isAdd = !isDirect,
            )
        }
        for (node in visibleNodes) {
            val msid = node.memberSourceId ?: continue
            val isDirect = node.name in parent.members
            if (isDirect && parent.members.size <= 1) continue
            val key = "n:${node.name}"
            map[key] = AndroidMemberEdit(
                parentPolicyId = parentManagedId,
                parentPolicyName = parent.name,
                targetKey = key,
                targetLabel = node.name,
                sourceId = msid,
                nodeName = node.name,
                isAdd = !isDirect,
            )
        }
        map
    }

    val (wires, dots) = remember(
        policies, dag, visibleNodes, pinned, pendingEdit, highlightedPolicies, activeChainNodes, memberNodes, colors,
    ) {
        val w = mutableListOf<ComposeTopoWire>()
        val d = mutableListOf<ComposeTopoDot>()
        val hasFocus = pinned != null
        val visibleSet = visibleNodes.map { it.name }.toSet()
        val dense = visibleNodes.size > 10

        for ((fromIdx, toIdx) in dag.edges) {
            val fromP = policies[fromIdx]
            val toP = policies[toIdx]
            val isActive = fromP.currentExit == toP.name
            val hl = fromP.id in highlightedPolicies && toP.id in highlightedPolicies
            val (col, alpha, width, layer) = when {
                hl && isActive -> Quad(colors.statusSuccess, 1f, 5.5f, 3)
                hl -> Quad(colors.actionPrimary, 0.90f, 4.0f, 2)
                hasFocus -> Quad(colors.outlineStrong, 0.08f, 2.0f, 0)
                isActive -> Quad(colors.statusSuccess, 0.62f, 3.6f, 2)
                else -> Quad(colors.actionPrimary, 0.24f, 2.5f, 1)
            }
            w += ComposeTopoWire(
                fromKey = "p:${fromP.id}",
                toKey = "p:${toP.id}",
                fromCol = "vp:p:${dag.layerOf[fromIdx]}",
                toCol = "vp:p:${dag.layerOf[toIdx]}",
                color = col,
                alpha = alpha,
                widthPx = width,
                dashed = false,
                layer = layer,
            )
        }

        policies.forEachIndexed { pIdx, p ->
            val visCount = p.members.count { it !in nameToIdx && it in visibleSet }
            for (m in p.members) {
                if (m in nameToIdx || m !in visibleSet) continue
                val isActive = p.currentExit == m
                val hl = (pinned is AndroidNodesFocus.Policy && (pinned as AndroidNodesFocus.Policy).id == p.id) ||
                    (pinned is AndroidNodesFocus.Node && (pinned as AndroidNodesFocus.Node).name == m)
                val onChain = m in activeChainNodes && p.id in highlightedPolicies
                if (hl || onChain) {
                    val (col, alpha, width, layer) = when {
                        isActive || onChain -> Quad(colors.statusSuccess, 1f, 5.5f, 3)
                        visCount > 16 -> Quad(colors.actionPrimary, 0.42f, 2.8f, 1)
                        visCount > 8 -> Quad(colors.actionPrimary, 0.68f, 3.4f, 1)
                        else -> Quad(colors.actionPrimary, 0.92f, 4.0f, 1)
                    }
                    w += ComposeTopoWire(
                        fromKey = "p:${p.id}",
                        toKey = "n:$m",
                        fromCol = "vp:p:${dag.layerOf[pIdx]}",
                        toCol = "vp:nodes",
                        color = col,
                        alpha = alpha,
                        widthPx = width,
                        dashed = !hl,
                        layer = layer,
                    )
                } else if (hasFocus) {
                    if (!dense || isActive) {
                        w += ComposeTopoWire("p:${p.id}", "n:$m", "vp:p:${dag.layerOf[pIdx]}", "vp:nodes", colors.outlineStrong, 0.06f, 2.0f, false, 0)
                    }
                } else if (isActive) {
                    w += ComposeTopoWire("p:${p.id}", "n:$m", "vp:p:${dag.layerOf[pIdx]}", "vp:nodes", colors.statusSuccess, if (dense) 0.44f else 0.36f, 3.2f, false, 1)
                } else if (!dense) {
                    w += ComposeTopoWire("p:${p.id}", "n:$m", "vp:p:${dag.layerOf[pIdx]}", "vp:nodes", colors.outlineStrong, 0.14f, 2.0f, false, 0)
                }
            }
        }

        pendingEdit?.let { arm ->
            val pIdx = policies.indexOfFirst { it.id == arm.parentPolicyId }
            if (pIdx >= 0) {
                val toCol = if (arm.targetKey.startsWith("n:")) {
                    "vp:nodes"
                } else {
                    val tid = arm.targetKey.removePrefix("p:")
                    val tIdx = policies.indexOfFirst { it.id == tid }
                    if (tIdx >= 0) "vp:p:${dag.layerOf[tIdx]}" else "vp:nodes"
                }
                w += ComposeTopoWire(
                    fromKey = "p:${arm.parentPolicyId}",
                    toKey = arm.targetKey,
                    fromCol = "vp:p:${dag.layerOf[pIdx]}",
                    toCol = toCol,
                    color = if (arm.isAdd) colors.statusSuccess else colors.statusError,
                    alpha = 0.96f,
                    widthPx = 5.0f,
                    dashed = true,
                    layer = 4,
                )
            }
        }

        policies.forEachIndexed { idx, p ->
            val col = "vp:p:${dag.layerOf[idx]}"
            val hl = p.id in highlightedPolicies
            val dotCol = if (hl) colors.actionPrimary else colors.outlineStrong
            if (dag.hasIncoming[idx]) d += ComposeTopoDot("p:${p.id}", col, true, dotCol, hl, hl, hasFocus && !hl)
            if (p.members.isNotEmpty()) d += ComposeTopoDot("p:${p.id}", col, false, dotCol, hl, hl, hasFocus && !hl)
        }
        for (n in visibleNodes) {
            val hl = n.name in activeChainNodes || n.name in memberNodes || (pinned as? AndroidNodesFocus.Node)?.name == n.name
            val dotCol = if (n.name in activeChainNodes) colors.statusSuccess else if (hl) colors.actionPrimary else colors.outlineStrong
            d += ComposeTopoDot("n:${n.name}", "vp:nodes", true, dotCol, hl, hl, hasFocus && !hl)
        }
        w to d
    }

    Column(
        modifier = modifier.fillMaxSize(),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        // Top Inspector Card
        ManisCard(borderColor = if (pinned != null) colors.actionPrimary.copy(alpha = 0.45f) else colors.outlineSubtle) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                val summaryText = when (val f = pinned) {
                    null -> tr("点击策略组锁定并切换出口或 +/− 调整成员；左右滑动查看各列", "Tap policy to pin, switch exit or +/− edit; pan horizontally")
                    is AndroidNodesFocus.Policy -> {
                        val p = policies.firstOrNull { it.id == f.id }
                        if (p != null) "${p.name} → ${p.currentExit ?: "—"} (${p.members.size})" else f.id
                    }
                    is AndroidNodesFocus.Node -> {
                        val cnt = policies.count { f.name in it.members }
                        tr("${f.name} · 属于 $cnt 个策略组", "${f.name} · in $cnt groups")
                    }
                }
                Text(
                    summaryText,
                    style = ManisType.metadata.copy(fontWeight = if (pinned != null) FontWeight.SemiBold else FontWeight.Normal),
                    color = if (pinned != null) colors.textPrimary else colors.textSecondary,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                if (pinned != null) {
                    SmallChipAction(tr("解锁", "Unpin")) {
                        pinned = null
                        pendingEdit = null
                    }
                }
                SmallChipAction(tr("+ 策略组", "+ Group"), onClick = onAddPolicyGroup)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                TopoLegendSwatch(colors.statusSuccess, tr("当前激活出口", "Active exit"))
                TopoLegendSwatch(colors.actionPrimary, tr("策略组成员", "Member"))
            }
        }

        // Interactive Cubic Bézier Canvas Container (bounded viewport height, never inside outer verticalScroll)
        val hScroll = rememberScrollState()
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f)
                .clip(RoundedCornerShape(ManisDimens.radiusCard))
                .background(colors.surfaceElevated)
                .border(1.dp, colors.outlineSubtle, RoundedCornerShape(ManisDimens.radiusCard))
                .onGloballyPositioned { canvasCoords = it }
                .padding(10.dp),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxSize()
                    .horizontalScroll(hScroll),
                verticalAlignment = Alignment.Top,
            ) {
                val layers = dag.layers.ifEmpty { listOf(emptyList()) }
                layers.forEachIndexed { layerIdx, indices ->
                    if (layerIdx > 0) Spacer(Modifier.width(36.dp))
                    val vpKey = "vp:p:$layerIdx"
                    val colNum = layerIdx + 1
                    val isComposite = layers.size > 1 && layerIdx + 1 < layers.size
                    val colTitle = if (isComposite) {
                        tr("%02d · 复合策略组 (%d)".format(colNum, indices.size), "%02d · COMPOSITE (%d)".format(colNum, indices.size))
                    } else {
                        tr("%02d · 策略组 (%d)".format(colNum, indices.size), "%02d · POLICIES (%d)".format(colNum, indices.size))
                    }
                    val colScroll = rememberScrollState()
                    Column(
                        modifier = Modifier
                            .width(228.dp)
                            .fillMaxHeight(),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        TopoColumnBadge(
                            text = colTitle,
                            fg = if (isComposite) colors.routeTrace else colors.actionPrimary,
                            bg = if (isComposite) colors.routeSoft else colors.actionSoft,
                        )
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .weight(1f)
                                .trackTopoBounds(vpKey, { canvasCoords }, rects)
                                .verticalScroll(colScroll)
                                .padding(horizontal = 4.dp, vertical = 4.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            for (pIdx in indices) {
                                val policy = policies[pIdx]
                                val cardKey = "p:${policy.id}"
                                val isPinned = pinnedPolicyId == policy.id
                                val isHl = policy.id in highlightedPolicies
                                val isArmed = pendingEdit?.targetKey == cardKey
                                val dimmed = pinned != null && !isHl && !isArmed
                                val edit = memberEdits[cardKey]
                                val borderColor = when {
                                    isArmed && pendingEdit?.isAdd == true -> colors.statusSuccess
                                    isArmed -> colors.statusError
                                    isHl -> colors.actionPrimary
                                    else -> colors.outlineSubtle
                                }
                                val bgColor = when {
                                    isArmed && pendingEdit?.isAdd == true -> colors.statusSuccessSoft
                                    isArmed -> colors.statusErrorSoft
                                    isHl -> colors.actionSoft
                                    else -> colors.surfaceLow
                                }
                                Column(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .alpha(if (dimmed) 0.28f else 1f)
                                        .trackTopoBounds(cardKey, { canvasCoords }, rects)
                                        .clip(RoundedCornerShape(8.dp))
                                        .background(bgColor)
                                        .border(1.dp, borderColor, RoundedCornerShape(8.dp))
                                        .clickable {
                                            if (pendingEdit != null) {
                                                pendingEdit = null
                                                return@clickable
                                            }
                                            val sw = pinnedSwitches[cardKey]
                                            if (sw != null) {
                                                onSelectInGroup(sw.first, sw.second)
                                            } else {
                                                pinned = if (isPinned) null else AndroidNodesFocus.Policy(policy.id)
                                            }
                                        }
                                        .padding(horizontal = 9.dp, vertical = 7.dp),
                                    verticalArrangement = Arrangement.spacedBy(4.dp),
                                ) {
                                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                        Text(
                                            displayProxyName(policy.name) ?: policy.name,
                                            style = ManisType.label.copy(fontWeight = FontWeight.SemiBold),
                                            color = colors.textPrimary,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                            modifier = Modifier.weight(1f),
                                        )
                                        if (isPinned) {
                                            TopoMiniTag(tr("锁定", "Pin"), Color.White, colors.actionPrimary)
                                            if (connected) {
                                                TopoMiniTag(tr("测速", "Test"), colors.actionPrimary, colors.surfaceElevated) {
                                                    onTestGroup(policy.name)
                                                }
                                            }
                                        } else if (cardKey in pinnedSwitches) {
                                            TopoMiniTag(tr("切换", "Switch"), colors.actionPrimary, colors.surfaceElevated)
                                        }
                                        if (edit != null) {
                                            MemberEditMicroControl(
                                                edit = edit,
                                                armed = pendingEdit == edit,
                                                onArm = { pendingEdit = edit },
                                                onCancel = { pendingEdit = null },
                                                onConfirm = {
                                                    pendingEdit = null
                                                    scope.launch {
                                                        val res = ManisServiceClient.editPolicyGroupMember(
                                                            policyId = edit.parentPolicyId,
                                                            action = if (edit.isAdd) "add" else "remove",
                                                            sourceId = edit.sourceId,
                                                            nodeName = edit.nodeName,
                                                        )
                                                        if (res.ok) {
                                                            reloadVpnIfActive(context)
                                                            onMessage(if (edit.isAdd) tr("已添加 ${edit.targetLabel}", "Added ${edit.targetLabel}") else tr("已移除 ${edit.targetLabel}", "Removed ${edit.targetLabel}"))
                                                        } else {
                                                            onMessage(res.errorMessage ?: tr("编辑成员失败", "Failed to edit member"))
                                                        }
                                                    }
                                                },
                                            )
                                        }
                                    }
                                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                                        Box(Modifier.size(6.dp).clip(CircleShape).background(if (policy.currentExit != null) colors.statusSuccess else colors.textTertiary))
                                        Text(
                                            policy.currentExit?.let { displayProxyName(it) ?: it } ?: "—",
                                            style = ManisType.metadata,
                                            color = colors.textSecondary,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                            modifier = Modifier.weight(1f),
                                        )
                                        policy.latencyMs?.let { ms ->
                                            Text("${ms}ms", style = ManisType.data.copy(fontSize = 10.sp), color = topoLatencyColor(ms, colors))
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                Spacer(Modifier.width(36.dp))

                // Rightmost column: All Physical Nodes + Source Filter Chips
                val nodesScroll = rememberScrollState()
                Column(
                    modifier = Modifier
                        .width(240.dp)
                        .fillMaxHeight(),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    val colNum = layers.size + 1
                    TopoColumnBadge(
                        text = tr("%02d · 全部节点 (%d)".format(colNum, visibleNodes.size), "%02d · ALL NODES (%d)".format(colNum, visibleNodes.size)),
                        fg = colors.statusSuccess,
                        bg = colors.statusSuccessSoft,
                    )
                    if (sourceChips.size > 1) {
                        Row(
                            modifier = Modifier.horizontalScroll(rememberScrollState()),
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            TopoFilterChip(tr("全部 (${allNodes.size})", "All (${allNodes.size})"), sourceFilter == null) {
                                sourceFilter = null
                            }
                            for ((sid, sname, cnt) in sourceChips) {
                                TopoFilterChip("$sname ($cnt)", sourceFilter == sid) {
                                    sourceFilter = sid
                                }
                            }
                        }
                    }
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f)
                            .trackTopoBounds("vp:nodes", { canvasCoords }, rects)
                            .verticalScroll(nodesScroll)
                            .padding(horizontal = 4.dp, vertical = 4.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        for (node in visibleNodes) {
                            val cardKey = "n:${node.name}"
                            val isActive = node.name in activeChainNodes
                            val isMember = node.name in memberNodes
                            val isFocused = (pinned as? AndroidNodesFocus.Node)?.name == node.name
                            val isArmed = pendingEdit?.targetKey == cardKey
                            val hl = isActive || isMember || isFocused || isArmed
                            val dimmed = pinned != null && !hl
                            val edit = memberEdits[cardKey]
                            val borderColor = when {
                                isArmed && pendingEdit?.isAdd == true -> colors.statusSuccess
                                isArmed -> colors.statusError
                                isActive -> colors.statusSuccess
                                isMember || isFocused -> colors.actionPrimary
                                else -> colors.outlineSubtle
                            }
                            val bgColor = when {
                                isArmed && pendingEdit?.isAdd == true -> colors.statusSuccessSoft
                                isArmed -> colors.statusErrorSoft
                                isActive -> colors.statusSuccessSoft
                                isMember || isFocused -> colors.actionSoft
                                else -> colors.surfaceLow
                            }
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .alpha(if (dimmed) 0.28f else 1f)
                                    .trackTopoBounds(cardKey, { canvasCoords }, rects)
                                    .clip(RoundedCornerShape(8.dp))
                                    .background(bgColor)
                                    .border(1.dp, borderColor, RoundedCornerShape(8.dp))
                                    .clickable {
                                        if (pendingEdit != null) {
                                            pendingEdit = null
                                            return@clickable
                                        }
                                        val sw = pinnedSwitches[cardKey]
                                        if (sw != null) {
                                            onSelectInGroup(sw.first, sw.second)
                                        } else if (node.memberSourceId != null && node.memberSourceId != "builtin") {
                                            onSelectGlobal(node.memberSourceId, node.name)
                                        } else {
                                            pinned = if (isFocused) null else AndroidNodesFocus.Node(node.name)
                                        }
                                    }
                                    .padding(horizontal = 9.dp, vertical = 6.dp),
                                verticalArrangement = Arrangement.spacedBy(3.dp),
                            ) {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                                    TopoMiniTag(node.region, colors.textSecondary, colors.surfaceElevated)
                                    Text(
                                        displayProxyName(node.name) ?: node.name,
                                        style = ManisType.label.copy(fontSize = 12.sp, fontWeight = FontWeight.SemiBold),
                                        color = colors.textPrimary,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                        modifier = Modifier.weight(1f),
                                    )
                                    if (isActive) {
                                        TopoMiniTag(tr("出口", "Exit"), colors.statusSuccess, colors.surfaceElevated)
                                    } else if (cardKey in pinnedSwitches) {
                                        TopoMiniTag(tr("切换", "Switch"), colors.actionPrimary, colors.surfaceElevated)
                                    }
                                    if (edit != null) {
                                        MemberEditMicroControl(
                                            edit = edit,
                                            armed = pendingEdit == edit,
                                            onArm = { pendingEdit = edit },
                                            onCancel = { pendingEdit = null },
                                            onConfirm = {
                                                pendingEdit = null
                                                scope.launch {
                                                    val res = ManisServiceClient.editPolicyGroupMember(
                                                        policyId = edit.parentPolicyId,
                                                        action = if (edit.isAdd) "add" else "remove",
                                                        sourceId = edit.sourceId,
                                                        nodeName = edit.nodeName,
                                                    )
                                                    if (res.ok) {
                                                        reloadVpnIfActive(context)
                                                        onMessage(if (edit.isAdd) tr("已添加 ${edit.targetLabel}", "Added ${edit.targetLabel}") else tr("已移除 ${edit.targetLabel}", "Removed ${edit.targetLabel}"))
                                                    } else {
                                                        onMessage(res.errorMessage ?: tr("编辑成员失败", "Failed to edit member"))
                                                    }
                                                }
                                            },
                                        )
                                    }
                                }
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                    Text(node.protocol, style = ManisType.data.copy(fontSize = 10.sp), color = colors.textTertiary)
                                    Text(
                                        node.exitIp?.let { "IP $it" } ?: if (node.name == "DIRECT") tr("本地直连", "Direct") else if (node.name == "REJECT") tr("拒绝", "Reject") else "IP —",
                                        style = ManisType.data.copy(fontSize = 10.sp),
                                        color = colors.textSecondary,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                        modifier = Modifier.weight(1f),
                                    )
                                    if (connected && node.name != "DIRECT" && node.name != "REJECT" && isFocused) {
                                        TopoMiniTag(tr("测速", "Test"), colors.actionPrimary, colors.surfaceElevated) {
                                            onTestNode(node.name)
                                        }
                                    }
                                    node.latencyMs?.let { ms ->
                                        Text("${ms}ms", style = ManisType.data.copy(fontSize = 10.sp), color = topoLatencyColor(ms, colors))
                                    }
                                }
                            }
                        }
                    }
                }
            }

            TopoBezierCanvas(
                rects = rects,
                wires = wires,
                dots = dots,
                cardBg = colors.surfaceElevated,
                modifier = Modifier.matchParentSize(),
            )
        }
    }
}

// ============================================================================
// Rules 3-Column Flow Topology (`01 分流规则 -> 02 策略组 -> 03 当前激活出口`)
// ============================================================================

private sealed interface AndroidRulesFocus {
    data class Rule(val id: String) : AndroidRulesFocus
    data class Policy(val name: String) : AndroidRulesFocus
    data class Exit(val name: String) : AndroidRulesFocus
}

private sealed interface AndroidRuleRetarget {
    data class Manual(val index: Int) : AndroidRuleRetarget
    data class Block(val blockId: String) : AndroidRuleRetarget
    data object Final : AndroidRuleRetarget
}

private data class AndroidTopoRuleItem(
    val id: String,
    val order: String,
    val title: String,
    val subtitle: String,
    val samples: List<String>,
    val targetPolicy: String,
    val enabled: Boolean,
    val manualIndex: Int?,
    val blockId: String?,
    val retarget: AndroidRuleRetarget,
)

private data class AndroidTopoPolicySlot(
    val name: String,
    val strategy: String,
    val exitName: String,
    val latencyMs: Int?,
    val isDirect: Boolean,
    val isReject: Boolean,
)

private data class AndroidTopoExitSlot(
    val name: String,
    val region: String,
    val protocol: String,
    val latencyMs: Int?,
    val exitIp: String?,
    val servingCount: Int,
    val isDirect: Boolean,
    val isReject: Boolean,
)

@Composable
internal fun RulesTopologyPane(
    snapshot: ServiceSnapshotModel,
    blockOrder: List<String>,
    onMessage: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val liveSnap = RuntimeState.snapshot

    var manualExpanded by remember { mutableStateOf(false) }
    var pinned by remember { mutableStateOf<AndroidRulesFocus?>(null) }
    var canvasCoords by remember { mutableStateOf<LayoutCoordinates?>(null) }
    val rects = remember { mutableStateMapOf<String, Rect>() }

    val localById = remember(snapshot.rules.localGroups) { snapshot.rules.localGroups.associateBy { it.id } }
    val remoteById = remember(snapshot.rules.remoteSources) { snapshot.rules.remoteSources.associateBy { it.id } }

    val manualChildren = remember(snapshot.rules.manualRules) {
        snapshot.rules.manualRules.filterNot { it.isFinal }.mapIndexed { idx, r ->
            AndroidTopoRuleItem(
                id = "manual:${r.index}",
                order = "#${idx + 1}",
                title = r.expression,
                subtitle = "→ ${r.target}",
                samples = emptyList(),
                targetPolicy = r.target,
                enabled = r.enabled,
                manualIndex = r.index,
                blockId = null,
                retarget = AndroidRuleRetarget.Manual(r.index),
            )
        }
    }

    val topSingles = remember(blockOrder, localById, remoteById, snapshot.rules.fallbackTarget) {
        val list = mutableListOf<AndroidTopoRuleItem>()
        blockOrder.forEachIndexed { idx, key ->
            val step = "%02d".format(idx + 1)
            localById[key]?.let { grp ->
                list += AndroidTopoRuleItem(
                    id = "local:${grp.id}",
                    order = step,
                    title = grp.name,
                    subtitle = tr("本地规则组 · ${grp.ruleCount} 条", "Local · ${grp.ruleCount} rules"),
                    samples = grp.rules.take(2).map { it.expression },
                    targetPolicy = grp.targetPolicy,
                    enabled = grp.enabled,
                    manualIndex = null,
                    blockId = grp.id,
                    retarget = AndroidRuleRetarget.Block(grp.id),
                )
            }
            remoteById[key]?.let { src ->
                list += AndroidTopoRuleItem(
                    id = "remote:${src.id}",
                    order = step,
                    title = src.name,
                    subtitle = tr("远程规则源 · ${src.ruleCount} 条", "Remote · ${src.ruleCount} rules"),
                    samples = src.previewRules.take(2),
                    targetPolicy = src.targetPolicy,
                    enabled = src.enabled,
                    manualIndex = null,
                    blockId = src.id,
                    retarget = AndroidRuleRetarget.Block(src.id),
                )
            }
        }
        val fb = snapshot.rules.fallbackTarget ?: "DIRECT"
        list += AndroidTopoRuleItem(
            id = "final",
            order = "END",
            title = tr("FINAL · 默认兜底", "FINAL · Default fallback"),
            subtitle = tr("未命中以上规则的其余流量", "Traffic matching no rule above"),
            samples = listOf("MATCH"),
            targetPolicy = fb,
            enabled = true,
            manualIndex = null,
            blockId = null,
            retarget = AndroidRuleRetarget.Final,
        )
        list
    }

    val activeRules = if (manualExpanded && manualChildren.isNotEmpty()) manualChildren else topSingles
    val pinnedRuleId = (pinned as? AndroidRulesFocus.Rule)?.id

    val (policySlots, exitSlots, policyNames) = remember(snapshot, activeRules, pinnedRuleId, liveSnap) {
        val liveGroups = liveSnap?.groups.orEmpty().associateBy { it.name }
        val rawExits = snapshot.policyGroups.associate { g ->
            val exit = liveGroups[g.name]?.now ?: g.current ?: g.savedTarget ?: "DIRECT"
            val lat = liveSnap?.nodes?.get(exit)?.delay ?: g.latencyMs?.toInt()
            g.name to (exit to lat)
        }
        fun resolveFinal(start: String): Pair<String, Int?> {
            var cur = start
            val seen = hashSetOf(start)
            var lat: Int? = null
            while (true) {
                val entry = rawExits[cur] ?: return ("DIRECT" to lat)
                lat = entry.second ?: lat
                if (entry.first in rawExits && seen.add(entry.first)) cur = entry.first else return (entry.first to lat)
            }
        }

        val slots = mutableListOf<AndroidTopoPolicySlot>()
        val seen = HashSet<String>()
        val pNames = HashSet<String>()
        for (g in snapshot.policyGroups) {
            if (isInternalProxyGroup(g.name)) continue
            pNames += g.name
            seen += g.name
            val (ex, lat) = resolveFinal(g.name)
            slots += AndroidTopoPolicySlot(g.name, g.strategy, ex, lat, false, false)
        }
        val extras = activeRules.map { it.targetPolicy }.toMutableList()
        if (pinnedRuleId != null) {
            extras += "DIRECT"
            extras += "REJECT"
        }
        for (t in extras) {
            if (t.isBlank() || !seen.add(t)) continue
            val isD = t == "DIRECT"
            val isR = t == "REJECT"
            slots += AndroidTopoPolicySlot(
                name = t,
                strategy = if (isD || isR) "builtin" else "global",
                exitName = if (isD) "DIRECT" else if (isR) "REJECT" else (snapshot.globalTarget ?: "DIRECT"),
                latencyMs = null,
                isDirect = isD,
                isReject = isR,
            )
        }

        val nodeMeta = HashMap<String, ServiceSourceNode>()
        for (n in snapshot.nodeSources.flatMap { it.nodes }) {
            nodeMeta.putIfAbsent(n.name, n)
        }
        val counts = LinkedHashMap<String, Int>()
        for (s in slots) counts[s.exitName] = (counts[s.exitName] ?: 0) + 1
        val exits = counts.map { (ename, cnt) ->
            val isD = ename == "DIRECT"
            val isR = ename == "REJECT"
            val meta = nodeMeta[ename]
            AndroidTopoExitSlot(
                name = ename,
                region = if (isD) "CN" else if (isR) "NO" else (meta?.region ?: "--"),
                protocol = if (isD) "DIRECT" else if (isR) "REJECT" else (meta?.protocol ?: "Proxy"),
                latencyMs = if (isD || isR) null else (liveSnap?.nodes?.get(ename)?.delay ?: meta?.latencyMs?.toInt()),
                exitIp = if (isD || isR) null else meta?.exitIp,
                servingCount = cnt,
                isDirect = isD,
                isReject = isR,
            )
        }
        Triple(slots, exits, pNames)
    }

    val (hlRules, hlPolicies, hlExits) = remember(pinned, activeRules, policySlots) {
        val rSet = HashSet<String>()
        val pSet = HashSet<String>()
        val eSet = HashSet<String>()
        when (val f = pinned) {
            null -> {}
            is AndroidRulesFocus.Rule -> {
                val item = activeRules.firstOrNull { it.id == f.id }
                if (item != null) {
                    rSet += item.id
                    policySlots.firstOrNull { it.name == item.targetPolicy }?.let { slot ->
                        pSet += slot.name
                        eSet += slot.exitName
                    }
                }
            }
            is AndroidRulesFocus.Policy -> {
                policySlots.firstOrNull { it.name == f.name }?.let { slot ->
                    pSet += slot.name
                    eSet += slot.exitName
                    activeRules.filter { it.enabled && it.targetPolicy == slot.name }.forEach { rSet += it.id }
                }
            }
            is AndroidRulesFocus.Exit -> {
                policySlots.filter { it.exitName == f.name }.forEach { slot ->
                    eSet += slot.exitName
                    pSet += slot.name
                }
                activeRules.filter { it.enabled && it.targetPolicy in pSet }.forEach { rSet += it.id }
            }
        }
        Triple(rSet, pSet, eSet)
    }

    val pinnedRule = remember(pinnedRuleId, activeRules) {
        pinnedRuleId?.let { id -> activeRules.firstOrNull { it.id == id } }
    }

    val (wires, dots) = remember(activeRules, policySlots, exitSlots, pinned, manualExpanded, hlRules, hlPolicies, hlExits, colors) {
        val w = mutableListOf<ComposeTopoWire>()
        val d = mutableListOf<ComposeTopoDot>()
        val hasFocus = pinned != null
        val referenced = activeRules.map { it.targetPolicy }.toSet()

        for (item in activeRules) {
            val hl = item.id in hlRules && item.targetPolicy in hlPolicies
            val (col, alpha, width, dashed, layer) = when {
                hl -> Quint(colors.routeTrace, 1f, 5.2f, !item.enabled, 2)
                !item.enabled -> Quint(colors.outlineStrong, 0.16f, 2.2f, true, 0)
                hasFocus -> Quint(colors.outlineStrong, 0.06f, 2.0f, false, 0)
                else -> Quint(colors.routeTrace, 0.34f, 3.0f, false, 1)
            }
            w += ComposeTopoWire("r:${item.id}", "rp:${item.targetPolicy}", "vp:rules", "vp:policies", col, alpha, width, dashed, layer)
            d += ComposeTopoDot("r:${item.id}", "vp:rules", false, if (hl) colors.routeTrace else colors.outlineStrong, hl, hl, hasFocus && !hl)
        }

        for (slot in policySlots) {
            if (manualExpanded && slot.name !in referenced && slot.name !in hlPolicies) continue
            val hl = slot.name in hlPolicies && slot.exitName in hlExits
            val isBuiltin = slot.isDirect || slot.isReject
            val (col, alpha, width, layer) = when {
                hl -> Quad(if (isBuiltin) colors.textPrimary else colors.statusSuccess, 1f, 5.2f, 2)
                hasFocus -> Quad(colors.outlineStrong, 0.06f, 2.0f, 0)
                else -> Quad(colors.statusSuccess, 0.34f, 3.0f, 1)
            }
            w += ComposeTopoWire("rp:${slot.name}", "re:${slot.exitName}", "vp:policies", "vp:exits", col, alpha, width, false, layer)
            val pHl = slot.name in hlPolicies
            d += ComposeTopoDot("rp:${slot.name}", "vp:policies", true, if (pHl) colors.routeTrace else colors.outlineStrong, pHl, pHl, hasFocus && !pHl)
            d += ComposeTopoDot("rp:${slot.name}", "vp:policies", false, if (pHl) (if (isBuiltin) colors.textPrimary else colors.statusSuccess) else colors.outlineStrong, pHl, pHl, hasFocus && !pHl)
        }
        for (ex in exitSlots) {
            val hl = ex.name in hlExits
            val isBuiltin = ex.isDirect || ex.isReject
            d += ComposeTopoDot("re:${ex.name}", "vp:exits", true, if (hl) (if (isBuiltin) colors.textPrimary else colors.statusSuccess) else colors.outlineStrong, hl, hl, hasFocus && !hl)
        }
        w to d
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .padding(horizontal = ManisDimens.spaceLg, vertical = ManisDimens.spaceXs),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        // Inspector Card
        ManisCard(borderColor = if (pinned != null) colors.routeTrace.copy(alpha = 0.45f) else colors.outlineSubtle) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                val summaryText = when (val f = pinned) {
                    null -> tr("点击规则锁定后点中列策略组可直接切换目标；左右滑动查看三列连线", "Tap rule to pin & retarget via Column 2; pan horizontally")
                    is AndroidRulesFocus.Rule -> {
                        val r = activeRules.firstOrNull { it.id == f.id }
                        val exit = r?.let { policySlots.firstOrNull { s -> s.name == it.targetPolicy }?.exitName }
                        if (r != null) "${r.title} → ${r.targetPolicy} → ${exit ?: "DIRECT"}" else f.id
                    }
                    is AndroidRulesFocus.Policy -> {
                        val up = activeRules.count { it.enabled && it.targetPolicy == f.name }
                        val exit = policySlots.firstOrNull { it.name == f.name }?.exitName ?: "DIRECT"
                        tr("$up 条规则 → ${f.name} → $exit", "$up rules → ${f.name} → $exit")
                    }
                    is AndroidRulesFocus.Exit -> {
                        val groups = policySlots.count { it.exitName == f.name }
                        tr("${f.name} · 承接 $groups 个策略组", "${f.name} · serves $groups groups")
                    }
                }
                Text(
                    summaryText,
                    style = ManisType.metadata.copy(fontWeight = if (pinned != null) FontWeight.SemiBold else FontWeight.Normal),
                    color = if (pinned != null) colors.textPrimary else colors.textSecondary,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                if (pinned != null) {
                    SmallChipAction(tr("解锁", "Unpin")) { pinned = null }
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                TopoLegendSwatch(colors.routeTrace, tr("规则命中", "Rule match"))
                TopoLegendSwatch(colors.statusSuccess, tr("激活出口", "Active exit"))
            }
        }

        // 3-Column Cubic Bézier Canvas
        val hScroll = rememberScrollState()
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f)
                .clip(RoundedCornerShape(ManisDimens.radiusCard))
                .background(colors.surfaceElevated)
                .border(1.dp, colors.outlineSubtle, RoundedCornerShape(ManisDimens.radiusCard))
                .onGloballyPositioned { canvasCoords = it }
                .padding(10.dp),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxSize()
                    .horizontalScroll(hScroll),
                verticalAlignment = Alignment.Top,
            ) {
                // Column 1: Rules
                val col1Scroll = rememberScrollState()
                Column(Modifier.width(236.dp).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    TopoColumnBadge(tr("01 · 分流规则 (${topSingles.size + if (manualChildren.isNotEmpty()) 1 else 0})", "01 · RULES"), colors.routeTrace, colors.routeSoft)
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f)
                            .trackTopoBounds("vp:rules", { canvasCoords }, rects)
                            .verticalScroll(col1Scroll)
                            .padding(horizontal = 4.dp, vertical = 4.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        if (manualChildren.isNotEmpty()) {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .alpha(if (!manualExpanded && pinned != null) 0.35f else 1f)
                                    .clip(RoundedCornerShape(8.dp))
                                    .background(colors.surfaceLow)
                                    .border(1.dp, if (manualExpanded) colors.actionPrimary else colors.outlineStrong, RoundedCornerShape(8.dp))
                                    .padding(8.dp),
                                verticalArrangement = Arrangement.spacedBy(5.dp),
                            ) {
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clickable {
                                            manualExpanded = !manualExpanded
                                            if (pinned is AndroidRulesFocus.Rule) pinned = null
                                        },
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    TopoMiniTag(tr("手动", "Manual"), colors.actionPrimary, colors.actionSoft)
                                    Text(tr("手动规则 (${manualChildren.size})", "Manual (${manualChildren.size})"), style = ManisType.label.copy(fontWeight = FontWeight.SemiBold), color = colors.textPrimary, modifier = Modifier.weight(1f))
                                    TopoMiniTag(if (manualExpanded) tr("收起 ▾", "Hide ▾") else tr("展开 ▸", "Show ▸"), if (manualExpanded) Color.White else colors.textSecondary, if (manualExpanded) colors.actionPrimary else colors.surfaceElevated)
                                }
                                if (manualExpanded) {
                                    for (child in manualChildren) {
                                        val hl = child.id in hlRules
                                        val dimmed = pinned != null && !hl
                                        Column(
                                            modifier = Modifier
                                                .fillMaxWidth()
                                                .alpha(if (dimmed) 0.28f else if (child.enabled) 1f else 0.55f)
                                                .trackTopoBounds("r:${child.id}", { canvasCoords }, rects)
                                                .clip(RoundedCornerShape(7.dp))
                                                .background(if (hl) colors.routeSoft else colors.surfaceElevated)
                                                .border(1.dp, if (hl) colors.routeTrace else colors.outlineSubtle, RoundedCornerShape(7.dp))
                                                .clickable {
                                                    pinned = if (pinnedRuleId == child.id) null else AndroidRulesFocus.Rule(child.id)
                                                }
                                                .padding(horizontal = 8.dp, vertical = 5.dp),
                                            verticalArrangement = Arrangement.spacedBy(2.dp),
                                        ) {
                                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                                Text(child.order, style = ManisType.data.copy(fontSize = 10.sp), color = colors.textTertiary)
                                                Text(child.title, style = ManisType.data.copy(fontSize = 10.5.sp), color = colors.textPrimary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                                                child.manualIndex?.let { idx ->
                                                    TopoMiniTag(if (child.enabled) tr("开", "ON") else tr("关", "OFF"), if (child.enabled) colors.statusSuccess else colors.textTertiary, colors.surfaceLow) {
                                                        scope.launch {
                                                            ManisServiceClient.toggleManualRule(idx, !child.enabled)
                                                            reloadVpnIfActive(context)
                                                        }
                                                    }
                                                }
                                            }
                                            Text(child.subtitle, style = ManisType.metadata, color = colors.textTertiary, maxLines = 1)
                                        }
                                    }
                                }
                            }
                        }

                        for (item in topSingles) {
                            val suppressed = manualExpanded && manualChildren.isNotEmpty()
                            val hl = !suppressed && item.id in hlRules
                            val dimmed = suppressed || (pinned != null && !hl)
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .alpha(if (dimmed) 0.30f else if (item.enabled) 1f else 0.56f)
                                    .trackTopoBounds("r:${item.id}", { canvasCoords }, rects)
                                    .clip(RoundedCornerShape(8.dp))
                                    .background(if (hl) colors.routeSoft else colors.surfaceLow)
                                    .border(1.dp, if (hl) colors.routeTrace else colors.outlineSubtle, RoundedCornerShape(8.dp))
                                    .clickable {
                                        if (manualExpanded) manualExpanded = false
                                        pinned = if (pinnedRuleId == item.id) null else AndroidRulesFocus.Rule(item.id)
                                    }
                                    .padding(horizontal = 9.dp, vertical = 7.dp),
                                verticalArrangement = Arrangement.spacedBy(3.dp),
                            ) {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                                    TopoMiniTag(item.order, colors.textSecondary, colors.surfaceElevated)
                                    Text(item.title, style = ManisType.label.copy(fontWeight = FontWeight.SemiBold), color = colors.textPrimary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                                    item.blockId?.let { bid ->
                                        TopoMiniTag(if (item.enabled) tr("开", "ON") else tr("关", "OFF"), if (item.enabled) colors.statusSuccess else colors.textTertiary, colors.surfaceElevated) {
                                            scope.launch {
                                                ManisServiceClient.toggleRuleBlock(bid, !item.enabled)
                                                reloadVpnIfActive(context)
                                            }
                                        }
                                    }
                                }
                                Text(item.subtitle, style = ManisType.metadata, color = colors.textTertiary, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                if (item.samples.isNotEmpty()) {
                                    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                        item.samples.forEach { sample ->
                                            TopoMiniTag(sample, colors.textSecondary, colors.surfaceElevated)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                Spacer(Modifier.width(36.dp))

                // Column 2: Policy Groups
                val col2Scroll = rememberScrollState()
                Column(Modifier.width(224.dp).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    TopoColumnBadge(tr("02 · 策略组 (${policySlots.size})", "02 · POLICIES (${policySlots.size})"), colors.actionPrimary, colors.actionSoft)
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f)
                            .trackTopoBounds("vp:policies", { canvasCoords }, rects)
                            .verticalScroll(col2Scroll)
                            .padding(horizontal = 4.dp, vertical = 4.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        for (slot in policySlots) {
                            val hl = slot.name in hlPolicies
                            val isCurrent = pinnedRule?.targetPolicy == slot.name
                            val canRetarget = pinnedRule != null && !isCurrent && when (val rt = pinnedRule.retarget) {
                                is AndroidRuleRetarget.Block -> if (rt.blockId.startsWith("qx-rule-")) slot.name == "DIRECT" || slot.name in policyNames else true
                                else -> true
                            }
                            val dimmed = pinned != null && !hl && !canRetarget
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .alpha(if (dimmed) 0.28f else 1f)
                                    .trackTopoBounds("rp:${slot.name}", { canvasCoords }, rects)
                                    .clip(RoundedCornerShape(8.dp))
                                    .background(if (hl) colors.actionSoft else colors.surfaceLow)
                                    .border(1.dp, if (hl) colors.actionPrimary else if (canRetarget) colors.routeTrace.copy(alpha = 0.5f) else colors.outlineSubtle, RoundedCornerShape(8.dp))
                                    .clickable {
                                        if (canRetarget && pinnedRule != null) {
                                            scope.launch {
                                                val res = when (val rt = pinnedRule.retarget) {
                                                    is AndroidRuleRetarget.Manual -> ManisServiceClient.retargetManualRule(rt.index, slot.name)
                                                    is AndroidRuleRetarget.Block -> ManisServiceClient.retargetRuleBlock(rt.blockId, slot.name)
                                                    AndroidRuleRetarget.Final -> ManisServiceClient.setFallbackPolicy(slot.name)
                                                }
                                                if (res.ok) {
                                                    reloadVpnIfActive(context)
                                                    onMessage(tr("已切换规则目标为 ${slot.name}", "Retargeted rule to ${slot.name}"))
                                                } else {
                                                    onMessage(res.errorMessage ?: tr("切换目标失败", "Retarget failed"))
                                                }
                                            }
                                        } else {
                                            pinned = if ((pinned as? AndroidRulesFocus.Policy)?.name == slot.name) null else AndroidRulesFocus.Policy(slot.name)
                                        }
                                    }
                                    .padding(horizontal = 9.dp, vertical = 7.dp),
                                verticalArrangement = Arrangement.spacedBy(3.dp),
                            ) {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                    Text(displayProxyName(slot.name) ?: slot.name, style = ManisType.label.copy(fontWeight = FontWeight.SemiBold), color = colors.textPrimary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                                    if (isCurrent) {
                                        TopoMiniTag(tr("当前", "Cur"), colors.statusSuccess, colors.statusSuccessSoft)
                                    } else if (canRetarget) {
                                        TopoMiniTag(tr("切换", "Switch"), colors.routeTrace, colors.routeSoft)
                                    }
                                }
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Text(
                                        if (slot.isDirect) tr("本地直连", "Direct") else if (slot.isReject) tr("拒绝连接", "Reject") else (displayProxyName(slot.exitName) ?: slot.exitName),
                                        style = ManisType.metadata,
                                        color = colors.textTertiary,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                        modifier = Modifier.weight(1f),
                                    )
                                    slot.latencyMs?.let { ms ->
                                        Text("${ms}ms", style = ManisType.data.copy(fontSize = 10.sp), color = topoLatencyColor(ms, colors))
                                    }
                                }
                            }
                        }
                    }
                }

                Spacer(Modifier.width(36.dp))

                // Column 3: Active Exits
                val col3Scroll = rememberScrollState()
                Column(Modifier.width(224.dp).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    TopoColumnBadge(tr("03 · 激活出口 (${exitSlots.size})", "03 · EXITS (${exitSlots.size})"), colors.statusSuccess, colors.statusSuccessSoft)
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f)
                            .trackTopoBounds("vp:exits", { canvasCoords }, rects)
                            .verticalScroll(col3Scroll)
                            .padding(horizontal = 4.dp, vertical = 4.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        for (ex in exitSlots) {
                            val hl = ex.name in hlExits
                            val dimmed = pinned != null && !hl
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .alpha(if (dimmed) 0.28f else 1f)
                                    .trackTopoBounds("re:${ex.name}", { canvasCoords }, rects)
                                    .clip(RoundedCornerShape(8.dp))
                                    .background(if (hl) colors.statusSuccessSoft else colors.surfaceLow)
                                    .border(1.dp, if (hl) colors.statusSuccess else colors.outlineSubtle, RoundedCornerShape(8.dp))
                                    .clickable {
                                        pinned = if ((pinned as? AndroidRulesFocus.Exit)?.name == ex.name) null else AndroidRulesFocus.Exit(ex.name)
                                    }
                                    .padding(horizontal = 9.dp, vertical = 7.dp),
                                verticalArrangement = Arrangement.spacedBy(3.dp),
                            ) {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                                    TopoMiniTag(ex.region, colors.textSecondary, colors.surfaceElevated)
                                    Text(
                                        if (ex.isDirect) tr("本地直连出口", "Direct exit") else if (ex.isReject) tr("拒绝出口", "Reject exit") else (displayProxyName(ex.name) ?: ex.name),
                                        style = ManisType.label.copy(fontSize = 12.sp, fontWeight = FontWeight.SemiBold),
                                        color = colors.textPrimary,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                        modifier = Modifier.weight(1f),
                                    )
                                    ex.latencyMs?.let { ms ->
                                        Text("${ms}ms", style = ManisType.data.copy(fontSize = 10.sp), color = topoLatencyColor(ms, colors))
                                    }
                                }
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Text(ex.protocol, style = ManisType.data.copy(fontSize = 10.sp), color = colors.textTertiary, modifier = Modifier.weight(1f))
                                    Text(tr("承接 ${ex.servingCount} 组", "Serves ${ex.servingCount}"), style = ManisType.metadata, color = colors.textTertiary)
                                }
                            }
                        }
                    }
                }
            }

            TopoBezierCanvas(
                rects = rects,
                wires = wires,
                dots = dots,
                cardBg = colors.surfaceElevated,
                modifier = Modifier.matchParentSize(),
            )
        }
    }
}

// ============================================================================
// Private Helpers
// ============================================================================

private data class Quad<A, B, C, D>(val a: A, val b: B, val c: C, val d: D)
private data class Quint<A, B, C, D, E>(val a: A, val b: B, val c: C, val d: D, val e: E)

private data class PolicyDagLayout(
    val edges: List<Pair<Int, Int>>,
    val layers: List<List<Int>>,
    val layerOf: IntArray,
    val hasIncoming: BooleanArray,
    val ancestorsOf: List<Set<Int>>,
)

private fun buildPolicyDag(policies: List<AndroidTopoPolicy>, nameToIdx: Map<String, Int>): PolicyDagLayout {
    val n = policies.size
    val children = Array(n) { mutableListOf<Int>() }
    val parents = Array(n) { mutableListOf<Int>() }
    val edges = mutableListOf<Pair<Int, Int>>()
    val hasIncoming = BooleanArray(n)

    fun canReach(start: Int, target: Int): Boolean {
        val stack = ArrayDeque<Int>().apply { add(start) }
        val seen = HashSet<Int>()
        while (stack.isNotEmpty()) {
            val cur = stack.removeLast()
            if (cur == target) return true
            if (!seen.add(cur)) continue
            children[cur].forEach { stack.add(it) }
        }
        return false
    }

    policies.forEachIndexed { fromIdx, p ->
        val seenChild = HashSet<Int>()
        for (m in p.members) {
            val toIdx = nameToIdx[m] ?: continue
            if (toIdx != fromIdx && seenChild.add(toIdx) && !canReach(toIdx, fromIdx)) {
                children[fromIdx] += toIdx
                parents[toIdx] += fromIdx
                edges += fromIdx to toIdx
                hasIncoming[toIdx] = true
            }
        }
    }

    val memo = arrayOfNulls<Int>(n)
    fun height(idx: Int): Int {
        memo[idx]?.let { return it }
        val h = children[idx].maxOfOrNull { height(it) + 1 } ?: 0
        memo[idx] = h
        return h
    }
    val heights = IntArray(n) { height(it) }
    val maxH = heights.maxOrNull() ?: 0
    val rawLayers = Array(maxH + 1) { mutableListOf<Int>() }
    for (i in 0 until n) rawLayers[maxH - heights[i]] += i
    val layers = rawLayers.filter { it.isNotEmpty() }
    val layerOf = IntArray(n)
    layers.forEachIndexed { lIdx, grp -> grp.forEach { layerOf[it] = lIdx } }

    val ancestors = List(n) { idx ->
        val set = HashSet<Int>()
        val stack = ArrayDeque(parents[idx])
        while (stack.isNotEmpty()) {
            val p = stack.removeLast()
            if (set.add(p)) parents[p].forEach { stack.add(it) }
        }
        set
    }
    return PolicyDagLayout(edges, layers, layerOf, hasIncoming, ancestors)
}

@Composable
private fun TopoColumnBadge(text: String, fg: Color, bg: Color) {
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(6.dp))
            .background(bg)
            .padding(horizontal = 8.dp, vertical = 3.dp),
    ) {
        Text(text, style = ManisType.data.copy(fontSize = 10.5.sp, fontWeight = FontWeight.Bold), color = fg, maxLines = 1)
    }
}

@Composable
private fun TopoMiniTag(text: String, fg: Color, bg: Color, onClick: (() -> Unit)? = null) {
    val mod = Modifier
        .clip(RoundedCornerShape(4.dp))
        .background(bg)
        .let { if (onClick != null) it.clickable(onClick = onClick) else it }
        .padding(horizontal = 5.dp, vertical = 1.dp)
    Box(mod) {
        Text(text, style = ManisType.data.copy(fontSize = 9.5.sp, fontWeight = FontWeight.SemiBold), color = fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun TopoFilterChip(title: String, active: Boolean, onClick: () -> Unit) {
    val colors = LocalManisColors.current
    Box(
        modifier = Modifier
            .clip(CircleShape)
            .background(if (active) colors.actionSoft else colors.surfaceLow)
            .border(1.dp, if (active) colors.actionPrimary else colors.outlineSubtle, CircleShape)
            .clickable(onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 2.dp),
    ) {
        Text(title, style = ManisType.metadata.copy(fontSize = 10.sp, fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal), color = if (active) colors.actionPrimary else colors.textSecondary, maxLines = 1)
    }
}

@Composable
private fun TopoLegendSwatch(color: Color, label: String) {
    val colors = LocalManisColors.current
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        Box(Modifier.width(14.dp).height(3.dp).clip(CircleShape).background(color))
        Text(label, style = ManisType.metadata.copy(fontSize = 10.5.sp), color = colors.textTertiary)
    }
}

@Composable
private fun MemberEditMicroControl(
    edit: AndroidMemberEdit,
    armed: Boolean,
    onArm: () -> Unit,
    onCancel: () -> Unit,
    onConfirm: () -> Unit,
) {
    val colors = LocalManisColors.current
    val fill = if (edit.isAdd) colors.statusSuccess else colors.statusError
    if (armed) {
        Row(horizontalArrangement = Arrangement.spacedBy(3.dp), verticalAlignment = Alignment.CenterVertically) {
            TopoMiniTag(if (edit.isAdd) tr("✓加", "✓Add") else tr("✓删", "✓Rm"), Color.White, fill, onClick = onConfirm)
            TopoMiniTag("×", colors.textSecondary, colors.surfaceElevated, onClick = onCancel)
        }
    } else {
        TopoMiniTag(if (edit.isAdd) "+" else "−", Color.White, fill, onClick = onArm)
    }
}

private fun topoLatencyColor(ms: Int, colors: ManisColors): Color = when {
    ms < 120 -> colors.statusSuccess
    ms < 280 -> colors.statusWarning
    else -> colors.statusError
}
