package org.sheprd.remote.ui.chat

import android.net.Uri
import androidx.compose.runtime.mutableStateMapOf
import kotlin.properties.ReadWriteProperty
import kotlin.reflect.KProperty
import org.sheprd.model.Created
import org.sheprd.model.PaneKey
import org.sheprd.remote.data.CreationTracker
import org.sheprd.remote.data.PendingCreation

/** What the person has typed and picked in one chat's composer but not sent. */
internal data class ChatDraft(
    val text: String = "",
    val images: List<Uri> = emptyList(),
    val context: List<org.sheprd.model.DraftContext> = emptyList(),
) {
    val isEmpty: Boolean get() = text.isEmpty() && images.isEmpty() && context.isEmpty()
}

/**
 * Unsent composer drafts, one per pane, kept for the life of the app process so
 * leaving a chat, rotating, or changing appearance does not lose a message.
 *
 * Screens read and write through [text] and [images] on every access rather than
 * holding a draft object, so two screens of one pane (during a push, pop, or
 * cancelled back swipe) always share the same value. An emptied draft is removed.
 */
internal object ChatDrafts {
    private val drafts = mutableStateMapOf<PaneKey, ChatDraft>()

    operator fun get(key: PaneKey): ChatDraft = drafts[key] ?: ChatDraft()

    fun update(key: PaneKey, transform: (ChatDraft) -> ChatDraft) {
        val next = transform(get(key))
        if (next.isEmpty) drafts.remove(key) else drafts[key] = next
    }

    fun forgetContext(device: String) {
        drafts.keys.filter { it.device == device }.forEach { key -> update(key) { it.copy(context = emptyList()) } }
    }

    fun clear(key: PaneKey) {
        drafts.remove(key)
    }

    /** [key]'s draft text, as a delegated property. */
    fun text(key: PaneKey): ReadWriteProperty<Any?, String> = field(key, ChatDraft::text) { draft, value -> draft.copy(text = value) }

    /** [key]'s picked pictures, as a delegated property. */
    fun images(key: PaneKey): ReadWriteProperty<Any?, List<Uri>> =
        field(key, ChatDraft::images) { draft, value -> draft.copy(images = value) }

    private fun <T> field(
        key: PaneKey,
        read: (ChatDraft) -> T,
        write: (ChatDraft, T) -> ChatDraft,
    ): ReadWriteProperty<Any?, T> = object : ReadWriteProperty<Any?, T> {
        override fun getValue(thisRef: Any?, property: KProperty<*>): T = read(get(key))

        override fun setValue(thisRef: Any?, property: KProperty<*>, value: T) = update(key) { write(it, value) }
    }
}

/** Called on the UI thread before opening or offering either kind of completed creation. */
internal fun CreationTracker.restoreFirstPrompt(item: PendingCreation, created: Created): String? {
    if (!item.tracksPrompt) return null
    val warning = item.settingsWarning(created)
    if (created.prompted || (item.request.prompt.isBlank() && item.pictures == null)) return warning
    // With no pane the tracker already queued the copyable prompt and its warning.
    val pane = created.pane ?: return null
    val key = PaneKey(item.device, pane)
    if (!ChatDrafts[key].isEmpty) {
        keepPrompt(item, created)
        return null
    }
    ChatDrafts.update(key) { ChatDraft(text = item.request.prompt, images = item.pictures?.uris.orEmpty()) }
    if (item.pictures != null) takePictures(item.id)
    if (item.hidden && warning == null) return null
    return listOfNotNull(warning, "First prompt not sent. It’s saved in the chat draft.").joinToString(" ")
}
