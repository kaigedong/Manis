package dev.manis.app.ui

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.manis.app.core.ManisServiceClient
import dev.manis.app.core.ValidateConfigResultModel
import dev.manis.app.data.AppLogBuffer
import dev.manis.app.data.ConfigImportPreview
import dev.manis.app.data.ConfigTransfer
import dev.manis.app.data.RemoteRuleCache
import dev.manis.app.data.SubscriptionCache
import dev.manis.app.data.Workspace
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Cross-platform JSONC configuration editor and backup/restore subpage.
 *
 * Mirrors desktop `configuration/editor.rs` + `transfer.rs`:
 * - Displays the current workspace as `manis-config-v1` JSONC
 * - Supports Copy All, Paste & Replace, direct editing, Validate & Preview, and Apply & Reload
 * - Accepts BOTH Desktop `manis-config-v1` JSONC and legacy Android `workspace.json`
 */
@Composable
internal fun ConfigEditorSubpage(
    onBack: () -> Unit,
    onMessage: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val config = Workspace.config.value

    var text by remember { mutableStateOf("") }
    var preview by remember { mutableStateOf<ConfigImportPreview?>(null) }
    var v2Validation by remember { mutableStateOf<ValidateConfigResultModel?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var applying by remember { mutableStateOf(false) }

    LaunchedEffect(Unit) {
        val exported = ManisServiceClient.exportPortableConfig()
        if (exported.ok && !exported.data.isNullOrBlank()) {
            text = exported.data
        }
    }

    fun validate() {
        v2Validation = null
        preview = null
        error = null
        if (text.contains("manis-config-v2") || !text.contains("manis-config-v1")) {
            scope.launch {
                val res = ManisServiceClient.validatePortableConfig(text)
                if (res.ok && res.data != null && res.data.valid) {
                    v2Validation = res.data
                    return@launch
                }
                ConfigTransfer.parseAndPreview(text)
                    .onSuccess { preview = it }
                    .onFailure {
                        error = res.data?.errors?.firstOrNull()
                            ?: res.errorMessage
                            ?: it.message
                            ?: tr("配置格式无效", "Invalid configuration format")
                    }
            }
            return
        }
        ConfigTransfer.parseAndPreview(text)
            .onSuccess { preview = it }
            .onFailure { error = it.message ?: tr("配置格式无效", "Invalid configuration format") }
    }

    fun applyPortableV2() {
        applying = true
        scope.launch {
            val res = ManisServiceClient.importPortableConfig(text)
            if (res.ok) {
                ManisServiceClient.refreshAllEnabledSubscriptions()
                ManisServiceClient.refreshRemoteRuleSources()
                reloadVpnIfActive(context)
                v2Validation = null
                error = null
                ManisServiceClient.exportPortableConfig().data?.let { text = it }
                onMessage(tr("便携 config.jsonc (v2) 已导入并生效", "Portable config.jsonc (v2) imported"))
            } else {
                error = res.errorMessage ?: tr("导入失败", "Import failed")
            }
            applying = false
        }
    }

    fun applyPreview(parsed: ConfigImportPreview) {
        applying = true
        scope.launch {
            withContext(Dispatchers.IO) {
                ManisServiceClient.syncLegacyConfigToService(context, parsed.config)
            }
            parsed.language?.let { lang ->
                UiPrefs.setLanguage(lang)
                ManisServiceClient.setLanguage(lang)
            }
            ManisServiceClient.refreshAllEnabledSubscriptions()
            ManisServiceClient.refreshRemoteRuleSources()
            reloadVpnIfActive(context)
            AppLogBuffer.info("已从 ${parsed.format} 迁移导入至 config.jsonc v2")
            applying = false
            preview = null
            ManisServiceClient.exportPortableConfig().data?.let { text = it }
            onMessage(tr("旧版配置已迁移导入并生效", "Legacy configuration migrated and applied"))
        }
    }

    Column(Modifier.fillMaxSize()) {
        SettingsTopBar(
            title = tr("配置备份与编辑", "Config Backup & Editor"),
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
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                item(key = "actions") {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm),
                    ) {
                        ManisButton(
                            tr("复制全部", "Copy All"),
                            modifier = Modifier.weight(1f),
                            onClick = {
                                val cm = context.getSystemService(ClipboardManager::class.java)
                                cm?.setPrimaryClip(ClipData.newPlainText("Manis Config", text))
                                onMessage(tr("已复制跨平台 JSONC 配置", "Cross-platform JSONC copied"))
                            },
                        )
                        ManisButton(
                            tr("粘贴替换", "Paste Replace"),
                            modifier = Modifier.weight(1f),
                            onClick = {
                                val cm = context.getSystemService(ClipboardManager::class.java)
                                val clip = cm?.primaryClip
                                    ?.takeIf { it.itemCount > 0 }
                                    ?.getItemAt(0)
                                    ?.coerceToText(context)
                                    ?.toString()
                                    .orEmpty()
                                if (clip.isBlank()) {
                                    onMessage(tr("剪贴板为空", "Clipboard is empty"))
                                } else {
                                    text = clip
                                    preview = null
                                    error = null
                                    validate()
                                }
                            },
                        )
                    }
                }

                val currentV2 = v2Validation
                if (currentV2 != null) {
                    item(key = "v2-preview") {
                        SettingsGroup(
                            header = tr("manis-config-v2 校验通过", "manis-config-v2 Validated"),
                            footer = tr(
                                "与 macOS / Linux 零转换互通，导入后仅替换便携配置，不覆盖本机状态。",
                                "Zero-conversion desktop parity; replaces portable config while preserving local device state.",
                            ),
                        ) {
                            SettingsValueRow(tr("格式", "Format"), value = "manis-config-v2")
                            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                            SettingsValueRow(tr("摘要", "Summary"), value = currentV2.summary)
                            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(ManisDimens.spaceLg),
                                horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm, Alignment.End),
                            ) {
                                ManisButton(
                                    tr("取消", "Cancel"),
                                    enabled = !applying,
                                    onClick = { v2Validation = null },
                                )
                                ManisButton(
                                    if (applying) tr("应用中…", "Applying…") else tr("导入 v2 配置", "Import v2 Config"),
                                    primary = true,
                                    enabled = !applying,
                                    onClick = { applyPortableV2() },
                                )
                            }
                        }
                    }
                }

                val currentPreview = preview
                if (currentPreview != null) {
                    item(key = "preview") {
                        SettingsGroup(
                            header = tr("校验通过 · 变更预览", "Validated · Import Preview"),
                            footer = tr(
                                "确认应用后将覆盖本地工作区，并自动拉取订阅与远程规则集缓存。",
                                "Applying replaces the local workspace and refreshes subscription & remote rule caches.",
                            ),
                        ) {
                            SettingsValueRow(tr("格式", "Format"), value = currentPreview.format)
                            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                            SettingsValueRow(
                                tr("订阅 / 手动节点", "Subscriptions / Nodes"),
                                value = "${currentPreview.subscriptions} / ${currentPreview.nodes}",
                            )
                            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                            SettingsValueRow(
                                tr("策略组", "Policy Groups"),
                                value = "${currentPreview.groups}",
                            )
                            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                            SettingsValueRow(
                                tr("本地规则组 / 远程规则集", "Rule Groups / Remote Rules"),
                                value = "${currentPreview.ruleGroups} / ${currentPreview.remoteRuleSources}",
                            )
                            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                            SettingsValueRow(
                                tr("规则条数 / 自定义 DoH", "Rules / Custom DoH"),
                                value = "${currentPreview.rules} / ${currentPreview.proxyDnsCount}",
                            )
                            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(ManisDimens.spaceLg),
                                horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm, Alignment.End),
                            ) {
                                ManisButton(
                                    tr("返回编辑", "Back to Edit"),
                                    enabled = !applying,
                                    onClick = { preview = null },
                                )
                                ManisButton(
                                    if (applying) tr("应用中…", "Applying…") else tr("确认覆盖并应用", "Apply & Reload"),
                                    primary = true,
                                    enabled = !applying,
                                    onClick = { applyPreview(currentPreview) },
                                )
                            }
                        }
                    }
                }

                if (error != null) {
                    item(key = "error") {
                        ManisCard(borderColor = colors.statusError) {
                            Text(
                                tr("配置校验失败", "Validation Failed"),
                                style = ManisType.label,
                                color = colors.statusError,
                            )
                            ManisMeta(error.orEmpty(), maxLines = 4)
                        }
                    }
                }

                item(key = "editor") {
                    SettingsGroup(
                        header = tr("JSONC 编辑器（与桌面端互通）", "JSONC Editor (Desktop-Compatible)"),
                        footer = tr(
                            "支持桌面端导出的 manis-config-v1 JSONC（含注释与尾逗号）及旧版安卓 workspace.json。包含订阅链接与节点密钥，请妥善保管。",
                            "Supports desktop manis-config-v1 JSONC (comments & trailing commas) and legacy Android workspace.json. Contains sensitive subscription URLs and node credentials.",
                        ),
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(ManisDimens.spaceMd),
                            verticalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
                        ) {
                            OutlinedTextField(
                                value = text,
                                onValueChange = {
                                    text = it
                                    preview = null
                                    error = null
                                },
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .heightIn(min = 240.dp, max = 420.dp),
                                textStyle = ManisType.data.copy(fontSize = 12.sp, lineHeight = 18.sp),
                                shape = RoundedCornerShape(ManisDimens.radiusControl),
                                colors = OutlinedTextFieldDefaults.colors(
                                    focusedContainerColor = colors.surfaceBase,
                                    unfocusedContainerColor = colors.surfaceBase,
                                    focusedBorderColor = colors.actionPrimary,
                                    unfocusedBorderColor = colors.outlineSubtle,
                                    cursorColor = colors.actionPrimary,
                                    selectionColors = LocalTextSelectionColors.current,
                                    focusedTextColor = colors.textPrimary,
                                    unfocusedTextColor = colors.textPrimary,
                                ),
                            )
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceSm, Alignment.End),
                            ) {
                                ManisButton(
                                    tr("重置当前", "Reset"),
                                    enabled = !applying,
                                    onClick = {
                                        scope.launch {
                                            ManisServiceClient.exportPortableConfig().data?.let { text = it }
                                            preview = null
                                            v2Validation = null
                                            error = null
                                        }
                                    },
                                )
                                ManisButton(
                                    tr("校验并预览", "Validate & Preview"),
                                    primary = true,
                                    enabled = !applying,
                                    onClick = ::validate,
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}
