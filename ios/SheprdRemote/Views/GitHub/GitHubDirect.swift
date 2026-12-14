import SheprdGitHub
import SheprdRemoteCore
import SwiftUI

/// What the Workspaces tab reads from GitHub itself: workspace badges by
/// branch, and the pull request lists. Both refresh while the tab is in
/// front, and only then; signing out of the phone's own account drops
/// them, as they may have been read with it.
@MainActor
@Observable
final class GitHubDirect {
    static let shared = GitHubDirect()

    /// Starts with the lists last read, from the cache, off the main
    /// thread; a read that answered first wins.
    private init() {
        Task {
            let (cachedPulls, cachedIssues) = await Task.detached(priority: .userInitiated) {
                (Cache.shared.pullRequestLists(), Cache.shared.issueLists())
            }.value
            if let cachedPulls, case .unread = lists {
                lists = .read(merges.applying(to: cachedPulls))
            }
            if let cachedIssues, case .unread = issueLists {
                issueLists = .read(cachedIssues)
            }
        }
    }

    /// The pull request lists, as last read.
    enum Lists: Equatable {
        case unread
        case noAccount
        /// GitHub could not be read; `last` stays shown when there was one.
        case failed(last: PullRequestLists?)
        case read(PullRequestLists)

        var lists: PullRequestLists? {
            switch self {
            case let .read(lists): lists
            case let .failed(last): last
            case .unread, .noAccount: nil
            }
        }
    }

    /// The issue lists, as last read.
    enum IssueListsState: Equatable {
        case unread
        case noAccount
        /// GitHub could not be read; `last` stays shown when there was one.
        case failed(last: IssueLists?)
        case read(IssueLists)

        var lists: IssueLists? {
            switch self {
            case let .read(lists): lists
            case let .failed(last): last
            case .unread, .noAccount: nil
            }
        }
    }

    private(set) var badges = DirectBadges()
    private(set) var lists = Lists.unread
    private(set) var issueLists = IssueListsState.unread
    /// Whether a read the person is waiting on runs: the first since the
    /// lists appeared, not the quiet one each minute after it.
    private(set) var loadingLists = false
    private(set) var loadingIssueLists = false
    /// The phone's own github.com login, while signed in.
    private(set) var ownLogin: String?
    @ObservationIgnored private var watching: Task<Void, Never>?
    @ObservationIgnored private var readingBadges = false
    /// The lists' read under way, by what its answer depends on.
    @ObservationIgnored private let listReads = LatestRead<ListRead>()
    @ObservationIgnored private let issueListReads = LatestRead<IssueListReadKey>()

    /// What a lists read's answer depends on: the states asked for, and the
    /// account read with, so signing in or out replaces a read under way
    /// rather than joining it.
    private struct ListRead: Equatable {
        var states: Set<PullRequestFilter.State>
        var login: String?
        var signOuts: Int
    }

    private struct IssueListReadKey: Equatable {
        var states: Set<IssueFilter.State>
        var repositories: [String]
        var contributedOnly: Bool
        var login: String?
        var signOuts: Int
    }
    /// Bumped when signing out, so reads begun before it keep nothing.
    /// Screens holding their own GitHub answers stamp them with it, and
    /// drop and read again those stamped before a sign-out.
    private(set) var signOuts = 0

    /// How often what is on screen is read again.
    static let refresh: Duration = .seconds(60)

    private var reader: PullRequestReader { GitHubReads.reader }

    private(set) var merges = ConfirmedMerges()

    func recordMerge(_ target: PullRequestTarget, login: String?, method: PullRequestMergeMethod) {
        merges.record(target)
        if let key = target.methodKey(login: login) {
            UserDefaults.standard.set(method.rawValue, forKey: key)
        }
        guard let previous = lists.lists else { return }
        let updated = merges.applying(to: previous)
        if case .failed = lists { lists = .failed(last: updated) }
        else { lists = .read(updated) }
        Cache.shared.save(pullRequestLists: updated)
    }

    /// The badge `workspace`'s row shows.
    func badge(for workspace: Home.Workspace) -> Home.PullRequest? {
        guard var badge = badges.badge(for: workspace).pullRequest else { return nil }
        guard !merges.isEmpty else { return badge }
        var source = workspace
        source.pullRequest = badge
        if let target = PullRequestTarget.badge(source), merges.contains(target) { badge.tone = .merged }
        return badge
    }

    /// The title a listed pull request had, for a screen opened from it.
    func title(for route: PullRequestRoute) -> String? { listed(route)?.title }

    /// The listed pull request `route` names. GitHub reads owners and
    /// repositories in any case, so a chat's `Sheprd-Labs/Sheprd` finds the
    /// list's `sheprd-labs/sheprd`.
    func listed(_ route: PullRequestRoute) -> GitHubSearchPull? {
        let all = (lists.lists?.mine ?? []) + (lists.lists?.reviewRequested ?? [])
        return all.first { $0.names(route) }
    }

