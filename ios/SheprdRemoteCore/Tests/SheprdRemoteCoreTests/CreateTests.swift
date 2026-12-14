import Foundation
import Testing
@testable import SheprdRemoteCore

/// The new workspace and new chat answers, from the daemon's own types.
@Suite struct CreateTests {
    @Test func backendSegmentsFollowTheDestinationInDisplayOrder() {
        var options = NewOptions(agents: [], recent: [], roots: [])
        options.backends = ["tmux", "herdr-core", "future", "herdr", "tmux", "t3code"]
        #expect(options.offeredBackends == [.core, .t3, .tmux])
        #expect(options.backend(preferring: nil) == .core)
        #expect(options.offeredBackends.map(\.label) == ["Herdr", "T3 Code", "tmux"])
        #expect(options.backend(preferring: "herdr") == .core)
        #expect(options.backend(preferring: "herdr")?.availabilityHint == nil)
        options.backends = ["tmux", "herdr"]
        #expect(options.offeredBackends == [.herdr, .tmux])
        #expect(options.backend(preferring: "herdr-core") == .herdr)
        #expect(options.backend(preferring: nil)?.label == "Herdr")
        #expect(options.backend(preferring: nil)?.availabilityHint == "Using Herdr 1 because Herdr 2 is unavailable on this computer.")
        #expect(options.backend(preferring: "tmux")?.availabilityHint == nil)
        options.backends = ["tmux", "t3code"]
        #expect(options.offeredBackends == [.t3, .tmux])
        #expect(options.backend(preferring: "herdr") == .t3)
        options.backends = ["future"]
        #expect(options.backend(preferring: nil) == nil)
    }

    @Test func backendDefaultsAndWorkspaceRequest() throws {
        var options = NewOptions(agents: [], recent: [], roots: [])
        #expect(options.backend(preferring: "tmux") == nil)
        options.backends = ["future", "herdr", "herdr-core", "tmux", "t3code"]
        #expect(options.backend(preferring: nil) == .core)
        #expect(options.backend(preferring: "future") == .core)
        #expect(options.backend(preferring: "tmux") == .tmux)
        #expect(options.backend(preferring: "t3code") == .t3)
        options.backends = ["herdr"]
        #expect(options.backend(preferring: "tmux") == .herdr)
        let commit = String(repeating: "a", count: 40)
        let request = NewWorkspaceRequest(cwd: "/a", branch: "fix", agent: "codex", opens: .shell,
                                          backend: .core, base: commit, terminal: "claude")
        let body = try JSONEncoder().encode(request)
        let object = try #require(JSONSerialization.jsonObject(with: body) as? [String: String])
        #expect(object["backend"] == "herdr-core")
        #expect(object["base"] == commit)
        #expect(object["terminal"] == "claude")
    }

    @Test func terminalPromptWaitComesAfterCheckoutAndLeavesTimeToPollTheResult() {
        var request = NewWorkspaceRequest(cwd: "/a", agent: "codex", prompt: "hello")
        #expect(request.shareCreationTimeout == .seconds(90))
        request.opens = .shell
        request.backend = .core
        request.terminal = "claude"
        #expect(request.shareCreationTimeout == .seconds(210))
        request.prompt = " "
        #expect(request.shareCreationTimeout == .seconds(90))
    }

    @Test func shareUsesTerminalOnlyForHerdr2Text() {
        var options = NewOptions(agents: [], recent: [], roots: [])
        options.terminals = ["codex", "claude"]
        #expect(options.shareTerminals(backend: .core, hasPictures: false) == ["codex", "claude"])
        #expect(options.shareTerminals(backend: .core, hasPictures: true).isEmpty)
        for backend: WorktreeBackend? in [nil, .t3, .tmux, .herdr] {
            #expect(options.shareTerminals(backend: backend, hasPictures: false).isEmpty)
        }
    }

