import SheprdRemoteCore
import SheprdNearby
import SwiftUI

/// `search` is a phone's Search tab; the split view searches in its sidebar.
enum RootTab: Hashable { case home, workspaces, pullRequests, settings, search }

/// Home B: attention first, with Workspaces and GitHub, as tabs, each with
/// the person's avatar opening the account sheet and Settings, a Search
/// tab apart at the bottom right, and New Workspace in the bar above the
/// tabs; or iPad B's split view when the window is wide: an iPad, or a
/// foldable iPhone opened flat.
struct RootView: View {
    @Environment(AppModel.self) private var model
    @State private var tab = RootTab.home
    @State private var homePath: [Route] = []
    @State private var workspacesPath: [Route] = []
    @State private var gitHubPath = NavigationPath()
    @State private var searchPath = NavigationPath()
    /// The routes on `searchPath`, which cannot be read back from it.
    @State private var searchRoutes = PathRoutes()
    @State private var workspacesQuery = ""
    /// The Search tab's words, typed in the tab bar's field.
    @State private var searchQuery = ""
    @FocusState private var searchFocused: Bool
    @State private var selection: Route?
    @State private var windowWidth: CGFloat = 0
    @State private var window = WindowState()
    @State private var jumps = ChatJumps()
    @State private var account = AccountState()

    /// What the avatar follows: the links, and the GitHub accounts the
    /// computers offer, which change apart from them.
    private struct AccountKey: Equatable {
        var connections: [FleetSignals.MachineConnection]
        var gitHub: [[Home.GitHubAccount]]
    }

    /// When to read what waits for a signature: a computer came online, its
    /// list changed, or this device got a key.
    private struct SigningRead: Equatable {
        var online: [String]
        var waiting: [String: [String]]
        var key: Data?

        @MainActor init(_ model: AppModel) {
            online = model.fleet.signals.connections.filter(\.isOnline).map(\.id)
            waiting = model.fleet.signals.signatures
            key = model.signing.key?.rawRepresentation
        }
    }

    /// Where the window stands, for `countsMoves`.
    private struct Place: Equatable {
        var tab: RootTab
        var home: [Route]
        var workspaces: [Route]
        var gitHub: NavigationPath
        var search: NavigationPath
        var selection: Route?
        var account: Bool
    }
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var scenePhase

    /// The width from which a window gets the split view. An unfolded
    /// iPhone can report a compact size class while it has an iPad mini's
    /// width, so the window's own width decides too.
    static let wideWidth: CGFloat = 600

    private var wide: Bool { sizeClass == .regular || windowWidth >= Self.wideWidth }

