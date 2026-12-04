package dev.manis.app.data

import android.content.Context
import androidx.compose.runtime.mutableStateOf
import dev.manis.app.i18n.CoreCopy
import dev.manis.app.i18n.t
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.InetAddress
import java.net.URI
import java.net.URLDecoder
import java.security.MessageDigest

/** Refresh interval keys shared with desktop (`manual`, `1h`, `6h`, `12h`, `24h`, `7d`). */
val REFRESH_INTERVALS = listOf("manual", "1h", "6h", "12h", "24h", "7d")

fun refreshIntervalSeconds(key: String): Long? = when (key.trim().lowercase()) {
    "1h" -> 3_600L
    "6h" -> 6L * 3_600L
    "12h" -> 12L * 3_600L
    "24h" -> 24L * 3_600L
    "7d" -> 7L * 24L * 3_600L
    else -> null
}

data class SubscriptionEntry(
    val name: String,
    val url: String,
    val enabled: Boolean = true,
    val refreshInterval: String = "manual",
    /** DoH resolvers discovered from this subscription's `dns.proxy-server-nameserver` block. */
    val discoveredDns: List<String> = emptyList(),
    val updatedAtEpochSecs: Long? = null,
    val uploadBytes: Long? = null,
    val downloadBytes: Long? = null,
    val totalBytes: Long? = null,
    val expireEpochSecs: Long? = null,
) {
    val usedBytes: Long?
        get() = if (uploadBytes != null || downloadBytes != null) {
            (uploadBytes ?: 0L) + (downloadBytes ?: 0L)
        } else {
            null
        }
}

data class NodeEntry(
    val link: String,
    val enabled: Boolean = true,
) {
    val displayName: String
        get() {
            val fragment = link.substringAfterLast('#', "")
            if (fragment.isNotBlank()) {
                return runCatching { URLDecoder.decode(fragment, "UTF-8") }.getOrDefault(fragment)
            }
            val host = link.substringAfter("//", "").substringAfter('@', "").substringBefore('/')
            return host.substringBefore('?').ifBlank { t(CoreCopy.UNNAMED_NODE) }
        }
}

/** Policy group icons matching desktop (`none`, `bolt`, `globe`, `shield`, `compass`). */
val POLICY_GROUP_ICONS = listOf("none", "bolt", "globe", "shield", "compass")

data class GroupEntry(
    val name: String,
    val icon: String = "none",
    val strategy: String = "select",
    val subscriptionIndexes: List<Int> = emptyList(),
    val nodeIndexes: List<Int> = emptyList(),
    /** Nested policy group names or built-ins (`DIRECT`, `REJECT`) included in this group. */
    val directPolicies: List<String> = emptyList(),
    val filter: String? = null,
    /**
     * The individual nodes the user picked, when the group is not simply "all nodes". The core
     * receives them as an anchored filter because provider nodes cannot be listed one by one.
     */
    val selectedNames: List<String> = emptyList(),
    /** How the group picks nodes: "all", "contains" (keyword) or "pick". */
    val scope: String = "all",
    val keyword: String? = null,
    val tolerance: Int = 50,
    val intervalSecs: Int = 300,
)

/** Rule kinds shared by the Android editor and the desktop rule model. */
val RULE_KINDS = listOf(
    "DOMAIN",
    "DOMAIN-SUFFIX",
    "DOMAIN-KEYWORD",
    "DOMAIN-WILDCARD",
    "IP-CIDR",
    "IP6-CIDR",
    "GEOIP",
    "IP-ASN",
    "DST-PORT",
    "PROCESS-NAME",
    "FINAL",
)

data class RuleEntry(
    val kind: String = "DOMAIN-SUFFIX",
    val value: String = "",
    val policy: String = "DIRECT",
    val enabled: Boolean = true,
    /** Stable identity for list keys; assigned locally and kept in the workspace file. */
    val id: Long = nextRuleId(),
    /** The rule group that owns this rule; null means the manual group. */
    val groupId: String? = null,
)

/**
 * A named block of rules that all route to one [policy]. Rules in a group are matched before the
 * manual rules unless reordered in [MobileConfig.ruleGroupOrder].
 */
data class RuleGroupEntry(
    val id: String,
    val name: String,
    val policy: String = "__MANIS_GLOBAL__",
    val enabled: Boolean = true,
)

/** A remote QX/Clash rule list subscription whose downloaded rules route to [target]. */
data class RemoteRuleSourceEntry(
    val id: String,
    val name: String,
    val url: String,
    val target: String = "__MANIS_GLOBAL__",
    val enabled: Boolean = true,
    val refreshInterval: String = "24h",
    val updatedAtEpochSecs: Long? = null,
    val ruleCount: Int = 0,
)

/** One user-managed DoH server entry for resolving proxy server hostnames. */
data class ProxyDnsEntry(
    val url: String,
    val enabled: Boolean = true,
)

enum class ProxyDnsSourceKind { Custom, Subscription, Default }

data class EffectiveProxyDnsEntry(
    val url: String,
    val enabled: Boolean,
    val origin: String?,
)

