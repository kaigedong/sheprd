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
        assertTrue(page.invitations.isEmpty())
    }
}
