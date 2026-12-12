package org.sheprd.remote.ui.settings

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import org.sheprd.model.UsageCombine
import org.sheprd.model.UsageMachine
import org.sheprd.model.UsageRange
import org.sheprd.model.UsageSummary
import org.sheprd.model.YouCombine
import org.sheprd.model.YouRange
import org.sheprd.model.YouSummary
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.loadUsageActivity
import org.sheprd.remote.data.loadUsageYou
import org.sheprd.remote.net.RemoteStatusException
import java.util.TimeZone

/** The phone's current offset from UTC in minutes, east positive, as the usage endpoints expect. */
internal fun phoneUtcOffsetMinutes(): Int = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000

/** One computer's activity query: its range and optional fleet host filter. */
data class UsageActivityKey(val device: String, val range: UsageRange, val host: String?)

/** One computer's You page query, optionally on one fleet [host]. */
data class UsageYouKey(val device: String, val range: YouRange, val host: String? = null)

/** One computer's Cost and Tokens entry. */
typealias UsageActivityEntry = UsageLoadEntry<UsageSummary>

data class UsageLoadEntry<T>(
    val summary: T? = null,
    /** The daemon predates the endpoint (HTTP 404). */
    val tooOld: Boolean = false,
    val error: String? = null,
    val loading: Boolean = false,
)

/**
 * Summaries kept across visits to the Usage page, so returning to it, or
 * switching back to a range already seen, shows data at once while a fresh
 * copy loads.
 */
open class UsageLoadStore<K, T>(private val fallbackError: String) {
    private val _entries = MutableStateFlow<Map<K, UsageLoadEntry<T>>>(emptyMap())
    val entries: StateFlow<Map<K, UsageLoadEntry<T>>> = _entries.asStateFlow()

    /** Runs [fetch] for [key] with the phone's UTC offset in minutes, unless a fetch for it is already running. */
    protected suspend fun fetchInto(key: K, fetch: suspend (tzMinutes: Int) -> Result<T>) {
        var started = false
        _entries.update { current ->
            val prev = current[key]
            started = prev?.loading != true
            if (started) current + (key to (prev ?: UsageLoadEntry()).copy(loading = true, error = null)) else current
        }
        if (!started) return
        try {
            val result = fetch(phoneUtcOffsetMinutes())
            val failure = result.exceptionOrNull()
            if (failure is CancellationException) throw failure
            _entries.update { current ->
                val prev = current[key] ?: UsageLoadEntry()
                val next = result.fold(
                    onSuccess = { prev.copy(summary = it, tooOld = false, error = null, loading = false) },
                    onFailure = { err ->
                        if (err is RemoteStatusException && err.statusCode == 404) {
                            prev.copy(tooOld = true, error = null, loading = false)
                        } else {
                            prev.copy(error = err.message ?: fallbackError, loading = false)
                        }
                    },
                )
                current + (key to next)
            }
        } finally {
            _entries.update { current ->
                val entry = current[key]
                if (entry != null && entry.loading) current + (key to entry.copy(loading = false)) else current
            }
        }
    }
}

object UsageActivityStore : UsageLoadStore<UsageActivityKey, UsageSummary>("Could not load usage") {
    suspend fun load(fleet: FleetController, key: UsageActivityKey) =
        fetchInto(key) { tz -> fleet.loadUsageActivity(key.device, key.range, tz, key.host) }

    /** The all-computers summary of [range] over [devices], from what was read so far: each computer's own machines, each machine once. */
    fun combined(entries: Map<UsageActivityKey, UsageActivityEntry>, range: UsageRange, devices: List<String>): UsageCombine.Combined {
        val wholes = wholeSummaries(entries, range, devices)
        return UsageCombine.combine(UsageCombine.plan(wholes), wholes.toMap()) { device, host ->
            entries[UsageActivityKey(device, range, host)]?.summary
        }
    }

    /** The computer that counts machine [host] in [range], null until the computers' summaries of [range] that list it are read. */
    fun owner(entries: Map<UsageActivityKey, UsageActivityEntry>, host: String, range: UsageRange, devices: List<String>): String? =
        UsageCombine.owners(wholeSummaries(entries, range, devices))[host]

    /** Every machine of [devices] in [range], each once, for the machine picker. */
    fun allMachines(entries: Map<UsageActivityKey, UsageActivityEntry>, range: UsageRange, devices: List<String>): List<UsageMachine> =
        UsageCombine.machines(wholeSummaries(entries, range, devices))