    @Test func shareAndWorkspaceProposeTheSameBranch() {
        #expect(NewWorkspaceRequest.branch(title: " Fix UI! ", proposal: "fallback") == "worktree/fix-ui")
        #expect(NewWorkspaceRequest.branch(title: "   ", proposal: "fallback") == "fallback")
        #expect(NewWorkspaceRequest.branchText("/Fix//.ui login") == "Fix/ui-login")
        #expect(!NewWorkspaceRequest.plausibleBranch("feature/"))
        #expect(!NewWorkspaceRequest.plausibleBranch("feature.lock"))
    }

    @Test func newOptionsListAgentsAndOfferedFolders() throws {
        let options = try JSONDecoder().decode(NewOptions.self, from: WireTests.fixture("new"))
        #expect(options.issueTasks == true)
        #expect(options.agents.first == AgentChoice(id: "antigravity", name: "Antigravity"))
        #expect(options.agents.contains(AgentChoice(id: "muse", name: "Muse Code")))
        #expect(options.roots.first?.path == "/Users/me/code")
        #expect(options.home == "/Users/me")
        // Recent first, and a folder both lists hold appears once.
        #expect(options.folders == ["/Users/me/code/herdr-gpui", "/Users/me/code/moltis"])
    }

    @Test func createdCarriesThePaneAndWhetherThePromptWent() throws {
        let created = try JSONDecoder().decode(Created.self, from: WireTests.fixture("created"))
        #expect(created.pane == "p7")
        #expect(created.workspace == "w3")
        #expect(created.prompted)
        #expect(created.started == true)
        // A new chat's answer has no workspace, and a slow chat no pane.
        let chat = try JSONDecoder().decode(Created.self, from: Data(#"{"pane":null,"prompted":false}"#.utf8))
        #expect(chat.pane == nil && chat.workspace == nil && !chat.prompted)
        // A daemon too old for `start` says nothing, which is not a refusal.
        #expect(chat.started == nil)
    }

    @Test func aChatInNoProjectIsNamedForItsTitleOrPrompt() {
        #expect(NewWorkspaceRequest.looseTitle("  Taxes ", prompt: "ignored") == "Taxes")
        #expect(NewWorkspaceRequest.looseTitle("", prompt: "\n  Plan the trip  \nmore") == "Plan the trip")
        #expect(NewWorkspaceRequest.looseTitle(" ", prompt: " \n ") == nil)
        // The computer refuses control characters in a name.
        #expect(NewWorkspaceRequest.looseTitle("", prompt: "Compare\tthese  files") == "Compare these files")
        #expect(NewWorkspaceRequest.looseTitle("Tax\u{7}es\t2026", prompt: "") == "Tax es 2026")
        let long = NewWorkspaceRequest.looseTitle("", prompt: String(repeating: "word ", count: 20))
        #expect(long?.count == NewWorkspaceRequest.looseTitleLength)
        #expect(long?.hasSuffix("…") == true)
    }

    @Test func requestsEncodeTheFieldsTheDaemonReads() throws {
        let body = try JSONEncoder().encode(NewWorkspaceRequest(cwd: "/a", branch: "fix", agent: "codex", prompt: "go"))
        let object = try #require(JSONSerialization.jsonObject(with: body) as? [String: String])
        #expect(object == ["cwd": "/a", "branch": "fix", "agent": "codex", "prompt": "go"])
        let inSession = try JSONEncoder().encode(NewWorkspaceRequest(cwd: "/a", agent: "codex", session: "pilots"))
        let named = try #require(JSONSerialization.jsonObject(with: inSession) as? [String: String])
        #expect(named["session"] == "pilots")
        let titled = try JSONEncoder().encode(NewWorkspaceRequest(cwd: "/a", branch: "fix", agent: "codex", title: "Review"))
        let withTitle = try #require(JSONSerialization.jsonObject(with: titled) as? [String: String])
        #expect(withTitle["title"] == "Review")
        let apart = try JSONEncoder().encode(NewWorkspaceRequest(cwd: "/Users/me", agent: "claude", separate: true))
        let separate = try #require(JSONSerialization.jsonObject(with: apart) as? [String: Any])
        #expect(separate["separate"] as? Bool == true)
    }

    @Test func sourcesListBranchesCheckoutsAndTheRepository() throws {
        let sources = try JSONDecoder().decode(NewSources.self, from: WireTests.fixture("new_sources"))
        #expect(sources.branches == ["fix-menus", "release/2"])
        #expect(sources.checkouts == [
            .init(path: "/Users/me/.herdr/worktrees/app/side", branch: "side"),
            .init(path: "/Users/me/.herdr/worktrees/app/bisect"),
        ])
        #expect(sources.repository == .init(host: "github.com", owner: "acme", repo: "app"))
    }

