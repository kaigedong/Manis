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

    var text by remember {
        mutableStateOf(ConfigTransfer.exportJsonc(config, UiPrefs.language.value))
    }
    var preview by remember { mutableStateOf<ConfigImportPreview?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var applying by remember { mutableStateOf(false) }

    fun validate() {
        ConfigTransfer.parseAndPreview(text)
            .onSuccess {
                preview = it
                error = null
            }
            .onFailure {
                preview = null
                error = it.message ?: tr("配置格式无效", "Invalid configuration format")
            }
    }

    fun applyPreview(parsed: ConfigImportPreview) {
        applying = true
        scope.launch {
            Workspace.update { parsed.config }
            parsed.language?.let { UiPrefs.setLanguage(it) }
            withContext(Dispatchers.IO) {
                if (parsed.config.subscriptions.any { it.enabled }) {
                    runCatching { SubscriptionCache.refresh(context, parsed.config) }
                }
                if (parsed.config.remoteRuleSources.any { it.enabled }) {
                    runCatching { RemoteRuleCache.refreshAll(context, parsed.config) }
                }
            }
            applyWorkspace(context)
            AppLogBuffer.info("已从 ${parsed.format} 导入配置并重载内核")
            applying = false
            preview = null
            text = ConfigTransfer.exportJsonc(Workspace.config.value, UiPrefs.language.value)
            onMessage(tr("配置已导入并生效", "Configuration imported and applied"))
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
                                        text = ConfigTransfer.exportJsonc(Workspace.config.value, UiPrefs.language.value)
                                        preview = null
                                        error = null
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
