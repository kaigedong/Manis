package dev.manis.app.core

import dev.manis.app.i18n.CoreCopy
import dev.manis.app.i18n.t
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.URL
import java.net.URLEncoder

data class ExitIpInfo(
    val ip: String,
    val country: String? = null,
    val city: String? = null,
) {
    val label: String
        get() = listOfNotNull(ip.takeIf { it.isNotBlank() }, country?.takeIf { it.isNotBlank() })
            .joinToString(" · ")
}

data class NodeInfo(
    val name: String,
    val type: String,
    val delay: Int?,
)

data class GroupInfo(
    val name: String,
    val type: String,
    val now: String?,
    val all: List<String>,
    val hidden: Boolean = false,
)

data class ConnectionInfo(
    val id: String,
    val host: String,
    val sniffHost: String = "",
    val destinationIp: String = "",
    val remoteDestination: String = "",
    val destinationPort: String = "",
    val network: String = "",
    val process: String = "",
    val processPath: String = "",
    val rule: String = "",
    val rulePayload: String = "",
    val chains: List<String> = emptyList(),
    val upload: Long = 0L,
    val download: Long = 0L,
    val start: String = "",
) {
    /**
     * Most informative target host reported by Mihomo, matching desktop
     * `ConnectionMetadata::target_host`: sniffed hostname -> host -> destinationIP -> remoteDestination.
     */
    val targetHost: String
        get() = listOf(sniffHost, host, destinationIp, remoteDestination)
            .map(String::trim)
            .firstOrNull { it.isNotEmpty() }
            .orEmpty()
}

data class ConnectionsSnapshot(
    val uploadTotal: Long,
    val downloadTotal: Long,
    val connections: List<ConnectionInfo>,
)

data class Snapshot(
    val groups: List<GroupInfo>,
    val nodes: Map<String, NodeInfo>,
    val mode: String,
    val version: String,
)

/**
 * Minimal client for the core's loopback controller.
 *
 * The controller requires the per-launch secret, so [configure] must be called with
 * [CoreController.secret] before any request.
 */
internal object ControllerApi {
    private const val BASE = "http://127.0.0.1:9090"
    private const val TEST_URL = "https://www.gstatic.com/generate_204"
    private val groupTypes = setOf("Selector", "URLTest", "Fallback", "LoadBalance")
    private val builtInNodes = setOf("COMPATIBLE", "PASS", "REJECT")

    private var secret: String = ""

    fun configure(secret: String) {
        this.secret = secret
    }

    suspend fun snapshot(): Snapshot = withContext(Dispatchers.IO) {
        val proxies = request("/proxies").optJSONObject("proxies") ?: JSONObject()
        val nodes = mutableMapOf<String, NodeInfo>()
        val groups = mutableListOf<GroupInfo>()
        for (name in proxies.keys()) {
            val proxy = proxies.optJSONObject(name) ?: continue
            val type = proxy.optString("type")
            nodes[name] = NodeInfo(name, type, historyDelay(proxy))
            val all = proxy.optJSONArray("all")?.let { array ->
                (0 until array.length())
                    .map(array::getString)
                    .filterNot { it in builtInNodes }
            }
            if (name == "GLOBAL") {
                continue
            }
            val hidden = proxy.optBoolean("hidden", false)
            if (type in groupTypes && !all.isNullOrEmpty() && !hidden) {
                groups += GroupInfo(
                    name = name,
                    type = type,
                    now = proxy.optString("now").takeIf { it.isNotBlank() && it != "null" },
                    all = all,
                    hidden = hidden,
                )
            }
        }
        // `/proxies` exposes group members but usually omits provider nodes. Read the provider
        // snapshots too so the source cards can show their last delay instead of a blank column.
        runCatching { request("/providers/proxies").optJSONObject("providers") }
            .getOrNull()
            ?.let { providers ->
                for (providerName in providers.keys()) {
                    val provider = providers.optJSONObject(providerName) ?: continue
                    val providerNodes = provider.optJSONArray("proxies") ?: continue
                    for (index in 0 until providerNodes.length()) {
                        val node = providerNodes.optJSONObject(index) ?: continue
                        val name = node.optString("name").takeIf { it.isNotBlank() } ?: continue
                        if (name in nodes) continue
                        nodes[name] = NodeInfo(
                            name = name,
                            type = node.optString("type"),
                            delay = historyDelay(node),
                        )
                    }
                }
            }
        val mode = request("/configs").optString("mode", "rule")
        val version = request("/version").optString("version", "")
        Snapshot(
            groups.sortedWith(compareBy({ it.name != "__MANIS_GLOBAL__" }, { it.name })),
            nodes,
            mode,
            version,
        )
    }

    suspend fun select(group: String, name: String) = withContext(Dispatchers.IO) {
        configure(CoreController.secret)
        request(
            "/proxies/${encode(group)}",
            method = "PUT",
            body = JSONObject(mapOf("name" to name)).toString(),
        )
        Unit
    }

