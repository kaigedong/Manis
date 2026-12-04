package dev.manis.app.data

import android.content.Context
import dev.manis.app.i18n.CoreCopy
import dev.manis.app.i18n.t
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/** Parsed `Subscription-Userinfo` HTTP response header. */
data class SubscriptionUserInfo(
    val upload: Long? = null,
    val download: Long? = null,
    val total: Long? = null,
    val expire: Long? = null,
)

/**
 * Downloads subscriptions without the VPN and stores them where the core expects its provider
 * cache, while capturing `Subscription-Userinfo` quota/expiry metadata and `proxy-server-nameserver`
 * DoH endpoints immediately.
 */
internal object SubscriptionCache {
    private const val USER_AGENT = "clash.meta"
    private const val CONNECT_TIMEOUT_MS = 10_000
    private const val READ_TIMEOUT_MS = 15_000
    private const val MAX_BYTES = 8 * 1024 * 1024
    private const val DIRECTORY = "mihomo/proxy_providers"

    data class Result(
        val downloaded: Int,
        val nodes: Int,
        val failures: List<String>,
    )

    private data class FetchResponse(
        val body: String,
        val userInfo: SubscriptionUserInfo?,
    )

    /** Re-downloads every enabled subscription into the provider cache. */
    fun refresh(context: Context, config: MobileConfig): Result {
        val directory = File(context.filesDir, DIRECTORY).apply { mkdirs() }
        val failures = mutableListOf<String>()
        var downloaded = 0
        var nodes = 0
        val discoveredAggregate = LinkedHashSet<String>()
        val perSubscriptionUpdates = HashMap<String, Triple<SubscriptionUserInfo?, List<String>, Long>>()

        config.subscriptions.filter { it.enabled }.forEachIndexed { index, subscription ->
            val file = File(directory, fileName(subscription.url))
            val label = subscription.name.ifBlank { CoreCopy.defaultSubscriptionName(index + 1) }
            val response = runCatching { fetch(subscription.url) }
                .onFailure {
                    failures += CoreCopy.subscriptionFailure(label, it.message)
                    AppLogBuffer.warn(CoreCopy.logSubscriptionFailed(label, it.message))
                }
                .getOrNull()
            if (response != null) {
                val body = response.body
                if (!body.contains("proxies:")) {
                    failures += CoreCopy.subscriptionNotClash(label)
                } else {
                    file.writeText(body)
                    downloaded += 1
                    val count = countProxies(body)
                    nodes += count
                    val extractedDns = SubscriptionDns.extract(body)
                    discoveredAggregate += extractedDns
                    val nowSecs = System.currentTimeMillis() / 1_000L
                    perSubscriptionUpdates[subscription.url] = Triple(
                        response.userInfo,
                        extractedDns,
                        nowSecs,
                    )
                    AppLogBuffer.info(CoreCopy.logSubscriptionUpdated(label, count, extractedDns.size))
                }
            } else if (file.isFile) {
                val cached = file.readText()
                nodes += countProxies(cached)
                discoveredAggregate += SubscriptionDns.extract(cached)
            }
        }

        if (perSubscriptionUpdates.isNotEmpty()) {
            Workspace.updateMetadata { current ->
                val updatedSubs = current.subscriptions.map { sub ->
                    val update = perSubscriptionUpdates[sub.url] ?: return@map sub
                    val (info, dns, nowSecs) = update
                    sub.copy(
                        discoveredDns = dns.ifEmpty { sub.discoveredDns },
                        updatedAtEpochSecs = nowSecs,
                        uploadBytes = info?.upload ?: sub.uploadBytes,
                        downloadBytes = info?.download ?: sub.downloadBytes,
                        totalBytes = info?.total ?: sub.totalBytes,
                        expireEpochSecs = info?.expire ?: sub.expireEpochSecs,
                    )
                }
                val mergedDns = if (discoveredAggregate.isNotEmpty()) {
                    discoveredAggregate.take(MAX_PROXY_DNS_SERVERS)
                } else {
                    current.discoveredDns
                }
                current.copy(subscriptions = updatedSubs, discoveredDns = mergedDns)
            }
        }

        val expected = config.subscriptions
            .filter { it.enabled }
            .map { fileName(it.url) }
            .toSet()
        directory.listFiles()?.forEach { file ->
            if (isCacheFile(file.name) && file.name !in expected) file.delete()
        }
        return Result(downloaded, nodes, failures)
    }

    /** Removes provider files that no enabled subscription references before the core starts. */
    fun prune(context: Context, config: MobileConfig) {
        val directory = File(context.filesDir, DIRECTORY)
        if (!directory.isDirectory) return
        val expected = config.subscriptions
            .filter { it.enabled }
            .map { fileName(it.url) }
            .toSet()
        directory.listFiles()?.forEach { file ->
            if (isCacheFile(file.name) && file.name !in expected) file.delete()
        }
    }

