package org.sheprd.remote.ui.workspaces

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.sheprd.github.GitHubPullSummary
import org.sheprd.github.PullRequestLists
import org.sheprd.model.Home

class WorkspaceSummaryTests {
    private val url = "https://github.com/team/moonframe/pull/436"
    private val badge = Home.PullRequest(436, url, Home.PullRequest.Tone.READY)
    private val repo = Home.GitHubRepository(owner = "team", name = "moonframe")
    private val current = Home.Workspace(
        "fix", "Updater", cwd = "/fix", session = "dev", github = repo,
        worktree = Home.Worktree("/repo", "Moonframe", true), pullRequest = badge, uncommitted = false,
    )
    private val listed = GitHubPullSummary(owner = "TEAM", repo = "moonframe", number = 436,
        title = "Update beta", url = url, additions = 12, deletions = 3)

    @Test fun cleanTreeStillShowsTheHostedReviewAndItsOwnStats() {
        val lists = PullRequestLists(
            mine = listOf(listed.copy(host = "elsewhere.com"), listed.copy(repo = "elsewhere"))
                .map { it.copy(title = "Wrong PR") },
            reviewRequested = listOf(listed),
        )
        val row = requireNotNull(current.workspacePull(lists))
        assertEquals("Update beta\nReady to merge · +12 −3", row.caption)
        assertEquals(url, row.native?.url)
        assertEquals(badge.tone, row.native?.tone)
        assertEquals("Update beta", row.native?.title)
        assertEquals("Ready to merge", current.copy(github = null).workspacePull(null)?.caption)
        assertNull(current.copy(pullRequest = null).workspacePull(lists))
    }

    @Test fun mismatchedRepositoryKeepsBrowserRowWithoutBorrowingNativeData() {
        val lists = PullRequestLists(mine = listOf(listed))
        val row = requireNotNull(current.copy(github = repo.copy(owner = "other")).workspacePull(lists))
        assertNull(row.native)
        assertEquals("Ready to merge", row.caption)
        assertEquals(url, row.badge.url)
        for (bad in listOf("file:///tmp/example", "https://user@host/path", "invalid")) {
            assertNull(current.copy(pullRequest = badge.copy(url = bad)).workspacePull(lists))
        }
    }

    @Test fun localCountNeverClaimsTheBranchIsEmpty() {
        assertEquals("No uncommitted files", changesCaption(0, false))
        assertEquals("1 uncommitted file", changesCaption(1, true))
        assertEquals("2 uncommitted files", changesCaption(2, true))
        assertEquals("Uncommitted changes", changesCaption(null, true))
        assertEquals("Uncommitted files and branch diff", changesCaption(null, null))
    }

    @Test fun localKeysAndRemoteIdentityHaveDifferentScopes() {
        val base = current.copy(id = "base", github = null, cwd = "/repo", worktree = current.worktree!!.copy(linked = false))
        val other = base.copy(id = "other", session = "other")
        val rows = listOf(current, other, base)
        assertEquals(listOf(other, base, current), current.checkouts(rows, local = true))
        assertEquals(base, current.worktreeBase(rows))
        assertNull(current.worktreeBase(listOf(current)))
        assertEquals(emptyList<Home.Workspace>(), current.checkouts(listOf(base, other), local = false))
        val remote = current.copy(id = "remote", github = repo.copy(owner = "TEAM"))
        assertEquals(listOf(base, remote), current.checkouts(listOf(remote, base), local = false))
        assertEquals(emptyList<Home.Workspace>(), current.checkouts(
            listOf(remote.copy(github = repo.copy(host = "elsewhere.com"))), local = false))
    }
}
