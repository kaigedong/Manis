package dev.manis.app.core

import android.content.Context
import android.net.ConnectivityManager
import dev.manis.app.data.AppLogBuffer
import dev.manis.app.data.PROXY_DNS_SYSTEM
import dev.manis.app.data.ProxyDnsSourceKind
import dev.manis.app.data.RemoteRuleCache
import dev.manis.app.data.SubscriptionCache
import dev.manis.app.data.Workspace
import dev.manis.app.data.effectiveProxyDns
import dev.manis.app.i18n.CoreCopy
import dev.manis.app.i18n.t
import java.io.File
import java.security.SecureRandom
import org.json.JSONArray
import org.json.JSONObject

/**
 * Owns the bundled Mihomo process for the lifetime of the VPN service.
 *
 * The VpnService descriptor stays open in the service, so a workspace change only restarts the
 * core: the tunnel never goes down and Android keeps routing through the same interface.
 */
internal object CoreController {
    const val MIXED_PORT = 7890
    private const val TUN_DESCRIPTOR = 3
    private const val CORE_BINARY = "libmihomo.so"
    private const val CONTROLLER_PORT = 9090
    /** DNS stub the [dev.manis.app.ManisVpnService] tunnel hands to Android. */
    private const val TUNNEL_DNS = "172.19.0.2"
    private const val TUNNEL_DNS_INET6 = "fd00:1::1"

    @Volatile
    var lastError: String? = null
        private set

    @Volatile
    var warnings: List<String> = emptyList()
        private set

    @Volatile
    var running: Boolean = false
        private set

    @Volatile
    var secret: String = ""
        private set

    @Volatile
    var summary: String = ""
        private set

    fun start(context: Context, descriptor: Int): Boolean =
        renderAndRun(context, descriptor, restart = false)

    fun reload(context: Context, descriptor: Int): Boolean =
        renderAndRun(context, descriptor, restart = true)

    fun stop() {
        Native.stopCore()
        running = false
    }

    /** Deletes persisted `tailscaled.state` under app-private `filesDir/mihomo/tailscale`. */
    fun clearTailscaleState(context: Context): Boolean {
        val stateDir = File(File(context.filesDir, "mihomo"), "tailscale")
        return if (!stateDir.exists()) true else stateDir.deleteRecursively()
    }

    /** Reads the latest `[Tailscale]` log status from Mihomo's `core.log`. */
    fun readTailscaleLogState(context: Context): TailscaleLogState {
        val logFile = File(File(context.filesDir, "mihomo"), "core.log")
        if (!logFile.isFile) return TailscaleLogState()
        val tail = runCatching {
            val maxBytes = 128 * 1024L
            val length = logFile.length()
            val from = (length - maxBytes).coerceAtLeast(0L)
            java.io.RandomAccessFile(logFile, "r").use { handle ->
                handle.seek(from)
                val bytes = ByteArray((length - from).toInt())
                handle.readFully(bytes)
                bytes.toString(Charsets.UTF_8).lineSequence().toList()
            }
        }.getOrDefault(emptyList())
        var phase = TailscaleLogPhase.Unknown
        var detail: String? = null
        for (line in tail) {
            if (!line.contains("[Tailscale]")) continue
            when {
                line.contains("AuthLoop: state is Running") -> {
                    phase = TailscaleLogPhase.Connected
                    detail = null
                }
                line.contains("To start this tsnet server") ||
                    line.contains("NeedsLogin") ||
                    line.contains("NeedsMachineAuth") -> {
                    phase = TailscaleLogPhase.NeedsAuth
                    detail = t(CoreCopy.TAILSCALE_NEEDS_AUTH)
                }
                line.contains("set exit node failed:") -> {
                    phase = TailscaleLogPhase.Error
                    val reason = line.substringAfter("set exit node failed:").trim()
                    detail = CoreCopy.tailscaleExitNodeFailed(reason)
                }
                line.contains("tsnet starting with hostname") -> {
                    if (phase != TailscaleLogPhase.Connected) {
                        phase = TailscaleLogPhase.Connecting
                    }
                }
            }
        }
        return TailscaleLogState(phase = phase, detail = detail)
    }

    fun controllerEndpoint(): String = "127.0.0.1:$CONTROLLER_PORT"

