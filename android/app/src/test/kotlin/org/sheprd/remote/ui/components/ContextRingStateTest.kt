package org.sheprd.remote.ui.components

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ContextRingStateTest {
    @Test
    fun missingUsageLeavesTheSessionRingEmpty() {
        val ring = ContextRingState(null)
        assertEquals(0f, ring.sweep, 0f)
        assertFalse(ring.warning)
        assertEquals("Session settings", ring.description)
        assertEquals("Context 0 percent full", ContextRingState(0).description)
    }

    @Test
    fun reportedUsageFillsTheRingAndWarnsOnlyAboveEightyPercent() {
        assertEquals(180f, ContextRingState(50).sweep, 0f)
        assertFalse(ContextRingState(80).warning)
        assertTrue(ContextRingState(81).warning)
        assertEquals(360f, ContextRingState(100).sweep, 0f)
    }
}
