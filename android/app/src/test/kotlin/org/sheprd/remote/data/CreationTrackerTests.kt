package org.sheprd.remote.data

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.ChatStart
import org.sheprd.model.CreationAccepted
import org.sheprd.model.CreationStatus
import org.sheprd.model.Created
import org.sheprd.model.Find
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.model.PaneKey
import org.sheprd.remote.net.RemoteStatusException
import org.sheprd.remote.ui.chat.ChatDrafts
import org.sheprd.remote.ui.chat.restoreFirstPrompt

@OptIn(ExperimentalCoroutinesApi::class)
class CreationTrackerTests {
    private val request = NewWorkspaceRequest(cwd = "/Users/me/code/relay", branch = "fix/relay", agent = "claude")

    private fun TestScope.tracker(
        accept: () -> CreationAccepted = { CreationAccepted("c1", "checking_out") },
        statuses: ArrayDeque<() -> CreationStatus>,
    ) = CreationTracker(
        scope = backgroundScope,
        begin = { _, _ -> accept() },
        poll = { _, _ -> statuses.removeFirst()() },
        pollMs = 500L,
        maxMisses = 2,
        readyForMs = 1_000L,
        now = { testScheduler.currentTime },
    )

    @Test fun rejectedSettingsRestoreTheFirstPromptWithoutRetryingCreation() = runTest {
        val asked = request.copy(start = ChatStart(model = "alpha"), prompt = "Keep this draft")
        val made = Created(workspace = "w", pane = "chat", prompted = false, started = false)
        val key = PaneKey("mac", "chat")
        for (background in listOf(true, false)) {
            var posts = 0
            val tracker = tracker(
                accept = { posts++; CreationAccepted("c1", "starting_chat") },
                statuses = ArrayDeque(listOf({ CreationStatus("done", created = made) })),
            )
            if (background) {
                tracker.start("mac", asked, origin = null)
                tracker.closeNotice(tracker.items.value.single().id)
                advanceTimeBy(501)
            } else {
                tracker.made("mac", asked, "HOME", made)
            }
            val item = tracker.items.value.single()
            assertEquals(CreationOutcome.Ready(made), item.outcome)
            val message = tracker.restoreFirstPrompt(item, made).orEmpty()
            assertTrue(message.contains("settings"))
            assertTrue(message.contains("draft"))
            tracker.retry(item.id, "HOME")
            runCurrent()
            assertEquals(if (background) 1 else 0, posts)
            tracker.dismiss(item.id)
            assertEquals(asked.prompt, ChatDrafts[key].text)
            ChatDrafts.clear(key)
        }
    }

    @Test fun aMissingOrOccupiedPaneKeepsTheUnsentPromptForCopying() = runTest {
        val asked = request.copy(start = ChatStart(autoAccept = true), prompt = "Recover this")
        val key = PaneKey("mac", "occupied")
        ChatDrafts.update(key) { it.copy(text = "Already typing") }
        for (pane in listOf(null, "occupied")) {
            val tracker = tracker(statuses = ArrayDeque())
            val created = Created(workspace = "w", pane = pane, started = false)
            tracker.made("mac", asked, null, created)
            val item = tracker.items.value.single()
            assertEquals(null, tracker.restoreFirstPrompt(item, created))
            tracker.dismiss(item.id)
            val unsent = tracker.unsent.value.single()
            assertEquals(asked.prompt, unsent.text)
            assertTrue(unsent.warning.orEmpty().contains("settings"))
            assertEquals("Already typing", ChatDrafts[key].text)
        }
        ChatDrafts.clear(key)
    }

    @Test fun warningsAreIndependentOfPromptDelivery() = runTest {
        val tracker = tracker(statuses = ArrayDeque())
        val asked = request.copy(start = ChatStart(autoAccept = true), prompt = "Already sent")
        val created = Created(pane = "sent", prompted = true)
        tracker.made("mac", asked, null, created)
        val item = tracker.items.value.single()
        assertTrue(tracker.restoreFirstPrompt(item, created).orEmpty().contains("confirm"))
        assertEquals(null, tracker.restoreFirstPrompt(item, created.copy(started = true)))
        assertTrue(ChatDrafts[PaneKey("mac", "sent")].isEmpty)
        assertTrue(tracker.unsent.value.isEmpty())
        assertTrue(tracker.restoreFirstPrompt(item.copy(request = asked.copy(prompt = "")),
            created.copy(started = false, prompted = false)).orEmpty().contains("settings"))
    }

