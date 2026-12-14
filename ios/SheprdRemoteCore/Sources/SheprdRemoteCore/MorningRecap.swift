import CryptoKit
import Foundation

/// Compare the workspace badges on return with those on leaving. Home has
/// status, not check results or a timeline. Persist only digests, never URLs.
public struct MorningRecap: Codable, Equatable, Sendable {
    public static let delay: TimeInterval = 4 * 3600

    public struct Item: Equatable, Sendable, Identifiable {
        public let pull: AlertPullRequest
        public let tone: Home.PullRequest.Tone
        public let desktopSeen: UInt64?
        public var id: String { pull.url.absoluteString.lowercased() }

        public init?(_ badge: Home.PullRequest, desktopSeen: UInt64?) {
            guard [.attention, .held, .ready].contains(badge.tone),
                  let pull = AlertPullRequest(badge.url), pull.number == badge.number else { return nil }
            self.pull = pull
            tone = badge.tone
            self.desktopSeen = desktopSeen
        }

        fileprivate var digest: Data {
            Data(SHA256.hash(data: Data("\(id) \(tone.rawValue)".utf8)))
        }
    }

    private struct Snapshot: Codable, Equatable, Sendable {
        let date: Date
        let badges: Set<Data>
    }

    private var left: Snapshot?
    private var baseline: Snapshot?
    // Reconnecting computers contribute until the deadline, whether or
    // not Home is visible. After that only previously collected badges qualify.
    private var collectUntil: Date?
    private var offered: Set<Data>?
    public private(set) var snoozedUntil: Date?
    public private(set) var seen = false
    public private(set) var animated = false
    public var since: Date? { baseline?.date }

    public init() {}

    public mutating func leave(at now: Date, items: [Item]) {
        left = Snapshot(date: now, badges: Set(items.map(\.digest)))
        if seen && snoozedUntil == nil { baseline = nil }
    }

    public mutating func resume(at now: Date) {
        if snoozedUntil == nil, let left, now.timeIntervalSince(left.date) >= Self.delay {
            baseline = left
            collectUntil = now.addingTimeInterval(120)
            offered = nil
            animated = false
            seen = false
        }
        left = nil
        if let until = snoozedUntil, now >= until {
            snoozedUntil = nil
            seen = false
            animated = false
        }
    }

    public mutating func collect(_ items: [Item], at now: Date) {
        guard now <= (collectUntil ?? .distantPast) else { return }
        let eligible = eligibleChanges(in: items, at: now)
        guard !eligible.isEmpty else { return }
        offered = (offered ?? []).union(eligible.map(\.digest))
    }

    public mutating func present(opened: Bool = false) {
        animated = true
        if opened { seen = true }
    }

    public mutating func later(at now: Date) { snoozedUntil = now.addingTimeInterval(Self.delay) }

    public func changes(in items: [Item], at now: Date = .now) -> [Item] {
        guard snoozedUntil == nil else { return [] }
        return eligibleChanges(in: items, at: now)
    }

    // A reminder hides the recap while the remaining computers reconnect.
    private func eligibleChanges(in items: [Item], at now: Date) -> [Item] {
        guard let baseline else { return [] }
        let collecting = now <= (collectUntil ?? .distantPast)
        var known = Set<String>()
        let reviewed = Set(items.compactMap { item -> String? in
            guard let seen = item.desktopSeen, Double(seen) >= baseline.date.timeIntervalSince1970 else { return nil }
            return item.id
        })
        return items.filter {
            let digest = $0.digest
            return !reviewed.contains($0.id) && !baseline.badges.contains(digest)
                && (collecting || offered?.contains(digest) == true)
                && known.insert($0.id).inserted
        }.sorted { $0.tone != .ready && $1.tone == .ready }
    }
}