data class EffectiveProxyDns(
    val source: ProxyDnsSourceKind,
    val entries: List<EffectiveProxyDnsEntry>,
) {
    val enabledCount: Int get() = entries.count { it.enabled }
    val enabledUrls: List<String> get() = entries.filter { it.enabled }.map { it.url }
}

const val MAX_PROXY_DNS_SERVERS = 8
const val MAX_TAILSCALE_SUBNETS = 32
const val DEFAULT_TAILSCALE_HOSTNAME = "manis-android"
const val TAILSCALE_IPV4_CIDR = "100.64.0.0/10"
const val TAILSCALE_IPV6_CIDR = "fd7a:115c:a1e0::/48"

/** Built-in Tailscale outbound settings shared with desktop Manis. */
data class TailscaleConfig(
    val enabled: Boolean = false,
    val authKey: String? = null,
    val hostname: String? = null,
    val controlUrl: String? = null,
    val subnetCidrs: List<String> = emptyList(),
    val exitNode: String? = null,
) {
    val effectiveHostname: String
        get() = hostname?.trim()?.takeIf { it.isNotEmpty() } ?: DEFAULT_TAILSCALE_HOSTNAME

    val isEmptyDefault: Boolean
        get() = !enabled && authKey.isNullOrBlank() && hostname.isNullOrBlank() &&
            controlUrl.isNullOrBlank() && subnetCidrs.isEmpty() && exitNode.isNullOrBlank()

    override fun toString(): String =
        "TailscaleConfig(enabled=$enabled, authKey=${if (authKey.isNullOrBlank()) "none" else "<redacted>"}, " +
            "hostname=$hostname, controlUrl=$controlUrl, subnetCidrs=$subnetCidrs, exitNode=$exitNode)"
}

fun isValidTailscaleAuthKey(raw: String): Boolean {
    val trimmed = raw.trim()
    return trimmed.isNotEmpty() && trimmed.length <= 1_024 &&
        trimmed.none { it.isWhitespace() || it.isISOControl() }
}

fun normalizeTailscaleHostname(raw: String): String? {
    val lowered = raw.trim().lowercase()
    if (lowered.isEmpty() || lowered.length > 63) return null
    if (lowered.startsWith('-') || lowered.endsWith('-')) return null
    if (lowered.any { !(it in 'a'..'z' || it in '0'..'9' || it == '-') }) return null
    return lowered
}

fun isValidTailscaleExitNode(raw: String): Boolean {
    val trimmed = raw.trim()
    return trimmed.isNotEmpty() && trimmed.length <= 128 &&
        !trimmed.contains(',') && trimmed.none { it.isWhitespace() || it.isISOControl() }
}

fun normalizeTailscaleControlUrl(raw: String): String? {
    val trimmed = raw.trim().trimEnd('/')
    if (trimmed.isEmpty() || trimmed.length > 512) return null
    if (trimmed.any { it.isWhitespace() || it.isISOControl() }) return null
    val rest = when {
        trimmed.startsWith("https://") -> trimmed.removePrefix("https://")
        trimmed.startsWith("http://") -> trimmed.removePrefix("http://")
        else -> return null
    }
    val authority = rest.substringBefore('/')
    if (authority.isEmpty() || authority.startsWith(':') ||
        '@' in authority || '?' in authority || '#' in authority
    ) {
        return null
    }
    return trimmed
}

/** Validates and normalizes an IPv4 or IPv6 CIDR string, masking host bits to the network address. */
fun normalizeTailscaleCidr(raw: String): String? {
    val trimmed = raw.trim()
    val slash = trimmed.indexOf('/')
    if (slash <= 0 || slash != trimmed.lastIndexOf('/')) return null
    val ipText = trimmed.substring(0, slash)
    val prefixText = trimmed.substring(slash + 1)
    if (prefixText.isEmpty() || prefixText.startsWith('+')) return null
    val prefix = prefixText.toIntOrNull() ?: return null
    // Reject hostnames: InetAddress.getByName performs DNS on non-numeric strings.
    val looksNumeric = if (ipText.contains(':')) {
        ipText.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' || it == ':' || it == '.' }
    } else {
        ipText.all { it in '0'..'9' || it == '.' } && ipText.count { it == '.' } == 3
    }
    if (!looksNumeric) return null
    val addr = runCatching { InetAddress.getByName(ipText) }.getOrNull() ?: return null
    return when (addr) {
        is Inet4Address -> {
            if (prefix !in 0..32) return null
            val bytes = addr.address
            val rawInt = ((bytes[0].toInt() and 0xff) shl 24) or
                ((bytes[1].toInt() and 0xff) shl 16) or
                ((bytes[2].toInt() and 0xff) shl 8) or
                (bytes[3].toInt() and 0xff)
            val mask = if (prefix == 0) 0 else (-1 shl (32 - prefix))
            val net = rawInt and mask
            val netBytes = byteArrayOf(
                ((net ushr 24) and 0xff).toByte(),
                ((net ushr 16) and 0xff).toByte(),
                ((net ushr 8) and 0xff).toByte(),
                (net and 0xff).toByte(),
            )
            "${InetAddress.getByAddress(netBytes).hostAddress}/$prefix"
        }
        is Inet6Address -> {
            if (prefix !in 0..128) return null
            val bytes = addr.address.copyOf()
            var remaining = prefix
            for (i in bytes.indices) {
                if (remaining >= 8) {
                    remaining -= 8
                } else if (remaining > 0) {
                    val mask = (0xff shl (8 - remaining)) and 0xff
                    bytes[i] = (bytes[i].toInt() and mask).toByte()
                    remaining = 0
                } else {
                    bytes[i] = 0
                }
            }
            "${formatIpv6Canonical(bytes)}/$prefix"
        }
        else -> null
    }
}

