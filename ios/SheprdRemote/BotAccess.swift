import Foundation
import CryptoKit
import SheprdRemoteCore

struct BotProfile: Codable, Sendable {
    var name = ""
    var model = ""
    var agent = ""
    var folder = ""
    var instructions = ""
    var skill = ""
    var memory = ""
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
    let revision, remaining: Int
    let accepted, busy: Bool
    let address: String
    let expires: TimeInterval
    let bots: [Bot]
    let invitations: [Invitation]
    let chats: [Chat]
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
