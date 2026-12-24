package dev.manis.app.core

import android.content.Context
import dev.manis.app.data.MobileConfig
import dev.manis.app.data.RemoteRuleCache
import dev.manis.app.data.Workspace
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

data class ServiceStatusModel(
    val appVersion: String = "",
    val coreVersion: String? = null,
    val controllerState: String = "offline",
    val proxyMode: String = "off",
    val routingMode: String = "rule",
    val activeConnections: Int = 0,
    val uploadTotalBytes: Long = 0L,
    val downloadTotalBytes: Long = 0L,
    val policyGroupCount: Int = 0,
    val customDohEnabledCount: Int = 0,
    val customDohTotalCount: Int = 0,
)

data class ServicePolicyCandidate(
    val name: String,
    val kind: String,
    val latencyMs: Long?,
    val alive: Boolean?,
)

data class ServicePolicyGroup(
    val name: String,
    val strategy: String,
    val allowsManualSelection: Boolean,
    val current: String?,
    val savedTarget: String?,
    val latencyMs: Long?,
    val candidates: List<ServicePolicyCandidate>,
)

data class ServicePolicyMember(
    val sourceId: String,
    val nodeName: String,
)

data class ServiceManagedPolicy(
    val id: String,
    val name: String,
    val strategy: String,
    val icon: String = "none",
    val matcherKind: String = "all",
    val nameFilter: String? = null,
    val members: List<ServicePolicyMember> = emptyList(),
)

data class ServiceSourceNode(
    val name: String,
    val sourceId: String,
    val runtimeProviderName: String? = null,
    val region: String = "--",
    val protocol: String = "Proxy",
    val latencyMs: Long? = null,
    val exitIp: String? = null,
    val alive: Boolean? = null,
    val selectedGlobal: Boolean = false,
)

data class ServiceNodeSourceGroup(
    val id: String,
    val subscriptionId: String? = null,
    val runtimeProviderName: String? = null,
    val name: String,
    val vehicle: String = "HTTPS",
    val detail: String = "pending",
    val lastUpdatedUnixSecs: Long = 0L,
    val collapsed: Boolean = false,
    val nodes: List<ServiceSourceNode> = emptyList(),
)

data class ServiceSubscriptionDnsInfo(
    val id: String,
    val custom: Boolean = false,
    val urls: List<String> = emptyList(),
)

data class ServiceManualRuleCondition(
    val kind: String,
    val parameter: String,
)

data class ServiceManualRule(
    val index: Int,
    val enabled: Boolean,
    val isCompound: Boolean,
    val expression: String,
    val target: String,
    val isFinal: Boolean,
)

data class ServiceLocalRuleGroup(
    val id: String,
    val name: String,
    val targetPolicy: String,
    val enabled: Boolean,
    val ruleCount: Int,
    val rules: List<ServiceManualRule>,
)

data class ServiceRemoteRuleSource(
    val id: String,
    val name: String,
    val targetPolicy: String,
    val enabled: Boolean,
    val ruleCount: Int,
    val urlHost: String? = null,
    val previewRules: List<String> = emptyList(),
)

data class ServiceRulesModel(
    val routingMode: String = "rule",
    val groupOrder: List<String> = emptyList(),
    val manualRules: List<ServiceManualRule> = emptyList(),
    val localGroups: List<ServiceLocalRuleGroup> = emptyList(),
    val remoteSources: List<ServiceRemoteRuleSource> = emptyList(),
    val fallbackTarget: String? = null,
)

data class ServiceRedactedSubscription(
    val id: String,
    val name: String,
    val enabled: Boolean,
    val urlHost: String?,
    val proxyDnsCount: Int,
    val customProxyDns: Boolean = false,
    val proxyDnsHosts: List<String> = emptyList(),
)

data class ServiceRedactedSingleNode(
    val id: String,
    val name: String,
    val enabled: Boolean = true,
)

data class ServiceTailscaleModel(
    val enabled: Boolean = false,
    val hostname: String = "manis-android",
    val hasAuthKey: Boolean = false,
    val controlUrl: String? = null,
    val subnetCidrs: List<String> = emptyList(),
    val exitNode: String? = null,
)

data class ServiceConfigSummary(
    val routingMode: String = "rule",
    val subscriptions: List<ServiceRedactedSubscription> = emptyList(),
    val singleNodes: List<ServiceRedactedSingleNode> = emptyList(),
    val singleNodeCount: Int = 0,
    val customDohCount: Int = 0,
    val tailscaleEnabled: Boolean = false,
    val tailscaleHostname: String? = null,
    val tailscale: ServiceTailscaleModel = ServiceTailscaleModel(),
)

data class ServiceSnapshotModel(
    val revision: Long = 0L,
    val language: String = "system",
    val status: ServiceStatusModel = ServiceStatusModel(),
    val globalTarget: String? = null,
    val policyGroups: List<ServicePolicyGroup> = emptyList(),
    val rules: ServiceRulesModel = ServiceRulesModel(),
    val config: ServiceConfigSummary = ServiceConfigSummary(),
    val nodeSources: List<ServiceNodeSourceGroup> = emptyList(),
    val managedPolicies: List<ServiceManagedPolicy> = emptyList(),
    val subscriptionDns: List<ServiceSubscriptionDnsInfo> = emptyList(),
    val collapsedGroups: List<String> = emptyList(),
)

data class ExplainResultModel(
    val target: String,
    val routingMode: String,
    val matchedSource: String,
    val matchedRule: String?,
    val targetPolicy: String,
    val resolvedExit: String?,
    val resolvedIps: List<String>,
    val notes: List<String>,
)

data class DnsAnswerModel(
    val name: String,
    val recordType: Int,
    val ttl: Int,
    val data: String,
)

data class DnsQueryResultModel(
    val host: String,
    val recordType: String,
    val status: Int,
    val ips: List<String>,
    val containsFakeIp: Boolean,
    val answers: List<DnsAnswerModel>,
)

data class AuditWarningModel(
    val kind: String,
    val severity: String,
    val process: String,
    val domainFamily: String,
    val summary: String,
    val exits: List<String>,
)

data class AuditHostRowModel(
    val host: String,
    val process: String,
    val exits: List<String>,
    val count: Int,
)

data class AuditResultModel(
    val totalObservations: Int,
    val warnings: List<AuditWarningModel>,
    val hosts: List<AuditHostRowModel>,
)

data class ServiceLogEntryModel(
    val sequence: Long,
    val source: String,
    val level: String,
    val timestampMs: Long,
    val message: String,
    val host: String?,
    val process: String?,
    val exit: String?,
)

data class ServiceLogsResultModel(
    val totalBuffered: Int,
    val returned: Int,
    val entries: List<ServiceLogEntryModel>,
)

data class ValidateConfigResultModel(
    val valid: Boolean,
    val summary: String,
    val warnings: List<String>,
    val errors: List<String>,
    val subscriptions: Int = 0,
    val singleNodes: Int = 0,
    val policyGroups: Int = 0,
    val ruleSources: Int = 0,
    val manualRules: Int = 0,
    val localRuleGroups: Int = 0,
)

data class AndroidRenderedProfileModel(
    val yaml: String,
    val warnings: List<String>,
    val providers: Int,
    val nodes: Int,
    val groups: Int,
    val rules: Int,
    val mixedPort: Int,
)

data class RemoteRefreshSummaryModel(
    val refreshed: Int,
    val errors: List<String>,
)

data class ServiceResult<T>(
    val ok: Boolean,
    val data: T? = null,
    val errorCode: String? = null,
    val errorMessage: String? = null,
)

/**
 * Pure Kotlin parser for `ManisService` JSON envelopes, kept decoupled from JNI so JVM unit tests
 * can verify wire compatibility directly.
 */
internal object ManisServiceWireParser {
    private fun JSONObject.optNonBlankString(vararg keys: String): String? {
        for (key in keys) {
            if (!has(key) || isNull(key)) continue
            val value = optString(key)
            if (value.isNotBlank() && value != "null") return value
        }
        return null
    }

