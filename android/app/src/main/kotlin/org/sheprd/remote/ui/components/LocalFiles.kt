package org.sheprd.remote.ui.components

import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import java.io.File
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.sheprd.model.VideoSource

internal fun mimeFor(filename: String): String {
    val ext = filename.substringAfterLast('.', "").lowercase()
    return when (ext) {
        "apk" -> "application/vnd.android.package-archive"
        else -> MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
    }
}

/** Opens a downloaded file in the app the person picks; false when none can be asked. */
internal fun openLocalFile(context: Context, file: File, displayName: String): Boolean {
    if (VideoSource.isFile(displayName)) return runCatching { VideoActivity.open(context, file) }.isSuccess
    val intent = Intent(Intent.ACTION_VIEW).apply {
        setDataAndType(uriFor(context, file), mimeFor(displayName))
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    return runCatching { context.startActivity(Intent.createChooser(intent, displayName)) }.isSuccess
}

internal fun shareLocalFile(context: Context, file: File, displayName: String): Boolean {
    val intent = Intent(Intent.ACTION_SEND).apply {
        type = mimeFor(displayName)
        putExtra(Intent.EXTRA_STREAM, uriFor(context, file))
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    return runCatching { context.startActivity(Intent.createChooser(intent, displayName)) }.isSuccess
}

internal fun shareText(context: Context, text: String) {
    val intent = Intent(Intent.ACTION_SEND).apply {
        type = "text/plain"
        putExtra(Intent.EXTRA_TEXT, text)
    }
    runCatching { context.startActivity(Intent.createChooser(intent, null)) }
}

/** Puts a downloaded file, such as a picture, on the clipboard. */
internal fun copyLocalFile(context: Context, file: File, displayName: String) {
    val clipboard = context.getSystemService(ClipboardManager::class.java) ?: throw IOException("Clipboard unavailable")
    clipboard.setPrimaryClip(ClipData.newUri(context.contentResolver, displayName, uriFor(context, file)))
}

internal fun copyText(context: Context, label: String, text: String) {
    context.getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText(label, text))
}

/**
 * Saves a downloaded file where the phone keeps such files: Pictures, Movies,
 * or Downloads, in a Sheprd folder. Returns the folder's name.
 */
@Throws(IOException::class)
internal suspend fun saveLocalFile(context: Context, file: File, displayName: String): String = withContext(Dispatchers.IO) {
    val mime = mimeFor(displayName)
    val (collection, folder) = when {
        mime.startsWith("image/") -> MediaStore.Images.Media.EXTERNAL_CONTENT_URI to Environment.DIRECTORY_PICTURES
        mime.startsWith("video/") -> MediaStore.Video.Media.EXTERNAL_CONTENT_URI to Environment.DIRECTORY_MOVIES
        else -> MediaStore.Downloads.EXTERNAL_CONTENT_URI to Environment.DIRECTORY_DOWNLOADS
    }
    val resolver = context.contentResolver
    val values = ContentValues().apply {
        put(MediaStore.MediaColumns.DISPLAY_NAME, displayName)
        put(MediaStore.MediaColumns.MIME_TYPE, mime)
        put(MediaStore.MediaColumns.RELATIVE_PATH, "$folder/Sheprd")
        // Other apps see the file once it is whole.
        put(MediaStore.MediaColumns.IS_PENDING, 1)
    }
    val uri: Uri = try {
        resolver.insert(collection, values)
    } catch (e: IllegalArgumentException) {
        throw IOException("This phone does not take such a file", e)
    } ?: throw IOException("The phone's storage is not available")
    try {
        val output = resolver.openOutputStream(uri) ?: throw IOException("The phone's storage is not available")
        output.use { file.inputStream().use { input -> input.copyTo(it) } }
        resolver.update(uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
    } catch (e: IOException) {
        resolver.delete(uri, null, null)
        throw e
    }
    folder
}

private fun uriFor(context: Context, file: File): Uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
