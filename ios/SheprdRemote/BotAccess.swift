import Foundation
import CryptoKit
import SheprdRemoteCore

enum BotBackend: String, CaseIterable, Codable, Identifiable, Sendable {
    case ollama
    case openai
    case anthropic
    case gemini
    case openrouter
    case openaiCompatible = "openai_compatible"
    case acp

    var id: String { rawValue }

    var label: String {
        switch self {
        case .ollama: "Ollama"
        case .openai: "OpenAI"
        case .anthropic: "Anthropic"
        case .gemini: "Gemini"
        case .openrouter: "OpenRouter"
        case .openaiCompatible: "OpenAI-compatible"
        case .acp: "ACP agent"
        }
    }

    var requiresKey: Bool {
        switch self {
        case .openai, .anthropic, .gemini, .openrouter: true
        case .ollama, .openaiCompatible, .acp: false
        }
    }

    var acceptsKey: Bool { self != .acp }

    var usesEndpoint: Bool { self == .ollama || self == .openaiCompatible }

    var modelPlaceholder: String {
        switch self {
        case .ollama: "Optional Ollama model (e.g. llama3.2)"
        case .openai: "OpenAI model (e.g. gpt-4.1-mini)"
        case .anthropic: "Anthropic model (e.g. claude-sonnet-4-20250514)"
        case .gemini: "Gemini model (e.g. gemini-2.5-flash)"
        case .openrouter: "OpenRouter model (e.g. anthropic/claude-sonnet-4)"
        case .openaiCompatible: "Model ID"
        case .acp: "Optional model override"
        }
    }
}

struct BotProfile: Codable, Sendable {
    var name = ""
    var backend: BotBackend = .ollama
    var model = ""
    var endpoint = ""
    var agent = ""
    var acpCommand: [String] = []
    var folder = ""
    var instructions = ""
    var skill = ""
    var memory = ""

    enum CodingKeys: String, CodingKey {
        case name, backend, model, endpoint, agent
        case acpCommand = "acp_command"
        case folder, instructions, skill, memory
    }

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? ""
        backend = try c.decodeIfPresent(BotBackend.self, forKey: .backend) ?? .ollama
        model = try c.decodeIfPresent(String.self, forKey: .model) ?? ""
        endpoint = try c.decodeIfPresent(String.self, forKey: .endpoint) ?? ""
        agent = try c.decodeIfPresent(String.self, forKey: .agent) ?? ""
        acpCommand = try c.decodeIfPresent([String].self, forKey: .acpCommand) ?? []
        folder = try c.decodeIfPresent(String.self, forKey: .folder) ?? ""
        instructions = try c.decodeIfPresent(String.self, forKey: .instructions) ?? ""
        skill = try c.decodeIfPresent(String.self, forKey: .skill) ?? ""
        memory = try c.decodeIfPresent(String.self, forKey: .memory) ?? ""
    }

    var hasTextBackend: Bool {
        switch backend {
        case .acp: !agent.isEmpty || !acpCommand.isEmpty
        case .openaiCompatible: !model.isEmpty && !endpoint.isEmpty
        case .ollama, .openai, .anthropic, .gemini, .openrouter: !model.isEmpty
        }
    }

    var backendSummary: String {
        switch backend {
        case .acp:
            let target = !acpCommand.isEmpty ? "custom ACP" : (agent.isEmpty ? "ACP" : agent)
            return model.isEmpty ? "ACP · \(target)" : "ACP · \(target) · \(model)"
        default:
            return model.isEmpty ? backend.label : "\(backend.label) · \(model)"
        }
    }
}

enum BotCommandTokens {
    static func parse(_ raw: String) -> [String] {
        var tokens: [String] = []
        var current = ""
        var quote: Character?
        var it = raw.makeIterator()
        var pending: Character?
        func nextChar() -> Character? {
            if let p = pending { pending = nil; return p }
            return it.next()
        }
        while let c = nextChar() {
            if let q = quote {
                if q == "\"" && c == "\\" {
                    if let next = nextChar() {
                        if next == "\"" || next == "\\" {
                            current.append(next)
                        } else {
                            current.append("\\")
                            pending = next
                        }
                    } else {
                        current.append("\\")
                    }
                } else if c == q {
                    quote = nil
                } else {
                    current.append(c)
                }
            } else if c == "\\" {
                if let next = nextChar() {
                    current.append(next)
                } else {
                    current.append("\\")
                }
            } else if c == "\"" || c == "'" {
                quote = c
            } else if c.isWhitespace {
                if !current.isEmpty { tokens.append(current); current = "" }
            } else {
                current.append(c)
            }
        }
        if !current.isEmpty { tokens.append(current) }
        return tokens
    }