    private fun parseStringArray(array: JSONArray?): List<String> {
        if (array == null) return emptyList()
        val out = mutableListOf<String>()
        for (i in 0 until array.length()) {
            val item = array.optString(i)
            if (item.isNotBlank() && item != "null") out += item
        }
        return out
    }

    fun parseSnapshotEnvelope(rawJson: String): ServiceResult<ServiceSnapshotModel> {
        val root = runCatching { JSONObject(rawJson) }.getOrElse {
            return ServiceResult(false, errorCode = "decode_error", errorMessage = it.message)
        }
        if (!root.optBoolean("ok", false)) {
            val err = root.optJSONObject("error")
            return ServiceResult(
                ok = false,
                errorCode = err?.optString("code"),
                errorMessage = err?.optString("message") ?: "Unknown service error",
            )
        }
        val data = root.optJSONObject("data")
            ?: return ServiceResult(false, errorCode = "missing_data", errorMessage = "Empty snapshot")
        return ServiceResult(true, data = parseSnapshot(data))
    }

    fun parseSnapshot(data: JSONObject): ServiceSnapshotModel {
        val statusObj = data.optJSONObject("status") ?: JSONObject()
        val policiesObj = data.optJSONObject("policies") ?: JSONObject()
        val rulesObj = data.optJSONObject("rules") ?: JSONObject()
        val configObj = data.optJSONObject("config") ?: JSONObject()

        val status = ServiceStatusModel(
            appVersion = statusObj.optString("app_version"),
            coreVersion = statusObj.optNonBlankString("core_version"),
            controllerState = statusObj.optString("controller_state", "offline"),
            proxyMode = statusObj.optString("proxy_mode", "off"),
            routingMode = statusObj.optString("routing_mode", "rule"),
            activeConnections = statusObj.optInt("active_connections", 0),
            uploadTotalBytes = statusObj.optLong("upload_total_bytes", 0L),
            downloadTotalBytes = statusObj.optLong("download_total_bytes", 0L),
            policyGroupCount = statusObj.optInt("policy_group_count", 0),
            customDohEnabledCount = statusObj.optInt("custom_doh_enabled_count", 0),
            customDohTotalCount = statusObj.optInt("custom_doh_total_count", 0),
        )

        val groups = mutableListOf<ServicePolicyGroup>()
        val groupsArr = policiesObj.optJSONArray("groups") ?: JSONArray()
        for (i in 0 until groupsArr.length()) {
            val item = groupsArr.optJSONObject(i) ?: continue
            val candidates = mutableListOf<ServicePolicyCandidate>()
            val candArr = item.optJSONArray("candidates") ?: JSONArray()
            for (j in 0 until candArr.length()) {
                val c = candArr.optJSONObject(j) ?: continue
                candidates += ServicePolicyCandidate(
                    name = c.optString("name"),
                    kind = c.optString("kind", "node"),
                    latencyMs = if (c.isNull("latency_ms")) null else c.optLong("latency_ms"),
                    alive = if (c.isNull("alive")) null else c.optBoolean("alive"),
                )
            }
            groups += ServicePolicyGroup(
                name = item.optString("name"),
                strategy = item.optString("strategy", "manual"),
                allowsManualSelection = item.optBoolean("allows_manual_selection", true),
                current = item.optNonBlankString("current"),
                savedTarget = item.optNonBlankString("saved_target"),
                latencyMs = if (item.isNull("latency_ms")) null else item.optLong("latency_ms"),
                candidates = candidates,
            )
        }

        val rules = parseRules(rulesObj)

        val subs = mutableListOf<ServiceRedactedSubscription>()
        val subsArr = configObj.optJSONArray("subscriptions") ?: JSONArray()
        for (i in 0 until subsArr.length()) {
            val s = subsArr.optJSONObject(i) ?: continue
            subs += ServiceRedactedSubscription(
                id = s.optString("id"),
                name = s.optString("name"),
                enabled = s.optBoolean("enabled", true),
                urlHost = s.optNonBlankString("url_host"),
                proxyDnsCount = s.optInt("proxy_dns_count", 0),
                customProxyDns = s.optBoolean("custom_proxy_dns", false),
                proxyDnsHosts = parseStringArray(s.optJSONArray("proxy_dns_hosts")),
            )
        }

        val singleNodes = mutableListOf<ServiceRedactedSingleNode>()
        val singleNodesArr = configObj.optJSONArray("single_nodes") ?: JSONArray()
        for (i in 0 until singleNodesArr.length()) {
            val n = singleNodesArr.optJSONObject(i) ?: continue
            singleNodes += ServiceRedactedSingleNode(
                id = n.optString("id"),
                name = n.optString("name"),
                enabled = n.optBoolean("enabled", true),
            )
        }

        val tailscaleObj = configObj.optJSONObject("tailscale")
        val tailscale = if (tailscaleObj != null) {
            ServiceTailscaleModel(
                enabled = tailscaleObj.optBoolean("enabled", false),
                hostname = tailscaleObj.optNonBlankString("hostname") ?: "manis-android",
                hasAuthKey = tailscaleObj.optBoolean("has_auth_key", false),
                controlUrl = tailscaleObj.optNonBlankString("control_url"),
                subnetCidrs = parseStringArray(tailscaleObj.optJSONArray("subnet_cidrs")),
                exitNode = tailscaleObj.optNonBlankString("exit_node"),
            )
        } else {
            ServiceTailscaleModel()
        }

        val customDohArr = configObj.optJSONArray("custom_proxy_dns")
            ?: configObj.optJSONArray("custom_doh")
        val config = ServiceConfigSummary(
            routingMode = configObj.optString("routing_mode", status.routingMode),
            subscriptions = subs,
            singleNodes = singleNodes,
            singleNodeCount = singleNodes.size,
            customDohCount = customDohArr?.length() ?: 0,
            tailscaleEnabled = tailscale.enabled,
            tailscaleHostname = tailscaleObj?.optNonBlankString("hostname"),
            tailscale = tailscale,
        )

        val nodeSources = parseNodeSources(data.optJSONArray("nodeSources"))
        val managedPolicies = parseManagedPolicies(data.optJSONArray("managedPolicies"))
        val subscriptionDns = parseSubscriptionDns(data.optJSONArray("subscriptionDns"))
        val collapsedGroups = parseStringArray(data.optJSONArray("collapsedGroups"))

        return ServiceSnapshotModel(
            revision = data.optLong("revision", 0L),
            language = data.optString("language", "system"),
            status = status,
            globalTarget = policiesObj.optNonBlankString("global_target"),
            policyGroups = groups,
            rules = rules,
            config = config,
            nodeSources = nodeSources,
            managedPolicies = managedPolicies,
            subscriptionDns = subscriptionDns,
            collapsedGroups = collapsedGroups,
        )
    }

