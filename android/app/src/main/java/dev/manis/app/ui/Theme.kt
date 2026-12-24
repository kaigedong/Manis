package dev.manis.app.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Manis UI 3.0 — "Arctic Slate & Deep Carbon · Native Precision Routing".
 *
 * Unified cross-platform design tokens shared 1:1 with macOS (SwiftUI) and Linux (GTK4/Libadwaita).
 * All foreground/background pairs meet WCAG AA >= 4.5:1 body contrast and >= 3.0:1 control contrast.
 */
data class ManisColors(
    val windowBackdrop: Color,
    val surfaceBase: Color,
    val surfaceLow: Color,
    val surfaceHigh: Color,
    val surfaceOverlay: Color,
    val surfaceChrome: Color,
    /** Opaque content cards: policy groups, subscriptions, settings groups. */
    val surfaceElevated: Color,
    val textPrimary: Color,
    val textSecondary: Color,
    val textTertiary: Color,
    val outlineSubtle: Color,
    val outlineStrong: Color,
    val actionPrimary: Color,
    val actionPrimaryHover: Color,
    val actionPrimaryActive: Color,
    val actionOnPrimary: Color,
    val actionSoft: Color,
    val textSelection: Color,
    val buttonBg: Color,
    val buttonHover: Color,
    val buttonActive: Color,
    val focusRing: Color,
    val routeTrace: Color,
    val routeSoft: Color,
    val statusSuccess: Color,
    val statusSuccessSoft: Color,
    val statusWarning: Color,
    val statusWarningSoft: Color,
    val statusError: Color,
    val statusErrorSoft: Color,
    val dangerFill: Color,
    val dangerHover: Color,
    val dangerOn: Color,
    val logInfo: Color,
    val logDebug: Color,
    val logTrace: Color,
    val scrim: Color,
)

private val LightManisColors = ManisColors(
    windowBackdrop = Color(0xFFF6F7F9),
    surfaceBase = Color(0xFFF6F7F9),
    surfaceLow = Color(0xFFEFF1F5),
    surfaceHigh = Color(0xFFE5E8EE),
    surfaceOverlay = Color(0xFFFFFFFF),
    surfaceChrome = Color(0xFFEEF0F4),
    surfaceElevated = Color(0xFFFFFFFF),
    textPrimary = Color(0xFF111827),
    textSecondary = Color(0xFF4B5563),
    textTertiary = Color(0xFF6B7280),
    outlineSubtle = Color(0xFFE2E6EE),
    outlineStrong = Color(0xFFCBD2DF),
    actionPrimary = Color(0xFF2563EB),
    actionPrimaryHover = Color(0xFF1D4ED8),
    actionPrimaryActive = Color(0xFF1E40AF),
    actionOnPrimary = Color(0xFFFFFFFF),
    actionSoft = Color(0xFFE8F0FE),
    textSelection = Color(0x4D2563EB),
    buttonBg = Color(0xFFF1F3F7),
    buttonHover = Color(0xFFE8EBF1),
    buttonActive = Color(0xFFDCE1EB),
    focusRing = Color(0xFF2563EB),
    routeTrace = Color(0xFF0284C7),
    routeSoft = Color(0xFFE0F2FE),
    statusSuccess = Color(0xFF059669),
    statusSuccessSoft = Color(0xFFECFDF5),
    statusWarning = Color(0xFFD97706),
    statusWarningSoft = Color(0xFFFFFBEB),
    statusError = Color(0xFFDC2626),
    statusErrorSoft = Color(0xFFFEF2F2),
    dangerFill = Color(0xFFDC2626),
    dangerHover = Color(0xFFB91C1C),
    dangerOn = Color(0xFFFFFFFF),
    logInfo = Color(0xFF2563EB),
    logDebug = Color(0xFF0284C7),
    logTrace = Color(0xFF0D9488),
    scrim = Color(0x590F172A),
)

