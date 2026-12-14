package org.sheprd.remote.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.sheprd.model.Change
import org.sheprd.model.Cursor
import org.sheprd.model.CursorChange
import org.sheprd.model.PaneKey
import org.sheprd.model.Transcript

class ChatResumeTests {
    private val snapshot = ChatViewState(PaneKey("mac", "a"), Transcript(agent = "agent"), Cursor("e", 1))

    @Test
    fun contiguousChangesAdvanceResumeEvenWhenDisconnected() {
        val updated = snapshot.applying(listOf(CursorChange(Cursor("e", 2), Change.Clients(3))))
        assertEquals(3, updated.transcript?.clients)
        assertEquals(Cursor("e", 2), updated.resumeCursor)
        assertNull(updated.copy(transcript = null).resumeCursor)
        assertNull(updated.copy(problem = "refused").resumeCursor)
    }

    @Test
    fun missingOrRejectedChangesRequireSnapshotEvenAfterMoreChanges() {
        for (first in listOf(
            CursorChange(Cursor("e", 3), Change.Clients(1)),
            CursorChange(Cursor("other", 2), Change.Clients(1)),
            CursorChange(Cursor("e", 2), Change.Append(42, "unknown")),
        )) {
            val next = first.cursor.copy(seq = first.cursor.seq + 1)
            val state = snapshot.applying(listOf(first)).applying(listOf(CursorChange(next, Change.Clients(4))))
            assertEquals(4, state.transcript?.clients)
            assertEquals(next, state.cursor)
            assertNull(state.resumeCursor)
        }
    }
}
