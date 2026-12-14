package org.sheprd.model

import kotlinx.serialization.encodeToString
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WorkspaceBackendTests {
    @Test
    fun backendSegmentsFollowTheDestinationInDisplayOrder() {
        val options = NewOptions(backends = listOf("tmux", "herdr-core", "future", "herdr", "tmux", "t3code"))
        assertEquals(
            listOf(WorktreeBackend.CORE, WorktreeBackend.T3, WorktreeBackend.TMUX),
            options.offeredBackends,
        )
        assertEquals(WorktreeBackend.CORE, options.backend(null))
        assertEquals(listOf("Herdr", "T3 Code", "tmux"), options.offeredBackends.map { it.label })
        assertEquals(WorktreeBackend.CORE, options.backend("herdr"))
        val legacy = NewOptions(backends = listOf("tmux", "herdr"))
        assertEquals(listOf(WorktreeBackend.HERDR, WorktreeBackend.TMUX), legacy.offeredBackends)
        assertEquals(WorktreeBackend.HERDR, legacy.backend("herdr-core"))
        assertEquals("Herdr", legacy.backend(null)?.label)
        val other = NewOptions(backends = listOf("tmux", "t3code"))
        assertEquals(listOf(WorktreeBackend.T3, WorktreeBackend.TMUX), other.offeredBackends)
        assertEquals(WorktreeBackend.T3, other.backend("herdr"))
        assertNull(NewOptions(backends = listOf("future")).backend(null))
    }

    @Test
    fun lastAvailableThenCoreThenFirstSupported() {
        val options = NewOptions(backends = listOf("future", "herdr", "herdr-core", "tmux", "t3code"))
        assertNull(NewOptions().backend("tmux"))
        assertEquals(WorktreeBackend.CORE, options.backend(null))
        assertEquals(WorktreeBackend.CORE, options.backend("other"))
        assertEquals(WorktreeBackend.TMUX, options.backend("tmux"))
        assertEquals(WorktreeBackend.T3, options.backend("t3code"))
        assertEquals(WorktreeBackend.HERDR, NewOptions(backends = listOf("herdr")).backend("tmux"))
    }

    @Test
    fun proposedBranchesMatchTheDesktop() {
        assertEquals("worktree/able-acorn-0000", NewWorkspaceRequest.proposedBranch(0))
        assertEquals("worktree/agile-arch-0009", NewWorkspaceRequest.proposedBranch(0x0081_0009))
        assertEquals("worktree/wise-zebra-ffff", NewWorkspaceRequest.proposedBranch(-1))
        val branches = (0L until 128 * 128L).map { pair ->
            NewWorkspaceRequest.proposedBranch((pair shl 16) or 0xcafeL)
        }
        assertTrue(branches.all { it.endsWith("-cafe") })
        assertEquals(128 * 128, branches.toSet().size)
    }

    @Test
    fun defaultProposalsVaryTheAdjective() {
        // Milliseconds multiplied by 1000 used to select only "brave".
        val adjectives = List(32) { NewWorkspaceRequest.proposedBranch().substringBefore('-') }
        assertTrue(adjectives.toSet().size > 1)
    }

    @Test
    fun typingKeepsBranchCaseAndNamespace() {
        assertEquals("Fix/ui-login", NewWorkspaceRequest.branchText("/Fix//.ui login"))
        assertEquals(200, NewWorkspaceRequest.branchText("a".repeat(210)).length)
    }

    @Test
    fun terminalPromptWaitComesAfterCheckoutAndLeavesTimeToPollTheResult() {
        val request = NewWorkspaceRequest(cwd = "/a", agent = "codex", prompt = "hello")
        assertEquals(90_000L, request.shareCreationTimeoutMs)
        val terminal = request.copy(opens = "shell", backend = "herdr-core", terminal = "claude")
        assertEquals(210_000L, terminal.shareCreationTimeoutMs)
        assertEquals(90_000L, terminal.copy(prompt = " ").shareCreationTimeoutMs)
    }

    @Test
    fun shareTerminalsOnlyAcceptHerdr2Text() {
        val options = NewOptions(terminals = listOf("codex", "claude"))
        assertEquals(options.terminals, options.shareTerminals(WorktreeBackend.CORE, false))
        assertEquals(emptyList<String>(), options.shareTerminals(WorktreeBackend.CORE, true))
        for (backend in listOf(null, WorktreeBackend.HERDR, WorktreeBackend.TMUX, WorktreeBackend.T3)) {
            assertEquals(emptyList<String>(), options.shareTerminals(backend, false))
        }
    }

    @Test
    fun shareRemembersSentBackendAndPreservesPreferenceOnOlderHosts() {
        val request = NewWorkspaceRequest(cwd = "/a", branch = "fix", agent = "codex", prompt = "hello",
            opens = "shell", backend = "herdr-core", terminal = "claude")
        fun made(req: NewWorkspaceRequest) =
            RecentWorkspace.fromRequest("device", req, null, RecentWorkspace.START_NEW_BRANCH, "tmux").workspace
        assertEquals("herdr-core", made(request).backend)
        assertEquals("claude", made(request).terminal)
        assertEquals("shell", made(request).opens)
        assertEquals("tmux", made(request.copy(backend = null, terminal = null, opens = null)).backend)
        assertEquals(false, NewWorkspaceRequest.plausibleBranch("feature.lock"))
    }

    @Test
    fun wireAndPreferencesRoundTrip() {
        val request = NewWorkspaceRequest(cwd = "/a", branch = "fix", agent = "codex", opens = "shell",
            backend = "herdr-core", base = "a".repeat(40), terminal = "claude")
        assertEquals(request, SheprdJson.decodeFromString<NewWorkspaceRequest>(SheprdJson.encodeToString(request)))
        val made = RecentWorkspace(folder = "/a", backend = "tmux", terminal = "codex")
        assertEquals(made, SheprdJson.decodeFromString<RecentWorkspace>(SheprdJson.encodeToString(made)))
    }
}