    /// The listed issue `route` names.
    func listedIssue(_ route: IssueRoute) -> GitHubSearchIssue? {
        issueLists.lists?.items.first { $0.names(route) }
    }

    /// Follows the phone's own sign-in, once, to drop what was read with
    /// it when it signs out.
    func watchSignIn() {
        guard watching == nil else { return }
        watching = Task { [weak self] in
            guard let signIn = await GitHubReads.reader.signIn else { return }
            for await state in await signIn.states() {
                self?.signInChanged(state)
            }
        }
    }

    private func signInChanged(_ state: GitHubSignInState) {
        switch state {
        case let .signedIn(login, _):
            if let ownLogin, ownLogin.lowercased() != login.lowercased() { forgetDirectReads() }
            ownLogin = login
        case .idle, .failed(.refreshRejected), .failed(.signedOut):
            guard ownLogin != nil else { return }
            ownLogin = nil
            forgetDirectReads()
        case .requesting, .waiting, .failed:
            // A sign-in held stays in use while another is under way.
            break
        }
    }

    /// Drops every answer read from GitHub; the next refresh reads again
    /// with whatever token is left.
    func forgetDirectReads() {
        signOuts += 1
        merges = ConfirmedMerges()
        let epoch = signOuts
        Task { try? await ReviewArchive.shared.clear(epoch: epoch) }
        badges = DirectBadges()
        lists = .unread
        issueLists = .unread
        Cache.shared.save(pullRequestLists: nil)
        Cache.shared.save(issueLists: nil)
        Task { await reader.forgetAnswers() }
    }

    /// Reads the badges of `workspaces` from GitHub.
    func refreshBadges(_ workspaces: [Home.Workspace], source: Lenders) async {
        guard !readingBadges else { return }
        readingBadges = true
        defer { readingBadges = false }
        let mine = signOuts
        let (asked, branches) = DirectBadges.requests(workspaces)
        guard !asked.isEmpty else {
            badges = DirectBadges()
            return
        }
        let found = await reader.pullRequests(workspaces: asked, source: source)
        guard mine == signOuts, !Task.isCancelled else { return }
        let next = DirectBadges.answered(found, branches: branches)
        if next != badges { badges = next }
    }

    /// Reads the pull request lists in `states`; `shown` when the person
    /// is waiting on it, so the lists say they are loading. A read of the
    /// same states with the same account under way is joined; one from
    /// before the filter or the account changed is dropped for this one.
    func refreshLists(source: Lenders, states: Set<PullRequestFilter.State>, shown: Bool = false) async {
        if shown { loadingLists = true }
        await listReads.run(ListRead(states: states, login: ownLogin, signOuts: signOuts)) { [weak self] in
            await self?.readLists(source: source, states: states)
        }
        if !listReads.isRunning { loadingLists = false }
    }

    private func readLists(source: Lenders, states: Set<PullRequestFilter.State>) async {
        let mine = signOuts
        let read = await reader.pullRequestLists(source: source, states: states)
        guard mine == signOuts, !Task.isCancelled else { return }
        switch read {
        case let .found(raw):
            let found = merges.applying(to: raw)
            guard lists != .read(found) else { break }
            lists = .read(found)
            Cache.shared.save(pullRequestLists: found)
        case .noAccount:
            lists = .noAccount
            Cache.shared.save(pullRequestLists: nil)
        case .failed: lists = .failed(last: lists.lists)
        }
    }

    /// Reads the issue lists in `states`; `shown` when the person is waiting
    /// on it, so the list shows its refresh spinner.
    func refreshIssueLists(
        source: Lenders,
        states: Set<IssueFilter.State>,
        repositories: [String] = [],
        contributedOnly: Bool,
        shown: Bool = false
    ) async {
        if shown { loadingIssueLists = true }
        let normalized = Array(Set(repositories.map { $0.lowercased() })).sorted()
        await issueListReads.run(
            IssueListReadKey(
                states: states, repositories: normalized, contributedOnly: contributedOnly,
                login: ownLogin, signOuts: signOuts
            )
        ) { [weak self] in
            await self?.readIssueLists(
                source: source, states: states, repositories: normalized, contributedOnly: contributedOnly
            )
        }
        if !issueListReads.isRunning { loadingIssueLists = false }
    }

    private func readIssueLists(
        source: Lenders, states: Set<IssueFilter.State>, repositories: [String], contributedOnly: Bool
    ) async {
        let mine = signOuts
        let read = await reader.issueLists(
            source: source, states: states, repositories: repositories, contributedOnly: contributedOnly
        )
        guard mine == signOuts, !Task.isCancelled else { return }
        switch read {
        case let .found(found):
            // An unchanged answer is not set again, so what reads the
            // lists (an open filter menu among them) is not drawn again.
            guard issueLists != .read(found) else { break }
            issueLists = .read(found)
            Cache.shared.save(issueLists: found)
        case .noAccount:
            issueLists = .noAccount
            Cache.shared.save(issueLists: nil)
        case .failed: issueLists = .failed(last: issueLists.lists)
        }
    }

