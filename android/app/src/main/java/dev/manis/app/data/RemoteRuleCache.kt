package dev.manis.app.data

import android.content.Context
import dev.manis.app.i18n.CoreCopy
import dev.manis.app.i18n.t
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/** One parsed preview rule row from a cached remote QX or Clash rule list. */
data class ParsedRemoteRule(
    val kind: String,
    val value: String,
)

/**
 * Downloads, caches and parses remote QX / Clash rule lists under `filesDir/mihomo/remote_rules`.
 *
 * Mirrors desktop `StoredQxRuleSource` + `qx_cache.rs`: each source is stored by its stable ID so
 * the Rust compiler (`manis-android`) can embed its rules directly into the rendered Mihomo YAML.
 */
internal object RemoteRuleCache {
    private const val USER_AGENT = "clash.meta"
    private const val CONNECT_TIMEOUT_MS = 10_000
    private const val READ_TIMEOUT_MS = 15_000
    private const val MAX_BYTES = 4 * 1024 * 1024
    private const val DIRECTORY = "mihomo/remote_rules"

    data class RefreshResult(
        val updated: Int,
        val totalRules: Int,
        val failures: List<String>,
    )

    fun cacheFile(context: Context, id: String): File {
        val safeId = id.replace(Regex("[^A-Za-z0-9._-]"), "_")
        val dir = File(context.filesDir, DIRECTORY).apply { mkdirs() }
        return File(dir, "$safeId.list")
    }

    fun readContent(context: Context, id: String): String {
        val file = cacheFile(context, id)
        if (!file.isFile) return ""
        return runCatching { file.readText() }.getOrDefault("")
    }

    fun deleteCache(context: Context, id: String) {
        runCatching { cacheFile(context, id).delete() }
    }

    fun prune(context: Context, config: MobileConfig) {
        val dir = File(context.filesDir, DIRECTORY)
        if (!dir.isDirectory) return
        val expected = config.remoteRuleSources
            .map { "${it.id.replace(Regex("[^A-Za-z0-9._-]"), "_")}.list" }
            .toSet()
        dir.listFiles()?.forEach { file ->
            if (file.name.endsWith(".list") && file.name !in expected) {
                file.delete()
            }
        }
    }

    /** Downloads one remote rule source, caches it, and updates its count/timestamp in [Workspace]. */
    fun refreshOne(context: Context, source: RemoteRuleSourceEntry): Result<Int> = runCatching {
        val body = fetch(source.url)
        val parsed = parseRules(body)
        if (parsed.isEmpty()) error(t(CoreCopy.NO_VALID_RULES_PARSED))
        cacheFile(context, source.id).writeText(body)
        val now = System.currentTimeMillis() / 1_000L
        Workspace.updateMetadata { current ->
            current.copy(
                remoteRuleSources = current.remoteRuleSources.map { item ->
                    if (item.id == source.id) {
                        item.copy(updatedAtEpochSecs = now, ruleCount = parsed.size)
                    } else {
                        item
                    }
                },
            )
        }
        AppLogBuffer.info(CoreCopy.logRemoteRuleUpdated(source.name, parsed.size))
        parsed.size
    }.onFailure { err ->
        AppLogBuffer.warn(CoreCopy.logRemoteRuleFailed(source.name, err.message))
    }

    /** Refreshes every enabled remote rule source. */
    fun refreshAll(context: Context, config: MobileConfig): RefreshResult {
        val failures = mutableListOf<String>()
        var updated = 0
        var total = 0
        for (source in config.remoteRuleSources.filter { it.enabled }) {
            refreshOne(context, source)
                .onSuccess { count ->
                    updated += 1
                    total += count
                }
                .onFailure { err ->
                    failures += CoreCopy.remoteRuleFailure(source.name, err.message)
                }
        }
        prune(context, Workspace.config.value)
        return RefreshResult(updated, total, failures)
    }

    /** Reads parsed preview rules for UI expansion. */
    fun previewRules(context: Context, id: String, limit: Int = 200): List<ParsedRemoteRule> {
        val content = readContent(context, id)
        if (content.isBlank()) return emptyList()
        return parseRules(content, limit)
    }

    /** Parses QX and Clash `payload:` rule lists into normalized `(kind, value)` pairs. */
    internal fun parseRules(content: String, limit: Int = Int.MAX_VALUE): List<ParsedRemoteRule> {
        val rules = mutableListOf<ParsedRemoteRule>()
        for (rawLine in content.lineSequence()) {
            if (rules.size >= limit) break
            var line = rawLine.trim()
            if (line.isEmpty() ||
                line.startsWith("#") ||
                line.startsWith("//") ||
                line.startsWith(";") ||
                line.equals("payload:", ignoreCase = true)
            ) {
                continue
            }
            if (line.startsWith("-")) {
                line = line.removePrefix("-").trim()
            }
            if (line.length >= 2 &&
                ((line.startsWith('\'') && line.endsWith('\'')) ||
                    (line.startsWith('"') && line.endsWith('"')))
            ) {
                line = line.substring(1, line.length - 1).trim()
            }
            if (line.isEmpty()) continue
            val fields = line.split(',').map { it.trim() }
            val parsed = when (fields.size) {
                1 -> {
                    val item = fields[0]
                    when {
                        item.startsWith("+.") && item.length > 2 ->
                            ParsedRemoteRule("DOMAIN-SUFFIX", item.removePrefix("+."))
                        item.contains('/') ->
                            ParsedRemoteRule(if (item.contains(':')) "IP6-CIDR" else "IP-CIDR", item)
                        else -> ParsedRemoteRule("DOMAIN", item)
                    }
                }
                else -> {
                    val kind = canonicalRuleKind(fields[0])
                    if (kind == null || kind == "FINAL" || fields[1].isEmpty()) {
                        null
                    } else {
                        ParsedRemoteRule(kind, fields[1])
                    }
                }
            }
            if (parsed != null) rules += parsed
        }
        return rules
    }

    private fun fetch(url: String): String {
        val connection = URL(url).openConnection() as HttpURLConnection
        connection.connectTimeout = CONNECT_TIMEOUT_MS
        connection.readTimeout = READ_TIMEOUT_MS
        connection.instanceFollowRedirects = true
        connection.setRequestProperty("User-Agent", USER_AGENT)
        try {
            val code = connection.responseCode
            if (code !in 200..299) error("HTTP $code")
            val output = ByteArrayOutputStream()
            connection.inputStream.use { stream ->
                val buffer = ByteArray(16 * 1024)
                while (true) {
                    val read = stream.read(buffer)
                    if (read < 0) break
                    output.write(buffer, 0, read)
                    if (output.size() > MAX_BYTES) error(t(CoreCopy.REMOTE_RULES_TOO_LARGE))
                }
            }
            return String(output.toByteArray(), Charsets.UTF_8)
        } finally {
            connection.disconnect()
        }
    }
}
