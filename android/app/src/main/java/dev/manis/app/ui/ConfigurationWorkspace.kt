package dev.manis.app.ui

import android.content.ClipData
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.DrawableRes
import androidx.compose.runtime.rememberCoroutineScope
import dev.manis.app.core.ManisServiceClient
import dev.manis.app.core.ValidateConfigResultModel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.manis.app.R
import dev.manis.app.data.PerAppVpnPrefs
import dev.manis.app.data.UpdateChecker
import dev.manis.app.data.UpdateManager
import dev.manis.app.data.UpdateState
import dev.manis.app.data.Workspace

/** Drill-down destinations reachable from the Settings root list. */
private enum class SettingsPage {
    Root,
    ProxySources,
    RemoteRules,
    Runtime,
    Tailscale,
    ConfigEditor,
    Updates,
    ;

    val title: String
        get() = when (this) {
            Root -> tr("设置", "Settings")
            ProxySources -> tr("订阅与节点", "Subscriptions & Nodes")
            RemoteRules -> tr("远程规则集", "Remote Rule Sources")
            Runtime -> tr("路由与内核", "Routing & Core")
            Tailscale -> tr("Tailscale 内网", "Tailscale")
            ConfigEditor -> tr("配置备份与编辑", "Config Backup & Editor")
            Updates -> tr("应用更新", "App Updates")
        }
}

/** Lightweight sheets for single-pick or compact utility actions. */
private enum class SettingsModal {
    Appearance,
    Language,
    PerApp,
    About,
}

/**
 * The settings workspace: a calm inset-grouped root list with a top status hero card, drill-down
 * subpages for richer sections (subscriptions/nodes, runtime/routing, updates), and bottom sheets
 * for quick choices (appearance, DNS, backup, about).
 */
@Composable
fun ConfigurationWorkspace(
    connected: Boolean,
    mode: String,
    onToggleConnection: () -> Unit,
    onModeSelect: (String) -> Unit,
    onMessage: (String) -> Unit,
    onOpenLogs: () -> Unit,
) {
    val colors = LocalManisColors.current
    var page by rememberSaveable { mutableStateOf(SettingsPage.Root) }
    var modal by remember { mutableStateOf<SettingsModal?>(null) }

    val requested = Workspace.requestedSection.value
    LaunchedEffect(requested) {
        if (requested != null) {
            when (requested) {
                "proxy" -> page = SettingsPage.ProxySources
                "remote_rules" -> page = SettingsPage.RemoteRules
                "tailscale" -> page = SettingsPage.Tailscale
                "config_editor" -> page = SettingsPage.ConfigEditor
                "runtime" -> page = SettingsPage.Runtime
                "updates" -> page = SettingsPage.Updates
                "per_app" -> modal = SettingsModal.PerApp
                "about" -> modal = SettingsModal.About
                else -> page = SettingsPage.Root
            }
            Workspace.requestedSection.value = null
        }
    }

    BackHandler(enabled = page != SettingsPage.Root) {
        page = SettingsPage.Root
    }

    AnimatedContent(
        targetState = page,
        modifier = Modifier
            .fillMaxSize()
            .background(colors.surfaceBase),
        transitionSpec = {
            if (targetState == SettingsPage.Root) {
                (slideInHorizontally(tween(220)) { -it / 5 } + fadeIn(tween(180))) togetherWith
                    (slideOutHorizontally(tween(220)) { it / 4 } + fadeOut(tween(150)))
            } else {
                (slideInHorizontally(tween(220)) { it / 4 } + fadeIn(tween(180))) togetherWith
                    (slideOutHorizontally(tween(220)) { -it / 5 } + fadeOut(tween(150)))
            }
        },
        label = "settings-navigation",
    ) { target ->
        when (target) {
            SettingsPage.Root -> SettingsRootScreen(
                connected = connected,
                mode = mode,
                onToggleConnection = onToggleConnection,
                onOpenPage = { page = it },
                onOpenModal = { modal = it },
                onOpenLogs = onOpenLogs,
                onMessage = onMessage,
            )
            SettingsPage.ProxySources -> ProxySourcesSubpage(
                onBack = { page = SettingsPage.Root },
                onMessage = onMessage,
            )
            SettingsPage.RemoteRules -> RemoteRulesSubpage(
                onBack = { page = SettingsPage.Root },
                onMessage = onMessage,
            )
            SettingsPage.Runtime -> RuntimeSubpage(
                connected = connected,
                mode = mode,
                onModeSelect = onModeSelect,
                onBack = { page = SettingsPage.Root },
                onMessage = onMessage,
            )
            SettingsPage.Tailscale -> TailscaleSubpage(
                connected = connected,
                onBack = { page = SettingsPage.Root },
                onOpenLogs = onOpenLogs,
                onMessage = onMessage,
            )
            SettingsPage.ConfigEditor -> ConfigEditorSubpage(
                onBack = { page = SettingsPage.Root },
                onMessage = onMessage,
            )
            SettingsPage.Updates -> UpdatesSubpage(
                onBack = { page = SettingsPage.Root },
                onMessage = onMessage,
            )
        }
    }

    when (modal) {
        SettingsModal.Appearance -> AppearanceSheet(onDismiss = { modal = null })
        SettingsModal.Language -> LanguageSheet(onDismiss = { modal = null })
        SettingsModal.PerApp -> PerAppProxySheet(
            onDismiss = { modal = null },
            onApplied = onMessage,
        )
        SettingsModal.About -> AboutSheet(
            onDismiss = { modal = null },
            onMessage = onMessage,
        )
        null -> Unit
    }
}

