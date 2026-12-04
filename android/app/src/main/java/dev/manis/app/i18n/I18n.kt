package dev.manis.app.i18n

import dev.manis.app.ui.UiPrefs
import java.util.Locale

enum class AppLanguage {
    English,
    SimplifiedChinese,
}

/**
 * Typed bilingual copy entry matching desktop's `LocalizedText(english, chinese)` convention.
 *
 * Keeping all natural-language copy inside `dev.manis.app.i18n` ensures UI screens, services,
 * and data layers describe semantic intent instead of embedding inline translations or hardcoded
 * Chinese strings.
 */
data class LocalizedText(
    val en: String,
    val zh: String,
) {
    fun resolve(language: AppLanguage = currentLanguage()): String = when (language) {
        AppLanguage.English -> en
        AppLanguage.SimplifiedChinese -> zh
    }
}

/**
 * Resolves the active UI language from [UiPrefs.language].
 *
 * Reading `UiPrefs.language.value` inside any `@Composable` triggers live recomposition across
 * the app when the user switches between System, Simplified Chinese, and English.
 */
fun currentLanguage(): AppLanguage = when (UiPrefs.language.value) {
    "en" -> AppLanguage.English
    "zh", "zh-Hans", "zh-CN" -> AppLanguage.SimplifiedChinese
    else -> if (Locale.getDefault().language.equals("zh", ignoreCase = true)) {
        AppLanguage.SimplifiedChinese
    } else {
        AppLanguage.English
    }
}

fun isEnglishUi(): Boolean = currentLanguage() == AppLanguage.English

/** Resolves a [LocalizedText] using the current [AppLanguage]. */
fun t(text: LocalizedText): String = text.resolve()

/** Formats a dynamic string for the active [AppLanguage]. Intended for use inside `dev.manis.app.i18n`. */
internal fun selectText(en: String, zh: String): String = when (currentLanguage()) {
    AppLanguage.English -> en
    AppLanguage.SimplifiedChinese -> zh
}
