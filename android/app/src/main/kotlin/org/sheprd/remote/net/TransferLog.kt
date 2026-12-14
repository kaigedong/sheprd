package org.sheprd.remote.net

import android.content.Context
import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import okhttp3.Call
import okhttp3.EventListener
import org.sheprd.model.LiveEvent
import java.time.LocalDate

/** Payload estimates by default network. Android's UID statistics remain the billing comparison. */
internal class TransferLog(context: Context, private val scope: CoroutineScope) : EventListener() {
    private val storage by lazy { context.getSharedPreferences("payload_bytes", Context.MODE_PRIVATE) }
    private val pending = mutableMapOf<String, Long>()
    @Volatile var network = Transport.OTHER
    enum class Transport { CELL, WIFI, OTHER }

    override fun responseBodyEnd(call: Call, byteCount: Long) {
        record("http_rx", byteCount)
    }

    override fun requestBodyEnd(call: Call, byteCount: Long) {
        record("http_tx", byteCount)
    }

    fun received(event: LiveEvent?, bytes: Long) {
        val kind = when (event) {
            is LiveEvent.HomeEvent -> "home"
            is LiveEvent.ChatSnapshotEvent -> "snapshot"
            is LiveEvent.ChatChanges -> "changes"
            is LiveEvent.TermScreenEvent -> "terminal"
            else -> "other"
        }
        record(kind, bytes)
    }

    @Synchronized
    private fun record(kind: String, bytes: Long) {
        if (bytes <= 0) return
        if (pending.isEmpty()) scope.launch {
            delay(60_000)
            flush()
        }
        val key = "${LocalDate.now()} $network $kind"
        pending[key] = (pending[key] ?: 0L) + bytes
    }

    /** Report on return to the app as well, so logcat rotation loses no saved days. */
    fun report() {
        scope.launch {
            flush()
            storage.all.toSortedMap().entries.groupBy { it.key.substringBeforeLast(' ') }.forEach { (group, rows) ->
                val totals = rows.joinToString(" ") { "${it.key.substringAfterLast(' ')}=${it.value}" }
                Log.i("SheprdTraffic", "$group bytes $totals")
            }
        }
    }

    @Synchronized
    private fun flush() {
        val today = LocalDate.now()
        val days = today.minusDays(6).toString()..today.toString()
        val edit = storage.edit()
        for (key in storage.all.keys) {
            if (key.substringBefore(' ') !in days) edit.remove(key)
        }
        for ((key, bytes) in pending) {
            if (key.substringBefore(' ') in days) edit.putLong(key, storage.getLong(key, 0) + bytes)
        }
        edit.apply()
        pending.clear()
    }
}