    @Test func aSourceAndAShellTravelAsTheDaemonReadsThem() throws {
        func object(_ request: NewWorkspaceRequest) throws -> [String: Any] {
            try #require(JSONSerialization.jsonObject(with: JSONEncoder().encode(request)) as? [String: Any])
        }
        let pull = try object(NewWorkspaceRequest(cwd: "/a", agent: "codex", source: .pull(number: 12, head: "fix/x", headOwner: "ana")))
        let source = try #require(pull["source"] as? [String: Any])
        #expect(source["kind"] as? String == "pull")
        #expect(source["number"] as? Int == 12)
        #expect(source["head"] as? String == "fix/x")
        #expect(source["head_owner"] as? String == "ana")
        #expect(pull["opens"] == nil)
        let shell = try object(NewWorkspaceRequest(cwd: "/a", agent: "codex", source: .checkout(path: "/b"), opens: .shell))
        #expect(shell["opens"] as? String == "shell")
        #expect((shell["source"] as? [String: String]) == ["kind": "checkout", "path": "/b"])
        // A deleted fork's pull request names no owner.
        let orphan = try object(NewWorkspaceRequest(cwd: "/a", agent: "codex", source: .pull(number: 1, head: "x", headOwner: nil)))
        #expect((orphan["source"] as? [String: Any])?["head_owner"] == nil)
        let round = NewWorkspaceRequest.Source.pull(number: 3, head: "y", headOwner: "bo")
        #expect(try JSONDecoder().decode(NewWorkspaceRequest.Source.self, from: JSONEncoder().encode(round)) == round)
    }

    @Test func proposedBranchesMatchTheDesktop() {
        #expect(NewWorkspaceRequest.proposedBranch(seed: 0) == "worktree/able-acorn-0000")
        #expect(NewWorkspaceRequest.proposedBranch(seed: 0x0081_0009) == "worktree/agile-arch-0009")
        #expect(NewWorkspaceRequest.proposedBranch(seed: .max) == "worktree/wise-zebra-ffff")
        let branches = (0..<(128 * 128)).map { pair in
            NewWorkspaceRequest.proposedBranch(seed: (UInt64(pair) << 16) | 0xcafe)
        }
        #expect(branches.allSatisfy { $0.hasSuffix("-cafe") })
        #expect(Set(branches).count == 128 * 128)
    }

