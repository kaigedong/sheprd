package org.sheprd.remote.data

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ViewOwnersTests {
    @Test
    fun `a view watched by two screens closes only when the second leaves`() {
        val owners = ViewOwners<String>()
        assertTrue(owners.acquire("term:p1"))
        assertFalse(owners.acquire("term:p1"))
        assertFalse(owners.release("term:p1"))
        assertTrue(owners.release("term:p1"))
        assertTrue(owners.acquire("term:p1"))
    }

    @Test
    fun `views are counted apart`() {
        val owners = ViewOwners<String>()
        owners.acquire("term:p1")
        owners.acquire("term:p2")
        assertTrue(owners.release("term:p1"))
        assertTrue(owners.release("term:p2"))
    }

    @Test
    fun `a release without an owner still closes`() {
        assertTrue(ViewOwners<String>().release("chat:p1"))
    }
}