@Composable
private fun SettingsRootScreen(
    connected: Boolean,
    mode: String,
    onToggleConnection: () -> Unit,
    onOpenPage: (SettingsPage) -> Unit,
    onOpenModal: (SettingsModal) -> Unit,
    onOpenLogs: () -> Unit,
    onMessage: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val snap by ManisServiceClient.snapshot.collectAsState()
    val updateState by UpdateManager.state.collectAsState()
    val perAppConfig by PerAppVpnPrefs.state.collectAsState()
    val currentVersion = remember { UpdateChecker.installedVersion(context).ifBlank { "未知" } }
    val enabledSubs = snap.config.subscriptions.count { it.enabled }
    val enabledNodes = snap.config.singleNodes.count { it.enabled }
    val tailscaleEnabled = snap.config.tailscale.enabled
    val hasSources = ManisServiceClient.hasRunnableSources(snap)

    var pendingImportContent by remember { mutableStateOf<String?>(null) }
    var pendingImportValidation by remember { mutableStateOf<ValidateConfigResultModel?>(null) }
    var importing by remember { mutableStateOf(false) }

    val exportLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("application/json"),
    ) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            val exported = ManisServiceClient.exportPortableConfig()
            if (!exported.ok || exported.data.isNullOrBlank()) {
                onMessage(exported.errorMessage ?: tr("导出配置失败", "Export failed"))
                return@launch
            }
            val written = withContext(Dispatchers.IO) {
                runCatching {
                    context.contentResolver.openOutputStream(uri)?.use { out ->
                        out.write(exported.data.toByteArray(Charsets.UTF_8))
                    } ?: error("无法打开目标文件")
                }
            }
            onMessage(
                if (written.isSuccess) tr("已导出便携配置 config.jsonc", "Exported config.jsonc")
                else tr("写入文件失败：${written.exceptionOrNull()?.message}", "Write failed"),
            )
        }
    }

    val importLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            val readResult = withContext(Dispatchers.IO) {
                runCatching {
                    context.contentResolver.openInputStream(uri)?.bufferedReader()?.use { it.readText() }
                        ?: error("无法读取配置文件")
                }
            }
            val content = readResult.getOrNull()
            if (content == null) {
                onMessage(tr("读取文件失败：${readResult.exceptionOrNull()?.message}", "Read failed"))
                return@launch
            }
            val validated = ManisServiceClient.validatePortableConfig(content)
            val result = validated.data
            if (result != null && result.valid) {
                pendingImportContent = content
                pendingImportValidation = result
            } else {
                onMessage(result?.errors?.firstOrNull() ?: validated.errorMessage ?: tr("配置文件校验失败", "Config validation failed"))
            }
        }
    }

    val activeExit = remember(RuntimeState.snapshot, snap.globalTarget) {
        displayProxyName(
            RuntimeState.snapshot?.groups
                ?.firstOrNull { it.name == MANIS_GLOBAL_GROUP_NAME }
                ?.now ?: snap.globalTarget,
        )
    }

    val sourcesSummary = when {
        snap.config.subscriptions.isEmpty() && snap.config.singleNodes.isEmpty() -> tr("未添加", "None")
        else -> tr(
            "${snap.config.subscriptions.size} 订阅 · ${snap.config.singleNodes.size} 节点",
            "${snap.config.subscriptions.size} subs · ${snap.config.singleNodes.size} nodes",
        )
    }

    val kernelVersion = RuntimeState.snapshot?.version?.ifBlank { null } ?: snap.status.coreVersion
    val runtimeSummary = if (kernelVersion != null) {
        "${modeLabel(mode)} · $kernelVersion"
    } else {
        "${modeLabel(mode)}分流"
    }

    val (updateLabel, updateTone) = updateSummary(updateState, colors)

    Column(Modifier.fillMaxSize()) {
        SettingsTopBar(title = SettingsPage.Root.title)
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
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                item(key = "hero") {
                    SettingsStatusHero(
                        connected = connected,
                        hasSources = hasSources,
                        mode = mode,
                        activeExit = activeExit,
                        enabledSubs = enabledSubs,
                        enabledNodes = enabledNodes,
                        tailscaleEnabled = tailscaleEnabled,
                        onAction = {
                            if (!hasSources && !connected) {
                                onOpenPage(SettingsPage.ProxySources)
                            } else {
                                onToggleConnection()
                            }
                        },
                    )
                }

                item(key = "portable-config") {
                    SettingsGroup(
                        header = tr("配置导入与导出 (config.jsonc)", "Portable Config (config.jsonc)"),
                        footer = tr(
                            "与 Linux / macOS 100% 互通；导入前自动干跑校验并保留本地设备状态。",
                            "100% compatible with Linux & macOS; dry-run validated before applying.",
                        ),
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = ManisDimens.spaceLg, vertical = 12.dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            ManisButton(
                                tr("导入配置", "Import File"),
                                primary = true,
                                modifier = Modifier.weight(1f),
                                onClick = { importLauncher.launch(arrayOf("*/*")) },
                            )
                            ManisButton(
                                tr("导出配置", "Export File"),
                                modifier = Modifier.weight(1f),
                                onClick = { exportLauncher.launch("config.jsonc") },
                            )
                        }
                        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                        SettingsEntryRow(
                            iconRes = R.drawable.ic_backup,
                            title = tr("JSONC 编辑器与剪贴板导入", "JSONC Editor & Paste Import"),
                            value = "manis-config-v2",
                            onClick = { onOpenPage(SettingsPage.ConfigEditor) },
                        )
                    }
                }

                item(key = "network") {
                    val remoteSummary = if (snap.rules.remoteSources.isEmpty()) {
                        tr("未添加", "None")
                    } else {
                        val enabledCount = snap.rules.remoteSources.count { it.enabled }
                        tr("$enabledCount / ${snap.rules.remoteSources.size} 启用", "$enabledCount / ${snap.rules.remoteSources.size} active")
                    }
                    SettingsGroup(
                        header = tr("代理与网络", "Proxy & Network"),
                        footer = tr(
                            "节点域名 DoH 已整合到各订阅设置内；分流规则优先级请在「分流」页拖拽调整。",
                            "Node DoH is configured per subscription; drag rule priority in the Rules tab.",
                        ),
                    ) {
                        SettingsEntryRow(
                            iconRes = R.drawable.ic_layers,
                            title = tr("订阅与节点", "Subscriptions & Nodes"),
                            value = sourcesSummary,
                            onClick = { onOpenPage(SettingsPage.ProxySources) },
                        )
                        SettingsInsetDivider()
                        SettingsEntryRow(
                            iconRes = R.drawable.ic_map,
                            title = tr("远程规则集", "Remote Rule Sources"),
                            value = remoteSummary,
                            onClick = { onOpenPage(SettingsPage.RemoteRules) },
                        )
                        SettingsInsetDivider()
                        SettingsEntryRow(
                            iconRes = R.drawable.ic_sliders,
                            title = tr("路由与内核", "Routing & Core"),
                            value = runtimeSummary,
                            onClick = { onOpenPage(SettingsPage.Runtime) },
                        )
                        SettingsInsetDivider()
                        SettingsEntryRow(
                            iconRes = R.drawable.ic_apps,
                            title = tr("分应用代理", "Per-App Proxy"),
                            value = perAppSummaryLabel(perAppConfig.mode, perAppConfig.activeCount),
                            valueColor = if (perAppConfig.mode != dev.manis.app.data.PerAppVpnMode.All) {
                                colors.actionPrimary
                            } else {
                                colors.textTertiary
                            },
                            onClick = { onOpenModal(SettingsModal.PerApp) },
                        )
                        SettingsInsetDivider()
                        val tailscaleSummary = when {
                            !snap.config.tailscale.enabled -> tr("未启用", "Off")
                            snap.config.tailscale.subnetCidrs.isEmpty() -> tr("已启用", "On")
                            else -> tr(
                                "已启用 · ${snap.config.tailscale.subnetCidrs.size} 个子网",
                                "On · ${snap.config.tailscale.subnetCidrs.size} subnets",
                            )
                        }
                        SettingsEntryRow(
                            iconRes = R.drawable.ic_layers,
                            title = tr("Tailscale 内网", "Tailscale"),
                            value = tailscaleSummary,
                            valueColor = if (snap.config.tailscale.enabled) colors.statusSuccess else colors.textTertiary,
                            onClick = { onOpenPage(SettingsPage.Tailscale) },
                        )
                    }
                }

                item(key = "preferences") {
                    SettingsGroup(header = tr("外观与偏好", "Appearance & Preferences")) {
                        SettingsEntryRow(
                            iconRes = R.drawable.ic_palette,
                            title = tr("外观", "Appearance"),
                            value = appearanceLabel(UiPrefs.dark.value),
                            onClick = { onOpenModal(SettingsModal.Appearance) },
                        )
                        SettingsInsetDivider()
                        SettingsEntryRow(
                            iconRes = R.drawable.ic_language,
                            title = tr("语言", "Language"),
                            value = languageDisplayLabel(UiPrefs.language.value),
                            onClick = { onOpenModal(SettingsModal.Language) },
                        )
                    }
                }

                item(key = "data") {
                    SettingsGroup(header = tr("诊断与日志", "Diagnostics & Logs")) {
                        SettingsEntryRow(
                            iconRes = R.drawable.ic_diagnostics,
                            title = tr("诊断中心与日志", "Diagnostics & Logs"),
                            onClick = onOpenLogs,
                        )
                    }
                }

                item(key = "about") {
                    SettingsGroup(header = tr("关于", "About")) {
                        SettingsEntryRow(
                            iconRes = R.drawable.ic_download,
                            title = tr("应用更新", "App Updates"),
                            value = updateLabel,
                            valueColor = updateTone,
                            onClick = { onOpenPage(SettingsPage.Updates) },
                        )
                        SettingsInsetDivider()
                        SettingsEntryRow(
                            iconRes = R.drawable.ic_info,
                            title = tr("关于 Manis", "About Manis"),
                            value = currentVersion,
                            onClick = { onOpenModal(SettingsModal.About) },
                        )
                    }
                }
            }
        }
    }

    val previewValidation = pendingImportValidation
    val previewContent = pendingImportContent
    if (previewValidation != null && previewContent != null) {
        ManisDialog(
            title = tr("确认导入便携配置", "Confirm Portable Config Import"),
            subtitle = tr("manis-config-v2 校验通过，导入前将自动备份当前配置", "manis-config-v2 validated; current config will be backed up automatically"),
            onDismiss = {
                if (!importing) {
                    pendingImportValidation = null
                    pendingImportContent = null
                }
            },
            actions = {
                Spacer(Modifier.weight(1f))
                ManisButton(tr("取消", "Cancel"), enabled = !importing) {
                    pendingImportValidation = null
                    pendingImportContent = null
                }
                ManisButton(
                    if (importing) tr("导入中…", "Importing…") else tr("确认导入", "Import"),
                    primary = true,
                    enabled = !importing,
                ) {
                    importing = true
                    scope.launch {
                        val res = ManisServiceClient.importPortableConfig(previewContent)
                        if (res.ok) {
                            ManisServiceClient.refreshAllEnabledSubscriptions()
                            ManisServiceClient.refreshRemoteRuleSources()
                            reloadVpnIfActive(context)
                            onMessage(tr("config.jsonc 导入成功并已生效", "config.jsonc imported and applied"))
                        } else {
                            onMessage(res.errorMessage ?: tr("导入失败", "Import failed"))
                        }
                        importing = false
                        pendingImportValidation = null
                        pendingImportContent = null
                    }
                }
            },
        ) {
            ManisMeta(previewValidation.summary)
            ManisMeta(
                tr(
                    "导入仅替换便携配置（订阅、单节点、策略组与分流规则），不会覆盖本机 Tailscale 密钥与分应用代理偏好。",
                    "Replaces portable proxy & routing config while preserving per-device Tailscale and Per-App VPN settings.",
                ),
            )
        }
    }
}

