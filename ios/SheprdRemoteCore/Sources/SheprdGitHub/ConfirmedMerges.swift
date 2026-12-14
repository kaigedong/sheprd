import Foundation

extension PullRequestTarget {
    private var repositoryKey: String { "\(host.name)/\(owner)/\(repo)".lowercased() }

    public func methodKey(login: String?) -> String? {
        guard let login, !login.isEmpty else { return nil }
        return "merge-method/\(login.lowercased())/\(repositoryKey)"
    }

    fileprivate var mergeKey: String { "\(repositoryKey)#\(number)" }
}

/// A short history of confirmed writes, independent of refresh order.
public struct ConfirmedMerges: Sendable {
    private var keys: [String] = []
    public init() {}
    public var isEmpty: Bool { keys.isEmpty }

    public mutating func record(_ target: PullRequestTarget) {
        guard !contains(target) else { return }
        if keys.count == 128 { keys.removeFirst() }
        keys.append(target.mergeKey)
    }

    public func contains(_ target: PullRequestTarget) -> Bool { keys.contains(target.mergeKey) }

    public func applying(to lists: PullRequestLists) -> PullRequestLists {
        guard !keys.isEmpty else { return lists }
        func apply(_ pull: GitHubSearchPull) -> GitHubSearchPull {
            guard contains(.init(host: pull.host, owner: pull.owner, repo: pull.repo, number: pull.number)) else { return pull }
            var updated = pull
            updated.state = .merged
            updated.isDraft = false
            return updated
        }
        var updated = lists
        updated.mine = lists.mine.map(apply)
        updated.reviewRequested = lists.reviewRequested.map(apply)
        return updated
    }
}

extension PullRequestMergeMethod {
    public static func lastUsed(_ value: String?, allowed: [Self]) -> Self? {
        guard let value, let method = Self(rawValue: value), allowed.contains(method) else { return nil }
        return method
    }
}
