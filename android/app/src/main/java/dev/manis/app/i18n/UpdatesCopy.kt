package dev.manis.app.i18n

/**
 * Bilingual copy for the Updates subpage and About sheet.
 */
object UpdatesCopy {
    val UNKNOWN_VERSION = LocalizedText("Unknown", "未知")
    val UNKNOWN_ERROR = LocalizedText("Unknown error", "未知错误")
    val INSTALL_PERMISSION_DENIED = LocalizedText(
        "Permission to install unknown apps is still disabled",
        "仍未允许安装未知应用",
    )
    val INSTALL_SETTINGS_UNAVAILABLE = LocalizedText(
        "System settings for unknown app sources could not be opened; please allow it manually in Settings",
        "系统没有开放「安装未知应用」设置页，请手动在系统设置中允许",
    )

    val SECTION_VERSION_AND_UPDATES = LocalizedText("Version & Updates", "版本与更新")
    val SECTION_VERSION_FOOTER = LocalizedText(
        "Downloads official APKs from GitHub Release and verifies the matching .sha256 before launching the system installer.",
        "从 GitHub Release 下载官方 APK，校验同名 .sha256 后才会启动系统安装器。",
    )
    val CURRENT_VERSION = LocalizedText("Current version", "当前版本")
    val STATUS = LocalizedText("Status", "状态")
    val STATUS_NOT_CHECKED = LocalizedText("Not checked", "尚未检查")
    val STATUS_CHECKING = LocalizedText("Checking…", "正在检查…")
    val STATUS_UP_TO_DATE = LocalizedText("Up to date", "已是最新版本")
    val AVAILABLE_VERSION = LocalizedText("Available version", "可用版本")
    val PACKAGE_SIZE = LocalizedText("Package size", "安装包大小")
    val DOWNLOADING = LocalizedText("Downloading", "正在下载")
    val DOWNLOADED = LocalizedText("Downloaded", "已下载")
    val CHECK_OR_DOWNLOAD_FAILED = LocalizedText("Check or download failed", "检查或下载失败")

    val SECTION_ACTIONS = LocalizedText("Actions", "操作")
    val ACTION_CHECK_UPDATES = LocalizedText("Check for updates", "检查更新")
    val ACTION_CHECKING_RELEASE = LocalizedText("Checking GitHub Release…", "正在检查 GitHub Release…")
    val ACTION_RECHECK = LocalizedText("Check again", "重新检查")
    val ACTION_VIEW_RELEASE = LocalizedText("View Release Page", "查看 Release 页面")
    val ACTION_OPEN_RELEASE = LocalizedText("Open Release Page", "打开 Release 页面")
    val ACTION_INSTALL_UPDATE = LocalizedText("Install update", "安装更新")
    val ACTION_RETRY_DOWNLOAD = LocalizedText("Retry download", "重试下载")
    val PACKAGE_CLEANED_REDOWNLOADING = LocalizedText(
        "Update package was cleared by the system; downloading again",
        "更新包已被系统清理，正在重新下载",
    )

    val KERNEL_LABEL = LocalizedText("Core", "内核")
    val APP_LICENSE_LABEL = LocalizedText("App license", "应用协议")
    val CORE_LICENSE_LABEL = LocalizedText("Core license", "内核协议")
    val VIEW_GITHUB_RELEASE = LocalizedText("View GitHub Release", "查看 GitHub Release")
    val GPL_NOTICE = LocalizedText(
        "The bundled Mihomo core includes Android compatibility patches and is distributed under GPL-3.0; patches and build scripts live in android/.",
        "Mihomo 内核含 Android 兼容补丁，随 APK 以 GPL-3.0 分发；补丁与构建脚本见仓库 android/ 目录。",
    )

    fun downloadUpdate(version: String): String = selectText(
        en = "Download update ($version)",
        zh = "下载更新（$version）",
    )

    fun downloadingProgress(progress: Int): String = selectText(
        en = "Downloading $progress%",
        zh = "下载中 $progress%",
    )

    fun androidExperimentalVersion(version: String): String = selectText(
        en = "Android Preview · $version",
        zh = "Android 实验版 · $version",
    )

    fun cannotLaunchInstaller(detail: String?): String = selectText(
        en = "Unable to launch installer: ${detail ?: t(UNKNOWN_ERROR)}",
        zh = "无法启动安装器：${detail ?: t(UNKNOWN_ERROR)}",
    )

    fun cannotOpenBrowser(detail: String?): String = selectText(
        en = "Unable to open browser: ${detail ?: t(UNKNOWN_ERROR)}",
        zh = "无法打开浏览器：${detail ?: t(UNKNOWN_ERROR)}",
    )
}
