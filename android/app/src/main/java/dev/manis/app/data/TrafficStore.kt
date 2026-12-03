package dev.manis.app.data

import androidx.compose.runtime.mutableStateOf
import dev.manis.app.core.ConnectionInfo
import dev.manis.app.core.ConnectionsSnapshot

enum class TrafficRange(val key: String, val windowMillis: Long, val bucketMillis: Long, val bucketCount: Int) {
    Last15m("15m", 15L * 60_000L, 60_000L, 15),
    Last1h("1h", 60L * 60_000L, 5L * 60_000L, 12),
    Last24h("24h", 24L * 60L * 60_000L, 60L * 60_000L, 24),
    Last7d("7d", 7L * 24L * 60L * 60_000L, 12L * 60L * 60_000L, 14),
}

enum class TrafficGroupBy { Domain, Rule, Exit }

data class TrafficBucketPoint(
    val startMillis: Long,
    val download: Long,
    val upload: Long,
) {
    val total: Long get() = download + upload
}

data class TrafficRankItem(
    val label: String,
    val download: Long,
    val upload: Long,
    val connections: Int,
    val direct: Boolean,
) {
    val total: Long get() = download + upload
}

data class TrafficAnalyticsView(
    val downloadTotal: Long,
    val uploadTotal: Long,
    val downloadRatePerSec: Long,
    val uploadRatePerSec: Long,
    val buckets: List<TrafficBucketPoint>,
    val rankings: List<TrafficRankItem>,
) {
    val totalBytes: Long get() = downloadTotal + uploadTotal
}

private data class TrafficSample(
    val timestampMillis: Long,
    val domain: String,
    val rule: String,
    val exit: String,
    val direct: Boolean,
    val downloadDelta: Long,
    val uploadDelta: Long,
)

private data class SeenConnection(
    val download: Long,
    val upload: Long,
)

/**
 * In-memory time-bucketed traffic sampler fed by Mihomo `/connections` snapshots.
 *
 * Mirrors desktop `activity/traffic.rs`: computes per-connection deltas, buckets them across
 * 15m / 1h / 24h / 7d windows, ranks by Domain / Rule / Exit, and supports filtering out DIRECT
 * traffic via `showDirect`.
 */
object TrafficStore {
    private const val MAX_AGE_MILLIS = 7L * 24L * 60L * 60_000L
    private const val MAX_SAMPLES = 20_000

    private val lock = Any()
    private val samples = ArrayDeque<TrafficSample>()
    private val seen = HashMap<String, SeenConnection>()
    private var lastSampleMillis: Long = 0L
    private var lastDownloadRate: Long = 0L
    private var lastUploadRate: Long = 0L

    /** Increments whenever new traffic samples arrive so Compose recomputes analytics cleanly. */
    val revision = mutableStateOf(0)

    fun resetSession() {
        synchronized(lock) {
            seen.clear()
            lastDownloadRate = 0L
            lastUploadRate = 0L
            revision.value += 1
        }
    }

    fun record(snapshot: ConnectionsSnapshot, nowMillis: Long = System.currentTimeMillis()) {
        synchronized(lock) {
            val activeIds = HashSet<String>(snapshot.connections.size)
            var tickDownload = 0L
            var tickUpload = 0L
            for (conn in snapshot.connections) {
                val id = conn.id.ifBlank { "${conn.targetHost}:${conn.destinationPort}:${conn.start}" }
                activeIds += id
                val prev = seen[id]
                val dDown = if (prev == null) conn.download else (conn.download - prev.download).coerceAtLeast(0L)
                val dUp = if (prev == null) conn.upload else (conn.upload - prev.upload).coerceAtLeast(0L)
                seen[id] = SeenConnection(conn.download, conn.upload)
                if (dDown == 0L && dUp == 0L) continue
                tickDownload += dDown
                tickUpload += dUp
                val exit = resolveExit(conn)
                val direct = exit.equals("DIRECT", ignoreCase = true)
                val ruleLabel = buildRuleLabel(conn)
                val domain = conn.targetHost.ifBlank { "unknown" }
                samples.addLast(
                    TrafficSample(
                        timestampMillis = nowMillis,
                        domain = domain,
                        rule = ruleLabel,
                        exit = exit,
                        direct = direct,
                        downloadDelta = dDown,
                        uploadDelta = dUp,
                    ),
                )
            }
            seen.keys.retainAll(activeIds)

            val elapsedSec = if (lastSampleMillis > 0L) {
                ((nowMillis - lastSampleMillis).coerceAtLeast(1_000L)) / 1_000.0
            } else {
                2.0
            }
            lastSampleMillis = nowMillis
            lastDownloadRate = (tickDownload / elapsedSec).toLong()
            lastUploadRate = (tickUpload / elapsedSec).toLong()

            val cutoff = nowMillis - MAX_AGE_MILLIS
            while (samples.isNotEmpty() && samples.first().timestampMillis < cutoff) {
                samples.removeFirst()
            }
            while (samples.size > MAX_SAMPLES) {
                samples.removeFirst()
            }
            revision.value += 1
        }
    }

