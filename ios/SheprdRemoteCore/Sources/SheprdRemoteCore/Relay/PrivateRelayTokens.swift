import Foundation

/// The private relays the person added on this phone with a listen token,
/// kept in the phone's keychain and shared, whole, with each paired
/// computer (`PUT /api/relay/shared`), which then listens there too. The
/// phone never uses a token itself: dialing a relay needs none.
public struct PrivateRelayTokens: Codable, Equatable, Sendable {
    /// The shortest and longest token a relay takes, as the computer
    /// checks it (`ListenToken`).
    public static let minToken = 16
    public static let maxToken = 255
    /// The most relays one phone may share, as a computer keeps them
    /// (`MAX_RELAYS`).
    public static let limit = 16

    /// Tokens by relay, as `RelayEndpoint` writes it.
    public private(set) var tokens: [String: String]

    public init(_ tokens: [String: String] = [:]) {
        self.tokens = tokens
    }

    public init(from decoder: any Decoder) throws {
        tokens = try decoder.singleValueContainer().decode([String: String].self)
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(tokens)
    }

    /// `text`, trimmed, when a relay would take it as a listen token: 16
    /// to 255 bytes of printable ASCII without spaces.
    public static func token(_ text: String) -> String? {
        let token = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard (minToken ... maxToken).contains(token.utf8.count),
              token.utf8.allSatisfy({ (0x21 ... 0x7E).contains($0) })
        else { return nil }
        return token
    }

    public enum Refusal: Error, Equatable {
        /// Not a listen token a relay would take.
        case token
        /// A token goes to a relay only over TLS.
        case insecure
        /// `limit` private relays are kept already.
        case full
    }

    /// Keeps `token` for `relay`, replacing one it had.
    public mutating func set(_ token: String, for relay: RelayEndpoint) throws(Refusal) {
        guard relay.secure else { throw .insecure }
        guard let token = Self.token(token) else { throw .token }
        let key = relay.description
        guard tokens[key] != nil || tokens.count < Self.limit else { throw .full }
        tokens[key] = token
    }

    /// Forgets `relay`'s token. Answers whether it had one.
    @discardableResult
    public mutating func remove(_ relay: RelayEndpoint) -> Bool {
        tokens.removeValue(forKey: relay.description) != nil
    }

    public func token(for relay: RelayEndpoint) -> String? {
        tokens[relay.description]
    }

    /// What a computer is sent: every private relay, and its token.
    public var offer: Offer {
        offer(including: [])
    }

    /// The phone replaces its whole offer on every update. Keep private
    /// tokens alongside any extra relays approved for just this pairing.
    public func offer(including additional: [RelayEndpoint]) -> Offer {
        var relays = tokens.keys.sorted()
        for endpoint in additional where endpoint.secure && relays.count < Self.limit {
            if !relays.contains(endpoint.description) { relays.append(endpoint.description) }
        }
        return Offer(relays: relays, tokens: tokens)
    }

    /// `PUT /api/relay/shared`'s body. An empty one withdraws what this
    /// phone shared before.
    public struct Offer: Codable, Equatable, Sendable {
        public let relays: [String]
        public let tokens: [String: String]
    }
}