    private fun renderAndRun(context: Context, descriptor: Int, restart: Boolean): Boolean {
        lastError = null
        android.util.Log.d("Manis", "renderAndRun restart=$restart")
        return try {
            val dataDirectory = File(context.filesDir, "mihomo").apply { mkdirs() }
            val config = File(dataDirectory, "config.yaml")
            // Drop provider caches that no longer belong to the enabled subscription at this index;
            // Mihomo will fetch the correct URL instead of loading another airport's nodes.
            val currentConfig = Workspace.config.value
            SubscriptionCache.prune(context, currentConfig)
            RemoteRuleCache.prune(context, currentConfig)
            val document = JSONObject(currentConfig.toJson())
            // Inject cached remote rule list contents so manis-android compiles them into Mihomo YAML.
            document.optJSONArray("remote_rule_sources")?.let { sources ->
                for (i in 0 until sources.length()) {
                    val item = sources.optJSONObject(i) ?: continue
                    val id = item.optString("id")
                    if (id.isNotBlank()) {
                        item.put("content", RemoteRuleCache.readContent(context, id))
                    }
                }
            }
            val effectiveDns = effectiveProxyDns(currentConfig)
            val customOrDiscovered = when (effectiveDns.source) {
                ProxyDnsSourceKind.Custom -> effectiveDns.enabledUrls
                ProxyDnsSourceKind.Subscription -> effectiveDns.enabledUrls
                ProxyDnsSourceKind.Default -> emptyList()
            }
            if (customOrDiscovered.isNotEmpty()) {
                document.put("system_dns", JSONArray(customOrDiscovered))
            } else if (currentConfig.proxyDns == PROXY_DNS_SYSTEM) {
                val resolvers = systemDns(context)
                if (resolvers.isNotEmpty()) {
                    document.put("system_dns", JSONArray(resolvers))
                }
            }
            val envelope = Native.renderConfig(document.toString(), TUN_DESCRIPTOR)
            val rendered = JSONObject(envelope)
            config.writeText(rendered.getString("yaml"))
            val rawWarnings = rendered.optJSONArray("warnings")?.let { array ->
                (0 until array.length()).map(array::getString)
            } ?: emptyList()
            warnings = rendered.optJSONArray("warning_items")?.let { array ->
                (0 until array.length()).mapNotNull { index ->
                    val item = array.optJSONObject(index)
                    item?.let(CoreCopy::formatCompileWarning) ?: rawWarnings.getOrNull(index)
                }
            } ?: rawWarnings
            summary = CoreCopy.runtimeSummary(
                providers = rendered.optInt("providers"),
                nodes = rendered.optInt("nodes"),
                rules = rendered.optInt("rules"),
            )

            val binary = File(context.applicationInfo.nativeLibraryDir, CORE_BINARY)
            check(binary.isFile) { CoreCopy.coreBinaryMissing(CORE_BINARY) }

            // Android can restart the foreground service (for example after an install); never
            // leave the previous core running when a new one is started.
            if (running) {
                Native.stopCore()
            }
            android.util.Log.d("Manis", "render ok rules=${rendered.optInt("rules")}")
            secret = randomSecret()
            val pid = Native.startCore(
                binary.absolutePath,
                dataDirectory.absolutePath,
                config.absolutePath,
                secret,
                descriptor,
            )
            android.util.Log.d("Manis", "core pid=$pid")
            running = pid > 0
            if (!running) {
                lastError = t(CoreCopy.CORE_FAILED_TO_START)
                AppLogBuffer.error(t(CoreCopy.CORE_LOG_FAILED_TO_START))
            } else {
                AppLogBuffer.info(
                    if (restart) CoreCopy.logCoreReloaded(summary) else CoreCopy.logCoreStarted(pid, summary),
                )
            }
            running
        } catch (error: Throwable) {
            android.util.Log.w("Manis", "renderAndRun failed", error)
            lastError = error.message ?: error.javaClass.simpleName
            AppLogBuffer.error(CoreCopy.logCoreRenderOrStartFailed(lastError))
            running = false
            false
        }
    }

    /**
     * Resolvers of the active network, used only when the user asks the core to resolve proxy
     * hostnames the way the phone does. A carrier or hotel resolver often answers an airport's
     * node domain with a blocked address, which is why encrypted DNS stays the default.
     *
     * The tunnel's own stub is dropped: the core bypasses the tunnel, so it has no route to an
     * address that only exists on the tunnel interface.
     */
    private fun systemDns(context: Context): List<String> {
        val manager = context.getSystemService(ConnectivityManager::class.java) ?: return emptyList()
        val network = manager.activeNetwork ?: return emptyList()
        val properties = manager.getLinkProperties(network) ?: return emptyList()
        return properties.dnsServers
            .mapNotNull { address -> address.hostAddress }
            .filterNot { address ->
                address.startsWith("fe80") || address == "127.0.0.1" || address == "::1" ||
                    address == TUNNEL_DNS || address == TUNNEL_DNS_INET6
            }
            .distinct()
            .take(4)
    }

    private fun randomSecret(): String {
        val bytes = ByteArray(24)
        SecureRandom().nextBytes(bytes)
        return bytes.joinToString("") { "%02x".format(it) }
    }
}

internal enum class TailscaleLogPhase {
    Unknown,
    Connecting,
    Connected,
    NeedsAuth,
    Error,
}

internal data class TailscaleLogState(
    val phase: TailscaleLogPhase = TailscaleLogPhase.Unknown,
    val detail: String? = null,
)
