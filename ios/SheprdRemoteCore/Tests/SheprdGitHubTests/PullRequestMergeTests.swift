import Foundation
import Testing
@testable import SheprdGitHub
@testable import SheprdRemoteCore

struct PullRequestMergeTests {
    private let transport = FakeTransport()
    private let lenders = FakeLenders()
    private let store = TokenStore(vault: .memory())
    private static let oid = "0123456789abcdef0123456789abcdef01234567"

    private func api() -> GitHubAPI {
        GitHubAPI(transport: transport.transport, now: { GitHubFixtures.start })
    }

    private func reader() -> PullRequestReader {
        PullRequestReader(leases: GitHubLeases(store: store, now: { GitHubFixtures.start }), api: api())
    }

    private var source: Lenders { Lenders(lenders: [GitHubFixtures.lender("mac")], fetch: lenders.fetch) }

    private func detail(
        state: GitHubPullRequest.State = .open,
        draft: Bool = false,
        merge: PullRequestDetail.Merge? = .init(
            headOid: oid, mergeable: .mergeable, state: .clean, viewerCanMerge: true, methods: [.squash, .merge]
        )
    ) -> PullRequestDetail {
        PullRequestDetail(
            id: "PR_kwDO42", number: 42, title: "t", url: "", repository: "acme/app", state: state, isDraft: draft,
            reviewDecision: .none, author: nil, body: "", baseRef: "main", headRef: "feature", createdAt: nil,
            additions: 0, deletions: 0, changedFiles: 0, reviewers: [], timeline: [], earlierItems: 0, merge: merge
        )
    }

    private func answer(_ object: [String: Any], headers: [String: String] = [:]) throws -> GitHubResponse {
        GitHubResponse(status: 200, headers: headers, body: try JSONSerialization.data(withJSONObject: object))
    }

