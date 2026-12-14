import Foundation

/// What a chat says about the link to its computer while it isn't live.
public struct ChatLinkNotice: Equatable, Sendable {
    public enum Kind: Sendable { case reconnecting, blocked, unpaired }
    public let kind: Kind
    public let title: String
    public let detail: String?

    /// Keep one grace period across retries, even when the failure reason changes.
    public init?(_ status: LinkStatus?, computer: String) {
        switch status {
        case .connecting, .offline:
            kind = .reconnecting
            title = "Reconnecting to \(computer)…"
            detail = nil
        case .relayBanned:
            kind = .blocked
            title = "Can't reach \(computer)"
            detail = "The relay banned this network address."
        case .revoked:
            kind = .unpaired
            title = "\(computer) unpaired this phone"
            detail = "Pair again to send prompts."
        case .online, .outdated, nil:
            return nil
        }
    }

    public func visible(afterGrace: Bool) -> Bool {
        kind != .reconnecting || afterGrace
    }
}
