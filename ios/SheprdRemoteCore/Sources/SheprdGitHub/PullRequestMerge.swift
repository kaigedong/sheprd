import Foundation

/// GitHub's `PullRequestMergeMethod`.
public enum PullRequestMergeMethod: String, Hashable, Sendable, CaseIterable, Identifiable {
    case merge = "MERGE"
    case squash = "SQUASH"
    case rebase = "REBASE"

    public var id: String { rawValue }

    /// The button GitHub's page shows for it.
    public var title: String {
        switch self {
        case .merge: "Create a merge commit"
        case .squash: "Squash and merge"
        case .rebase: "Rebase and merge"
        }
    }
}

extension PullRequestDetail {
    /// What merging the pull request takes, as the detail read found it.
    public struct Merge: Hashable, Sendable {
        /// The head commit the merge must still find, so a push made after
        /// the screen read it is never merged unseen.
        public var headOid: String
        public var baseOid: String?
        public var commitCount: Int?
        public var mergeable: GitHubPullRequest.Mergeable
        public var state: GitHubPullRequest.MergeState
        public var inMergeQueue: Bool
        /// Whether the account that read it may write to the repository.
        public var viewerCanMerge: Bool
        /// The methods the repository allows, the account's usual one first.
        public var methods: [PullRequestMergeMethod]

        public init(
            headOid: String,
            baseOid: String? = nil,
            commitCount: Int? = nil,
            mergeable: GitHubPullRequest.Mergeable,
            state: GitHubPullRequest.MergeState,
            inMergeQueue: Bool = false,
            viewerCanMerge: Bool,
            methods: [PullRequestMergeMethod]
        ) {
            self.headOid = headOid
            self.baseOid = baseOid
            self.commitCount = commitCount
            self.mergeable = mergeable
            self.state = state
            self.inMergeQueue = inMergeQueue
            self.viewerCanMerge = viewerCanMerge
            self.methods = methods
        }

        /// The allowed methods, `preferred` first when it is one of them.
        static func methods(
            merge: Bool, squash: Bool, rebase: Bool, preferred: PullRequestMergeMethod?
        ) -> [PullRequestMergeMethod] {
            var allowed = PullRequestMergeMethod.allCases.filter { method in
                switch method {
                case .merge: merge
                case .squash: squash
                case .rebase: rebase
                }
            }
            if let preferred, let index = allowed.firstIndex(of: preferred) {
                allowed.insert(allowed.remove(at: index), at: 0)
            }
            return allowed
        }
    }

    /// Why an open pull request cannot be merged from the phone yet.
    public enum MergeBlocker: Hashable, Sendable {
        case draft
        case queued
        case conflicts
        case behind
        case blocked
        case checking
        case noMethod

        public var reason: String {
            switch self {
            case .draft: "This pull request is still a draft."
            case .queued: "Waiting in the merge queue."
            case .conflicts: "This branch has conflicts to resolve."
            case .behind: "This branch is behind its base and must be updated first."
            case .blocked: "Required reviews or checks have not passed yet."
            case .checking: "GitHub is still checking whether it can merge."
            case .noMethod: "The repository allows no merge method."
            }
        }
    }

    /// Whether the merge card shows: an open pull request the reading
    /// account may merge.
    public var offersMerge: Bool {
        state == .open && merge?.viewerCanMerge == true && !(merge?.headOid.isEmpty ?? true)
    }

    /// Whether this reading still has the head commit `confirmed` had when
    /// someone chose to merge it, so a push read in between is never
    /// merged unseen.
    public func hasSameHead(as confirmed: PullRequestDetail) -> Bool {
        guard let head = merge?.headOid, !head.isEmpty else { return false }
        return head == confirmed.merge?.headOid && id == confirmed.id
    }

    /// `self`, read again, as the screen keeps it: a merge is final, so an
    /// answer GitHub prepared before `previous` was merged never shows it
    /// open again.
    public func keepingMerge(of previous: PullRequestDetail) -> PullRequestDetail {
        guard previous.state == .merged, state != .merged, previous.id == id else { return self }
        var kept = self
        kept.state = .merged
        return kept
    }

