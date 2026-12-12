package org.sheprd.model

import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ShortcutHintTests {
    private fun shortcut(id: String, title: String = "", text: String = "Text of $id", uses: Long = 0, pinned: Boolean = false) =
        TextShortcut(id, title, text, uses, pinned)

    @Test
    fun readsAShortcutIdFromASuggestion() {
        assertEquals("3F2A-1b", ShortcutHint.idIn("shortcut:3F2A-1b"))
        assertEquals("a.b_c", ShortcutHint.idIn("  shortcut: a.b_c  "))
        assertEquals("x".repeat(64), ShortcutHint.idIn("shortcut:" + "x".repeat(64)))
        assertNull(ShortcutHint.idIn("shortcut:" + "x".repeat(65)))
        assertNull(ShortcutHint.idIn("shortcut:"))
        assertNull(ShortcutHint.idIn("shortcut:has space"))
        assertNull(ShortcutHint.idIn("shortcut:é"))
        assertNull(ShortcutHint.idIn("Shortcut:abc"))
        assertNull(ShortcutHint.idIn("Run shortcut:abc"))
        assertNull(ShortcutHint.idIn("Commit and open a PR"))
        // The agent's `::next shortcut:ID` line parses as any other suggestion.
        assertEquals(listOf("shortcut:abc", "Push"), AgentMessage.parse("Done.\n::next shortcut:abc\n::next Push").nextSteps)
    }

    @Test
    fun resolvesShortcutSuggestionsAgainstTheStore() {
        val store = TextShortcuts(
            listOf(
                shortcut("ship", title = "Ship it", text = "Commit, push, and open a PR."),
                shortcut("untitled", text = "Run every test\nthen report"),
                shortcut(TextShortcut.ISSUE_PROMPT_ID, title = "Issue", text = "Work on {number}"),
            ),
        )
        assertEquals(
            listOf(
                NextSuggestion("Ship it", "Commit, push, and open a PR.", "ship"),
                NextSuggestion.plain("Watch CI"),
                NextSuggestion("Run every test", "Run every test\nthen report", "untitled"),
            ),
            NextSuggestion.resolve(
                listOf("shortcut:ship", "Watch CI", "shortcut:missing", " shortcut:untitled "),
                store,
            ),
        )
        // An unknown or reserved shortcut is dropped; an invalid id is words, as written.
        assertEquals(emptyList<NextSuggestion>(), NextSuggestion.resolve(listOf("shortcut:missing"), store))
        assertEquals(
            emptyList<NextSuggestion>(),
            NextSuggestion.resolve(listOf("shortcut:${TextShortcut.ISSUE_PROMPT_ID}"), store),
        )
        assertEquals(listOf(NextSuggestion.plain("shortcut:two words")), NextSuggestion.resolve(listOf("shortcut:two words"), store))
        assertEquals(emptyList<NextSuggestion>(), NextSuggestion.resolve(listOf("shortcut:ship"), TextShortcuts()))
    }

    @Test
    fun hintsArePinnedThenMostUsedAndCappedAtTen() {
        val list = listOf(
            shortcut("a", title = "A", uses = 1),
            shortcut("b", title = "B", uses = 5),
            shortcut(TextShortcut.ISSUE_PROMPT_ID, title = "Issue", uses = 99, pinned = true),
            shortcut("c", title = "C", uses = 1),
            shortcut("d", title = "D", pinned = true),
            shortcut("e", title = "  Spread\tover\nlines  ", uses = 3),
            shortcut("bad id", title = "Bad", uses = 50),
        ) + (1..10).map { shortcut("n$it", title = "N$it") }
        val hints = TextShortcuts(list, sort = ShortcutSort.MANUAL).hints()
        assertEquals(
            listOf("d", "b", "e", "a", "c", "n1", "n2", "n3", "n4", "n5"),
            hints.map { it.id },
        )
        assertEquals("Spread over lines", hints[2].title)
    }

    @Test
    fun hintTitlesAreTheLabelOnOneLineAtMostSixtyCharacters() {
        val long = "x".repeat(70)
        val hints = TextShortcuts(
            listOf(
                shortcut("t", title = long),
                shortcut("u", text = "First line of the text\nsecond line"),
            ),
        ).hints()
        assertEquals("x".repeat(60), hints.first { it.id == "t" }.title)
        assertEquals("First line of the text", hints.first { it.id == "u" }.title)
        assertNull(ShortcutHint.of("bad id", "Bad"))
        assertEquals(ShortcutHint("id", "id"), ShortcutHint.of("id", "  "))
    }

    @Test
    fun promptOriginNamesTheShortcuts() {
        val list = (1..12).map { shortcut("s$it", title = "S$it", uses = it.toLong()) }
        val json = ChatCommand.Prompt("hi", shortcuts = TextShortcuts(list).hints()).toJsonObject()
        val named = json["origin"]!!.jsonObject["shortcuts"]!!.jsonArray
        assertEquals(10, named.size)
        assertEquals((12 downTo 3).map { "s$it" }, named.map { it.jsonObject["id"]!!.jsonPrimitive.content })
        assertEquals("S12", named[0].jsonObject["title"]!!.jsonPrimitive.content)
        assertEquals(setOf("id", "title"), named[0].jsonObject.keys)

        // No shortcuts: the key is left out.
        assertNull(ChatCommand.Prompt("hi").toJsonObject()["origin"]!!.jsonObject["shortcuts"])
        val reservedOnly = TextShortcuts(listOf(shortcut(TextShortcut.ISSUE_PROMPT_ID, title = "Issue")))
        assertNull(ChatCommand.Prompt("hi", shortcuts = reservedOnly.hints()).toJsonObject()["origin"]!!.jsonObject["shortcuts"])
    }
}
