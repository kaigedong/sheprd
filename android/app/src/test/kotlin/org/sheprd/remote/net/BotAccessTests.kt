package org.sheprd.remote.net

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.SheprdJson

class BotAccessTests {
    @Test fun recipientHasOnlyTheirOwnTextChat() {
        val page = SheprdJson.decodeFromString<BotPage>(
            """{"bots":[{"id":"g","profile":{"name":"Kite","model":"local","agent":"","folder":"","instructions":"Public","skill":"","memory":""}}],"chats":[{"id":"c","turns":[]}],"invitations":[],"revision":2,"address":"","remaining":4,"accepted":true,"expires":1900000000,"busy":false,"future":true}""",
        )
        assertEquals(listOf("c"), page.chats.map { it.id })
        assertEquals(4, page.remaining)
        assertEquals("", page.bots.single().profile.memory)
        assertEquals(BotBackend.OLLAMA, page.bots.single().profile.backendKind)
        assertTrue(page.invitations.isEmpty())
        assertTrue(page.providers.isEmpty())
        assertTrue(page.agents.isEmpty())
    }

    @Test fun decodesAcpAndProviderBackendsAndTokenizesCommands() {
        val page = SheprdJson.decodeFromString<BotPage>(
            """{"bots":[{"id":"b","profile":{"name":"Guide","backend":"acp","model":"","endpoint":"","agent":"claude","acp_command":[],"folder":"","instructions":"Help","skill":"","memory":""}}],"chats":[],"invitations":[],"providers":[{"backend":"anthropic","configured":true,"saved":true}],"agents":[{"id":"claude","name":"Claude","installed":true}],"revision":1,"address":"","remaining":12,"accepted":true,"expires":0,"busy":false}""",
        )
        val profile = page.bots.single().profile
        assertEquals(BotBackend.ACP, profile.backendKind)
        assertTrue(profile.hasTextBackend)
        assertEquals("anthropic", page.providers.single().backend)
        assertEquals("claude", page.agents.single().id)
        assertEquals(listOf("my-acp", "--mode", "text only"), parseCommandTokens("""my-acp --mode "text only""""))
        val original = listOf("my-acp", "don't", """say "hi"""", """a\b""", "two words", "--flag")
        assertEquals(original, parseCommandTokens(formatCommandTokens(original)))
    }
}