    static func format(_ tokens: [String]) -> String {
        tokens.map { token in
            let needsQuotes = token.isEmpty || token.contains(where: { $0.isWhitespace || $0 == "\"" || $0 == "'" || $0 == "\\" })
            guard needsQuotes else { return token }
            let escaped = token
                .replacingOccurrences(of: "\\", with: "\\\\")
                .replacingOccurrences(of: "\"", with: "\\\"")
            return "\"\(escaped)\""
        }.joined(separator: " ")
    }
}

struct BotPage: Decodable, Sendable {
    struct Bot: Decodable, Identifiable, Sendable {
        let id: String
        let profile: BotProfile
    }
    struct Invitation: Decodable, Identifiable, Sendable {
        let id, label, brief: String
        let remaining: Int
        let expires: TimeInterval
        let accepted: Bool
    }
    struct Chat: Decodable, Identifiable, Sendable {
        struct Turn: Decodable, Identifiable, Sendable {
            let id, question, answer: String
        }
        let id: String
        let turns: [Turn]
    }
    struct ProviderStatus: Decodable, Sendable {
        let backend: BotBackend
        let configured: Bool
        let saved: Bool
    }
    struct AgentInfo: Decodable, Identifiable, Sendable {
        let id: String
        let name: String
        let installed: Bool
    }
    let revision, remaining: Int
    let accepted, busy: Bool
    let address: String
    let expires: TimeInterval
    let bots: [Bot]
    let invitations: [Invitation]
    let chats: [Chat]
    let providers: [ProviderStatus]
    let agents: [AgentInfo]

    enum CodingKeys: String, CodingKey {
        case revision, remaining, accepted, busy, address, expires, bots, invitations, chats, providers, agents
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        revision = try c.decode(Int.self, forKey: .revision)
        remaining = try c.decode(Int.self, forKey: .remaining)
        accepted = try c.decode(Bool.self, forKey: .accepted)
        busy = try c.decode(Bool.self, forKey: .busy)
        address = try c.decode(String.self, forKey: .address)
        expires = try c.decode(TimeInterval.self, forKey: .expires)
        bots = try c.decode([Bot].self, forKey: .bots)
        invitations = try c.decode([Invitation].self, forKey: .invitations)
        chats = try c.decode([Chat].self, forKey: .chats)
        providers = try c.decodeIfPresent([ProviderStatus].self, forKey: .providers) ?? []
        agents = try c.decodeIfPresent([AgentInfo].self, forKey: .agents) ?? []
    }
}

struct BotCommand: Encodable, Sendable {
    struct Chat: Encodable, Sendable {
        let op: String
        var revision: Int?
        var chat: String?
        var id: String?
        var text: String?
    }
    let op: String
    var bot: String?
    var revision: Int?
    var profile: BotProfile?
    var grant: String?
    var label: String?
    var key: String?
    var brief: String?
    var provider: BotBackend?
    var request: Chat?
}

/// A key dedicated to bot grants. It is never a computer pairing.
enum BotAccess {
    private struct Identity: Codable {
        let kind: Computer.KeyKind
        let data: Data
    }
    private struct Challenge: Decodable { let nonce: String }
    private struct Proof: Encodable {
        let grant, nonce, body, signature: String
    }

    private static func identity() throws -> DeviceKey {
        let account = "bots.signing.v1"
        if let data = try Keychain.read(account, group: nil) {
            let stored = try JSONDecoder().decode(Identity.self, from: data)
            return try DeviceKey(kind: stored.kind, data: stored.data)
        }
        let key = try DeviceKey.create()
        let stored = Identity(kind: key.kind, data: key.data)
        try Keychain.write(JSONEncoder().encode(stored), account: account, group: nil)
        return key
    }

    nonisolated static func publicKey() async throws -> String {
        try await Task.detached { Base64URL.encode(try identity().publicKey.x963Representation) }.value
    }

    static func request(_ invitation: String, _ action: BotCommand.Chat) async throws -> BotPage {
        let fields = invitation.split(whereSeparator: \.isWhitespace).map(String.init)
        guard fields.count == 3, let url = URLComponents(string: fields[0]),
              url.scheme == "https", url.host != nil, url.path.isEmpty,
              url.user == nil, url.password == nil, url.query == nil, url.fragment == nil,
              let pin = Fingerprint(fields[1]), let id = UUID(uuidString: fields[2])
        else { throw RemoteError.status(400, "Paste the complete invitation from the bot owner.") }
        let client = RemoteClient(origin: fields[0], fingerprint: pin)
        let grant = id.uuidString.lowercased()
        let challenge: Challenge = try await client.send("POST", "/api/v2/bots/challenge")
        let body = String(decoding: try JSONEncoder().encode(action), as: UTF8.self)
        let bytes = Data("sheprd-bot-v1\n\(grant)\n\(challenge.nonce)\n\(body)".utf8)
        let signature = try identity().signature(for: bytes)
        let proof = Proof(grant: grant, nonce: challenge.nonce, body: body, signature: Base64URL.encode(signature.rawRepresentation))
        return try await client.send("POST", "/api/v2/bots/recipient", body: proof, timeout: 65)
    }
}
