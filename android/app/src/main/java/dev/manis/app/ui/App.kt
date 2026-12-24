package dev.manis.app.ui

import android.app.Activity
import android.net.ConnectivityManager
import android.net.Network
import android.net.VpnService
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.manis.app.ManisVpnService
import dev.manis.app.core.ControllerApi
import dev.manis.app.core.CoreController
import dev.manis.app.core.ExitIpInfo
import dev.manis.app.core.ManisServiceClient
import dev.manis.app.core.Snapshot
import java.io.File
import dev.manis.app.data.RemoteRuleCache
import dev.manis.app.data.SubscriptionCache
import dev.manis.app.data.TrafficStore
import dev.manis.app.data.Workspace
import dev.manis.app.data.refreshIntervalSeconds
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

internal fun formatTraffic(bytes: Long): String = when {
    bytes >= 1024L * 1024L * 1024L -> "%.1f GB".format(bytes / (1024.0 * 1024.0 * 1024.0))
    bytes >= 1024L * 1024L -> "%.1f MB".format(bytes / (1024.0 * 1024.0))
    bytes >= 1024L -> "%.1f KB".format(bytes / 1024.0)
    else -> "$bytes B"
}

/** The word for a routing mode, shared by the connection page and the toast it reports with. */
internal fun routeModeLabel(mode: String): String = when (mode) {
    "global" -> tr("全局", "Global")
    "direct" -> tr("直连", "Direct")
    else -> tr("规则", "Rule")
}

/** Runtime state polled from the service and the controller. */
object RuntimeState {
    var active by mutableStateOf(false)
    var snapshot by mutableStateOf<Snapshot?>(null)
    var error by mutableStateOf<String?>(null)
    var summary by mutableStateOf("")
    var controllerError by mutableStateOf<String?>(null)
    var warnings by mutableStateOf(listOf<String>())
    var downloadTotal by mutableStateOf(0L)
    var uploadTotal by mutableStateOf(0L)
    var downloadRateBps by mutableStateOf(0L)
    var uploadRateBps by mutableStateOf(0L)
    /** Rolling throughput samples `(downloadBps, uploadBps)` for the Hero Cockpit sparkline. */
    var throughputHistory by mutableStateOf<List<Pair<Long, Long>>>(emptyList())
    /** How many connections the core is carrying right now; the hero telemetry strip prints it. */
    var connectionCount by mutableStateOf(0)
    var unreachable by mutableStateOf(false)
    var networkEpoch by mutableStateOf(0)
    var exitIp by mutableStateOf<ExitIpInfo?>(null)
    var probingExitIp by mutableStateOf(false)
}