    @Test fun hiddenIssueStillRecoversThePromptWithoutOpening() = runTest {
        val issue = NewWorkspaceRequest.IssueTask("luma/atlas", 42, "0".repeat(32))
        val edited = request.copy(task = issue, prompt = "Edited prompt")
        for (pane in listOf(null, "chat")) {
            val made = Created(workspace = "w", pane = pane, prompted = false)
            val tracker = tracker(statuses = ArrayDeque(listOf(
                { error("offline") },
                { CreationStatus("done", created = made) },
            )))
            tracker.start("mac", edited, origin = "issue")
            advanceTimeBy(501)
            val waiting = tracker.items.value.single()
            assertTrue(waiting.waiting)
            tracker.closeNotice(waiting.id)
            advanceTimeBy(500)
            val item = tracker.items.value.single()
            assertTrue(item.hidden)
            assertFalse(item.shouldOpen("issue", false))
            assertEquals(CreationOutcome.Ready(made), item.outcome)
            if (pane == null) {
                assertEquals(edited.prompt, tracker.unsent.value.single().text)
            } else {
                assertTrue(tracker.unsent.value.isEmpty())
                assertEquals(edited.prompt, item.request.prompt)
            }
        }
    }

    @Test fun hiddenIssueStopsTrackingOnFailureOrForget() = runTest {
        val issue = NewWorkspaceRequest.IssueTask("luma/atlas", 42, "0".repeat(32))
        val statuses = ArrayDeque(listOf({ CreationStatus("failed") }))
        val tracker = tracker(statuses = statuses)
        for (device in listOf("failed", "forgotten")) {
            tracker.start(device, request.copy(task = issue), origin = "issue")
            tracker.closeNotice(tracker.items.value.last().id)
        }
        tracker.forget("forgotten")
        advanceTimeBy(501)
        assertTrue(tracker.items.value.isEmpty())
        assertTrue(tracker.unsent.value.isEmpty())
    }

    @Test fun unsentIssuePromptOutlivesWorkspaceToastWithoutPane() = runTest {
        val issue = NewWorkspaceRequest.IssueTask("luma/atlas", 42, "0".repeat(32))
        val edited = request.copy(prompt = "Edited\nprompt")
        val made = Created(workspace = "w", pane = null, prompted = false)
        val tracker = tracker(statuses = ArrayDeque(listOf({ CreationStatus("done", created = made) })))
        tracker.start("mac", edited.copy(task = issue), origin = null)
        advanceTimeBy(501)
        tracker.dismiss(tracker.items.value.single().id)
        tracker.made("other", edited, null, made, issue)
        tracker.made("other", edited, null, made.copy(prompted = true), issue)
        tracker.made("other", edited, null, made.copy(pane = "chat"), issue)
        tracker.made("other", edited, null, made)
        tracker.made("finder", edited.copy(find = Find("places")), null, made)
        tracker.made("terminal", edited.copy(opens = "shell"), null, made)
        assertEquals(listOf("mac", "other", "other"), tracker.unsent.value.map { it.device })
        tracker.forget("other")
        assertEquals(edited.prompt, tracker.unsent.value.single().text)
        tracker.dismissPrompt(tracker.unsent.value.single().id)
        assertTrue(tracker.unsent.value.isEmpty())
    }

    @Test
    fun `older host keeps the issue link on the phone only`() = runTest {
        val issue = NewWorkspaceRequest.IssueTask("luma/atlas", 42, "0".repeat(32))
        val tracker = tracker(statuses = ArrayDeque())
        assertTrue(tracker.start("mac", request, origin = null, issue = issue))
        val item = tracker.items.value.single()
        assertEquals(null, item.request.task)
        assertEquals(issue, item.issue)
        assertEquals("c1", item.remote)
    }

    @Test
    fun `lost issue acknowledgement follows the client id without posting twice`() = runTest {
        val task = NewWorkspaceRequest.IssueTask("luma/atlas", 42, "0".repeat(32))
        var posts = 0
        val tracker = tracker(
            accept = {
                posts++
                throw java.io.IOException("lost acknowledgement")
            },
            statuses = ArrayDeque(listOf(
                { throw RemoteStatusException(404, "not registered yet") },
                { CreationStatus("done", created = Created(workspace = "w", pane = "p")) },
            )),
        )
        assertTrue(tracker.start("mac", request.copy(task = task), origin = null))
        assertEquals(task.creationId, tracker.items.value.single().remote)
        advanceTimeBy(501L)
        assertTrue(tracker.items.value.single().waiting)
        assertEquals(null, tracker.items.value.single().outcome)
        advanceTimeBy(500L)
        assertTrue(tracker.items.value.single().outcome is CreationOutcome.Ready)
        assertEquals(task, tracker.items.value.single().issue)
        assertFalse(tracker.items.value.single().shouldOpen("HOME", sheetShown = false))
        assertEquals(1, posts)
    }