    fun query(
        range: TrafficRange,
        groupBy: TrafficGroupBy,
        showDirect: Boolean,
        nowMillis: Long = System.currentTimeMillis(),
    ): TrafficAnalyticsView {
        synchronized(lock) {
            val start = nowMillis - range.windowMillis
            val bucketDown = LongArray(range.bucketCount)
            val bucketUp = LongArray(range.bucketCount)
            var totalDown = 0L
            var totalUp = 0L

            data class Acc(var down: Long = 0L, var up: Long = 0L, var count: Int = 0, var direct: Boolean = true)
            val grouped = HashMap<String, Acc>()

            for (sample in samples) {
                if (sample.timestampMillis < start) continue
                if (!showDirect && sample.direct) continue
                totalDown += sample.downloadDelta
                totalUp += sample.uploadDelta
                val idx = (((sample.timestampMillis - start) / range.bucketMillis).toInt())
                    .coerceIn(0, range.bucketCount - 1)
                bucketDown[idx] += sample.downloadDelta
                bucketUp[idx] += sample.uploadDelta

                val key = when (groupBy) {
                    TrafficGroupBy.Domain -> sample.domain
                    TrafficGroupBy.Rule -> sample.rule
                    TrafficGroupBy.Exit -> sample.exit
                }
                val acc = grouped.getOrPut(key) { Acc(direct = sample.direct) }
                acc.down += sample.downloadDelta
                acc.up += sample.uploadDelta
                acc.count += 1
                if (!sample.direct) acc.direct = false
            }

            val buckets = (0 until range.bucketCount).map { i ->
                TrafficBucketPoint(
                    startMillis = start + i * range.bucketMillis,
                    download = bucketDown[i],
                    upload = bucketUp[i],
                )
            }
            val rankings = grouped.entries
                .map { (label, acc) ->
                    TrafficRankItem(
                        label = label,
                        download = acc.down,
                        upload = acc.up,
                        connections = acc.count,
                        direct = acc.direct,
                    )
                }
                .sortedByDescending { it.total }
                .take(40)

            return TrafficAnalyticsView(
                downloadTotal = totalDown,
                uploadTotal = totalUp,
                downloadRatePerSec = lastDownloadRate,
                uploadRatePerSec = lastUploadRate,
                buckets = buckets,
                rankings = rankings,
            )
        }
    }

    private fun resolveExit(conn: ConnectionInfo): String {
        val stages = conn.chains
            .map(String::trim)
            .filter {
                it.isNotEmpty() &&
                    it != "__MANIS_GLOBAL__" &&
                    it != "__MANIS_EXIT_IP_PROBE__" &&
                    it != "GLOBAL"
            }
        return stages.firstOrNull() ?: "DIRECT"
    }

    private fun buildRuleLabel(conn: ConnectionInfo): String {
        val rule = conn.rule.trim()
        val payload = conn.rulePayload.trim()
        return when {
            rule.isEmpty() -> "Match"
            payload.isEmpty() -> rule
            else -> "$rule($payload)"
        }
    }
}
