package org.sheprd.remote.ui.workspaces

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import java.io.IOException
import kotlinx.coroutines.launch
import org.sheprd.remote.ui.chat.ChatComposer
import org.sheprd.remote.ui.chat.ClipboardPictures
import org.sheprd.remote.ui.chat.MAX_CHAT_PICTURES
import org.sheprd.remote.ui.chat.composerAction
import org.sheprd.remote.ui.chat.rememberDictation
import org.sheprd.remote.ui.chat.withPictures
import org.sheprd.remote.ui.design.ComposerAction

/**
 * A new workspace's first prompt in the chat's own composer, pinned below the form: pictures
 * from the + menu or the clipboard, dictation, and the arrow that creates the workspace. The
 * pictures are uploaded on Create, to whichever computer is chosen then.
 */
@Composable
internal fun FirstPromptComposer(
    prompt: String,
    onPromptChange: (String) -> Unit,
    pictures: List<Uri>,
    onPicturesChange: (List<Uri>) -> Unit,
    ready: Boolean,
    /** False while the workspace is being made: what is sent no longer changes. */
    enabled: Boolean,
    onCreate: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val focus = remember { FocusRequester() }
    var pasting by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val current by rememberUpdatedState(pictures)
    val currentPrompt by rememberUpdatedState(prompt)
    // Read when a picker or a paste answers, which may be after Create.
    val editable by rememberUpdatedState(enabled)
    val (dictation, dictate) = rememberDictation("new-workspace", { currentPrompt }, onPromptChange, { problem = it })
    val picker = rememberLauncherForActivityResult(
        ActivityResultContracts.PickMultipleVisualMedia(maxItems = MAX_CHAT_PICTURES),
    ) { uris -> if (uris.isNotEmpty() && editable) onPicturesChange(withPictures(current, uris)) }
    val empty = prompt.isBlank() && pictures.isEmpty()

    Column(modifier = modifier) {
        problem?.let {
            Text(
                it,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.error,
                modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 8.dp),
            )
        }
        ChatComposer(
            draft = prompt,
            onDraftChange = {
                if (editable) {
                    dictation.cancel()
                    onPromptChange(it)
                }
            },
            placeholder = if (dictation.active) "Listening…" else "First prompt…",
            images = pictures,
            pasting = pasting,
            action = composerAction(answering = false, empty = empty, dictation = dictation.phase),
            canSend = ready && !pasting,
            onAttach = { if (editable) picker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
            onPaste = {
                if (!pasting && editable) {
                    pasting = true
                    problem = null
                    scope.launch {
                        try {
                            val pasted = ClipboardPictures.paste(context, MAX_CHAT_PICTURES - current.size)
                            val kept = if (editable) withPictures(current, pasted) else current
                            onPicturesChange(kept)
                            ClipboardPictures.discard(context, pasted - kept.toSet())
                        } catch (e: IOException) {
                            problem = e.message
                        } finally {
                            pasting = false
                        }
                    }
                }
            },
            onRemoveImage = { uri ->
                if (editable) {
                    onPicturesChange(current - uri)
                    ClipboardPictures.discard(context, listOf(uri))
                }
            },
            onAction = {
                when (composerAction(answering = false, empty = empty, dictation = dictation.phase)) {
                    ComposerAction.DICTATE -> if (editable) {
                        problem = null
                        dictate()
                    }
                    ComposerAction.STOP_DICTATING -> dictation.finish()
                    ComposerAction.FINISH_DICTATING, ComposerAction.STOP -> Unit
                    ComposerAction.SEND -> onCreate()
                }
            },
            focusRequester = focus,
        )
    }
}