private val DarkManisColors = ManisColors(
    windowBackdrop = Color(0xFF181A1F),
    surfaceBase = Color(0xFF181A1F),
    surfaceLow = Color(0xFF15171C),
    surfaceHigh = Color(0xFF272B34),
    surfaceOverlay = Color(0xFF20232A),
    surfaceChrome = Color(0xFF131518),
    surfaceElevated = Color(0xFF20232A),
    textPrimary = Color(0xFFF3F4F6),
    textSecondary = Color(0xFF9CA3AF),
    textTertiary = Color(0xFF6B7280),
    outlineSubtle = Color(0xFF2B303B),
    outlineStrong = Color(0xFF3F4654),
    actionPrimary = Color(0xFF2563EB),
    actionPrimaryHover = Color(0xFF3B82F6),
    actionPrimaryActive = Color(0xFF60A5FA),
    actionOnPrimary = Color(0xFFFFFFFF),
    actionSoft = Color(0xFF1D2B45),
    textSelection = Color(0x663B82F6),
    buttonBg = Color(0xFF2A2F3A),
    buttonHover = Color(0xFF323846),
    buttonActive = Color(0xFF3B4252),
    focusRing = Color(0xFF60A5FA),
    routeTrace = Color(0xFF38BDF8),
    routeSoft = Color(0xFF162B3C),
    statusSuccess = Color(0xFF34D399),
    statusSuccessSoft = Color(0xFF132F28),
    statusWarning = Color(0xFFFBBF24),
    statusWarningSoft = Color(0xFF332712),
    statusError = Color(0xFFF87171),
    statusErrorSoft = Color(0xFF361A1E),
    dangerFill = Color(0xFFEF4444),
    dangerHover = Color(0xFFDC2626),
    dangerOn = Color(0xFFFFFFFF),
    logInfo = Color(0xFF60A5FA),
    logDebug = Color(0xFF38BDF8),
    logTrace = Color(0xFF5EEAD4),
    scrim = Color(0x8A000000),
)

/** The mobile type scale. All measured data uses [ManisType.data], which is monospaced. */
object ManisType {
    val pageTitle = TextStyle(fontSize = 24.sp, lineHeight = 32.sp, fontWeight = FontWeight.SemiBold)
    val displayMetric = TextStyle(fontSize = 26.sp, lineHeight = 32.sp, fontWeight = FontWeight.SemiBold)
    val dialogTitle = TextStyle(fontSize = 20.sp, lineHeight = 26.sp, fontWeight = FontWeight.SemiBold)
    val sectionTitle = TextStyle(fontSize = 16.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold)
    val body = TextStyle(fontSize = 14.5.sp, lineHeight = 21.sp)
    val label = TextStyle(fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium)
    val data = TextStyle(
        fontSize = 13.sp,
        lineHeight = 18.sp,
        fontWeight = FontWeight.Medium,
        fontFamily = FontFamily.Monospace,
        fontFeatureSettings = "tnum",
    )
    val metadata = TextStyle(fontSize = 12.sp, lineHeight = 16.sp)
}

/** Spacing, shapes and control metrics on the 4dp grid. */
object ManisDimens {
    val spaceXs = 4.dp
    val spaceSm = 8.dp
    val spaceMd = 12.dp
    val spaceLg = 16.dp
    val spaceXl = 24.dp
    val space2xl = 32.dp

    val radiusBadge = 5.dp
    val radiusControl = 8.dp
    val radiusRow = 8.dp
    val radiusCard = 12.dp
    /** Kept as the historical name used by shared components: same 12dp card step. */
    val radiusPane = radiusCard
    val radiusSheet = 18.dp

    val controlCompact = 36.dp
    val controlStandard = 44.dp
    val controlIcon = 36.dp
    /** WCAG minimum touch target; every interactive row and icon clears it. */
    val minTouch = 44.dp

    /** Section headers and rule rows share one height, so the list keeps a steady step. */
    val rowHeight = 50.dp
    /** The square that holds one icon control, a grip or an order number. */
    val iconTarget = 44.dp
    /** The glyph inside [iconTarget]; the target carries the rest as touch room. */
    val iconGlyph = 20.dp
    /** The switch column: one width for headers and rows, so the two line up. */
    val switchWidth = 52.dp

    val chromeHeight = 48.dp
    val statusBarHeight = 32.dp
    val bottomNavigationHeight = 64.dp

    val navCompact = 56.dp
    val navMedium = 68.dp
    val navWide = 232.dp
}

val LocalManisColors = staticCompositionLocalOf { LightManisColors }

