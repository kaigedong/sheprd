import Foundation

/// Wire names shared with the desktop worktree dialog.
public enum WorktreeBackend: String, CaseIterable, Codable, Sendable, Hashable {
    case herdr, core = "herdr-core", t3 = "t3code", tmux

    public var label: String {
        switch self {
        case .herdr, .core: "Herdr"
        case .tmux: "tmux"
        case .t3: "T3 Code"
        }
    }

    public var availabilityHint: String? {
        self == .herdr ? "Using Herdr 1 because Herdr 2 is unavailable on this computer." : nil
    }
}

/// What a new workspace or chat may start with (`GET /api/v2/new`): the
/// agents Sheprd can run, and the only folders a workspace may open in.
public struct NewOptions: Codable, Hashable, Sendable {
    public var agents: [AgentChoice]
    /// The home folder, where a workspace in no project starts; nil from
    /// a computer too old to offer one.
    public var home: String?
    /// Folders workspaces already use, most useful first.
    public var recent: [String]
    /// Project roots, each with the folders in it.
    public var roots: [Root]
    /// The computer answers quick questions (`AskQuestion`); nil from one
    /// too old to.
    public var asks: Bool?
    public var backends: [String]?
    public var terminals: [String]?
    public var issueTasks: Bool?

    enum CodingKeys: String, CodingKey {
        case agents, home, recent, roots, asks, backends, terminals
        case issueTasks = "issue_tasks"
    }

    public var offeredBackends: [WorktreeBackend] {
        guard let backends else { return [] }
        // One Herdr segment, with the actual wire value the host should launch.
        let hasCore = backends.contains(WorktreeBackend.core.rawValue)
        return WorktreeBackend.allCases.filter {
            backends.contains($0.rawValue) && !($0 == .herdr && hasCore)
        }
    }

    /// Older computers route work themselves. Never send a choice they ignore.
    public func backend(preferring last: String?) -> WorktreeBackend? {
        let offered = offeredBackends
        if let last, let found = offered.first(where: { $0.rawValue == last }) { return found }
        return offered.first
    }

    /// A share must deliver its contents. Only Herdr 2 accepts a first
    /// terminal prompt, and pictures always need a chat.
    public func shareTerminals(backend: WorktreeBackend?, hasPictures: Bool) -> [String] {
        backend == .core && !hasPictures ? terminals ?? [] : []
    }

    public struct Root: Codable, Hashable, Sendable, Identifiable {
        public var path: String
        public var folders: [String]
        public var id: String { path }

        public init(path: String, folders: [String]) {
            self.path = path
            self.folders = folders
        }
    }

    /// Keeps the chosen agent when offered, otherwise selects the first
    /// available one. An empty list has no valid selection.
    public func agent(preferring id: String) -> AgentChoice? {
        agent(preferring: [id])
    }

    /// Keeps the first offered agent named in `ids`, skipping empty and
    /// `nil` entries, otherwise selects the first available one. An empty
    /// list has no valid selection.
    public func agent(preferring ids: [String?]) -> AgentChoice? {
        for id in ids {
            guard let id, !id.isEmpty else { continue }
            if let match = agents.first(where: { $0.id == id }) { return match }
        }
        return agents.first
    }

    /// Every folder offered, recent ones first, once each.
    public var folders: [String] {
        var seen = Set<String>()
        return (recent + roots.flatMap(\.folders)).filter { seen.insert($0).inserted }
    }
}

public struct OptionChoice: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var description: String?

    public init(id: String, name: String, description: String? = nil) {
        self.id = id
        self.name = name
        self.description = description
    }
}

public struct AgentChoice: Codable, Hashable, Sendable, Identifiable {
    /// What requests name it by, such as `claude`.
    public var id: String
    public var name: String
    public var models: [OptionChoice]
    public var modelOption: String?
    public var defaultModel: String?
    public var thoughtLevels: [OptionChoice]
    public var thoughtOption: String?
    public var defaultThought: String?
    public var modes: [OptionChoice]
    public var modeOption: String?
    public var defaultMode: String?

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

