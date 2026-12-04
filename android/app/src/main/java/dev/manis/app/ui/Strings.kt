package dev.manis.app.ui

import dev.manis.app.i18n.CommonCopy
import dev.manis.app.i18n.isEnglishUi as i18nIsEnglishUi

fun isEnglishUi(): Boolean = i18nIsEnglishUi()

fun languageDisplayLabel(pref: String): String = CommonCopy.languageDisplayLabel(pref)

fun refreshIntervalLabel(key: String): String = CommonCopy.refreshIntervalLabel(key)

fun policyIconBadge(icon: String): String = when (icon.trim().lowercase()) {
    "bolt" -> "⚡"
    "globe" -> "🌐"
    "shield" -> "🛡"
    "compass" -> "🧭"
    else -> ""
}

fun policyIconLabel(icon: String): String = CommonCopy.policyIconLabel(icon)
