package org.sheprd.remote.ui.chat

import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import org.sheprd.model.ChatVideo
import org.sheprd.model.LibraryAuthor
import org.sheprd.model.LibraryEntry
import org.sheprd.model.LibraryKind
import org.sheprd.model.PaneKey
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.LibraryFile
import org.sheprd.remote.ui.components.openLocalFile
import org.sheprd.remote.ui.library.LibraryWords

@Composable
internal fun PlayChatVideo(video: ChatVideo, entry: Long, fleet: FleetController, key: PaneKey, epoch: String?) {
    val device = key.device
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var step by remember(entry, video.name) { mutableStateOf<String?>(null) }
    Button(
        enabled = step == null && epoch != null,
        onClick = {
            val request = video.request(key.pane, epoch ?: return@Button, entry)
            step = "Finding video…"
            scope.launch {
                try {
                    val (client, bearer) = fleet.sessionFor(device)
                    val item = client.chatVideo(request, bearer)
                    if (item == null || !item.isVideo || item.kind != LibraryKind.MEDIA || item.author != LibraryAuthor.AGENT) {
                        fleet.notify("Video unavailable. Check the Library or update Sheprd on the computer.")
                        return@launch
                    }
                    step = "Downloading video…"
                    fleet.library.files.withFile(
                        LibraryEntry(item, listOf(device)),
                        handoff = true,
                        onProgress = { read, total -> step = LibraryWords.progress(read, total) },
                    ) { result ->
                        if (result is LibraryFile.Ready) {
                            if (!openLocalFile(context, result.file, item.fileName)) fleet.notify("Couldn’t open video.")
                        } else {
                            LibraryWords.problem(item, result)?.let { fleet.notify(it) }
                        }
                    }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (error: Exception) {
                    fleet.notify(error.message ?: "Couldn’t open video.")
                } finally {
                    step = null
                }
            }
        },
    ) {
        Text(step ?: "Play " + video.name, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
}