    var body: some View {
        presentations(placed)
        // A first computer gets the card at once; later ones, the banner.
        .onChange(of: model.nearbyOffer?.id, initial: true) {
            if model.computers.isEmpty, window.nearby == nil { window.nearby = model.nearbyOffer }
        }
        .onChange(of: model.offeredNearby) { _, offered in
            model.dismissedNearby.formIntersection(offered)
            // Its dialog closed there. Once paired, the card finishes first.
            if let shown = window.nearby, !offered.contains(shown.fingerprintPrefix),
               !model.computers.contains(where: { shown.matches($0.fingerprint) }) {
                window.nearby = nil
            }
        }
        // Bluetooth looks for computers while pairing is likely, so its
        // permission prompt comes when the person is pairing, and once
        // allowed, whenever the app is in front, to offer new ones. Shared
        // by every window: each says whether it wants it.
        .onChange(of: lookingOverBluetooth, initial: true) { _, looking in
            model.bluetooth.look(looking, for: window)
        }
        .onDisappear { model.bluetooth.look(false, for: window) }
        #if DEBUG
        .task { await followLaunchArguments() }
        // The Design Catalog over the window (`-catalog YES`).
        .catalogOnLaunch()
        #endif
        // The microphone never stays open behind the app, or its lock.
        .onChange(of: scenePhase) { _, phase in
            if phase == .background { model.voice = nil; model.agents.clearGuide() }
        }
        .onChange(of: LockState.shared.locked) { _, locked in
            if locked { model.agents.clearGuide() }
            guard !locked, let talk = model.pendingTalk else { return }
            model.pendingTalk = nil
            model.talk(saying: talk.words)
        }
        // Forgetting the last computer leaves only Home, which offers pairing.
        .onChange(of: showsTabs) { _, has in
            if !has { tab = .home }
        }
        .onChange(of: model.pendingTab) { _, wanted in
            // The split view picks its sidebar's tab itself.
            guard let wanted, !wide else { return }
            // A phone's Settings is the account sheet, over the tab shown;
            // any other tab closes it.
            if wanted == .settings {
                window.account = true
                model.pendingTabRoot = false
                model.pendingTab = nil
                return
            }
            window.account = false
            if model.pendingTabRoot {
                switch wanted {
                case .home: homePath = []
                case .workspaces: workspacesPath = []
                case .pullRequests: gitHubPath = NavigationPath()
                case .search: searchPath = NavigationPath()
                case .settings: break
                }
                model.pendingTabRoot = false
            }
            tab = wanted
            model.pendingTab = nil
        }
        .onChange(of: model.pendingRoute, initial: true) { _, route in
            guard let route else { return }
            let replaced = model.pendingRouteReplaces
            model.pendingRouteReplaces = nil
            window.account = false
            if wide {
                selection = route
            } else if replaced != nil, tab == .workspaces, !workspacesPath.isEmpty {
                // The terminal being replaced is the one on screen, on top
                // of this tab's stack; the route takes its place there.
                workspacesPath.removeLast()
                workspacesPath.append(route)
            } else if let replaced, tab == .search,
                      searchRoutes.top(of: searchPath.count)?.showsTerminal(replaced) == true {
                // Likewise on top of the Search tab's stack.
                searchPath.removeLast()
                searchRoutes.push(route, onto: &searchPath)
            } else {
                tab = .home
                Route.navigate(route, in: &homePath, replacing: replaced)
            }
            model.pendingRoute = nil
        }
        .onChange(of: model.pendingWorkspace) { _, key in
            // The split view opens it in its sidebar's Workspaces tab.
            guard let key, !wide else { return }
            window.account = false
            showWorkspace(key)
            model.pendingWorkspace = nil
        }
        // Outside the sheets, so what they present reads them too.
        .environment(window)
        .environment(jumps)
        .environment(account)
    }

    /// The tabs or the split view, with what follows the window's place.
    private var placed: some View {
        Group {
            if wide {
                // The split view collapses to one column in a compact size
                // class, and the chat lays out its header by it.
                IPadRoot(pairing: $window.pairing, selection: $selection)
                    .environment(\.horizontalSizeClass, .regular)
            } else {
                tabs
            }
        }
        .padding(.top, model.agents.guide == nil ? 0 : model.agents.guideHeight)
        .animation(reduceMotion ? nil : .easeInOut(duration: 0.2), value: model.agents.guide == nil)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { windowWidth = $0 }
        #if DEBUG
        // The simulator loop's made-up pull request (`-githubDemo`).
        .overlay { PullRequestDemoRoot() }
        #endif
        .task { await account.follow() }
        // A computer may offer its GitHub account once it connects, or
        // start or stop offering one while connected.
        .task(id: AccountKey(connections: model.fleet.signals.connections, gitHub: model.fleet.signals.gitHubAccounts)) {
            await account.update(from: model.fleet)
        }
        #if DEBUG
        .task { model.signing.showDemo() }
        #endif
        .task(id: SigningRead(model)) {
            let read = SigningRead(model)
            await model.signing.follow(model.fleet, computers: read.online, waiting: read.waiting)
        }
        // Along the top edge on every screen; sheets carry their own.
        .overlay(alignment: .top) { SyncBar().ignoresSafeArea(edges: .top) }
        // The split view reports its own.
        .onChange(of: wide ? nil : compactFront, initial: true) { _, front in
            if let front { model.agents.front = front }
        }
        // Any move counts, even within a tab's stack, so a workspace made
        // in the background opens by itself only if the person stayed put.
        .countsMoves(Place(tab: tab, home: homePath, workspaces: workspacesPath, gitHub: gitHubPath, search: searchPath, selection: selection, account: window.account))
        .asksForReview(open: wide ? [selection].compactMap(\.self) : homePath + workspacesPath, calm: restsOnHome)
        // Folding or unfolding keeps the open chat or terminal open.
        .onChange(of: wide) { _, nowWide in
            if nowWide {
                // The split view keeps Settings in its sidebar.
                window.account = false
                let searched = tab == .search ? searchRoutes.top(of: searchPath.count) : nil
                if let route = searched ?? homePath.last { selection = route }
                homePath = []
                if searched != nil { searchPath = NavigationPath() }
            } else if let route = selection {
                tab = .home
                homePath = [route]
            }
        }
    }

