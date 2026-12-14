import Foundation

// The conversation a chat program projects from ACP, as
// `sheprd_chat_protocol::Transcript` writes it in JSON. Every field a later
// version adds has a default, so decoding never needs all of them, and
// enums with a catch-all variant on the Rust side fall back the same way
// here.

public struct EntryId: Codable, Hashable, Comparable, Sendable, ExpressibleByIntegerLiteral {
    public var value: UInt64
    public init(_ value: UInt64) { self.value = value }
    public init(integerLiteral value: UInt64) { self.value = value }
    public init(from decoder: Decoder) throws { value = try decoder.singleValueContainer().decode(UInt64.self) }
    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(value)
    }
    public static func < (lhs: EntryId, rhs: EntryId) -> Bool { lhs.value < rhs.value }
}

public struct PermissionId: Codable, Hashable, Sendable, ExpressibleByIntegerLiteral {
    public var value: UInt64
    public init(_ value: UInt64) { self.value = value }
    public init(integerLiteral value: UInt64) { self.value = value }
    public init(from decoder: Decoder) throws { value = try decoder.singleValueContainer().decode(UInt64.self) }
    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(value)
    }
}

/// A position in one run's change stream.
public struct Cursor: Codable, Hashable, Sendable {
    /// Changes whenever the program starts or reloads its session.
    public var epoch: UUID
    /// Changes applied since the epoch began.
    public var seq: UInt64

    public init(epoch: UUID, seq: UInt64) {
        self.epoch = epoch
        self.seq = seq
    }

    /// Whether `next` is the change right after this one.
    public func isFollowed(by next: Cursor) -> Bool {
        next.epoch == epoch && next.seq == seq + 1
    }
}

public struct Transcript: Codable, Hashable, Sendable {
    /// Sub-agents, background shells, and monitors, running or ended,
    /// oldest first.
    public var activities: [AgentActivity] = []
    public var agent: String
    /// Agent sign-in state when authentication is required or in progress.
    public var auth: AuthPrompt?
    public var autoAccept = false
    /// Prompts another agent wrote, oldest first.
    public var briefs: [Brief] = []
    public var clients: UInt32 = 0
    public var commands: [SlashCommand] = []
    /// The unsent text the chat's composers share; `nil` from a program
    /// that keeps no drafts, which is then never sent one.
    public var draft: Draft?
    public var entries: [Entry] = []
    /// The agents the chat may still switch to.
    public var harnesses: Harnesses?
    public var modes: Modes?
    public var options: [ConfigOption] = []
    /// Waiting for an answer, oldest first.
    public var permissions: [Permission] = []
    public var plan: [PlanEntry] = []
    /// Pull requests the agent worked on, in the order first seen.
    public var pullRequests: [ChatPullRequest] = []
    public var queued: [Queued] = []
    public var promptDelivery = false
    public var readOnly = false
    /// The service that owns the conversation, such as T3 Code, when it
    /// runs apart from the chat's pane; `nil` from programs that name none.
    public var service: ChatService?
    public var session: SessionInfo?
    public var status: Status = .starting
    public var truncated = false
    public var turn: Turn?
    public var usage: Usage?

    public init(agent: String) { self.agent = agent }

    enum CodingKeys: String, CodingKey {
        case activities, agent, auth, clients, commands, draft, entries, harnesses, modes, options, permissions, plan, queued, service, session, status
        case truncated, turn, usage, briefs
        case autoAccept = "auto_accept"
        case pullRequests = "pull_requests"
        case promptDelivery = "prompt_delivery_v1"
        case readOnly = "read_only"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        activities = try c.decodeIfPresent([AgentActivity].self, forKey: .activities) ?? []
        agent = try c.decode(String.self, forKey: .agent)
        auth = try c.decodeIfPresent(AuthPrompt.self, forKey: .auth)
        autoAccept = try c.decodeIfPresent(Bool.self, forKey: .autoAccept) ?? false
        briefs = try c.decodeIfPresent([Brief].self, forKey: .briefs) ?? []
        clients = try c.decodeIfPresent(UInt32.self, forKey: .clients) ?? 0
        commands = try c.decodeIfPresent([SlashCommand].self, forKey: .commands) ?? []
        draft = try c.decodeIfPresent(Draft.self, forKey: .draft)
        entries = try c.decodeIfPresent([Entry].self, forKey: .entries) ?? []
        harnesses = try c.decodeIfPresent(Harnesses.self, forKey: .harnesses)
        modes = try c.decodeIfPresent(Modes.self, forKey: .modes)
        options = try c.decodeIfPresent([ConfigOption].self, forKey: .options) ?? []
        permissions = try c.decodeIfPresent([Permission].self, forKey: .permissions) ?? []
        plan = try c.decodeIfPresent([PlanEntry].self, forKey: .plan) ?? []
        pullRequests = try c.decodeIfPresent([ChatPullRequest].self, forKey: .pullRequests) ?? []
        queued = try c.decodeIfPresent([Queued].self, forKey: .queued) ?? []
        promptDelivery = try c.decodeIfPresent(Bool.self, forKey: .promptDelivery) ?? false
        readOnly = try c.decodeIfPresent(Bool.self, forKey: .readOnly) ?? false
        service = try c.decodeIfPresent(ChatService.self, forKey: .service)
        session = try c.decodeIfPresent(SessionInfo.self, forKey: .session)
        status = try c.decodeIfPresent(Status.self, forKey: .status) ?? .starting
        truncated = try c.decodeIfPresent(Bool.self, forKey: .truncated) ?? false
        turn = try c.decodeIfPresent(Turn.self, forKey: .turn)
        usage = try c.decodeIfPresent(Usage.self, forKey: .usage)
    }

