package dev.manis.app.i18n

/**
 * Bilingual copy for the JSONC Config Backup & Editor subpage.
 */
object ConfigEditorCopy {
    val TITLE = LocalizedText("Config Backup & Editor", "配置备份与编辑")
    val INVALID_FORMAT = LocalizedText("Invalid configuration format", "配置格式无效")
    val IMPORTED_AND_APPLIED = LocalizedText("Configuration imported and applied", "配置已导入并生效")
    val COPY_ALL = LocalizedText("Copy All", "复制全部")
    val COPIED_JSONC = LocalizedText("Cross-platform JSONC copied", "已复制跨平台 JSONC 配置")
    val PASTE_REPLACE = LocalizedText("Paste Replace", "粘贴替换")
    val CLIPBOARD_EMPTY = LocalizedText("Clipboard is empty", "剪贴板为空")

    val PREVIEW_HEADER = LocalizedText("Validated · Import Preview", "校验通过 · 变更预览")
    val PREVIEW_FOOTER = LocalizedText(
        "Applying replaces the local workspace and refreshes subscription & remote rule caches.",
        "确认应用后将覆盖本地工作区，并自动拉取订阅与远程规则集缓存。",
    )
    val FORMAT = LocalizedText("Format", "格式")
    val SUBSCRIPTIONS_AND_NODES = LocalizedText("Subscriptions / Nodes", "订阅 / 手动节点")
    val POLICY_GROUPS = LocalizedText("Policy Groups", "策略组")
    val RULE_GROUPS_AND_REMOTE_RULES = LocalizedText(
        "Rule Groups / Remote Rules",
        "本地规则组 / 远程规则集",
    )
    val RULES_AND_CUSTOM_DOH = LocalizedText("Rules / Custom DoH", "规则条数 / 自定义 DoH")
    val BACK_TO_EDIT = LocalizedText("Back to Edit", "返回编辑")
    val APPLYING = LocalizedText("Applying…", "应用中…")
    val APPLY_AND_RELOAD = LocalizedText("Apply & Reload", "确认覆盖并应用")
    val VALIDATION_FAILED = LocalizedText("Validation Failed", "配置校验失败")

    val EDITOR_HEADER = LocalizedText(
        "JSONC Editor (Desktop-Compatible)",
        "JSONC 编辑器（与桌面端互通）",
    )
    val EDITOR_FOOTER = LocalizedText(
        "Supports desktop manis-config-v1 JSONC (comments & trailing commas) and legacy Android workspace.json. Contains sensitive subscription URLs and node credentials.",
        "支持桌面端导出的 manis-config-v1 JSONC（含注释与尾逗号）及旧版安卓 workspace.json。包含订阅链接与节点密钥，请妥善保管。",
    )
    val RESET = LocalizedText("Reset", "重置当前")
    val VALIDATE_AND_PREVIEW = LocalizedText("Validate & Preview", "校验并预览")

    fun logImportedConfig(format: String): String = selectText(
        en = "Imported configuration from $format and reloaded core",
        zh = "已从 $format 导入配置并重载内核",
    )
}