private fun formatIpv6Canonical(bytes: ByteArray): String {
    val hextets = IntArray(8) { index ->
        ((bytes[index * 2].toInt() and 0xff) shl 8) or (bytes[index * 2 + 1].toInt() and 0xff)
    }
    var bestStart = -1
    var bestLen = 0
    var runStart = -1
    for (i in 0..8) {
        if (i < 8 && hextets[i] == 0) {
            if (runStart == -1) runStart = i
        } else if (runStart != -1) {
            val len = i - runStart
            if (len > 1 && len > bestLen) {
                bestStart = runStart
                bestLen = len
            }
            runStart = -1
        }
    }
    if (bestStart == -1) {
        return hextets.joinToString(":") { it.toString(16) }
    }
    val left = (0 until bestStart).joinToString(":") { hextets[it].toString(16) }
    val right = (bestStart + bestLen until 8).joinToString(":") { hextets[it].toString(16) }
    return "$left::$right"
}

/** Built-in fallback DoH resolvers, matching `manis_profile::default_proxy_dns_servers()`. */
val DEFAULT_PROXY_DNS_SERVERS = listOf(
    "https://223.5.5.5/dns-query",
    "https://1.12.12.12/dns-query",
)

/** Validates a custom DoH endpoint URL (`https://host[/path]`, no whitespace/control chars). */
fun isValidProxyDnsUrl(raw: String): Boolean {
    val trimmed = raw.trim()
    if (trimmed.isEmpty() || trimmed.length > 1_024) return false
    if (!trimmed.startsWith("https://", ignoreCase = true)) return false
    if (trimmed.any { it.isWhitespace() || it.isISOControl() }) return false
    return runCatching {
        val uri = URI(trimmed)
        uri.scheme.equals("https", ignoreCase = true) && !uri.host.isNullOrBlank()
    }.getOrDefault(false)
}

/**
 * Computes the effective DoH entries in exact desktop priority order:
 * 1. User-customized [MobileConfig.proxyDnsEntries] (when non-empty)
 * 2. Subscription-discovered DoH servers (with subscription name origin tags)
 * 3. Built-in [DEFAULT_PROXY_DNS_SERVERS]
 */
fun effectiveProxyDns(config: MobileConfig): EffectiveProxyDns {
    fun subscriptionOrigin(url: String): String? = config.subscriptions
        .filter { it.enabled }
        .firstOrNull { sub -> sub.discoveredDns.any { it == url } }
        ?.name
        ?.takeIf { it.isNotBlank() }

    if (config.proxyDnsEntries.isNotEmpty()) {
        return EffectiveProxyDns(
            source = ProxyDnsSourceKind.Custom,
            entries = config.proxyDnsEntries.take(MAX_PROXY_DNS_SERVERS).map { entry ->
                EffectiveProxyDnsEntry(
                    url = entry.url,
                    enabled = entry.enabled,
                    origin = subscriptionOrigin(entry.url),
                )
            },
        )
    }

    val seen = LinkedHashSet<String>()
    val fromSubscriptions = mutableListOf<EffectiveProxyDnsEntry>()
    for ((index, sub) in config.subscriptions.withIndex()) {
        if (!sub.enabled) continue
        val label = sub.name.ifBlank { CoreCopy.defaultSubscriptionName(index + 1) }
        for (url in sub.discoveredDns) {
            if (seen.add(url)) {
                fromSubscriptions += EffectiveProxyDnsEntry(url = url, enabled = true, origin = label)
                if (fromSubscriptions.size >= MAX_PROXY_DNS_SERVERS) break
            }
        }
        if (fromSubscriptions.size >= MAX_PROXY_DNS_SERVERS) break
    }
    if (fromSubscriptions.isEmpty() && config.discoveredDns.isNotEmpty()) {
        for (url in config.discoveredDns.take(MAX_PROXY_DNS_SERVERS)) {
            if (seen.add(url)) {
                fromSubscriptions += EffectiveProxyDnsEntry(url = url, enabled = true, origin = null)
            }
        }
    }
    if (fromSubscriptions.isNotEmpty()) {
        return EffectiveProxyDns(
            source = ProxyDnsSourceKind.Subscription,
            entries = fromSubscriptions,
        )
    }

    return EffectiveProxyDns(
        source = ProxyDnsSourceKind.Default,
        entries = DEFAULT_PROXY_DNS_SERVERS.map { url ->
            EffectiveProxyDnsEntry(url = url, enabled = true, origin = null)
        },
    )
}

private val ruleIds = java.util.concurrent.atomic.AtomicLong(System.currentTimeMillis())

/** A locally unique rule identity, used only for animation and list keys. */
internal fun nextRuleId(): Long = ruleIds.incrementAndGet()