    private fun parseNodeSources(array: JSONArray?): List<ServiceNodeSourceGroup> {
        if (array == null) return emptyList()
        val out = mutableListOf<ServiceNodeSourceGroup>()
        for (i in 0 until array.length()) {
            val g = array.optJSONObject(i) ?: continue
            val nodes = mutableListOf<ServiceSourceNode>()
            val nodesArr = g.optJSONArray("nodes") ?: JSONArray()
            for (j in 0 until nodesArr.length()) {
                val n = nodesArr.optJSONObject(j) ?: continue
                nodes += ServiceSourceNode(
                    name = n.optString("name"),
                    sourceId = n.optString("sourceId", n.optString("source_id")),
                    runtimeProviderName = n.optNonBlankString("runtimeProviderName", "runtime_provider_name"),
                    region = n.optNonBlankString("region") ?: "--",
                    protocol = n.optNonBlankString("protocol") ?: "Proxy",
                    latencyMs = if (n.isNull("latencyMs") && n.isNull("latency_ms")) {
                        null
                    } else if (n.has("latencyMs")) {
                        n.optLong("latencyMs")
                    } else {
                        n.optLong("latency_ms")
                    },
                    exitIp = n.optNonBlankString("exitIp", "exit_ip"),
                    alive = if (n.isNull("alive")) null else n.optBoolean("alive"),
                    selectedGlobal = n.optBoolean("selectedGlobal", n.optBoolean("selected_global", false)),
                )
            }
            out += ServiceNodeSourceGroup(
                id = g.optString("id"),
                subscriptionId = g.optNonBlankString("subscriptionId", "subscription_id"),
                runtimeProviderName = g.optNonBlankString("runtimeProviderName", "runtime_provider_name"),
                name = g.optString("name"),
                vehicle = g.optNonBlankString("vehicle") ?: "HTTPS",
                detail = g.optNonBlankString("detail") ?: "pending",
                lastUpdatedUnixSecs = g.optLong("lastUpdatedUnixSecs", g.optLong("last_updated_unix_secs", 0L)),
                collapsed = g.optBoolean("collapsed", false),
                nodes = nodes,
            )
        }
        return out
    }

    private fun parseManagedPolicies(array: JSONArray?): List<ServiceManagedPolicy> {
        if (array == null) return emptyList()
        val out = mutableListOf<ServiceManagedPolicy>()
        for (i in 0 until array.length()) {
            val p = array.optJSONObject(i) ?: continue
            val members = mutableListOf<ServicePolicyMember>()
            val memArr = p.optJSONArray("members") ?: JSONArray()
            for (j in 0 until memArr.length()) {
                val m = memArr.optJSONObject(j) ?: continue
                members += ServicePolicyMember(
                    sourceId = m.optString("sourceId", m.optString("source_id")),
                    nodeName = m.optString("nodeName", m.optString("node_name")),
                )
            }
            out += ServiceManagedPolicy(
                id = p.optString("id"),
                name = p.optString("name"),
                strategy = p.optString("strategy", "manual"),
                icon = p.optNonBlankString("icon") ?: "none",
                matcherKind = p.optString("matcherKind", p.optString("matcher_kind", "all")),
                nameFilter = p.optNonBlankString("nameFilter", "name_filter"),
                members = members,
            )
        }
        return out
    }

    private fun parseSubscriptionDns(array: JSONArray?): List<ServiceSubscriptionDnsInfo> {
        if (array == null) return emptyList()
        val out = mutableListOf<ServiceSubscriptionDnsInfo>()
        for (i in 0 until array.length()) {
            val item = array.optJSONObject(i) ?: continue
            out += ServiceSubscriptionDnsInfo(
                id = item.optString("id"),
                custom = item.optBoolean("custom", false),
                urls = parseStringArray(item.optJSONArray("urls")),
            )
        }
        return out
    }

    fun parseRules(rulesObj: JSONObject): ServiceRulesModel {
        val order = parseStringArray(rulesObj.optJSONArray("group_order"))
        val manual = parseManualRuleArray(rulesObj.optJSONArray("manual_rules"))
        val locals = mutableListOf<ServiceLocalRuleGroup>()
        val localArr = rulesObj.optJSONArray("local_groups") ?: JSONArray()
        for (i in 0 until localArr.length()) {
            val g = localArr.optJSONObject(i) ?: continue
            val groupRules = parseManualRuleArray(g.optJSONArray("rules"))
            locals += ServiceLocalRuleGroup(
                id = g.optString("id"),
                name = g.optString("name"),
                targetPolicy = g.optString("target_policy"),
                enabled = g.optBoolean("enabled", true),
                ruleCount = g.optInt("rule_count", groupRules.size),
                rules = groupRules,
            )
        }
        val remotes = mutableListOf<ServiceRemoteRuleSource>()
        val remoteArr = rulesObj.optJSONArray("remote_sources") ?: JSONArray()
        for (i in 0 until remoteArr.length()) {
            val r = remoteArr.optJSONObject(i) ?: continue
            remotes += ServiceRemoteRuleSource(
                id = r.optString("id"),
                name = r.optString("name").ifBlank { r.optString("id") },
                targetPolicy = r.optString("target_policy"),
                enabled = r.optBoolean("enabled", true),
                ruleCount = r.optInt("rule_count", 0),
                urlHost = r.optNonBlankString("url_host"),
                previewRules = parseStringArray(r.optJSONArray("preview_rules")),
            )
        }
        val fallback = rulesObj.optNonBlankString("final_target", "fallback_target")
            ?: rulesObj.optJSONObject("fallback")?.optNonBlankString("target")
            ?: "DIRECT"

        return ServiceRulesModel(
            routingMode = rulesObj.optString("routing_mode", "rule"),
            groupOrder = order,
            manualRules = manual,
            localGroups = locals,
            remoteSources = remotes,
            fallbackTarget = fallback,
        )
    }

    private fun parseManualRuleArray(array: JSONArray?): List<ServiceManualRule> {
        if (array == null) return emptyList()
        val list = mutableListOf<ServiceManualRule>()
        for (i in 0 until array.length()) {
            val item = array.optJSONObject(i) ?: continue
            val expression = item.optNonBlankString("match_expression", "expression", "matcher")
                ?: run {
                    val kind = item.optString("kind")
                    val param = item.optString("parameter")
                    if (param.isNotBlank()) "$kind,$param" else kind
                }
            val target = item.optNonBlankString("target_policy", "target") ?: "DIRECT"
            list += ServiceManualRule(
                index = item.optInt("index", i),
                enabled = item.optBoolean("enabled", true),
                isCompound = item.optBoolean(
                    "is_compound",
                    expression.startsWith("AND,", ignoreCase = true) || expression.contains(" AND "),
                ),
                expression = expression,
                target = target,
                isFinal = item.optBoolean("is_final", expression.equals("FINAL", ignoreCase = true)),
            )
        }
        return list
    }

    fun parseExplainEnvelope(rawJson: String): ServiceResult<ExplainResultModel> {
        val root = runCatching { JSONObject(rawJson) }.getOrElse {
            return ServiceResult(false, errorCode = "decode_error", errorMessage = it.message)
        }
        if (!root.optBoolean("ok", false)) {
            val err = root.optJSONObject("error")
            return ServiceResult(false, errorCode = err?.optString("code"), errorMessage = err?.optString("message"))
        }
        val d = root.optJSONObject("data") ?: return ServiceResult(false, errorMessage = "Empty explain data")
        val ips = parseStringArray(d.optJSONArray("resolved_ips"))
        val notes = parseStringArray(d.optJSONArray("notes")).toMutableList()
        d.optNonBlankString("note")?.let { if (it !in notes) notes += it }
        return ServiceResult(
            ok = true,
            data = ExplainResultModel(
                target = d.optString("target"),
                routingMode = d.optString("routing_mode", "rule"),
                matchedSource = d.optString("matched_source", d.optString("source_kind", "fallback")),
                matchedRule = d.optNonBlankString("matched_rule"),
                targetPolicy = d.optString("target_policy"),
                resolvedExit = d.optNonBlankString("resolved_exit"),
                resolvedIps = ips,
                notes = notes,
            ),
        )
    }

    fun parseDnsEnvelope(rawJson: String): ServiceResult<DnsQueryResultModel> {
        val root = runCatching { JSONObject(rawJson) }.getOrElse {
            return ServiceResult(false, errorCode = "decode_error", errorMessage = it.message)
        }
        if (!root.optBoolean("ok", false)) {
            val err = root.optJSONObject("error")
            return ServiceResult(false, errorCode = err?.optString("code"), errorMessage = err?.optString("message"))
        }
        val d = root.optJSONObject("data") ?: return ServiceResult(false, errorMessage = "Empty DNS data")
        val ips = parseStringArray(d.optJSONArray("ips"))
        val answers = mutableListOf<DnsAnswerModel>()
        d.optJSONArray("answers")?.let { arr ->
            for (i in 0 until arr.length()) {
                val a = arr.optJSONObject(i) ?: continue
                answers += DnsAnswerModel(
                    name = a.optString("name"),
                    recordType = a.optInt("record_type", 0),
                    ttl = a.optInt("ttl", 0),
                    data = a.optString("data"),
                )
            }
        }
        return ServiceResult(
            ok = true,
            data = DnsQueryResultModel(
                host = d.optString("host"),
                recordType = d.optString("record_type", "A"),
                status = d.optInt("status", 0),
                ips = ips,
                containsFakeIp = d.optBoolean("contains_fake_ip", false),
                answers = answers,
            ),
        )
    }

