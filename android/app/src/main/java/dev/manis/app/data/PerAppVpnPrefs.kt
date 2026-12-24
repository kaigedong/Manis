package dev.manis.app.data

import android.content.Context
import android.content.SharedPreferences
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Per-App VPN routing strategy (device-local, never exported into portable `config.jsonc`). */
enum class PerAppVpnMode(val key: String) {
    /** Proxy all installed apps except Manis itself. */
    All("all"),

    /** Proxy all apps except Manis and the user-selected bypass list. */
    Exclude("exclude"),

    /** Proxy only the user-selected apps (never including Manis itself). */
    Include("include"),
    ;

    companion object {
        fun fromKey(raw: String?): PerAppVpnMode =
            entries.firstOrNull { it.key.equals(raw?.trim(), ignoreCase = true) } ?: All
    }
}

data class PerAppVpnConfig(
    val mode: PerAppVpnMode = PerAppVpnMode.All,
    val packages: Set<String> = emptySet(),
) {
    val activeCount: Int get() = packages.size
}

/** Result of resolving Per-App VPN preferences into Android `VpnService.Builder` allow/disallow lists. */
data class ResolvedVpnAppFilter(
    val allowedPackages: List<String>,
    val disallowedPackages: List<String>,
)

/**
 * Pure resolution function for Android `VpnService.Builder`, unit-testable on the JVM.
 *
 * Always prevents [selfPackage] from entering the TUN interface so Manis never creates a routing loop.
 */
fun resolvePerAppVpnFilter(
    config: PerAppVpnConfig,
    selfPackage: String,
    installedPackages: Set<String>? = null,
): ResolvedVpnAppFilter {
    val available = { pkg: String -> installedPackages == null || pkg in installedPackages }
    return when (config.mode) {
        PerAppVpnMode.All -> ResolvedVpnAppFilter(
            allowedPackages = emptyList(),
            disallowedPackages = listOf(selfPackage),
        )

        PerAppVpnMode.Exclude -> {
            val disallowed = linkedSetOf(selfPackage)
            config.packages
                .asSequence()
                .map(String::trim)
                .filter { it.isNotEmpty() && available(it) }
                .sorted()
                .forEach(disallowed::add)
            ResolvedVpnAppFilter(
                allowedPackages = emptyList(),
                disallowedPackages = disallowed.toList(),
            )
        }

        PerAppVpnMode.Include -> {
            val allowed = config.packages
                .asSequence()
                .map(String::trim)
                .filter { it.isNotEmpty() && it != selfPackage && available(it) }
                .sorted()
                .toList()
            if (allowed.isEmpty()) {
                // Fail-safe: if no valid allowed package is selected, fall back to excluding self only.
                ResolvedVpnAppFilter(
                    allowedPackages = emptyList(),
                    disallowedPackages = listOf(selfPackage),
                )
            } else {
                ResolvedVpnAppFilter(
                    allowedPackages = allowed,
                    disallowedPackages = emptyList(),
                )
            }
        }
    }
}

/** Device-local persistence for Android Per-App VPN rules. */
object PerAppVpnPrefs {
    private const val STORE = "manis-per-app-vpn"
    private const val MODE_KEY = "mode"
    private const val PACKAGES_KEY = "packages"

    private var prefs: SharedPreferences? = null
    private val _state = MutableStateFlow(PerAppVpnConfig())
    val state: StateFlow<PerAppVpnConfig> = _state.asStateFlow()

    fun attach(context: Context) {
        if (prefs != null) return
        val store = context.applicationContext.getSharedPreferences(STORE, Context.MODE_PRIVATE)
        prefs = store
        val mode = PerAppVpnMode.fromKey(store.getString(MODE_KEY, PerAppVpnMode.All.key))
        val pkgs = store.getStringSet(PACKAGES_KEY, emptySet())?.toSet() ?: emptySet()
        _state.value = PerAppVpnConfig(mode = mode, packages = pkgs)
    }

    fun update(context: Context, mode: PerAppVpnMode, packages: Set<String>) {
        attach(context)
        val cleaned = packages.map(String::trim).filter(String::isNotEmpty).toSet()
        _state.value = PerAppVpnConfig(mode = mode, packages = cleaned)
        prefs?.edit()
            ?.putString(MODE_KEY, mode.key)
            ?.putStringSet(PACKAGES_KEY, cleaned)
            ?.apply()
    }

    fun togglePackage(context: Context, packageName: String) {
        val current = _state.value
        val next = if (packageName in current.packages) {
            current.packages - packageName
        } else {
            current.packages + packageName
        }
        update(context, current.mode, next)
    }

    fun setMode(context: Context, mode: PerAppVpnMode) {
        update(context, mode, _state.value.packages)
    }
}