    /// The sheets and alerts over the window. The account sheet presents
    /// them over itself while it is open.
    private func presentations(_ content: some View) -> some View {
        content
            .sheet(isPresented: Binding(get: { window.account && !wide }, set: { window.account = $0 })) {
                AccountSheet().environment(model).environment(window).environment(account)
            }
            .onChange(of: window.account) { _, open in
                if open { Task { await account.update(from: model.fleet) } }
            }
            // The split view presents it itself, over whichever sheet is open,
            // and the account sheet over itself.
            .sheet(isPresented: Binding(get: { window.pairing && !wide && !window.account }, set: { window.pairing = $0 })) {
                PairView().environment(model)
            }
            .alert(model.noticeTitle ?? "Not sent", isPresented: Binding(get: { model.notice != nil && !accountCovers }, set: { if !$0 { model.notice = nil; model.noticeTitle = nil } })) {
            } message: {
                Text(model.notice ?? "")
            }
            .alert(item: Binding(get: {
                accountCovers || model.notice != nil || LockState.shared.hidesNames ? nil : model.unsentIssuePrompts.first
            }, set: { _ in })) { prompt in
                Alert(title: Text("First prompt not sent"),
                      message: Text(verbatim: "Open a chat in \(prompt.name) and check before sending.\n\n\(prompt.text)"),
                      primaryButton: .default(Text("Copy Prompt")) {
                          UIPasteboard.general.string = prompt.text
                          model.unsentIssuePrompts.removeAll { $0.id == prompt.id }
                      },
                      secondaryButton: .cancel(Text("Dismiss")) {
                          model.unsentIssuePrompts.removeAll { $0.id == prompt.id }
                      })
            }
            // A panel's sheet presents it over itself, as here it would be
            // behind it.
            .sheet(item: Binding(get: { window.panelOpen ? nil : model.creating }, set: { model.creating = $0 })) {
                CreatingSheet(creating: $0).environment(model)
            }
            .sheet(item: Binding(get: { accountCovers ? nil : model.voice }, set: { model.voice = $0 })) { session in
                VoiceSheet(session: session).environment(model)
            }
            .sheet(item: Binding(get: { accountCovers ? nil : model.pendingPullRequest }, set: { model.pendingPullRequest = $0 })) { route in
                PullRequestSheet(route: route).environment(model)
            }
            .signingSheet(model, when: !window.panelOpen && !accountCovers)
            // A panel's sheet draws it instead, as here it would be behind it.
            .nearbyCard(window, when: !window.panelOpen)
    }

    /// What the tabs show, for agents asking (`AgentControl`): the
    /// Workspaces tab's stack holds pages no screen names.
    private var compactFront: AgentControl.Front {
        // The account sheet shows Settings over the tab.
        if window.account {
            return AgentControl.Front(tab: .settings, route: nil, unnamed: window.pairing || window.nearby != nil,
                                      settingsPage: model.agents.settingsPath.last)
        }
        return AgentControl.Front(
            tab: tab,
            route: tab == .home ? homePath.last : nil,
            // Pairing and the nearby card cover the tab.
            unnamed: (tab == .workspaces && !workspacesPath.isEmpty) || window.pairing || window.nearby != nil,
            settingsPage: model.agents.settingsPath.last
        )
    }

    /// Home shows with nothing open over it, or asking for attention.
    private var restsOnHome: Bool {
        let home = wide ? window.home && selection == nil : tab == .home && homePath.isEmpty
        let sheets = window.pairing || window.nearby != nil || window.panelOpen || window.account
            || model.creating != nil || model.voice != nil || model.pendingPullRequest != nil
        return home && !sheets && model.notice == nil && model.agents.guide == nil
            && !LockState.shared.hidesNames && scenePhase == .active
    }

    /// Goes back to the workspace when it is in the stack, else makes it
    /// the whole stack, so Back from it returns to Home whatever was open.
    private func showWorkspace(_ key: WorkspaceKey) {
        let route = Route.workspace(key)
        if let index = homePath.firstIndex(of: route) {
            homePath.removeSubrange((index + 1)...)
        } else {
            homePath = [route]
        }
    }

    private var lookingOverBluetooth: Bool {
        NearbyScan(
            pairingLikely: window.pairing || model.computers.isEmpty,
            exchanging: window.exchanging,
            foreground: scenePhase == .active,
            allowed: NearbyBluetooth.allowed
        ).looking
    }

    private var showsTabs: Bool {
        model.hasComputers || model.serverDeploy.hasWorkspaceEntry
    }