    public init(
        id: String,
        name: String,
        models: [OptionChoice] = [],
        modelOption: String? = nil,
        defaultModel: String? = nil,
        thoughtLevels: [OptionChoice] = [],
        thoughtOption: String? = nil,
        defaultThought: String? = nil,
        modes: [OptionChoice] = [],
        modeOption: String? = nil,
        defaultMode: String? = nil
    ) {
        self.id = id
        self.name = name
        self.models = models
        self.modelOption = modelOption
        self.defaultModel = defaultModel
        self.thoughtLevels = thoughtLevels
        self.thoughtOption = thoughtOption
        self.defaultThought = defaultThought
        self.modes = modes
        self.modeOption = modeOption
        self.defaultMode = defaultMode
    }

    public init(from decoder: Decoder) throws {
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

/// `GET /api/v2/new/sources?cwd=`: what a new worktree of the folder's
/// repository may start from besides a new branch. A computer too old to
/// say answers 404, and offers only a new branch.
public struct NewSources: Codable, Hashable, Sendable {
    /// Local branches no checkout has, most recently committed first.
    public var branches: [String]
    public var bases: [Base]?

    public struct Base: Codable, Hashable, Sendable {
        public var name: String
        public var commit: String
        public var label: String { "\(name) · \(commit.prefix(8))" }
    }
    /// Checkouts of the repository no workspace has open.
    public var checkouts: [Checkout]
    /// Where its pull requests and issues are listed; `nil` when no
    /// `upstream` or `origin` remote names one.
    public var repository: Repository?

    public struct Checkout: Codable, Hashable, Sendable, Identifiable {
        public var path: String
        /// `nil` on a detached HEAD.
        public var branch: String?
        public var id: String { path }

        public init(path: String, branch: String? = nil) {
            self.path = path
            self.branch = branch
        }
    }

    public struct Repository: Codable, Hashable, Sendable {
        public var host: String
        public var owner: String
        public var repo: String

        public init(host: String, owner: String, repo: String) {
            self.host = host
            self.owner = owner
            self.repo = repo
        }
    }

    public init(branches: [String] = [], checkouts: [Checkout] = [], repository: Repository? = nil) {
        self.branches = branches
        self.checkouts = checkouts
        self.repository = repository
    }
}

/// `POST /api/v2/workspaces`: a workspace in `cwd`, on a worktree when
/// `branch` is not empty (a local branch is checked out as it is) or
/// `source` names one, with a chat running `agent` or a shell.
public struct NewWorkspaceRequest: Codable, Hashable, Sendable {
    public var cwd: String
    public var branch: String
    public var agent: String
    /// Sent once the chat is ready; empty sends nothing.
    public var prompt: String
    /// Opaque upload ids from `POST /api/v2/uploads`, attached to the first prompt.
    public var attachments: [String]?
    /// What the chat starts with, before the prompt goes.
    public var start: ChatStart?
    /// The Herdr session to open it in, as the computer's home names it;
    /// left out, it opens where the computer puts new workspaces.
    public var session: String?
    /// The workspace's name; left out, it is named for its folder or branch.
    public var title: String?
    /// Where the worktree comes from instead of `branch`.
    public var source: Source?
    /// What the first pane runs; left out, a chat.
    public var opens: Opens?
    public var backend: WorktreeBackend?
    public var base: String?
    public var terminal: String?
    /// A workspace of its own even when one is already in `cwd`, as a chat
    /// outside any project asks for; left out, a new workspace in a folder
    /// joins the one the computer keeps there.
    public var separate: Bool?
    /// What a chat looking for something a search missed may find
    /// (`AgentFind`); left out of every other request, and ignored by a
    /// computer too old for it.
    public var find: Find?
    public var task: IssueTask?

    public struct IssueTask: Codable, Hashable, Sendable {
        public let request: String
        public let repository: String
        public let number: UInt64
        public var creationID: String { "t" + request }

        public init(repository: String, number: UInt64) {
            self.request = UUID().uuidString.lowercased().replacingOccurrences(of: "-", with: "")
            self.repository = repository
            self.number = number
        }
    }

    public struct Find: Codable, Hashable, Sendable {
        /// One place a line, each ending in a `ScreenLink`.
        public var places: String
        /// A quick question (`AskQuestion`) rather than a search; left out
        /// of a search.
        public var ask: Bool?

        public init(places: String, ask: Bool? = nil) {
            self.places = places
            self.ask = ask
        }
    }

    /// A worktree the computer finds: a pull request of
    /// `NewSources.repository`, whose head it fetches, or a checkout
    /// `NewSources.checkouts` listed.
    public enum Source: Codable, Hashable, Sendable {
        case pull(number: Int, head: String, headOwner: String?)
        case checkout(path: String)

        private enum CodingKeys: String, CodingKey {
            case kind, number, head, path
            case headOwner = "head_owner"
        }

        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            switch try c.decode(String.self, forKey: .kind) {
            case "pull":
                self = try .pull(number: c.decode(Int.self, forKey: .number), head: c.decode(String.self, forKey: .head), headOwner: c.decodeIfPresent(String.self, forKey: .headOwner))
            case "checkout":
                self = try .checkout(path: c.decode(String.self, forKey: .path))
            default:
                throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "unknown source")
            }
        }

        public func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: CodingKeys.self)
            switch self {
            case let .pull(number, head, headOwner):
                try c.encode("pull", forKey: .kind)
                try c.encode(number, forKey: .number)
                try c.encode(head, forKey: .head)
                try c.encodeIfPresent(headOwner, forKey: .headOwner)
            case let .checkout(path):
                try c.encode("checkout", forKey: .kind)
                try c.encode(path, forKey: .path)
            }
        }
    }

    /// What the new workspace's first pane runs, as the desktop's "Opens in".
    public enum Opens: String, Codable, Hashable, Sendable {
        case chat, shell
    }

    public init(cwd: String, branch: String = "", agent: String, prompt: String = "", attachments: [String]? = nil, start: ChatStart? = nil, session: String? = nil, title: String? = nil, source: Source? = nil, opens: Opens? = nil, separate: Bool? = nil, find: Find? = nil,
                backend: WorktreeBackend? = nil, base: String? = nil, terminal: String? = nil) {
        self.cwd = cwd
        self.branch = branch
        self.agent = agent
        self.prompt = prompt
        self.attachments = attachments
        self.start = start
        self.session = session
        self.title = title
        self.source = source
        self.opens = opens
        self.backend = backend
        self.base = base
        self.terminal = terminal
        self.separate = separate
        self.find = find
    }

    /// Keep the checkout budget, then allow 90s for agent readiness and 30s for delivery and polling.
    public var shareCreationTimeout: Duration {
        terminal != nil && !prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? .seconds(210) : .seconds(90)
    }

    /// The name of a workspace in no project: the title typed, or else the
    /// first prompt's first line, shortened, as its home folder's name
    /// would say nothing of it; nil when both are blank. Tabs and other
    /// control characters, which the computer refuses in a name, become
    /// spaces, and runs of spaces one.
    public static func looseTitle(_ title: String, prompt: String) -> String? {
        let typed = plain(title)
        if !typed.isEmpty { return typed }
        let line = prompt.split(whereSeparator: \.isNewline).lazy
            .map { plain(String($0)) }
            .first { !$0.isEmpty }
        guard let line else { return nil }
        return clipped(line, to: looseTitleLength)
    }

    static let looseTitleLength = 40

    /// `line` in at most `limit` characters, ending in `…` when cut.
    static func clipped(_ line: String, to limit: Int) -> String {
        guard line.count > limit else { return line }
        return line.prefix(limit - 1).trimmingCharacters(in: .whitespaces) + "…"
    }

    /// `text` on one line, its control characters as spaces, and its words
    /// one space apart.
    static func plain(_ text: String) -> String {
        let spaced = String(String.UnicodeScalarView(text.unicodeScalars.map {
            CharacterSet.controlCharacters.contains($0) ? " " : $0
        }))
        return spaced.split(whereSeparator: \.isWhitespace).joined(separator: " ")
    }

    /// Keep namespaces and case, replacing characters the computer refuses.
    public static func branchText(_ text: String) -> String {
        var result = ""
        for scalar in text.unicodeScalars.prefix(200) {
            let allowed = scalar.isASCII && CharacterSet.alphanumerics.contains(scalar)
            let next = allowed || "_./-".unicodeScalars.contains(scalar) ? Character(scalar) : "-"
            if result.isEmpty && "-./".contains(next) { continue }
            if next == "/" && result.last == "/" { continue }
            if next == "." && (result.last == "." || result.last == "/") { continue }
            result.append(next)
        }
        return result
    }

    /// The daemon checks the branch properly; this only catches typos
    /// before the round trip.
    public static func plausibleBranch(_ name: String) -> Bool {
        let name = name.trimmingCharacters(in: .whitespaces)
        return !name.isEmpty && !name.contains(" ") && !name.contains("..") && !name.hasPrefix("-")
            && !name.hasSuffix("/") && !name.hasSuffix(".") && !name.hasSuffix(".lock")
    }

    /// Lowercase ASCII letters and digits, every other run one dash, at
    /// most `limit` long, as the desktop's `slug`.
    public static func branchSlug(_ text: String, limit: Int) -> String {
        var slug = ""
        var lastWasDash = false
        for scalar in text.unicodeScalars {
            if slug.count >= limit { break }
            if scalar.isASCII, CharacterSet.alphanumerics.contains(scalar) {
                slug.append(Character(scalar).lowercased())
                lastWasDash = false
            } else if !lastWasDash, !slug.isEmpty {
                slug.append("-")
                lastWasDash = true
            }
        }
        while slug.hasSuffix("-") { slug.removeLast() }
        return slug
    }

    public static func branch(title: String, proposal: String) -> String {
        let slug = branchSlug(title, limit: 60)
        return slug.isEmpty ? proposal : "worktree/\(slug)"
    }

    public static func proposedBranch(seed: UInt64 = .random(in: .min ... .max)) -> String {
        BranchProposal.generate(seed: seed)
    }
}

