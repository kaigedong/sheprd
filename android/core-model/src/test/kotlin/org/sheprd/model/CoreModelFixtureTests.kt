package org.sheprd.model

import kotlinx.serialization.Serializable
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class CoreModelFixtureTests {
    @Serializable
    data class ReducerFixture(
        val start: Transcript,
        val changes: List<Change>,
        val end: Transcript? = null,
        val error: String? = null,
    )

    private fun v2Fixture(path: String): File {
        val candidates = listOf(
            File("../../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/v2/$path"),
            File("../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/v2/$path"),
            File("ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/v2/$path"),
        )
        return candidates.firstOrNull { it.exists() }
            ?: error("v2 fixture $path not found from ${File(".").absolutePath}")
    }

    @Test
    fun decodesAllV2LiveEventFixtures() {
        val homeEvent = SheprdJson.decodeFromString<LiveEvent>(v2Fixture("home.json").readText())
        assertTrue(homeEvent is LiveEvent.HomeEvent)
        val home = (homeEvent as LiveEvent.HomeEvent).home
        assertEquals("MacBook Pro", home.computer)
        assertEquals(3, home.workspaces.size)
        assertEquals(1, home.waiting)
        assertEquals(2, home.sessionGroups().size)
        assertEquals("new_branch", home.recentWorkspace?.start)
        assertEquals("codex", home.recentWorkspace?.agent)

        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("bye.json").readText()) is LiveEvent.Bye)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("chat_changes.json").readText()) is LiveEvent.ChatChanges)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("chat_connection.json").readText()) is LiveEvent.ChatConnection)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("chat_resumed.json").readText()) is LiveEvent.ChatResumed)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("chat_snapshot.json").readText()) is LiveEvent.ChatSnapshotEvent)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("error.json").readText()) is LiveEvent.ErrorEvent)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("error_term.json").readText()) is LiveEvent.ErrorEvent)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("reload.json").readText()) is LiveEvent.Reload)
        assertTrue(SheprdJson.decodeFromString<LiveEvent>(v2Fixture("term_screen.json").readText()) is LiveEvent.TermScreenEvent)

        val snapshot = SheprdJson.decodeFromString<ChatSnapshot>(v2Fixture("chat.json").readText())
        assertTrue(snapshot.transcript.agent.isNotEmpty())
        val prompt = SheprdJson.decodeFromString<TermPrompt.Answer>(v2Fixture("term_prompt.json").readText())
        assertNotNull(prompt.prompt)
    }

    @Test
    fun reducerMatchesAllRustAcceptanceFixtures() {
        for (name in listOf("entries", "permissions", "session")) {
            val fixture = SheprdJson.decodeFromString<ReducerFixture>(v2Fixture("reducer/$name.json").readText())
            var current = fixture.start
            for (change in fixture.changes) {
                current = current.applyChange(change)
            }
            assertEquals("Fixture $name mismatch", fixture.end, current)
        }
    }

    @Test
    fun reducerMatchesAllRustRejectionFixtures() {
        val rejected = listOf(
            "rejected_duplicate_permission" to ChangeErrorKind.DUPLICATE_PERMISSION,
            "rejected_entry_order" to ChangeErrorKind.ENTRY_ORDER,
            "rejected_no_modes" to ChangeErrorKind.NO_MODES,
            "rejected_not_text" to ChangeErrorKind.NOT_TEXT,
            "rejected_unknown_entry" to ChangeErrorKind.UNKNOWN_ENTRY,
            "rejected_unknown_permission" to ChangeErrorKind.UNKNOWN_PERMISSION,
        )
        for ((name, expectedKind) in rejected) {
            val fixture = SheprdJson.decodeFromString<ReducerFixture>(v2Fixture("reducer/$name.json").readText())
            var current = fixture.start
            val ex = assertThrows(ChangeException::class.java) {
                for (change in fixture.changes) {
                    current = current.applyChange(change)
                }
            }
            assertEquals("Fixture $name wrong error", expectedKind, ex.kind)
        }
    }

    @Test
    fun pairingLinkParsingAndValidation() {
        val fp = "A".repeat(64)
        val link = PairingLink.parse("https://192.168.1.42:7543/pair#t=abcDEF123_-&fp=$fp")
        assertEquals("https://192.168.1.42:7543", link.origin)
        assertEquals("abcDEF123_-", link.token)
        assertEquals(fp, link.fingerprint.hex)

        assertThrows(PairingLink.ParseError.NotHttps::class.java) {
            PairingLink.parse("http://192.168.1.42:7543/pair#t=abc&fp=$fp")
        }
        assertThrows(PairingLink.ParseError.NotThePairingPage::class.java) {
            PairingLink.parse("https://192.168.1.42:7543/other#t=abc&fp=$fp")
        }

        // `/api/ping` formats fingerprints with colons; Fingerprint deserialization must match compact hex.
        val colonSeparated = fp.chunked(2).joinToString(":")
        val decoded = SheprdJson.decodeFromString(Fingerprint.serializer(), "\"$colonSeparated\"")
        assertEquals(link.fingerprint, decoded)
    }

    @Test
    fun agentMessageParsesEffectsSizesAndInteractions() {
        val parsed = AgentMessage.parse(
            """
            ::confetti
            Hello :big[world] and `:big[code]`!
            :::slam
            Build **green**!
            :::
            :::runbook Release steps
            - [x] agent: Run tests
            - [ ] you: Tap YubiKey
            :::
            """.trimIndent(),
        )
        assertEquals(ScreenEffect.CONFETTI, parsed.screen)
        assertEquals(3, parsed.parts.size)
        assertTrue(parsed.parts[1] is AgentMessage.Part.Bubble)
        assertEquals(BubbleEffect.SLAM, (parsed.parts[1] as AgentMessage.Part.Bubble).effect)
        assertEquals(1, parsed.interactions.size)
        val runbook = parsed.interactions[0].payload as InteractionPayload.Runbook
        assertEquals(2, runbook.steps.size)
        assertTrue(runbook.steps[0].done)
        assertTrue(runbook.steps[1].human)
    }

    @Test
    fun demoDataDecodesThroughProductionModels() {
        val studioHome = DemoData.home(DemoData.studio.device)
        assertNotNull(studioHome)
        assertEquals(1, studioHome!!.waiting)
        assertNotNull(DemoData.transcript("c2"))
        assertNotNull(DemoData.screen("p3"))
    }

    @Test
    fun decodesCreationFixturesAndEncodesDaemonFields() {
        val newOpts = SheprdJson.decodeFromString<NewOptions>(v2Fixture("new.json").readText())
        assertTrue(newOpts.issueTasks)
        assertTrue(newOpts.agents.any { it.id == "claude" })
        assertEquals(listOf("/Users/me/code/herdr-gpui"), newOpts.recent)
        assertEquals(listOf("/Users/me/code"), newOpts.rootPaths)
        assertEquals(listOf("/Users/me/code/herdr-gpui", "/Users/me/code/moltis"), newOpts.folders)

        val sources = SheprdJson.decodeFromString<NewSources>(v2Fixture("new_sources.json").readText())
        assertEquals(listOf("fix-menus", "release/2"), sources.branches)
        assertEquals(2, sources.checkouts.size)
        assertEquals("acme", sources.repository?.owner)

        val created = SheprdJson.decodeFromString<Created>(v2Fixture("created.json").readText())
        assertNotNull(created.workspace)

        val projectJson = SheprdJson.encodeToString(NewProjectRequest.serializer(), NewProjectRequest(root = "/Users/me/code", name = "demo"))
        assertTrue(projectJson.contains("\"root\":\"/Users/me/code\""))
        assertTrue(!projectJson.contains("\"parent\""))

        val wsJson = SheprdJson.encodeToString(
            NewWorkspaceRequest.serializer(),
            NewWorkspaceRequest(cwd = "/Users/me/code/app", branch = "worktree/calm-river-1a2b", agent = "claude", prompt = "Hi"),
        )
        assertTrue(wsJson.contains("\"cwd\":\"/Users/me/code/app\""))
        assertTrue(wsJson.contains("\"branch\":\"worktree/calm-river-1a2b\""))
        assertTrue(!wsJson.contains("\"folder\""))
    }

    @Test
    fun decodesDaemonChangesDiffLinesAndCheckStates() {
        val changesJson = """
            {"total":2,"base":"main","files":[
              {"path":"src/main.rs","status":"modified","added":12,"removed":3,"shown":"text"},
              {"path":"assets/logo.png","status":"added","shown":"binary"}
            ]}
        """.trimIndent()
        val changes = SheprdJson.decodeFromString<ChangeList>(changesJson)
        assertEquals(2, changes.total)
        assertEquals(12, changes.files[0].added)
        assertEquals(3, changes.files[0].removed)
        assertEquals(DiffShown.TEXT, changes.files[0].shown)
        assertEquals(DiffShown.BINARY, changes.files[1].shown)

        val diffJson = """
            {"path":"src/main.rs","shown":"text","truncated":false,"lines":[
              {"kind":"hunk","text":"@@ -1,2 +1,3 @@"},
              {"kind":"context","old":1,"new":1,"text":"fn main() {"},
              {"kind":"removed","old":2,"text":"    old();"},
              {"kind":"added","new":2,"text":"    new();"}
            ]}
        """.trimIndent()
        val diff = SheprdJson.decodeFromString<FileDiff>(diffJson)
        assertEquals(4, diff.lines.size)
        assertEquals(DiffLine.Kind.ADDED, diff.lines[3].kind)
        assertEquals("+", diff.lines[3].mark)
        assertEquals(2, diff.lines[3].new)

        val checksJson = """
            {"number":42,"checks":[
              {"name":"CI / Linux","state":"passed","url":"https://github.com/a/b/runs/1"},
              {"name":"CI / Windows","state":"failed","job":999,"url":"https://github.com/a/b/runs/2"},
              {"name":"CI / macOS","state":"pending"}
            ]}
        """.trimIndent()
        val checks = SheprdJson.decodeFromString<PullRequestChecks>(checksJson)
        assertEquals(42L, checks.number)
        assertTrue(checks.checks[0].passed)
        assertTrue(checks.checks[1].failed)
        assertEquals(1, checks.failing.size)
        assertTrue(checks.checks[2].running)
    }

    @Test
    fun chatLinkEncodesAndDecodesSpacesInComputerName() {
        val link = ChatLink(fingerprintPrefix = "9e92a0df1ce0967e", computer = "MacBook Air (M4)", pane = "w1:p2")
        val uri = link.toUriString()
        assertTrue(!uri.contains(" "))
        val parsed = ChatLink.parse(uri)
        assertNotNull(parsed)
        assertEquals(link, parsed)
    }

    @Test
    fun decodesAgentModelsAndEncodesShareCreationRequest() {
        val json = """
            {
              "id": "claude",
              "name": "Claude",
              "models": [{"id": "opus", "name": "Claude Opus", "description": "Deep"}],
              "model_option": "model",
              "default_model": "opus",
              "thought_levels": [{"id": "high", "name": "High"}],
              "thought_option": "effort",
              "default_thought": "high",
              "modes": [{"id": "plan", "name": "Plan"}],
              "mode_option": "mode",
              "default_mode": "plan"
            }
        """.trimIndent()
        val agent = SheprdJson.decodeFromString<AgentChoice>(json)
        assertEquals(listOf("opus"), agent.models.map { it.id })
        assertEquals("model", agent.modelOption)
        assertEquals("opus", agent.defaultModel)
        assertEquals(listOf("high"), agent.thoughtLevels.map { it.id })
        assertEquals("effort", agent.thoughtOption)
        assertEquals(listOf("plan"), agent.modes.map { it.id })

        val req = NewWorkspaceRequest(
            cwd = "/Users/me/code/sheprd",
            branch = "worktree/fix-share",
            agent = "claude",
            prompt = "Fix button alignment",
            attachments = listOf("up1", "up2"),
            start = ChatStart(
                mode = "plan",
                option = "mode",
                autoAccept = false,
                model = "opus",
                modelOption = "model",
                thoughtLevel = "high",
                thoughtOption = "effort",
            ),
        )
        val encoded = SheprdJson.encodeToString(NewWorkspaceRequest.serializer(), req)
        assertTrue(encoded.contains("\"attachments\":[\"up1\",\"up2\"]"))
        assertTrue(encoded.contains("\"model\":\"opus\""))
        assertTrue(encoded.contains("\"thought_level\":\"high\""))
    }
    @Test
    fun liveTargetForPrefersDirectPaneBindingsOverWorkspaceVm() {
        val home = Home(
            api = 1,
            computer = "Studio",
            fingerprint = "AA:BB",
            connected = true,
            waiting = 0,
            machines = listOf(
                Home.Machine(
                    name = "workspace-vm",
                    os = "linux",
                    state = "running",
                    panes = listOf("w1:vm-pane"),
                    workspaces = listOf("w1"),
                ),
            ),
            displays = listOf(
                Home.Display(
                    id = "dsp-pixel",
                    target = "android:emulator-5554",
                    kind = "android_device",
                    label = "Pixel 9",
                    state = "device",
                    panes = listOf("w1:android-pane"),
                ),
            ),
        )

        val boundDisplay = home.liveTargetFor("w1:android-pane", "w1")
        assertEquals("dsp-pixel", boundDisplay?.displayId)
        assertEquals("Pixel 9", boundDisplay?.name)

        val boundVm = home.liveTargetFor("w1:vm-pane", "w1")
        assertEquals(null, boundVm?.displayId)
        assertEquals("workspace-vm", boundVm?.name)

        val fallbackVm = home.liveTargetFor("w1:other", "w1")
        assertEquals(null, fallbackVm?.displayId)
        assertEquals("workspace-vm", fallbackVm?.name)
    }

    @Test
    fun `workspace share query searches PR numbers, branches, and multi-tokens`() {
        val ws = Home.Workspace(
            id = "w1",
            label = "Share sheets",
            labels = listOf("mobile", "android"),
            branch = "feat/share-sheets",
            cwd = "/Users/me/code/sheprd-wt",
            worktree = Home.Worktree(key = "/repo", label = "sheprd", linked = true),
            pullRequest = Home.PullRequest(
                number = 2048L,
                url = "https://github.com/sheprd-labs/sheprd/pull/2048",
                tone = Home.PullRequest.Tone.READY,
            ),
        )
        assertTrue(ws.matchesShareQuery(""))
        assertTrue(ws.matchesShareQuery("2048"))
        assertTrue(ws.matchesShareQuery("#2048"))
        assertTrue(ws.matchesShareQuery("PR#2048"))
        assertTrue(ws.matchesShareQuery("pr 2048"))
        assertTrue(ws.matchesShareQuery("204"))
        assertTrue(ws.matchesShareQuery("sheprd #2048"))
        assertTrue(ws.matchesShareQuery("feat/share android"))
        assertFalse(ws.matchesShareQuery("2049"))
        assertFalse(ws.matchesShareQuery("#999"))
        assertFalse(ws.matchesShareQuery("sheprd 2049"))
    }
}