@Composable
fun ManisApp() {
    val scope = rememberCoroutineScope()
    var toast by remember { mutableStateOf<String?>(null) }

    fun say(message: String) {
        toast = message
    }

    LaunchedEffect(toast) {
        if (toast != null) {
            delay(2_400)
            toast = null
        }
    }

    // Re-run the recovery probe when the phone changes networks: a node that timed out on Wi-Fi
    // may be reachable over cellular.
    val context = LocalContext.current
    DisposableEffect(Unit) {
        val manager = context.getSystemService(ConnectivityManager::class.java)
        val callback = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                RuntimeState.networkEpoch += 1
            }

            override fun onLost(network: Network) {
                RuntimeState.networkEpoch += 1
            }
        }
        manager?.registerDefaultNetworkCallback(callback)
        onDispose { manager?.unregisterNetworkCallback(callback) }
    }

    LaunchedEffect(Unit) {
        var autoFixDone = false
        var pendingAttempt: String? = null
        var epoch = RuntimeState.networkEpoch
        var ticks = 0
        while (true) {
            ticks += 1
            RuntimeState.active = ManisVpnService.active
            RuntimeState.error = ManisVpnService.lastError ?: CoreController.lastError
            RuntimeState.summary = CoreController.summary
            RuntimeState.warnings = CoreController.warnings
            if (RuntimeState.active) {
                ControllerApi.configure(CoreController.secret)
                runCatching { ControllerApi.snapshot() }
                    .onSuccess {
                        RuntimeState.snapshot = it
                        RuntimeState.controllerError = null
                    }
                    .onFailure {
                        RuntimeState.controllerError = it.message
                        android.util.Log.w("Manis", "controller snapshot failed", it)
                    }
            } else {
                RuntimeState.snapshot = null
                RuntimeState.unreachable = false
                RuntimeState.downloadTotal = 0
                RuntimeState.uploadTotal = 0
                RuntimeState.downloadRateBps = 0
                RuntimeState.uploadRateBps = 0
                RuntimeState.throughputHistory = emptyList()
                RuntimeState.connectionCount = 0
                RuntimeState.exitIp = null
                RuntimeState.probingExitIp = false
                TrafficStore.resetSession()
                autoFixDone = false
            }
            if (RuntimeState.active && ticks % 2 == 0) {
                runCatching { ControllerApi.connections() }.onSuccess { traffic ->
                    val prevDown = RuntimeState.downloadTotal
                    val prevUp = RuntimeState.uploadTotal
                    val deltaDown = if (prevDown > 0L) (traffic.downloadTotal - prevDown).coerceAtLeast(0L) else 0L
                    val deltaUp = if (prevUp > 0L) (traffic.uploadTotal - prevUp).coerceAtLeast(0L) else 0L
                    val downRate = deltaDown / 3L
                    val upRate = deltaUp / 3L
                    RuntimeState.downloadTotal = traffic.downloadTotal
                    RuntimeState.uploadTotal = traffic.uploadTotal
                    RuntimeState.downloadRateBps = downRate
                    RuntimeState.uploadRateBps = upRate
                    RuntimeState.throughputHistory =
                        (RuntimeState.throughputHistory + (downRate to upRate)).takeLast(28)
                    RuntimeState.connectionCount = traffic.connections.size
                    TrafficStore.record(traffic)
                }
                if (ticks % 4 == 0) {
                    val coreLog = File(ManisServiceClient.mihomoDir(context), "core.log").absolutePath
                    runCatching { ManisServiceClient.syncLiveRuntime(coreLog) }
                }
            }
            if (epoch != RuntimeState.networkEpoch) {
                epoch = RuntimeState.networkEpoch
                autoFixDone = false
            }
            val pendingNode = Workspace.config.value.pendingNode
            if (RuntimeState.active && pendingNode != null && pendingNode != pendingAttempt) {
                pendingAttempt = pendingNode
                scope.launch {
                    ControllerApi.configure(CoreController.secret)
                    val snap = runCatching { ControllerApi.snapshot() }.getOrNull()
                    val group = snap?.groups?.firstOrNull { pendingNode in it.all }
                    if (group != null &&
                        runCatching {
                            ControllerApi.select(group.name, pendingNode)
                            val global = snap.groups.firstOrNull {
                                it.name == "__MANIS_GLOBAL__" && pendingNode in it.all
                            }
                            if (global != null && global.name != group.name) {
                                runCatching { ControllerApi.select(global.name, pendingNode) }
                            }
                        }.isSuccess
                    ) {
                        Workspace.setPendingNode(null)
                        pendingAttempt = null
                    }
                }
            }
            if (!RuntimeState.active) pendingAttempt = null
            if (RuntimeState.active && !autoFixDone) {
                autoFixDone = true
                scope.launch {
                    ControllerApi.configure(CoreController.secret)
                    for (attempt in 0 until 6) {
                        delay(3_000)
                        val snapshot = runCatching { ControllerApi.snapshot() }.getOrNull()
                            ?: continue
                        val group = snapshot.groups
                            .firstOrNull { it.name == "__MANIS_GLOBAL__" }
                            ?: continue
                        val node = group.now ?: continue
                        if (group.all.size < 2) continue
                        if (runCatching { ControllerApi.testNode(node) }.getOrNull() != null) {
                            return@launch
                        }
                        val delays = runCatching { ControllerApi.testGroup(group.name) }
                            .onFailure { error ->
                                android.util.Log.w("Manis", "group health check failed", error)
                            }
                            .getOrElse { emptyMap() }
                        val best = delays.minByOrNull { it.value }
                        if (best == null) {
                            RuntimeState.unreachable = true
                            say("所有节点都连不上：手机网络到订阅节点的链路超时")
                            return@launch
                        }
                        runCatching { ControllerApi.select(group.name, best.key) }.onSuccess {
                            say("当前节点不可用，已切换到 ${best.key}")
                            runCatching { ControllerApi.snapshot() }
                                .onSuccess { RuntimeState.snapshot = it }
                        }
                        return@launch
                    }
                }
            }
            delay(1_500)
        }
    }

    var workspace by rememberSaveable { mutableStateOf(PrimaryWorkspace.Nodes) }
    val systemDark = isSystemInDarkTheme()
    val dark = UiPrefs.dark.value ?: systemDark
    val serviceSnapshot by ManisServiceClient.snapshot.collectAsState()
    val mode = serviceSnapshot.status.routingMode.ifBlank { "rule" }

    val permission = rememberLauncherForActivityResult(
        ActivityResultContracts.StartActivityForResult(),
    ) { result ->
        if (result.resultCode == Activity.RESULT_OK) startVpn(context) else say("已取消 VPN 授权")
    }

    fun toggleConnection() {
        if (RuntimeState.active) {
            stopVpn(context)
            return
        }
        if (!ManisServiceClient.hasRunnableSources(serviceSnapshot)) {
            say("先添加订阅、单节点或启用 Tailscale")
            workspace = PrimaryWorkspace.Configuration
            return
        }
        val prepare = VpnService.prepare(context)
        if (prepare != null) permission.launch(prepare) else startVpn(context)
    }

    fun selectMode(next: String) {
        if (next == mode) return
        scope.launch {
            val res = ManisServiceClient.setRoutingMode(next)
            if (!res.ok) {
                say(res.errorMessage ?: "切换路由模式失败")
                return@launch
            }
            if (RuntimeState.active) {
                runCatching { ControllerApi.setMode(next) }
                    .onSuccess {
                        say("路由模式：${routeModeLabel(next)}")
                        runCatching { ControllerApi.snapshot() }
                            .onSuccess { RuntimeState.snapshot = it }
                    }
                    .onFailure { error ->
                        android.util.Log.w("Manis", "mode switch to $next failed", error)
                        say("已保存路由模式，但内核切换失败")
                    }
            } else {
                say("路由模式：${routeModeLabel(next)}")
            }
        }
    }

    ManisShell(
        workspace = workspace,
        onWorkspace = { workspace = it },
        darkTheme = dark,
        onToggleTheme = { UiPrefs.setDark(!dark) },
    ) {
        Box(Modifier.fillMaxSize()) {
            Column(Modifier.fillMaxSize()) {
                if (workspace != PrimaryWorkspace.Nodes) {
                    StickyMiniConnectionBar(
                        connected = RuntimeState.active,
                        mode = mode,
                        downloadRateBps = RuntimeState.downloadRateBps,
                        uploadRateBps = RuntimeState.uploadRateBps,
                        onToggleConnection = ::toggleConnection,
                        onOpenNodes = { workspace = PrimaryWorkspace.Nodes },
                    )
                }
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    when (workspace) {
                        PrimaryWorkspace.Nodes -> NodesWorkspace(
                            connected = RuntimeState.active,
                            mode = mode,
                            darkTheme = dark,
                            onToggleTheme = { UiPrefs.setDark(!dark) },
                            onToggleConnection = ::toggleConnection,
                            onModeSelect = ::selectMode,
                            onMessage = ::say,
                            onOpenConfiguration = { workspace = PrimaryWorkspace.Configuration },
                        )
                        PrimaryWorkspace.RoutingRules -> RulesWorkspace(onMessage = ::say)
                        PrimaryWorkspace.Activity -> ActivityWorkspace(onMessage = ::say)
                        PrimaryWorkspace.Diagnostics -> DiagnosticsWorkspace(onMessage = ::say)
                        PrimaryWorkspace.Configuration -> ConfigurationWorkspace(
                            connected = RuntimeState.active,
                            mode = mode,
                            onToggleConnection = ::toggleConnection,
                            onModeSelect = ::selectMode,
                            onMessage = ::say,
                            onOpenLogs = { workspace = PrimaryWorkspace.Diagnostics },
                        )
                    }
                }
            }
            toast?.let { message ->
                // The phone bar is 64dp of chrome under the content, so the toast clears it. The
                // rail layouts have no bottom bar and only need the standard margin.
                val bottom = if (LocalSizeClass.current == SizeClass.Compact) {
                    ManisDimens.bottomNavigationHeight + ManisDimens.spaceSm
                } else {
                    ManisDimens.spaceLg
                }
                ManisToast(
                    message,
                    Modifier
                        .align(Alignment.BottomCenter)
                        .padding(
                            start = ManisDimens.spaceLg,
                            end = ManisDimens.spaceLg,
                            bottom = bottom,
                        ),
                )
            }
        }
    }
}