private val ruleGroupIds = java.util.concurrent.atomic.AtomicLong(System.currentTimeMillis())

/** A locally unique rule group identity, kept in the workspace file and referenced by its rules. */
internal fun nextRuleGroupId(): String = "rg-" + ruleGroupIds.incrementAndGet()

private val remoteRuleSourceIds = java.util.concurrent.atomic.AtomicLong(System.currentTimeMillis())

/** A locally unique remote rule source identity. */
internal fun nextRemoteRuleSourceId(): String = "qx-" + remoteRuleSourceIds.incrementAndGet()

/** Key representing the manual rules block inside [MobileConfig.ruleGroupOrder]. */
const val MANUAL_RULE_BLOCK_KEY = "manual"

/** Encrypted DoH resolvers, matching the desktop build; the default. */
const val PROXY_DNS_DOH = "doh"

/** The active network's own resolvers, as reported by `ConnectivityManager`. */
const val PROXY_DNS_SYSTEM = "system"

data class MobileConfig(
    val mode: String = "rule",
    val mixedPort: Int = 7890,
    val subscriptions: List<SubscriptionEntry> = emptyList(),
    val nodes: List<NodeEntry> = emptyList(),
    val groups: List<GroupEntry> = emptyList(),
    /** Ordered local rule groups. */
    val ruleGroups: List<RuleGroupEntry> = emptyList(),
    /** Remote QX/Clash rule list subscriptions. */
    val remoteRuleSources: List<RemoteRuleSourceEntry> = emptyList(),
    /** Unified priority order of local rule group IDs, remote rule source IDs, and `"manual"`. */
    val ruleGroupOrder: List<String> = emptyList(),
    /** Configurable fallback policy for `MATCH` when no explicit manual `FINAL` rule exists. */
    val defaultRuleTarget: String = "__MANIS_GLOBAL__",
    val ruleEntries: List<RuleEntry> = emptyList(),
    /**
     * How proxy server hostnames are resolved when no custom or discovered DoH entries apply:
     * [PROXY_DNS_DOH] (encrypted, same as desktop) or [PROXY_DNS_SYSTEM].
     */
    val proxyDns: String = PROXY_DNS_DOH,
    /**
     * User-managed DoH entries (URL + individual enabled toggle), matching desktop `proxy-dns.conf`.
     * Takes precedence over discovered & built-in defaults when non-empty.
     */
    val proxyDnsEntries: List<ProxyDnsEntry> = emptyList(),
    /**
     * Resolvers read from the subscription document; refreshed by the app, never edited by hand.
     * Only used when [proxyDnsEntries] is empty.
     */
    val discoveredDns: List<String> = emptyList(),
    /** A node picked while the VPN was off; applied as soon as the core is running. */
    val pendingNode: String? = null,
    /** Built-in Tailscale outbound configuration. */
    val tailscale: TailscaleConfig = TailscaleConfig(),
) {
    /** Enabled custom DoH server URLs (legacy compatibility accessor). */
    val proxyDnsServers: List<String>
        get() = proxyDnsEntries.filter { it.enabled }.map { it.url }

    /**
     * Normalized priority order containing every local rule group ID, remote rule source ID, and
     * [MANUAL_RULE_BLOCK_KEY] exactly once.
     */
    fun normalizedRuleBlockOrder(): List<String> {
        val valid = LinkedHashSet<String>()
        ruleGroups.forEach { valid += it.id }
        remoteRuleSources.forEach { valid += it.id }
        valid += MANUAL_RULE_BLOCK_KEY
        val ordered = LinkedHashSet<String>()
        for (key in ruleGroupOrder) {
            if (key in valid) ordered += key
        }
        for (key in valid) {
            ordered += key
        }
        return ordered.toList()
    }

    fun toJson(): String {
        val subscriptionsJson = JSONArray()
        for (entry in subscriptions) {
            subscriptionsJson.put(
                JSONObject()
                    .put("name", entry.name)
                    .put("url", entry.url)
                    .put("enabled", entry.enabled)
                    .put("refresh_interval", entry.refreshInterval)
                    .put("discovered_dns", JSONArray(entry.discoveredDns))
                    .put("updated_at", entry.updatedAtEpochSecs ?: JSONObject.NULL)
                    .put("upload_bytes", entry.uploadBytes ?: JSONObject.NULL)
                    .put("download_bytes", entry.downloadBytes ?: JSONObject.NULL)
                    .put("total_bytes", entry.totalBytes ?: JSONObject.NULL)
                    .put("expire_epoch", entry.expireEpochSecs ?: JSONObject.NULL)
                    .put("cache_path", subscriptionCachePath(entry.url)),
            )
        }
        val nodesJson = JSONArray()
        for (entry in nodes) {
            nodesJson.put(JSONObject().put("link", entry.link).put("enabled", entry.enabled))
        }
        val groupsJson = JSONArray()
        for (group in groups) {
            groupsJson.put(
                JSONObject()
                    .put("name", group.name)
                    .put("icon", group.icon)
                    .put("strategy", group.strategy)
                    .put("subscription_indexes", JSONArray(group.subscriptionIndexes))
                    .put("node_indexes", JSONArray(group.nodeIndexes))
                    .put("direct_policies", JSONArray(group.directPolicies))
                    .put("filter", group.filter ?: JSONObject.NULL)
                    .put("selected_names", JSONArray(group.selectedNames))
                    .put("scope", group.scope)
                    .put("keyword", group.keyword ?: JSONObject.NULL)
                    .put("tolerance", group.tolerance)
                    .put("interval_secs", group.intervalSecs),
            )
        }
        val ruleGroupsJson = JSONArray()
        for (group in ruleGroups) {
            ruleGroupsJson.put(
                JSONObject()
                    .put("id", group.id)
                    .put("name", group.name)
                    .put("policy", group.policy)
                    .put("enabled", group.enabled),
            )
        }
        val remoteSourcesJson = JSONArray()
        for (source in remoteRuleSources) {
            remoteSourcesJson.put(
                JSONObject()
                    .put("id", source.id)
                    .put("name", source.name)
                    .put("url", source.url)
                    .put("target", source.target)
                    .put("enabled", source.enabled)
                    .put("refresh_interval", source.refreshInterval)
                    .put("updated_at", source.updatedAtEpochSecs ?: JSONObject.NULL)
                    .put("rule_count", source.ruleCount),
            )
        }
        val ruleEntriesJson = JSONArray()
        for (rule in ruleEntries) {
            ruleEntriesJson.put(
                JSONObject()
                    .put("kind", rule.kind)
                    .put("value", rule.value)
                    .put("policy", rule.policy)
                    .put("enabled", rule.enabled)
                    .put("id", rule.id)
                    .put("group_id", rule.groupId ?: JSONObject.NULL),
            )
        }
        val proxyDnsEntriesJson = JSONArray()
        for (entry in proxyDnsEntries) {
            proxyDnsEntriesJson.put(
                JSONObject()
                    .put("url", entry.url)
                    .put("enabled", entry.enabled),
            )
        }
        val tailscaleJson = JSONObject()
            .put("enabled", tailscale.enabled)
            .put("auth_key", tailscale.authKey?.takeIf { it.isNotBlank() } ?: JSONObject.NULL)
            .put("hostname", tailscale.hostname?.takeIf { it.isNotBlank() } ?: JSONObject.NULL)
            .put("control_url", tailscale.controlUrl?.takeIf { it.isNotBlank() } ?: JSONObject.NULL)
            .put("subnet_cidrs", JSONArray(tailscale.subnetCidrs))
            .put("exit_node", tailscale.exitNode?.takeIf { it.isNotBlank() } ?: JSONObject.NULL)
        return JSONObject()
            .put("proxy_dns", proxyDns)
            .put("proxy_dns_entries", proxyDnsEntriesJson)
            .put("proxy_dns_servers", JSONArray(proxyDnsServers))
            .put("discovered_dns", JSONArray(discoveredDns))
            .put("pending_node", pendingNode ?: JSONObject.NULL)
            .put("tailscale", tailscaleJson)
            .put("mode", mode)
            .put("mixed_port", mixedPort)
            .put("subscriptions", subscriptionsJson)
            .put("nodes", nodesJson)
            .put("groups", groupsJson)
            .put("rule_groups", ruleGroupsJson)
            .put("remote_rule_sources", remoteSourcesJson)
            .put("rule_group_order", JSONArray(ruleGroupOrder))
            .put("default_rule_target", defaultRuleTarget)
            .put("rule_entries", ruleEntriesJson)
            // Older builds only understand the QX text, so keep a compatible projection of the
            // manual rules. Group rules belong to a group-only concept those builds cannot see.
            .put("rules", rulesText(ruleEntries.filter { it.groupId == null }))
            .toString()
    }

    companion object {
        private const val FILE_NAME = "workspace.json"

        fun fromJson(raw: String): MobileConfig {
            if (raw.isBlank()) return MobileConfig()
            val json = JSONObject(raw)
            val subscriptions = mutableListOf<SubscriptionEntry>()
            json.optJSONArray("subscriptions")?.let { array ->
                for (index in 0 until array.length()) {
                    val item = array.optJSONObject(index) ?: continue
                    subscriptions += SubscriptionEntry(
                        name = item.optString("name"),
                        url = item.optString("url"),
                        enabled = item.optBoolean("enabled", true),
                        refreshInterval = item.optString("refresh_interval").ifBlank { "manual" },
                        discoveredDns = item.optJSONArray("discovered_dns").strings(),
                        updatedAtEpochSecs = item.optNullableLong("updated_at"),
                        uploadBytes = item.optNullableLong("upload_bytes"),
                        downloadBytes = item.optNullableLong("download_bytes"),
                        totalBytes = item.optNullableLong("total_bytes"),
                        expireEpochSecs = item.optNullableLong("expire_epoch"),
                    )
                }
            }
            val nodes = mutableListOf<NodeEntry>()
            json.optJSONArray("nodes")?.let { array ->
                for (index in 0 until array.length()) {
                    val item = array.optJSONObject(index) ?: continue
                    nodes += NodeEntry(
                        link = item.optString("link"),
                        enabled = item.optBoolean("enabled", true),
                    )
                }
            }
            val groups = mutableListOf<GroupEntry>()
            json.optJSONArray("groups")?.let { array ->
                for (index in 0 until array.length()) {
                    val item = array.optJSONObject(index) ?: continue
                    groups += GroupEntry(
                        name = item.optString("name"),
                        icon = item.optString("icon").takeIf { it.isNotBlank() && it != "null" } ?: "none",
                        strategy = item.optString("strategy", "select"),
                        subscriptionIndexes = item.optJSONArray("subscription_indexes").ints(),
                        nodeIndexes = item.optJSONArray("node_indexes").ints(),
                        directPolicies = item.optJSONArray("direct_policies").strings(),
                        filter = item.optString("filter").takeIf { it.isNotBlank() && it != "null" },
                        selectedNames = item.optJSONArray("selected_names").strings(),
                        scope = item.optString("scope", "all"),
                        keyword = item.optString("keyword").takeIf { it.isNotBlank() && it != "null" },
                        tolerance = item.optInt("tolerance", 50).coerceIn(10, 5000),
                        intervalSecs = item.optInt("interval_secs", 300).coerceIn(60, 86400),
                    )
                }
            }
            val ruleGroups = mutableListOf<RuleGroupEntry>()
            json.optJSONArray("rule_groups")?.let { array ->
                for (index in 0 until array.length()) {
                    val item = array.optJSONObject(index) ?: continue
                    val name = item.optString("name").trim()
                    if (name.isEmpty()) continue
                    val id = item.optString("id").takeIf { it.isNotBlank() } ?: nextRuleGroupId()
                    if (ruleGroups.any { it.id == id }) continue
                    ruleGroups += RuleGroupEntry(
                        id = id,
                        name = name,
                        policy = item.optString("policy").ifBlank { "__MANIS_GLOBAL__" },
                        enabled = item.optBoolean("enabled", true),
                    )
                }
            }
            val remoteRuleSources = mutableListOf<RemoteRuleSourceEntry>()
            json.optJSONArray("remote_rule_sources")?.let { array ->
                for (index in 0 until array.length()) {
                    val item = array.optJSONObject(index) ?: continue
                    val url = item.optString("url").trim()
                    if (url.isEmpty()) continue
                    val id = item.optString("id").takeIf { it.isNotBlank() } ?: nextRemoteRuleSourceId()
                    if (remoteRuleSources.any { it.id == id }) continue
                    remoteRuleSources += RemoteRuleSourceEntry(
                        id = id,
                        name = item.optString("name").trim().ifBlank { CoreCopy.defaultRemoteRuleSetName(remoteRuleSources.size + 1) },
                        url = url,
                        target = item.optString("target").ifBlank { "__MANIS_GLOBAL__" },
                        enabled = item.optBoolean("enabled", true),
                        refreshInterval = item.optString("refresh_interval").ifBlank { "24h" },
                        updatedAtEpochSecs = item.optNullableLong("updated_at"),
                        ruleCount = item.optInt("rule_count", 0).coerceAtLeast(0),
                    )
                }
            }
            val proxyDnsEntries = mutableListOf<ProxyDnsEntry>()
            val entriesArray = json.optJSONArray("proxy_dns_entries")
            if (entriesArray != null) {
                for (index in 0 until entriesArray.length()) {
                    val item = entriesArray.optJSONObject(index) ?: continue
                    val url = item.optString("url").trim()
                    if (url.isNotEmpty() && proxyDnsEntries.none { it.url == url }) {
                        proxyDnsEntries += ProxyDnsEntry(
                            url = url,
                            enabled = item.optBoolean("enabled", true),
                        )
                    }
                }
            } else {
                json.optJSONArray("proxy_dns_servers")?.let { array ->
                    for (index in 0 until array.length()) {
                        val url = array.optString(index).trim()
                        if (url.isNotEmpty() && proxyDnsEntries.none { it.url == url }) {
                            proxyDnsEntries += ProxyDnsEntry(url = url, enabled = true)
                        }
                    }
                }
            }
            val discovered = mutableListOf<String>()
            json.optJSONArray("discovered_dns")?.let { array ->
                for (index in 0 until array.length()) {
                    val value = array.optString(index).trim()
                    if (value.isNotEmpty() && value !in discovered) discovered += value
                }
            }
            val defaultTarget = json.optString("default_rule_target")
                .takeIf { it.isNotBlank() && it != "null" }
                ?: "__MANIS_GLOBAL__"
            val tailscale = json.optJSONObject("tailscale")?.let { ts ->
                val subnets = ts.optJSONArray("subnet_cidrs").strings()
                    .mapNotNull(::normalizeTailscaleCidr)
                    .filter { it != TAILSCALE_IPV4_CIDR && it != TAILSCALE_IPV6_CIDR }
                    .distinct()
                    .take(MAX_TAILSCALE_SUBNETS)
                TailscaleConfig(
                    enabled = ts.optBoolean("enabled", false),
                    authKey = ts.optString("auth_key").takeIf { it.isNotBlank() && it != "null" },
                    hostname = ts.optString("hostname")
                        .takeIf { it.isNotBlank() && it != "null" }
                        ?.let(::normalizeTailscaleHostname),
                    controlUrl = ts.optString("control_url")
                        .takeIf { it.isNotBlank() && it != "null" }
                        ?.let(::normalizeTailscaleControlUrl),
                    subnetCidrs = subnets,
                    exitNode = ts.optString("exit_node")
                        .takeIf { it.isNotBlank() && it != "null" && isValidTailscaleExitNode(it) },
                )
            } ?: TailscaleConfig()
            return MobileConfig(
                mode = json.optString("mode", "rule"),
                mixedPort = json.optInt("mixed_port", 7890),
                subscriptions = subscriptions,
                nodes = nodes,
                groups = groups,
                ruleGroups = ruleGroups,
                remoteRuleSources = remoteRuleSources,
                ruleGroupOrder = json.optJSONArray("rule_group_order").strings(),
                defaultRuleTarget = defaultTarget,
                ruleEntries = parseRuleEntries(json, ruleGroups.map { it.id }.toSet()),
                proxyDns = when (json.optString("proxy_dns")) {
                    PROXY_DNS_SYSTEM -> PROXY_DNS_SYSTEM
                    else -> PROXY_DNS_DOH
                },
                proxyDnsEntries = proxyDnsEntries.take(MAX_PROXY_DNS_SERVERS),
                discoveredDns = discovered.take(MAX_PROXY_DNS_SERVERS),
                pendingNode = json.optString("pending_node").takeIf { it.isNotBlank() && it != "null" },
                tailscale = tailscale,
            )
        }

        fun load(context: Context): MobileConfig {
            val file = File(context.filesDir, FILE_NAME)
            if (!file.isFile) return MobileConfig()
            return runCatching { fromJson(file.readText()) }.getOrDefault(MobileConfig())
        }

        fun save(context: Context, config: MobileConfig) {
            val target = File(context.filesDir, FILE_NAME)
            val temporary = File(context.filesDir, "$FILE_NAME.tmp")
            temporary.writeText(config.toJson())
            if (!temporary.renameTo(target)) {
                target.writeText(temporary.readText())
                temporary.delete()
            }
        }
    }
}

