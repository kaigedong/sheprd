package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class ChatCreditTests {
    private fun fixture(): String {
        val path = "ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/v2/chat_credit.json"
        return listOf(File("../../$path"), File("../$path"), File(path)).firstOrNull { it.exists() }?.readText()
            ?: error("chat_credit.json not found from ${File(".").absolutePath}")
    }

    @Test
    fun `the desktop's fixture decodes and reads as the desktop shows it`() {
        val credit = SheprdJson.decodeFromString<ChatCredit?>(fixture())!!
        assertEquals(DemoChatCredit.sample, credit)
        assertEquals("1.1%/prompt · 11% this chat · 4.5% last hour", credit.line)
        assertEquals(CreditBasis.PARTLY, credit.basis)
        assertEquals("~0.4×", credit.factor("model", "sonnet"))
        assertEquals("~1.7×", credit.factor("effort", "max"))
        assertNull(credit.factor("model", "opus"))
        val suggestion = credit.suggestion!!
        assertEquals("Light task: Sonnet would likely do, at ~0.4× the credit.", suggestion.text)
        assertEquals("Use Sonnet", suggestion.action)
        assertEquals(ChatCommand.SetOptionChoice("model", "sonnet"), suggestion.command)
        assertTrue(credit.hint.contains("$4.12 at API prices"))
    }

    @Test
    fun `nothing known, missing parts, and unknown words still decode`() {
        assertNull(SheprdJson.decodeFromString<ChatCredit?>("null"))
        val bare = SheprdJson.decodeFromString<ChatCredit?>(
            """{"family":"x","prompt":null,"chat":null,"hour":"0.2%","basis":"someday","spans":0,"factors":{},"suggestion":null}""",
        )!!
        assertEquals("0.2% last hour", bare.line)
        assertEquals(CreditBasis.ESTIMATED, bare.basis)
        val deep = SheprdJson.decodeFromString<CreditSuggestion>(
            """{"need":"deep","option":"model","choice":"opus","name":"Opus","factor":"~2.1×"}""",
        )
        assertEquals("Deep work: Opus may do better, at ~2.1× the credit.", deep.text)
    }

    @Test
    fun `factors read their number and tone`() {
        assertEquals(0.4, CreditFactor.value("~0.4×")!!, 1e-9)
        assertEquals(2.1, CreditFactor.value("2.1×")!!, 1e-9)
        assertNull(CreditFactor.value("lots"))
        assertEquals(CreditFactor.Tone.CHEAPER, CreditFactor.tone("~0.03×"))
        assertEquals(CreditFactor.Tone.DEARER, CreditFactor.tone("~1.7×"))
        assertEquals(CreditFactor.Tone.SAME, CreditFactor.tone("1×"))
        assertTrue(CreditFactor.estimated("~0.4×"))
        assertFalse(CreditFactor.estimated("0.4×"))
        assertEquals("about 0.4 times the credit", CreditFactor.spoken("~0.4×"))
        assertEquals("2.1 times the credit", CreditFactor.spoken("2.1×"))
    }

    @Test
    fun `the draft is sent in the body, cut to what the computer reads`() {
        assertEquals("""{"draft":"fix the typo"}""", SheprdJson.encodeToString(ChatCreditRequest.serializer(), ChatCreditRequest("fix the typo")))
        assertEquals("short", ChatCredit.draftForRequest("short"))
        val long = "é".repeat(ChatCredit.MAX_DRAFT_BYTES)
        val cut = ChatCredit.draftForRequest(long)
        assertEquals(ChatCredit.MAX_DRAFT_BYTES, cut.toByteArray(Charsets.UTF_8).size)
        // A four-byte character is never split.
        val emoji = "a" + "😀".repeat(ChatCredit.MAX_DRAFT_BYTES / 4)
        val emojiCut = ChatCredit.draftForRequest(emoji)
        assertTrue(emojiCut.toByteArray(Charsets.UTF_8).size <= ChatCredit.MAX_DRAFT_BYTES)
        assertFalse(Character.isHighSurrogate(emojiCut.last()))
    }

    @Test
    fun `the trigger changes with the model, the thinking level, and the turn`() {
        fun transcript(model: String, effort: String, status: TranscriptStatus) = Transcript(
            agent = "Claude",
            status = status,
            options = listOf(
                ConfigOption("model", "Model", OptionCategory.MODEL, kind = OptionKind.Select(listOf(Choice("opus", "Opus"), Choice("sonnet", "Sonnet")), model)),
                ConfigOption("effort", "Thinking", OptionCategory.THOUGHT_LEVEL, kind = OptionKind.Select(listOf(Choice("low", "Low"), Choice("max", "Max")), effort)),
                ConfigOption("mode", "Mode", OptionCategory.MODE, kind = OptionKind.Select(listOf(Choice("a", "A"), Choice("b", "B")), "a")),
            ),
        )
        val base = ChatCreditTrigger.of(transcript("opus", "low", TranscriptStatus.Idle))
        assertEquals(mapOf("model" to "opus", "effort" to "low"), base.settings)
        assertEquals(base, ChatCreditTrigger.of(transcript("opus", "low", TranscriptStatus.Idle)))
        assertNotEquals(base, ChatCreditTrigger.of(transcript("sonnet", "low", TranscriptStatus.Idle)))
        assertNotEquals(base, ChatCreditTrigger.of(transcript("opus", "max", TranscriptStatus.Idle)))
        assertNotEquals(base, ChatCreditTrigger.of(transcript("opus", "low", TranscriptStatus.Working)))
    }

    @Test
    fun `the demo shows a suggestion only while something is typed`() {
        assertNull(DemoChatCredit.forDraft("  ").suggestion)
        assertEquals("Sonnet", DemoChatCredit.forDraft("rename a variable").suggestion?.name)
    }
}
