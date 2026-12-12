package org.sheprd.remote.data

import java.io.IOException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.sheprd.model.ChatCredit
import org.sheprd.model.ChatCreditTrigger
import org.sheprd.model.DemoChatCredit
import org.sheprd.model.TranscriptStatus

@OptIn(ExperimentalCoroutinesApi::class)
class ChatCreditFeedTests {
    private val idle = ChatCreditTrigger(mapOf("model" to "opus"), TranscriptStatus.Idle, answering = false)
    private val working = ChatCreditTrigger(mapOf("model" to "opus"), TranscriptStatus.Working, answering = true)

    private class Fake {
        val asked = ArrayList<String>()
        var answer: Result<ChatCredit?> = Result.success(DemoChatCredit.sample)
        val load: suspend (String) -> Result<ChatCredit?> = { draft ->
            asked += draft
            answer
        }
    }

    @Test
    fun `asks at once on open and on a setting change, and after a pause for the draft`() = runTest {
        val fake = Fake()
        val feed = ChatCreditFeed(fake.load)
        val job = launch { feed.run() }
        feed.offer(idle, "")
        runCurrent()
        assertEquals(listOf(""), fake.asked)
        assertEquals(DemoChatCredit.sample, feed.credit.value)

        feed.offer(idle, "f")
        feed.offer(idle, "fix")
        advanceTimeBy(ChatCreditFeed.DRAFT_PAUSE - 1)
        runCurrent()
        assertEquals(listOf(""), fake.asked)
        advanceTimeBy(2)
        runCurrent()
        assertEquals(listOf("", "fix"), fake.asked)

        feed.offer(idle.copy(settings = mapOf("model" to "sonnet")), "fix")
        runCurrent()
        assertEquals(listOf("", "fix", "fix"), fake.asked)
        job.cancel()
    }

    @Test
    fun `sends no draft while the agent answers, and refreshes now and then`() = runTest {
        val fake = Fake()
        val feed = ChatCreditFeed(fake.load)
        val job = launch { feed.run() }
        feed.offer(working, "half a thought")
        runCurrent()
        assertEquals(listOf(""), fake.asked)
        // Typing while it answers asks nothing more.
        feed.offer(working, "half a thought, more")
        advanceTimeBy(ChatCreditFeed.DRAFT_PAUSE + 1)
        runCurrent()
        assertEquals(listOf(""), fake.asked)
        advanceTimeBy(ChatCreditFeed.REFRESH)
        runCurrent()
        assertEquals(listOf("", ""), fake.asked)
        // The turn ending asks at once, with the draft.
        feed.offer(idle, "half a thought, more")
        runCurrent()
        assertEquals(listOf("", "", "half a thought, more"), fake.asked)
        job.cancel()
    }

    @Test
    fun `a failed read keeps the last good value, and taking the suggestion hides it`() = runTest {
        val fake = Fake()
        val feed = ChatCreditFeed(fake.load)
        val job = launch { feed.run() }
        feed.offer(idle, "")
        runCurrent()
        fake.answer = Result.failure(IOException("404"))
        feed.offer(working, "")
        runCurrent()
        assertEquals(DemoChatCredit.sample, feed.credit.value)
        feed.took()
        assertNull(feed.credit.value?.suggestion)
        fake.answer = Result.success(null)
        feed.offer(idle, "")
        runCurrent()
        assertNull(feed.credit.value)
        job.cancel()
    }
}