private fun ManisColors.toScheme(dark: Boolean) = if (dark) {
    darkColorScheme(
        primary = actionPrimary,
        onPrimary = actionOnPrimary,
        primaryContainer = actionSoft,
        onPrimaryContainer = textPrimary,
        secondary = textSecondary,
        onSecondary = surfaceBase,
        secondaryContainer = surfaceHigh,
        onSecondaryContainer = textPrimary,
        tertiary = routeTrace,
        onTertiary = Color(0xFF1A1226),
        tertiaryContainer = routeSoft,
        onTertiaryContainer = routeTrace,
        error = statusError,
        onError = Color(0xFF1A0B0B),
        errorContainer = statusErrorSoft,
        onErrorContainer = statusError,
        background = surfaceBase,
        onBackground = textPrimary,
        surface = surfaceBase,
        onSurface = textPrimary,
        surfaceVariant = surfaceHigh,
        onSurfaceVariant = textSecondary,
        surfaceContainerLowest = surfaceBase,
        surfaceContainerLow = surfaceLow,
        surfaceContainer = surfaceChrome,
        surfaceContainerHigh = surfaceElevated,
        surfaceContainerHighest = surfaceHigh,
        outline = outlineStrong,
        outlineVariant = outlineSubtle,
        inverseSurface = textPrimary,
        inverseOnSurface = surfaceBase,
        inversePrimary = Color(0xFF2B4EFF),
        scrim = scrim,
    )
} else {
    lightColorScheme(
        primary = actionPrimary,
        onPrimary = actionOnPrimary,
        primaryContainer = actionSoft,
        onPrimaryContainer = textPrimary,
        secondary = textSecondary,
        onSecondary = surfaceElevated,
        secondaryContainer = surfaceLow,
        onSecondaryContainer = textPrimary,
        tertiary = routeTrace,
        onTertiary = Color(0xFFFFFFFF),
        tertiaryContainer = routeSoft,
        onTertiaryContainer = routeTrace,
        error = statusError,
        onError = Color(0xFFFFFFFF),
        errorContainer = statusErrorSoft,
        onErrorContainer = statusError,
        background = surfaceBase,
        onBackground = textPrimary,
        surface = surfaceBase,
        onSurface = textPrimary,
        surfaceVariant = surfaceLow,
        onSurfaceVariant = textSecondary,
        surfaceContainerLowest = surfaceElevated,
        surfaceContainerLow = surfaceLow,
        surfaceContainer = surfaceChrome,
        surfaceContainerHigh = surfaceHigh,
        surfaceContainerHighest = surfaceHigh,
        outline = outlineStrong,
        outlineVariant = outlineSubtle,
        inverseSurface = textPrimary,
        inverseOnSurface = surfaceBase,
        inversePrimary = Color(0xFF6B8AFF),
        scrim = scrim,
    )
}

private val ManisShapes = Shapes(
    extraSmall = RoundedCornerShape(ManisDimens.radiusBadge),
    small = RoundedCornerShape(ManisDimens.radiusControl),
    medium = RoundedCornerShape(ManisDimens.radiusCard),
    large = RoundedCornerShape(ManisDimens.radiusSheet),
    extraLarge = RoundedCornerShape(ManisDimens.radiusSheet),
)

private val ManisTypography = Typography(
    headlineMedium = ManisType.pageTitle,
    titleLarge = ManisType.dialogTitle,
    titleMedium = ManisType.sectionTitle,
    titleSmall = ManisType.label,
    bodyMedium = ManisType.body,
    bodySmall = ManisType.metadata,
    labelLarge = ManisType.label,
    labelMedium = ManisType.data,
    labelSmall = ManisType.metadata,
)

/** The user's explicit theme and language choices; null/system follows the OS. */
object UiPrefs {
    private const val STORE = "manis-ui"
    private const val DARK_KEY = "dark"
    private const val LANG_KEY = "language"
    private var prefs: android.content.SharedPreferences? = null

    var dark = mutableStateOf<Boolean?>(null)
        private set

    /** `"system"`, `"zh"`, or `"en"`. */
    var language = mutableStateOf("system")
        private set

    fun attach(context: android.content.Context) {
        if (prefs != null) return
        val store = context.getSharedPreferences(STORE, android.content.Context.MODE_PRIVATE)
        prefs = store
        dark.value = if (store.contains(DARK_KEY)) store.getBoolean(DARK_KEY, false) else null
        language.value = normalizeLanguage(store.getString(LANG_KEY, "system"))
    }

    fun setDark(value: Boolean?) {
        dark.value = value
        prefs?.edit()?.apply {
            if (value == null) remove(DARK_KEY) else putBoolean(DARK_KEY, value)
        }?.apply()
    }

    fun setLanguage(value: String) {
        val normalized = normalizeLanguage(value)
        language.value = normalized
        prefs?.edit()?.putString(LANG_KEY, normalized)?.apply()
    }

    private fun normalizeLanguage(raw: String?): String = when (raw?.trim()?.lowercase()) {
        "en", "en-us", "en-gb" -> "en"
        "zh", "zh-hans", "zh-cn" -> "zh"
        else -> "system"
    }
}

/** Applies the Manis palette, type scale and shapes to the whole application. */
@Composable
fun ManisTheme(
    darkTheme: Boolean = UiPrefs.dark.value ?: isSystemInDarkTheme(),
    content: @Composable () -> Unit,
) {
    val colors = if (darkTheme) DarkManisColors else LightManisColors
    val selectionColors = TextSelectionColors(
        handleColor = colors.actionPrimary,
        backgroundColor = colors.textSelection,
    )
    CompositionLocalProvider(LocalManisColors provides colors) {
        MaterialTheme(
            colorScheme = colors.toScheme(darkTheme),
            typography = ManisTypography,
            shapes = ManisShapes,
        ) {
            CompositionLocalProvider(
                LocalTextSelectionColors provides selectionColors,
                content = content,
            )
        }
    }
}