    @Test func theDetailReadsWhatMergingTakes() throws {
        let detail = try PullRequestDetailAnswer.parse(try GitHubFixtures.response("pr_detail"), now: GitHubFixtures.start)
        #expect(detail.merge == .init(
            headOid: Self.oid, mergeable: .mergeable, state: .clean, viewerCanMerge: true, methods: [.squash, .merge]
        ))
        #expect(detail.offersMerge)
        #expect(detail.mergeBlocker == nil)
    }

    @Test func theQueryAsksForMergeFields() {
        for field in ["viewerPermission", "viewerDefaultMergeMethod", "squashMergeAllowed", "headRefOid", "mergeStateStatus"] {
            #expect(PullRequestDetailQuery.text.contains(field))
        }
    }

    @Test func theAccountsUsualMethodComesFirst() {
        #expect(PullRequestDetail.Merge.methods(merge: true, squash: true, rebase: true, preferred: .rebase) == [.rebase, .merge, .squash])
        #expect(PullRequestDetail.Merge.methods(merge: true, squash: false, rebase: false, preferred: .squash) == [.merge])
        #expect(PullRequestDetail.Merge.methods(merge: false, squash: false, rebase: false, preferred: nil).isEmpty)
    }

    @Test func onlyAnOpenPullRequestTheAccountMayWriteOffersMerging() {
        #expect(detail().offersMerge)
        #expect(!detail(state: .merged).offersMerge)
        #expect(!detail(state: .closed).offersMerge)
        #expect(!detail(merge: nil).offersMerge)
        #expect(!detail(merge: .init(headOid: Self.oid, mergeable: .mergeable, state: .clean, viewerCanMerge: false, methods: [.merge])).offersMerge)
    }

    @Test func blockersSayWhyItCannotMergeYet() {
        func blocker(
            _ mergeable: GitHubPullRequest.Mergeable, _ state: GitHubPullRequest.MergeState,
            queue: Bool = false, methods: [PullRequestMergeMethod] = [.merge], draft: Bool = false
        ) -> PullRequestDetail.MergeBlocker? {
            detail(draft: draft, merge: .init(
                headOid: Self.oid, mergeable: mergeable, state: state, inMergeQueue: queue, viewerCanMerge: true, methods: methods
            )).mergeBlocker
        }
        #expect(blocker(.mergeable, .clean) == nil)
        #expect(blocker(.mergeable, .unstable) == nil)
        #expect(blocker(.mergeable, .hasHooks) == nil)
        #expect(blocker(.mergeable, .clean, draft: true) == .draft)
        #expect(blocker(.mergeable, .draft) == .draft)
        #expect(blocker(.mergeable, .clean, queue: true) == .queued)
        #expect(blocker(.conflicting, .unknown) == .conflicts)
        #expect(blocker(.mergeable, .dirty) == .conflicts)
        #expect(blocker(.mergeable, .behind) == .behind)
        #expect(blocker(.mergeable, .blocked) == .blocked)
        #expect(blocker(.unknown, .clean) == .checking)
        #expect(blocker(.mergeable, .unknown) == .checking)
        #expect(blocker(.mergeable, .clean, methods: []) == .noMethod)
    }

    @Test func theMutationSendsItsIdentifiersAsVariables() throws {
        let mutation = PullRequestMergeMutation(pullRequestId: "PR_\"injected", method: .squash, headOid: Self.oid)
        let sent = try #require(try JSONSerialization.jsonObject(with: mutation.body) as? [String: Any])
        let variables = try #require(sent["variables"] as? [String: Any])
        #expect(variables["id"] as? String == "PR_\"injected")
        #expect(variables["method"] as? String == "SQUASH")
        #expect(variables["oid"] as? String == Self.oid)
        let query = try #require(sent["query"] as? String)
        #expect(query.contains("expectedHeadOid: $oid"))
        #expect(!query.contains("injected"))
    }

    @Test func anInvalidIdOrHeadIsNotSent() async {
        let api = api()
        await #expect(throws: GitHubError.malformed) {
            try await api.mergePullRequest(host: GitHubFixtures.host, pullRequestId: "bad id\n", method: .merge, headOid: Self.oid, token: GitHubToken("t"))
        }
        await #expect(throws: GitHubError.malformed) {
            try await api.mergePullRequest(host: GitHubFixtures.host, pullRequestId: "PR_1", method: .merge, headOid: "main; rm", token: GitHubToken("t"))
        }
        #expect(transport.requests.isEmpty)
    }

    @Test func changedBaseStopsTheWriteBeforeDispatch() async throws {
        let response = try GitHubFixtures.response("pr_detail")
        var shown = try PullRequestDetailAnswer.parse(response, now: GitHubFixtures.start)
        shown.baseRef = "previous-base"
        lenders.answer("mac", GitHubFixtures.answer("t1"))
        transport.enqueue(response)
        let target = PullRequestTarget(host: GitHubFixtures.host, owner: "acme", repo: "app", number: shown.number)
        let result = await reader().merge(shown, method: .squash, host: target.host, asLogin: "ana", verifying: target, source: source)
        guard case .failure(.refused) = result else {
            Issue.record("A changed base must invalidate confirmation")
            return
        }
        #expect(transport.requests.count == 1)
        #expect(!String(decoding: transport.requests[0].httpBody ?? Data(), as: UTF8.self).contains("mergePullRequest"))
    }

    @Test func acceptedButStillOpenIsNotMerged() throws {
        let response = try answer(["data": ["mergePullRequest": ["pullRequest": ["state": "OPEN"]]]])
        let outcome = try PullRequestMergeAnswer.parse(response, now: GitHubFixtures.start)
        guard case .refused = outcome else { Issue.record("Unconfirmed merge"); return }
    }

    @Test func aMergeReturnsTheNewState() async throws {
        lenders.answer("mac", GitHubFixtures.answer("t1"))
        transport.enqueue(try answer(["data": ["mergePullRequest": ["pullRequest": ["state": "MERGED"]]]]))
        let result = await reader().merge(detail(), method: .squash, host: GitHubFixtures.host, source: source)
        #expect(result == .success(.merged))
        let body = try #require(transport.requests.first?.httpBody)
        let variables = try #require((try JSONSerialization.jsonObject(with: body) as? [String: Any])?["variables"] as? [String: Any])
        #expect(variables["oid"] as? String == Self.oid)
        #expect(variables["id"] as? String == "PR_kwDO42")
    }

    @Test func githubsRefusalIsSaidCleaned() async throws {
        lenders.answer("mac", GitHubFixtures.answer("t1"))
        transport.enqueue(try answer([
            "data": ["mergePullRequest": NSNull()],
            "errors": [["message": "Head branch was modified.\u{202E} Review and try the merge again."]],
        ]))
        let result = await reader().merge(detail(), method: .merge, host: GitHubFixtures.host, source: source)
        #expect(result == .failure(.refused("Head branch was modified. Review and try the merge again.")))
    }

    @Test func aLongRefusalIsBounded() throws {
        let response = try answer(["errors": [["message": String(repeating: "x", count: 5000)]]])
        let outcome = try PullRequestMergeAnswer.parse(response, now: GitHubFixtures.start)
        #expect(outcome == .refused(String(repeating: "x", count: PullRequestMergeAnswer.messageLimit)))
    }

    @Test func accountRefusalsMapAsForReactions() throws {
        #expect(throws: GitHubError.forbidden) {
            try PullRequestMergeAnswer.parse(try answer(["errors": [["type": "FORBIDDEN", "message": "no"]]]), now: GitHubFixtures.start)
        }
        #expect(throws: GitHubError.malformed) {
            try PullRequestMergeAnswer.parse(try answer(["data": ["mergePullRequest": NSNull()]]), now: GitHubFixtures.start)
        }
    }

    @Test func noTokenMergesNothing() async {
        let result = await reader().merge(detail(), method: .merge, host: GitHubFixtures.host, source: Lenders(lenders: [], fetch: lenders.fetch))
        #expect(result == .failure(.noAccount))
        #expect(transport.requests.isEmpty)
    }
}