    #if DEBUG
    /// Sample answers for screenshots, with no computer or account.
    func showSample(_ lists: PullRequestLists) {
        self.lists = .read(lists)
    }

    func showSampleIssues(_ lists: IssueLists) {
        issueLists = .read(lists)
    }

    /// Holds the lists as loading for `seconds`, as a read would.
    func showSampleLoading(for seconds: Int) async {
        loadingLists = true
        try? await Task.sleep(for: .seconds(seconds))
        loadingLists = false
    }
    #endif
}

extension Fleet {
    /// The workspaces whose badges the Workspaces tab shows: on computers
    /// not collapsed.
    func visibleWorkspaces(collapsed: (String) -> Bool) -> [Home.Workspace] {
        machines.filter { !collapsed($0.id) }.flatMap { $0.home?.workspaces ?? [] }
    }

    /// Every computer's workspaces, for finding where a pull request is
    /// checked out.
    var computerWorkspaces: [ComputerWorkspaces] {
        machines.map { ComputerWorkspaces(device: $0.id, computer: $0.computer.name, workspaces: $0.home?.workspaces ?? []) }
    }

    /// Unique `owner/repo` names on `github.com` checked out across paired
    /// computers, sorted for stable queries.
    var gitHubRepositories: [String] {
        let names = machines.flatMap { $0.home?.workspaces ?? [] }.compactMap { workspace -> String? in
            guard let github = workspace.github, GitHubHost(github.host)?.name == "github.com" else { return nil }
            return "\(github.owner)/\(github.repo)".lowercased()
        }
        return Array(Set(names)).sorted()
    }
}

/// Reads what the Workspaces tab shows from GitHub when it appears, then
/// every minute while it stays in front with the app active: badges for
/// the computers open, and the lists while they are shown. Nothing runs
/// in the background.
private struct GitHubRefresh: ViewModifier {
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var phase
    @AppStorage(PullRequestFilter.key) private var filter = PullRequestFilter()
    var showsLists: Bool

    private struct Key: Equatable {
        var active: Bool
        var lists: Bool
        var login: String?
        /// The states the lists read: a change reads them again at once.
        var states: Set<PullRequestFilter.State>?
    }

    func body(content: Content) -> some View {
        let direct = GitHubDirect.shared
        content
            .onAppear { direct.watchSignIn() }
            .task(id: Key(active: phase == .active, lists: showsLists, login: direct.ownLogin, states: showsLists ? filter.states : nil)) {
                guard phase == .active else { return }
                #if DEBUG
                if GitHubSample.enabled {
                    direct.showSample(GitHubSample.lists)
                    // `-gitHubDemoLoading N` holds the lists loading N seconds.
                    let seconds = UserDefaults.standard.integer(forKey: "gitHubDemoLoading")
                    if showsLists, seconds > 0 { await direct.showSampleLoading(for: seconds) }
                    return
                }
                #endif
                // The first read once the lists show is one the person waits on.
                var first = true
                while !Task.isCancelled {
                    let source = model.fleet.gitHubLenders
                    if showsLists {
                        await direct.refreshLists(source: source, states: filter.states, shown: first)
                        first = false
                    } else {
                        let shown = model.fleet.visibleWorkspaces { model.collapsed.computers.contains($0) }
                        await direct.refreshBadges(shown, source: source)
                    }
                    try? await Task.sleep(for: GitHubDirect.refresh)
                }
            }
    }
}

private struct GitHubIssueRefresh: ViewModifier {
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var phase
    @AppStorage(IssueFilter.key) private var filter = IssueFilter()

    private struct Key: Equatable {
        var active: Bool
        var login: String?
        var states: Set<IssueFilter.State>
        var repositories: [String]
        var contributedOnly: Bool
    }

    func body(content: Content) -> some View {
        let direct = GitHubDirect.shared
        let repositories = model.fleet.signals.gitHubRepositories
        content
            .onAppear { direct.watchSignIn() }
            .task(id: Key(
                active: phase == .active, login: direct.ownLogin, states: filter.states,
                repositories: repositories, contributedOnly: filter.contributedOnly
            )) {
                guard phase == .active else { return }
                #if DEBUG
                if GitHubSample.enabled {
                    direct.showSampleIssues(GitHubSample.issueLists)
                    return
                }
                #endif
                var first = true
                while !Task.isCancelled {
                    await direct.refreshIssueLists(
                        source: model.fleet.gitHubLenders,
                        states: filter.states,
                        repositories: repositories,
                        contributedOnly: filter.contributedOnly,
                        shown: first
                    )
                    first = false
                    try? await Task.sleep(for: GitHubDirect.refresh)
                }
            }
    }
}

extension View {
    /// Keeps the Workspaces tab's GitHub reads fresh while it is in front.
    func gitHubRefresh(showsLists: Bool) -> some View {
        modifier(GitHubRefresh(showsLists: showsLists))
    }

    /// Keeps the Issues list fresh while it is in front.
    func gitHubIssueRefresh() -> some View {
        modifier(GitHubIssueRefresh())
    }
}