private fun JSONObject.optNullableLong(key: String): Long? {
    if (!has(key) || isNull(key)) return null
    val raw = opt(key)
    return when (raw) {
        is Number -> raw.toLong()
        is String -> raw.toLongOrNull()
        else -> null
    }
}

/** Stable provider cache path: replacing a subscription URL never reuses an older airport's file. */
internal fun subscriptionCachePath(url: String): String {
    val digest = MessageDigest.getInstance("SHA-256").digest(url.toByteArray(Charsets.UTF_8))
    val name = digest.take(8).joinToString("") { "%02x".format(it.toInt() and 0xff) }
    return "./proxy_providers/sub-$name.yaml"
}

internal fun canonicalRuleKind(raw: String): String? {
    val value = raw.trim().uppercase()
    return when (value) {
        "HOST" -> "DOMAIN"
        "HOST-SUFFIX" -> "DOMAIN-SUFFIX"
        "HOST-KEYWORD" -> "DOMAIN-KEYWORD"
        "HOST-WILDCARD" -> "DOMAIN-WILDCARD"
        "MATCH" -> "FINAL"
        in RULE_KINDS -> value
        else -> null
    }
}

/** QX projection kept for older builds that only read the `rules` string. */
internal fun rulesText(entries: List<RuleEntry>): String =
    entries.filter { it.enabled }.joinToString("\n") { entry ->
        if (entry.kind == "FINAL") "FINAL,${entry.policy}" else "${entry.kind},${entry.value},${entry.policy}"
    }

