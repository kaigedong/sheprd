package org.sheprd.remote.ui.chat

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.remote.data.MachineLinkState

class ChatLinkNoticeTests {
    @Test
    fun `an online or outdated computer shows nothing`() {
        assertNull(ChatLinkNotice.of(MachineLinkState.ONLINE, "Studio"))
        assertNull(ChatLinkNotice.of(MachineLinkState.OUTDATED, "Studio"))
        assertNull(ChatLinkNotice.of(null, "Studio"))
    }

    @Test
    fun `connecting and offline share one grace period and notice`() {
        val connecting = requireNotNull(ChatLinkNotice.of(MachineLinkState.CONNECTING, "Studio"))
        assertEquals(ChatLinkNotice.Kind.RECONNECTING, connecting.kind)
        assertEquals("Reconnecting to Studio…", connecting.title)
        assertNull(connecting.detail)
        assertFalse(connecting.visible(afterGrace = false))
        assertTrue(connecting.visible(afterGrace = true))
        assertEquals(connecting, ChatLinkNotice.of(MachineLinkState.OFFLINE, "Studio"))
    }

    @Test
    fun `an unpaired computer is immediate and cannot retry`() {
        val revoked = requireNotNull(ChatLinkNotice.of(MachineLinkState.REVOKED, "Studio"))
        assertEquals(ChatLinkNotice.Kind.UNPAIRED, revoked.kind)
        assertTrue(revoked.visible(afterGrace = false))
    }
}
