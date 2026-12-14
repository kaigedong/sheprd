package org.sheprd.remote.ui.home

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.AgentSort
import org.sheprd.model.ChatItem
import org.sheprd.model.Home
import org.sheprd.model.HomeRow
import org.sheprd.remote.ui.design.catalog.CatalogSamples

class HomeIndexTests {
    private fun row(id: String, status: Home.AgentStatus = Home.AgentStatus.IDLE): HomeRow.Chat {
        val chat = Home.ChatRow(pane = id, tab = id, title = "Chat $id", agent = "claude", status = status)
        return HomeRow.Chat(ChatItem(CatalogSamples.studio, CatalogSamples.workspace(id, status).copy(chats = listOf(chat)), chat))
    }

    private val working = AgentSort.Section("working", "Working", listOf(row("a", Home.AgentStatus.WORKING), row("b", Home.AgentStatus.WORKING)))
    private val idle = AgentSort.Section("idle", "Idle & Done", List(10) { row("i$it") })

    @Test
    fun `targets follow the list's own order, after what leads it`() {
        val index = HomeIndex(listOf(working, idle), { false }, leading = 2)
        assertEquals(2, index.itemOf("header:working"))
        assertEquals(3, index.itemOf(working.items[0].id))
        assertEquals(5, index.itemOf("header:idle"))
        assertEquals(15, index.itemOf(idle.items.last().id))
        assertNull(index.itemOf("gone"))
    }

    @Test
    fun `a folded section takes one place and keeps its count`() {
        val index = HomeIndex(listOf(working, idle), { it.id == "working" }, leading = 0)
        assertEquals(1, index.itemOf("header:idle"))
        assertNull(index.itemOf(working.items[0].id))
        assertEquals("2 agents", index.labelOf("header:working")?.title)
    }

    @Test
    fun `labels name the section and the agent`() {
        val label = HomeIndex(listOf(working), { false }, leading = 0).labelOf(working.items[1].id)
        assertEquals("Working", label?.section)
        assertEquals("Chat b", label?.title)
        assertEquals(Home.AgentStatus.WORKING, label?.status)
    }

    @Test
    fun `recap follows needs you even when folded, or precedes other sections`() {
        val needs = working.copy(id = "needs_you")
        val index = HomeIndex(listOf(needs, idle), { true }, leading = 1, recap = true)
        assertEquals(1, index.itemOf("header:needs_you"))
        assertEquals(3, index.itemOf("header:idle"))
        assertEquals(2, HomeIndex(listOf(idle), { false }, 1, true).itemOf("header:idle"))
    }

    @Test
    fun `it shows from twelve open rows`() {
        assertTrue(HomeIndex(listOf(working, idle), { false }, leading = 0).isUseful)
        assertFalse(HomeIndex(listOf(working, idle), { it.id == "working" }, leading = 0).isUseful)
    }
}