/// `POST /api/v2/workspaces/{workspace}/chats`.
public struct NewChatRequest: Codable, Hashable, Sendable {
    public var agent: String
    public var prompt: String
    /// Opaque upload ids from `POST /api/v2/uploads`, attached to the first prompt.
    public var attachments: [String]?
    /// What the chat starts with, before the prompt goes.
    public var start: ChatStart?

    public init(agent: String, prompt: String = "", attachments: [String]? = nil, start: ChatStart? = nil) {
        self.agent = agent
        self.prompt = prompt
        self.attachments = attachments
        self.start = start
    }
}

/// What creating answers: the chat's pane once its program reported in,
/// or `nil` when it was slow to start (it then appears on home later).
public struct Created: Codable, Hashable, Sendable {
    public var workspace: String?
    public var pane: String?
    /// Whether the first prompt went to the chat.
    public var prompted: Bool
    /// Whether the chat took what it was asked to start with; `nil` from a
    /// daemon too old to know the request's `start`, which ignored it.
    public var started: Bool?

    enum CodingKeys: String, CodingKey { case workspace, pane, prompted, started }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        workspace = try c.decodeIfPresent(String.self, forKey: .workspace)
        pane = try c.decodeIfPresent(String.self, forKey: .pane)
        prompted = try c.decodeIfPresent(Bool.self, forKey: .prompted) ?? false
        started = try c.decodeIfPresent(Bool.self, forKey: .started)
    }
}

/// What a background creation (`POST /api/v2/creations`) is doing, or how
/// it ended. A step a newer computer adds reads as `.working`.
public enum CreationStep: String, Codable, Hashable, Sendable {
    case fetching
    case checkingOut = "checking_out"
    case opening
    case startingChat = "starting_chat"
    case done
    case failed
    case working

    public init(from decoder: Decoder) throws {
        self = CreationStep(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .working
    }
}

/// What `POST /api/v2/creations` answers, at once.
public struct CreationAccepted: Codable, Hashable, Sendable {
    public var id: String
    public var step: CreationStep

    public init(id: String, step: CreationStep) {
        self.id = id
        self.step = step
    }
}

/// What `GET /api/v2/creations/{id}` answers.
public struct CreationStatus: Codable, Hashable, Sendable {
    public var step: CreationStep
    public var elapsedMs: UInt64
    /// Once `.done`.
    public var created: Created?
    /// Once `.failed`: what the form would have shown.
    public var error: String?

    enum CodingKeys: String, CodingKey {
        case step, created, error
        case elapsedMs = "elapsed_ms"
    }
}