@Composable
private fun StickyMiniConnectionBar(
    connected: Boolean,
    mode: String,
    downloadRateBps: Long,
    uploadRateBps: Long,
    onToggleConnection: () -> Unit,
    onOpenNodes: () -> Unit,
) {
    val colors = LocalManisColors.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(colors.surfaceChrome),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(48.dp)
                .clickable(onClick = onOpenNodes)
                .padding(horizontal = ManisDimens.spaceLg),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
        ) {
            Box(
                modifier = Modifier
                    .size(8.dp)
                    .clip(CircleShape)
                    .background(if (connected) colors.statusSuccess else colors.textTertiary),
            )
            Text(
                if (connected) tr("已连接", "Connected") else tr("未连接", "Offline"),
                style = ManisType.label.copy(fontWeight = FontWeight.SemiBold),
                color = colors.textPrimary,
            )
            Box(
                modifier = Modifier
                    .clip(RoundedCornerShape(ManisDimens.radiusBadge))
                    .background(colors.actionSoft)
                    .padding(horizontal = 6.dp, vertical = 2.dp),
            ) {
                Text(
                    routeModeLabel(mode),
                    style = ManisType.metadata.copy(fontWeight = FontWeight.SemiBold),
                    color = colors.actionPrimary,
                )
            }
            Box(Modifier.weight(1f)) {
                if (connected) {
                    Text(
                        "↓ ${formatTraffic(downloadRateBps)}/s  ↑ ${formatTraffic(uploadRateBps)}/s",
                        style = ManisType.data,
                        color = colors.textSecondary,
                        maxLines = 1,
                    )
                }
            }
            Box(
                modifier = Modifier
                    .clip(RoundedCornerShape(ManisDimens.radiusControl))
                    .background(if (connected) colors.statusErrorSoft else colors.actionPrimary)
                    .clickable(onClick = onToggleConnection)
                    .padding(horizontal = 12.dp, vertical = 6.dp),
            ) {
                Text(
                    if (connected) tr("断开", "Stop") else tr("连接", "Connect"),
                    style = ManisType.metadata.copy(fontWeight = FontWeight.SemiBold),
                    color = if (connected) colors.statusError else colors.actionOnPrimary,
                )
            }
        }
        HorizontalDivider(thickness = 1.dp, color = colors.outlineSubtle)
    }
}