    /// What the chat runs on, as its session sheet says it: the service
    /// owning the conversation on the terminal `backend` its pane runs on,
    /// such as `T3 Code on Herdr 2`, either alone, or `nil` when neither
    /// is known.
    public func runsOn(backend: String?) -> String? {
        switch (service?.displayName, backend) {
        case let (service?, backend?): "\(service) on \(backend)"
        case let (service?, nil): service
        case let (nil, backend): backend
        }
    }

    /// Whether the agent is answering: the daemon then refuses to switch
    /// agents (`Rejection::AgentFixed`) until the turn ends.
    public var answering: Bool { status == .working || turn != nil }

    public func entry(_ id: EntryId) -> Entry? { position(of: id).map { entries[$0] } }

    /// The index of `id`; entries are kept in increasing id order.
    func position(of id: EntryId) -> Int? {
        var low = 0
        var high = entries.count
        while low < high {
            let mid = (low + high) / 2
            if entries[mid].id < id { low = mid + 1 } else { high = mid }
        }
        return low < entries.count && entries[low].id == id ? low : nil
    }
}

/// The service that owns a conversation when it runs apart from the chat's
/// pane, as `sheprd_chat_protocol::ChatService` names it; one this app
/// does not know keeps its name.
public enum ChatService: Codable, Hashable, Sendable {
    case t3Code
    case other(String)

    public init(from decoder: Decoder) throws {
        let name = try decoder.singleValueContainer().decode(String.self)
        self = name == "t3_code" ? .t3Code : .other(name)
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .t3Code: try container.encode("t3_code")
        case let .other(name): try container.encode(name)
        }
    }

    /// The service as the desktop names it; `nil` for one this app does
    /// not know.
    public var displayName: String? {
        switch self {
        case .t3Code: "T3 Code"
        case .other: nil
        }
    }
}

/// Where the conversation is between turns.
public enum Status: Codable, Hashable, Sendable {
    case starting
    case idle
    case working
    /// `restarts` when `ChatCommand.restart` starts the agent again; older
    /// programs leave it out.
    case failed(message: String, restarts: Bool = false)
    case exited(message: String, restarts: Bool = false)

    enum CodingKeys: String, CodingKey { case state, message, restarts }

    /// The agent failed or its process ended.
    public var stopped: Bool {
        switch self {
        case .failed, .exited: true
        case .starting, .idle, .working: false
        }
    }

    /// Why it stopped; `nil` while it has not.
    public var message: String? {
        switch self {
        case let .failed(message, _), let .exited(message, _): message
        case .starting, .idle, .working: nil
        }
    }

    /// Whether the agent stopped and `ChatCommand.restart` starts it again.
    public var restarts: Bool {
        switch self {
        case let .failed(_, restarts), let .exited(_, restarts): restarts
        case .starting, .idle, .working: false
        }
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        switch try c.decode(String.self, forKey: .state) {
        case "idle": self = .idle
        case "working": self = .working
        case "failed":
            self = .failed(
                message: try c.decode(String.self, forKey: .message),
                restarts: try c.decodeIfPresent(Bool.self, forKey: .restarts) ?? false
            )
        case "exited":
            self = .exited(
                message: try c.decode(String.self, forKey: .message),
                restarts: try c.decodeIfPresent(Bool.self, forKey: .restarts) ?? false
            )
        default: self = .starting
        }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .starting: try c.encode("starting", forKey: .state)
        case .idle: try c.encode("idle", forKey: .state)
        case .working: try c.encode("working", forKey: .state)
        case let .failed(message, restarts):
            try c.encode("failed", forKey: .state)
            try c.encode(message, forKey: .message)
            if restarts { try c.encode(true, forKey: .restarts) }
        case let .exited(message, restarts):
            try c.encode("exited", forKey: .state)
            try c.encode(message, forKey: .message)
            if restarts { try c.encode(true, forKey: .restarts) }
        }
    }
}

