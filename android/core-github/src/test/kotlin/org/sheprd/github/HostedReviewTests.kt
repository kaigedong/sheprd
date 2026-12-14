package org.sheprd.github

import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.jsonObject
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import okio.Buffer
import org.junit.Assert.*
import org.junit.Test
import org.sheprd.github.ReviewAction.*
import org.sheprd.model.Home
import org.sheprd.model.SheprdJson
import java.io.IOException

class HostedReviewTests {
    private val fixture = checkNotNull(javaClass.getResourceAsStream("/hosted_review.json")).bufferedReader().use { it.readText() }
    private val target = GitHubPullSummary(owner = "lumen", repo = "hourglass", number = 84, title = "Timer",
        url = "https://github.com/lumen/hourglass/pull/84")
    private fun snapshot(json: String = fixture) = HostedReview(target, SheprdJson.parseToJsonElement(json).jsonObject)

    @Test fun checksAndPermissions() {
        val review = snapshot()
        assertTrue(review.fork)
        assertEquals(12345678901L, review.checks.single().job)
        assertEquals(2, review.threads.single().comments.size)
        assertEquals(listOf(MergeMethod.SQUASH, MergeMethod.MERGE), review.methods)
        assertFalse(review.permits(Merge(MergeMethod.REBASE), review))
        val actions = listOf(Resolve("TH1", true), Reply("TH1", "Text"), Viewed("clock.ts", true),
            Rerun(512), Publish(Verdict.APPROVE, "", emptyList()), Merge(MergeMethod.SQUASH),
            Edit("Updated", "Body"), Reviewer("kim", true), Draft(true), Close(true))
        for (action in actions) {
            assertTrue(review.permits(action, review))
            for ((key, value) in listOf("U1" to "U2", "P1" to "P2", "b713e8a" to "1234567", "main" to "release")) {
                assertFalse(snapshot(fixture.replace(key, value)).permits(action, review))
            }
        }
        val fork = snapshot(fixture.replace("WRITE", "READ"))
        assertFalse(fork.permits(Rerun(512), fork))
        val author = snapshot(fixture.replace("\"viewerDidAuthor\": false", "\"viewerDidAuthor\": true"))
        assertFalse(author.permits(Publish(Verdict.APPROVE, "", emptyList()), author))
        assertFalse(snapshot(fixture.replace("Clamp timer values", "Edited")).permits(Edit("New", ""), review))
    }

    @Test fun pendingReviewBlocksRepliesPublicationAndMerge() {
        val review = snapshot(fixture.replace("\"totalCount\": 0", "\"totalCount\": 1").replace("SUBMITTED", "PENDING"))
        assertEquals("PENDING", review.threads.single().comments.first().reviewState)
        assertFalse(review.permits(Reply("TH1", "Text"), review))
        assertFalse(review.permits(Publish(Verdict.APPROVE, "", emptyList()), review))
        assertFalse(review.permits(Merge(MergeMethod.SQUASH), review))
    }

    @Test fun guardsMergeAndReviewRequests() {
        val review = snapshot()
        val input = Buffer()
        review.requestFor(Merge(MergeMethod.SQUASH), "fixture").body!!.writeTo(input)
        val variables = SheprdJson.parseToJsonElement(input.readUtf8()).jsonObject.obj("variables").obj("input")
        assertEquals(review.head, variables.str("expectedHeadOid"))
        assertEquals("SQUASH", variables.str("mergeMethod"))
        val inline = InlineComment("clock.ts", "RIGHT", 42, "Check the edge case")
        val request = review.requestFor(Publish(Verdict.REQUEST_CHANGES, "Clamp", listOf(inline)), "fixture")
        request.body!!.writeTo(input)
        assertEquals("/repos/lumen/hourglass/pulls/84/reviews", request.url.encodedPath)
        val payload = SheprdJson.parseToJsonElement(input.readUtf8()).jsonObject
        assertEquals(review.head, payload.str("commit_id"))
        assertEquals("REQUEST_CHANGES", payload.str("event"))
        assertTrue(payload["comments"].toString().contains("\"line\":42"))
    }

    @Test fun stalePreflightAndLostWrite() = runBlocking {
        var calls = 0
        var response = fixture.replace("b713e8a", "abcdef1")
        val api = HostedReviewApi(OkHttpClient.Builder().addInterceptor { chain ->
            calls++
            if (calls > 2) throw IOException("Lost reply")
            Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1).code(200).message("fixture")
                .body(response.toResponseBody("application/json".toMediaType())).build()
        }.build())
        assertEquals(ReviewOutcome.CHANGED, api.submit(snapshot(), Rerun(512), "fixture"))
        assertEquals(1, calls)
        response = fixture
        assertEquals(ReviewOutcome.UNCERTAIN, api.submit(snapshot(), Reply("TH1", "Hello"), "fixture"))
        assertEquals(3, calls)
    }

    @Test fun confirmedMergeOverlaysStaleListsAndWorkspaceBadges() {
        val merges = ConfirmedMerges().recording(target)
        val other = target.copy(repo = "other")
        val stale = PullRequestLists(listOf(target, other), listOf(target.copy(owner = "Lumen")))
        val updated = merges.apply(stale)
        assertEquals("MERGED", updated.mine.first().state)
        assertEquals(Home.PullRequest.Tone.MERGED, updated.reviewRequested.single().tone)
        assertEquals(other, updated.mine.last())
        assertEquals(updated, merges.apply(stale))
        assertFalse(target.copy(number = 85) in merges)
        val ws = Home.Workspace("w", "Timer", cwd = "/w",
            pullRequest = Home.PullRequest(84, target.url, Home.PullRequest.Tone.READY))
        val home = Home(computer = "Mac", fingerprint = "", connected = true, waiting = 0, workspaces = listOf(ws))
        assertEquals(Home.PullRequest.Tone.MERGED, merges.apply(home).workspaces.single().pullRequest?.tone)
        val review = snapshot()
        assertEquals(MergeMethod.MERGE, review.lastMethod("MERGE"))
        assertNull(review.lastMethod("REBASE"))
        assertNull(review.lastMethod(null))
        assertTrue(review.methodKey.contains(review.viewer))
        assertTrue(review.methodKey.endsWith("github.com/lumen/hourglass"))
    }

    @Test fun workspaceAndLineAnchors() {
        val ws = Home.Workspace("w", "Timer", cwd = "/w",
            pullRequest = Home.PullRequest(84, target.url, Home.PullRequest.Tone.READY))
        assertEquals(target.id, ws.hostedPull()?.id)
        assertNull(ws.copy(github = Home.GitHubRepository(owner = "other", name = target.repo)).hostedPull())
        assertNull(ws.copy(pullRequest = ws.pullRequest!!.copy(number = 85)).hostedPull())
        val lines = parsePatch("@@ -10,2 +40,2 @@\n context\n-old\n+new\n\\ No newline")
        assertEquals(11, lines[2].old)
        assertEquals(41, lines[3].new)
        assertNull(lines[4].old)
        assertNull(lines[4].new)
    }
}