    @Test fun missingIssueStatusIsFinalAfterRegistrationOrTheGracePeriod() = runTest {
        val task = NewWorkspaceRequest.IssueTask("luma/atlas", 42, "0".repeat(32))
        for (seen in listOf(false, true)) {
            var polls = 0
            val tracker = CreationTracker(
                scope = backgroundScope,
                begin = { _, _ -> throw RemoteStatusException(503, "lost") },
                poll = { _, id ->
                    assertEquals(task.creationId, id)
                    polls++
                    if (seen && polls == 1) CreationStatus("checking_out")
                    else throw RemoteStatusException(404, "gone")
                },
            )
            tracker.start("mac", request.copy(task = task), origin = null)
            advanceTimeBy(61_000)
            assertEquals(if (seen) 2 else 121, polls)
            assertFalse((tracker.items.value.single().outcome as CreationOutcome.Failed).retryable)
        }
    }

    @Test
    fun `accepted creation follows each step until ready`() = runTest {
        val statuses = ArrayDeque<() -> CreationStatus>(
            listOf(
                { CreationStatus("starting_chat") },
                { CreationStatus("done", created = Created(workspace = "w1", pane = "p1", prompted = true)) },
            ),
        )
        val tracker = tracker(statuses = statuses)
        assertTrue(tracker.start("mac", request, origin = "HOME:null"))
        val first = tracker.items.value.single()
        assertEquals("fix/relay", first.name)
        assertEquals("checking_out", first.step)
        assertEquals("Git is checking out files", CreationTracker.describe(first))

        advanceTimeBy(501L)
        assertEquals("starting_chat", tracker.items.value.single().step)
        advanceTimeBy(500L)
        val ready = tracker.items.value.single().outcome as CreationOutcome.Ready
        assertEquals("p1", ready.created.pane)
        assertFalse(tracker.items.value.single().offered)
    }

    @Test
    fun `background stays manual through retry even on the same screen`() = runTest {
        val created = Created(workspace = "w", pane = "p")
        val statuses = ArrayDeque<() -> CreationStatus>(
            listOf({ CreationStatus("failed", error = "busy") }, { CreationStatus("done", created = created) }),
        )
        val tracker = tracker(statuses = statuses)
        var remembered = false
        tracker.start("mac", request, origin = null) { remembered = true }
        advanceTimeBy(501L)
        tracker.retry(tracker.items.value.single().id, "HOME")
        advanceTimeBy(501L)
        val ready = tracker.items.value.single()
        assertTrue(remembered)
        assertEquals(CreationOutcome.Ready(created), ready.outcome)
        assertFalse(ready.shouldOpen("HOME", sheetShown = false))
        tracker.offer(ready.id, created)
        advanceTimeBy(1_001L)
        assertTrue(tracker.items.value.isEmpty())
    }

    @Test
    fun `an older computer can offer a background workspace before its pane is ready`() = runTest {
        val tracker = tracker(statuses = ArrayDeque())
        val created = Created(workspace = "w")
        tracker.made("mac", request, origin = null, created = created)
        val item = tracker.items.value.single()
        assertEquals(CreationOutcome.Ready(created), item.outcome)
        assertFalse(item.shouldOpen("", sheetShown = false))
    }

    @Test
    fun `choices are remembered only once the workspace is made`() = runTest {
        var made = 0
        val statuses = ArrayDeque<() -> CreationStatus>(
            listOf(
                { CreationStatus("checking_out") },
                { CreationStatus("done", created = Created(pane = "p1")) },
            ),
        )
        val tracker = tracker(statuses = statuses)
        tracker.start("mac", request, origin = "x", onMade = { made += 1 })
        advanceTimeBy(501L)
        assertEquals(0, made)
        advanceTimeBy(500L)
        assertEquals(1, made)
    }

    @Test
    fun `forgetting a computer stops following its creations`() = runTest {
        var polls = 0
        val tracker = CreationTracker(
            scope = backgroundScope,
            begin = { _, _ -> CreationAccepted("c1", "checking_out") },
            poll = { _, _ -> polls += 1; error("Unknown computer") },
            now = { testScheduler.currentTime },
        )
        tracker.start("mac", request, origin = "x")
        tracker.start("other", request, origin = "x")
        advanceTimeBy(501L)
        tracker.forget("mac")
        assertEquals(listOf("other"), tracker.items.value.map { it.device })
        val before = polls
        advanceTimeBy(501L)
        assertEquals(before + 1, polls)
    }

