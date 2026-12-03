package dev.manis.app.data

import androidx.compose.runtime.mutableStateOf
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

data class AppLogEntry(
    val id: Long,
    val time: String,
    val level: String,
    val message: String,
)

/**
 * In-memory ring buffer for Manis app lifecycle events (VPN transitions, subscription refresh,
 * remote rule updates, DoH discovery, config import), mirroring desktop's App Logs source.
 */
object AppLogBuffer {
    private const val MAX_ENTRIES = 300
    private val lock = Any()
    private val entries = ArrayDeque<AppLogEntry>()
    private var nextId = 1L

    /** Compose-observable snapshot, newest last (LogsWorkspace reverses for display). */
    val snapshot = mutableStateOf<List<AppLogEntry>>(emptyList())

    fun info(message: String) = append("info", message)
    fun warn(message: String) = append("warning", message)
    fun error(message: String) = append("error", message)

    fun clear() {
        synchronized(lock) {
            entries.clear()
            snapshot.value = emptyList()
        }
    }

    private fun append(level: String, message: String) {
        val time = SimpleDateFormat("HH:mm:ss", Locale.US).format(Date())
        synchronized(lock) {
            entries.addLast(AppLogEntry(id = nextId++, time = time, level = level, message = message))
            while (entries.size > MAX_ENTRIES) {
                entries.removeFirst()
            }
            snapshot.value = entries.toList()
        }
    }
}