public struct Turn: Codable, Hashable, Sendable {
    public var startedMs: UInt64
    public init(startedMs: UInt64) { self.startedMs = startedMs }
    enum CodingKeys: String, CodingKey { case startedMs = "started_ms" }
}

public struct Usage: Codable, Hashable, Sendable {
    public var cost: Cost?
    public var size: UInt64
    public var used: UInt64

    /// How full the context window is, from 0 to 100.
    public var percent: Int {
        guard size > 0 else { return 0 }
        let (scaled, overflow) = used.multipliedReportingOverflow(by: 100)
        return overflow ? 100 : Int(min(scaled / size, 100))
    }
}

/// Millionths of `currency`, so amounts compare exactly.
public struct Cost: Codable, Hashable, Sendable {
    public var currency: String
    public var micros: UInt64
}

public struct SessionInfo: Codable, Hashable, Sendable {
    public var cwd: String?
    public var id: String
    public var title: String?
    public var restoredEntries: [String: EntryId]?

    enum CodingKeys: String, CodingKey {
        case cwd, id, title
        case restoredEntries = "restored_entries"
    }
}

extension Transcript {
    /// The host reports only entries whose IDs changed when it replayed the thread.
    public func displayID(forSaved id: EntryId) -> EntryId {
        session?.restoredEntries?[String(id.value)] ?? id
    }
}

public struct SlashCommand: Codable, Hashable, Sendable {
    public var description: String
    public var hint: String?
    public var name: String

    public init(name: String, description: String, hint: String? = nil) {
        self.name = name
        self.description = description
        self.hint = hint
    }

    enum CodingKeys: String, CodingKey { case description, hint, name }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        description = try c.decodeIfPresent(String.self, forKey: .description) ?? ""
        hint = try c.decodeIfPresent(String.self, forKey: .hint)
        name = try c.decode(String.self, forKey: .name)
    }
}

public struct Queued: Codable, Hashable, Sendable {
    public var editToken: UUID?
    public var attachments: [Attachment]
    /// Kept when the turn was stopped: it waits until sent now or withdrawn.
    public var held: Bool
    public var id: UUID
    /// Already sent into the running turn, waiting for the agent's next
    /// step; it can no longer be withdrawn.
    public var steered: Bool
    public var text: String

    enum CodingKeys: String, CodingKey { case attachments, held, id, steered, text, editToken = "edit_token" }

    public init(
        id: UUID = UUID(),
        text: String,
        attachments: [Attachment] = [],
        held: Bool = false,
        steered: Bool = false,
        editToken: UUID? = nil
    ) {
        self.editToken = editToken
        self.id = id
        self.text = text
        self.attachments = attachments
        self.held = held
        self.steered = steered
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        editToken = try c.decodeIfPresent(UUID.self, forKey: .editToken)
        attachments = try c.decodeIfPresent([Attachment].self, forKey: .attachments) ?? []
        held = try c.decodeIfPresent(Bool.self, forKey: .held) ?? false
        id = try c.decode(UUID.self, forKey: .id)
        steered = try c.decodeIfPresent(Bool.self, forKey: .steered) ?? false
        text = try c.decode(String.self, forKey: .text)
    }
}

public struct Attachment: Codable, Hashable, Sendable {
    public var path: String
}

public struct PlanEntry: Codable, Hashable, Sendable {
    public var content: String
    public var priority: PlanPriority
    public var status: PlanStatus

    enum CodingKeys: String, CodingKey { case content, priority, status }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        content = try c.decode(String.self, forKey: .content)
        priority = try c.decodeIfPresent(PlanPriority.self, forKey: .priority) ?? .medium
        status = try c.decodeIfPresent(PlanStatus.self, forKey: .status) ?? .pending
    }
}

public enum PlanPriority: String, Codable, Hashable, Sendable {
    case high, low, medium
    public init(from decoder: Decoder) throws {
        self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .medium
    }
}

public enum PlanStatus: String, Codable, Hashable, Sendable {
    case inProgress = "in_progress", completed, pending
    public init(from decoder: Decoder) throws {
        self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .pending
    }
}

public struct Modes: Codable, Hashable, Sendable {
    public var available: [Mode]
    public var current: String
}

public struct Mode: Codable, Hashable, Sendable {
    public var description: String?
    public var id: String
    public var name: String
}
