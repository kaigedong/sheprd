package org.sheprd.remote.ui.design

import org.junit.Assert.assertEquals
import org.junit.Test

class AgentFooterTest {
    @Test
    fun hostAndBadgeKeepTheirWidthBeforeTheWorkspace() {
        assertEquals(FooterRoom(204, 204, false), footerRoom(300, 90, 0, 0, 36, 6))
        assertEquals(FooterRoom(204, 84, false), footerRoom(300, 90, 50, 70, 36, 6))
        assertEquals(FooterRoom(210, 90, true), footerRoom(210, 90, 50, 70, 36, 6))
    }

    @Test
    fun noExtraLineWhenOnlyStatusOrPlaceIsShown() {
        assertEquals(FooterRoom(0, 0, false), footerRoom(200, 200, 0, 0, 0, 6))
        assertEquals(FooterRoom(200, 130, false), footerRoom(200, 0, 0, 70, 36, 6))
    }
}