    fun parseAuditEnvelope(rawJson: String): ServiceResult<AuditResultModel> {
        val root = runCatching { JSONObject(rawJson) }.getOrElse {
            return ServiceResult(false, errorCode = "decode_error", errorMessage = it.message)
        }
        if (!root.optBoolean("ok", false)) {
            val err = root.optJSONObject("error")
            return ServiceResult(false, errorCode = err?.optString("code"), errorMessage = err?.optString("message"))
        }
        val d = root.optJSONObject("data") ?: return ServiceResult(false, errorMessage = "Empty audit data")
        val warnings = mutableListOf<AuditWarningModel>()
        d.optJSONArray("warnings")?.let { arr ->
            for (i in 0 until arr.length()) {
                val w = arr.optJSONObject(i) ?: continue
                val exits = mutableListOf<String>()
                w.optJSONArray("exits")?.let { e ->
                    for (j in 0 until e.length()) {
                        val exitItem = e.opt(j)
                        when (exitItem) {
                            is JSONObject -> exits += exitItem.optString("exit")
                            else -> exits += exitItem.toString()
                        }
                    }
                }
                warnings += AuditWarningModel(
                    kind = w.optString("kind", "split_routing"),
                    severity = w.optString("severity", "warn"),
                    process = w.optString("process"),
                    domainFamily = w.optString("domain_family"),
                    summary = w.optString("summary", w.optString("reason")),
                    exits = exits,
                )
            }
        }
        val hosts = mutableListOf<AuditHostRowModel>()
        d.optJSONArray("hosts")?.let { arr ->
            for (i in 0 until arr.length()) {
                val h = arr.optJSONObject(i) ?: continue
                val exits = mutableListOf<String>()
                h.optJSONArray("exits")?.let { e ->
                    for (j in 0 until e.length()) {
                        val exitItem = e.opt(j)
                        when (exitItem) {
                            is JSONObject -> exits += exitItem.optString("exit")
                            else -> exits += exitItem.toString()
                        }
                    }
                }
                hosts += AuditHostRowModel(
                    host = h.optString("host"),
                    process = h.optString("process"),
                    exits = exits,
                    count = h.optInt("observations", h.optInt("count", 1)),
                )
            }
        }
        return ServiceResult(
            ok = true,
            data = AuditResultModel(
                totalObservations = d.optInt("total_observations", 0),
                warnings = warnings,
                hosts = hosts,
            ),
        )
    }

    fun parseLogsEnvelope(rawJson: String): ServiceResult<ServiceLogsResultModel> {
        val root = runCatching { JSONObject(rawJson) }.getOrElse {
            return ServiceResult(false, errorCode = "decode_error", errorMessage = it.message)
        }
        if (!root.optBoolean("ok", false)) {
            val err = root.optJSONObject("error")
            return ServiceResult(false, errorCode = err?.optString("code"), errorMessage = err?.optString("message"))
        }
        val d = root.optJSONObject("data") ?: return ServiceResult(false, errorMessage = "Empty logs data")
        val entries = mutableListOf<ServiceLogEntryModel>()
        d.optJSONArray("entries")?.let { arr ->
            for (i in 0 until arr.length()) {
                val e = arr.optJSONObject(i) ?: continue
                entries += ServiceLogEntryModel(
                    sequence = e.optLong("sequence", i.toLong()),
                    source = e.optString("source", "kernel"),
                    level = e.optString("level", "info"),
                    timestampMs = e.optLong("timestamp_ms", 0L),
                    message = e.optString("message"),
                    host = e.optNonBlankString("host"),
                    process = e.optNonBlankString("process"),
                    exit = e.optNonBlankString("exit"),
                )
            }
        }
        return ServiceResult(
            ok = true,
            data = ServiceLogsResultModel(
                totalBuffered = d.optInt("total_buffered", entries.size),
                returned = d.optInt("returned", entries.size),
                entries = entries,
            ),
        )
    }

    fun parseAndroidRenderEnvelope(rawJson: String): ServiceResult<AndroidRenderedProfileModel> {
        val root = runCatching { JSONObject(rawJson) }.getOrElse {
            return ServiceResult(false, errorCode = "decode_error", errorMessage = it.message)
        }
        if (!root.optBoolean("ok", false)) {
            val err = root.optJSONObject("error")
            return ServiceResult(false, errorCode = err?.optString("code"), errorMessage = err?.optString("message"))
        }
        val d = root.optJSONObject("data") ?: return ServiceResult(false, errorMessage = "Empty render data")
        val warnings = parseStringArray(d.optJSONArray("warnings"))
        return ServiceResult(
            ok = true,
            data = AndroidRenderedProfileModel(
                yaml = d.optString("yaml"),
                warnings = warnings,
                providers = d.optInt("providers", 0),
                nodes = d.optInt("nodes", 0),
                groups = d.optInt("groups", 0),
                rules = d.optInt("rules", 0),
                mixedPort = d.optInt("mixedPort", d.optInt("mixed_port", 7890)),
            ),
        )
    }

    fun parseValidateConfigEnvelope(rawJson: String): ServiceResult<ValidateConfigResultModel> {
        val root = runCatching { JSONObject(rawJson) }.getOrElse {
            return ServiceResult(false, errorCode = "decode_error", errorMessage = it.message)
        }
        if (!root.optBoolean("ok", false)) {
            val err = root.optJSONObject("error")
            val msg = err?.optString("message") ?: "Configuration validation failed"
            return ServiceResult(
                ok = true,
                data = ValidateConfigResultModel(
                    valid = false,
                    summary = msg,
                    warnings = emptyList(),
                    errors = listOf(msg),
                ),
            )
        }
        val d = root.optJSONObject("data") ?: JSONObject()
        val warnings = parseStringArray(d.optJSONArray("warnings"))
        val errors = parseStringArray(d.optJSONArray("errors"))
        val subscriptions = d.optInt("subscriptions", 0)
        val singleNodes = d.optInt("single_nodes", 0)
        val policyGroups = d.optInt("policy_groups", 0)
        val ruleSources = d.optInt("rule_sources", 0)
        val manualRules = d.optInt("manual_rules", 0)
        val localRuleGroups = d.optInt("local_rule_groups", 0)
        val summary = d.optNonBlankString("summary")
            ?: "$subscriptions 个订阅 · $singleNodes 个单节点 · $policyGroups 个策略组 · $localRuleGroups 个本地规则组 · $ruleSources 个远程规则集 · $manualRules 条手动规则"
        return ServiceResult(
            ok = true,
            data = ValidateConfigResultModel(
                valid = d.optBoolean("valid", errors.isEmpty()),
                summary = summary,
                warnings = warnings,
                errors = errors,
                subscriptions = subscriptions,
                singleNodes = singleNodes,
                policyGroups = policyGroups,
                ruleSources = ruleSources,
                manualRules = manualRules,
                localRuleGroups = localRuleGroups,
            ),
        )
    }

