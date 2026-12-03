package dev.manis.app.ui

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.widthIn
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
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import dev.manis.app.core.ControllerApi
import dev.manis.app.core.CoreController
import dev.manis.app.core.TailscaleLogPhase
import dev.manis.app.core.TailscaleLogState
import dev.manis.app.data.DEFAULT_TAILSCALE_HOSTNAME
import dev.manis.app.data.MAX_TAILSCALE_SUBNETS
import dev.manis.app.data.TAILSCALE_IPV4_CIDR
import dev.manis.app.data.TAILSCALE_IPV6_CIDR
import dev.manis.app.data.TailscaleConfig
import dev.manis.app.data.Workspace
import dev.manis.app.data.isValidTailscaleAuthKey
import dev.manis.app.data.isValidTailscaleExitNode
import dev.manis.app.data.normalizeTailscaleCidr
import dev.manis.app.data.normalizeTailscaleHostname
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Built-in Tailscale outbound configuration & status subpage (desktop parity).
 *
 * Uses Mihomo's native `type: tailscale` outbound (`tsnet`) + `tailscale://Tailscale` MagicDNS so
 * the phone can access home Tailscale nodes, `*.ts.net`, and home LAN subnets (e.g. fnOS NAS
 * Subnet Router) simultaneously with proxy surfing and China direct traffic.
 */