    /// The selected tab shows its first screen, with the tab bar under it.
    private var tabAtRoot: Bool {
        switch tab {
        case .home: homePath.isEmpty
        case .workspaces: workspacesPath.isEmpty
        case .pullRequests: gitHubPath.isEmpty
        case .search: searchPath.isEmpty
        case .settings: model.agents.settingsPath.isEmpty
        }
    }

    /// The account sheet is up, and presents what the window would.
    private var accountCovers: Bool { window.account && !wide }

    private var tabs: some View {
        TabView(selection: $tab) {
            Tab("Home", systemImage: "house", value: RootTab.home) {
                NavigationStack(path: $homePath) {
                    HomeTab(pairing: $window.pairing).makesRoomForConnectionToast().withRoutes()
                }
                .environment(\.workspaceDestination, .pending)
                .pushesRoutes(onto: $homePath)
                // No tabs until there is something to show in them.
                .slidesTabBar(hidden: !homePath.isEmpty || !showsTabs)
                .connectionToast(pairing: $window.pairing)
            }
            .badge(model.fleet.signals.waiting)
            Tab("Workspaces", systemImage: "square.stack.3d.up", value: RootTab.workspaces) {
                NavigationStack(path: $workspacesPath) {
                    WorkspacesTab(query: $workspacesQuery).makesRoomForConnectionToast().withRoutes()
                }
                .pushesRoutes(onto: $workspacesPath)
                .slidesTabBar(hidden: !workspacesPath.isEmpty)
                .connectionToast(pairing: $window.pairing)
            }
            Tab("GitHub", image: "GitHubMark", value: RootTab.pullRequests) {
                // A workspace opened from a pull request's menu goes on the
                // path, with the tabs it opens in turn.
                NavigationStack(path: $gitHubPath) { PullRequestsTab().makesRoomForConnectionToast().withRoutes() }
                    .pushesRoutes(onto: $gitHubPath)
                    .connectionToast(pairing: $window.pairing)
            }
            if model.hasComputers {
                // Let destinations hide the bar themselves. Hiding it on the
                // entire stack moves Search into the navigation bar on Back
                // from Library, where the first tap only moves it back down.
                Tab("Search", systemImage: "magnifyingglass", value: RootTab.search, role: .search) {
                    NavigationStack(path: $searchPath) { SearchTab(path: $searchPath, query: $searchQuery).makesRoomForConnectionToast().withRoutes() }
                        .pushesRoutes(onto: $searchPath, tracking: $searchRoutes)
                        .connectionToast(pairing: $window.pairing)
                }
            }
        }
        // On the tab view, so the Search tab's field is the tab bar's, at
        // the bottom; picking the tab turns the bar into the field, focused
        // with the keyboard up, as Photos does, and its close button folds
        // it back into the tabs.
        // Without a Search tab, SwiftUI puts the field above the setup offer.
        .searchable($searchQuery, placement: .automatic, prompt: "Chats, workspaces, pull requests, issues", when: model.hasComputers)
        .searchFocused($searchFocused)
        .tabViewSearchActivation(.searchTabSelection)
        .onChange(of: tab) { _, selected in
            searchFocused = selected == .search && searchPath.isEmpty
        }
        // The large Search title stays over the field's results.
        .searchPresentationToolbarBehavior(.avoidHidingContent)
        // Ask and New Workspace in the bar above the tabs, under the thumb; not
        // while searching, nor before there is anything to make it on, nor
        // on a screen pushed over a tab, whose hidden tab bar would leave
        // it floating under a chat's composer. A chat or terminal opened
        // off the tab's path (`navigationDestination(item:)`) counts too.
        .tabViewBottomAccessory(isEnabled: showsTabs && tab != .search && tabAtRoot && window.typing == 0 && !window.asking) {
            AskAccessory(
                agent: model.recentAgent, enabled: model.hasComputers, showsRecap: tab == .home,
                ask: { withAnimation(.snappy(duration: Tokens.Motion.quick)) { window.asking = true } },
                create: { model.creating = .workspace(device: nil) }
            )
        }
        // Scrolling down shrinks the tabs and hides the bar; the top of the
        // list, or a tap on the shrunken tab, brings both back.
        .tabBarMinimizeBehavior(.onScrollDown)
        // The tabs' own search and New Workspace give way to these, and
        // each tab's bar ends with the avatar.
        .environment(\.newWorkspaceInBar, false)
        .environment(\.searchInTab, false)
        .environment(\.accountInBar, true)
        // The bar lifts into the composer over the keyboard, the tab dimmed
        // behind it; a screen opened meanwhile has its own.
        .overlay {
            if window.asking, tabAtRoot {
                AskComposer { withAnimation(.snappy(duration: Tokens.Motion.quick)) { window.asking = false } }
                    .transition(.opacity)
            }
        }
    }
}