    fun parseRemoteRefreshEnvelope(rawJson: String): ServiceResult<RemoteRefreshSummaryModel> {
        val root = runCatching { JSONObject(rawJson) }.getOrElse {
            return ServiceResult(false, errorCode = "decode_error", errorMessage = it.message)
        }
        if (!root.optBoolean("ok", false)) {
            val err = root.optJSONObject("error")
            return ServiceResult(false, errorCode = err?.optString("code"), errorMessage = err?.optString("message"))
        }
        val d = root.optJSONObject("data") ?: JSONObject()
        return ServiceResult(
            ok = true,
            data = RemoteRefreshSummaryModel(
                refreshed = d.optInt("refreshed", 0),
                errors = parseStringArray(d.optJSONArray("errors")),
            ),
        )
    }
}

/**
 * Shared Rust `ManisService` client for Android.
 *
 * Persists portable configuration in `filesDir/manis/config.jsonc` (`manis-config-v2`) and
 * per-device state in `filesDir/manis/cache/local-state.json` (`0o600`), matching macOS & Linux.
 */
internal object ManisServiceClient {
    private val _snapshot = MutableStateFlow(ServiceSnapshotModel())
    val snapshot: StateFlow<ServiceSnapshotModel> = _snapshot.asStateFlow()

    @Volatile
    private var initialized = false

    @Volatile
    private var storeDirectory: File? = null

    fun storeDir(context: Context): File = File(context.filesDir, "manis").apply { mkdirs() }

    fun mihomoDir(context: Context): File = File(storeDir(context), "mihomo").apply { mkdirs() }

    fun hasRunnableSources(snap: ServiceSnapshotModel = _snapshot.value): Boolean =
        snap.config.subscriptions.any { it.enabled } ||
            snap.config.singleNodes.any { it.enabled } ||
            snap.config.tailscale.enabled

    fun ensureInitialized(context: Context) {
        if (initialized) return
        synchronized(this) {
            if (initialized) return
            val dir = storeDir(context)
            storeDirectory = dir
            migrateLegacyTailscaleStateIfNeeded(context, dir)
            runCatching {
                val raw = Native.openService(dir.absolutePath)
                ManisServiceWireParser.parseSnapshotEnvelope(raw).data?.let {
                    _snapshot.value = it
                }
                migrateLegacyWorkspaceIfNeeded(context, dir)
                initialized = true
            }.onFailure { error ->
                android.util.Log.w("Manis", "ManisService open failed", error)
            }
        }
    }

    private fun migrateLegacyTailscaleStateIfNeeded(context: Context, storeDir: File) {
        val legacyDir = File(File(context.filesDir, "mihomo"), "tailscale")
        val targetDir = File(File(storeDir, "mihomo"), "tailscale")
        if (!legacyDir.isDirectory || targetDir.exists()) return
        runCatching {
            legacyDir.copyRecursively(targetDir, overwrite = false)
        }
    }

    private fun migrateLegacyWorkspaceIfNeeded(context: Context, storeDir: File) {
        val configFile = File(storeDir, "config.jsonc")
        val markerFile = File(File(storeDir, "cache"), "migrated-v3.flag")
        if (configFile.isFile || markerFile.isFile) return
        val legacy = Workspace.config.value
        val hasAny = legacy.subscriptions.isNotEmpty() ||
            legacy.nodes.isNotEmpty() ||
            legacy.groups.isNotEmpty() ||
            legacy.ruleGroups.isNotEmpty() ||
            legacy.ruleEntries.isNotEmpty() ||
            legacy.remoteRuleSources.isNotEmpty() ||
            legacy.tailscale.enabled
        if (!hasAny) {
            markerFile.parentFile?.mkdirs()
            runCatching { markerFile.writeText("empty") }
            return
        }
        syncLegacyConfigToService(context, legacy)
        markerFile.parentFile?.mkdirs()
        runCatching { markerFile.writeText("migrated") }
    }

    /**
     * One-time migration from legacy Android `workspace.json` (`MobileConfig`) into `ManisService`
     * `config.jsonc` (`manis-config-v2`) + `cache/local-state.json`.
     */
    fun syncLegacyConfigToService(context: Context, config: MobileConfig) {
        if (!initialized && storeDirectory == null) {
            storeDirectory = storeDir(context)
        }
        runCatching {
            dispatchRaw(
                JSONObject().apply {
                    put("command", "control")
                    put(
                        "params",
                        JSONObject().apply {
                            put("method", "set_routing_mode")
                            put("params", JSONObject().put("mode", config.mode))
                        },
                    )
                },
            )
            val customGlobalDoh = config.proxyDnsEntries.filter { it.enabled }.map { it.url }
            for (sub in config.subscriptions) {
                val subDoh = when {
                    customGlobalDoh.isNotEmpty() -> customGlobalDoh
                    sub.discoveredDns.isNotEmpty() -> sub.discoveredDns
                    else -> emptyList()
                }
                val params = JSONObject().apply {
                    put("name", sub.name.ifBlank { "Subscription" })
                    put("url", sub.url)
                    put("enabled", sub.enabled)
                    if (customGlobalDoh.isNotEmpty()) {
                        put("proxy_dns_mode", "custom")
                        put("proxy_dns_urls", JSONArray(subDoh))
                    }
                }
                dispatchRaw(JSONObject().put("command", "upsert_subscription").put("params", params))
            }
            for (node in config.nodes) {
                dispatchRaw(
                    JSONObject().apply {
                        put("command", "upsert_single_node")
                        put(
                            "params",
                            JSONObject().apply {
                                put("name", node.displayName)
                                put("link", node.link)
                                put("enabled", node.enabled)
                            },
                        )
                    },
                )
            }
            for (group in config.groups) {
                val strategy = when (group.strategy.lowercase()) {
                    "url-test", "urltest", "latency" -> "latency"
                    else -> "manual"
                }
                val matcherKind = when (group.scope) {
                    "contains" -> "name_contains"
                    else -> "all"
                }
                dispatchRaw(
                    JSONObject().apply {
                        put("command", "upsert_policy_group")
                        put(
                            "params",
                            JSONObject().apply {
                                put("name", group.name)
                                put("strategy", strategy)
                                put("icon", group.icon)
                                put("matcher_kind", matcherKind)
                                if (!group.keyword.isNullOrBlank()) {
                                    put("name_filter", group.keyword)
                                }
                            },
                        )
                    },
                )
            }

            val migratedOrderIds = mutableMapOf<String, String>()
            for (rg in config.ruleGroups) {
                val groupRules = JSONArray()
                for (entry in config.ruleEntries.filter { it.groupId == rg.id }) {
                    val storageKind = mapRuleKindToStorageKey(entry.kind) ?: continue
                    if (storageKind == "final") continue
                    groupRules.put(
                        JSONObject().apply {
                            put(
                                "conditions",
                                JSONArray().put(
                                    JSONObject()
                                        .put("kind", storageKind)
                                        .put("parameter", entry.value),
                                ),
                            )
                            put("enabled", entry.enabled)
                        },
                    )
                }
                val raw = dispatchRaw(
                    JSONObject().apply {
                        put("command", "upsert_local_rule_group")
                        put(
                            "params",
                            JSONObject().apply {
                                put("name", rg.name.ifBlank { "Rule Group" })
                                put("target_policy", rg.policy.ifBlank { "DIRECT" })
                                put("enabled", rg.enabled)
                                put("rules", groupRules)
                            },
                        )
                    },
                )
                ManisServiceWireParser.parseSnapshotEnvelope(raw).data
                    ?.rules?.localGroups?.lastOrNull { it.name == rg.name }
                    ?.let { migratedOrderIds[rg.id] = it.id }
            }

            for (remote in config.remoteRuleSources) {
                val cached = RemoteRuleCache.readContent(context, remote.id)
                val params = JSONObject().apply {
                    put("name", remote.name.ifBlank { "Remote Rules" })
                    put("url", remote.url)
                    put("target_policy", remote.target.ifBlank { "DIRECT" })
                    put("enabled", remote.enabled)
                    if (cached.isNotBlank()) put("content", cached)
                }
                val raw = dispatchRaw(
                    JSONObject().put("command", "upsert_remote_rule_source").put("params", params),
                )
                ManisServiceWireParser.parseSnapshotEnvelope(raw).data
                    ?.rules?.remoteSources?.lastOrNull { it.name == remote.name }
                    ?.let { migratedOrderIds[remote.id] = it.id }
            }

            for (entry in config.ruleEntries.filter { it.groupId == null }) {
                val storageKind = mapRuleKindToStorageKey(entry.kind) ?: continue
                if (storageKind == "final") {
                    dispatchRaw(
                        JSONObject().apply {
                            put("command", "set_fallback_policy")
                            put("params", JSONObject().put("target", entry.policy))
                        },
                    )
                } else {
                    dispatchRaw(
                        JSONObject().apply {
                            put("command", "upsert_manual_rule")
                            put(
                                "params",
                                JSONObject().apply {
                                    put(
                                        "conditions",
                                        JSONArray().put(
                                            JSONObject()
                                                .put("kind", storageKind)
                                                .put("parameter", entry.value),
                                        ),
                                    )
                                    put("target", entry.policy)
                                    put("enabled", entry.enabled)
                                },
                            )
                        },
                    )
                }
            }

            val mappedOrder = config.normalizedRuleBlockOrder().mapNotNull { key ->
                if (key == "manual") "manual" else migratedOrderIds[key]
            }
            if (mappedOrder.isNotEmpty()) {
                dispatchRaw(
                    JSONObject().apply {
                        put("command", "reorder_rule_pipeline")
                        put("params", JSONObject().put("order", JSONArray(mappedOrder)))
                    },
                )
            }

            if (!config.defaultRuleTarget.isNullOrBlank()) {
                dispatchRaw(
                    JSONObject().apply {
                        put("command", "set_fallback_policy")
                        put("params", JSONObject().put("target", config.defaultRuleTarget))
                    },
                )
            }

            if (config.tailscale.enabled || !config.tailscale.isEmptyDefault) {
                dispatchRaw(
                    JSONObject().apply {
                        put("command", "set_tailscale")
                        put(
                            "params",
                            JSONObject().apply {
                                put("enabled", config.tailscale.enabled)
                                config.tailscale.authKey?.let { put("auth_key", it) }
                                config.tailscale.hostname?.let { put("hostname", it) }
                                config.tailscale.controlUrl?.let { put("control_url", it) }
                                config.tailscale.exitNode?.let { put("exit_node", it) }
                                put("subnet_cidrs", JSONArray(config.tailscale.subnetCidrs))
                            },
                        )
                    },
                )
            }
            val rawSnap = dispatchRaw(JSONObject().put("command", "get_snapshot"))
            ManisServiceWireParser.parseSnapshotEnvelope(rawSnap).data?.let { _snapshot.value = it }
        }
    }

