package dev.manis.app.ui

import android.content.Context
import android.content.Intent
import dev.manis.app.ManisVpnService
import dev.manis.app.core.ServiceSnapshotModel
import dev.manis.app.data.GroupEntry
import dev.manis.app.data.Workspace

fun startVpn(context: Context) {
    context.startForegroundService(
        Intent(context, ManisVpnService::class.java).setAction(ManisVpnService.ACTION_START),
    )
}

fun stopVpn(context: Context) {
    context.startService(
        Intent(context, ManisVpnService::class.java).setAction(ManisVpnService.ACTION_STOP),
    )
}

/** Hot-reloads the running Mihomo core without dropping the VPN tunnel, only when active. */
fun reloadVpnIfActive(context: Context) {
    if (!ManisVpnService.active) return
    context.startService(
        Intent(context, ManisVpnService::class.java).setAction(ManisVpnService.ACTION_RELOAD),
    )
}

/** Legacy alias kept for compatibility; only reloads when VPN is active. */
fun applyWorkspace(context: Context) {
    Workspace.markApplied()
    reloadVpnIfActive(context)
}

internal const val MANIS_GLOBAL_GROUP_NAME = "__MANIS_GLOBAL__"
internal const val MANIS_EXIT_IP_PROBE_GROUP_NAME = "__MANIS_EXIT_IP_PROBE__"

/** Internal controller groups created by Manis or Mihomo that must never appear as user route stages. */
internal fun isInternalProxyGroup(name: String): Boolean {
    val trimmed = name.trim()
    return trimmed == MANIS_GLOBAL_GROUP_NAME ||
        trimmed == MANIS_EXIT_IP_PROBE_GROUP_NAME ||
        trimmed == "GLOBAL"
}

/** Internal controller names that must never reach the UI. */
internal fun displayProxyName(name: String?): String? = when (name) {
    null -> null
    MANIS_GLOBAL_GROUP_NAME, "GLOBAL" -> "全局"
    MANIS_EXIT_IP_PROBE_GROUP_NAME -> "出口探测"
    else -> name
}

/** Policy target options backed by `ManisService` snapshot (`DIRECT`, `REJECT`, and managed groups). */
internal fun servicePolicyOptions(snapshot: ServiceSnapshotModel): List<String> {
    val out = LinkedHashSet<String>()
    for (group in snapshot.policyGroups) {
        if (!isInternalProxyGroup(group.name)) out += group.name
    }
    for (managed in snapshot.managedPolicies) {
        if (!isInternalProxyGroup(managed.name)) out += managed.name
    }
    out += "DIRECT"
    out += "REJECT"
    return out.toList()
}

/** What a saved policy group pulls in, in the same words the editor uses. */
internal fun GroupEntry.scopeSummary(): String = when {
    scope == "contains" -> "名称包含 ${keyword ?: filter.orEmpty()}"
    selectedNames.isNotEmpty() -> "${selectedNames.size} 个节点"
    filter != null -> "自定义过滤"
    else -> "全部节点"
}
