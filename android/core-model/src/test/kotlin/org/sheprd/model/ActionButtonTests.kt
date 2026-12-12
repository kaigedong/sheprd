package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ActionButtonTests {
    private val ota = ActionButton("Install with OTA", "https://example.com/ota/abc")
    private val pr = ActionButton("Open the PR", "https://github.com/o/r/pull/1")

    @Test
    fun aButtonLineHoldsItsLabelAndLink() {
        assertEquals(
            ActionButton("Install with OTA", "https://x.test/ota?a=1"),
            ActionButton.fromLine("::button[Install with OTA](https://x.test/ota?a=1)"),
        )
        assertEquals(
            ActionButton("Open", "sheprd://chat/p1"),
            ActionButton.fromLine("   ::button[ Open ]( sheprd://chat/p1 )  "),
        )
        // The label limit counts characters, not UTF-16 units.
        val emoji = "🚀".repeat(ActionButton.MAX_LABEL_CHARS)
        assertEquals(emoji, ActionButton.fromLine("::button[$emoji](https://x.test)")?.label)
    }

    @Test
    fun anExpiringButtonNamesWhenItsLinkStops() {
        val button = ActionButton.fromLine("::button[Install](https://x.test/ota){expires=2026-12-11T18:42:05Z}")
        assertEquals(ActionButton("Install", "https://x.test/ota", 1_797_014_525L), button)
        assertFalse(button!!.expired(1_797_014_524L))
        assertTrue(button.expired(1_797_014_525L))
        assertEquals(951_782_400L, ActionButton.utc("2000-02-29T00:00:00Z"))
        assertFalse(ActionButton.fromLine("::button[Open](https://x.test)")!!.expired(Long.MAX_VALUE))
        assertEquals(
            "Ready: Install now",
            ActionButton.labelsIn("Ready: ::button[Install](https://x.test){expires=2026-12-11T18:42:05Z} now"),
        )
    }

    @Test
    fun aMalformedExpiryIsNotAButton() {
        for (line in listOf(
            "::button[Open](https://x.test){expires=2026-12-11T18:42:05}",
            "::button[Open](https://x.test){expires=2026-12-11 18:42:05Z}",
            "::button[Open](https://x.test){expires=2026-02-30T00:00:00Z}",
            "::button[Open](https://x.test){expires=2026-13-01T00:00:00Z}",
            "::button[Open](https://x.test){expires=1969-12-31T23:59:59Z}",
            "::button[Open](https://x.test){expires=+026-12-11T18:42:05Z}",
            "::button[Open](https://x.test){until=2026-12-11T18:42:05Z}",
            "::button[Open](https://x.test) {expires=2026-12-11T18:42:05Z}",
        )) {
            assertNull(line, ActionButton.fromLine(line))
        }
    }

    @Test
    fun anythingElseIsNotOne() {
        val longLabel = "::button[${"a".repeat(ActionButton.MAX_LABEL_CHARS + 1)}](https://x.test)"
        val longUrl = "::button[Open](https://x.test/${"a".repeat(ActionButton.MAX_URL_BYTES)})"
        for (line in listOf(
            "::button",
            "::button[]()",
            "::button[Open]()",
            "::button[](https://x.test)",
            "::button[Open](https://x.test) and more",
            "::button[Open](https://x.test/a b)",
            "::button[Open](https://x.test/(a))",
            "::button[Op]en](https://x.test)",
            "::button[Op\u0007en](https://x.test)",
            "    ::button[Open](https://x.test)",
            "\t::button[Open](https://x.test)",
            "Tap ::button[Open](https://x.test)",
            longLabel,
            longUrl,
        )) {
            assertNull(line, ActionButton.fromLine(line))
        }
    }

    @Test
    fun consecutiveButtonsMakeOneRowAfterTheText() {
        val message = AgentMessage.parse(
            "The Android build is ready.\n::button[Install with OTA](https://example.com/ota/abc)\n\n" +
                "::button[Open the PR](https://github.com/o/r/pull/1)\n",
        )
        assertEquals(2, message.parts.size)
        assertTrue(message.parts[0] is AgentMessage.Part.Markdown)
        assertEquals(AgentMessage.Part.Buttons(listOf(ota, pr)), message.parts[1])
    }

    @Test
    fun contentBetweenButtonsStartsANewRow() {
        val message = AgentMessage.parse(
            "::button[Install with OTA](https://example.com/ota/abc)\nOr review first:\n" +
                "::button[Open the PR](https://github.com/o/r/pull/1)",
        )
        assertEquals(
            listOf(
                AgentMessage.Part.Buttons(listOf(ota)),
                AgentMessage.Part.Markdown(listOf(MarkdownBlock.Paragraph("Or review first:"))),
                AgentMessage.Part.Buttons(listOf(pr)),
            ),
            message.parts,
        )
        val cue = AgentMessage.parse("::button[A](https://a.test)\n::cue done\n::button[B](https://b.test)")
        assertEquals(3, cue.parts.size)
    }

    @Test
    fun buttonsInCodeFencesStayCode() {
        val line = "::button[Open](https://x.test)"
        val message = AgentMessage.parse("```\n$line\n```")
        assertEquals(listOf(AgentMessage.Part.Markdown(listOf(MarkdownBlock.Code(null, line)))), message.parts)
        val after = AgentMessage.parse("~~~\n$line\n~~~\n$line")
        assertEquals(AgentMessage.Part.Buttons(listOf(ActionButton("Open", "https://x.test"))), after.parts.last())
    }

    @Test
    fun buttonsPastTheCapShowAsLinks() {
        val lines = (1..ActionButton.MAX_BUTTONS + 2).map { "::button[B$it](https://x.test/$it)" }
        val message = AgentMessage.parse(lines.joinToString("\n"))
        val row = message.parts[0] as AgentMessage.Part.Buttons
        assertEquals(ActionButton.MAX_BUTTONS, row.buttons.size)
        assertEquals(
            AgentMessage.Part.Markdown(listOf(MarkdownBlock.Paragraph("[B9](https://x.test/9)\n[B10](https://x.test/10)"))),
            message.parts[1],
        )
    }

    @Test
    fun aLinkTheChatWouldNotOpenShowsAsProse() {
        for (url in listOf("javascript:alert`1`", "intent://x#Intent;end", "file:///etc/hosts", "sheprd://settings/p1", "x.test")) {
            val message = AgentMessage.parse("::button[Open]($url)")
            assertEquals(
                url,
                listOf(AgentMessage.Part.Markdown(listOf(MarkdownBlock.Paragraph("[Open]($url)")))),
                message.parts,
            )
        }
        // A refused one is prose between rows and takes no place under the cap.
        val refused = (1..ActionButton.MAX_BUTTONS).joinToString("\n") { "::button[Bad](file:///$it)" }
        val message = AgentMessage.parse("$refused\n" + (1..ActionButton.MAX_BUTTONS).joinToString("\n") { "::button[B$it](https://x.test)" })
        assertEquals(ActionButton.MAX_BUTTONS, (message.parts.last() as AgentMessage.Part.Buttons).buttons.size)
        // A file shared from the computer opens its sheet, as in prose.
        val shared = "sheprd://file/0123abcd-0123-4567-89ab-0123456789ab-app.apk"
        assertEquals(
            listOf(AgentMessage.Part.Buttons(listOf(ActionButton("Install", shared)))),
            AgentMessage.parse("::button[Install]($shared)").parts,
        )
    }

    @Test
    fun replyLinksOpenOnlyWebSharedFilesAndScreens() {
        assertTrue(ReplyLink.isWeb("https://x.test"))
        assertTrue(ReplyLink.isWeb("HTTP://x.test"))
        assertFalse(ReplyLink.isWeb("javascript:alert(1)"))
        assertFalse(ReplyLink.isWeb("httpx://x.test"))
        assertFalse(ReplyLink.isWeb("//x.test"))
        assertFalse(ReplyLink.opens("intent://x#Intent;end"))
        assertFalse(ReplyLink.opens("sheprd://file/not-a-share"))
        assertTrue(ReplyLink.opens("sheprd://chat/core:t7"))
        assertFalse(ReplyLink.opens("sheprd://new-workspace"))
    }

    @Test
    fun aBubbleShowsItsButtonsAsLinks() {
        val message = AgentMessage.parse(":::gentle\nShipped.\n::button[Open](https://x.test)\n:::")
        assertEquals(
            listOf(
                AgentMessage.Part.Bubble(
                    BubbleEffect.GENTLE,
                    listOf(MarkdownBlock.Paragraph("Shipped.\n[Open](https://x.test)")),
                ),
            ),
            message.parts,
        )
    }

    @Test
    fun rowLinesShowTheLabel() {
        assertEquals(
            "The build is ready. Install with OTA Open the PR",
            AgentMessage.rowLine(
                "The build is ready.\n::button[Install with OTA](https://example.com/ota/abc)\n" +
                    "::button[Open the PR](https://github.com/o/r/pull/1)",
            ),
        )
        // The daemon's excerpt may already be flattened to one line.
        assertEquals(
            "Ready. Install with OTA",
            AgentMessage.rowLine("Ready. ::button[Install with OTA](https://example.com/ota/abc)"),
        )
    }
}
