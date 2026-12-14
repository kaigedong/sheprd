import Foundation
import Testing
@testable import SheprdRemoteCore

@Suite struct WorkspaceAgentStartTests {
    private var agent: AgentChoice {
        AgentChoice(
            id: "codex", name: "Codex",
            models: [.init(id: "a", name: "Alpha")], modelOption: "llm", defaultModel: "a",
            thoughtLevels: [.init(id: "high", name: "High")], thoughtOption: "effort",
            modes: [.init(id: "plan", name: "Plan")], modeOption: "policy"
        )
    }

    @Test func choicesSurviveReopeningAndStayLocalToTheComputerAndAgent() throws {
        let suite = UUID().uuidString
        let store = try #require(UserDefaults(suiteName: suite))
        defer { store.removePersistentDomain(forName: suite) }
        let workspace = WorkspaceAgentStart(device: "mac", agent: agent, fallback: StartChoice())
        #expect(workspace.start(in: store) == nil)
        workspace.save(ChatStart(mode: "plan", autoAccept: true, model: "a", thoughtLevel: "high"), in: store)
        let reopened = WorkspaceAgentStart(device: "mac", agent: agent, fallback: StartChoice())
        #expect(reopened.start(in: store) == ChatStart(
            mode: "plan", option: "policy", autoAccept: true, model: "a", modelOption: "llm",
            thoughtLevel: "high", thoughtOption: "effort"
        ))
        #expect(WorkspaceAgentStart(device: "other", agent: agent, fallback: StartChoice()).start(in: store) == nil)
        var other = agent
        other.id = "other"
        #expect(WorkspaceAgentStart(device: "mac", agent: other, fallback: StartChoice()).start(in: store) == nil)
        var changed = agent
        changed.modes = []
        changed.thoughtLevels = []
        changed.modelOption = "new"
        let updated = WorkspaceAgentStart(device: "mac", agent: changed, fallback: StartChoice())
        #expect(updated.start(in: store) == ChatStart(autoAccept: true, model: "a", modelOption: "new"))
        reopened.save(ChatStart(), in: store)
        #expect(workspace.start(in: store) == nil)
    }

    @Test func olderComputersKeepLearnedModeAndExplicitResetOverridesChatDefaults() throws {
        let suite = UUID().uuidString
        let store = try #require(UserDefaults(suiteName: suite))
        defer { store.removePersistentDomain(forName: suite) }
        let old = AgentChoice(id: "codex", name: "Codex")
        let fallback = StartChoice(autoAccept: true, mode: "plan", offered: [.init(id: "plan", name: "Plan")])
        let workspace = WorkspaceAgentStart(device: "mac", agent: old, fallback: fallback)
        #expect(workspace.start(in: store) == ChatStart(mode: "plan", autoAccept: true))
        workspace.save(ChatStart(), in: store)
        #expect(workspace.start(in: store) == nil)
        #expect(fallback.start == ChatStart(mode: "plan", autoAccept: true))
        #expect(fallback.unattendedStart == ChatStart(mode: "plan"))
    }
}
