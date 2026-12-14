package org.sheprd.remote.ui.chat

import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ContentPaste
import androidx.compose.material.icons.outlined.PhotoLibrary
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.window.PopupProperties
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.sheprd.remote.ui.design.ComposerAction
import org.sheprd.remote.ui.design.ComposerBar
import org.sheprd.remote.ui.design.ComposerButton
import org.sheprd.remote.ui.design.ComposerPicture
import org.sheprd.remote.ui.design.ComposerPicturePending
import org.sheprd.remote.ui.design.ComposerPictureSize
import org.sheprd.remote.ui.design.ComposerPictures

/**
 * What the composer's one trailing button does. While the agent answers it is
 * Stop only with nothing drafted, so it never hides words or pictures waiting
 * to be sent.
 */
internal fun composerAction(
    answering: Boolean,
    empty: Boolean,
    dictation: Dictation.Phase = Dictation.Phase.IDLE,
): ComposerAction = when {
    dictation == Dictation.Phase.LISTENING -> ComposerAction.STOP_DICTATING
    dictation == Dictation.Phase.FINISHING -> ComposerAction.FINISH_DICTATING
    !empty -> ComposerAction.SEND
    answering -> ComposerAction.STOP
    else -> ComposerAction.DICTATE
}

/** The chat's [ComposerBar]: its + menu, the pictures waiting to be sent, and what its button does. */
@Composable
internal fun ChatComposer(
    draft: String,
    onDraftChange: (String) -> Unit,
    placeholder: String,
    images: List<Uri>,
    pasting: Boolean,
    action: ComposerAction,
    canSend: Boolean,
    onAttach: () -> Unit,
    onPaste: (() -> Unit)? = null,
    onRemoveImage: (Uri) -> Unit,
    onAction: () -> Unit,
    focusRequester: FocusRequester,
    context: DraftPicker? = null,
    modifier: Modifier = Modifier,
) {
    ComposerBar(
        value = draft,
        onValueChange = onDraftChange,
        placeholder = placeholder,
        action = action,
        onAction = onAction,
        modifier = modifier,
        actionEnabled = action != ComposerAction.SEND || canSend,
        focusRequester = focusRequester,
        selection = context?.field,
        onSelection = { if (context != null) context.field = it },
        pictures = if (images.isEmpty() && !pasting) null else ({ PictureStrip(images, pasting, onRemoveImage) }),
    ) {
        if (onPaste == null) {
            ComposerButton(Icons.Rounded.Add, "Add photos, context, commands, shortcuts or skills", onClick = onAttach)
        } else {
            FirstPromptAttach(images.size >= MAX_CHAT_PICTURES, pasting, onAttach, onPaste)
        }
    }
}

/** Before a chat exists only the library and clipboard are available. */
@Composable
private fun FirstPromptAttach(picturesFull: Boolean, pasting: Boolean, onAttach: () -> Unit, onPaste: () -> Unit) {
    var open by remember { mutableStateOf(false) }
    var canPaste by remember { mutableStateOf(false) }
    val context = LocalContext.current
    val takesPictures = !picturesFull && !pasting
    Box {
        ComposerButton(Icons.Rounded.Add, "Add a photo", onClick = {
            if (open) {
                open = false
            } else {
                // Checked on each tap: the clipboard may change while another app is open.
                canPaste = ClipboardPictures.available(context)
                if (!canPaste && takesPictures) onAttach() else open = true
            }
        })
        AttachMenu(open, onDismiss = { open = false }) {
            if (canPaste) {
                DropdownMenuItem(
                    text = { Text("Paste Photo") },
                    leadingIcon = { Icon(Icons.Outlined.ContentPaste, contentDescription = null) },
                    enabled = takesPictures,
                    onClick = {
                        open = false
                        onPaste()
                    },
                )
            }
            DropdownMenuItem(
                text = { Text("Photo Library") },
                leadingIcon = { Icon(Icons.Outlined.PhotoLibrary, contentDescription = null) },
                enabled = takesPictures,
                onClick = {
                    open = false
                    onAttach()
                },
            )
        }
    }
}