    /** Whether every online computer's whole summary of [range] has been tried, successfully or not. */
    fun combinedSettled(entries: Map<UsageActivityKey, UsageActivityEntry>, range: UsageRange, online: List<String>): Boolean =
        online.all { device ->
            val entry = entries[UsageActivityKey(device, range, null)]
            entry != null && !entry.loading && (entry.summary != null || entry.error != null || entry.tooOld)
        }

    /**
     * Reads what the all-computers view of [range] needs: each online
     * computer's whole summary, then, with [parts], the machines an online
     * computer must add alone. Owners are chosen over every computer of
     * [devices] read so far, as [combined] chooses them.
     */
    suspend fun loadCombined(fleet: FleetController, range: UsageRange, devices: List<String>, online: List<String>, parts: Boolean) {
        coroutineScope {
            online.forEach { launch { load(fleet, UsageActivityKey(it, range, null)) } }
        }
        if (!parts) return
        val plan = UsageCombine.plan(wholeSummaries(entries.value, range, devices))
        coroutineScope {
            for ((device, part) in plan.parts) {
                if (device !in online || part !is UsageCombine.Part.Hosts) continue
                part.hosts.forEach { launch { load(fleet, UsageActivityKey(device, range, it)) } }
            }
        }
    }

    private fun wholeSummaries(
        entries: Map<UsageActivityKey, UsageActivityEntry>,
        range: UsageRange,
        devices: List<String>,
    ): List<Pair<String, UsageSummary>> =
        devices.mapNotNull { device -> entries[UsageActivityKey(device, range, null)]?.summary?.let { device to it } }
}

object UsageYouStore : UsageLoadStore<UsageYouKey, YouSummary>("Could not load your usage") {
    suspend fun load(fleet: FleetController, key: UsageYouKey) =
        fetchInto(key) { tz -> fleet.loadUsageYou(key.device, key.range, tz, key.host) }

    /** The all-computers You summary of [range] over [devices], from what was read so far: each machine once. */
    fun combined(entries: Map<UsageYouKey, UsageLoadEntry<YouSummary>>, range: YouRange, devices: List<String>): YouCombine.Combined {
        val wholes = devices.mapNotNull { device -> entries[UsageYouKey(device, range)]?.summary?.let { device to it } }
        return YouCombine.combine(YouCombine.plan(wholes), wholes.toMap()) { device, host ->
            entries[UsageYouKey(device, range, host)]?.summary
        }
    }

    /**
     * Whether every read the all-computers summary of [range] needs was tried at least once,
     * successfully or not: each online computer's whole summary and the machines it adds alone.
     * Stays true while those reads refresh, so the sum on screen stays put meanwhile.
     */
    fun combinedRead(entries: Map<UsageYouKey, UsageLoadEntry<YouSummary>>, range: YouRange, devices: List<String>, online: List<String>): Boolean {
        fun tried(key: UsageYouKey) = entries[key]?.let { it.summary != null || it.error != null || it.tooOld } == true
        if (!online.all { tried(UsageYouKey(it, range)) }) return false
        val wholes = devices.mapNotNull { device -> entries[UsageYouKey(device, range)]?.summary?.let { device to it } }
        return YouCombine.plan(wholes).parts.all { (device, part) ->
            device !in online || part !is YouCombine.Part.Hosts || part.hosts.all { tried(UsageYouKey(device, range, it)) }
        }
    }

    /** Whether any read of [range] is running. */
    fun anyLoading(entries: Map<UsageYouKey, UsageLoadEntry<YouSummary>>, range: YouRange): Boolean =
        entries.any { (key, entry) -> key.range == range && entry.loading }

    /**
     * Reads what the all-computers You view of [range] needs: each online
     * computer's whole summary, then the machines an online computer must add
     * alone, owners chosen over every computer of [devices] read so far.
     */
    suspend fun loadCombined(fleet: FleetController, range: YouRange, devices: List<String>, online: List<String>) {
        coroutineScope {
            online.forEach { launch { load(fleet, UsageYouKey(it, range)) } }
        }
        val wholes = devices.mapNotNull { device -> entries.value[UsageYouKey(device, range)]?.summary?.let { device to it } }
        coroutineScope {
            for ((device, part) in YouCombine.plan(wholes).parts) {
                if (device !in online || part !is YouCombine.Part.Hosts) continue
                part.hosts.forEach { launch { load(fleet, UsageYouKey(device, range, it)) } }
            }
        }
    }
}
