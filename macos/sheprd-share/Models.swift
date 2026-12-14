import Foundation

/// Wire types matching `crates/sheprd-control-protocol/src/protocol/share.rs`.
struct OptionChoice: Codable, Hashable, Identifiable, Sendable {
    var id: String
    var name: String
    var description: String?
}

struct ShareAgent: Codable, Hashable, Identifiable, Sendable {
    var id: String
    var name: String
    var models: [OptionChoice]
    var modelOption: String?
    var defaultModel: String?
    var thoughtLevels: [OptionChoice]
    var thoughtOption: String?
    var defaultThought: String?
    var modes: [OptionChoice]
    var modeOption: String?
    var defaultMode: String?

    enum CodingKeys: String, CodingKey {
        case id, name, models, modes
        case modelOption = "model_option"
        case defaultModel = "default_model"
        case thoughtLevels = "thought_levels"
        case thoughtOption = "thought_option"
        case defaultThought = "default_thought"
        case modeOption = "mode_option"
        case defaultMode = "default_mode"
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        models = try c.decodeIfPresent([OptionChoice].self, forKey: .models) ?? []
        modelOption = try c.decodeIfPresent(String.self, forKey: .modelOption)
        defaultModel = try c.decodeIfPresent(String.self, forKey: .defaultModel)
        thoughtLevels = try c.decodeIfPresent([OptionChoice].self, forKey: .thoughtLevels) ?? []
        thoughtOption = try c.decodeIfPresent(String.self, forKey: .thoughtOption)
        defaultThought = try c.decodeIfPresent(String.self, forKey: .defaultThought)
        modes = try c.decodeIfPresent([OptionChoice].self, forKey: .modes) ?? []
        modeOption = try c.decodeIfPresent(String.self, forKey: .modeOption)
        defaultMode = try c.decodeIfPresent(String.self, forKey: .defaultMode)
    }
}

struct ShareProject: Codable, Hashable, Identifiable, Sendable {
    var name: String
    var path: String
    var recent: Bool

    var id: String { path }

    init(name: String, path: String, recent: Bool = false) {
        self.name = name
        self.path = path
        self.recent = recent
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = try c.decode(String.self, forKey: .name)
        path = try c.decode(String.self, forKey: .path)
        recent = try c.decodeIfPresent(Bool.self, forKey: .recent) ?? false
    }
}

struct ShareWorktree: Codable, Hashable, Identifiable, Sendable {
    var id: String
    var label: String
    var branch: String?
    var cwd: String
    var repoLabel: String?
    var prNumber: UInt64?
    var prState: String?
    var labels: [String]

    enum CodingKeys: String, CodingKey {
        case id, label, branch, cwd, labels
        case repoLabel = "repo_label"
        case prNumber = "pr_number"
        case prState = "pr_state"
    }

    init(
        id: String,
        label: String,
        branch: String? = nil,
        cwd: String,
        repoLabel: String? = nil,
        prNumber: UInt64? = nil,
        prState: String? = nil,
        labels: [String] = []
    ) {
        self.id = id
        self.label = label
        self.branch = branch
        self.cwd = cwd
        self.repoLabel = repoLabel
        self.prNumber = prNumber
        self.prState = prState
        self.labels = labels
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        label = try c.decode(String.self, forKey: .label)
        branch = try c.decodeIfPresent(String.self, forKey: .branch)
        cwd = try c.decode(String.self, forKey: .cwd)
        repoLabel = try c.decodeIfPresent(String.self, forKey: .repoLabel)
        prNumber = try c.decodeIfPresent(UInt64.self, forKey: .prNumber)
        prState = try c.decodeIfPresent(String.self, forKey: .prState)
        labels = try c.decodeIfPresent([String].self, forKey: .labels) ?? []
    }

    func matches(query: String) -> Bool {
        let tokens = query
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
            .split(whereSeparator: \.isWhitespace)
            .map(String.init)
        guard !tokens.isEmpty else { return true }
        var haystack = [label.lowercased(), cwd.lowercased()]
        if let branch, !branch.isEmpty { haystack.append(branch.lowercased()) }
        if let repoLabel, !repoLabel.isEmpty { haystack.append(repoLabel.lowercased()) }
        for tag in labels where !tag.isEmpty { haystack.append(tag.lowercased()) }
        if let prNumber {
            let digits = String(prNumber)
            haystack.append(contentsOf: [digits, "#\(digits)", "pr\(digits)", "pr#\(digits)", "pr"])
        }
        return tokens.allSatisfy { token in
            haystack.contains { $0.contains(token) }
        }
    }
}

struct ShareHost: Codable, Hashable, Identifiable, Sendable {
    var id: String
    var label: String
    var kind: String
    var online: Bool
    var projects: [ShareProject]
    var worktrees: [ShareWorktree]
    var agents: [ShareAgent]

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        label = try c.decode(String.self, forKey: .label)
        kind = try c.decode(String.self, forKey: .kind)
        online = try c.decode(Bool.self, forKey: .online)
        projects = try c.decodeIfPresent([ShareProject].self, forKey: .projects) ?? []
        worktrees = try c.decodeIfPresent([ShareWorktree].self, forKey: .worktrees) ?? []
        agents = try c.decodeIfPresent([ShareAgent].self, forKey: .agents) ?? []
    }
}