#if DEBUG
extension RootView {
    /// For the simulator loop (`ios/README.md`), which cannot tap:
    /// `-pairLink URL` pairs without the camera (the desktop still
    /// approves), `-openLink URL` opens a Live Activity's link as a tap on
    /// the activity would, `-openTerm PANE` opens the terminal pane of
    /// whichever computer lists it, `-tab workspaces|pullRequests|search` picks
    /// that tab (`-search TEXT` types into Search) and `-tab settings` opens the account sheet (`-accountDetent
    /// large` raises it, `-accountFace nobody|unnamed|broken|LOGIN` picks
    /// its avatar), `-openWorkspace ID` opens that workspace in the Workspaces
    /// tab, `-newWorkspace YES` opens the new workspace form,
    /// `-openComputer YES` opens the first computer's page from Workspaces,
    /// `-editComputers YES` opens Settings > Computers in Edit, and
    /// `-openRelays YES` opens Settings' relays, and `-openNotifications YES`
    /// Settings > Notifications. In a
    /// chat, `-session YES` opens its session sheet and `-draft TEXT`
    /// types into the composer. `-voiceSay TEXT` runs a spoken command as
    /// if it were heard, as the simulator has no microphone, and
    /// `-voiceThen TEXT` follows it with another. `-sampleChat YES` opens a
    /// made-up chat, for screenshots without anyone's real prompts, and
    /// `-sampleChat effects` one with text sizes and message effects, and
    /// `-sampleChat activity` one running sub-agents, shells, and a plan.
    func followLaunchArguments() async {
        let defaults = UserDefaults.standard
        // `-demo YES` explores the demo, as its button does, and
        // `-demoChat PANE` then opens one of its chats (`DemoData`).
        if defaults.bool(forKey: "demo") {
            model.startDemo()
            if defaults.bool(forKey: "demoRelayRequest") {
                model.agents.perform(1, .addRelay(endpoint: "https://relay.example.org", token: "simulated-listen-token"),
                                     from: DemoData.studio, model: model)
            }
        }
        // `-demoChurn YES` has its computers report every 0.3 s, as live
        // ones do with each agent's status (`MenuScrollTests`).
        if defaults.bool(forKey: "demoChurn") {
            Task { [fleet = model.fleet] in
                while !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(300))
                    fleet.demoChurn()
                }
            }
        }
        if let pane = defaults.string(forKey: "demoChat"),
           let item = model.fleet.chatItems.first(where: { $0.key.pane == pane && DemoFleet.owns($0.key.device) }) {
            model.pendingRoute = .chat(item.key, title: item.chat.title)
        }
        // `-openLibrary all|media|mockup|file|link` opens the Library there.
        if let kind = defaults.string(forKey: "openLibrary"), !kind.isEmpty {
            model.pendingRoute = .library(LibraryQuery(kind: LibraryKind(rawValue: kind)))
        }
        if let link = defaults.string(forKey: "pairLink"),
           !model.computers.contains(where: { (try? PairingLink(link))?.fingerprint == $0.fingerprint }) {
            let pairing = PairingModel()
            pairing.pair(link, deviceName: "Simulator") { model.add($0) }
        }
        if let text = defaults.string(forKey: "openLink"), let url = URL(string: text) {
            // Lets the first home arrive, so the chat has its title.
            try? await Task.sleep(for: .seconds(2))
            model.open(url)
        }
        if defaults.bool(forKey: "openPair") {
            window.pairing = true
        }
        switch defaults.string(forKey: "tab") {
        case "workspaces": tab = .workspaces
        case "pullRequests": tab = .pullRequests
        case "search": tab = .search
        // A phone's Settings is the account sheet.
        case "settings": window.account = true
        default: break
        }
        if let tags = defaults.string(forKey: "computerTags"), let computer = model.computers.first {
            model.setTags(tags.split(separator: ",").map(String.init), for: computer)
        }
        if let words = defaults.string(forKey: "voiceSay") {
            try? await Task.sleep(for: .seconds(3))
            model.talk(saying: words)
            // `-voiceConfirm YES` presses Start.
            if defaults.bool(forKey: "voiceConfirm") {
                try? await Task.sleep(for: .seconds(5))
                await model.voice?.confirm()
            }
            // `-voiceThen TEXT` says something next, as a follow-up.
            if let next = defaults.string(forKey: "voiceThen") {
                try? await Task.sleep(for: .seconds(8))
                model.voice = nil
                try? await Task.sleep(for: .seconds(1))
                model.talk(saying: next)
            }
        }
        // `-ask TEXT` opens the quick question composer with TEXT typed.
        if let question = defaults.string(forKey: "ask") {
            model.quick.draft = question
            window.asking = true
        }
        if defaults.bool(forKey: "newWorkspace") {
            try? await Task.sleep(for: .seconds(2))
            model.creating = .workspace(device: nil)
        }
        // `-newChat YES` opens the New Chat form, for a chat outside any
        // project, of the first computer to connect, as its menu does.
        if defaults.bool(forKey: "newChat") {
            for _ in 0..<30 {
                if let machine = model.fleet.machines.first(where: { if case .online = $0.status { true } else { false } }) {
                    model.creating = .loose(device: machine.id)
                    break
                }
                try? await Task.sleep(for: .seconds(1))
            }
        }
        if let workspace = defaults.string(forKey: "openWorkspace") {
            try? await Task.sleep(for: .seconds(2))
            if let machine = model.fleet.machines.first(where: { $0.home?.workspaces.contains { $0.id == workspace } == true }) {
                tab = .workspaces
                workspacesPath.append(.workspace(WorkspaceKey(device: machine.id, workspace: workspace)))
            }
        }
        if defaults.string(forKey: "sampleChat") == "activity" {
            model.pendingRoute = .chat(.activitySample, title: "Rail on iOS")
        } else if defaults.string(forKey: "sampleChat") == "effects" {
            model.pendingRoute = .chat(.effectsSample, title: "Release checks")
        } else if defaults.string(forKey: "sampleChat") == "components" {
            model.pendingRoute = .chat(.componentsSample, title: "Today's release")
        } else if defaults.string(forKey: "sampleChat") == "bench" {
            model.pendingRoute = .chat(.benchSample, title: "Scroll performance")
        } else if defaults.bool(forKey: "sampleChat") {
            model.pendingRoute = .chat(.sample, title: "Weather widget")
        }
        if let pane = defaults.string(forKey: "openTerm") {
            try? await Task.sleep(for: .seconds(2))
            if let item = model.fleet.terminalItems.first(where: { $0.terminal.panes.contains { $0.pane == pane } }) {
                model.pendingRoute = .term(PaneKey(device: item.computer.device, pane: pane), title: item.terminal.label)
            }
        }
        await PullRequestsBench.runIfAsked(model: model)
        await HomeBench.runIfAsked()
    }
}
#endif