private fun parseRuleEntries(json: JSONObject, groupIds: Set<String>): List<RuleEntry> {
    val entries = mutableListOf<RuleEntry>()
    json.optJSONArray("rule_entries")?.let { array ->
        for (index in 0 until array.length()) {
            val item = array.optJSONObject(index) ?: continue
            val kind = canonicalRuleKind(item.optString("kind")) ?: continue
            entries += RuleEntry(
                kind = kind,
                value = item.optString("value"),
                policy = item.optString("policy").ifBlank { "DIRECT" },
                enabled = item.optBoolean("enabled", true),
                id = item.optLong("id", 0L).takeIf { it != 0L } ?: nextRuleId(),
                // An unknown group means the manual group, normalized here so the UI and the core
                // only ever see a rule grouped by an existing group.
                groupId = item.optString("group_id").takeIf { it in groupIds },
            )
        }
    }
    if (entries.isNotEmpty()) return entries
    return parseLegacyRules(json.optString("rules"))
}

private fun parseLegacyRules(raw: String): List<RuleEntry> {
    if (raw.isBlank()) return emptyList()
    val entries = mutableListOf<RuleEntry>()
    for (line in raw.lineSequence()) {
        val trimmed = line.trim()
        if (trimmed.isEmpty() ||
            trimmed.startsWith("#") ||
            trimmed.startsWith("//") ||
            trimmed.startsWith(";")
        ) {
            continue
        }
        val fields = trimmed.split(',').map { it.trim() }
        if (fields.size == 3) {
            val kind = canonicalRuleKind(fields[0]) ?: continue
            entries += RuleEntry(kind = kind, value = fields[1], policy = fields[2])
        } else if (fields.size == 2 && fields[0].equals("FINAL", ignoreCase = true)) {
            entries += RuleEntry(kind = "FINAL", policy = fields[1])
        }
    }
    return entries
}

