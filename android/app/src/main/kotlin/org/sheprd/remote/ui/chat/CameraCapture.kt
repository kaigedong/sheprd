package org.sheprd.remote.ui.chat

import android.Manifest
import android.content.pm.PackageManager
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.FileProvider
import java.io.File
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.sheprd.remote.system.prepareSharedImage

/** Give the camera write access only to a fresh cache file. Keep its location across rotation. */
@Composable
internal fun rememberCameraCapture(onCapture: (Uri) -> Unit, report: (String) -> Unit): (() -> Unit)? {
    val context = LocalContext.current
    if (!remember { context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY) }) return null
    val scope = rememberCoroutineScope()
    var pending by rememberSaveable { mutableStateOf<String?>(null) }
    val accept by rememberUpdatedState(onCapture)
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { success ->
        val path = pending
        pending = null
        if (path != null) {
            val file = File(path)
            val uri = Uri.fromFile(file)
            if (!success) {
                ClipboardPictures.discard(context, listOf(uri))
            } else scope.launch {
                var kept = false
                try {
                    withContext(Dispatchers.IO) {
                        val photo = prepareSharedImage(context, uri) ?: throw IOException()
                        file.writeBytes(photo.jpegBytes)
                    }
                    accept(uri)
                    kept = true
                } catch (_: IOException) {
                    report("Could not read the camera photo.")
                } finally {
                    if (!kept) ClipboardPictures.discard(context, listOf(uri))
                }
            }
        }
    }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
        if (!allowed) {
            report("Allow camera access to take a photo.")
        } else scope.launch {
            try {
                val file = withContext(Dispatchers.IO) {
                    val directory = File(context.cacheDir, "camera")
                    directory.mkdirs()
                    File.createTempFile("photo", ".jpg", directory)
                }
                pending = file.path
                try {
                    camera.launch(FileProvider.getUriForFile(context, context.packageName + ".files", file))
                } catch (_: android.content.ActivityNotFoundException) {
                    pending = null
                    ClipboardPictures.discard(context, listOf(Uri.fromFile(file)))
                    report("No camera app available.")
                } catch (_: SecurityException) {
                    pending = null
                    ClipboardPictures.discard(context, listOf(Uri.fromFile(file)))
                    report("Camera access was denied.")
                }
            } catch (_: IOException) {
                report("Could not prepare a photo on this device.")
            }
        }
    }
    return { permission.launch(Manifest.permission.CAMERA) }
}