/** Top status hero card modeled after calm inset settings hubs. */
@Composable
private fun SettingsStatusHero(
    connected: Boolean,
    hasSources: Boolean,
    mode: String,
    activeExit: String?,
    enabledSubs: Int,
    enabledNodes: Int,
    tailscaleEnabled: Boolean,
    onAction: () -> Unit,
) {
    val colors = LocalManisColors.current
    val dark = colors.surfaceBase.luminance() < 0.5f
    val badgeBg = when {
        connected && dark -> colors.statusSuccessSoft
        connected -> colors.statusSuccess
        dark -> colors.actionSoft
        else -> colors.actionPrimary
    }
    val badgeTint = when {
        connected && dark -> colors.statusSuccess
        connected -> colors.actionOnPrimary
        dark -> colors.actionPrimary
        else -> colors.actionOnPrimary
    }
    val title = if (connected) "Manis 已连接" else "Manis 未连接"
    val subtitle = when {
        connected -> "${modeLabel(mode)}分流 · ${activeExit ?: "本机 VPN"}"
        enabledSubs == 0 && enabledNodes == 0 && tailscaleEnabled -> "Tailscale 内网已就绪"
        hasSources -> "$enabledSubs 个订阅 · $enabledNodes 个节点"
        else -> "添加订阅或节点后开启"
    }
    val actionLabel = when {
        connected -> "断开"
        hasSources -> "开启"
        else -> "去添加"
    }

    SettingsInsetCard {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = ManisDimens.spaceLg, vertical = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(46.dp)
                    .clip(RoundedCornerShape(13.dp))
                    .background(badgeBg),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    painter = painterResource(R.drawable.ic_power),
                    contentDescription = null,
                    modifier = Modifier.size(22.dp),
                    tint = badgeTint,
                )
            }
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                Text(
                    title,
                    style = ManisType.sectionTitle.copy(fontSize = 16.5.sp),
                    color = colors.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    subtitle,
                    style = ManisType.metadata.copy(fontSize = 13.sp),
                    color = colors.textTertiary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Box(
                modifier = Modifier
                    .height(40.dp)
                    .widthIn(min = 72.dp)
                    .clip(CircleShape)
                    .background(if (dark) colors.surfaceHigh else colors.surfaceLow)
                    .clickable(onClick = onAction)
                    .padding(horizontal = 16.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    actionLabel,
                    style = ManisType.label.copy(fontWeight = FontWeight.SemiBold),
                    color = colors.textPrimary,
                    maxLines = 1,
                )
            }
        }
    }
}