    private fun dispatchRaw(payload: JSONObject): String =
        Native.dispatchService(payload.toString())

    private fun parseAndPublishSnapshot(raw: String): ServiceResult<ServiceSnapshotModel> {
        val parsed = ManisServiceWireParser.parseSnapshotEnvelope(raw)
        parsed.data?.let { _snapshot.value = it }
        return parsed
    }

    private fun requireOkAndRefresh(raw: String, fallbackError: String): ServiceResult<ServiceSnapshotModel> {
        val root = runCatching { JSONObject(raw) }.getOrNull()
        if (root?.optBoolean("ok", false) != true) {
            val err = root?.optJSONObject("error")
            return ServiceResult(
                ok = false,
                errorCode = err?.optString("code"),
                errorMessage = err?.optString("message") ?: fallbackError,
            )
        }
        return refreshSnapshotSync()
    }

    fun refreshSnapshotSync(): ServiceResult<ServiceSnapshotModel> {
        if (!initialized) return ServiceResult(false, errorMessage = "Service not initialized")
        return parseAndPublishSnapshot(dispatchRaw(JSONObject().put("command", "get_snapshot")))
    }

    suspend fun refreshSnapshot(): ServiceResult<ServiceSnapshotModel> = withContext(Dispatchers.IO) {
        refreshSnapshotSync()
    }

    // MARK: - Policies & Routing Mode