    suspend fun setMode(mode: String) = withContext(Dispatchers.IO) {
        request(
            "/configs",
            method = "PATCH",
            body = JSONObject(mapOf("mode" to mode)).toString(),
        )
        Unit
    }

    /** Health-checks one proxy; returns null when it cannot reach the test URL. */
    suspend fun testNode(name: String): Int? = withContext(Dispatchers.IO) {
        configure(CoreController.secret)
        val result = request(
            "/proxies/${encode(name)}/delay?url=${encode(TEST_URL)}&timeout=5000",
        )
        result.optInt("delay", 0).takeIf { it > 0 }
    }

    /** Runs the built-in health check for one group and returns per-node delays. */
    suspend fun testGroup(group: String): Map<String, Int> = withContext(Dispatchers.IO) {
        configure(CoreController.secret)
        val result = request(
            "/group/${encode(group)}/delay?url=${encode(TEST_URL)}&timeout=5000",
        )
        buildMap {
            for (name in result.keys()) {
                val delay = result.optInt(name, 0)
                if (delay > 0) put(name, delay)
            }
        }
    }

    /**
     * Re-downloads every HTTP subscription provider and returns a summary for the UI.
     *
     * The core keeps provider data across restarts, so a reload alone would keep serving the cached
     * node list; this asks it to fetch the subscription again right now.
     */
    suspend fun refreshSubscriptions(): String = withContext(Dispatchers.IO) {
        val providers = request("/providers/proxies").optJSONObject("providers") ?: JSONObject()
        val names = providers.keys().asSequence()
            .filter { name ->
                providers.optJSONObject(name)?.optString("vehicleType").equals("HTTP", ignoreCase = true)
            }
            .toList()
        if (names.isEmpty()) error(t(CoreCopy.NO_REFRESHABLE_SUBSCRIPTIONS))

        val failures = mutableListOf<String>()
        for (name in names) {
            runCatching { request("/providers/proxies/${encode(name)}", method = "PUT") }
                .onFailure { error -> failures += CoreCopy.subscriptionRefreshFailure(name, error.message) }
        }
        when {
            failures.isEmpty() -> CoreCopy.subscriptionsRefreshed(names.size)
            failures.size < names.size -> CoreCopy.subscriptionsPartialFailure(failures.first())
            else -> error(failures.first())
        }
    }

    suspend fun connections(): ConnectionsSnapshot = withContext(Dispatchers.IO) {
        configure(CoreController.secret)
        val json = request("/connections")
        val items = mutableListOf<ConnectionInfo>()
        val array = json.optJSONArray("connections")
        if (array != null) {
            for (index in 0 until array.length()) {
                val item = array.getJSONObject(index)
                val metadata = item.optJSONObject("metadata") ?: continue
                val chains = mutableListOf<String>()
                item.optJSONArray("chains")?.let { chain ->
                    for (at in 0 until chain.length()) {
                        val stage = if (chain.isNull(at)) "" else chain.optString(at).trim()
                        if (stage.isNotEmpty()) chains += stage
                    }
                }
                items += ConnectionInfo(
                    id = item.stringOrEmpty("id"),
                    host = metadata.stringOrEmpty("host"),
                    sniffHost = metadata.stringOrEmpty("sniffHost"),
                    destinationIp = metadata.stringOrEmpty("destinationIP"),
                    remoteDestination = metadata.stringOrEmpty("remoteDestination"),
                    destinationPort = metadata.stringOrEmpty("destinationPort"),
                    network = metadata.stringOrEmpty("network"),
                    process = metadata.stringOrEmpty("process"),
                    processPath = metadata.stringOrEmpty("processPath"),
                    rule = item.stringOrEmpty("rule"),
                    rulePayload = item.stringOrEmpty("rulePayload"),
                    chains = chains,
                    upload = item.optLong("upload"),
                    download = item.optLong("download"),
                    start = item.stringOrEmpty("start"),
                )
            }
        }
        ConnectionsSnapshot(
            uploadTotal = json.optLong("uploadTotal"),
            downloadTotal = json.optLong("downloadTotal"),
            connections = items,
        )
    }

    /** Closes one active connection by its Mihomo connection ID. */
    suspend fun closeConnection(id: String) = withContext(Dispatchers.IO) {
        configure(CoreController.secret)
        request("/connections/${encode(id)}", method = "DELETE")
        Unit
    }

    /** Closes all active connections currently tracked by Mihomo. */
    suspend fun closeAllConnections() = withContext(Dispatchers.IO) {
        configure(CoreController.secret)
        request("/connections", method = "DELETE")
        Unit
    }

    /** Queries Mihomo's `/dns/query` endpoint and returns resolved IP answers. */
    suspend fun queryDns(
        name: String,
        type: String = "A",
        readTimeoutMs: Int = 5_000,
    ): List<String> = withContext(Dispatchers.IO) {
        configure(CoreController.secret)
        val json = request(
            "/dns/query?name=${encode(name)}&type=${encode(type)}",
            readTimeoutMs = readTimeoutMs,
        )
        val answers = json.optJSONArray("Answer") ?: return@withContext emptyList()
        buildList {
            for (index in 0 until answers.length()) {
                val item = answers.optJSONObject(index) ?: continue
                val recordType = item.optInt("type", 0)
                if (recordType == 1 || recordType == 28) {
                    val data = item.stringOrEmpty("data")
                    if (data.isNotEmpty()) add(data)
                }
            }
        }
    }

