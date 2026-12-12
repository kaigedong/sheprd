package org.sheprd.remote.data

import android.content.Context
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import okhttp3.Request
import org.sheprd.model.SheprdJson
import java.io.IOException
import java.util.concurrent.TimeUnit

/** Where the newest accepted serial and the newest closed message's place are kept. */
interface AnnouncementStore {
    var kept: Long?
    var closed: AnnouncementClosed?
}

/** Downloads the announcements file and its signatures; null when none is published. */
fun interface AnnouncementSource {
    suspend fun download(): AnnouncementFiles?
}

/**
 * The maintainer's message pinned at the top of Home: downloaded at most
 * once an hour, checked by the Rust verifier behind [call], and closed by the
 * person until Undo. It is taken down when it expires, without another
 * download. Any failure shows nothing and is only logged.
 */
class AnnouncementsController(
    private val scope: CoroutineScope,
    private val store: AnnouncementStore,
    private val source: AnnouncementSource,
    private val call: (String) -> String,
    private val version: String,
    private val nowMillis: () -> Long = System::currentTimeMillis,
    private val log: (String) -> Unit = {},
) {
    private val _message = MutableStateFlow<Announcement?>(null)

    /** The message Home shows now, or null. */
    val message: StateFlow<Announcement?> = _message.asStateFlow()

    private val _closed = MutableStateFlow<Announcement?>(null)

    /** The message just closed, which Undo brings back, or null. */
    val closed: StateFlow<Announcement?> = _closed.asStateFlow()

    private val lock = Any()
    private var lastAttempt: Long? = null
    private var fetched: Announcement? = null

    /** What was closed before the message Undo offers, which Undo puts back. */
    private var closedBefore: AnnouncementClosed? = null

    /** Takes [fetched] down when it expires. */
    private var expiry: Job? = null
    private var demo = false
    private var demoClosed = false

    /**
     * Downloads and checks the file off the main thread, unless one was
     * tried within the hour or demo mode is on. Returns the started job.
     */
    fun refresh(): Job? {
        val now = nowMillis()
        synchronized(lock) {
            if (demo) return null
            // Back in front after it expired: take it down first.
            fetched?.takeIf { it.expired(now) }?.let { setFetched(null) }
            val last = lastAttempt
            if (last != null && now >= last && now - last < AnnouncementRules.REFRESH_INTERVAL_MILLIS) return null
            lastAttempt = now
        }
        return scope.launch {
            try {
                fetch(now)
            } catch (error: AnnouncementRefused) {
                log("announcements refused: ${error.message}")
                setFetched(null)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                // A download that failed keeps what is shown; the next try is within the hour.
                log("announcements download failed: $error")
            }
        }
    }

    private suspend fun fetch(now: Long) {
        val files = source.download()
        if (files == null) {
            log("no announcements published")
            setFetched(null)
            return
        }
        val kept = store.kept
        val request = AnnouncementRules.request(files, now / 1000L, kept, version, store.closed)
        val answer = AnnouncementRules.answer(call(request))
        store.kept = AnnouncementRules.nextKept(kept, answer.serial)
        // It, or a newer one, was closed while the download ran.
        setFetched(answer.message?.takeUnless { AnnouncementRules.hides(store.closed, it) || it.expired(nowMillis()) })
    }

    /** Shows the fixed demo message instead of the downloaded one while [on]. */
    fun setDemo(on: Boolean) = synchronized(lock) {
        if (demo == on) return@synchronized
        demo = on
        demoClosed = false
        _closed.value = null
        publish()
    }

    /** Hides the shown message and remembers its place, offering Undo. */
    fun close() = synchronized(lock) {
        val shown = _message.value ?: return@synchronized
        if (demo) {
            demoClosed = true
        } else {
            closedBefore = store.closed
            store.closed = AnnouncementRules.close(store.closed, shown)
            setFetched(null)
        }
        _closed.value = shown
        publish()
    }

    /**
     * Opens the message just closed again. It shows only while nothing newer
     * arrived meanwhile and it has not expired, so Undo never hides a newer
     * message.
     */
    fun undo() = synchronized(lock) {
        val message = _closed.value ?: return@synchronized
        if (demo) {
            demoClosed = false
        } else {
            store.closed = closedBefore
            if (fetched == null && !message.expired(nowMillis())) setFetched(message)
        }
        closedBefore = null
        _closed.value = null
        publish()
    }

    /** Drops the Undo offer, once it has been shown long enough. */
    fun forgetUndo() = synchronized(lock) {
        closedBefore = null
        _closed.value = null
    }

    private fun setFetched(message: Announcement?): Unit = synchronized(lock) {
        if (message != fetched) {
            expiry?.cancel()
            expiry = message?.takeIf { it.expires != Long.MAX_VALUE }?.let { shown ->
                val wait = shown.expires * 1000L - nowMillis()
                scope.launch {
                    delay(wait.coerceAtLeast(0L))
                    synchronized(lock) { if (fetched == shown) setFetched(null) }
                }
            }
        }
        fetched = message
        publish()
    }

    private fun publish() {
        _message.value = when {
            demo -> AnnouncementRules.demo.takeUnless { demoClosed }
            else -> fetched
        }
    }
}

