package dev.manis.app.ui

import androidx.compose.foundation.background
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
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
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
import dev.manis.app.core.ManisServiceClient
import dev.manis.app.core.ServiceManagedPolicy
import dev.manis.app.core.ServicePolicyMember
import dev.manis.app.core.ServiceRedactedSingleNode
import dev.manis.app.core.ServiceRedactedSubscription
import dev.manis.app.core.ServiceSnapshotModel
import dev.manis.app.core.ServiceSubscriptionDnsInfo
import dev.manis.app.data.POLICY_GROUP_ICONS
import kotlinx.coroutines.launch

private val DOMESTIC_DOH_PRESETS = listOf(
    "阿里 DoH 223.5.5.5" to "https://223.5.5.5/dns-query",
    "腾讯 DoH 1.12.12.12" to "https://1.12.12.12/dns-query",
)

/**
 * Shared Proxy Sources management content (`Subscriptions` with per-subscription Node DoH,
 * `Single Nodes`, and `Policy Groups`), backed 100% by Rust `ManisService` (`config.jsonc` v2).
 */
@Composable
fun ProxySourcesContent(
    onMessage: (String) -> Unit,
    @Suppress("UNUSED_PARAMETER") showPendingBanner: Boolean = false,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val snap by ManisServiceClient.snapshot.collectAsState()
    val dnsBySubId = remember(snap.subscriptionDns) { snap.subscriptionDns.associateBy { it.id } }

    var showSubSheet by remember { mutableStateOf(false) }
    var editingSub by remember { mutableStateOf<ServiceRedactedSubscription?>(null) }
    var showNodeSheet by remember { mutableStateOf(false) }
    var editingNode by remember { mutableStateOf<ServiceRedactedSingleNode?>(null) }
    var showGroupSheet by remember { mutableStateOf(false) }
    var editingGroup by remember { mutableStateOf<ServiceManagedPolicy?>(null) }
    var refreshing by remember { mutableStateOf(false) }

    Column(
        Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        SettingsGroup(
            header = tr("订阅来源（含节点 DoH）", "Subscriptions (with Node DoH)"),
            footer = tr(
                "节点域名解析 DoH 归属各订阅：默认跟随订阅自动提取，也可在编辑订阅时手动指定国内直连 DoH。",
                "Node hostname DoH belongs to each subscription: automatic by default, or override with domestic DoH.",
            ),
            headerAction = {
                if (snap.config.subscriptions.any { it.enabled }) {
                    ManisSectionAction(
                        if (refreshing) tr("刷新中…", "Refreshing…") else tr("刷新", "Refresh"),
                        enabled = !refreshing,
                        onClick = {
                            refreshing = true
                            scope.launch {
                                val (okCount, errs) = ManisServiceClient.refreshAllEnabledSubscriptions()
                                refreshing = false
                                if (okCount > 0) reloadVpnIfActive(context)
                                onMessage(
                                    when {
                                        errs.isEmpty() -> tr("已刷新 $okCount 个订阅", "Refreshed $okCount subscriptions")
                                        okCount > 0 -> tr("已刷新 $okCount 个，失败 ${errs.size} 个", "Refreshed $okCount, ${errs.size} failed")
                                        else -> errs.first()
                                    },
                                )
                            }
                        },
                    )
                }
                ManisSectionAction(tr("+ 添加", "+ Add"), onClick = {
                    editingSub = null
                    showSubSheet = true
                })
            },
        ) {
            if (snap.config.subscriptions.isEmpty()) {
                Box(Modifier.padding(horizontal = ManisDimens.spaceLg, vertical = 14.dp)) {
                    ManisMeta(tr("粘贴 Clash / Mihomo 订阅链接，保存后自动写入 config.jsonc。", "Paste a Clash / Mihomo subscription URL to save into config.jsonc."))
                }
            } else {
                snap.config.subscriptions.forEachIndexed { index, sub ->
                    if (index > 0) SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                    val dnsLabel = when {
                        sub.customProxyDns -> tr("DoH 自定义 (${sub.proxyDnsCount})", "Custom DoH (${sub.proxyDnsCount})")
                        sub.proxyDnsCount > 0 -> tr("DoH 订阅 (${sub.proxyDnsCount})", "Sub DoH (${sub.proxyDnsCount})")
                        else -> tr("DoH 自动", "Auto DoH")
                    }
                    SourceRow(
                        title = sub.name.ifBlank { tr("订阅 ${index + 1}", "Subscription ${index + 1}") },
                        subtitle = "${sub.urlHost ?: "https"} · $dnsLabel",
                        checked = sub.enabled,
                        onEdit = {
                            editingSub = sub
                            showSubSheet = true
                        },
                        onToggle = { enabled ->
                            scope.launch {
                                val res = ManisServiceClient.toggleSubscription(sub.id, enabled)
                                if (res.ok) {
                                    reloadVpnIfActive(context)
                                } else {
                                    onMessage(res.errorMessage ?: tr("更新失败", "Update failed"))
                                }
                            }
                        },
                        onDelete = {
                            scope.launch {
                                val res = ManisServiceClient.removeSubscription(sub.id)
                                if (res.ok) {
                                    reloadVpnIfActive(context)
                                    onMessage(tr("已删除订阅", "Subscription removed"))
                                } else {
                                    onMessage(res.errorMessage ?: tr("删除失败", "Delete failed"))
                                }
                            }
                        },
                    )
                }
            }
        }

        SettingsGroup(
            header = tr("单节点", "Single Nodes"),
            headerAction = {
                ManisSectionAction(tr("+ 添加", "+ Add"), onClick = {
                    editingNode = null
                    showNodeSheet = true
                })
            },
        ) {
            if (snap.config.singleNodes.isEmpty()) {
                Box(Modifier.padding(horizontal = ManisDimens.spaceLg, vertical = 14.dp)) {
                    ManisMeta(tr("粘贴 vless:// 分享链接。", "Paste a vless:// share link."))
                }
            } else {
                snap.config.singleNodes.forEachIndexed { index, node ->
                    if (index > 0) SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                    SourceRow(
                        title = node.name.ifBlank { node.id },
                        subtitle = "VLESS",
                        checked = node.enabled,
                        onEdit = {
                            editingNode = node
                            showNodeSheet = true
                        },
                        onToggle = { enabled ->
                            scope.launch {
                                val res = ManisServiceClient.toggleSingleNode(node.id, enabled)
                                if (res.ok) reloadVpnIfActive(context)
                            }
                        },
                        onDelete = {
                            scope.launch {
                                val res = ManisServiceClient.removeSingleNode(node.id)
                                if (res.ok) {
                                    reloadVpnIfActive(context)
                                    onMessage(tr("已删除节点", "Node removed"))
                                }
                            }
                        },
                    )
                }
            }
        }

        SettingsGroup(
            header = tr("策略组", "Policy Groups"),
            footer = tr(
                "所有更改实时写入 config.jsonc，VPN 运行中会自动平滑热重载。",
                "Changes save immediately to config.jsonc and hot-reload the running VPN seamlessly.",
            ),
            headerAction = {
                ManisSectionAction(tr("+ 添加", "+ Add"), onClick = {
                    editingGroup = null
                    showGroupSheet = true
                })
            },
        ) {
            if (snap.managedPolicies.isEmpty()) {
                Box(Modifier.padding(horizontal = ManisDimens.spaceLg, vertical = 14.dp)) {
                    ManisMeta(tr("没有自定义策略组时，直接使用来源里选中的节点。", "Without custom policy groups, traffic uses your selected exit directly."))
                }
            } else {
                snap.managedPolicies.forEachIndexed { index, group ->
                    if (index > 0) SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                    val badge = policyIconBadge(group.icon)
                    val displayName = if (badge.isNotEmpty()) "$badge ${group.name}" else group.name
                    val strategyLabel = if (group.strategy == "latency") tr("自动测速", "Auto Latency") else tr("手动选择", "Manual")
                    val scopeLabel = when (group.matcherKind) {
                        "name_contains" -> tr("关键字：${group.nameFilter.orEmpty()}", "Keyword: ${group.nameFilter.orEmpty()}")
                        "explicit" -> tr("自选 ${group.members.size} 项", "${group.members.size} picked")
                        else -> tr("全部节点", "All nodes")
                    }
                    SourceRow(
                        title = displayName,
                        subtitle = "$strategyLabel · $scopeLabel",
                        checked = null,
                        onEdit = {
                            editingGroup = group
                            showGroupSheet = true
                        },
                        onToggle = null,
                        onDelete = {
                            scope.launch {
                                val res = ManisServiceClient.removePolicyGroup(group.id)
                                if (res.ok) {
                                    reloadVpnIfActive(context)
                                    onMessage(tr("已删除策略组", "Policy group removed"))
                                }
                            }
                        },
                    )
                }
            }
        }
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
            existing = editingNode,
            onDismiss = {
                showNodeSheet = false
                editingNode = null
            },
            onSaved = { msg ->
                showNodeSheet = false
                editingNode = null
                onMessage(msg)
            },
        )
    }

    if (showGroupSheet) {
        ManagedPolicyGroupSheet(
            snapshot = snap,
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
}

/**
 * Shared subscription add/edit sheet with integrated per-subscription node-hostname DoH
 * (`跟随订阅（自动）` vs `手动指定` with domestic-direct Ali/Tencent presets).
 */
@Composable
internal fun SubscriptionEditorSheet(
    existing: ServiceRedactedSubscription?,
    dnsInfo: ServiceSubscriptionDnsInfo?,
    onDismiss: () -> Unit,
    onSaved: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val isEdit = existing != null

    var name by remember(existing) { mutableStateOf(existing?.name.orEmpty()) }
    var url by remember(existing) { mutableStateOf("") }
    var dnsModeIdx by remember(existing, dnsInfo) {
        mutableIntStateOf(if (dnsInfo?.custom == true || existing?.customProxyDns == true) 1 else 0)
    }
    var dnsText by remember(existing, dnsInfo) {
        mutableStateOf(
            if (dnsInfo?.custom == true) {
                dnsInfo.urls.joinToString("\n")
            } else {
                ""
            },
        )
    }
    var saving by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    fun appendPreset(presetUrl: String) {
        val current = dnsText.lineSequence().map { it.trim() }.filter { it.isNotEmpty() }.toMutableList()
        if (presetUrl !in current) {
            current += presetUrl
            dnsText = current.joinToString("\n")
        }
        error = null
    }

    fun submit() {
        val trimmedName = name.trim()
        val trimmedUrl = url.trim()
        if (trimmedName.isEmpty()) {
            error = tr("请输入订阅名称", "Subscription name is required")
            return
        }
        if (!isEdit && trimmedUrl.isEmpty()) {
            error = tr("请输入订阅链接（https://...）", "Enter a subscription URL")
            return
        }
        val dnsMode = if (dnsModeIdx == 1) "custom" else "auto"
        val dnsUrls = if (dnsModeIdx == 1) {
            dnsText.lineSequence().map { it.trim() }.filter { it.isNotEmpty() }.distinct().toList()
        } else {
            emptyList()
        }
        if (dnsModeIdx == 1 && dnsUrls.isEmpty()) {
            error = tr("手动指定模式下请至少填写一个 https:// DoH 地址", "Enter at least one https:// DoH URL")
            return
        }
        saving = true
        error = null
        scope.launch {
            val res = ManisServiceClient.upsertSubscription(
                id = existing?.id,
                name = trimmedName,
                url = trimmedUrl,
                enabled = existing?.enabled ?: true,
                proxyDnsMode = dnsMode,
                proxyDnsUrls = dnsUrls,
            )
            if (!res.ok) {
                saving = false
                error = res.errorMessage ?: tr("保存订阅失败", "Failed to save subscription")
                return@launch
            }
            val savedId = existing?.id ?: res.data?.config?.subscriptions?.lastOrNull()?.id
            if ((!isEdit || trimmedUrl.isNotEmpty()) && !savedId.isNullOrBlank()) {
                ManisServiceClient.refreshSubscription(savedId)
            }
            reloadVpnIfActive(context)
            saving = false
            onSaved(
                if (isEdit) tr("已更新订阅与节点 DoH", "Subscription & Node DoH updated")
                else tr("已添加订阅来源", "Subscription source added"),
            )
        }
    }

    EditorSheet(
        title = if (isEdit) tr("编辑订阅与节点 DoH", "Edit Subscription & Node DoH") else tr("添加订阅来源", "Add Subscription Source"),
        subtitle = tr("节点域名 DoH 归属该订阅，默认跟随订阅自动提取", "Node DoH belongs to this subscription; automatic by default"),
        onDismiss = onDismiss,
        footer = {
            Spacer(Modifier.weight(1f))
            ManisButton(tr("取消", "Cancel"), enabled = !saving, onClick = onDismiss)
            ManisButton(
                if (saving) tr("保存中…", "Saving…") else tr("保存", "Save"),
                primary = true,
                enabled = !saving,
                onClick = ::submit,
            )
        },
    ) {
        ManisTextField(
            value = name,
            onValueChange = { name = it; error = null },
            placeholder = tr("订阅名称，例如 主力机场", "Name, e.g. Primary"),
        )
        ManisTextField(
            value = url,
            onValueChange = { url = it; error = null },
            placeholder = if (isEdit) {
                val host = existing?.urlHost ?: "https"
                tr("已配置 ($host)，留空保持原链接不变", "Configured ($host) — leave blank to keep URL")
            } else {
                "https://example.com/subscribe?token=..."
            },
        )
        ManisDivider()
        Text(
            tr("节点域名解析 (DoH)", "Node Hostname DoH"),
            style = ManisType.label,
            color = colors.textPrimary,
        )
        ManisSegmented(
            options = listOf(tr("跟随订阅（自动）", "Follow Sub (Auto)"), tr("手动指定", "Manual Override")),
            selectedIndex = dnsModeIdx,
            onSelect = { dnsModeIdx = it; error = null },
        )
        if (dnsModeIdx == 0) {
            val autoHosts = existing?.proxyDnsHosts.orEmpty()
            ManisMeta(
                if (autoHosts.isNotEmpty()) {
                    tr(
                        "当前已自动提取订阅内置 DoH：${autoHosts.joinToString("、")}",
                        "Auto-extracted from subscription: ${autoHosts.joinToString(", ")}",
                    )
                } else {
                    tr(
                        "自动提取订阅内置的 proxy-server-nameserver；未提供时回退阿里 223.5.5.5 / 腾讯 1.12.12.12 国内直连 DoH。",
                        "Auto-extracts subscription proxy-server-nameserver; falls back to domestic Ali/Tencent DoH.",
                    )
                },
            )
        } else {
            ManisMeta(
                tr(
                    "仅填写国内直连可达的 HTTPS DoH（切勿填 Cloudflare / Google 等海外 DoH，避免国内直连解析超时）。",
                    "Use domestic-direct reachable HTTPS DoH only (avoid overseas DoH that times out over DIRECT).",
                ),
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                for ((label, presetUrl) in DOMESTIC_DOH_PRESETS) {
                    ManisChip(
                        label = "+ $label",
                        selected = dnsText.contains(presetUrl),
                        onClick = { appendPreset(presetUrl) },
                    )
                }
            }
            OutlinedTextField(
                value = dnsText,
                onValueChange = { dnsText = it; error = null },
                placeholder = {
                    Text(
                        "https://223.5.5.5/dns-query\nhttps://1.12.12.12/dns-query",
                        style = ManisType.data.copy(fontSize = 12.sp),
                        color = colors.textTertiary,
                    )
                },
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 84.dp, max = 140.dp),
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
        }
        error?.let { Text(it, style = ManisType.metadata, color = colors.statusError) }
    }
}

/** Shared single VLESS node add/edit sheet backed by `ManisServiceClient`. */
@Composable
internal fun SingleNodeEditorSheet(
    existing: ServiceRedactedSingleNode?,
    onDismiss: () -> Unit,
    onSaved: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val isEdit = existing != null
    var name by remember(existing) { mutableStateOf(existing?.name.orEmpty()) }
    var link by remember(existing) { mutableStateOf("") }
    var saving by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    fun submit() {
        val trimmedLink = link.trim()
        if (!trimmedLink.startsWith("vless://", ignoreCase = true)) {
            error = tr("请输入有效的 vless:// 分享链接", "Enter a valid vless:// share link")
            return
        }
        val derivedName = name.trim().ifBlank {
            trimmedLink.substringAfterLast('#', "").ifBlank { "VLESS Node" }
        }
        saving = true
        scope.launch {
            val res = ManisServiceClient.upsertSingleNode(
                id = existing?.id,
                name = derivedName,
                link = trimmedLink,
                enabled = existing?.enabled ?: true,
            )
            saving = false
            if (res.ok) {
                reloadVpnIfActive(context)
                onSaved(if (isEdit) tr("单节点已更新", "Node updated") else tr("已添加单节点", "Single node added"))
            } else {
                error = res.errorMessage ?: tr("保存单节点失败", "Failed to save node")
            }
        }
    }

    EditorSheet(
        title = if (isEdit) tr("编辑 VLESS 单节点", "Edit VLESS Node") else tr("添加 VLESS 单节点", "Add VLESS Node"),
        subtitle = tr("支持 TLS / WebSocket / Reality 分享链接", "Supports TLS / WebSocket / Reality share links"),
        onDismiss = onDismiss,
        footer = {
            Spacer(Modifier.weight(1f))
            ManisButton(tr("取消", "Cancel"), enabled = !saving, onClick = onDismiss)
            ManisButton(
                if (saving) tr("保存中…", "Saving…") else tr("保存", "Save"),
                primary = true,
                enabled = !saving,
                onClick = ::submit,
            )
        },
    ) {
        ManisTextField(
            value = name,
            onValueChange = { name = it; error = null },
            placeholder = tr("节点名称（留空自动从链接提取）", "Display name (optional)"),
        )
        ManisTextField(
            value = link,
            onValueChange = { link = it; error = null },
            placeholder = "vless://uuid@host:443?...",
        )
        error?.let { Text(it, style = ManisType.metadata, color = colors.statusError) }
    }
}

/** Shared managed policy group add/edit sheet backed by `ManisServiceClient`. */
@Composable
internal fun ManagedPolicyGroupSheet(
    snapshot: ServiceSnapshotModel,
    existing: ServiceManagedPolicy?,
    onDismiss: () -> Unit,
    onSaved: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val isEdit = existing != null

    var name by remember(existing) { mutableStateOf(existing?.name.orEmpty()) }
    var icon by remember(existing) { mutableStateOf(existing?.icon ?: "none") }
    var strategy by remember(existing) { mutableStateOf(existing?.strategy ?: "manual") }
    var matcherKind by remember(existing) { mutableStateOf(existing?.matcherKind ?: "all") }
    var nameFilter by remember(existing) { mutableStateOf(existing?.nameFilter.orEmpty()) }
    var pickedMembers by remember(existing) {
        mutableStateOf(
            existing?.members
                ?.map { ServicePolicyMember(normalizePolicyMemberSourceId(it.sourceId), it.nodeName) }
                ?.toSet()
                .orEmpty(),
        )
    }
    var saving by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    val availableNodeMembers = remember(snapshot.nodeSources) {
        snapshot.nodeSources
            .filterNot { it.id.startsWith("mihomo:") }
            .flatMap { src ->
                val canonicalSourceId = normalizePolicyMemberSourceId(src.id)
                src.nodes.map { node ->
                    ServicePolicyMember(sourceId = canonicalSourceId, nodeName = node.name)
                }
            }
            .distinct()
    }
    val subPolicyMembers = remember(snapshot.managedPolicies, existing) {
        buildList {
            add(ServicePolicyMember("builtin", "DIRECT"))
            add(ServicePolicyMember("builtin", "REJECT"))
            add(ServicePolicyMember("builtin", "PROXY"))
            snapshot.managedPolicies
                .filter { it.id != existing?.id }
                .forEach { add(ServicePolicyMember("policy:${it.id}", it.name)) }
        }
    }

    fun submit() {
        val trimmed = name.trim()
        if (trimmed.isEmpty()) {
            error = tr("请填写策略组名称", "Group name is required")
            return
        }
        if (matcherKind == "name_contains" && nameFilter.isBlank()) {
            error = tr("请填写节点名称关键字", "Enter a node name keyword")
            return
        }
        if (matcherKind == "explicit" && pickedMembers.isEmpty()) {
            error = tr("请至少选择一个节点或子策略", "Pick at least one node or sub-policy")
            return
        }
        saving = true
        scope.launch {
            val res = ManisServiceClient.upsertPolicyGroup(
                id = existing?.id,
                name = trimmed,
                strategy = strategy,
                icon = icon,
                matcherKind = matcherKind,
                nameFilter = if (matcherKind == "name_contains") nameFilter.trim() else null,
                members = if (matcherKind == "explicit") pickedMembers.toList() else emptyList(),
            )
            saving = false
            if (res.ok) {
                reloadVpnIfActive(context)
                onSaved(
                    if (isEdit) tr("策略组「$trimmed」已更新", "Policy group $trimmed updated")
                    else tr("已创建策略组「$trimmed」", "Policy group $trimmed created"),
                )
            } else {
                error = res.errorMessage ?: tr("保存策略组失败", "Failed to save policy group")
            }
        }
    }

    EditorSheet(
        title = if (isEdit) tr("编辑策略组", "Edit Policy Group") else tr("新建策略组", "New Policy Group"),
        subtitle = tr("配置选路策略、图标与候选节点范围，自动写入 config.jsonc", "Configure strategy, icon, and candidate pool in config.jsonc"),
        onDismiss = onDismiss,
        footer = {
            if (existing != null) {
                ManisTextAction(
                    tr("删除", "Delete"),
                    tone = colors.statusError,
                    onClick = {
                        scope.launch {
                            val res = ManisServiceClient.removePolicyGroup(existing.id)
                            if (res.ok) {
                                reloadVpnIfActive(context)
                                onSaved(tr("已删除策略组「${existing.name}」", "Removed ${existing.name}"))
                            } else {
                                error = res.errorMessage ?: tr("删除失败", "Delete failed")
                            }
                        }
                    },
                )
            }
            Spacer(Modifier.weight(1f))
            ManisButton(tr("取消", "Cancel"), enabled = !saving, onClick = onDismiss)
            ManisButton(
                if (saving) tr("保存中…", "Saving…") else tr("保存", "Save"),
                primary = true,
                enabled = !saving,
                onClick = ::submit,
            )
        },
    ) {
        ManisTextField(
            value = name,
            onValueChange = { name = it; error = null },
            placeholder = tr("组名，例如 AI 平台 / 日本专线", "Group name, e.g. AI Platforms"),
        )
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
        ManisSegmented(
            options = listOf(tr("手动选择", "Manual"), tr("自动最低延迟", "Auto Latency")),
            selectedIndex = if (strategy == "latency") 1 else 0,
            onSelect = { idx -> strategy = if (idx == 1) "latency" else "manual" },
        )
        val matcherKeys = listOf("all", "name_contains", "explicit")
        ManisSegmented(
            options = listOf(tr("全部节点", "All"), tr("按关键字", "Keyword"), tr("自选成员", "Explicit")),
            selectedIndex = matcherKeys.indexOf(matcherKind).coerceAtLeast(0),
            onSelect = { idx -> matcherKind = matcherKeys[idx]; error = null },
        )
        when (matcherKind) {
            "name_contains" -> {
                ManisTextField(
                    value = nameFilter,
                    onValueChange = { nameFilter = it; error = null },
                    placeholder = tr("节点名关键字（例如 香港、HK、日本）", "Keyword (e.g. HK, JP, US)"),
                )
                val count = if (nameFilter.isBlank()) 0 else availableNodeMembers.count {
                    it.nodeName.contains(nameFilter.trim(), ignoreCase = true)
                }
                ManisMeta(
                    if (nameFilter.isBlank()) tr("匹配所有名称包含该关键字的节点。", "Matches nodes containing this keyword.")
                    else tr("当前匹配 $count 个节点", "Matches $count nodes"),
                )
            }
            "explicit" -> {
                ManisMeta(tr("已选 ${pickedMembers.size} 项（可含节点与内置/子策略）", "${pickedMembers.size} members selected"))
                Column(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(max = 220.dp)
                        .verticalScroll(rememberScrollState()),
                ) {
                    for (member in subPolicyMembers + availableNodeMembers) {
                        val checked = member in pickedMembers
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(ManisDimens.radiusRow))
                                .clickable {
                                    pickedMembers = if (checked) pickedMembers - member else pickedMembers + member
                                }
                                .padding(vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Checkbox(checked = checked, onCheckedChange = null)
                            Spacer(Modifier.width(ManisDimens.spaceSm))
                            val displayName = if (member.sourceId == "builtin" && member.nodeName == "PROXY") {
                                tr("PROXY (全局所选节点)", "PROXY (Global Node)")
                            } else {
                                member.nodeName
                            }
                            Text(
                                displayName,
                                style = ManisType.body,
                                color = colors.textPrimary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            if (member.sourceId == "builtin" || member.sourceId.startsWith("policy:")) {
                                ManisPill(tr("策略", "Policy"), ManisTone.Neutral)
                            }
                        }
                    }
                }
            }
            else -> ManisMeta(tr("自动包含全部已启用订阅与单节点。", "Includes all enabled subscriptions and single nodes."))
        }
        error?.let { Text(it, style = ManisType.metadata, color = colors.statusError) }
    }
}

private fun normalizePolicyMemberSourceId(raw: String): String {
    val trimmed = raw.trim()
    return when {
        trimmed.isEmpty() || trimmed == "builtin" || trimmed == "saved" -> trimmed
        trimmed.startsWith("policy:") || trimmed.startsWith("subscription:") -> trimmed
        trimmed.startsWith("saved-") -> "saved"
        else -> "subscription:$trimmed"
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
            .heightIn(min = 52.dp)
            .clickable(onClick = onEdit)
            .padding(
                start = ManisDimens.spaceLg,
                end = ManisDimens.spaceSm,
                top = 6.dp,
                bottom = 6.dp,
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
                .size(40.dp)
                .clip(CircleShape)
                .clickable(onClick = onDelete),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                painter = painterResource(R.drawable.ic_delete),
                contentDescription = tr("删除 $title", "Delete $title"),
                modifier = Modifier.size(18.dp),
                tint = colors.textTertiary,
            )
        }
    }
}