    @Test func creationStatusFollowsEachStep() throws {
        let statuses = try JSONDecoder().decode([CreationStatus].self, from: WireTests.fixture("creation_status"))
        #expect(statuses.map(\.step) == [.checkingOut, .done, .failed])
        #expect(statuses[0].elapsedMs == 4_200)
        #expect(statuses[1].created?.pane == "p7")
        #expect(statuses[2].error == "that branch is checked out elsewhere")
        // A step a newer computer adds still reads.
        let newer = try JSONDecoder().decode(CreationStatus.self, from: Data(#"{"step":"indexing","elapsed_ms":1}"#.utf8))
        #expect(newer.step == .working)
    }
    @Test func agentPreferencePicksCurrentThenRecentThenFallback() {
        let options = NewOptions(
            agents: [
                AgentChoice(id: "antigravity", name: "Antigravity"),
                AgentChoice(id: "claude", name: "Claude"),
                AgentChoice(id: "codex", name: "Codex"),
            ],
            home: nil,
            recent: [],
            roots: []
        )
        // Initial form load with an empty selection uses the recent ACP agent.
        #expect(options.agent(preferring: ["", "codex", "claude"])?.id == "codex")
        // Missing recent agent falls back to Claude, not the first agent.
        #expect(options.agent(preferring: ["", "opencode", "claude"])?.id == "claude")
        #expect(options.agent(preferring: ["", nil, "claude"])?.id == "claude")
        // An explicit in-form pick stays when switching computers if available.
        #expect(options.agent(preferring: ["antigravity", "codex", "claude"])?.id == "antigravity")
        // If the in-form pick is missing on another computer, recent wins over Claude.
        #expect(options.agent(preferring: ["opencode", "codex", "claude"])?.id == "codex")
        // Empty agent list returns nil.
        let empty = NewOptions(agents: [], home: nil, recent: [], roots: [])
        #expect(empty.agent(preferring: ["", "codex", "claude"]) == nil)
    }

    @Test func agentChoiceReadsModelsThoughtLevelsAndModes() throws {
        let json = Data("""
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
        """.utf8)
        let choice = try JSONDecoder().decode(AgentChoice.self, from: json)
        #expect(choice.models.map(\.id) == ["opus"])
        #expect(choice.modelOption == "model")
        #expect(choice.defaultModel == "opus")
        #expect(choice.thoughtLevels.map(\.id) == ["high"])
        #expect(choice.thoughtOption == "effort")
        #expect(choice.defaultThought == "high")
        #expect(choice.modes.map(\.id) == ["plan"])
        #expect(choice.modeOption == "mode")
        #expect(choice.defaultMode == "plan")

        // Older computers omit model/thought/mode fields.
        let legacy = try JSONDecoder().decode(AgentChoice.self, from: Data(#"{"id":"codex","name":"Codex"}"#.utf8))
        #expect(legacy.models.isEmpty)
        #expect(legacy.thoughtLevels.isEmpty)
        #expect(legacy.modes.isEmpty)
    }

    @Test func newWorkspaceRequestEncodesModelThoughtAndAttachments() throws {
        let req = NewWorkspaceRequest(
            cwd: "/Users/me/code/app",
            branch: "worktree/fix-ui",
            agent: "claude",
            prompt: "Fix button alignment",
            attachments: ["up1", "up2"],
            start: ChatStart(
                mode: "default",
                option: "mode",
                autoAccept: false,
                model: "opus",
                modelOption: "model",
                thoughtLevel: "high",
                thoughtOption: "effort"
            )
        )
        let encoded = try JSONEncoder().encode(req)
        let decoded = try JSONDecoder().decode(NewWorkspaceRequest.self, from: encoded)
        #expect(decoded == req)
        #expect(decoded.attachments == ["up1", "up2"])
        #expect(decoded.start?.model == "opus")
        #expect(decoded.start?.thoughtLevel == "high")
    }

    @Test func worktreeSearchMatchesPrNumbersBranchesAndMultiTokens() {
        let matches: (String) -> Bool = { query in
            ShareWorktreeSearch.matches(
                query: query,
                label: "Share sheets",
                branch: "feat/share-sheets",
                repoLabel: "sheprd",
                cwd: "/Users/me/code/sheprd-wt",
                labels: ["mobile", "ios"],
                prNumber: 2048
            )
        }
        #expect(matches(""))
        #expect(matches("   "))
        #expect(matches("2048"))
        #expect(matches("#2048"))
        #expect(matches("PR#2048"))
        #expect(matches("pr 2048"))
        #expect(matches("204"))
        #expect(matches("sheprd #2048"))
        #expect(matches("feat/share mobile"))
        #expect(matches("SHARE SHEETS"))
        #expect(!matches("2049"))
        #expect(!matches("#999"))
        #expect(!matches("sheprd 2049"))
        #expect(!ShareWorktreeSearch.matches(
            query: "#2048",
            label: "Main",
            branch: "main",
            repoLabel: "sheprd",
            cwd: "/Users/me/code/sheprd",
            prNumber: nil
        ))
    }
}
