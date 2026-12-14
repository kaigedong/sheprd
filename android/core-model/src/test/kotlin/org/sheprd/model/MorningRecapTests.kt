package org.sheprd.model

import kotlinx.serialization.encodeToString
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.Home.PullRequest.Tone

class MorningRecapTests {
    private val ready = Home.PullRequest(1, "https://github.com/org/repo/pull/1", Tone.READY)
    private val changed = requireNotNull(MorningRecap.item(ready.copy(tone = Tone.ATTENTION), null))
    private val initial = requireNotNull(MorningRecap.item(ready, null))

    @Test fun onlyChangedActionableBadgesAfterFourHours() {
        val items = listOf(changed)
        val away = MorningRecap().leave(10, listOf(initial))
        assertTrue(MorningRecap().resume(15000).changes(items, 15000).isEmpty())
        assertTrue(away.resume(14409).changes(items, 15000).isEmpty())
        val restored = SheprdJson.decodeFromString<MorningRecap>(SheprdJson.encodeToString(away))
        val back = restored.resume(14410)
        assertEquals(items, back.changes(listOf(initial, changed, changed), 14410))
        assertTrue(back.changes(items + changed.copy(desktopSeen = 1000), 14410).isEmpty())
        assertTrue(back.changes(items, 16000).isEmpty())
        assertEquals(items, back.collect(items, 14410).present().changes(items, 16000))
        assertNull(MorningRecap.item(ready.copy(tone = Tone.MERGED), null))
        assertNull(MorningRecap.item(ready.copy(number = 2), null))
    }

    @Test fun reconnectsAccumulateEvenWhenHomeIsHidden() {
        fun badge(n: Long) = requireNotNull(MorningRecap.item(
            ready.copy(number = n, url = "https://github.com/org/repo/pull/$n"), null,
        ))
        val second = badge(2)
        val all = listOf(changed, second, badge(3))
        for (appeared in listOf(false, true)) {
            var recap = MorningRecap().leave(1, emptyList()).resume(15000).collect(listOf(changed), 15000)
            if (appeared) recap = recap.present()
            recap = recap.collect(listOf(second), 15120)
            assertEquals(all.take(2), recap.changes(all.take(2), 15120))
            recap = recap.collect(all, 15121)
            val restored = SheprdJson.decodeFromString<MorningRecap>(SheprdJson.encodeToString(recap))
            assertEquals(all.take(2), restored.changes(all, 15121))
            assertEquals(appeared, restored.animated)
        }
    }

    @Test fun snoozeKeepsComputersThatReconnectBeforeTheDeadline() {
        val second = requireNotNull(MorningRecap.item(
            ready.copy(number = 2, url = "https://github.com/org/repo/pull/2"), null,
        ))
        val items = listOf(changed, second)
        val hidden = MorningRecap().leave(1, emptyList()).resume(15000)
            .collect(listOf(changed), 15000).present(opened = true).later(15000)
            .collect(listOf(second), 15060)
        assertTrue(hidden.changes(items, 15060).isEmpty())
        assertEquals(items, hidden.resume(29400).changes(items, 29400))
    }

    @Test fun shortReturnsAndSnoozeDoNotReplayEarly() {
        val items = listOf(changed)
        val back = MorningRecap().leave(1, emptyList()).resume(15000).collect(items, 15000).present()
        val brief = back.leave(15000, items).resume(15001)
        assertTrue(brief.animated)
        val later = brief.present(opened = true).later(15001).leave(15001, items)
        assertTrue(later.resume(29400).changes(items, 29400).isEmpty())
        val due = later.resume(29401)
        assertEquals(items, due.changes(items, 29401))
        assertFalse(due.seen || due.animated)
    }
}