    @Test
    fun `offered workspace leaves after a while`() = runTest {
        val statuses = ArrayDeque<() -> CreationStatus>(
            listOf({ CreationStatus("done", created = Created(pane = "p1")) }),
        )
        val tracker = tracker(statuses = statuses)
        tracker.start("mac", request, origin = "x")
        advanceTimeBy(501L)
        val item = tracker.items.value.single()
        tracker.offer(item.id, Created(pane = "p1"))
        assertTrue(tracker.items.value.single().offered)
        advanceTimeBy(1_001L)
        assertTrue(tracker.items.value.isEmpty())
    }

    @Test
    fun `failure reports the computer's reason`() = runTest {
        val statuses = ArrayDeque<() -> CreationStatus>(
            listOf({ CreationStatus("failed", error = "The branch already exists") }),
        )
        val tracker = tracker(statuses = statuses)
        tracker.start("mac", request, origin = "x")
        advanceTimeBy(501L)
        assertEquals(
            CreationOutcome.Failed("The branch already exists"),
            tracker.items.value.single().outcome,
        )
    }

    @Test
    fun `unanswered checks keep following the same job`() = runTest {
        val statuses = ArrayDeque<() -> CreationStatus>(
            listOf(
                { error("offline") },
                { error("offline") },
                { CreationStatus("done", created = Created(pane = "p1")) },
            ),
        )
        val tracker = tracker(statuses = statuses)
        tracker.start("mac", request, origin = "x")
        advanceTimeBy(501L)
        val waiting = tracker.items.value.single()
        assertTrue(waiting.waiting)
        assertEquals("Waiting for the computer", CreationTracker.describe(waiting))
        // Past maxMisses it checks less often, but never gives the job up.
        advanceTimeBy(1_000L)
        assertEquals(null, tracker.items.value.single().outcome)
        advanceTimeBy(5_001L)
        val item = tracker.items.value.single()
        assertFalse(item.waiting)
        assertTrue(item.outcome is CreationOutcome.Ready)
    }

    @Test
    fun `a job the computer lost cannot be retried`() = runTest {
        var starts = 0
        val statuses = ArrayDeque<() -> CreationStatus>(
            listOf({ throw RemoteStatusException(404, "gone") }),
        )
        val tracker = tracker(accept = { starts += 1; CreationAccepted("c1", "checking_out") }, statuses = statuses)
        tracker.start("mac", request, origin = "x")
        advanceTimeBy(501L)
        val item = tracker.items.value.single()
        assertFalse((item.outcome as CreationOutcome.Failed).retryable)
        tracker.retry(item.id, "x")
        runCurrent()
        assertEquals(1, starts)
        assertEquals(item, tracker.items.value.single())
    }

    @Test
    fun `retry asks again after a confirmed failure`() = runTest {
        var starts = 0
        val statuses = ArrayDeque<() -> CreationStatus>(
            listOf({ CreationStatus("failed", error = "busy") }),
        )
        val tracker = tracker(accept = { starts += 1; CreationAccepted("c$starts", "checking_out") }, statuses = statuses)
        tracker.start("mac", request, origin = "x")
        advanceTimeBy(501L)
        tracker.retry(tracker.items.value.single().id, "x")
        runCurrent()
        assertEquals(2, starts)
        assertEquals(null, tracker.items.value.single().outcome)
    }

    @Test
    fun `older computer without background creation falls back`() = runTest {
        val tracker = tracker(accept = { throw RemoteStatusException(404, "not found") }, statuses = ArrayDeque())
        assertFalse(tracker.start("mac", request, origin = "x"))
        runCurrent()
        assertTrue(tracker.items.value.isEmpty())
    }

    @Test
    fun `progress grows with each step`() {
        val base = PendingCreation(
            id = 0, device = "mac", remote = "c1", request = request, name = "relay",
            startedAtMs = 0, origin = "x", step = "checking_out",
        )
        val checkingOut = CreationTracker.fraction(base)
        val startingChat = CreationTracker.fraction(base.copy(step = "starting_chat"))
        assertTrue(checkingOut in 0f..1f)
        assertTrue(startingChat > checkingOut)
        assertTrue(startingChat < 1f)
    }

    @Test
    fun `one made while waited for opens as a followed one`() = runTest {
        val tracker = tracker(statuses = ArrayDeque())
        tracker.made("mac", request, "HOME", Created(pane = "p1"))
        val item = tracker.items.value.single()
        assertEquals(CreationOutcome.Ready(Created(pane = "p1")), item.outcome)
        assertTrue(item.shouldOpen("HOME", sheetShown = false))
        assertFalse(item.shouldOpen("HOME", sheetShown = true))
        assertFalse(item.shouldOpen("WORKSPACES", sheetShown = false))
        assertFalse(item.offered)
    }
}