    /// What stops merging now; nil when it can merge.
    public var mergeBlocker: MergeBlocker? {
        guard let merge else { return .checking }
        if isDraft || merge.state == .draft { return .draft }
        if merge.inMergeQueue { return .queued }
        if merge.mergeable == .conflicting || merge.state == .dirty { return .conflicts }
        switch merge.state {
        case .behind: return .behind
        case .blocked: return .blocked
        case .unknown: return .checking
        case .clean, .unstable, .hasHooks, .draft, .dirty: break
        }
        if merge.mergeable == .unknown { return .checking }
        if merge.methods.isEmpty { return .noMethod }
        return nil
    }
}

/// Fences detail reads against a merge: a read begun before the merge
/// was accepted is dropped when it lands, however late.
public struct PullRequestReadFence: Equatable, Sendable {
    private var epoch = 0

    public init() {}

    /// Taken when a read starts.
    public struct Token: Equatable, Sendable {
        fileprivate let epoch: Int
    }

    public func begin() -> Token {
        Token(epoch: epoch)
    }

    /// Whether a read started with `token` may still be shown.
    public func accepts(_ token: Token) -> Bool {
        token.epoch == epoch
    }

    /// Drops every read in flight.
    public mutating func invalidate() {
        epoch += 1
    }
}

/// The GraphQL mutation merging a pull request at the head commit the
/// screen showed. Identifiers travel as variables, never interpolated.
struct PullRequestMergeMutation: Sendable, Equatable {
    var pullRequestId: String
    var method: PullRequestMergeMethod
    var headOid: String

    var body: Data {
        get throws {
            let variables: [String: Any] = ["id": pullRequestId, "method": method.rawValue, "oid": headOid]
            return try JSONSerialization.data(withJSONObject: ["query": Self.text, "variables": variables], options: [.sortedKeys])
        }
    }

    static let text = """
    mutation($id: ID!, $method: PullRequestMergeMethod!, $oid: GitObjectID) {
      mergePullRequest(input: { pullRequestId: $id, mergeMethod: $method, expectedHeadOid: $oid }) {
        pullRequest { state }
      }
    }
    """

    /// A full or abbreviated commit id: hex only.
    static func validOid(_ oid: String) -> Bool {
        (7...64).contains(oid.count) && oid.allSatisfy(\.isHexDigit)
    }
}

/// What GitHub made of a merge it was asked for.
public enum PullRequestMergeOutcome: Hashable, Sendable {
    /// The pull request's state afterwards.
    case merged(GitHubPullRequest.State)
    /// GitHub refused it, saying why (cleaned and bounded).
    case refused(String)
}

/// Reading a `PullRequestMergeMutation`'s answer.
enum PullRequestMergeAnswer {
    static let messageLimit = 300

    static func parse(_ response: GitHubResponse, now: Date) throws(GitHubError) -> PullRequestMergeOutcome {
        guard let answer = try? JSONDecoder().decode(Answer.self, from: response.body) else { throw .malformed }
        if let state = answer.data?.mergePullRequest?.pullRequest?.state {
            guard state == "MERGED" else {
                return .refused("GitHub hasn’t confirmed the merge. Check its status before retrying.")
            }
            return .merged(.merged)
        }
        let errors = answer.errors ?? []
        guard !errors.isEmpty else { throw .malformed }
        // Refusals about the account go back to be told apart and retried;
        // GitHub's other refusals (conflicts, protections, a moved head)
        // are said as GitHub says them.
        let types = Set(errors.compactMap(\.type))
        if types.contains("RATE_LIMITED") || types.contains("FORBIDDEN") || types.contains("NOT_FOUND")
            || response.header("x-github-sso") != nil {
            throw PullRequestAnswer.failure(errors.map { .init(type: $0.type) }, response: response, now: now)
        }
        let message = errors.compactMap(\.message).map(PullRequestAnswer.clean).first { !$0.isEmpty }
        guard let message else { throw .malformed }
        return .refused(String(message.prefix(messageLimit)))
    }

    private struct Answer: Decodable {
        var data: DataField?
        var errors: [Failure]?

        struct DataField: Decodable {
            var mergePullRequest: Payload?
        }

        struct Payload: Decodable {
            var pullRequest: Node?
        }

        struct Node: Decodable {
            var state: String?
        }

        struct Failure: Decodable {
            var type: String?
            var message: String?
        }
    }
}

