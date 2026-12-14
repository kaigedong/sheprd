package org.sheprd.remote.data

import org.sheprd.model.ChangeException
import org.sheprd.model.Cursor
import org.sheprd.model.CursorChange
import org.sheprd.model.applyChange

/** Only offer a cursor when the cache represents every change through it. */
internal val ChatViewState.resumeCursor: Cursor?
    get() = cursor?.takeIf { complete && transcript != null && problem == null }

internal fun ChatViewState.applying(batch: List<CursorChange>): ChatViewState {
    var next = transcript ?: return this
    var held = cursor
    var contiguous = complete
    for (step in batch) {
        // A gap or rejected change invalidates resumption until the next snapshot.
        // Keep showing subsequent updates in the meantime.
        try {
            next = next.applyChange(step.change)
            contiguous = contiguous && held?.isFollowedBy(step.cursor) == true
        } catch (_: ChangeException) {
            contiguous = false
        }
        held = step.cursor
    }
    return copy(transcript = next, cursor = held, complete = contiguous)
}