private fun GroupEntry.withoutSubscription(index: Int): GroupEntry = copy(
    subscriptionIndexes = subscriptionIndexes
        .filter { it != index }
        .map { if (it > index) it - 1 else it },
)

private fun GroupEntry.withoutNode(index: Int): GroupEntry = copy(
    nodeIndexes = nodeIndexes
        .filter { it != index }
        .map { if (it > index) it - 1 else it },
)

private fun JSONArray?.strings(): List<String> {
    if (this == null) return emptyList()
    val values = mutableListOf<String>()
    for (index in 0 until length()) {
        val value = optString(index)
        if (value.isNotEmpty()) values += value
    }
    return values
}

private fun JSONArray?.ints(): List<Int> {
    if (this == null) return emptyList()
    return (0 until length()).map { optInt(it) }
}

/**
 * Single source of truth for the editable workspace. Compose observes [config]; any mutation is
 * persisted immediately, and [apply] asks the service to restart the core with the new document.
 */
object Workspace {
    val config = mutableStateOf(MobileConfig())
    val pending = mutableStateOf(false)

    /** The workspace as the core last received it; edits are diffs against this. */
    private var appliedSignature: String? = null

    /** Everything the core reads, without phone-only UI metadata or pending node choice. */
    private fun MobileConfig.coreSignature(): String {
        val json = JSONObject(toJson())
        json.remove("pending_node")
        json.optJSONArray("subscriptions")?.let { array ->
            for (i in 0 until array.length()) {
                array.optJSONObject(i)?.apply {
                    remove("updated_at")
                    remove("upload_bytes")
                    remove("download_bytes")
                    remove("total_bytes")
                    remove("expire_epoch")
                }
            }
        }
        json.optJSONArray("remote_rule_sources")?.let { array ->
            for (i in 0 until array.length()) {
                array.optJSONObject(i)?.apply {
                    remove("updated_at")
                    remove("rule_count")
                }
            }
        }
        return json.toString()
    }

