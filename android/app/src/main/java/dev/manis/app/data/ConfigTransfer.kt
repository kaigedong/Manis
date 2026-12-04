package dev.manis.app.data

import dev.manis.app.i18n.CoreCopy
import dev.manis.app.i18n.t
import org.json.JSONArray
import org.json.JSONObject

/**
 * Cross-platform configuration transfer supporting BOTH:
 * 1. Desktop JSONC (`"format": "manis-config-v1"`), with `//` / `/* */` comments and trailing commas.
 * 2. Legacy Android `workspace.json` backups (seamlessly detected on import).
 *
 * Exporting from Android produces a valid `manis-config-v1` JSONC document that Desktop Manis can
 * inspect and import, and Android can import any JSONC exported by Desktop Manis!
 */
data class ConfigImportPreview(
    val format: String,
    val config: MobileConfig,
    val language: String?,
    val subscriptions: Int,
    val nodes: Int,
    val groups: Int,
    val ruleGroups: Int,
    val remoteRuleSources: Int,
    val rules: Int,
    val proxyDnsCount: Int,
)

object ConfigTransfer {
    const val DESKTOP_FORMAT = "manis-config-v1"

    /** Renders [config] as a clean, human-readable cross-platform `manis-config-v1` JSONC document. */
    fun exportJsonc(config: MobileConfig, language: String = "system"): String {
        val root = JSONObject()
        root.put("format", DESKTOP_FORMAT)
        root.put("routing", JSONObject().put("mode", config.mode))
        root.put("language", language)

        if (config.subscriptions.isNotEmpty()) {
            val first = config.subscriptions.first()
            val subJson = JSONObject()
                .put("id", "sub-0")
                .put("name", first.name)
                .put("enabled", first.enabled)
                .put("url", first.url)
                .put("refresh", first.refreshInterval)
            if (first.discoveredDns.isNotEmpty()) {
                subJson.put("proxyDns", JSONArray(first.discoveredDns))
            }
            root.put("subscription", subJson)
        }
        val allSubs = JSONArray()
        config.subscriptions.forEachIndexed { idx, sub ->
            allSubs.put(
                JSONObject()
                    .put("id", "sub-$idx")
                    .put("name", sub.name)
                    .put("url", sub.url)
                    .put("enabled", sub.enabled)
                    .put("refresh", sub.refreshInterval)
                    .put("proxyDns", JSONArray(sub.discoveredDns)),
            )
        }
        root.put("subscriptions", allSubs)

        val groupsJson = JSONArray()
        config.groups.forEachIndexed { idx, group ->
            val obj = JSONObject()
                .put("id", "group-${idx + 1}")
                .put("name", group.name)
                .put("strategy", if (group.strategy == "urltest") "lowest-latency" else "manual")
                .put("interval", group.intervalSecs)
                .put("toleranceMs", group.tolerance)
            if (group.icon != "none") obj.put("icon", group.icon)
            if (!group.filter.isNullOrBlank()) obj.put("filter", group.filter)
            if (!group.keyword.isNullOrBlank()) obj.put("keyword", group.keyword)
            obj.put("scope", group.scope)
            if (group.selectedNames.isNotEmpty()) {
                obj.put("selectedNames", JSONArray(group.selectedNames))
            }
            if (group.directPolicies.isNotEmpty()) {
                obj.put("directPolicies", JSONArray(group.directPolicies))
            }
            obj.put("subscriptionIndexes", JSONArray(group.subscriptionIndexes))
            obj.put("nodeIndexes", JSONArray(group.nodeIndexes))
            groupsJson.put(obj)
        }
        root.put("groups", groupsJson)

        val ruleSourcesJson = JSONArray()
        config.remoteRuleSources.forEach { source ->
            ruleSourcesJson.put(
                JSONObject()
                    .put("id", source.id)
                    .put("name", source.name)
                    .put("url", source.url)
                    .put("target", source.target)
                    .put("enabled", source.enabled)
                    .put("refresh", source.refreshInterval),
            )
        }
        root.put("ruleSources", ruleSourcesJson)

        val nodesJson = JSONArray()
        config.nodes.forEach { node ->
            nodesJson.put(
                JSONObject()
                    .put("link", node.link)
                    .put("enabled", node.enabled),
            )
        }
        root.put("nodes", nodesJson)

        val ruleGroupsJson = JSONArray()
        config.ruleGroups.forEach { rg ->
            ruleGroupsJson.put(
                JSONObject()
                    .put("id", rg.id)
                    .put("name", rg.name)
                    .put("policy", rg.policy)
                    .put("enabled", rg.enabled),
            )
        }
        val ruleEntriesJson = JSONArray()
        config.ruleEntries.forEach { entry ->
            ruleEntriesJson.put(
                JSONObject()
                    .put("kind", entry.kind)
                    .put("value", entry.value)
                    .put("policy", entry.policy)
                    .put("enabled", entry.enabled)
                    .put("groupId", entry.groupId ?: JSONObject.NULL),
            )
        }
        val proxyDnsEntriesJson = JSONArray()
        config.proxyDnsEntries.forEach { entry ->
            proxyDnsEntriesJson.put(
                JSONObject()
                    .put("url", entry.url)
                    .put("enabled", entry.enabled),
            )
        }
        val stateJson = JSONObject()
            .put("proxyDnsMode", config.proxyDns)
            .put("proxyDnsEntries", proxyDnsEntriesJson)
            .put("ruleGroups", ruleGroupsJson)
            .put("ruleEntries", ruleEntriesJson)
            .put("ruleGroupOrder", JSONArray(config.ruleGroupOrder))
            .put("defaultRuleTarget", config.defaultRuleTarget)
            .put("mixedPort", config.mixedPort)
        if (!config.tailscale.isEmptyDefault) {
            // Never export plaintext Tailscale Auth Keys into shareable backups.
            stateJson.put(
                "tailscale",
                JSONObject()
                    .put("enabled", config.tailscale.enabled)
                    .put("hostname", config.tailscale.hostname ?: JSONObject.NULL)
                    .put("controlUrl", config.tailscale.controlUrl ?: JSONObject.NULL)
                    .put("subnetCidrs", JSONArray(config.tailscale.subnetCidrs))
                    .put("exitNode", config.tailscale.exitNode ?: JSONObject.NULL),
            )
        }
        root.put("state", stateJson)

        return "// Manis cross-platform configuration (manis-config-v1)\n" + root.toString(2) + "\n"
    }

    /** Parses and validates either a Desktop `manis-config-v1` JSONC document or legacy Android JSON. */
    fun parseAndPreview(rawText: String): Result<ConfigImportPreview> = runCatching {
        val stripped = stripJsonc(rawText).trim()
        if (stripped.isEmpty()) error(t(CoreCopy.CONFIG_CONTENT_EMPTY))
        val json = JSONObject(stripped)
        val format = json.optString("format").trim()
        when {
            format == DESKTOP_FORMAT -> parseDesktopJsonc(json)
            format.isNotEmpty() -> error(CoreCopy.unsupportedConfigFormat(format))
            else -> {
                val config = MobileConfig.fromJson(stripped)
                previewOf("workspace.json", config, language = null)
            }
        }
    }

    private fun parseDesktopJsonc(json: JSONObject): ConfigImportPreview {
        val mode = json.optJSONObject("routing")?.optString("mode")?.ifBlank { "rule" } ?: "rule"
        val language = json.optString("language").takeIf { it.isNotBlank() && it != "null" }
        val state = json.optJSONObject("state") ?: JSONObject()

        // Subscriptions: accept `subscriptions` array, single `subscription` object, or desktop `state["subscriptions.list"]`.
        val subscriptions = mutableListOf<SubscriptionEntry>()
        val subIdToIndex = HashMap<String, Int>()
        val subNameToIndex = HashMap<String, Int>()

        fun addSub(id: String?, name: String, url: String, enabled: Boolean, refresh: String, dns: List<String>) {
            val cleanUrl = url.trim()
            if (cleanUrl.isEmpty() || subscriptions.any { it.url == cleanUrl }) return
            val idx = subscriptions.size
            subscriptions += SubscriptionEntry(
                name = name.trim().ifBlank { CoreCopy.defaultSubscriptionName(idx + 1) },
                url = cleanUrl,
                enabled = enabled,
                refreshInterval = refresh.ifBlank { "manual" },
                discoveredDns = dns.take(MAX_PROXY_DNS_SERVERS),
            )
            if (!id.isNullOrBlank()) subIdToIndex[id] = idx
            if (name.isNotBlank()) subNameToIndex[name.trim()] = idx
        }

        json.optJSONArray("subscriptions")?.let { array ->
            for (i in 0 until array.length()) {
                val item = array.optJSONObject(i) ?: continue
                addSub(
                    id = item.optString("id"),
                    name = item.optString("name"),
                    url = item.optString("url"),
                    enabled = item.optBoolean("enabled", true),
                    refresh = item.optString("refresh"),
                    dns = item.optJSONArray("proxyDns").stringList(),
                )
            }
        }
        json.optJSONObject("subscription")?.let { sub ->
            addSub(
                id = sub.optString("id"),
                name = sub.optString("name"),
                url = sub.optString("url"),
                enabled = sub.optBoolean("enabled", true),
                refresh = sub.optString("refresh"),
                dns = sub.optJSONArray("proxyDns").stringList(),
            )
        }

        // Single nodes: accept `{link, enabled}` or desktop record `{format, url/link}`.
        val nodes = mutableListOf<NodeEntry>()
        json.optJSONArray("nodes")?.let { array ->
            for (i in 0 until array.length()) {
                val item = array.optJSONObject(i) ?: continue
                val link = item.optString("link").ifBlank { item.optString("url") }.trim()
                if (link.isNotEmpty() && nodes.none { it.link == link }) {
                    nodes += NodeEntry(link = link, enabled = item.optBoolean("enabled", true))
                }
            }
        }

        // Policy groups: accept both desktop `groups` (`strategy: manual|lowest-latency`, `members`) and Android-exported fields.
        val groups = mutableListOf<GroupEntry>()
        val groupNames = mutableSetOf<String>()
        json.optJSONArray("groups")?.let { array ->
            for (i in 0 until array.length()) {
                val item = array.optJSONObject(i) ?: continue
                val name = item.optString("name").trim()
                if (name.isEmpty()) continue
                groupNames += name
            }
            for (i in 0 until array.length()) {
                val item = array.optJSONObject(i) ?: continue
                val name = item.optString("name").trim()
                if (name.isEmpty()) continue
                val rawStrategy = item.optString("strategy", "select")
                val strategy = if (rawStrategy.equals("lowest-latency", true) ||
                    rawStrategy.equals("urltest", true) ||
                    rawStrategy.equals("url-test", true)
                ) {
                    "urltest"
                } else {
                    "select"
                }
                val directPolicies = item.optJSONArray("directPolicies").stringList().toMutableList()
                val selectedNames = item.optJSONArray("selectedNames").stringList().toMutableList()
                val subIndexes = item.optJSONArray("subscriptionIndexes").intList().toMutableList()
                val nodeIndexes = item.optJSONArray("nodeIndexes").intList().toMutableList()

                item.optJSONArray("members")?.let { members ->
                    for (m in 0 until members.length()) {
                        val member = members.optJSONObject(m) ?: continue
                        val from = member.optString("from").trim()
                        val node = member.optString("node").trim()
                        if (node.isEmpty()) continue
                        when {
                            from.equals("builtin", true) || node.equals("DIRECT", true) || node.equals("REJECT", true) ->
                                if (node !in directPolicies) directPolicies += node
                            from in groupNames || from.startsWith("policy:") ->
                                if (node !in directPolicies) directPolicies += node
                            from == "saved" -> {
                                val idx = nodes.indexOfFirst { it.displayName == node }
                                if (idx >= 0 && idx !in nodeIndexes) nodeIndexes += idx
                            }
                            else -> {
                                val subIdx = subNameToIndex[from] ?: subIdToIndex[from]
                                if (subIdx != null && subIdx !in subIndexes) subIndexes += subIdx
                                if (node !in selectedNames) selectedNames += node
                            }
                        }
                    }
                }

                val filter = item.optString("filter").takeIf { it.isNotBlank() && it != "null" }
                val keyword = item.optString("keyword").takeIf { it.isNotBlank() && it != "null" }
                val scope = item.optString("scope").takeIf { it.isNotBlank() && it != "null" }
                    ?: when {
                        keyword != null -> "contains"
                        selectedNames.isNotEmpty() -> "pick"
                        else -> "all"
                    }
                val effectiveFilter = filter ?: when {
                    scope == "pick" && selectedNames.isNotEmpty() ->
                        "^(" + selectedNames.joinToString("|") { Regex.escape(it) } + ")$"
                    scope == "contains" && !keyword.isNullOrBlank() ->
                        "(?i)" + Regex.escape(keyword)
                    else -> null
                }
                val finalSubIndexes = if (subIndexes.isEmpty() && nodeIndexes.isEmpty() && directPolicies.isEmpty() && subscriptions.isNotEmpty()) {
                    subscriptions.indices.toList()
                } else {
                    subIndexes.distinct()
                }
                groups += GroupEntry(
                    name = name,
                    icon = item.optString("icon").takeIf { it.isNotBlank() && it != "null" } ?: "none",
                    strategy = strategy,
                    subscriptionIndexes = finalSubIndexes,
                    nodeIndexes = nodeIndexes.distinct(),
                    directPolicies = directPolicies.distinct(),
                    filter = effectiveFilter,
                    selectedNames = selectedNames.distinct(),
                    scope = scope,
                    keyword = keyword,
                    tolerance = item.optInt("toleranceMs", item.optInt("tolerance", 50)).coerceIn(10, 5000),
                    intervalSecs = item.optInt("interval", item.optInt("interval_secs", 300)).coerceIn(60, 86400),
                )
            }
        }

        // Remote rule sources
        val remoteSources = mutableListOf<RemoteRuleSourceEntry>()
        json.optJSONArray("ruleSources")?.let { array ->
            for (i in 0 until array.length()) {
                val item = array.optJSONObject(i) ?: continue
                val url = item.optString("url").trim()
                if (url.isEmpty()) continue
                val id = item.optString("id").takeIf { it.isNotBlank() } ?: nextRemoteRuleSourceId()
                remoteSources += RemoteRuleSourceEntry(
                    id = id,
                    name = item.optString("name").trim().ifBlank { CoreCopy.defaultRemoteRuleSetName(remoteSources.size + 1) },
                    url = url,
                    target = item.optString("target").ifBlank { "__MANIS_GLOBAL__" },
                    enabled = item.optBoolean("enabled", true),
                    refreshInterval = item.optString("refresh").ifBlank { "24h" },
                )
            }
        }

        // Proxy DNS entries (from Android-exported state or desktop `state["proxy-dns.conf"]`)
        val proxyDnsEntries = mutableListOf<ProxyDnsEntry>()
        state.optJSONArray("proxyDnsEntries")?.let { array ->
            for (i in 0 until array.length()) {
                val item = array.optJSONObject(i) ?: continue
                val url = item.optString("url").trim()
                if (isValidProxyDnsUrl(url) && proxyDnsEntries.none { it.url == url }) {
                    proxyDnsEntries += ProxyDnsEntry(url = url, enabled = item.optBoolean("enabled", true))
                }
            }
        }
        state.optJSONObject("proxy-dns.conf")?.let { desktopDns ->
            extractDesktopStrings(desktopDns.opt("proxy-dns")).forEach { url ->
                if (isValidProxyDnsUrl(url) && proxyDnsEntries.none { it.url == url }) {
                    proxyDnsEntries += ProxyDnsEntry(url = url, enabled = true)
                }
            }
            extractDesktopStrings(desktopDns.opt("proxy-dns-disabled")).forEach { url ->
                if (isValidProxyDnsUrl(url) && proxyDnsEntries.none { it.url == url }) {
                    proxyDnsEntries += ProxyDnsEntry(url = url, enabled = false)
                }
            }
        }

        // Local rule groups & manual rule entries
        val ruleGroups = mutableListOf<RuleGroupEntry>()
        state.optJSONArray("ruleGroups")?.let { array ->
            for (i in 0 until array.length()) {
                val item = array.optJSONObject(i) ?: continue
                val name = item.optString("name").trim()
                if (name.isEmpty()) continue
                val id = item.optString("id").takeIf { it.isNotBlank() } ?: nextRuleGroupId()
                ruleGroups += RuleGroupEntry(
                    id = id,
                    name = name,
                    policy = item.optString("policy").ifBlank { "__MANIS_GLOBAL__" },
                    enabled = item.optBoolean("enabled", true),
                )
            }
        }
        val groupIds = ruleGroups.map { it.id }.toSet()
        val ruleEntries = mutableListOf<RuleEntry>()
        state.optJSONArray("ruleEntries")?.let { array ->
            for (i in 0 until array.length()) {
                val item = array.optJSONObject(i) ?: continue
                val kind = canonicalRuleKind(item.optString("kind")) ?: continue
                val groupId = item.optString("groupId")
                    .ifBlank { item.optString("group_id") }
                    .takeIf { it in groupIds }
                ruleEntries += RuleEntry(
                    kind = kind,
                    value = item.optString("value"),
                    policy = item.optString("policy").ifBlank { "DIRECT" },
                    enabled = item.optBoolean("enabled", true),
                    groupId = groupId,
                )
            }
        }

        // Desktop manual-rules.conf fallback parsing if `state.ruleEntries` wasn't present
        if (ruleEntries.isEmpty()) {
            state.optJSONObject("manual-rules.conf")?.let { desktopManual ->
                val rows = extractDesktopRows(desktopManual.opt("rule"))
                for (row in rows) {
                    if (row.size >= 3) {
                        val kind = canonicalRuleKind(row[0]) ?: continue
                        val value = row[1].trim()
                        val policy = row[2].trim().ifBlank { "DIRECT" }
                        val enabled = row.getOrNull(3)?.let { it == "1" || it.equals("true", true) } ?: true
                        ruleEntries += RuleEntry(kind = kind, value = value, policy = policy, enabled = enabled)
                    }
                }
            }
        }

        val ruleGroupOrder = state.optJSONArray("ruleGroupOrder").stringList()
        val defaultTarget = state.optString("defaultRuleTarget")
            .takeIf { it.isNotBlank() && it != "null" }
            ?: state.optJSONObject("default-rule-target.conf")
                ?.optString("format")
                ?.takeIf { it.isNotBlank() }
            ?: "__MANIS_GLOBAL__"
        val discoveredDns = subscriptions
            .filter { it.enabled }
            .flatMap { it.discoveredDns }
            .distinct()
            .take(MAX_PROXY_DNS_SERVERS)

        val tailscale = state.optJSONObject("tailscale")?.let { ts ->
            val subnets = ts.optJSONArray("subnetCidrs").stringList()
                .ifEmpty { ts.optJSONArray("subnet_cidrs").stringList() }
                .mapNotNull(::normalizeTailscaleCidr)
                .filter { it != TAILSCALE_IPV4_CIDR && it != TAILSCALE_IPV6_CIDR }
                .distinct()
                .take(MAX_TAILSCALE_SUBNETS)
            TailscaleConfig(
                enabled = ts.optBoolean("enabled", false),
                authKey = null,
                hostname = ts.optString("hostname")
                    .takeIf { it.isNotBlank() && it != "null" }
                    ?.let(::normalizeTailscaleHostname),
                controlUrl = ts.optString("controlUrl")
                    .ifBlank { ts.optString("control_url") }
                    .takeIf { it.isNotBlank() && it != "null" }
                    ?.let(::normalizeTailscaleControlUrl),
                subnetCidrs = subnets,
                exitNode = ts.optString("exitNode")
                    .ifBlank { ts.optString("exit_node") }
                    .takeIf { it.isNotBlank() && it != "null" && isValidTailscaleExitNode(it) },
            )
        } ?: TailscaleConfig()

        val config = MobileConfig(
            mode = mode,
            mixedPort = state.optInt("mixedPort", 7890).takeIf { it in 1024..65535 } ?: 7890,
            subscriptions = subscriptions,
            nodes = nodes,
            groups = groups,
            ruleGroups = ruleGroups,
            remoteRuleSources = remoteSources,
            ruleGroupOrder = ruleGroupOrder,
            defaultRuleTarget = defaultTarget,
            ruleEntries = ruleEntries,
            proxyDns = when (state.optString("proxyDnsMode")) {
                PROXY_DNS_SYSTEM -> PROXY_DNS_SYSTEM
                else -> PROXY_DNS_DOH
            },
            proxyDnsEntries = proxyDnsEntries.take(MAX_PROXY_DNS_SERVERS),
            discoveredDns = discoveredDns,
            tailscale = tailscale,
        )
        return previewOf(DESKTOP_FORMAT, config, language)
    }

    private fun previewOf(format: String, config: MobileConfig, language: String?): ConfigImportPreview =
        ConfigImportPreview(
            format = format,
            config = config,
            language = language,
            subscriptions = config.subscriptions.size,
            nodes = config.nodes.size,
            groups = config.groups.size,
            ruleGroups = config.ruleGroups.size,
            remoteRuleSources = config.remoteRuleSources.size,
            rules = config.ruleEntries.size,
            proxyDnsCount = config.proxyDnsEntries.size,
        )

    private fun extractDesktopStrings(raw: Any?): List<String> = when (raw) {
        is String -> listOf(raw)
        is JSONArray -> buildList {
            for (i in 0 until raw.length()) {
                when (val item = raw.opt(i)) {
                    is String -> add(item)
                    is JSONArray -> if (item.length() > 0) add(item.optString(0))
                }
            }
        }
        else -> emptyList()
    }

    private fun extractDesktopRows(raw: Any?): List<List<String>> = when (raw) {
        is JSONArray -> {
            if (raw.length() == 0) {
                emptyList()
            } else if (raw.opt(0) is JSONArray) {
                (0 until raw.length()).mapNotNull { i ->
                    raw.optJSONArray(i)?.stringList()
                }
            } else {
                listOf(raw.stringList())
            }
        }
        else -> emptyList()
    }

    private fun JSONArray?.stringList(): List<String> {
        if (this == null) return emptyList()
        return (0 until length()).mapNotNull { optString(it).takeIf { s -> s.isNotEmpty() } }
    }

    private fun JSONArray?.intList(): List<Int> {
        if (this == null) return emptyList()
        return (0 until length()).map { optInt(it) }
    }

    /** Strips `//` line comments, `/* */` block comments, and trailing commas outside string literals. */
    internal fun stripJsonc(input: String): String {
        val noComments = StringBuilder(input.length)
        var i = 0
        var inString = false
        var escaped = false
        while (i < input.length) {
            val ch = input[i]
            if (inString) {
                noComments.append(ch)
                if (escaped) {
                    escaped = false
                } else if (ch == '\\') {
                    escaped = true
                } else if (ch == '"') {
                    inString = false
                }
                i++
                continue
            }
            if (ch == '"') {
                inString = true
                noComments.append(ch)
                i++
                continue
            }
            if (ch == '/' && i + 1 < input.length && input[i + 1] == '/') {
                i += 2
                while (i < input.length && input[i] != '\n') i++
                continue
            }
            if (ch == '/' && i + 1 < input.length && input[i + 1] == '*') {
                i += 2
                while (i + 1 < input.length && !(input[i] == '*' && input[i + 1] == '/')) i++
                i = (i + 2).coerceAtMost(input.length)
                continue
            }
            noComments.append(ch)
            i++
        }

        // Remove trailing commas before `}` or `]` outside strings.
        val cleaned = noComments.toString()
        val out = StringBuilder(cleaned.length)
        inString = false
        escaped = false
        i = 0
        while (i < cleaned.length) {
            val ch = cleaned[i]
            if (inString) {
                out.append(ch)
                if (escaped) {
                    escaped = false
                } else if (ch == '\\') {
                    escaped = true
                } else if (ch == '"') {
                    inString = false
                }
                i++
                continue
            }
            if (ch == '"') {
                inString = true
                out.append(ch)
                i++
                continue
            }
            if (ch == ',') {
                var j = i + 1
                while (j < cleaned.length && cleaned[j].isWhitespace()) j++
                if (j < cleaned.length && (cleaned[j] == '}' || cleaned[j] == ']')) {
                    i++
                    continue
                }
            }
            out.append(ch)
            i++
        }
        return out.toString()
    }
}