/** Keeps the serial and the closed place in the app's private preferences. */
class PrefsAnnouncementStore(context: Context) : AnnouncementStore {
    private val prefs = context.getSharedPreferences("sheprd_announcements", Context.MODE_PRIVATE)

    override var kept: Long?
        get() = if (prefs.contains(KEPT)) prefs.getLong(KEPT, 0L) else null
        set(value) {
            prefs.edit().apply { if (value == null) remove(KEPT) else putLong(KEPT, value) }.apply()
        }

    override var closed: AnnouncementClosed?
        get() = prefs.getString(CLOSED, null)
            ?.let { runCatching { SheprdJson.decodeFromString(AnnouncementClosed.serializer(), it) }.getOrNull() }
        set(value) {
            prefs.edit().apply {
                if (value == null) remove(CLOSED) else putString(CLOSED, SheprdJson.encodeToString(AnnouncementClosed.serializer(), value))
            }.apply()
        }

    private companion object {
        const val KEPT = "kept_serial"
        const val CLOSED = "closed_place"
    }
}

/** Fetches `sheprd.org/announcements.json` and its signatures over HTTPS, each within its size cap. */
class HttpAnnouncementSource(
    private val client: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(15, TimeUnit.SECONDS)
        .followSslRedirects(false)
        .build(),
) : AnnouncementSource {
    override suspend fun download(): AnnouncementFiles? = withContext(Dispatchers.IO) {
        val file = client.boundedGet(AnnouncementRules.URL, AnnouncementRules.MAX_FILE_BYTES) ?: return@withContext null
        AnnouncementFiles(
            file = file,
            openpgp = client.boundedGet(AnnouncementRules.OPENPGP_URL, AnnouncementRules.MAX_OPENPGP_BYTES),
            ed25519 = client.boundedGet(AnnouncementRules.ED25519_URL, AnnouncementRules.ED25519_BYTES),
        )
    }
}

/** The body of [url], or null on 404; throws [IOException] on any other failure or past [max] bytes. */
internal fun OkHttpClient.boundedGet(url: String, max: Int): ByteArray? {
    val request = Request.Builder().url(url).build()
    newCall(request).execute().use { response ->
        if (response.code == 404) return null
        if (!response.isSuccessful) throw IOException("$url answered HTTP ${response.code}")
        val body = response.body ?: throw IOException("$url answered no body")
        if (body.contentLength() > max) throw IOException("$url is over $max bytes")
        val bytes = body.source()
        if (bytes.request(max + 1L)) throw IOException("$url is over $max bytes")
        return bytes.readByteArray()
    }
}
