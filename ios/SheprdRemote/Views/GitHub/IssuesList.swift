import SheprdGitHub
import SheprdRemoteCore
import SwiftUI

/// Recent GitHub issues across checked-out repositories and the account, most
/// recent first, with filters for Assigned to Me, Created by Me, state, and
/// repository, plus swipe and context-menu shortcuts to create a worktree.
struct IssuesList: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL
    @Environment(\.stackPush) private var stackPush
    var section: Binding<GitHubTabSection>?
    @State private var opened: WorkspaceKey?
    @State private var openedIssue: IssueRoute?
    @State private var creatingWorktreeFor: GitHubSearchIssue?
    @State private var query = ""
    @AppStorage(IssueSort.key) private var sort = IssueSort.updated
    @AppStorage(IssueFilter.key) private var filter = IssueFilter()

    private var direct: GitHubDirect { GitHubDirect.shared }

    var body: some View {
        IssuesTable(
            model: model,
            config: .init(query: query, sort: sort, filter: filter),
            actions: IssuesTableController.Actions(
                openIssue: { openedIssue = $0 },
                // On the path, so the tabs it opens stack above it.
                openWorkspace: { key in
                    if let stackPush { stackPush.push(.workspace(key)) } else { opened = key }
                },
                createWorktree: { creatingWorktreeFor = $0 },
                openURL: { openURL($0) },
                refresh: {
                    await direct.refreshIssueLists(
                        source: model.fleet.gitHubLenders,
                        states: filter.states,
                        repositories: model.fleet.gitHubRepositories,
                        contributedOnly: filter.contributedOnly
                    )
                }
            )
        )
        .equatable()
        .ignoresSafeArea()
        .overlay { empty }
        .safeAreaInset(edge: .top, spacing: 0) { ProjectsLink() }
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Title, repository, author, label")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarLeading) { IssueSortMenu(sort: $sort) }
            if let section {
                ToolbarItem(placement: .principal) { GitHubSectionPicker(selection: section) }
                ToolbarItem(placement: .topBarTrailing) {
                    IssueFilterMenu()
                }
            } else {
                ToolbarItem(placement: .topBarLeading) {
                    IssueFilterMenu()
                }
            }
            AccountToolbarItem()
        }
        .gitHubIssueRefresh()
        .navigationDestination(for: IssueRoute.self) { route in
            IssueDetailScreen(route: route, listed: direct.listedIssue(route))
                .makesRoomForConnectionToast()
        }
        .navigationDestination(item: $openedIssue) { route in
            IssueDetailScreen(route: route, listed: direct.listedIssue(route))
                .makesRoomForConnectionToast()
        }
        #if DEBUG
        .task {
            // `-gitHubDemoRefreshes YES` sets the same lists again every
            // 0.3 s, as a quiet refresh may, to check an open filter menu
            // keeps its place (`IssueFilterMenuScrollTests`).
            guard UserDefaults.standard.bool(forKey: "gitHubDemoRefreshes") else { return }
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(300))
                direct.showSampleIssues(GitHubSample.issueLists)
            }
        }
        .task {
            let demo = UserDefaults.standard.string(forKey: "githubDemoIssue")
            guard let demo, let first = GitHubSample.issueLists.items.first else { return }
            if demo == "detail" {
                openedIssue = IssueRoute(first)
            } else if demo == "worktree" {
                creatingWorktreeFor = first
            }
        }
        #endif
        .navigationDestination(item: $opened) { WorkspaceScreen(key: $0).makesRoomForConnectionToast().offStackPath() }
        .sheet(item: $creatingWorktreeFor) { issue in
            IssueWorktreeSheet(
                worktrees: IssueWorktrees(issue),
                computers: computers,
                title: issue.title,
                issueURL: issue.url,
                startsInForm: true
            ) { opened = $0 }
            .presentationDetents([.large])
        }
    }

    private var computers: [ComputerWorkspaces] {
        #if DEBUG
        if GitHubSample.enabled { return GitHubSample.computers }
        #endif
        return model.fleet.computerWorkspaces
    }

    @ViewBuilder private var empty: some View {
        if let lists = direct.issueLists.lists, lists.filtered(filter).isEmpty, lists.states != filter.states, direct.loadingIssueLists {
            LoadingIssues()
        } else if let lists = direct.issueLists.lists, lists.filtered(filter).isEmpty, !lists.isEmpty || !filter.isStandard {
            unmatched
        } else if let lists = direct.issueLists.lists?.filtered(filter), !lists.isEmpty, lists.matching(query).isEmpty {
            ContentUnavailableView.search(text: query)
        } else if direct.loadingIssueLists, direct.issueLists.lists == nil {
            LoadingIssues()
        } else {
            unloaded
        }
    }

    private var unmatched: some View {
        ContentUnavailableView {
            Label("No issues", systemImage: "line.3.horizontal.decrease.circle")
        } description: {
            Text("None match the filter.")
        } actions: {
            Button("Show Open Issues") { withAnimation(.snappy) { filter = IssueFilter() } }
                .buttonStyle(.bordered)
        }
    }

    @ViewBuilder private var unloaded: some View {
        switch direct.issueLists {
        case .noAccount:
            ContentUnavailableView {
                Label("No GitHub account", systemImage: "smallcircle.filled.circle")
            } description: {
                Text("Sign in to GitHub on this \(UIDevice.current.model), or let a paired computer lend its sign-in.")
            } actions: {
                NavigationLink("Open Settings › GitHub") { GitHubSettingsView().makesRoomForConnectionToast() }
                    .buttonStyle(.borderedProminent)
            }
        case .unread:
            LoadingIssues()
        case let .read(lists) where lists.isEmpty:
            ContentUnavailableView("No open issues", systemImage: "smallcircle.filled.circle",
                                   description: Text("Recent open issues across your repositories, and issues you created or are assigned to, appear here."))
        case .failed(nil):
            ContentUnavailableView("GitHub could not be read", systemImage: "exclamationmark.triangle",
                                   description: Text("Pull down to try again."))
        case .read, .failed:
            EmptyView()
        }
    }
}

private struct IssueSortMenu: View {
    @Binding var sort: IssueSort

    var body: some View {
        Menu {
            Picker("Sort Issues", selection: $sort.animation()) {
                ForEach(IssueSort.allCases) { sort in
                    switch sort {
                    case .updated: Label("Recently Updated", systemImage: "clock").tag(sort)
                    case .comments: Label("Most Discussed", systemImage: "bubble.left.and.bubble.right").tag(sort)
                    }
                }
            }
        } label: {
            Image(systemName: "arrow.up.arrow.down")
        }
        .accessibilityLabel("Sort issues")
    }
}

private struct LoadingIssues: View {
    var body: some View {
        HStack(spacing: 8) {
            ProgressView()
            Text("Loading issues…").foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity)
    }
}

/// Issues' UIKit table in SwiftUI.
private struct IssuesTable: UIViewControllerRepresentable, Equatable {
    let model: AppModel
    let config: IssuesTableController.Config
    let actions: IssuesTableController.Actions

    nonisolated static func == (lhs: IssuesTable, rhs: IssuesTable) -> Bool {
        lhs.config == rhs.config
    }

    func makeUIViewController(context: Context) -> IssuesTableController {
        let controller = IssuesTableController(model: model)
        controller.actions = actions
        controller.configure(config)
        controller.loadViewIfNeeded()
        return controller
    }

    func updateUIViewController(_ controller: IssuesTableController, context: Context) {
        controller.actions = actions
        controller.configure(config)
    }
}
