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
import dev.manis.app.data.normalizeTailscaleControlUrl
import dev.manis.app.data.normalizeTailscaleHostname
import dev.manis.app.i18n.CommonCopy
import dev.manis.app.i18n.TailscaleCopy
import dev.manis.app.i18n.t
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
    val saved = Workspace.config.value.tailscale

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
            formError = t(TailscaleCopy.ERROR_INVALID_CIDR)
            return
        }
        if (normalized == TAILSCALE_IPV4_CIDR || normalized == TAILSCALE_IPV6_CIDR || normalized in subnets) {
            formError = t(TailscaleCopy.ERROR_SUBNET_ALREADY_COVERED)
            return
        }
        if (subnets.size >= MAX_TAILSCALE_SUBNETS) {
            formError = TailscaleCopy.errorMaxSubnets(MAX_TAILSCALE_SUBNETS)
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
                formError = t(TailscaleCopy.ERROR_INVALID_AUTH_KEY)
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
                formError = t(TailscaleCopy.ERROR_INVALID_HOSTNAME)
                return
            }
        }

        val trimmedExit = exitNodeDraft.trim()
        val resolvedExit = if (trimmedExit.isEmpty()) {
            null
        } else if (!isValidTailscaleExitNode(trimmedExit)) {
            formError = t(TailscaleCopy.ERROR_INVALID_EXIT_NODE)
            return
        } else {
            trimmedExit
        }

        val trimmedControl = controlUrlDraft.trim()
        val resolvedControl = if (trimmedControl.isEmpty()) {
            null
        } else {
            normalizeTailscaleControlUrl(trimmedControl) ?: run {
                formError = t(TailscaleCopy.ERROR_INVALID_CONTROL_URL)
                return
            }
        }

        val pendingSubnet = subnetInput.trim()
        val finalSubnets = if (pendingSubnet.isNotEmpty()) {
            val normalized = normalizeTailscaleCidr(pendingSubnet) ?: run {
                formError = t(TailscaleCopy.ERROR_INVALID_CIDR)
                return
            }
            if (normalized == TAILSCALE_IPV4_CIDR || normalized == TAILSCALE_IPV6_CIDR || normalized in subnets) {
                subnets
            } else if (subnets.size >= MAX_TAILSCALE_SUBNETS) {
                formError = TailscaleCopy.errorMaxSubnets(MAX_TAILSCALE_SUBNETS)
                return
            } else {
                subnets + normalized
            }
        } else {
            subnets
        }

        val next = TailscaleConfig(
            enabled = true,
            authKey = resolvedKey,
            hostname = resolvedHost,
            controlUrl = resolvedControl,
            subnetCidrs = finalSubnets,
            exitNode = resolvedExit,
        )
        Workspace.update { it.copy(tailscale = next) }
        applyWorkspace(context)
        authKeyDraft = ""
        subnetInput = ""
        activeTab = 0
        probeToken += 1
        onMessage(t(TailscaleCopy.SAVED_AND_APPLIED))
    }

    fun toggleEnabled(nextEnabled: Boolean) {
        formError = null
        if (nextEnabled) {
            val typedKey = authKeyDraft.trim().isNotEmpty()
            if (saved.authKey.isNullOrBlank() && saved.isEmptyDefault && !typedKey) {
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
        Workspace.update { it.copy(tailscale = it.tailscale.copy(enabled = nextEnabled)) }
        applyWorkspace(context)
        if (nextEnabled) {
            activeTab = 0
            probeToken += 1
            onMessage(t(TailscaleCopy.ENABLED_MESSAGE))
        } else {
            assignedIp = null
            logState = TailscaleLogState()
            onMessage(t(TailscaleCopy.DISABLED_MESSAGE))
        }
    }

    val isDirty = authKeyDraft.isNotBlank() ||
        subnetInput.isNotBlank() ||
        hostnameDraft.trim().lowercase() != saved.hostname.orEmpty() ||
        exitNodeDraft.trim() != saved.exitNode.orEmpty() ||
        controlUrlDraft.trim().trimEnd('/') != saved.controlUrl.orEmpty() ||
        subnets != saved.subnetCidrs

    val statusBadge = when {
        !saved.enabled -> t(TailscaleCopy.STATUS_OFF) to colors.textTertiary
        !connected -> t(TailscaleCopy.STATUS_WAITING_VPN) to colors.textTertiary
        logState.phase == TailscaleLogPhase.NeedsAuth -> t(TailscaleCopy.STATUS_NEEDS_AUTH) to colors.statusWarning
        logState.phase == TailscaleLogPhase.Error -> t(TailscaleCopy.STATUS_ERROR) to colors.statusError
        assignedIp != null || logState.phase == TailscaleLogPhase.Connected ->
            t(TailscaleCopy.STATUS_CONNECTED) to colors.statusSuccess
        else -> t(TailscaleCopy.STATUS_CONNECTING) to colors.actionPrimary
    }

    Column(Modifier.fillMaxSize().background(colors.surfaceBase)) {
        SettingsTopBar(
            title = TailscaleCopy.TOP_BAR_TITLE,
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
                                        t(TailscaleCopy.HEADER_TITLE),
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
                                ManisMeta(t(TailscaleCopy.HEADER_DESCRIPTION))
                            }
                            Switch(
                                checked = saved.enabled,
                                onCheckedChange = ::toggleEnabled,
                            )
                        }
                        ManisSegmented(
                            options = listOf(t(TailscaleCopy.TAB_INFO), t(TailscaleCopy.TAB_SETTINGS)),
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
                                    ManisMeta(t(TailscaleCopy.LABEL_DEVICE_IP))
                                    Text(
                                        text = assignedIp ?: if (saved.enabled && connected) {
                                            t(TailscaleCopy.WAITING_FOR_IP)
                                        } else {
                                            t(TailscaleCopy.NOT_CONNECTED)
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
                                        label = t(TailscaleCopy.COPY),
                                        danger = false,
                                        onClick = {
                                            val cm = context.getSystemService(ClipboardManager::class.java)
                                            cm?.setPrimaryClip(ClipData.newPlainText("Tailscale IP", assignedIp))
                                            onMessage(t(TailscaleCopy.IP_COPIED))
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
                                ManisMeta(t(TailscaleCopy.LABEL_DEVICE_NAME))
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
                                ManisMeta(t(TailscaleCopy.LABEL_ACTIVE_ROUTES))
                                Text(
                                    TailscaleCopy.defaultRoutesSummary(TAILSCALE_IPV4_CIDR, TAILSCALE_IPV6_CIDR),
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
                                ManisMeta(t(TailscaleCopy.LABEL_EXIT_NODE))
                                Text(
                                    saved.exitNode ?: t(TailscaleCopy.EXIT_NODE_NOT_USED),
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
                                    ManisMeta(t(TailscaleCopy.LABEL_CONTROL_URL))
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
                                        label = t(TailscaleCopy.GO_TO_SETTINGS),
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
                                    label = t(TailscaleCopy.VIEW_LOGS),
                                    danger = false,
                                    onClick = onOpenLogs,
                                )
                                if (probing) {
                                    Spacer(Modifier.weight(1f))
                                    ManisMeta(t(TailscaleCopy.CHECKING_STATUS))
                                }
                            }
                        }
                    }
                }
            } else {
                // Settings module
                item(key = "tailscale-auth") {
                    SettingsGroup(
                        header = t(TailscaleCopy.SECTION_AUTH),
                        footer = t(TailscaleCopy.SECTION_AUTH_FOOTER),
                    ) {
                        Column(
                            Modifier
                                .fillMaxWidth()
                                .padding(ManisDimens.spaceLg),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Text(
                                t(TailscaleCopy.FIELD_DEVICE_NAME_OPTIONAL),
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
                                    t(if (hasSavedKey) TailscaleCopy.FIELD_AUTH_KEY_SAVED else TailscaleCopy.FIELD_AUTH_KEY),
                                    style = ManisType.label,
                                    color = colors.textPrimary,
                                )
                                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                    TextButton(onClick = { authKeyMasked = !authKeyMasked }) {
                                        Text(
                                            t(if (authKeyMasked) TailscaleCopy.SHOW else TailscaleCopy.HIDE),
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
                                            t(TailscaleCopy.GET_KEY),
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
                                    t(TailscaleCopy.AUTH_KEY_KEEP_PLACEHOLDER)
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
                        header = t(TailscaleCopy.SECTION_SUBNETS),
                        footer = TailscaleCopy.subnetsFooter(TAILSCALE_IPV4_CIDR, TAILSCALE_IPV6_CIDR),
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
                                            label = t(TailscaleCopy.REMOVE),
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
                                ManisButton(t(TailscaleCopy.ADD), primary = false, onClick = ::addSubnet)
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
                                    t(TailscaleCopy.ADVANCED_SETTINGS),
                                    style = ManisType.label.copy(fontWeight = FontWeight.Medium),
                                    color = colors.textPrimary,
                                )
                                Text(
                                    t(if (advancedExpanded || confirmingReset) TailscaleCopy.HIDE_ADVANCED else TailscaleCopy.SHOW_ADVANCED),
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
                                        t(TailscaleCopy.FIELD_EXIT_NODE_OPTIONAL),
                                        style = ManisType.label,
                                        color = colors.textPrimary,
                                    )
                                    ManisTextField(
                                        value = exitNodeDraft,
                                        onValueChange = { exitNodeDraft = it; formError = null },
                                        placeholder = "100.x.y.z",
                                    )
                                    Text(
                                        t(TailscaleCopy.FIELD_CONTROL_URL),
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
                                            t(TailscaleCopy.RESET_WARNING),
                                            style = ManisType.metadata,
                                            color = colors.statusWarning,
                                        )
                                        Row(
                                            Modifier.fillMaxWidth(),
                                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                                        ) {
                                            ManisButton(
                                                t(CommonCopy.CANCEL),
                                                primary = false,
                                                onClick = { confirmingReset = false },
                                            )
                                            ManisButton(
                                                t(if (resetting) TailscaleCopy.RESETTING else TailscaleCopy.CONFIRM_RESET),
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
                                                            onMessage(t(TailscaleCopy.RESET_SUCCESS))
                                                        } else {
                                                            onMessage(t(TailscaleCopy.RESET_FAILED))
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
                                                    t(TailscaleCopy.RESET_TITLE),
                                                    style = ManisType.body.copy(fontWeight = FontWeight.Medium),
                                                    color = colors.statusError,
                                                )
                                                ManisMeta(t(TailscaleCopy.RESET_DESCRIPTION))
                                            }
                                            SmallChipAction(
                                                label = t(TailscaleCopy.RESET_ACTION),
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
                                t(TailscaleCopy.FIRST_SETUP_NOTICE),
                                style = ManisType.metadata,
                                color = colors.actionPrimary,
                            )
                        }
                        formError?.let { err ->
                            Text(err, style = ManisType.metadata, color = colors.statusError)
                        }
                        ManisButton(
                            label = t(if (saved.enabled) TailscaleCopy.SAVE_AND_APPLY else TailscaleCopy.SAVE_AND_CONNECT),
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
