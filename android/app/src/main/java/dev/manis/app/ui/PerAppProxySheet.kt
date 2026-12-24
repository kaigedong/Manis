package dev.manis.app.ui

import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.manis.app.R
import dev.manis.app.data.PerAppVpnMode
import dev.manis.app.data.PerAppVpnPrefs
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private data class InstalledAppItem(
    val label: String,
    val packageName: String,
    val isSystem: Boolean,
)

/**
 * Summary label for Per-App VPN badges on Nodes Hero and Settings rows.
 */
internal fun perAppSummaryLabel(mode: PerAppVpnMode, count: Int): String = when (mode) {
    PerAppVpnMode.All -> tr("全部应用", "All Apps")
    PerAppVpnMode.Exclude -> tr("绕过 $count 个应用", "Bypass $count")
    PerAppVpnMode.Include -> tr("仅代理 $count 个应用", "Only $count")
}

/**
 * Native Material 3 [ModalBottomSheet] for configuring Android Per-App VPN routing.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PerAppProxySheet(
    onDismiss: () -> Unit,
    onApplied: (String) -> Unit,
) {
    val context = LocalContext.current
    val colors = LocalManisColors.current
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val config by PerAppVpnPrefs.state.collectAsState()

    var mode by remember(config.mode) { mutableStateOf(config.mode) }
    var selected by remember(config.packages) { mutableStateOf(config.packages) }
    var query by remember { mutableStateOf("") }
    var showSystem by remember { mutableStateOf(false) }
    var loading by remember { mutableStateOf(true) }
    var installed by remember { mutableStateOf<List<InstalledAppItem>>(emptyList()) }

    LaunchedEffect(Unit) {
        val selfPkg = context.packageName
        installed = withContext(Dispatchers.IO) {
            val pm = context.packageManager
            runCatching {
                pm.getInstalledApplications(PackageManager.GET_META_DATA)
                    .asSequence()
                    .filter { it.packageName != selfPkg }
                    .map { info ->
                        val isSystem = (info.flags and ApplicationInfo.FLAG_SYSTEM) != 0
                        val label = runCatching { pm.getApplicationLabel(info).toString() }
                            .getOrDefault(info.packageName)
                        InstalledAppItem(
                            label = label.ifBlank { info.packageName },
                            packageName = info.packageName,
                            isSystem = isSystem,
                        )
                    }
                    .sortedWith(compareBy<InstalledAppItem>({ it.isSystem }, { it.label.lowercase() }))
                    .toList()
            }.getOrDefault(emptyList())
        }
        loading = false
    }

    val filtered = remember(installed, query, showSystem, selected) {
        val needle = query.trim().lowercase()
        installed
            .filter { item ->
                (showSystem || !item.isSystem || item.packageName in selected) &&
                    (needle.isEmpty() ||
                        item.label.lowercase().contains(needle) ||
                        item.packageName.lowercase().contains(needle))
            }
            .sortedWith(
                compareByDescending<InstalledAppItem> { it.packageName in selected }
                    .thenBy { it.label.lowercase() },
            )
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = colors.surfaceElevated,
        contentColor = colors.textPrimary,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .fillMaxHeight(0.86f)
                .navigationBarsPadding()
                .padding(horizontal = ManisDimens.spaceLg),
            verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
            ) {
                Box(
                    modifier = Modifier
                        .size(36.dp)
                        .clip(RoundedCornerShape(ManisDimens.radiusControl))
                        .background(colors.actionSoft),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        painter = painterResource(R.drawable.ic_apps),
                        contentDescription = null,
                        tint = colors.actionPrimary,
                        modifier = Modifier.size(18.dp),
                    )
                }
                Column(Modifier.weight(1f)) {
                    Text(
                        tr("分应用代理", "Per-App Proxy"),
                        style = ManisType.dialogTitle,
                        color = colors.textPrimary,
                    )
                    Text(
                        tr(
                            "仅作用于本机 Android VPN 隧道，不会写入便携 config.jsonc",
                            "Device-local Android VPN filter; never exported to portable config.jsonc",
                        ),
                        style = ManisType.metadata,
                        color = colors.textSecondary,
                    )
                }
            }

            val modes = listOf(PerAppVpnMode.All, PerAppVpnMode.Exclude, PerAppVpnMode.Include)
            ManisSegmented(
                options = listOf(
                    tr("全部代理", "All Apps"),
                    tr("绕过所选", "Bypass"),
                    tr("仅代理所选", "Only"),
                ),
                selectedIndex = modes.indexOf(mode).coerceAtLeast(0),
                onSelect = { idx -> mode = modes[idx] },
            )

            if (mode == PerAppVpnMode.All) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(ManisDimens.radiusCard))
                        .background(colors.surfaceLow)
                        .padding(ManisDimens.spaceLg),
                ) {
                    Text(
                        tr(
                            "当前模式会接管设备上除 Manis 自身外的全部应用流量。切换到「绕过所选」或「仅代理所选」可精细控制单个应用。",
                            "All device traffic (excluding Manis itself) is routed through the VPN tunnel. Switch to Bypass or Only to pick specific apps.",
                        ),
                        style = ManisType.body,
                        color = colors.textSecondary,
                    )
                }
                Spacer(Modifier.weight(1f))
            } else {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                ) {
                    Box(Modifier.weight(1f)) {
                        ManisTextField(
                            value = query,
                            onValueChange = { query = it },
                            placeholder = tr("搜索应用名或包名…", "Search app or package…"),
                        )
                    }
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            tr("系统", "Sys"),
                            style = ManisType.metadata,
                            color = colors.textSecondary,
                        )
                        Switch(checked = showSystem, onCheckedChange = { showSystem = it })
                    }
                }

                Text(
                    tr(
                        "已选择 ${selected.size} 个应用 · 显示 ${filtered.size} 项",
                        "${selected.size} selected · showing ${filtered.size}",
                    ),
                    style = ManisType.metadata,
                    color = colors.textTertiary,
                )

                if (loading) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            tr("正在读取已安装应用…", "Loading installed apps…"),
                            style = ManisType.body,
                            color = colors.textSecondary,
                        )
                    }
                } else {
                    LazyColumn(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f)
                            .clip(RoundedCornerShape(ManisDimens.radiusCard))
                            .border(1.dp, colors.outlineSubtle, RoundedCornerShape(ManisDimens.radiusCard))
                            .background(colors.surfaceBase),
                    ) {
                        items(filtered, key = { it.packageName }) { item ->
                            val checked = item.packageName in selected
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .heightIn(min = ManisDimens.minTouch)
                                    .clickable {
                                        selected = if (checked) {
                                            selected - item.packageName
                                        } else {
                                            selected + item.packageName
                                        }
                                    }
                                    .padding(horizontal = ManisDimens.spaceMd, vertical = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                            ) {
                                Checkbox(
                                    checked = checked,
                                    onCheckedChange = { next ->
                                        selected = if (next) {
                                            selected + item.packageName
                                        } else {
                                            selected - item.packageName
                                        }
                                    },
                                    colors = CheckboxDefaults.colors(
                                        checkedColor = colors.actionPrimary,
                                        uncheckedColor = colors.outlineStrong,
                                    ),
                                )
                                Column(Modifier.weight(1f)) {
                                    Text(
                                        item.label,
                                        style = ManisType.label.copy(fontWeight = FontWeight.Medium),
                                        color = colors.textPrimary,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Text(
                                        item.packageName,
                                        style = ManisType.data,
                                        color = colors.textTertiary,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                if (item.isSystem) {
                                    Box(
                                        modifier = Modifier
                                            .clip(RoundedCornerShape(ManisDimens.radiusBadge))
                                            .background(colors.surfaceLow)
                                            .padding(horizontal = 6.dp, vertical = 2.dp),
                                    ) {
                                        Text(
                                            tr("系统", "SYS"),
                                            style = ManisType.metadata,
                                            color = colors.textTertiary,
                                        )
                                    }
                                }
                            }
                            HorizontalDivider(thickness = 1.dp, color = colors.outlineSubtle)
                        }
                    }
                }
            }

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(bottom = ManisDimens.spaceMd),
                horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
            ) {
                ManisSecondaryButton(
                    label = tr("取消", "Cancel"),
                    onClick = onDismiss,
                    modifier = Modifier.weight(1f),
                )
                ManisPrimaryButton(
                    label = tr("保存策略", "Save Policy"),
                    onClick = {
                        PerAppVpnPrefs.update(context, mode, selected)
                        val note = if (RuntimeState.active) {
                            tr(
                                "已保存分应用策略，断开重连 VPN 后生效",
                                "Per-App policy saved; reconnect VPN to apply",
                            )
                        } else {
                            tr("已保存分应用代理策略", "Per-App proxy policy saved")
                        }
                        onApplied(note)
                        onDismiss()
                    },
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}
