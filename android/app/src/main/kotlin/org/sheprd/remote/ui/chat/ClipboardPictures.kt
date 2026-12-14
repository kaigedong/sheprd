package org.sheprd.remote.ui.chat

import android.content.ClipboardManager
import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withTimeoutOrNull
import org.sheprd.remote.system.prepareSharedImage

/** The most pictures one message takes. */
internal const val MAX_CHAT_PICTURES = 4

/** [current] with [added] after it, each once, up to what one message takes. */
internal fun <T> withPictures(current: List<T>, added: List<T>): List<T> =
    (current + added).distinct().take(MAX_CHAT_PICTURES)

/**
 * Copies [input] to [file], or returns false and leaves no file when it holds more than [limit]
 * bytes. [check] runs before each read and throws to stop a copy nobody waits for.
 */
@Throws(IOException::class)
internal fun copyBounded(input: InputStream, file: File, limit: Int, check: () -> Unit = {}): Boolean {
    var whole = false
    try {
        file.outputStream().use { output ->
            val buffer = ByteArray(64 * 1024)
            var total = 0
            while (true) {
                check()
                val read = input.read(buffer)
                if (read < 0) break
                total += read
                if (total > limit) return false
                output.write(buffer, 0, read)
            }
        }
        whole = true
        return true
    } finally {
        if (!whole) file.delete()
    }
}

/**
 * Runs [copy] on [scope], returning the files it adds to its list, and gives up after [timeoutMs].
 *
 * A read from another app can block for good and cannot be interrupted, so the caller never
 * waits on it: a copy that times out, fails, or is cancelled is left to end by itself, and
 * [delete] then gets whatever files it made. Each holds one of [slots] until it really ends, so
 * reads that never do cannot pile up.
 */
@Throws(IOException::class)
internal suspend fun copyOrAbandon(
    scope: CoroutineScope,
    slots: Semaphore,
    timeoutMs: Long,
    delete: (List<File>) -> Unit,
    copy: suspend (MutableList<File>) -> Unit,
): List<File> {
    if (!slots.tryAcquire()) throw IOException("Could not read the copied photo")
    val files = mutableListOf<File>()
    val work = scope.async { copy(files) }
    work.invokeOnCompletion { slots.release() }
    var kept = false
    try {
        withTimeoutOrNull(timeoutMs) { work.await() } ?: throw IOException("The copied photo took too long to read")
        kept = true
        return files
    } finally {
        if (!kept) {
            work.cancel()
            // Runs once the copy has stopped touching its files, at once if it already has.
            work.invokeOnCompletion { delete(files) }
        }
    }
}

/** The clipboard's pictures, for the composer's Paste Photo. */
internal object ClipboardPictures {
    /** The largest picture read at all, as for shared ones. */
    private const val MAX_RAW_BYTES = 16 * 1024 * 1024
    private const val TIMEOUT_MS = 15_000L

    /** Under the daemon's `MAX_UPLOAD`; anything larger is shrunk. */
    private const val MAX_BYTES = 3_200_000

    /** What the daemon takes as it is; anything else is made a JPEG. */
    private val SENDABLE = setOf("image/jpeg", "image/png", "image/gif", "image/webp")
    private val mutex = Mutex()
    private var cleared = false
    private val slots = Semaphore(2)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /** Whether a picture is copied. Reads only the clip's description, so Android shows no paste notice. */
    fun available(context: Context): Boolean =
        context.getSystemService(ClipboardManager::class.java)?.primaryClipDescription?.hasMimeType("image/*") == true

    /**
     * The copied pictures, up to [limit], as files of our own: the clipboard's URIs stop
     * being readable once something else is copied, which may be before the message is sent.
     * Hand them to [discard] once no message needs them.
     */
    @Throws(IOException::class)
    suspend fun paste(context: Context, limit: Int): List<Uri> {
        // A read that never ends must not hold on to the screen that started it.
        val app = context.applicationContext
        return copyOrAbandon(scope, slots, TIMEOUT_MS, ::delete) { files ->
            try {
                copyInto(files, app, limit)
            } catch (e: CancellationException) {
                throw e
            } catch (e: RuntimeException) {
                // The app holding the photo answers these reads, and may throw anything.
                throw IOException("Could not read the copied photo", e)
            }
        }.map { Uri.fromFile(it) }
    }

    /** Deletes clipboard and camera cache files only; photos picked from the library are left alone. */
    fun discard(context: Context, pictures: List<Uri>) {
        val directories = setOf(directory(context), File(context.cacheDir, "camera"))
        delete(pictures.filter { it.scheme == "file" }.mapNotNull { it.path }.map(::File).filter { it.parentFile?.let(directories::contains) == true })
    }

    private fun delete(files: List<File>) {
        if (files.isNotEmpty()) scope.launch { files.forEach { it.delete() } }
    }

    private fun directory(context: Context) = File(context.cacheDir, "pasted")

    private suspend fun copyInto(files: MutableList<File>, context: Context, limit: Int) {
        val clip = context.getSystemService(ClipboardManager::class.java)?.primaryClip
            ?: throw IOException("There is no photo to paste")
        val resolver = context.contentResolver
        val directory = directory(context)
        mutex.withLock {
            // Drafts last as long as the process, so files from an earlier one are unused.
            if (!cleared) directory.deleteRecursively()
            cleared = true
            directory.mkdirs()
        }
        val pictures = (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
            .filter { uri ->
                // Only what another app serves: a file path would be opened with our own access.
                // A provider that names no type is trusted to match the clip's own description.
                uri.scheme == ContentResolver.SCHEME_CONTENT && (resolver.getType(uri) ?: "image/*").startsWith("image/")
            }
            .take(limit)
        if (pictures.isEmpty()) throw IOException("There is no photo to paste")
        val job = currentCoroutineContext()
        for (uri in pictures) {
            job.ensureActive()
            val file = File(directory, UUID.randomUUID().toString())
            files += file
            val input = resolver.openInputStream(uri) ?: throw IOException("Could not read the copied photo")
            val whole = input.use { copyBounded(it, file, MAX_RAW_BYTES, job::ensureActive) }
            if (!whole) throw IOException("The copied photo is too large")
            if (file.length() > MAX_BYTES || resolver.getType(uri) !in SENDABLE) {
                val shrunk = prepareSharedImage(context, Uri.fromFile(file))
                    ?: throw IOException("Could not read the copied photo")
                file.writeBytes(shrunk.jpegBytes)
            }
        }
    }
}