    /** A configuration section another workspace asked to open, cleared once shown. */
    val requestedSection = mutableStateOf<String?>(null)

    fun requestSection(key: String) {
        requestedSection.value = key
    }

    fun load(context: Context) {
        config.value = MobileConfig.load(context)
        appliedSignature = config.value.coreSignature()
        pending.value = false
    }

    fun update(transform: (MobileConfig) -> MobileConfig) {
        val next = transform(config.value)
        config.value = next
        MobileConfig.save(AppContext.get(), next)
        pending.value = appliedSignature != null && next.coreSignature() != appliedSignature
    }

    /** Persists non-structural refresh metadata (timestamps, quota, discovered DNS) silently. */
    fun updateMetadata(transform: (MobileConfig) -> MobileConfig) {
        val next = transform(config.value)
        config.value = next
        MobileConfig.save(AppContext.get(), next)
    }

    /** Marks the current workspace as applied, so the apply action disappears. */
    fun markApplied() {
        appliedSignature = config.value.coreSignature()
        pending.value = false
    }

    /** Remembers a node chosen while the VPN is off so connecting can apply it. */
    fun setPendingNode(node: String?) {
        val next = config.value.copy(pendingNode = node)
        config.value = next
        MobileConfig.save(AppContext.get(), next)
    }

    /** Live changes that do not need a core restart (routing mode). */
    fun setMode(mode: String) {
        val next = config.value.copy(mode = mode)
        config.value = next
        MobileConfig.save(AppContext.get(), next)
    }

    /** Records resolvers discovered from the subscription; not a user edit, so no pending change. */
    fun setDiscoveredDns(servers: List<String>, perSubscription: Map<String, List<String>> = emptyMap()) {
        val current = config.value
        val updatedSubs = if (perSubscription.isEmpty()) {
            current.subscriptions
        } else {
            current.subscriptions.map { sub ->
                val found = perSubscription[sub.url]
                if (found != null) sub.copy(discoveredDns = found) else sub
            }
        }
        val next = current.copy(
            subscriptions = updatedSubs,
            discoveredDns = servers.take(MAX_PROXY_DNS_SERVERS),
        )
        config.value = next
        MobileConfig.save(AppContext.get(), next)
    }

    fun removeSubscription(index: Int) {
        update { current ->
            current.copy(
                subscriptions = current.subscriptions.filterIndexed { at, _ -> at != index },
                groups = current.groups.map { group -> group.withoutSubscription(index) },
            )
        }
    }

    fun removeNode(index: Int) {
        update { current ->
            current.copy(
                nodes = current.nodes.filterIndexed { at, _ -> at != index },
                groups = current.groups.map { group -> group.withoutNode(index) },
            )
        }
    }
}

/** Holds the application context without leaking an Activity. */
object AppContext {
    private lateinit var context: android.content.Context

    fun install(context: android.content.Context) {
        this.context = context.applicationContext
    }

    fun get(): android.content.Context {
        check(::context.isInitialized) { "AppContext is not installed" }
        return context
    }
}
