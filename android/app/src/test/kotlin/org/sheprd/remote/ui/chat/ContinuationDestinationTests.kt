package org.sheprd.remote.ui.chat

import androidx.compose.runtime.saveable.SaverScope
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.ContinueReply
import org.sheprd.model.ContinueRequest
import org.sheprd.model.SheprdJson
import org.sheprd.model.WorkspaceKey

class ContinuationDestinationTests {
    private val workspace = WorkspaceKey("host", "workspace")

    @Test
    fun `chat forks and both history entry points recover the original ticket after recreation`() {
        val response = ContinueRequest("response", pane = "pane", session = "source", through = 4, ended = 20)
        for (destination in listOf(
            ContinuationDestination(workspace, "pane", response),
            ContinuationDestination(workspace, "pane"),
            ContinuationDestination(workspace),
        )) {
            for (resume in listOf(false, true)) {
                val opening = destination.copy(pending = PendingContinuation("ticket", resume, "Continue work"))
                val saved = with(continuationSaver) { SaverScope { true }.save(opening) }!!
                val restored = continuationSaver.restore(saved)!!
                assertEquals(opening, restored)
                assertEquals(ContinueRequest("status", ticket = "ticket"), restored.pending?.status())
            }
        }
    }

    @Test
    fun `a shortened reply is distinct from an omitted transcript prefix`() {
        val old = SheprdJson.decodeFromString<ContinueReply>("""{"omitted":1}""")
        assertFalse(old.latestTruncated)
        val shortened = SheprdJson.decodeFromString<ContinueReply>("""{"latest_truncated":true}""")
        assertTrue(shortened.latestTruncated)
        assertEquals(0, shortened.omitted)
    }
}