struct ShareChat: Codable, Hashable, Identifiable, Sendable {
    var hostId: String
    var hostLabel: String
    var paneId: String
    var workspace: String
    var title: String
    var agent: String?

    var id: String { "\(hostId)|\(paneId)" }

    enum CodingKeys: String, CodingKey {
        case workspace, title, agent
        case hostId = "host_id"
        case hostLabel = "host_label"
        case paneId = "pane_id"
    }
}

struct ShareCatalog: Codable, Hashable, Sendable {
    var hosts: [ShareHost] = []
    var chats: [ShareChat] = []
    var selectedHostId: String?
    var defaultAgent: String?
    var updatedMs: UInt64 = 0

    enum CodingKeys: String, CodingKey {
        case hosts, chats
        case selectedHostId = "selected_host_id"
        case defaultAgent = "default_agent"
        case updatedMs = "updated_ms"
    }

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        hosts = try c.decodeIfPresent([ShareHost].self, forKey: .hosts) ?? []
        chats = try c.decodeIfPresent([ShareChat].self, forKey: .chats) ?? []
        selectedHostId = try c.decodeIfPresent(String.self, forKey: .selectedHostId)
        defaultAgent = try c.decodeIfPresent(String.self, forKey: .defaultAgent)
        updatedMs = try c.decodeIfPresent(UInt64.self, forKey: .updatedMs) ?? 0
    }
}

struct DispatchRequest: Encodable, Sendable {
    let target: DispatchTarget
    let prompt: String
    let attachments: [String]
    let focus: Bool
}

enum DispatchTarget: Encodable, Sendable {
    case newWorktree(
        hostId: String,
        projectPath: String,
        branch: String,
        title: String?,
        agent: String,
        model: String?,
        modelOption: String?,
        thoughtLevel: String?,
        thoughtOption: String?,
        mode: String?,
        modeOption: String?,
        autoAccept: Bool
    )
    case existingWorktree(
        hostId: String,
        workspaceId: String,
        agent: String,
        model: String?,
        modelOption: String?,
        thoughtLevel: String?,
        thoughtOption: String?,
        mode: String?,
        modeOption: String?,
        autoAccept: Bool
    )
    case existingChat(hostId: String, paneId: String)

    enum CodingKeys: String, CodingKey {
        case kind, branch, title, agent, model, mode
        case hostId = "host_id"
        case projectPath = "project_path"
        case workspaceId = "workspace_id"
        case modelOption = "model_option"
        case thoughtLevel = "thought_level"
        case thoughtOption = "thought_option"
        case modeOption = "mode_option"
        case autoAccept = "auto_accept"
        case paneId = "pane_id"
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .newWorktree(
            hostId, projectPath, branch, title, agent, model, modelOption,
            thoughtLevel, thoughtOption, mode, modeOption, autoAccept
        ):
            try c.encode("new_worktree", forKey: .kind)
            try c.encode(hostId, forKey: .hostId)
            try c.encode(projectPath, forKey: .projectPath)
            try c.encode(branch, forKey: .branch)
            try c.encodeIfPresent(title, forKey: .title)
            try c.encode(agent, forKey: .agent)
            try c.encodeIfPresent(model, forKey: .model)
            try c.encodeIfPresent(modelOption, forKey: .modelOption)
            try c.encodeIfPresent(thoughtLevel, forKey: .thoughtLevel)
            try c.encodeIfPresent(thoughtOption, forKey: .thoughtOption)
            try c.encodeIfPresent(mode, forKey: .mode)
            try c.encodeIfPresent(modeOption, forKey: .modeOption)
            try c.encode(autoAccept, forKey: .autoAccept)
        case let .existingWorktree(
            hostId, workspaceId, agent, model, modelOption,
            thoughtLevel, thoughtOption, mode, modeOption, autoAccept
        ):
            try c.encode("existing_worktree", forKey: .kind)
            try c.encode(hostId, forKey: .hostId)
            try c.encode(workspaceId, forKey: .workspaceId)
            try c.encode(agent, forKey: .agent)
            try c.encodeIfPresent(model, forKey: .model)
            try c.encodeIfPresent(modelOption, forKey: .modelOption)
            try c.encodeIfPresent(thoughtLevel, forKey: .thoughtLevel)
            try c.encodeIfPresent(thoughtOption, forKey: .thoughtOption)
            try c.encodeIfPresent(mode, forKey: .mode)
            try c.encodeIfPresent(modeOption, forKey: .modeOption)
            try c.encode(autoAccept, forKey: .autoAccept)
        case let .existingChat(hostId, paneId):
            try c.encode("existing_chat", forKey: .kind)
            try c.encode(hostId, forKey: .hostId)
            try c.encode(paneId, forKey: .paneId)
        }
    }
}