@Composable
private fun ProxySourcesSubpage(
    onBack: () -> Unit,
    onMessage: (String) -> Unit,
) {
    Column(Modifier.fillMaxSize()) {
        SettingsTopBar(
            title = SettingsPage.ProxySources.title,
            onBack = onBack,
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
            ) {
                item(key = "proxy-sources") {
                    ProxySourcesContent(onMessage = onMessage, showPendingBanner = false)
                }
            }
        }
    }
}

@Composable
private fun RuntimeSubpage(
    connected: Boolean,
    mode: String,
    onModeSelect: (String) -> Unit,
    onBack: () -> Unit,
    onMessage: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val snap by ManisServiceClient.snapshot.collectAsState()
    val abi = remember { android.os.Build.SUPPORTED_ABIS.firstOrNull() ?: "unknown" }

    Column(Modifier.fillMaxSize()) {
        SettingsTopBar(title = SettingsPage.Runtime.title, onBack = onBack)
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
                item(key = "routing-mode") {
                    SettingsGroup(header = "路由模式") {
                        SettingsChoiceRow(
                            title = "规则分流",
                            subtitle = "按规则匹配直连或代理（推荐）",
                            selected = mode != "global" && mode != "direct",
                            onClick = { onModeSelect("rule") },
                        )
                        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                        SettingsChoiceRow(
                            title = "全局代理",
                            subtitle = "所有流量经所选出口节点转发",
                            selected = mode == "global",
                            onClick = { onModeSelect("global") },
                        )
                        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                        SettingsChoiceRow(
                            title = "直连模式",
                            subtitle = "全部流量直接连接，不经过代理节点",
                            selected = mode == "direct",
                            onClick = { onModeSelect("direct") },
                        )
                    }
                }

                item(key = "kernel-info") {
                    SettingsGroup(
                        header = "运行状态",
                        footer = RuntimeState.summary.ifBlank { "开启代理后将在此展示内核运行摘要。" },
                    ) {
                        SettingsValueRow(
                            title = "连接状态",
                            trailing = {
                                ManisPill(
                                    if (connected) "已连接" else "未连接",
                                    if (connected) ManisTone.Success else ManisTone.Neutral,
                                )
                            },
                        )
                        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                        SettingsValueRow(
                            title = "内核版本",
                            value = RuntimeState.snapshot?.version?.ifBlank { "—" } ?: "—",
                        )
                        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                        SettingsValueRow(
                            title = "工作区",
                            value = "${snap.config.subscriptions.size} 订阅 · ${snap.config.singleNodes.size} 节点",
                        )
                        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                        SettingsValueRow(
                            title = "策略组",
                            value = "${snap.managedPolicies.size} 组",
                        )
                        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                        SettingsValueRow(
                            title = "设备 ABI",
                            value = abi,
                        )
                        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                        SettingsValueRow(
                            title = "数据目录",
                            value = "files/manis",
                        )
                    }
                }

                item(key = "reload") {
                    SettingsGroup(header = "操作") {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(min = 54.dp)
                                .clickable {
                                    applyWorkspace(context)
                                    onMessage("已重新载入配置")
                                }
                                .padding(horizontal = ManisDimens.spaceLg),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.Center,
                        ) {
                            Text(
                                "重新载入配置",
                                style = ManisType.body.copy(fontWeight = FontWeight.Medium),
                                color = colors.actionPrimary,
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun UpdatesSubpage(
    onBack: () -> Unit,
    onMessage: (String) -> Unit,
) {
    Column(Modifier.fillMaxSize()) {
        SettingsTopBar(title = SettingsPage.Updates.title, onBack = onBack)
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
            ) {
                item(key = "updates") {
                    UpdatesContent(onMessage = onMessage)
                }
            }
        }
    }
}

@Composable
private fun AppearanceSheet(onDismiss: () -> Unit) {
    val current = UiPrefs.dark.value
    SettingsBottomSheet(
        title = "外观",
        subtitle = "本地保存，重启后自动保持",
        onDismiss = onDismiss,
    ) {
        SettingsInsetCard {
            SettingsChoiceRow(
                title = "跟随系统",
                subtitle = "自动匹配系统浅色与深色模式",
                selected = current == null,
                onClick = {
                    UiPrefs.setDark(null)
                    onDismiss()
                },
            )
            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
            SettingsChoiceRow(
                title = "浅色",
                selected = current == false,
                onClick = {
                    UiPrefs.setDark(false)
                    onDismiss()
                },
            )
            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
            SettingsChoiceRow(
                title = "深色",
                selected = current == true,
                onClick = {
                    UiPrefs.setDark(true)
                    onDismiss()
                },
            )
        }
    }
}

@Composable
private fun LanguageSheet(onDismiss: () -> Unit) {
    val current = UiPrefs.language.value
    val scope = rememberCoroutineScope()
    fun pick(lang: String) {
        UiPrefs.setLanguage(lang)
        scope.launch { ManisServiceClient.setLanguage(lang) }
        onDismiss()
    }
    SettingsBottomSheet(
        title = tr("语言", "Language"),
        subtitle = tr("即时生效，重启后保持", "Applies immediately and persists across restarts"),
        onDismiss = onDismiss,
    ) {
        SettingsInsetCard {
            SettingsChoiceRow(
                title = tr("跟随系统", "System"),
                subtitle = tr("自动跟随 Android 系统语言", "Follow Android system language"),
                selected = current == "system",
                onClick = { pick("system") },
            )
            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
            SettingsChoiceRow(
                title = "简体中文",
                selected = current == "zh",
                onClick = { pick("zh") },
            )
            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
            SettingsChoiceRow(
                title = "English",
                selected = current == "en",
                onClick = { pick("en") },
            )
        }
    }
}

@Composable
private fun AboutSheet(
    onDismiss: () -> Unit,
    onMessage: (String) -> Unit,
) {
    SettingsBottomSheet(
        title = "关于 Manis",
        onDismiss = onDismiss,
    ) {
        AboutSheetContent(onMessage = onMessage)
    }
}

/**
 * Centered top bar used by the settings root and its drill-down subpages.
 */
@Composable
internal fun SettingsTopBar(
    title: String,
    onBack: (() -> Unit)? = null,
    trailing: @Composable RowScope.() -> Unit = {},
) {
    val colors = LocalManisColors.current
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(52.dp)
            .padding(horizontal = ManisDimens.spaceSm),
    ) {
        if (onBack != null) {
            Box(
                modifier = Modifier
                    .align(Alignment.CenterStart)
                    .size(ManisDimens.minTouch)
                    .clip(CircleShape)
                    .clickable(onClick = onBack),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = Icons.AutoMirrored.Filled.ArrowBack,
                    contentDescription = "返回",
                    modifier = Modifier.size(22.dp),
                    tint = colors.textPrimary,
                )
            }
        }
        Text(
            title,
            modifier = Modifier
                .align(Alignment.Center)
                .padding(horizontal = 56.dp),
            style = ManisType.sectionTitle.copy(fontSize = 18.sp, fontWeight = FontWeight.SemiBold),
            color = colors.textPrimary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Row(
            modifier = Modifier
                .align(Alignment.CenterEnd)
                .padding(end = ManisDimens.spaceSm),
            verticalAlignment = Alignment.CenterVertically,
            content = trailing,
        )
    }
}

/**
 * A calm inset card: crisp elevated white floating on alabaster in light mode without heavy
 * borders, and an elevated dark surface with a hairline outline in dark mode.
 */
@Composable
internal fun SettingsInsetCard(
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = LocalManisColors.current
    val dark = colors.surfaceBase.luminance() < 0.5f
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(18.dp),
        color = colors.surfaceElevated,
        border = if (dark) BorderStroke(0.5.dp, colors.outlineSubtle) else null,
    ) {
        Column(
            modifier = Modifier.fillMaxWidth(),
            content = content,
        )
    }
}

/**
 * Grouped settings block: optional muted header outside the card, clean rounded card body, and
 * optional muted explanatory footer outside the card.
 */
@Composable
internal fun SettingsGroup(
    header: String? = null,
    footer: String? = null,
    headerAction: (@Composable RowScope.() -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = LocalManisColors.current
    Column(Modifier.fillMaxWidth()) {
        if (header != null || headerAction != null) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 12.dp, end = 4.dp, bottom = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (header != null) {
                    Text(
                        header,
                        modifier = Modifier.weight(1f),
                        style = ManisType.metadata.copy(
                            fontSize = 13.sp,
                            fontWeight = FontWeight.Medium,
                        ),
                        color = colors.textTertiary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                } else {
                    Spacer(Modifier.weight(1f))
                }
                headerAction?.invoke(this)
            }
        }
        SettingsInsetCard(content = content)
        if (footer != null) {
            Text(
                footer,
                modifier = Modifier.padding(start = 12.dp, end = 12.dp, top = 8.dp),
                style = ManisType.metadata.copy(fontSize = 12.5.sp, lineHeight = 18.sp),
                color = colors.textTertiary,
            )
        }
    }
}

@Composable
internal fun SettingsInsetDivider(startIndent: Dp = 60.dp) {
    val colors = LocalManisColors.current
    HorizontalDivider(
        modifier = Modifier.padding(start = startIndent, end = ManisDimens.spaceLg),
        thickness = 0.5.dp,
        color = colors.outlineSubtle.copy(alpha = 0.75f),
    )
}

/**
 * A single-line navigation row inside a [SettingsGroup]: uniform 32dp rounded-square brand icon
 * badge on the left, title, optional right summary value, and subtle disclosure chevron.
 */
@Composable
private fun SettingsEntryRow(
    @DrawableRes iconRes: Int,
    title: String,
    value: String? = null,
    valueColor: Color? = null,
    onClick: (() -> Unit)?,
) {
    val colors = LocalManisColors.current
    val dark = colors.surfaceBase.luminance() < 0.5f
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(horizontal = ManisDimens.spaceLg, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(
            modifier = Modifier
                .size(32.dp)
                .clip(RoundedCornerShape(9.dp))
                .background(if (dark) colors.actionSoft else colors.actionPrimary),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                painter = painterResource(iconRes),
                contentDescription = null,
                modifier = Modifier.size(17.dp),
                tint = if (dark) colors.actionPrimary else colors.actionOnPrimary,
            )
        }
        Text(
            title,
            modifier = Modifier.weight(1f),
            style = ManisType.body.copy(fontSize = 15.5.sp, fontWeight = FontWeight.Normal),
            color = colors.textPrimary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (!value.isNullOrBlank()) {
            Text(
                value,
                modifier = Modifier.widthIn(max = 160.dp),
                style = ManisType.body.copy(fontSize = 14.sp),
                color = valueColor ?: colors.textTertiary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (onClick != null) {
            Icon(
                painter = painterResource(R.drawable.ic_chevron_right),
                contentDescription = null,
                modifier = Modifier.size(16.dp),
                tint = colors.textTertiary.copy(alpha = 0.6f),
            )
        }
    }
}

/** Key-value detail row used inside settings subpages (runtime info, updates, about). */
@Composable
internal fun SettingsValueRow(
    title: String,
    value: String? = null,
    valueColor: Color? = null,
    trailing: (@Composable () -> Unit)? = null,
) {
    val colors = LocalManisColors.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .padding(horizontal = ManisDimens.spaceLg, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
    ) {
        Text(
            title,
            modifier = Modifier.weight(1f),
            style = ManisType.body.copy(fontSize = 15.sp),
            color = colors.textPrimary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (value != null) {
            Text(
                value,
                style = ManisType.data,
                color = valueColor ?: colors.textSecondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        trailing?.invoke()
    }
}

/** Single-select radio row with checkmark used in sheets and subpages. */
@Composable
internal fun SettingsChoiceRow(
    title: String,
    selected: Boolean,
    subtitle: String? = null,
    onClick: () -> Unit,
) {
    val colors = LocalManisColors.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 54.dp)
            .clickable(onClick = onClick)
            .padding(horizontal = ManisDimens.spaceLg, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
    ) {
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                title,
                style = ManisType.body.copy(
                    fontSize = 15.sp,
                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                ),
                color = if (selected) colors.actionPrimary else colors.textPrimary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (subtitle != null) {
                ManisMeta(subtitle, maxLines = 2)
            }
        }
        if (selected) {
            Icon(
                painter = painterResource(R.drawable.ic_check),
                contentDescription = "已选中",
                modifier = Modifier.size(18.dp),
                tint = colors.actionPrimary,
            )
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SettingsBottomSheet(
    title: String,
    subtitle: String? = null,
    onDismiss: () -> Unit,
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
        containerColor = colors.surfaceBase,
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
            modifier = Modifier
                .fillMaxWidth()
                .windowInsetsPadding(WindowInsets.navigationBars)
                .padding(
                    start = ManisDimens.spaceLg,
                    end = ManisDimens.spaceLg,
                    top = ManisDimens.spaceXs,
                    bottom = ManisDimens.spaceXl,
                ),
            verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .padding(start = ManisDimens.spaceXs),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    Text(
                        title,
                        style = ManisType.dialogTitle.copy(fontSize = 18.sp),
                        color = colors.textPrimary,
                    )
                    if (subtitle != null) {
                        ManisMeta(subtitle, maxLines = 2)
                    }
                }
                Box(
                    modifier = Modifier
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
            content()
        }
    }
}

private fun appearanceLabel(dark: Boolean?): String = when (dark) {
    true -> tr("深色", "Dark")
    false -> tr("浅色", "Light")
    null -> tr("跟随系统", "System")
}

private fun modeLabel(mode: String): String = when (mode) {
    "global" -> tr("全局", "Global")
    "direct" -> tr("直连", "Direct")
    else -> tr("规则", "Rule")
}

private fun updateSummary(state: UpdateState, colors: ManisColors): Pair<String, Color> = when (state) {
    UpdateState.Idle -> "" to colors.textTertiary
    UpdateState.Checking -> tr("检查中…", "Checking…") to colors.textTertiary
    UpdateState.UpToDate -> tr("已是最新", "Up to date") to colors.textTertiary
    is UpdateState.Available -> tr("新版本 ${state.update.version}", "Update ${state.update.version}") to colors.actionPrimary
    is UpdateState.Downloading -> tr("下载中 ${state.progress}%", "Downloading ${state.progress}%") to colors.actionPrimary
    is UpdateState.Ready -> tr("可安装", "Ready to install") to colors.statusSuccess
    is UpdateState.Failed -> tr("检查失败", "Check failed") to colors.statusError
}