    /** Parses `upload=123; download=456; total=789; expire=1700000000` header values. */
    internal fun parseUserInfo(header: String?): SubscriptionUserInfo? {
        if (header.isNullOrBlank()) return null
        var upload: Long? = null
        var download: Long? = null
        var total: Long? = null
        var expire: Long? = null
        for (part in header.split(';')) {
            val pair = part.split('=', limit = 2)
            if (pair.size != 2) continue
            val key = pair[0].trim().lowercase()
            val value = pair[1].trim().toDoubleOrNull()?.toLong() ?: continue
            when (key) {
                "upload" -> upload = value.coerceAtLeast(0L)
                "download" -> download = value.coerceAtLeast(0L)
                "total" -> total = value.coerceAtLeast(0L)
                "expire" -> if (value > 0L) expire = value
            }
        }
        return if (upload != null || download != null || total != null || expire != null) {
            SubscriptionUserInfo(upload = upload, download = download, total = total, expire = expire)
        } else {
            null
        }
    }

    /** Counts the top-level `proxies:` list entries without pretending to parse all of YAML. */
    internal fun countProxies(document: String): Int {
        var proxiesIndent: Int? = null
        var itemIndent: Int? = null
        var count = 0
        for (line in document.lineSequence()) {
            if (line.isBlank()) continue
            val trimmed = line.trimStart()
            if (trimmed.startsWith("#")) continue
            val indent = line.length - trimmed.length
            val active = proxiesIndent
            if (active == null) {
                if (indent == 0 && trimmed.startsWith("proxies:")) proxiesIndent = indent
                continue
            }
            if (indent <= active) break
            if (!trimmed.startsWith("-")) continue
            val item = itemIndent
            if (item == null) itemIndent = indent
            if (indent == itemIndent) count += 1
        }
        return count
    }

    /** One node of a cached subscription, as far as the provider file names it. */
    data class CachedNode(val name: String, val type: String)

    /** Lists the nodes of one subscription from its cached provider file. */
    fun cachedNodes(context: Context, url: String): List<CachedNode> {
        val file = File(File(context.filesDir, DIRECTORY), fileName(url))
        if (!file.isFile) return emptyList()
        return runCatching { parseNodes(file.readText()) }.getOrDefault(emptyList())
    }

    /** Reads the top-level `proxies:` entries and their `name`/`type` fields. */
    internal fun parseNodes(document: String): List<CachedNode> {
        val nodes = mutableListOf<CachedNode>()
        var inProxies = false
        var name: String? = null
        var type: String? = null
        fun flush() {
            if (name != null) nodes += CachedNode(name!!, type ?: "proxy")
            name = null
            type = null
        }
        for (line in document.lineSequence()) {
            val trimmed = line.trimStart()
            if (trimmed.isEmpty() || trimmed.startsWith("#")) continue
            val indent = line.length - trimmed.length
            if (!inProxies) {
                if (indent == 0 && trimmed.startsWith("proxies:")) inProxies = true
                continue
            }
            if (indent == 0) {
                flush()
                break
            }
            val startsItem = trimmed.startsWith("- ")
            val item = if (startsItem) trimmed.removePrefix("- ").trim() else trimmed
            if (startsItem) flush()
            if (item.startsWith("{")) {
                val flow = item.trim('{', '}', ' ')
                if (name == null) name = flowField(flow, "name")
                if (type == null) type = flowField(flow, "type")
                continue
            }
            val key = item.substringBefore(':', "").trim()
            val value = item.substringAfter(':', "").trim().trim('"', '\'')
            when (key) {
                "name" -> if (name == null) name = value
                "type" -> if (type == null) type = value
            }
        }
        flush()
        return nodes
    }

    private fun flowField(flow: String, field: String): String? =
        Regex("""(?:^|[,\s])${Regex.escape(field)}\s*:\s*"([^"]*)"""")
            .find(flow)?.groupValues?.get(1)
            ?: Regex("""(?:^|[,\s])${Regex.escape(field)}\s*:\s*([^,}]+)""")
                .find(flow)?.groupValues?.get(1)?.trim()?.trim('"', '\'')

    private fun fileName(url: String): String = subscriptionCachePath(url).substringAfterLast('/')

    private fun isCacheFile(name: String): Boolean =
        name.endsWith(".yaml") && (name.startsWith("sub-") || name.startsWith("subscription-"))

    private fun fetch(url: String): FetchResponse {
        val connection = URL(url).openConnection() as HttpURLConnection
        connection.connectTimeout = CONNECT_TIMEOUT_MS
        connection.readTimeout = READ_TIMEOUT_MS
        connection.instanceFollowRedirects = true
        connection.setRequestProperty("User-Agent", USER_AGENT)
        try {
            val code = connection.responseCode
            if (code !in 200..299) error("HTTP $code")
            val userInfoHeader = connection.headerFields.entries
                .firstOrNull { (k, _) -> k.equals("Subscription-Userinfo", ignoreCase = true) }
                ?.value
                ?.firstOrNull()
            val output = ByteArrayOutputStream()
            connection.inputStream.use { stream ->
                val buffer = ByteArray(16 * 1024)
                while (true) {
                    val read = stream.read(buffer)
                    if (read < 0) break
                    output.write(buffer, 0, read)
                    if (output.size() > MAX_BYTES) error(t(CoreCopy.SUBSCRIPTION_TOO_LARGE))
                }
            }
            return FetchResponse(
                body = String(output.toByteArray(), Charsets.UTF_8),
                userInfo = parseUserInfo(userInfoHeader),
            )
        } finally {
            connection.disconnect()
        }
    }
}
