package dev.manis.app.ui

import androidx.annotation.DrawableRes
import dev.manis.app.R
import java.util.Locale

/**
 * Lightweight live bilingual helper driven by [UiPrefs.language].
 *
 * Reading `UiPrefs.language.value` inside any `@Composable` automatically triggers recomposition
 * across the entire app when the user switches between System, Simplified Chinese, and English.
 */
fun tr(zh: String, en: String): String = if (isEnglishUi()) en else zh

fun isEnglishUi(): Boolean = when (UiPrefs.language.value) {
    "en" -> true
    "zh", "zh-Hans", "zh-CN" -> false
    else -> !Locale.getDefault().language.equals("zh", ignoreCase = true)
}

fun languageDisplayLabel(pref: String): String = when (pref) {
    "en" -> "English"
    "zh", "zh-Hans", "zh-CN" -> "简体中文"
    else -> tr("跟随系统", "System")
}

fun refreshIntervalLabel(key: String): String = when (key.trim().lowercase()) {
    "1h" -> tr("每 1 小时", "Every 1h")
    "6h" -> tr("每 6 小时", "Every 6h")
    "12h" -> tr("每 12 小时", "Every 12h")
    "24h" -> tr("每 24 小时", "Every 24h")
    "7d" -> tr("每 7 天", "Every 7d")
    else -> tr("仅手动", "Manual only")
}

/** Returns the crisp 1.75dp vector drawable for a policy group icon key (zero emojis). */
@DrawableRes
fun policyIconDrawable(icon: String): Int? = when (icon.trim().lowercase()) {
    "bolt" -> R.drawable.ic_bolt
    "globe" -> R.drawable.ic_globe
    "shield" -> R.drawable.ic_shield
    "compass" -> R.drawable.ic_compass
    else -> null
}

/** Kept as an emoji-free text fallback for compact chips; prefer [policyIconDrawable]. */
fun policyIconBadge(icon: String): String = ""

fun policyIconLabel(icon: String): String = when (icon.trim().lowercase()) {
    "bolt" -> tr("闪电", "Bolt")
    "globe" -> tr("地球", "Globe")
    "shield" -> tr("盾牌", "Shield")
    "compass" -> tr("指南针", "Compass")
    else -> tr("无图标", "None")
}
