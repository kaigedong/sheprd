package org.sheprd.remote.ui.workspaces

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.Created
import org.sheprd.model.PaneKey
import org.sheprd.remote.ui.chat.ChatDrafts

class BotLaunchTests {
    @Test fun refusedPromptBecomesADraftOnlyOnTheCreatedPane() {
        val key = PaneKey("studio", "bot-retry")
        val prompt = "You are Kite. Summarize.\nSkill\nPrivate note\n\nDraft a guide"
        try {
            val refused = Created(pane = key.pane, prompted = false)
            assertEquals(key, refused.prepareBotChat(key.device, prompt))
            assertEquals(prompt, ChatDrafts[key].text)
            assertTrue(ChatDrafts[PaneKey("other", key.pane)].isEmpty)
            assertNull(refused.prepareBotChat(key.device, "other prompt"))
            assertEquals(prompt, ChatDrafts[key].text)
        } finally {
            ChatDrafts.clear(key)
        }
    }

    @Test fun deliveredPromptIsNotDuplicatedAndMissingPaneKeepsTheFormOpen() {
        val key = PaneKey("studio", "bot-delivered")
        assertEquals(key, Created(pane = key.pane, prompted = true).prepareBotChat(key.device, "done"))
        assertTrue(ChatDrafts[key].isEmpty)
        assertNull(Created(prompted = false).prepareBotChat(key.device, "retry"))
    }
}
