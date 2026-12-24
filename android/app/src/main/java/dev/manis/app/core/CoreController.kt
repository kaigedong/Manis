package dev.manis.app.core

import android.content.Context
import android.net.ConnectivityManager
import dev.manis.app.data.AppLogBuffer
import java.io.File
import java.security.SecureRandom

/**
 * Owns the bundled Mihomo process for the lifetime of the VPN service.
 *
 * All runtime files (`config.yaml`, `proxy_providers/`, `single_nodes/`, `tailscale/`, `core.log`)
 * live inside `ManisServiceClient.mihomoDir(context)` (`filesDir/manis/mihomo`) so `ManisService`
 * reads cached provider nodes seamlessly even while the VPN is disconnected.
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

    @Volatile
    var activeMixedPort: Int = MIXED_PORT
        private set

    fun start(context: Context, descriptor: Int): Boolean =
        renderAndRun(context, descriptor, restart = false)

    fun reload(context: Context, descriptor: Int): Boolean =
        renderAndRun(context, descriptor, restart = true)

    fun stop() {
        Native.stopCore()
        ManisServiceClient.detachLiveControllerSync()
        running = false
    }

    /** Deletes persisted `tailscaled.state` under app-private `filesDir/manis/mihomo/tailscale`. */
    fun clearTailscaleState(context: Context): Boolean {
        val stateDir = File(ManisServiceClient.mihomoDir(context), "tailscale")
        val legacyDir = File(File(context.filesDir, "mihomo"), "tailscale")
        val ok1 = if (!stateDir.exists()) true else stateDir.deleteRecursively()
        val ok2 = if (!legacyDir.exists()) true else legacyDir.deleteRecursively()
        return ok1 && ok2
    }

    /** Reads the latest `[Tailscale]` log status from Mihomo's `core.log`. */
    fun readTailscaleLogState(context: Context): TailscaleLogState {
        val logFile = File(ManisServiceClient.mihomoDir(context), "core.log")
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
                    detail = "需要认证：请输入有效的 Tailscale Auth Key 后保存，或重置设备状态重新注册。"
                }
                line.contains("set exit node failed:") -> {
                    phase = TailscaleLogPhase.Error
                    val reason = line.substringAfter("set exit node failed:").trim()
                    detail = if (reason.isEmpty()) "Exit Node 配置失败" else "Exit Node 失败：$reason"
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
            ManisServiceClient.ensureInitialized(context)
            val dataDirectory = ManisServiceClient.mihomoDir(context)
            val config = File(dataDirectory, "config.yaml")

            val renderedRes = ManisServiceClient.renderAndroidConfigSync(
                dataDir = dataDirectory,
                tunFd = TUN_DESCRIPTOR,
                systemDns = systemDns(context),
            )
            val rendered = renderedRes.data
                ?: error(renderedRes.errorMessage ?: "无法编译 Mihomo 配置，请检查订阅或单节点设置")

            config.writeText(rendered.yaml)
            warnings = rendered.warnings
            activeMixedPort = rendered.mixedPort
            summary = buildString {
                append(rendered.providers)
                append(" 个订阅 · ")
                append(rendered.nodes)
                append(" 个节点 · ")
                append(rendered.rules)
                append(" 条规则")
            }

            val binary = File(context.applicationInfo.nativeLibraryDir, CORE_BINARY)
            check(binary.isFile) { "打包的 Mihomo 内核缺失（$CORE_BINARY）" }

            if (running) {
                Native.stopCore()
            }
            android.util.Log.d("Manis", "render ok summary=$summary")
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
                lastError = "Mihomo 未能启动"
                AppLogBuffer.error("Mihomo 内核未能启动")
            } else {
                ManisServiceClient.attachLiveControllerSync(
                    endpoint = "http://${controllerEndpoint()}",
                    secret = secret,
                    proxyMode = "tun",
                )
                AppLogBuffer.info(
                    if (restart) "已重载内核配置（$summary）" else "Mihomo 内核已启动（PID $pid · $summary）",
                )
            }
            running
        } catch (error: Throwable) {
            android.util.Log.w("Manis", "renderAndRun failed", error)
            lastError = error.message ?: error.javaClass.simpleName
            AppLogBuffer.error("内核配置渲染或启动失败：$lastError")
            running = false
            false
        }
    }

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