@Composable
internal fun TailscaleSubpage(
    connected: Boolean,
    onBack: () -> Unit,
    onMessage: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val saved = Workspace.config.value.tailscale

    var enabled by remember(saved) { mutableStateOf(saved.enabled) }
    var authKeyDraft by remember(saved) { mutableStateOf("") }
    var authKeyMasked by remember { mutableStateOf(true) }
    var clearSavedKey by remember(saved) { mutableStateOf(false) }
    var hostnameDraft by remember(saved) { mutableStateOf(saved.hostname.orEmpty()) }
    var subnets by remember(saved) { mutableStateOf(saved.subnetCidrs) }
    var subnetInput by remember { mutableStateOf("") }
    var exitNodeDraft by remember(saved) { mutableStateOf(saved.exitNode.orEmpty()) }
    var formError by remember { mutableStateOf<String?>(null) }

    var probing by remember { mutableStateOf(false) }
    var assignedIp by remember { mutableStateOf<String?>(null) }
    var logState by remember { mutableStateOf(TailscaleLogState()) }
    var probeToken by remember { mutableIntStateOf(0) }
    var confirmingReset by remember { mutableStateOf(false) }
    var resetting by remember { mutableStateOf(false) }

    val hasSavedKey = !saved.authKey.isNullOrBlank() && !clearSavedKey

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
        val retryDelaysMs = longArrayOf(0L, 1_500L, 2_500L, 4_000L)
        for (waitMs in retryDelaysMs) {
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
        if (normalized in subnets) {
            formError = tr("该家庭子网已在列表中", "This subnet is already in the list")
            return
        }
        if (subnets.size >= MAX_TAILSCALE_SUBNETS) {
            formError = tr(
                "最多支持 $MAX_TAILSCALE_SUBNETS 条家庭子网",
                "Up to $MAX_TAILSCALE_SUBNETS subnets are supported",
            )
            return
        }
        subnets = subnets + normalized
        subnetInput = ""
        formError = null
    }

    fun saveAndApply() {
        formError = null
        val trimmedKey = authKeyDraft.trim()
        val resolvedKey = when {
            trimmedKey.isNotEmpty() -> {
                if (!isValidTailscaleAuthKey(trimmedKey)) {
                    formError = tr("Auth Key 不能包含空白或控制字符", "Auth key contains invalid whitespace or control characters")
                    return
                }
                trimmedKey
            }
            clearSavedKey -> null
            else -> saved.authKey
        }

        val trimmedHost = hostnameDraft.trim()
        val resolvedHost = if (trimmedHost.isEmpty()) {
            null
        } else {
            normalizeTailscaleHostname(trimmedHost) ?: run {
                formError = tr(
                    "主机名仅支持小写字母、数字与连字符（1–63 位，不能以 - 开头或结尾）",
                    "Hostname must be 1–63 lowercase letters, digits, or hyphens",
                )
                return
            }
        }

        val trimmedExit = exitNodeDraft.trim()
        val resolvedExit = if (trimmedExit.isEmpty()) {
            null
        } else if (!isValidTailscaleExitNode(trimmedExit)) {
            formError = tr("Exit Node 格式无效", "Invalid Exit Node value")
            return
        } else {
            trimmedExit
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
            if (normalized in subnets) {
                subnets
            } else if (subnets.size >= MAX_TAILSCALE_SUBNETS) {
                formError = tr(
                    "最多支持 $MAX_TAILSCALE_SUBNETS 条家庭子网",
                    "Up to $MAX_TAILSCALE_SUBNETS subnets are supported",
                )
                return
            } else {
                subnets + normalized
            }
        } else {
            subnets
        }

        val next = TailscaleConfig(
            enabled = enabled,
            authKey = resolvedKey,
            hostname = resolvedHost,
            subnetCidrs = finalSubnets,
            exitNode = resolvedExit,
        )
        Workspace.update { it.copy(tailscale = next) }
        subnetInput = ""
        authKeyDraft = ""
        clearSavedKey = false
        applyWorkspace(context)
        probeToken++
        onMessage(
            if (next.enabled) {
                tr("Tailscale 配置已保存并应用", "Tailscale settings saved and applied")
            } else {
                tr("已关闭内置 Tailscale", "Built-in Tailscale disabled")
            },
        )
    }

    val (statusLabel, statusTone, statusBg) = when {
        !saved.enabled -> Triple(
            tr("已关闭", "Disabled"),
            colors.textTertiary,
            colors.surfaceLow,
        )
        !connected -> Triple(
            tr("未连接 VPN", "VPN Off"),
            colors.textSecondary,
            colors.surfaceLow,
        )
        logState.phase == TailscaleLogPhase.NeedsAuth -> Triple(
            tr("需要认证", "Auth Required"),
            colors.statusWarning,
            colors.statusWarningSoft,
        )
        logState.phase == TailscaleLogPhase.Error -> Triple(
            tr("连接异常", "Error"),
            colors.statusError,
            colors.statusErrorSoft,
        )
        assignedIp != null || logState.phase == TailscaleLogPhase.Connected -> Triple(
            tr("已连接", "Connected"),
            colors.statusSuccess,
            colors.statusSuccessSoft,
        )
        else -> Triple(
            if (probing) tr("连接中…", "Connecting…") else tr("等待上线", "Standby"),
            colors.actionPrimary,
            colors.actionSoft,
        )
    }

    Column(Modifier.fillMaxSize()) {
        SettingsTopBar(
            title = tr("Tailscale 内网", "Tailscale"),
            onBack = onBack,
            trailing = {
                ManisButton(
                    label = tr("保存", "Save"),
                    primary = true,
                    onClick = ::saveAndApply,
                )
            },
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
                verticalArrangement = Arrangement.spacedBy(20.dp),
            ) {
                item(key = "ts-toggle-status") {
                    SettingsGroup(
                        header = tr("状态与开关", "Status"),
                        footer = tr(
                            "在内核内部直连 Tailscale，无需同时开启官方 Tailscale 客户端，也支持无订阅独立开启。",
                            "Connects Tailscale directly inside Mihomo without running the official Tailscale app; also works standalone without proxy subscriptions.",
                        ),
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = ManisDimens.spaceLg, vertical = 12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
                        ) {
                            Column(
                                modifier = Modifier.weight(1f),
                                verticalArrangement = Arrangement.spacedBy(2.dp),
                            ) {
                                Text(
                                    tr("启用内置 Tailscale", "Enable built-in Tailscale"),
                                    style = ManisType.body.copy(fontWeight = FontWeight.Medium),
                                    color = colors.textPrimary,
                                )
                                ManisMeta(
                                    tr(
                                        "独立出站 · 自动优先分流内网与 *.ts.net",
                                        "Dedicated outbound · priority routing for tailnet & *.ts.net",
                                    ),
                                )
                            }
                            Switch(
                                checked = enabled,
                                onCheckedChange = {
                                    enabled = it
                                    formError = null
                                },
                            )
                        }
                        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = ManisDimens.spaceLg, vertical = 12.dp),
                            verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                            ) {
                                Box(
                                    modifier = Modifier
                                        .clip(RoundedCornerShape(999.dp))
                                        .background(statusBg)
                                        .padding(horizontal = 10.dp, vertical = 4.dp),
                                ) {
                                    Row(
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    ) {
                                        Box(
                                            modifier = Modifier
                                                .size(7.dp)
                                                .clip(CircleShape)
                                                .background(statusTone),
                                        )
                                        Text(
                                            statusLabel,
                                            style = ManisType.label,
                                            color = statusTone,
                                        )
                                    }
                                }
                                Spacer(Modifier.weight(1f))
                                if (saved.enabled && connected) {
                                    TextButton(
                                        enabled = !probing,
                                        onClick = { probeToken++ },
                                    ) {
                                        Text(
                                            if (probing) tr("探测中…", "Probing…") else tr("刷新状态", "Refresh"),
                                            style = ManisType.label,
                                        )
                                    }
                                }
                            }
                            if (assignedIp != null) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                                ) {
                                    Column(Modifier.weight(1f)) {
                                        ManisMeta(tr("本机 Tailscale IP", "Assigned Tailscale IP"))
                                        Text(
                                            assignedIp!!,
                                            style = ManisType.data,
                                            color = colors.textPrimary,
                                        )
                                    }
                                    ManisButton(
                                        label = tr("复制 IP", "Copy IP"),
                                        onClick = {
                                            val cm = context.getSystemService(ClipboardManager::class.java)
                                            cm?.setPrimaryClip(ClipData.newPlainText("Tailscale IP", assignedIp))
                                            onMessage(tr("已复制 Tailscale IP", "Tailscale IP copied"))
                                        },
                                    )
                                }
                            }
                            if (logState.detail != null) {
                                Text(
                                    logState.detail!!,
                                    style = ManisType.metadata,
                                    color = if (logState.phase == TailscaleLogPhase.Error) {
                                        colors.statusError
                                    } else {
                                        colors.statusWarning
                                    },
                                )
                            }
                        }
                    }
                }

                if (formError != null) {
                    item(key = "ts-error") {
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(14.dp))
                                .background(colors.statusErrorSoft)
                                .padding(horizontal = ManisDimens.spaceLg, vertical = 12.dp),
                        ) {
                            Text(
                                formError!!,
                                style = ManisType.metadata,
                                color = colors.statusError,
                            )
                        }
                    }
                }

                item(key = "ts-credentials") {
                    SettingsGroup(
                        header = tr("认证与设备名", "Authentication & Device"),
                        footer = tr(
                            "前往 Tailscale Admin Console → Settings → Keys 生成 Auth Key。留空保存会保留已保存的密钥；状态保存在本地，重启无需重复登录。",
                            "Create an Auth Key in Tailscale Admin Console → Settings → Keys. Leaving the field empty keeps the saved key; device state persists across restarts.",
                        ),
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = ManisDimens.spaceLg, vertical = 14.dp),
                            verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
                        ) {
                            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text(
                                        "Auth Key",
                                        style = ManisType.label,
                                        color = colors.textPrimary,
                                    )
                                    Spacer(Modifier.weight(1f))
                                    if (hasSavedKey) {
                                        ManisMeta(
                                            tr("已保存", "Saved"),
                                            color = colors.statusSuccess,
                                        )
                                    } else if (clearSavedKey) {
                                        ManisMeta(
                                            tr("保存后清除", "Will clear on save"),
                                            color = colors.statusWarning,
                                        )
                                    }
                                }
                                ManisTextField(
                                    value = authKeyDraft,
                                    onValueChange = {
                                        authKeyDraft = it
                                        if (it.isNotEmpty()) clearSavedKey = false
                                        formError = null
                                    },
                                    placeholder = if (hasSavedKey) {
                                        tr("留空保留已保存的 Auth Key", "Leave blank to keep saved Auth Key")
                                    } else {
                                        "tskey-auth-..."
                                    },
                                    visualTransformation = if (authKeyMasked) {
                                        PasswordVisualTransformation()
                                    } else {
                                        VisualTransformation.None
                                    },
                                    trailingIcon = {
                                        TextButton(onClick = { authKeyMasked = !authKeyMasked }) {
                                            Text(
                                                if (authKeyMasked) tr("显示", "Show") else tr("隐藏", "Hide"),
                                                style = ManisType.label,
                                            )
                                        }
                                    },
                                )
                                if (hasSavedKey) {
                                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                                        TextButton(onClick = {
                                            clearSavedKey = true
                                            authKeyDraft = ""
                                        }) {
                                            Text(
                                                tr("移除已保存 Key", "Remove saved key"),
                                                style = ManisType.label,
                                                color = colors.statusError,
                                            )
                                        }
                                    }
                                }
                            }

                            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                Text(
                                    tr("设备主机名（可选）", "Device Hostname (Optional)"),
                                    style = ManisType.label,
                                    color = colors.textPrimary,
                                )
                                ManisTextField(
                                    value = hostnameDraft,
                                    onValueChange = {
                                        hostnameDraft = it
                                        formError = null
                                    },
                                    placeholder = DEFAULT_TAILSCALE_HOSTNAME,
                                )
                            }
                        }
                    }
                }

                item(key = "ts-subnets") {
                    SettingsGroup(
                        header = tr("精准分流与家庭子网", "Tailnet Routing & Home Subnets"),
                        footer = tr(
                            "以下网段在开启 Tailscale 时会自动置顶分流（优先级高于内网直连规则），不会影响国内直连或外网代理。",
                            "These routes take top priority when Tailscale is enabled (ahead of LAN DIRECT rules) without affecting China direct or proxy traffic.",
                        ),
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = ManisDimens.spaceLg, vertical = 12.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Text(
                                tr("内置分流规则（始终生效）", "Built-in Tailscale routes (always active)"),
                                style = ManisType.label,
                                color = colors.textSecondary,
                            )
                            Text(
                                "$TAILSCALE_IPV4_CIDR · $TAILSCALE_IPV6_CIDR · *.ts.net",
                                style = ManisType.data,
                                color = colors.textPrimary,
                            )
                        }
                        if (subnets.isNotEmpty()) {
                            subnets.forEachIndexed { index, cidr ->
                                SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(horizontal = ManisDimens.spaceLg, vertical = 8.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                                ) {
                                    Text(
                                        cidr,
                                        modifier = Modifier.weight(1f),
                                        style = ManisType.data,
                                        color = colors.textPrimary,
                                    )
                                    TextButton(onClick = {
                                        subnets = subnets.filterIndexed { at, _ -> at != index }
                                    }) {
                                        Text(
                                            tr("移除", "Remove"),
                                            style = ManisType.label,
                                            color = colors.statusError,
                                        )
                                    }
                                }
                            }
                        }
                        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = ManisDimens.spaceLg, vertical = 12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                        ) {
                            Box(Modifier.weight(1f)) {
                                ManisTextField(
                                    value = subnetInput,
                                    onValueChange = {
                                        subnetInput = it
                                        formError = null
                                    },
                                    placeholder = tr("家庭子网，如 192.168.1.0/24", "Home subnet, e.g. 192.168.1.0/24"),
                                )
                            }
                            ManisButton(
                                label = tr("添加", "Add"),
                                enabled = subnetInput.isNotBlank(),
                                onClick = ::addSubnet,
                            )
                        }
                    }
                }

                item(key = "ts-advanced") {
                    SettingsGroup(
                        header = tr("高级选项", "Advanced"),
                        footer = tr(
                            "可选填写 Tailscale Exit Node（IP 或主机名）。即使填写，也仅对命中上述 Tailscale 分流规则的流量生效，绝不接管全局流量。",
                            "Optional Tailscale Exit Node (IP or hostname). Even when set, it only applies to traffic matching Tailscale rules and never hijacks global traffic.",
                        ),
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = ManisDimens.spaceLg, vertical = 14.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Text(
                                tr("Exit Node（可选）", "Exit Node (Optional)"),
                                style = ManisType.label,
                                color = colors.textPrimary,
                            )
                            ManisTextField(
                                value = exitNodeDraft,
                                onValueChange = {
                                    exitNodeDraft = it
                                    formError = null
                                },
                                placeholder = tr("例如 100.64.0.1 或 nas-node", "e.g. 100.64.0.1 or nas-node"),
                            )
                        }
                    }
                }

                item(key = "ts-actions") {
                    SettingsGroup(header = tr("操作与重置", "Actions")) {
                        SettingsActionRow(
                            title = tr("保存并立即应用", "Save & Apply"),
                            subtitle = if (connected) {
                                tr("保存配置并热重载当前 VPN 内核", "Save changes and reload the active VPN core")
                            } else {
                                tr("保存配置，下次开启 VPN 时自动生效", "Save changes for the next VPN start")
                            },
                            accent = true,
                            enabled = !resetting,
                            onClick = ::saveAndApply,
                        )
                        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                        if (confirmingReset) {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(horizontal = ManisDimens.spaceLg, vertical = 12.dp),
                                verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                            ) {
                                Text(
                                    tr(
                                        "确认清除本地 Tailscale 设备状态？清除后将使用当前 Auth Key 重新向 Tailscale 控制面注册本机。",
                                        "Clear local Tailscale device state? The device will re-register using the configured Auth Key.",
                                    ),
                                    style = ManisType.metadata,
                                    color = colors.statusError,
                                )
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm, Alignment.End),
                                ) {
                                    ManisButton(
                                        label = tr("取消", "Cancel"),
                                        enabled = !resetting,
                                        onClick = { confirmingReset = false },
                                    )
                                    ManisButton(
                                        label = if (resetting) tr("重置中…", "Resetting…") else tr("确认重置", "Confirm Reset"),
                                        primary = true,
                                        enabled = !resetting,
                                        onClick = {
                                            resetting = true
                                            scope.launch {
                                                val ok = withContext(Dispatchers.IO) {
                                                    CoreController.clearTailscaleState(context)
                                                }
                                                resetting = false
                                                confirmingReset = false
                                                if (ok) {
                                                    assignedIp = null
                                                    logState = TailscaleLogState()
                                                    if (connected) {
                                                        applyWorkspace(context)
                                                        probeToken++
                                                    }
                                                    onMessage(tr("已重置 Tailscale 设备状态", "Tailscale device state cleared"))
                                                } else {
                                                    onMessage(tr("清除 Tailscale 状态失败", "Failed to clear Tailscale state"))
                                                }
                                            }
                                        },
                                    )
                                }
                            }
                        } else {
                            SettingsActionRow(
                                title = tr("重置设备状态 / 重新认证", "Reset device state / Re-authenticate"),
                                subtitle = tr(
                                    "删除本地 tailscaled.state（更换账号或 Auth Key 过期时使用）",
                                    "Delete local tailscaled.state (use when switching accounts or rotating keys)",
                                ),
                                accent = false,
                                enabled = !resetting,
                                onClick = { confirmingReset = true },
                            )
                        }
                    }
                }
            }
        }
    }
}