    suspend fun selectPolicy(group: String, node: String): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            val raw = dispatchRaw(
                JSONObject().apply {
                    put("command", "control")
                    put(
                        "params",
                        JSONObject().apply {
                            put("method", "select_policy")
                            put("params", JSONObject().put("group", group).put("node", node))
                        },
                    )
                },
            )
            requireOkAndRefresh(raw, "Failed to switch policy")
        }

    suspend fun selectGlobalNode(sourceId: String, nodeName: String): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            val raw = dispatchRaw(
                JSONObject().apply {
                    put("command", "select_global_node")
                    put(
                        "params",
                        JSONObject().put("source_id", sourceId).put("node_name", nodeName),
                    )
                },
            )
            parseAndPublishSnapshot(raw)
        }

    suspend fun setRoutingMode(mode: String): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            val raw = dispatchRaw(
                JSONObject().apply {
                    put("command", "control")
                    put(
                        "params",
                        JSONObject().apply {
                            put("method", "set_routing_mode")
                            put("params", JSONObject().put("mode", mode))
                        },
                    )
                },
            )
            requireOkAndRefresh(raw, "Failed to set routing mode")
        }

    suspend fun upsertPolicyGroup(
        id: String?,
        name: String,
        strategy: String,
        icon: String = "none",
        matcherKind: String = "all",
        nameFilter: String? = null,
        members: List<ServicePolicyMember> = emptyList(),
    ): ServiceResult<ServiceSnapshotModel> = withContext(Dispatchers.IO) {
        if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
        val memArr = JSONArray()
        for (m in members) {
            memArr.put(JSONObject().put("sourceId", m.sourceId).put("nodeName", m.nodeName))
        }
        val params = JSONObject().apply {
            if (!id.isNullOrBlank()) put("id", id)
            put("name", name.trim())
            put("strategy", strategy)
            put("icon", icon)
            put("matcher_kind", matcherKind)
            if (!nameFilter.isNullOrBlank()) put("name_filter", nameFilter.trim())
            if (memArr.length() > 0) put("members", memArr)
        }
        parseAndPublishSnapshot(
            dispatchRaw(JSONObject().put("command", "upsert_policy_group").put("params", params)),
        )
    }

    suspend fun removePolicyGroup(id: String): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "remove_policy_group")
                        .put("params", JSONObject().put("id", id)),
                ),
            )
        }

    // MARK: - Subscriptions & Single Nodes

    suspend fun upsertSubscription(
        id: String?,
        name: String,
        url: String,
        enabled: Boolean = true,
        proxyDnsMode: String? = null,
        proxyDnsUrls: List<String> = emptyList(),
    ): ServiceResult<ServiceSnapshotModel> = withContext(Dispatchers.IO) {
        if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
        val params = JSONObject().apply {
            if (!id.isNullOrBlank()) put("id", id)
            put("name", name.trim())
            put("url", url.trim())
            put("enabled", enabled)
            if (!proxyDnsMode.isNullOrBlank()) put("proxy_dns_mode", proxyDnsMode)
            if (proxyDnsUrls.isNotEmpty()) put("proxy_dns_urls", JSONArray(proxyDnsUrls))
        }
        parseAndPublishSnapshot(
            dispatchRaw(JSONObject().put("command", "upsert_subscription").put("params", params)),
        )
    }

    suspend fun toggleSubscription(id: String, enabled: Boolean): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "toggle_subscription")
                        .put("params", JSONObject().put("id", id).put("enabled", enabled)),
                ),
            )
        }

    suspend fun removeSubscription(id: String): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "remove_subscription")
                        .put("params", JSONObject().put("id", id)),
                ),
            )
        }

    suspend fun refreshSubscription(id: String): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "refresh_subscription")
                        .put("params", JSONObject().put("id", id)),
                ),
            )
        }

    suspend fun refreshAllEnabledSubscriptions(): Pair<Int, List<String>> = withContext(Dispatchers.IO) {
        if (!initialized) return@withContext 0 to listOf("Service not initialized")
        val enabledIds = _snapshot.value.config.subscriptions.filter { it.enabled }.map { it.id }
        var okCount = 0
        val errors = mutableListOf<String>()
        for (id in enabledIds) {
            val res = parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "refresh_subscription")
                        .put("params", JSONObject().put("id", id)),
                ),
            )
            if (res.ok) okCount += 1 else errors += (res.errorMessage ?: "Refresh failed")
        }
        okCount to errors
    }

    suspend fun upsertSingleNode(
        id: String?,
        name: String,
        link: String,
        enabled: Boolean = true,
    ): ServiceResult<ServiceSnapshotModel> = withContext(Dispatchers.IO) {
        if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
        val params = JSONObject().apply {
            if (!id.isNullOrBlank()) put("id", id)
            put("name", name.trim())
            put("link", link.trim())
            put("enabled", enabled)
        }
        parseAndPublishSnapshot(
            dispatchRaw(JSONObject().put("command", "upsert_single_node").put("params", params)),
        )
    }

    suspend fun toggleSingleNode(id: String, enabled: Boolean): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "toggle_single_node")
                        .put("params", JSONObject().put("id", id).put("enabled", enabled)),
                ),
            )
        }

    suspend fun removeSingleNode(id: String): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "remove_single_node")
                        .put("params", JSONObject().put("id", id)),
                ),
            )
        }

    // MARK: - Language & Tailscale

    suspend fun setLanguage(preference: String): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "set_language")
                        .put("params", JSONObject().put("preference", preference)),
                ),
            )
        }

    suspend fun setTailscale(
        enabled: Boolean,
        authKey: String? = null,
        hostname: String? = null,
        controlUrl: String? = null,
        exitNode: String? = null,
        subnetCidrs: List<String> = emptyList(),
    ): ServiceResult<ServiceSnapshotModel> = withContext(Dispatchers.IO) {
        if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
        val params = JSONObject().apply {
            put("enabled", enabled)
            if (authKey != null) put("auth_key", authKey)
            if (hostname != null) put("hostname", hostname)
            if (controlUrl != null) put("control_url", controlUrl)
            if (exitNode != null) put("exit_node", exitNode)
            put("subnet_cidrs", JSONArray(subnetCidrs))
        }
        parseAndPublishSnapshot(
            dispatchRaw(JSONObject().put("command", "set_tailscale").put("params", params)),
        )
    }

    // MARK: - Rules Pipeline

    suspend fun upsertManualRule(
        index: Int?,
        conditions: List<ServiceManualRuleCondition>,
        target: String,
        enabled: Boolean = true,
    ): ServiceResult<ServiceSnapshotModel> = withContext(Dispatchers.IO) {
        if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
        val condArr = JSONArray()
        for (c in conditions) {
            condArr.put(
                JSONObject()
                    .put("kind", mapRuleKindToStorageKey(c.kind) ?: c.kind.lowercase())
                    .put("parameter", c.parameter.trim()),
            )
        }
        val params = JSONObject().apply {
            if (index != null) put("index", index)
            put("conditions", condArr)
            put("target", target)
            put("enabled", enabled)
        }
        parseAndPublishSnapshot(
            dispatchRaw(JSONObject().put("command", "upsert_manual_rule").put("params", params)),
        )
    }

    suspend fun toggleManualRule(index: Int, enabled: Boolean): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "toggle_manual_rule")
                        .put("params", JSONObject().put("index", index).put("enabled", enabled)),
                ),
            )
        }

    suspend fun removeManualRule(index: Int): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "remove_manual_rule")
                        .put("params", JSONObject().put("index", index)),
                ),
            )
        }

    suspend fun upsertLocalRuleGroup(
        id: String?,
        name: String,
        targetPolicy: String,
        enabled: Boolean = true,
        rules: List<Pair<List<ServiceManualRuleCondition>, Boolean>>,
    ): ServiceResult<ServiceSnapshotModel> = withContext(Dispatchers.IO) {
        if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
        val rulesArr = JSONArray()
        for ((conds, ruleEnabled) in rules) {
            val cArr = JSONArray()
            for (c in conds) {
                cArr.put(
                    JSONObject()
                        .put("kind", mapRuleKindToStorageKey(c.kind) ?: c.kind.lowercase())
                        .put("parameter", c.parameter.trim()),
                )
            }
            if (cArr.length() > 0) {
                rulesArr.put(JSONObject().put("conditions", cArr).put("enabled", ruleEnabled))
            }
        }
        val params = JSONObject().apply {
            if (!id.isNullOrBlank()) put("id", id)
            put("name", name.trim())
            put("target_policy", targetPolicy)
            put("enabled", enabled)
            put("rules", rulesArr)
        }
        parseAndPublishSnapshot(
            dispatchRaw(JSONObject().put("command", "upsert_local_rule_group").put("params", params)),
        )
    }

    suspend fun removeLocalRuleGroup(id: String): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "remove_local_rule_group")
                        .put("params", JSONObject().put("id", id)),
                ),
            )
        }

    suspend fun upsertRemoteRuleSource(
        id: String?,
        name: String,
        url: String,
        targetPolicy: String,
        enabled: Boolean = true,
        content: String? = null,
    ): ServiceResult<ServiceSnapshotModel> = withContext(Dispatchers.IO) {
        if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
        val params = JSONObject().apply {
            if (!id.isNullOrBlank()) put("id", id)
            put("name", name.trim())
            put("url", url.trim())
            put("target_policy", targetPolicy)
            put("enabled", enabled)
            if (!content.isNullOrBlank()) put("content", content)
        }
        parseAndPublishSnapshot(
            dispatchRaw(JSONObject().put("command", "upsert_remote_rule_source").put("params", params)),
        )
    }

    suspend fun removeRemoteRuleSource(id: String): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "remove_remote_rule_source")
                        .put("params", JSONObject().put("id", id)),
                ),
            )
        }

    suspend fun refreshRemoteRuleSources(): ServiceResult<RemoteRefreshSummaryModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            val raw = dispatchRaw(JSONObject().put("command", "refresh_remote_rule_sources"))
            refreshSnapshotSync()
            ManisServiceWireParser.parseRemoteRefreshEnvelope(raw)
        }

    suspend fun toggleRuleBlock(blockId: String, enabled: Boolean): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "toggle_rule_block")
                        .put("params", JSONObject().put("block_id", blockId).put("enabled", enabled)),
                ),
            )
        }

    suspend fun retargetRuleBlock(blockId: String, targetPolicy: String): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "retarget_rule_block")
                        .put("params", JSONObject().put("block_id", blockId).put("target_policy", targetPolicy)),
                ),
            )
        }

    suspend fun retargetManualRule(index: Int, targetPolicy: String): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "retarget_manual_rule")
                        .put("params", JSONObject().put("index", index).put("target_policy", targetPolicy)),
                ),
            )
        }

    suspend fun editPolicyGroupMember(
        policyId: String,
        action: String,
        sourceId: String,
        nodeName: String,
    ): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "edit_policy_group_member")
                        .put(
                            "params",
                            JSONObject()
                                .put("policy_id", policyId)
                                .put("action", action)
                                .put("source_id", sourceId)
                                .put("node_name", nodeName),
                        ),
                ),
            )
        }

    suspend fun reorderRulePipeline(order: List<String>): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "reorder_rule_pipeline")
                        .put("params", JSONObject().put("order", JSONArray(order))),
                ),
            )
        }

    suspend fun reorderPolicyGroups(order: List<String>): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "reorder_policy_groups")
                        .put("params", JSONObject().put("order", JSONArray(order))),
                ),
            )
        }

    suspend fun setFallbackPolicy(target: String): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "set_fallback_policy")
                        .put("params", JSONObject().put("target", target)),
                ),
            )
        }

    // MARK: - Diagnostics

    suspend fun explainRoute(
        target: String,
        process: String? = null,
        port: Int? = null,
    ): ServiceResult<ExplainResultModel> = withContext(Dispatchers.IO) {
        if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
        val raw = dispatchRaw(
            JSONObject().apply {
                put("command", "control")
                put(
                    "params",
                    JSONObject().apply {
                        put("method", "explain")
                        put(
                            "params",
                            JSONObject().apply {
                                put("target", target.trim())
                                if (!process.isNullOrBlank()) put("process", process.trim())
                                if (port != null && port in 1..65535) put("port", port)
                            },
                        )
                    },
                )
            },
        )
        ManisServiceWireParser.parseExplainEnvelope(raw)
    }

    suspend fun queryDns(host: String, recordType: String = "A"): ServiceResult<DnsQueryResultModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            val raw = dispatchRaw(
                JSONObject().apply {
                    put("command", "control")
                    put(
                        "params",
                        JSONObject().apply {
                            put("method", "dns_query")
                            put(
                                "params",
                                JSONObject().apply {
                                    put("host", host.trim())
                                    put("record_type", recordType.trim().uppercase())
                                },
                            )
                        },
                    )
                },
            )
            ManisServiceWireParser.parseDnsEnvelope(raw)
        }

    suspend fun auditRoutes(
        process: String? = null,
        domain: String? = null,
    ): ServiceResult<AuditResultModel> = withContext(Dispatchers.IO) {
        if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
        val raw = dispatchRaw(
            JSONObject().apply {
                put("command", "control")
                put(
                    "params",
                    JSONObject().apply {
                        put("method", "audit_routes")
                        put(
                            "params",
                            JSONObject().apply {
                                if (!process.isNullOrBlank()) put("process", process.trim())
                                if (!domain.isNullOrBlank()) put("domain", domain.trim())
                            },
                        )
                    },
                )
            },
        )
        ManisServiceWireParser.parseAuditEnvelope(raw)
    }

    suspend fun queryLogs(
        level: String? = null,
        query: String? = null,
        limit: Int = 120,
    ): ServiceResult<ServiceLogsResultModel> = withContext(Dispatchers.IO) {
        if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
        val raw = dispatchRaw(
            JSONObject().apply {
                put("command", "control")
                put(
                    "params",
                    JSONObject().apply {
                        put("method", "logs")
                        put(
                            "params",
                            JSONObject().apply {
                                if (!level.isNullOrBlank() && level != "ALL") put("level", level.lowercase())
                                if (!query.isNullOrBlank()) put("query", query.trim())
                                put("limit", limit)
                            },
                        )
                    },
                )
            },
        )
        ManisServiceWireParser.parseLogsEnvelope(raw)
    }

    // MARK: - Portable Config Transfer (manis-config-v2)

    suspend fun exportPortableConfig(): ServiceResult<String> = withContext(Dispatchers.IO) {
        if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
        val raw = dispatchRaw(JSONObject().put("command", "export_portable_config"))
        val root = runCatching { JSONObject(raw) }.getOrNull()
        if (root?.optBoolean("ok", false) != true) {
            val err = root?.optJSONObject("error")
            return@withContext ServiceResult(false, errorMessage = err?.optString("message") ?: "Export failed")
        }
        val content = root.optJSONObject("data")?.optString("content").orEmpty()
        ServiceResult(true, data = content)
    }

    suspend fun validatePortableConfig(content: String): ServiceResult<ValidateConfigResultModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            val raw = dispatchRaw(
                JSONObject().apply {
                    put("command", "control")
                    put(
                        "params",
                        JSONObject().apply {
                            put("method", "validate_config")
                            put("params", JSONObject().put("content", content))
                        },
                    )
                },
            )
            ManisServiceWireParser.parseValidateConfigEnvelope(raw)
        }

    suspend fun importPortableConfig(content: String): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject()
                        .put("command", "import_portable_config")
                        .put("params", JSONObject().put("content", content)),
                ),
            )
        }

    // MARK: - Live Controller & Android Profile Render

    fun attachLiveControllerSync(endpoint: String, secret: String, proxyMode: String = "tun") {
        if (!initialized) return
        runCatching {
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject().apply {
                        put("command", "attach_live_controller")
                        put(
                            "params",
                            JSONObject().apply {
                                put("endpoint", endpoint)
                                put("secret", secret)
                                put("proxy_mode", proxyMode)
                            },
                        )
                    },
                ),
            )
        }
    }

    fun detachLiveControllerSync() {
        if (!initialized) return
        runCatching {
            parseAndPublishSnapshot(dispatchRaw(JSONObject().put("command", "detach_live_controller")))
        }
    }

    suspend fun syncLiveRuntime(coreLogPath: String?): ServiceResult<ServiceSnapshotModel> =
        withContext(Dispatchers.IO) {
            if (!initialized) return@withContext ServiceResult(false, errorMessage = "Service not initialized")
            parseAndPublishSnapshot(
                dispatchRaw(
                    JSONObject().apply {
                        put("command", "sync_live_runtime")
                        put(
                            "params",
                            JSONObject().apply {
                                if (!coreLogPath.isNullOrBlank()) put("core_log_path", coreLogPath)
                            },
                        )
                    },
                ),
            )
        }

    fun renderAndroidConfigSync(
        dataDir: File,
        tunFd: Int,
        systemDns: List<String>,
    ): ServiceResult<AndroidRenderedProfileModel> {
        if (!initialized) return ServiceResult(false, errorMessage = "Service not initialized")
        val raw = dispatchRaw(
            JSONObject().apply {
                put("command", "render_android_config")
                put(
                    "params",
                    JSONObject().apply {
                        put("data_dir", dataDir.absolutePath)
                        put("tun_fd", tunFd)
                        put("system_dns", JSONArray(systemDns))
                    },
                )
            },
        )
        return ManisServiceWireParser.parseAndroidRenderEnvelope(raw)
    }

    internal fun mapRuleKindToStorageKey(kind: String): String? = when (kind.trim().uppercase()) {
        "DOMAIN", "HOST" -> "host"
        "DOMAIN-SUFFIX", "HOST-SUFFIX" -> "host-suffix"
        "DOMAIN-KEYWORD", "HOST-KEYWORD" -> "host-keyword"
        "DOMAIN-WILDCARD", "HOST-WILDCARD" -> "host-wildcard"
        "IP-CIDR" -> "ip-cidr"
        "IP6-CIDR" -> "ip6-cidr"
        "GEOIP" -> "geoip"
        "IP-ASN" -> "ip-asn"
        "DST-PORT" -> "dst-port"
        "PROCESS-NAME" -> "process-name"
        "FINAL", "MATCH" -> "final"
        else -> null
    }

    /** Parses multiline local rule editor lines (`DOMAIN,foo.com`, `IP-CIDR,10.0.0.0/8`, or bare suffix `github.com`). */
    internal fun parseLocalRuleLines(raw: String): List<Pair<List<ServiceManualRuleCondition>, Boolean>> {
        val out = mutableListOf<Pair<List<ServiceManualRuleCondition>, Boolean>>()
        for (line in raw.lineSequence()) {
            val trimmed = line.trim()
            if (trimmed.isEmpty() || trimmed.startsWith("#") || trimmed.startsWith("//")) continue
            val comma = trimmed.indexOf(',')
            val condition = if (comma > 0) {
                val rawKind = trimmed.substring(0, comma).trim()
                val rawParam = trimmed.substring(comma + 1).trim().substringBefore(',').trim()
                val storageKind = mapRuleKindToStorageKey(rawKind)
                if (storageKind != null && storageKind != "final" && rawParam.isNotBlank()) {
                    ServiceManualRuleCondition(storageKind, rawParam)
                } else {
                    null
                }
            } else {
                ServiceManualRuleCondition("host-suffix", trimmed.removePrefix("+."))
            }
            if (condition != null) {
                out += listOf(condition) to true
            }
        }
        return out
    }
}