/**
 * The + menu: a Material menu that grows out of the + button and shrinks back
 * into it at the same pace, where Material's own menu only blinks out. It does
 * not take focus, as on iOS: a focusable menu takes focus from the draft and
 * Android then hides the keyboard under it. Without focus it gets neither Back
 * nor taps outside it, so Back closes it here, and while it is open a clear
 * layer over the window takes the next tap anywhere else, the + included, and
 * only closes it, as iOS does.
 */
@Composable
private fun AttachMenu(open: Boolean, onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val shown = remember { MutableTransitionState(false) }
    shown.targetState = open
    if (!shown.currentState && !shown.targetState) return
    BackHandler(enabled = open, onBack = onDismiss)
    if (open) {
        Popup(
            popupPositionProvider = WholeWindow,
            properties = PopupProperties(focusable = false, dismissOnClickOutside = false),
        ) {
            Box(
                Modifier
                    .fillMaxSize()
                    .pointerInput(onDismiss) {
                        awaitEachGesture {
                            awaitFirstDown(requireUnconsumed = false).consume()
                            onDismiss()
                        }
                    },
            )
        }
    }
    val gap = with(LocalDensity.current) { MENU_GAP.roundToPx() }
    val position = remember(gap) { AboveAnchor(gap) }
    Popup(
        popupPositionProvider = position,
        properties = PopupProperties(focusable = false, dismissOnClickOutside = false),
    ) {
        AnimatedVisibility(
            visibleState = shown,
            enter = fadeIn(tween(MENU_MOTION_MS)) +
                scaleIn(tween(MENU_MOTION_MS, easing = FastOutSlowInEasing), 0.8f, MENU_ORIGIN),
            exit = fadeOut(tween(MENU_MOTION_MS)) +
                scaleOut(tween(MENU_MOTION_MS, easing = FastOutSlowInEasing), 0.8f, MENU_ORIGIN),
        ) {
            Surface(
                shape = MaterialTheme.shapes.extraSmall,
                color = MaterialTheme.colorScheme.surfaceContainer,
                tonalElevation = 3.dp,
                shadowElevation = 3.dp,
            ) {
                Column(
                    Modifier
                        .padding(vertical = 8.dp)
                        .width(IntrinsicSize.Max)
                        .heightIn(max = 420.dp)
                        .verticalScroll(rememberScrollState()),
                    content = content,
                )
            }
        }
    }
}

/** Lays the tap-catching layer over the whole window. */
private object WholeWindow : PopupPositionProvider {
    override fun calculatePosition(
        anchorBounds: IntRect,
        windowSize: IntSize,
        layoutDirection: LayoutDirection,
        popupContentSize: IntSize,
    ): IntOffset = IntOffset.Zero
}

/** Puts the menu's bottom-left corner just above the + button, kept inside the window. */
private class AboveAnchor(private val gap: Int) : PopupPositionProvider {
    override fun calculatePosition(
        anchorBounds: IntRect,
        windowSize: IntSize,
        layoutDirection: LayoutDirection,
        popupContentSize: IntSize,
    ): IntOffset {
        val x = anchorBounds.left.coerceAtMost(windowSize.width - popupContentSize.width).coerceAtLeast(0)
        val y = (anchorBounds.top - gap - popupContentSize.height).coerceAtLeast(0)
        return IntOffset(x, y)
    }
}

private const val MENU_MOTION_MS = 120
private val MENU_GAP = 4.dp
private val MENU_ORIGIN = TransformOrigin(0f, 1f)

/** The pictures waiting to be sent, each with its own way out, and a spinner for one still being pasted. */
@Composable
private fun PictureStrip(images: List<Uri>, pasting: Boolean, onRemove: (Uri) -> Unit) {
    ComposerPictures {
        images.forEachIndexed { index, uri ->
            key(uri) { ComposerPicture(rememberThumbnail(uri), "Photo ${index + 1}", onRemove = { onRemove(uri) }) }
        }
        if (pasting) ComposerPicturePending()
    }
}

/** The picture at [uri] at thumbnail size, or null while it loads or when it cannot be read. */
@Composable
internal fun rememberThumbnail(uri: Uri): ImageBitmap? {
    val context = LocalContext.current
    val side = with(LocalDensity.current) { ComposerPictureSize.roundToPx() } * 2
    val thumbnail by produceState<ImageBitmap?>(null, uri, side) {
        value = withContext(Dispatchers.IO) { decodePicture(context, uri, side)?.asImageBitmap() }
    }
    return thumbnail
}
