package dev.manis.app.ui

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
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
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.FileProvider
import dev.manis.app.R
import dev.manis.app.data.UpdateChecker
import dev.manis.app.data.UpdateManager
import dev.manis.app.data.UpdateState
import dev.manis.app.i18n.UpdatesCopy
import dev.manis.app.i18n.t
import java.io.File

private const val RELEASE_PAGE = "https://github.com/kaigedong/Manis/releases/tag/latest"

/**
 * The updates subpage: checks GitHub Release, downloads the APK with live progress, verifies
 * SHA-256 and launches the Android package installer.
 */
@Composable
fun UpdatesContent(onMessage: (String) -> Unit) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val currentVersion = remember { UpdateChecker.installedVersion(context).ifBlank { t(UpdatesCopy.UNKNOWN_VERSION) } }
    val state by UpdateManager.state.collectAsState()
    var pendingInstall by remember { mutableStateOf<File?>(null) }

    val installPermission = rememberLauncherForActivityResult(
        ActivityResultContracts.StartActivityForResult(),
    ) {
        val file = pendingInstall
        pendingInstall = null
        if (file == null) return@rememberLauncherForActivityResult
        if (context.packageManager.canRequestPackageInstalls()) {
            launchInstaller(context, file, onMessage)
        } else {
            onMessage(t(UpdatesCopy.INSTALL_PERMISSION_DENIED))
        }
    }

    fun install(file: File) {
        if (!context.packageManager.canRequestPackageInstalls()) {
            pendingInstall = file
            val intent = Intent(
                Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.parse("package:${context.packageName}"),
            )
            runCatching { installPermission.launch(intent) }.onFailure {
                pendingInstall = null
                onMessage(t(UpdatesCopy.INSTALL_SETTINGS_UNAVAILABLE))
            }
        } else {
            launchInstaller(context, file, onMessage)
        }
    }

    Column(
        Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        SettingsGroup(
            header = t(UpdatesCopy.SECTION_VERSION_AND_UPDATES),
            footer = t(UpdatesCopy.SECTION_VERSION_FOOTER),
        ) {
            SettingsValueRow(t(UpdatesCopy.CURRENT_VERSION), value = currentVersion)
            SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
            when (val current = state) {
                UpdateState.Idle -> {
                    SettingsValueRow(t(UpdatesCopy.STATUS), value = t(UpdatesCopy.STATUS_NOT_CHECKED))
                }
                UpdateState.Checking -> {
                    SettingsValueRow(
                        t(UpdatesCopy.STATUS),
                        value = t(UpdatesCopy.STATUS_CHECKING),
                        valueColor = colors.actionPrimary,
                    )
                }
                UpdateState.UpToDate -> {
                    SettingsValueRow(
                        t(UpdatesCopy.STATUS),
                        value = t(UpdatesCopy.STATUS_UP_TO_DATE),
                        valueColor = colors.statusSuccess,
                    )
                }
                is UpdateState.Available -> {
                    SettingsValueRow(
                        t(UpdatesCopy.AVAILABLE_VERSION),
                        value = current.update.version,
                        valueColor = colors.actionPrimary,
                    )
                    if (current.update.size > 0) {
                        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                        SettingsValueRow(t(UpdatesCopy.PACKAGE_SIZE), value = formatSize(current.update.size))
                    }
                }
                is UpdateState.Downloading -> {
                    SettingsValueRow(
                        t(UpdatesCopy.DOWNLOADING),
                        value = "${current.update.version} · ${current.progress}%",
                        valueColor = colors.actionPrimary,
                    )
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .padding(
                                start = ManisDimens.spaceLg,
                                end = ManisDimens.spaceLg,
                                bottom = ManisDimens.spaceLg,
                            ),
                    ) {
                        ManisProgress(current.progress / 100f)
                    }
                }
                is UpdateState.Ready -> {
                    SettingsValueRow(
                        t(UpdatesCopy.DOWNLOADED),
                        value = current.update.version,
                        valueColor = colors.statusSuccess,
                    )
                }
                is UpdateState.Failed -> {
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .padding(horizontal = ManisDimens.spaceLg, vertical = 12.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(
                            t(UpdatesCopy.CHECK_OR_DOWNLOAD_FAILED),
                            style = ManisType.body.copy(fontSize = 15.sp),
                            color = colors.statusError,
                        )
                        Text(
                            current.message,
                            style = ManisType.metadata,
                            color = colors.textTertiary,
                        )
                    }
                }
            }
        }

        SettingsGroup(header = t(UpdatesCopy.SECTION_ACTIONS)) {
            when (val current = state) {
                UpdateState.Idle -> {
                    UpdateActionRow(
                        label = t(UpdatesCopy.ACTION_CHECK_UPDATES),
                        accent = true,
                        onClick = { UpdateManager.check(context) },
                    )
                }
                UpdateState.Checking -> {
                    UpdateActionRow(
                        label = t(UpdatesCopy.ACTION_CHECKING_RELEASE),
                        accent = false,
                        enabled = false,
                        onClick = {},
                    )
                }
                UpdateState.UpToDate -> {
                    UpdateActionRow(
                        label = t(UpdatesCopy.ACTION_RECHECK),
                        accent = true,
                        onClick = { UpdateManager.check(context) },
                    )
                }
                is UpdateState.Available -> {
                    UpdateActionRow(
                        label = UpdatesCopy.downloadUpdate(current.update.version),
                        accent = true,
                        onClick = { UpdateManager.download(context, current.update) },
                    )
                    SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                    UpdateActionRow(
                        label = t(UpdatesCopy.ACTION_VIEW_RELEASE),
                        accent = false,
                        onClick = { openRelease(context, current.update.releaseUrl, onMessage) },
                    )
                }
                is UpdateState.Downloading -> {
                    UpdateActionRow(
                        label = UpdatesCopy.downloadingProgress(current.progress),
                        accent = false,
                        enabled = false,
                        onClick = {},
                    )
                }
                is UpdateState.Ready -> {
                    UpdateActionRow(
                        label = t(UpdatesCopy.ACTION_INSTALL_UPDATE),
                        accent = true,
                        onClick = {
                            if (current.file.isFile) {
                                install(current.file)
                            } else {
                                UpdateManager.download(context, current.update)
                                onMessage(t(UpdatesCopy.PACKAGE_CLEANED_REDOWNLOADING))
                            }
                        },
                    )
                }
                is UpdateState.Failed -> {
                    UpdateActionRow(
                        label = if (current.update == null) t(UpdatesCopy.ACTION_RECHECK) else t(UpdatesCopy.ACTION_RETRY_DOWNLOAD),
                        accent = true,
                        onClick = {
                            val update = current.update
                            if (update == null) {
                                UpdateManager.check(context)
                            } else {
                                UpdateManager.download(context, update)
                            }
                        },
                    )
                    SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
                    UpdateActionRow(
                        label = t(UpdatesCopy.ACTION_OPEN_RELEASE),
                        accent = false,
                        onClick = { openRelease(context, RELEASE_PAGE, onMessage) },
                    )
                }
            }
        }
    }
}

