package org.sheprd.remote

import org.junit.Assert.assertEquals
import org.junit.Test
import org.sheprd.model.AgentMessage

class HomePreviewTest {
    // Run on Android. The desktop JVM accepts an unmatched closing brace in a
    // regex, but Android's ICU rejects it even for a preview without a button.
    @Test
    fun cachedChatPreviewsLoadWithAndWithoutExpiringButtons() {
        assertEquals("Added Equalize Splits.", AgentMessage.rowLine("Added Equalize Splits."))
        assertEquals(
            "Ready. Install now",
            AgentMessage.rowLine("Ready. ::button[Install](https://x.test){expires=2026-12-11T18:42:05Z} now"),
        )
    }
}
