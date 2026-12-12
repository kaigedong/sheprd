import Foundation

/// Read-only session sharing, as a computer's daemon offers it at
/// `/api/v2/chat/{pane}/share` (`web::share`), the same host service as the
/// desktop's Share this session dialog (`docs/session-sharing/`).
public enum SessionShare {
    /// Whether a share streams live from this computer or uploads an encrypted
    /// static snapshot to the relay.
    public enum Mode: String, Codable, CaseIterable, Sendable {
        case live
        case `static`
    }

    /// How much of the conversation guests see.
    public enum History: String, Codable, CaseIterable, Sendable {
        case fromNow = "from_now"
        case all
    }

    /// The image a link shows where it is posted.
    public enum Card: String, Codable, CaseIterable, Sendable {
        case none
        case activity
        case transcript
    }

    /// The lengths the desktop offers for live shares, in seconds.
    public static let lifetimes: [Int] = [15 * 60, 60 * 60, 6 * 60 * 60, 12 * 60 * 60]

    /// Candidate static snapshot lengths, filtered to the relay's advertised maximum.
    private static let staticCandidates: [Int] = [
        5 * 60, 15 * 60, 30 * 60, 60 * 60,
        6 * 60 * 60, 12 * 60 * 60, 24 * 60 * 60,
        3 * 24 * 60 * 60, 7 * 24 * 60 * 60,
    ]

    /// Up to four static snapshot durations capped at `maxSecs`, always including `maxSecs`.
    public static func staticLifetimes(maxSecs: Int) -> [Int] {
        guard maxSecs > 0 else { return [] }
        var fitting = staticCandidates.filter { $0 <= maxSecs }
        if fitting.isEmpty {
            return [maxSecs]
        }
        if fitting.last != maxSecs {
            fitting.append(maxSecs)
        }
        if fitting.count <= 4 {
            return fitting
        }
        if maxSecs == 24 * 60 * 60 {
            return [15 * 60, 60 * 60, 6 * 60 * 60, 24 * 60 * 60]
        }
        let last = fitting[fitting.count - 1]
        var chosen: [Int] = []
        for idx in [0, fitting.count / 3, (fitting.count * 2) / 3] {
            let val = fitting[idx]
            if !chosen.contains(val) && val < last {
                chosen.append(val)
            }
        }
        chosen.append(last)
        return chosen
    }

    /// How long a previewed card token stays usable before the client refreshes it.
    /// The daemon holds approved tokens for 15 minutes; refreshing a minute early
    /// avoids submitting a token that expires in transit.
    public static let cardTokenLifetime: TimeInterval = 14 * 60

    /// Tracks a single-use, time-limited card token returned by a preview.
    public struct CardApproval: Equatable, Sendable {
        public let token: String
        public let fetchedAt: Date
        public var consumed: Bool

        public init(token: String, fetchedAt: Date, consumed: Bool = false) {
            self.token = token
            self.fetchedAt = fetchedAt
            self.consumed = consumed
        }

        /// The token to send when creating a share, or `nil` once it has been
        /// consumed or aged past `SessionShare.cardTokenLifetime`.
        public func usableToken(at now: Date = .now) -> String? {
            guard !consumed, !token.isEmpty,
                  now.timeIntervalSince(fetchedAt) < SessionShare.cardTokenLifetime else {
                return nil
            }
            return token
        }
    }

    /// What the person chose for a share, sent for its preview and to create it.
    public struct Choice: Codable, Equatable, Sendable {
        /// Only sent when the host supports choosing a destination.
        public var relay: String?
        public var mode: Mode
        public var history: History
        public var includeTools: Bool
        public var card: Card
        public var lifetimeSecs: Int
        /// The previewed card to publish, named by its preview.
        public var cardToken: String?

        public init(mode: Mode = .live, history: History = .fromNow, includeTools: Bool = false,
                    card: Card = .transcript, lifetimeSecs: Int = 60 * 60, cardToken: String? = nil) {
            self.mode = mode
            self.history = history
            self.includeTools = includeTools
            self.card = card
            self.lifetimeSecs = lifetimeSecs
            self.cardToken = cardToken
        }

        /// Pin the initial destination across refreshes. An unavailable selection
        /// needs a new choice, never an implicit switch to another relay.
        public mutating func updateRelay(from overview: Overview) {
            if relay == nil, overview.relays != nil { relay = overview.relay }
        }

        public func relayReady(in overview: Overview) -> Bool {
            guard let checked = overview.relay else { return false }
            if overview.relays == nil { return relay == nil }
            return relay == checked && overview.availableRelays.contains(checked)
        }

        public func lifetimes(in overview: Overview?) -> [Int] {
            if mode == .live { return SessionShare.lifetimes }
            guard let overview, relayReady(in: overview), let limit = overview.staticShareMaxSecs else {
                return []
            }
            return SessionShare.staticLifetimes(maxSecs: limit)
        }

