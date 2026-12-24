package dev.manis.app.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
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
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.runtime.collectAsState
import dev.manis.app.core.ControllerApi
import dev.manis.app.core.CoreController
import dev.manis.app.core.ManisServiceClient
import dev.manis.app.core.TailscaleLogPhase
import dev.manis.app.core.TailscaleLogState
import dev.manis.app.data.DEFAULT_TAILSCALE_HOSTNAME
import dev.manis.app.data.MAX_TAILSCALE_SUBNETS
import dev.manis.app.data.TAILSCALE_IPV4_CIDR
import dev.manis.app.data.TAILSCALE_IPV6_CIDR
import dev.manis.app.data.TailscaleConfig
import dev.manis.app.data.isValidTailscaleAuthKey
import dev.manis.app.data.isValidTailscaleExitNode
import dev.manis.app.data.normalizeTailscaleCidr
import dev.manis.app.data.normalizeTailscaleControlUrl
import dev.manis.app.data.normalizeTailscaleHostname
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private const val TAILSCALE_ADMIN_KEYS_URL = "https://login.tailscale.com/admin/settings/keys"
private const val TAILSCALE_PROBE_MAX_ATTEMPTS = 24

/**
 * Built-in Tailscale outbound subpage aligned with Desktop Manis:
 * - Permanent top status header + instant enable/disable Switch
 * - Segmented Info / Settings modules
 * - Continuous backoff auto-polling (zero manual refresh required)
 * - Collapsible Advanced section (Exit Node, Custom Control URL / Headscale, Device Reset)
 */