struct PullRequestMergeRefreshTests {
    private static let oid = "0123456789abcdef0123456789abcdef01234567"

    private func detail(id: String = "PR_1", head: String? = oid, state: GitHubPullRequest.State = .open) -> PullRequestDetail {
        PullRequestDetail(
            id: id, number: 42, title: "t", url: "", repository: "acme/app", state: state, isDraft: false,
            reviewDecision: .none, author: nil, body: "", baseRef: "main", headRef: "feature", createdAt: nil,
            additions: 0, deletions: 0, changedFiles: 0, reviewers: [], timeline: [], earlierItems: 0,
            merge: head.map { .init(headOid: $0, mergeable: .mergeable, state: .clean, viewerCanMerge: true, methods: [.merge]) }
        )
    }

    @Test func aPushReadAfterConfirmingStopsTheMerge() {
        let confirmed = detail()
        #expect(detail().hasSameHead(as: confirmed))
        #expect(!detail(head: "fedcba9876543210fedcba9876543210fedcba98").hasSameHead(as: confirmed))
        #expect(!detail(id: "PR_2").hasSameHead(as: confirmed))
        #expect(!detail(head: nil).hasSameHead(as: confirmed))
        #expect(!detail().hasSameHead(as: detail(head: nil)))
    }

    @Test func aReadBegunBeforeTheMergeIsDroppedWhenItLands() {
        var fence = PullRequestReadFence()
        let stale = fence.begin()
        // The merge is accepted, then the read started after it lands first.
        fence.invalidate()
        let fresh = fence.begin()
        #expect(fence.accepts(fresh))
        #expect(!fence.accepts(stale))
    }

    @Test func confirmedMergeUpdatesBothListsAndOnlyItsRepository() {
        let host = GitHubFixtures.host
        let target = PullRequestTarget(host: host, owner: "Acme", repo: "App", number: 42)
        var merges = ConfirmedMerges()
        merges.record(target)
        let pull = GitHubSearchPull(host: host, owner: "acme", repo: "app", number: 42, title: "Fix", headRefName: "fix")
        var other = pull
        other.repo = "another"
        let stale = PullRequestLists(mine: [pull, other], reviewRequested: [pull])
        let updated = merges.applying(to: stale)
        #expect(updated.mine.map(\.state) == [.merged, .open])
        #expect(updated.reviewRequested.first?.state == .merged)
        #expect(merges.applying(to: stale) == updated)
        #expect(target.methodKey(login: "A") != target.methodKey(login: "B"))
        var next = target
        next.number += 1
        #expect(!merges.contains(next))
        #expect(target.methodKey(login: "A") == next.methodKey(login: "a"))
        #expect(PullRequestMergeMethod.lastUsed("SQUASH", allowed: [.merge]) == nil)
        #expect(PullRequestMergeMethod.lastUsed("SQUASH", allowed: [.merge, .squash]) == .squash)
    }

    @Test func aMergeIsFinalAcrossLaggingAnswers() {
        let merged = detail(state: .merged)
        #expect(detail(state: .open).keepingMerge(of: merged).state == .merged)
        #expect(detail(state: .merged).keepingMerge(of: detail(state: .open)).state == .merged)
        #expect(detail(state: .open).keepingMerge(of: detail(state: .closed)).state == .open)
        #expect(detail(id: "PR_2", state: .open).keepingMerge(of: merged).state == .open)
    }
}
