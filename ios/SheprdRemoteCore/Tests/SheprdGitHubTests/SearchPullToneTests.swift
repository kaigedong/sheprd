import Testing
@testable import SheprdGitHub

/// The badge a listed pull request gets where only a search knows it, such
/// as the chat's Activity sheet.
struct SearchPullToneTests {
    private static func pull(
        state: GitHubPullRequest.State = .open, draft: Bool = false,
        review: GitHubPullRequest.ReviewDecision = .none, checks: GitHubSearchPull.CheckCounts = .init()
    ) throws -> GitHubSearchPull {
        let host = try #require(GitHubHost("github.com"))
        return GitHubSearchPull(host: host, owner: "o", repo: "r", number: 1, title: "t", state: state, isDraft: draft,
                                reviewDecision: review, headRefName: "b", checks: checks)
    }

    @Test func lifecycleComesFirst() throws {
        #expect(try Self.pull(state: .merged, checks: .init(failing: 1)).tone == .merged)
        #expect(try Self.pull(state: .closed).tone == .attention)
        #expect(try Self.pull(draft: true, checks: .init(failing: 1)).tone == .other)
    }

    @Test func failingChecksOrRequestedChangesNeedAttention() throws {
        #expect(try Self.pull(review: .approved, checks: .init(failing: 1, passed: 4)).tone == .attention)
        #expect(try Self.pull(review: .changesRequested, checks: .init(passed: 4)).tone == .attention)
    }

    @Test func runningChecksOrADueReviewWait() throws {
        #expect(try Self.pull(review: .approved, checks: .init(pending: 1, passed: 3)).tone == .waiting)
        #expect(try Self.pull(review: .reviewRequired, checks: .init(passed: 4)).tone == .waiting)
    }

    @Test func greenWithNothingLeftToReviewIsReady() throws {
        #expect(try Self.pull(review: .approved, checks: .init(passed: 4)).tone == .ready)
        #expect(try Self.pull(checks: .init(passed: 4)).tone == .ready)
    }
}
