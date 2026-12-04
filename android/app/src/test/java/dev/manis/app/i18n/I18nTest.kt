package dev.manis.app.i18n

import dev.manis.app.ui.UiPrefs
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class I18nTest {

    @After
    fun resetLanguage() {
        UiPrefs.setLanguage("system")
    }

    @Test
    fun localizedTextResolvesAccordingToUiPrefsLanguage() {
        val sample = LocalizedText(en = "Routing Rules", zh = "分流规则")

        UiPrefs.setLanguage("en")
        assertEquals(AppLanguage.English, currentLanguage())
        assertEquals("Routing Rules", t(sample))

        UiPrefs.setLanguage("zh")
        assertEquals(AppLanguage.SimplifiedChinese, currentLanguage())
        assertEquals("分流规则", t(sample))
    }

    @Test
    fun structuredNativeCompileWarningsLocalizeInBothLanguages() {
        fun format(code: String, map: Map<String, Any?> = emptyMap()): String? =
            CoreCopy.formatCompileWarning(
                code = code,
                stringArg = { key -> map[key]?.toString().orEmpty() },
                nullableStringArg = { key -> (map[key] as? String)?.takeIf { it.isNotBlank() } },
                intArg = { key -> (map[key] as? Int) ?: 0 },
            )

        val cidr = mapOf("rule" to 4)
        val fallback = mapOf("owner_kind" to "rule_group", "owner" to "Work", "policy" to "Missing")
        val unnamedSub = mapOf("name" to null, "index" to 2)

        UiPrefs.setLanguage("en")
        assertEquals("Rule 4: invalid CIDR, ignored", format("rule_invalid_cidr", cidr))
        assertEquals(
            "Rule group Work: policy Missing does not exist; fell back to Global",
            format("missing_policy_fallback_global", fallback),
        )
        assertEquals(
            "Subscription 2: invalid subscription URL, skipped",
            format("invalid_subscription_url", unnamedSub),
        )
        assertNull(format("future_warning_code"))

        UiPrefs.setLanguage("zh")
        assertEquals("规则 4：CIDR 格式无效，已忽略", format("rule_invalid_cidr", cidr))
        assertEquals(
            "规则组 Work：策略 Missing 不存在，已改走全局组",
            format("missing_policy_fallback_global", fallback),
        )
        assertEquals(
            "订阅 2：订阅地址无效，已跳过",
            format("invalid_subscription_url", unnamedSub),
        )
        assertNull(format("future_warning_code"))
    }
}