        public mutating func clampLifetime(in overview: Overview?) {
            let options = lifetimes(in: overview)
            guard !options.contains(lifetimeSecs) else { return }
            lifetimeSecs = options.last(where: { $0 <= lifetimeSecs }) ?? options.first ?? lifetimeSecs
        }

        enum CodingKeys: String, CodingKey {
            case relay, mode, history, card
            case includeTools = "include_tools"
            case lifetimeSecs = "lifetime_secs"
            case cardToken = "card_token"
        }
    }

    /// One active share; never carries its link.
    public struct Summary: Codable, Equatable, Identifiable, Sendable {
        public let share: UUID
        public let pane: String
        public let mode: Mode
        public let history: History
        public let includeTools: Bool
        public let createdMs: UInt64
        public let expiresMs: UInt64
        public let relay: String
        public let card: Card
        /// Guests reading it now.
        public let viewers: Int

        public var id: UUID { share }
        public var expires: Date { Date(timeIntervalSince1970: Double(expiresMs) / 1000) }

        public init(share: UUID, pane: String, mode: Mode = .live, history: History,
                    includeTools: Bool, createdMs: UInt64, expiresMs: UInt64, relay: String,
                    card: Card, viewers: Int) {
            self.share = share
            self.pane = pane
            self.mode = mode
            self.history = history
            self.includeTools = includeTools
            self.createdMs = createdMs
            self.expiresMs = expiresMs
            self.relay = relay
            self.card = card
            self.viewers = viewers
        }

        enum CodingKeys: String, CodingKey {
            case share, pane, mode, history, relay, card, viewers
            case includeTools = "include_tools"
            case createdMs = "created_ms"
            case expiresMs = "expires_ms"
        }

        public init(from decoder: Decoder) throws {
            let values = try decoder.container(keyedBy: CodingKeys.self)
            share = try values.decode(UUID.self, forKey: .share)
            pane = try values.decode(String.self, forKey: .pane)
            mode = try values.decodeIfPresent(Mode.self, forKey: .mode) ?? .live
            history = try values.decode(History.self, forKey: .history)
            includeTools = try values.decode(Bool.self, forKey: .includeTools)
            createdMs = try values.decode(UInt64.self, forKey: .createdMs)
            expiresMs = try values.decode(UInt64.self, forKey: .expiresMs)
            relay = try values.decode(String.self, forKey: .relay)
            card = try values.decodeIfPresent(Card.self, forKey: .card) ?? .none
            viewers = try values.decodeIfPresent(Int.self, forKey: .viewers) ?? 0
        }
    }

    /// What the share screen opens with.
    public struct Overview: Codable, Equatable, Sendable {
        /// Older hosts report only their default relay.
        public let relays: [String]?
        public var availableRelays: [String] { relays ?? [relay].compactMap { $0 } }

        /// Saved relays first, in Settings order. A phone-only relay needs
        /// explicit enrollment on this computer before it can host a link.
        public func destinations(saved: [RelayEndpoint], removed: Set<RelayEndpoint>) -> [String] {
            var seen = removed
            return (saved + availableRelays.compactMap(RelayEndpoint.init)).compactMap { endpoint in
                guard endpoint.secure, seen.insert(endpoint).inserted else { return nil }
                return endpoint.description
            }
        }

        /// The relay whose capabilities were checked, or nil if unavailable.
        public let relay: String?
        /// Maximum static snapshot duration advertised by `relay`, in seconds.
        public let staticShareMaxSecs: Int?
        public let active: [Summary]

        public init(relay: String?, relays: [String]? = nil, staticShareMaxSecs: Int? = nil, active: [Summary]) {
            self.relays = relays
            self.relay = relay
            self.staticShareMaxSecs = staticShareMaxSecs
            self.active = active
        }

        enum CodingKeys: String, CodingKey {
            case relay, relays, active
            case staticShareMaxSecs = "static_share_max_secs"
        }
    }

    /// One message a guest would see.
    public struct PreviewEntry: Codable, Equatable, Sendable {
        public enum Role: String, Codable, Sendable { case agent, tool, user }
        public let role: Role
        public let text: String
    }

    /// The link-preview image, drawn by the computer.
    public struct CardImage: Codable, Equatable, Sendable {
        /// The PNG, in standard base64.
        public let png: String
        public let width: Int
        public let height: Int
        /// Names this exact image for the create request.
        public let token: String?

        public var data: Data? { Data(base64Encoded: png) }
    }

    /// Exactly what a guest would see under a choice.
    public struct Preview: Codable, Equatable, Sendable {
        public let entries: [PreviewEntry]
        public let truncated: Bool
        public let totalEntries: Int
        public let card: CardImage?

        enum CodingKeys: String, CodingKey {
            case entries, truncated, card
            case totalEntries = "total_entries"
        }
    }

    /// A new share and its one-time link.
    public struct Created: Codable, Equatable, Sendable {
        public let share: Summary
        public let grant: UUID
        public let link: String
    }
}