    /**
     * Wakes Mihomo's native `tailscale` outbound via `tailscale://Tailscale` MagicDNS and returns
     * this device's assigned Tailscale IP (`100.64.0.0/10` or `fd7a:115c:a1e0::/48`).
     */
    suspend fun probeTailscaleIp(hostname: String): String? {
        val v4 = runCatching { queryDns(hostname, "A", readTimeoutMs = 12_000) }
            .getOrDefault(emptyList())
        v4.firstOrNull(::isTailscaleIpv4)?.let { return it }
        val v6 = runCatching { queryDns(hostname, "AAAA", readTimeoutMs = 12_000) }
            .getOrDefault(emptyList())
        return v6.firstOrNull(::isTailscaleIpv6)
    }

    private fun isTailscaleIpv4(ip: String): Boolean {
        val parts = ip.split('.')
        if (parts.size != 4) return false
        val first = parts[0].toIntOrNull() ?: return false
        val second = parts[1].toIntOrNull() ?: return false
        return first == 100 && (second and 0xc0) == 64
    }

    private fun isTailscaleIpv6(ip: String): Boolean =
        ip.lowercase().startsWith("fd7a:115c:a1e0:")

    /**
     * Probes the current public exit IP through the local Mihomo mixed HTTP proxy so the user can
     * verify which IP/region their active exit reaches.
     */
    suspend fun probeExitIp(mixedPort: Int = CoreController.MIXED_PORT): ExitIpInfo = withContext(Dispatchers.IO) {
        val proxy = Proxy(Proxy.Type.HTTP, InetSocketAddress("127.0.0.1", mixedPort))
        val endpoints = listOf(
            "https://ipinfo.io/json",
            "https://api.ipify.org?format=json",
        )
        var lastErr: Throwable? = null
        for (endpoint in endpoints) {
            val result = runCatching {
                val conn = URL(endpoint).openConnection(proxy) as HttpURLConnection
                conn.connectTimeout = 4_000
                conn.readTimeout = 6_000
                conn.setRequestProperty("Accept", "application/json")
                conn.setRequestProperty("User-Agent", "Manis-Android")
                try {
                    if (conn.responseCode !in 200..299) error("HTTP ${conn.responseCode}")
                    val text = conn.inputStream.bufferedReader().use { it.readText() }
                    val json = JSONObject(text)
                    val ip = json.optString("ip").trim()
                    if (ip.isEmpty()) error(t(CoreCopy.EXIT_IP_EMPTY))
                    ExitIpInfo(
                        ip = ip,
                        country = json.optString("country").takeIf { it.isNotBlank() && it != "null" },
                        city = json.optString("city").takeIf { it.isNotBlank() && it != "null" },
                    )
                } finally {
                    conn.disconnect()
                }
            }
            if (result.isSuccess) return@withContext result.getOrThrow()
            lastErr = result.exceptionOrNull()
        }
        throw lastErr ?: IllegalStateException(t(CoreCopy.EXIT_IP_PROBE_FAILED))
    }

    private fun JSONObject.stringOrEmpty(key: String): String =
        if (isNull(key)) "" else optString(key).trim()

    private fun historyDelay(proxy: JSONObject): Int? {
        val history = proxy.optJSONArray("history") ?: return null
        if (history.length() == 0) return null
        return history.getJSONObject(history.length() - 1).optInt("delay", 0).takeIf { it > 0 }
    }

    private fun encode(value: String): String =
        URLEncoder.encode(value, "UTF-8").replace("+", "%20")

    private fun request(
        path: String,
        method: String = "GET",
        body: String? = null,
        readTimeoutMs: Int? = null,
    ): JSONObject {
        val connection = URL("$BASE$path").openConnection() as HttpURLConnection
        connection.requestMethod = method
        connection.connectTimeout = 3_000
        connection.readTimeout = readTimeoutMs ?: if (path.contains("/delay")) 15_000 else 5_000
        connection.setRequestProperty("Authorization", "Bearer $secret")
        if (body != null) {
            connection.doOutput = true
            connection.setRequestProperty("Content-Type", "application/json")
            connection.outputStream.use { it.write(body.toByteArray()) }
        }
        try {
            val code = connection.responseCode
            val stream = if (code in 200..299) connection.inputStream else connection.errorStream
            val text = stream?.bufferedReader()?.use { it.readText() }.orEmpty()
            if (code !in 200..299) {
                // The core reports why a dial failed; keep it instead of only the status code.
                val detail = runCatching { JSONObject(text).optString("message") }
                    .getOrNull()
                    ?.takeIf { it.isNotBlank() && it != "null" }
                error(CoreCopy.controllerError(code, detail))
            }
            return if (text.isBlank()) JSONObject() else JSONObject(text)
        } finally {
            connection.disconnect()
        }
    }
}
