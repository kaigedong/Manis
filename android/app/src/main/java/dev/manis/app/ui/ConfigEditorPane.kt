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
import dev.manis.app.i18n.ConfigEditorCopy
import dev.manis.app.i18n.t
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
                error = it.message ?: t(ConfigEditorCopy.INVALID_FORMAT)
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
            AppLogBuffer.info(ConfigEditorCopy.logImportedConfig(parsed.format))
            applying = false
            preview = null
            text = ConfigTransfer.exportJsonc(Workspace.config.value, UiPrefs.language.value)
            onMessage(t(ConfigEditorCopy.IMPORTED_AND_APPLIED))
        }
    }

    Column(Modifier.fillMaxSize()) {
        SettingsTopBar(
            title = t(ConfigEditorCopy.TITLE),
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
                            t(ConfigEditorCopy.COPY_ALL),
                            modifier = Modifier.weight(1f),
                            onClick = {
                                val cm = context.getSystemService(ClipboardManager::class.java)
                                cm?.setPrimaryClip(ClipData.newPlainText("Manis Config", text))
                                onMessage(t(ConfigEditorCopy.COPIED_JSONC))
                            },
                        )
                        ManisButton(
                            t(ConfigEditorCopy.PASTE_REPLACE),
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
                                    onMessage(t(ConfigEditorCopy.CLIPBOARD_EMPTY))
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
                            header = t(ConfigEditorCopy.PREVIEW_HEADER),
                            footer = t(ConfigEditorCopy.PREVIEW_FOOTER),
                        ) {
                            SettingsValueRow(t(ConfigEditorCopy.FORMAT), value = currentPreview.format)
                            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                            SettingsValueRow(
                                t(ConfigEditorCopy.SUBSCRIPTIONS_AND_NODES),
                                value = "${currentPreview.subscriptions} / ${currentPreview.nodes}",
                            )
                            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                            SettingsValueRow(
                                t(ConfigEditorCopy.POLICY_GROUPS),
                                value = "${currentPreview.groups}",
                            )
                            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                            SettingsValueRow(
                                t(ConfigEditorCopy.RULE_GROUPS_AND_REMOTE_RULES),
                                value = "${currentPreview.ruleGroups} / ${currentPreview.remoteRuleSources}",
                            )
                            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                            SettingsValueRow(
                                t(ConfigEditorCopy.RULES_AND_CUSTOM_DOH),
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
                                    t(ConfigEditorCopy.BACK_TO_EDIT),
                                    enabled = !applying,
                                    onClick = { preview = null },
                                )
                                ManisButton(
                                    if (applying) t(ConfigEditorCopy.APPLYING) else t(ConfigEditorCopy.APPLY_AND_RELOAD),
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
                                t(ConfigEditorCopy.VALIDATION_FAILED),
                                style = ManisType.label,
                                color = colors.statusError,
                            )
                            ManisMeta(error.orEmpty(), maxLines = 4)
                        }
                    }
                }

                item(key = "editor") {
                    SettingsGroup(
                        header = t(ConfigEditorCopy.EDITOR_HEADER),
                        footer = t(ConfigEditorCopy.EDITOR_FOOTER),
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
                                    t(ConfigEditorCopy.RESET),
                                    enabled = !applying,
                                    onClick = {
                                        text = ConfigTransfer.exportJsonc(Workspace.config.value, UiPrefs.language.value)
                                        preview = null
                                        error = null
                                    },
                                )
                                ManisButton(
                                    t(ConfigEditorCopy.VALIDATE_AND_PREVIEW),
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