/// Why merging a pull request failed.
public enum PullRequestMergeError: Error, Equatable, Sendable, LocalizedError {
    case noAccount
    case forbidden
    case ssoRequired
    case rateLimited
    /// GitHub refused, saying why.
    case refused(String)
    case failed

    public var errorDescription: String? {
        switch self {
        case .noAccount: "Sign in to GitHub or share a computer's sign-in to merge."
        case .forbidden: "GitHub did not allow merging with this sign-in."
        case .ssoRequired: "Authorize SSO for this organization on GitHub to merge."
        case .rateLimited: "GitHub rate limit reached. Try again later."
        case let .refused(message): message
        case .failed: "Could not merge. Pull to refresh and try again."
        }
    }

    init(_ error: GitHubError) {
        switch error {
        case .unauthorized: self = .noAccount
        case .forbidden: self = .forbidden
        case .ssoRequired: self = .ssoRequired
        case .rateLimited: self = .rateLimited
        case .notFound, .status, .malformed, .tooLarge, .location, .ambiguous: self = .failed
        }
    }
}

extension GitHubAPI {
    /// Merges the pull request `pullRequestId` with `method`, only while
    /// its head is still `headOid`.
    public func mergePullRequest(
        host: GitHubHost,
        pullRequestId: String,
        method: PullRequestMergeMethod,
        headOid: String,
        token: GitHubToken
    ) async throws -> PullRequestMergeOutcome {
        guard !PullRequestDetailAnswer.nodeID(pullRequestId).isEmpty, PullRequestMergeMutation.validOid(headOid) else {
            throw GitHubError.malformed
        }
        var request = GitHubHTTP.request(host.graphQL, token: token, method: "POST")
        request.httpBody = try PullRequestMergeMutation(pullRequestId: pullRequestId, method: method, headOid: headOid).body
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let response = try await send(request, host: host, limit: .whole(max: Self.graphQLLimit))
        guard response.status == 200 else { throw GitHubHTTP.failure(response, now: now()) }
        do {
            return try PullRequestMergeAnswer.parse(response, now: now())
        } catch {
            if case let .rateLimited(until) = error { paused[host] = until }
            throw error
        }
    }
}

extension PullRequestReader {
    /// Merges `detail` at the head commit it was read with, as `asLogin`,
    /// so a fallback never merges with a different GitHub account.
    public func merge(
        _ detail: PullRequestDetail,
        method: PullRequestMergeMethod,
        host: GitHubHost,
        asLogin: String? = nil,
        verifying target: PullRequestTarget? = nil,
        snapshot: HostedReview? = nil,
        source: Lenders
    ) async -> Result<GitHubPullRequest.State, PullRequestMergeError> {
        guard let headOid = detail.merge?.headOid else { return .failure(.failed) }
        let id = detail.id
        let result = await mutate(host: host, asLogin: asLogin, source: source) { api, token in
            if let target {
                guard target.host == host, target.number == detail.number, asLogin?.isEmpty == false else {
                    throw GitHubError.forbidden
                }
                let fresh = try await api.pullRequestDetail(
                    host: host, owner: target.owner, repo: target.repo, number: target.number, token: token
                )
                if let snapshot {
                    let current = try await api.hostedReview(target, token: token)
                    guard current.matchesRevision(snapshot), !current.pending, current.id == id,
                          current.head == headOid, current.baseOid == detail.merge?.baseOid else {
                        return PullRequestMergeOutcome.refused("The account or revision changed. Review again.")
                    }
                }
                guard fresh.hasSameHead(as: detail), fresh.merge?.baseOid == detail.merge?.baseOid, fresh.baseRef == detail.baseRef, fresh.offersMerge,
                      fresh.mergeBlocker == nil, fresh.merge?.methods.contains(method) == true,
                      fresh.merge?.state == detail.merge?.state else {
                    return PullRequestMergeOutcome.refused("Merge conditions changed. Refresh and confirm again.")
                }
            }
            try Task.checkCancellation()
            return try await api.mergePullRequest(host: host, pullRequestId: id, method: method, headOid: headOid, token: token)
        }
        switch result {
        case let .success(.merged(state)): return .success(state)
        case let .success(.refused(message)): return .failure(.refused(message))
        case let .failure(error): return .failure(PullRequestMergeError(error))
        }
    }
}