/// The form for a new workspace or chat, wherever it is presented.
struct CreatingSheet: View {
    let creating: Creating

    var body: some View {
        switch creating {
        case let .project(device): NewProjectSheet(device: device)
        case let .bots(device): NavigationStack { BotsView(device: device) }
        case let .loose(device): LooseChatSheet(device: device)
        case let .workspace(device, folder, session): NewWorkspaceSheet(device: device, folder: folder, session: session)
        case let .chat(device, workspace, label, agent): NewChatSheet(device: device, workspace: workspace, label: label, agent: agent)
        }
    }
}

extension View {
    func withRoutes() -> some View {
        navigationDestination(for: Route.self) { $0.screen.makesRoomForConnectionToast() }
    }

    /// Slides a tab's bar in and out with its stack. The screens pushed on
    /// the stack hide the bar themselves; on their own, it snaps back when
    /// they go.
    func slidesTabBar(hidden: Bool) -> some View {
        toolbar(hidden ? .hidden : .visible, for: .tabBar)
            .animation(.default, value: hidden)
    }
}

extension Route {
    @ViewBuilder var screen: some View {
        switch self {
        case let .chat(key, title): ChatScreen(key: key, title: title)
        case let .term(key, title): TerminalScreen(key: key, title: title)
        case let .workspace(key): WorkspaceScreen(key: key)
        case let .worktrees(key): WorktreesScreen(key: key)
        case let .changes(key): ChangesScreen(key: key)
        case let .browser(key, title): ServedBrowserScreen(key: key, title: title)
        case let .library(query): LibraryScreen(query: query)
        }
    }
}
