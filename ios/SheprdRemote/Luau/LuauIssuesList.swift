import MoonKit
import MoonUI
import SheprdGitHub
import SheprdRemoteCore
import SwiftUI

/// The GitHub tab's Issues segment drawn by its Luau (`ios/Luau/issues`) from
/// the same model as `IssuesList`. Luau draws the list; Swift keeps reading
/// GitHub, presents the filter menu and worktree creation sheet, and pushes
/// the same detail screens.
struct LuauIssuesList: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL
    @Environment(\.stackPush) private var stackPush
    var section: Binding<GitHubTabSection>? = nil
    @State private var store = LuauIssuesScreenStore()
    @State private var openedRoute: LuauRoute?
    @State private var opened: WorkspaceKey?
    @State private var creatingWorktreeFor: GitHubSearchIssue?
    @State private var showingGitHub = false
    @AppStorage(IssueFilter.key) private var filter = IssueFilter()

    private var direct: GitHubDirect { GitHubDirect.shared }

    var body: some View {
        let screen = store.screen(model: model)
        MoonListHost(workspace: screen.workspace, provider: screen.provider) { route in
            openedRoute = LuauRoute(value: route)
        }
            .onAppear {
                let (opened, creating, showingGitHub, filter, openURL) = (
                    $opened, $creatingWorktreeFor, $showingGitHub, $filter, openURL
                )
                // On the path, so the tabs it opens stack above it.
                screen.provider.openWorkspace = { [stackPush] key in
                    if let stackPush { stackPush.push(.workspace(key)) } else { opened.wrappedValue = key }
                }
                screen.provider.openWorktree = { creating.wrappedValue = $0 }
                screen.provider.openPage = { openURL($0) }
                screen.provider.openGitHubSettings = { showingGitHub.wrappedValue = true }
                screen.provider.resetFilter = { filter.wrappedValue = IssueFilter() }
            }
            .onChange(of: filter) { _, _ in
                screen.provider.republish()
            }
            .safeAreaInset(edge: .top, spacing: 0) { ProjectsLink() }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if let section {
                    ToolbarItem(placement: .principal) { GitHubSectionPicker(selection: section) }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    IssueFilterMenu()
                }
                AccountToolbarItem()
            }
            .gitHubIssueRefresh()
            .navigationDestination(for: LuauValue.self) { route in
                destination(route)
            }
            .navigationDestination(item: $openedRoute) { route in
                destination(route.value)
            }
            .navigationDestination(item: $opened) { WorkspaceScreen(key: $0).makesRoomForConnectionToast().offStackPath() }
            .navigationDestination(isPresented: $showingGitHub) { GitHubSettingsView().makesRoomForConnectionToast() }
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

    @ViewBuilder private func destination(_ route: LuauValue) -> some View {
        if let id = route["issue"]?.string, let issueRoute = store.loaded?.provider.route(for: id) {
            IssueDetailScreen(route: issueRoute, listed: store.loaded?.provider.issue(for: id) ?? direct.listedIssue(issueRoute))
                .makesRoomForConnectionToast()
        } else {
            ContentUnavailableView("This issue is gone", systemImage: "smallcircle.filled.circle")
        }
    }
}

@MainActor
private final class LuauIssuesScreenStore {
    private(set) var loaded: LuauIssuesScreen?

    func screen(model: AppModel) -> LuauIssuesScreen {
        if let loaded { return loaded }
        let made = LuauIssuesScreen(model: model)
        loaded = made
        return made
    }
}

@MainActor
private final class LuauIssuesScreen {
    let workspace: Workspace
    let provider: IssuesProvider

    init(model: AppModel) {
        let folder = Bundle.main.url(forResource: "Luau/issues", withExtension: nil)
            ?? Bundle.main.bundleURL.appending(path: "Luau/issues")
        #if DEBUG
        workspace = Workspace(folders: LuauLive.folders("issues", bundled: folder))
        LuauLive.shared.register(workspace, screen: "issues")
        #else
        workspace = Workspace(folders: Folders(builtin: folder))
        #endif
        provider = IssuesProvider(model: model)
        workspace.attach(provider)
        workspace.reload()
    }
}