@Composable
internal fun TailscaleSubpage(
    connected: Boolean,
    onBack: () -> Unit,
    onOpenLogs: () -> Unit,
    onMessage: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val serviceSnap by ManisServiceClient.snapshot.collectAsState()
    val ts = serviceSnap.config.tailscale
    val saved = remember(ts) {
        TailscaleConfig(
            enabled = ts.enabled,
            authKey = if (ts.hasAuthKey) "<configured>" else null,
            hostname = ts.hostname,
            controlUrl = ts.controlUrl,
            subnetCidrs = ts.subnetCidrs,
            exitNode = ts.exitNode,
        )
    }

    var activeTab by rememberSaveable {
        mutableIntStateOf(if (saved.enabled || !saved.authKey.isNullOrBlank()) 0 else 1)
    }
    var authKeyDraft by remember(saved) { mutableStateOf("") }
    var authKeyMasked by remember { mutableStateOf(true) }
    var hostnameDraft by remember(saved) { mutableStateOf(saved.hostname.orEmpty()) }
    var subnets by remember(saved) { mutableStateOf(saved.subnetCidrs) }
    var subnetInput by remember { mutableStateOf("") }
    var exitNodeDraft by remember(saved) { mutableStateOf(saved.exitNode.orEmpty()) }
    var controlUrlDraft by remember(saved) { mutableStateOf(saved.controlUrl.orEmpty()) }
    var advancedExpanded by rememberSaveable { mutableStateOf(false) }
    var formError by remember { mutableStateOf<String?>(null) }
    var firstSetupNotice by remember { mutableStateOf(false) }

    var probing by remember { mutableStateOf(false) }
    var assignedIp by remember { mutableStateOf<String?>(null) }
    var logState by remember { mutableStateOf(TailscaleLogState()) }
    var probeToken by remember { mutableIntStateOf(0) }
    var confirmingReset by remember { mutableStateOf(false) }
    var resetting by remember { mutableStateOf(false) }

    val hasSavedKey = !saved.authKey.isNullOrBlank()

    // Continuous backoff auto-polling until IP resolves or a terminal auth/error phase occurs.
    LaunchedEffect(connected, saved.enabled, saved.effectiveHostname, probeToken) {
        if (!saved.enabled || !connected) {
            probing = false
            assignedIp = null
            logState = TailscaleLogState()
            return@LaunchedEffect
        }
        probing = true
        assignedIp = null
        val host = saved.effectiveHostname
        for (attempt in 0 until TAILSCALE_PROBE_MAX_ATTEMPTS) {
            val waitMs = when (attempt) {
                0 -> 0L
                1 -> 1_000L
                2 -> 2_000L
                3 -> 3_000L
                else -> 5_000L
            }
            if (waitMs > 0L) delay(waitMs)
            val ip = ControllerApi.probeTailscaleIp(host)
            val state = withContext(Dispatchers.IO) { CoreController.readTailscaleLogState(context) }
            logState = state
            if (ip != null) {
                assignedIp = ip
                break
            }
            if (state.phase == TailscaleLogPhase.NeedsAuth || state.phase == TailscaleLogPhase.Error) {
                break
            }
        }
        probing = false
    }

    fun addSubnet() {
        val raw = subnetInput.trim()
        if (raw.isEmpty()) return
        val normalized = normalizeTailscaleCidr(raw)
        if (normalized == null) {
            formError = tr(
                "网段格式无效，请输入合法 CIDR（如 192.168.1.0/24）",
                "Invalid CIDR format (e.g. 192.168.1.0/24)",
            )
            return
        }
        if (normalized == TAILSCALE_IPV4_CIDR || normalized == TAILSCALE_IPV6_CIDR || normalized in subnets) {
            formError = tr("该子网已在列表中或已默认包含", "This subnet is already covered")
            return
        }
        if (subnets.size >= MAX_TAILSCALE_SUBNETS) {
            formError = tr(
                "最多支持 $MAX_TAILSCALE_SUBNETS 条内网子网",
                "Up to $MAX_TAILSCALE_SUBNETS subnets are supported",
            )
            return
        }
        subnets = subnets + normalized
        subnetInput = ""
        formError = null
        firstSetupNotice = false
    }

    fun saveAndApply() {
        formError = null
        firstSetupNotice = false
        val trimmedKey = authKeyDraft.trim()
        val resolvedKey = if (trimmedKey.isNotEmpty()) {
            if (!isValidTailscaleAuthKey(trimmedKey)) {
                formError = tr(
                    "Auth Key 不能包含空白或控制字符",
                    "Auth key contains invalid whitespace or control characters",
                )
                return
            }
            trimmedKey
        } else {
            saved.authKey
        }

        val trimmedHost = hostnameDraft.trim()
        val resolvedHost = if (trimmedHost.isEmpty()) {
            null
        } else {
            normalizeTailscaleHostname(trimmedHost) ?: run {
                formError = tr(
                    "设备名仅支持小写字母、数字与短横线（1–63 位，不能以 - 开头或结尾）",
                    "Hostname must be 1–63 lowercase letters, digits, or hyphens",
                )
                return
            }
        }

        val trimmedExit = exitNodeDraft.trim()
        val resolvedExit = if (trimmedExit.isEmpty()) {
            null
        } else if (!isValidTailscaleExitNode(trimmedExit)) {
            formError = tr("出口节点格式无效", "Invalid Exit Node value")
            return
        } else {
            trimmedExit
        }

        val trimmedControl = controlUrlDraft.trim()
        val resolvedControl = if (trimmedControl.isEmpty()) {
            null
        } else {
            normalizeTailscaleControlUrl(trimmedControl) ?: run {
                formError = tr(
                    "自定义登录服务器须为有效的 https:// 或 http:// 地址",
                    "Control URL must start with https:// or http:// and include a valid host",
                )
                return
            }
        }

        val pendingSubnet = subnetInput.trim()
        val finalSubnets = if (pendingSubnet.isNotEmpty()) {
            val normalized = normalizeTailscaleCidr(pendingSubnet) ?: run {
                formError = tr(
                    "网段格式无效，请输入合法 CIDR（如 192.168.1.0/24）",
                    "Invalid CIDR format (e.g. 192.168.1.0/24)",
                )
                return
            }
            if (normalized == TAILSCALE_IPV4_CIDR || normalized == TAILSCALE_IPV6_CIDR || normalized in subnets) {
                subnets
            } else if (subnets.size >= MAX_TAILSCALE_SUBNETS) {
                formError = tr(
                    "最多支持 $MAX_TAILSCALE_SUBNETS 条内网子网",
                    "Up to $MAX_TAILSCALE_SUBNETS subnets are supported",
                )
                return
            } else {
                subnets + normalized
            }
        } else {
            subnets
        }

        val nextAuthKey = authKeyDraft.trim().takeIf { it.isNotEmpty() }
        scope.launch {
            val res = ManisServiceClient.setTailscale(
                enabled = true,
                authKey = nextAuthKey,
                hostname = resolvedHost,
                controlUrl = resolvedControl ?: "",
                exitNode = resolvedExit ?: "",
                subnetCidrs = finalSubnets,
            )
            if (res.ok) {
                reloadVpnIfActive(context)
                authKeyDraft = ""
                subnetInput = ""
                activeTab = 0
                probeToken += 1
                onMessage(tr("Tailscale 配置已保存并应用", "Tailscale settings saved and applied"))
            } else {
                formError = res.errorMessage ?: tr("保存 Tailscale 配置失败", "Failed to save Tailscale settings")
            }
        }
    }

    fun toggleEnabled(nextEnabled: Boolean) {
        formError = null
        if (nextEnabled) {
            val typedKey = authKeyDraft.trim().isNotEmpty()
            if (!ts.hasAuthKey && saved.isEmptyDefault && !typedKey) {
                activeTab = 1
                firstSetupNotice = true
                return
            }
            if (typedKey) {
                saveAndApply()
                return
            }
        }
        firstSetupNotice = false
        scope.launch {
            val res = ManisServiceClient.setTailscale(
                enabled = nextEnabled,
                hostname = saved.hostname,
                controlUrl = saved.controlUrl,
                exitNode = saved.exitNode,
                subnetCidrs = saved.subnetCidrs,
            )
            if (res.ok) {
                reloadVpnIfActive(context)
                if (nextEnabled) {
                    activeTab = 0
                    probeToken += 1
                    onMessage(tr("已开启内置 Tailscale", "Built-in Tailscale enabled"))
                } else {
                    assignedIp = null
                    logState = TailscaleLogState()
                    onMessage(tr("已关闭内置 Tailscale", "Built-in Tailscale disabled"))
                }
            } else {
                onMessage(res.errorMessage ?: tr("切换 Tailscale 状态失败", "Failed to toggle Tailscale"))
            }
        }
    }

    val isDirty = authKeyDraft.isNotBlank() ||
        subnetInput.isNotBlank() ||
        hostnameDraft.trim().lowercase() != saved.hostname.orEmpty() ||
        exitNodeDraft.trim() != saved.exitNode.orEmpty() ||
        controlUrlDraft.trim().trimEnd('/') != saved.controlUrl.orEmpty() ||
        subnets != saved.subnetCidrs

    val statusBadge = when {
        !saved.enabled -> tr("未启用", "Off") to colors.textTertiary
        !connected -> tr("待连接 VPN", "Waiting for VPN") to colors.textTertiary
        logState.phase == TailscaleLogPhase.NeedsAuth -> tr("需要认证", "Needs auth") to colors.statusWarning
        logState.phase == TailscaleLogPhase.Error -> tr("异常", "Error") to colors.statusError
        assignedIp != null || logState.phase == TailscaleLogPhase.Connected ->
            tr("已连接", "Connected") to colors.statusSuccess
        else -> tr("连接中…", "Connecting…") to colors.actionPrimary
    }

    Column(Modifier.fillMaxSize().background(colors.surfaceBase)) {
        SettingsTopBar(
            title = tr("Tailscale", "Tailscale"),
            onBack = onBack,
        )
        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(
                start = ManisDimens.spaceLg,
                end = ManisDimens.spaceLg,
                top = ManisDimens.spaceMd,
                bottom = ManisDimens.spaceXl * 2,
            ),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            // Permanent top header with live status pill and instant Switch
            item(key = "tailscale-header") {
                SettingsInsetCard {
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .padding(ManisDimens.spaceLg),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Row(
                            Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Column(
                                Modifier.weight(1f),
                                verticalArrangement = Arrangement.spacedBy(4.dp),
                            ) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Text(
                                        tr("Tailscale 内网", "Tailscale"),
                                        style = ManisType.label.copy(fontWeight = FontWeight.SemiBold),
                                        color = colors.textPrimary,
                                    )
                                    Row(
                                        modifier = Modifier
                                            .clip(CircleShape)
                                            .background(statusBadge.second.copy(alpha = 0.14f))
                                            .padding(horizontal = 8.dp, vertical = 2.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(5.dp),
                                    ) {
                                        Box(
                                            Modifier
                                                .size(6.dp)
                                                .clip(CircleShape)
                                                .background(statusBadge.second),
                                        )
                                        Text(
                                            statusBadge.first,
                                            style = ManisType.metadata.copy(fontWeight = FontWeight.Medium),
                                            color = statusBadge.second,
                                        )
                                    }
                                }
                                ManisMeta(
                                    tr(
                                        "在内核内部直连 Tailscale 内网，不影响全局代理与国内直连。",
                                        "Connects directly to your Tailnet inside Mihomo without affecting proxy rules.",
                                    ),
                                )
                            }
                            Switch(
                                checked = saved.enabled,
                                onCheckedChange = ::toggleEnabled,
                            )
                        }
                        ManisSegmented(
                            options = listOf(tr("信息", "Info"), tr("设置", "Settings")),
                            selectedIndex = activeTab,
                            onSelect = { idx ->
                                activeTab = idx
                                formError = null
                                if (idx == 0 && saved.enabled && connected && assignedIp == null && !probing) {
                                    probeToken += 1
                                }
                            },
                        )
                    }
                }
            }

            if (activeTab == 0) {
                // Info module
                item(key = "tailscale-info") {
                    SettingsInsetCard {
                        Column(
                            Modifier
                                .fillMaxWidth()
                                .padding(ManisDimens.spaceLg),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            // Local IP
                            Row(
                                Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                    ManisMeta(tr("本机 IP", "This device IP"))
                                    Text(
                                        text = assignedIp ?: if (saved.enabled && connected) {
                                            tr("正在自动获取本机 IP…", "Waiting for Tailscale IP…")
                                        } else {
                                            tr("尚未连接", "Not connected")
                                        },
                                        style = if (assignedIp != null) {
                                            ManisType.data.copy(fontWeight = FontWeight.SemiBold)
                                        } else {
                                            ManisType.body
                                        },
                                        color = if (assignedIp != null) colors.textPrimary else colors.textTertiary,
                                    )
                                }
                                if (assignedIp != null) {
                                    SmallChipAction(
                                        label = tr("复制", "Copy"),
                                        danger = false,
                                        onClick = {
                                            val cm = context.getSystemService(ClipboardManager::class.java)
                                            cm?.setPrimaryClip(ClipData.newPlainText("Tailscale IP", assignedIp))
                                            onMessage(tr("已复制 Tailscale IP", "Tailscale IP copied"))
                                        },
                                    )
                                }
                            }
                            SettingsInsetDivider(startIndent = 0.dp)
                            // Hostname
                            Row(
                                Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                ManisMeta(tr("设备名称", "Device name"))
                                Text(
                                    saved.effectiveHostname,
                                    style = ManisType.data,
                                    color = colors.textPrimary,
                                )
                            }
                            SettingsInsetDivider(startIndent = 0.dp)
                            // Active routes
                            Column(
                                Modifier.fillMaxWidth(),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                ManisMeta(tr("生效分流", "Active routes"))
                                Text(
                                    tr(
                                        "$TAILSCALE_IPV4_CIDR · $TAILSCALE_IPV6_CIDR · 本组网 *.ts.net",
                                        "$TAILSCALE_IPV4_CIDR · $TAILSCALE_IPV6_CIDR · tailnet *.ts.net",
                                    ),
                                    style = ManisType.data,
                                    color = colors.textSecondary,
                                )
                                if (saved.subnetCidrs.isNotEmpty()) {
                                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                        saved.subnetCidrs.forEach { cidr ->
                                            Text(
                                                cidr,
                                                style = ManisType.data,
                                                color = colors.actionPrimary,
                                            )
                                        }
                                    }
                                }
                            }
                            SettingsInsetDivider(startIndent = 0.dp)
                            // Exit Node
                            Row(
                                Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                ManisMeta(tr("出口节点", "Exit Node"))
                                Text(
                                    saved.exitNode ?: tr("未启用", "Not used"),
                                    style = if (saved.exitNode != null) ManisType.data else ManisType.body,
                                    color = if (saved.exitNode != null) colors.textPrimary else colors.textTertiary,
                                )
                            }
                            if (!saved.controlUrl.isNullOrBlank()) {
                                SettingsInsetDivider(startIndent = 0.dp)
                                Row(
                                    Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    ManisMeta(tr("登录服务器", "Control URL"))
                                    Text(
                                        saved.controlUrl,
                                        style = ManisType.data,
                                        color = colors.textPrimary,
                                    )
                                }
                            }
                            val detail = logState.detail
                            if (!detail.isNullOrBlank()) {
                                SettingsInsetDivider(startIndent = 0.dp)
                                Row(
                                    Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Text(
                                        detail,
                                        modifier = Modifier.weight(1f),
                                        style = ManisType.metadata,
                                        color = if (logState.phase == TailscaleLogPhase.Error) {
                                            colors.statusError
                                        } else {
                                            colors.statusWarning
                                        },
                                    )
                                    SmallChipAction(
                                        label = tr("前往设置", "Settings"),
                                        danger = false,
                                        onClick = { activeTab = 1 },
                                    )
                                }
                            }
                            SettingsInsetDivider(startIndent = 0.dp)
                            Row(
                                Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                SmallChipAction(
                                    label = tr("查看内核日志", "View Logs"),
                                    danger = false,
                                    onClick = onOpenLogs,
                                )
                                if (probing) {
                                    Spacer(Modifier.weight(1f))
                                    ManisMeta(tr("自动检测状态中…", "Checking status…"))
                                }
                            }
                        }
                    }
                }
            } else {
                // Settings module
                item(key = "tailscale-auth") {
                    SettingsGroup(
                        header = tr("基础认证", "Authentication"),
                        footer = tr(
                            "前往 Tailscale Admin Console → Settings → Keys 生成 Auth Key。留空保存会保留已保存的密钥；状态保存在本地，重启无需重复登录。",
                            "Generate an Auth Key in Tailscale Admin Console → Settings → Keys. Leave blank to keep the saved key.",
                        ),
                    ) {
                        Column(
                            Modifier
                                .fillMaxWidth()
                                .padding(ManisDimens.spaceLg),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Text(
                                tr("设备名称（可选）", "Device name (optional)"),
                                style = ManisType.label,
                                color = colors.textPrimary,
                            )
                            ManisTextField(
                                value = hostnameDraft,
                                onValueChange = { hostnameDraft = it; formError = null },
                                placeholder = DEFAULT_TAILSCALE_HOSTNAME,
                            )
                            Row(
                                Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Text(
                                    if (hasSavedKey) {
                                        tr("Auth Key（已保存）", "Auth Key (saved)")
                                    } else {
                                        tr("Auth Key", "Auth Key")
                                    },
                                    style = ManisType.label,
                                    color = colors.textPrimary,
                                )
                                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                    TextButton(onClick = { authKeyMasked = !authKeyMasked }) {
                                        Text(
                                            if (authKeyMasked) tr("显示", "Show") else tr("隐藏", "Hide"),
                                            style = ManisType.metadata,
                                        )
                                    }
                                    TextButton(
                                        onClick = {
                                            runCatching {
                                                context.startActivity(
                                                    Intent(Intent.ACTION_VIEW, Uri.parse(TAILSCALE_ADMIN_KEYS_URL)),
                                                )
                                            }
                                        },
                                    ) {
                                        Text(
                                            tr("获取 Key ↗", "Get Key ↗"),
                                            style = ManisType.metadata,
                                            color = colors.actionPrimary,
                                        )
                                    }
                                }
                            }
                            ManisTextField(
                                value = authKeyDraft,
                                onValueChange = {
                                    authKeyDraft = it
                                    formError = null
                                    firstSetupNotice = false
                                },
                                placeholder = if (hasSavedKey) {
                                    tr("留空保留已保存密钥", "Leave empty to keep saved key")
                                } else {
                                    "tskey-auth-..."
                                },
                                visualTransformation = if (authKeyMasked) {
                                    PasswordVisualTransformation()
                                } else {
                                    VisualTransformation.None
                                },
                            )
                        }
                    }
                }

                item(key = "tailscale-subnets") {
                    SettingsGroup(
                        header = tr("内网网段分流（CIDR）", "LAN Subnet Routes (CIDR)"),
                        footer = tr(
                            "开启时 $TAILSCALE_IPV4_CIDR、$TAILSCALE_IPV6_CIDR 及解析到内网 IP 的 *.ts.net 自动置顶分流（外部公网 Funnel 仍走正常分流）；可额外添加家庭或公司子网（如 192.168.1.0/24）。",
                            "$TAILSCALE_IPV4_CIDR, $TAILSCALE_IPV6_CIDR, and *.ts.net hosts resolving to Tailscale IPs are routed automatically (public Funnel hosts use normal rules). Add LAN CIDRs like 192.168.1.0/24 below.",
                        ),
                    ) {
                        Column(
                            Modifier
                                .fillMaxWidth()
                                .padding(ManisDimens.spaceLg),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            if (subnets.isNotEmpty()) {
                                subnets.forEach { cidr ->
                                    Row(
                                        Modifier
                                            .fillMaxWidth()
                                            .clip(RoundedCornerShape(ManisDimens.radiusControl))
                                            .background(colors.surfaceLow)
                                            .padding(horizontal = 12.dp, vertical = 8.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                    ) {
                                        Text(cidr, style = ManisType.data, color = colors.textPrimary)
                                        SmallChipAction(
                                            label = tr("移除", "Remove"),
                                            danger = true,
                                            onClick = { subnets = subnets.filterNot { it == cidr } },
                                        )
                                    }
                                }
                            }
                            Row(
                                Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                Box(Modifier.weight(1f)) {
                                    ManisTextField(
                                        value = subnetInput,
                                        onValueChange = { subnetInput = it; formError = null },
                                        placeholder = "192.168.1.0/24",
                                    )
                                }
                                ManisButton(tr("添加", "Add"), primary = false, onClick = ::addSubnet)
                            }
                        }
                    }
                }

                // Collapsible Advanced settings
                item(key = "tailscale-advanced") {
                    SettingsInsetCard {
                        Column(Modifier.fillMaxWidth()) {
                            Row(
                                Modifier
                                    .fillMaxWidth()
                                    .clickable { advancedExpanded = !advancedExpanded }
                                    .padding(ManisDimens.spaceLg),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Text(
                                    tr("高级设置", "Advanced Settings"),
                                    style = ManisType.label.copy(fontWeight = FontWeight.Medium),
                                    color = colors.textPrimary,
                                )
                                Text(
                                    if (advancedExpanded || confirmingReset) tr("收起", "Hide") else tr("展开", "Show"),
                                    style = ManisType.metadata,
                                    color = colors.textTertiary,
                                )
                            }
                            if (advancedExpanded || confirmingReset) {
                                SettingsInsetDivider(startIndent = 0.dp)
                                Column(
                                    Modifier
                                        .fillMaxWidth()
                                        .padding(ManisDimens.spaceLg),
                                    verticalArrangement = Arrangement.spacedBy(12.dp),
                                ) {
                                    Text(
                                        tr("使用出口节点（可选）", "Exit Node (optional)"),
                                        style = ManisType.label,
                                        color = colors.textPrimary,
                                    )
                                    ManisTextField(
                                        value = exitNodeDraft,
                                        onValueChange = { exitNodeDraft = it; formError = null },
                                        placeholder = "100.x.y.z",
                                    )
                                    Text(
                                        tr("自定义登录服务器（Control URL）", "Custom Login Server (Control URL)"),
                                        style = ManisType.label,
                                        color = colors.textPrimary,
                                    )
                                    ManisTextField(
                                        value = controlUrlDraft,
                                        onValueChange = { controlUrlDraft = it; formError = null },
                                        placeholder = "https://headscale.example.com",
                                    )
                                    SettingsInsetDivider(startIndent = 0.dp)
                                    if (confirmingReset) {
                                        Text(
                                            tr(
                                                "将清除本地 tailscaled.state，下次连接会重新向 Tailscale 注册设备。",
                                                "Deletes local tailscaled.state and re-authenticates on next start.",
                                            ),
                                            style = ManisType.metadata,
                                            color = colors.statusWarning,
                                        )
                                        Row(
                                            Modifier.fillMaxWidth(),
                                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                                        ) {
                                            ManisButton(
                                                tr("取消", "Cancel"),
                                                primary = false,
                                                onClick = { confirmingReset = false },
                                            )
                                            ManisButton(
                                                if (resetting) tr("重置中…", "Resetting…") else tr("确认重置", "Confirm Reset"),
                                                primary = true,
                                                onClick = {
                                                    if (resetting) return@ManisButton
                                                    resetting = true
                                                    scope.launch {
                                                        val ok = withContext(Dispatchers.IO) {
                                                            CoreController.clearTailscaleState(context)
                                                        }
                                                        resetting = false
                                                        confirmingReset = false
                                                        assignedIp = null
                                                        logState = TailscaleLogState()
                                                        if (ok) {
                                                            if (saved.enabled) {
                                                                applyWorkspace(context)
                                                                activeTab = 0
                                                                probeToken += 1
                                                            }
                                                            onMessage(tr("已重置 Tailscale 设备状态", "Tailscale device state cleared"))
                                                        } else {
                                                            onMessage(tr("清除 Tailscale 状态失败", "Failed to clear Tailscale state"))
                                                        }
                                                    }
                                                },
                                            )
                                        }
                                    } else {
                                        Row(
                                            Modifier.fillMaxWidth(),
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                                        ) {
                                            Column(Modifier.weight(1f)) {
                                                Text(
                                                    tr("重置设备状态 / 退出登录", "Reset device state"),
                                                    style = ManisType.body.copy(fontWeight = FontWeight.Medium),
                                                    color = colors.statusError,
                                                )
                                                ManisMeta(
                                                    tr(
                                                        "删除本地 tailscaled.state（更换账号或自建 Headscale 时使用）",
                                                        "Delete local tailscaled.state when switching accounts or Headscale",
                                                    ),
                                                )
                                            }
                                            SmallChipAction(
                                                label = tr("重置", "Reset"),
                                                danger = true,
                                                onClick = { confirmingReset = true },
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                item(key = "tailscale-save") {
                    Column(
                        Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        if (firstSetupNotice) {
                            Text(
                                tr("首次启用请先填写 Auth Key，再点击「保存并连接」。", "Enter an Auth Key above, then tap Save & Connect."),
                                style = ManisType.metadata,
                                color = colors.actionPrimary,
                            )
                        }
                        formError?.let { err ->
                            Text(err, style = ManisType.metadata, color = colors.statusError)
                        }
                        ManisButton(
                            label = if (saved.enabled) {
                                tr("保存并应用", "Save & Apply")
                            } else {
                                tr("保存并连接", "Save & Connect")
                            },
                            primary = true,
                            enabled = isDirty || !saved.enabled,
                            onClick = ::saveAndApply,
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
            }
        }
    }
}