/** Compact sheet content for About Manis. */
@Composable
internal fun AboutSheetContent(onMessage: (String) -> Unit) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val currentVersion = remember { UpdateChecker.installedVersion(context).ifBlank { t(UpdatesCopy.UNKNOWN_VERSION) } }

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
                    .size(44.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .background(colors.textPrimary),
                contentAlignment = Alignment.Center,
            ) {
                Image(
                    painter = painterResource(R.drawable.ic_brand),
                    contentDescription = null,
                    modifier = Modifier.size(30.dp),
                )
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(
                    "Manis",
                    style = ManisType.sectionTitle.copy(fontSize = 16.5.sp),
                    color = colors.textPrimary,
                )
                ManisMeta(UpdatesCopy.androidExperimentalVersion(currentVersion))
            }
        }
        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
        SettingsValueRow(t(UpdatesCopy.KERNEL_LABEL), value = "Mihomo v1.19.33")
        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
        SettingsValueRow(t(UpdatesCopy.APP_LICENSE_LABEL), value = "Apache-2.0")
        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
        SettingsValueRow(t(UpdatesCopy.CORE_LICENSE_LABEL), value = "GPL-3.0")
        SettingsInsetDivider(startIndent = ManisDimens.spaceLg)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 54.dp)
                .clickable { openRelease(context, RELEASE_PAGE, onMessage) }
                .padding(horizontal = ManisDimens.spaceLg),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(ManisDimens.spaceMd),
        ) {
            Text(
                t(UpdatesCopy.VIEW_GITHUB_RELEASE),
                modifier = Modifier.weight(1f),
                style = ManisType.body.copy(fontSize = 15.sp, fontWeight = FontWeight.Medium),
                color = colors.actionPrimary,
            )
            Icon(
                painter = painterResource(R.drawable.ic_chevron_right),
                contentDescription = null,
                modifier = Modifier.size(16.dp),
                tint = colors.textTertiary.copy(alpha = 0.6f),
            )
        }
    }
    Text(
        t(UpdatesCopy.GPL_NOTICE),
        style = ManisType.metadata.copy(fontSize = 12.5.sp, lineHeight = 18.sp),
        color = colors.textTertiary,
        modifier = Modifier.padding(horizontal = ManisDimens.spaceXs),
    )
}

@Composable
private fun UpdateActionRow(
    label: String,
    accent: Boolean,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    val colors = LocalManisColors.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 54.dp)
            .then(if (enabled) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(horizontal = ManisDimens.spaceLg),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        Text(
            label,
            style = ManisType.body.copy(fontWeight = FontWeight.Medium),
            color = when {
                !enabled -> colors.textTertiary
                accent -> colors.actionPrimary
                else -> colors.textPrimary
            },
        )
    }
}

private fun launchInstaller(context: Context, file: File, onMessage: (String) -> Unit) {
    runCatching {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "application/vnd.android.package-archive")
            clipData = ClipData.newRawUri("", uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(intent)
    }.onFailure {
        onMessage(UpdatesCopy.cannotLaunchInstaller(it.message))
    }
}

private fun openRelease(context: Context, url: String, onMessage: (String) -> Unit) {
    runCatching {
        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }.onFailure {
        onMessage(UpdatesCopy.cannotOpenBrowser(it.message))
    }
}

private fun formatSize(bytes: Long): String =
    if (bytes >= 1024 * 1024) "%.1f MB".format(bytes / 1024.0 / 1024.0) else "${bytes / 1024} KB"
