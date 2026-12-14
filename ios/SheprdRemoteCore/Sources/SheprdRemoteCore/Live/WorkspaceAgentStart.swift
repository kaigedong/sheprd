import Foundation

/// Picks made in New Workspace belong to one computer and agent. Until the
/// first edit, keep following the phone's existing chat defaults.
public struct WorkspaceAgentStart {
    public let agent: AgentChoice
    public let key: String
    private let fallback: StartChoice

    public init(device: String, agent: AgentChoice, fallback: StartChoice) {
        var catalog = agent
        // Older computers list only agent names. Keep their learned modes
        // available, including the distinction between SetMode and SetOption.
        if agent.models.isEmpty, agent.thoughtLevels.isEmpty, agent.modes.isEmpty {
            catalog.modes = fallback.offered.map { OptionChoice(id: $0.id, name: $0.name, description: $0.description) }
            catalog.modeOption = fallback.offered.first?.option
        }
        self.agent = catalog
        self.fallback = fallback
        key = "workspaceAgent.\(device).\(agent.id)"
    }

    public func selection(in defaults: UserDefaults = .standard) -> ChatStart {
        let saved = defaults.data(forKey: key).flatMap { try? JSONDecoder().decode(ChatStart.self, from: $0) }
        let picks = saved ?? ChatStart(mode: fallback.picked?.id, autoAccept: fallback.autoAccept)
        return ChatStart(
            mode: agent.modes.first { $0.id == picks.mode }?.id,
            autoAccept: picks.autoAccept,
            model: agent.models.first { $0.id == picks.model }?.id,
            thoughtLevel: agent.thoughtLevels.first { $0.id == picks.thoughtLevel }?.id
        )
    }

    public func save(_ picks: ChatStart, in defaults: UserDefaults = .standard) {
        if let data = try? JSONEncoder().encode(picks) { defaults.set(data, forKey: key) }
    }

    /// Resolve option names at creation time, since a host can change its catalog.
    public func start(in defaults: UserDefaults = .standard) -> ChatStart? {
        var value = selection(in: defaults)
        if value.mode != nil { value.option = agent.modeOption }
        if value.model != nil { value.modelOption = agent.modelOption }
        if value.thoughtLevel != nil { value.thoughtOption = agent.thoughtOption }
        return value == ChatStart() ? nil : value
    }
}
