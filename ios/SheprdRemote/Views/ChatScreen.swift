import SheprdRemoteCore
import SwiftUI
import UIKit

/// Chat B: the latest turn as a document (the prompt as a heading, steps
/// folded to one line, the answer, then its diffs folded to a line each),
/// the running step pinned under the header, earlier turns summed up, and
/// questions in a bottom sheet. Once the prompt scrolls off the top, its
/// first three lines stay pinned there.
struct ChatScreen: View {
    @Environment(AppModel.self) private var model
    let key: PaneKey
    let title: String
    @State private var store: ChatStore?
    @State private var observer: ChatScreenObserver
    @State private var showingSession = false
    @State private var continuation: ConversationDestination?
    @State private var historyAfterSession = false
    @State private var showingPanel = false
    @State private var showingMachine = false
    @State private var expandedMachine = false
    @State private var machineStream = LiveMachineStream()
    @State private var panelDetent = PresentationDetent.medium
    @State private var filter = TurnFilterState()
    @State private var barWidth: CGFloat = 0
    @State private var nearby = OpenNearbyModel()
    @AppStorage(OpenNearby.key) private var openNearby = OpenNearby.fallback
    @Environment(\.scenePhase) private var scenePhase
    @Environment(WindowState.self) private var window: WindowState?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.workspaceDestination) private var workspaceDestination
    @Environment(\.stackPush) private var stackPush

    init(key: PaneKey, title: String) {
        self.key = key
        self.title = title
        _observer = State(initialValue: ChatScreenObserver(key: key, fallbackTitle: title))
    }

    /// The terminal route for this exact pane (not just the tab's primary
    /// agent pane).
    private var terminalRoute: Route? {
        observer.terminal.map { .term(key, title: $0.terminal.label) }
    }

    /// The active Sheprd VM, remote host display, or Android device bound to this chat.
    private var activeMachine: Home.Machine? {
        model.fleet.machines
            .first { $0.id == key.device }?
            .home?
            .liveTarget(forPane: key.pane, workspace: observer.workspacePill?.id)
    }

    /// The phone's stay near the chat's computer (presence); `nil` away.
    private var nearbyVisit: Int? {
        observer.computer.flatMap { model.nearbyVisit($0) }
    }

    /// The oldest question, shown until answered or swiped away.
    private var question: Binding<Permission?> {
        Binding(
            get: { observer.activeQuestion },
            set: { if $0 == nil { observer.dismissActiveQuestion() } }
        )
    }

    /// The person sees the chat: its window is in front, unlocked, and no
    /// sheet covers it.
    private var inFront: Bool {
        scenePhase == .active && !LockState.shared.hidesNames && !showingSession && !showingPanel && !expandedMachine
            && observer.activeQuestion == nil && window?.covered(model) != true
    }

    var body: some View {
        Group {
            if let store, observer.hasTranscript, let composerTranscript = observer.composerTranscript {
                ChatDocument(
                    key: key,
                    store: store,
                    observer: observer,
                    composerTranscript: composerTranscript,
                    canOpenSession: observer.terminal == nil,
                    openSession: { showingSession = true },
                    continueChat: { continuation = ConversationDestination(point: $0, session: store.transcript?.session?.id) },
                    filter: $filter,
                    nearby: nearby,
                    activeMachine: activeMachine,
                    showingMachine: $showingMachine,
                    expandedMachine: $expandedMachine,
                    machineStream: machineStream
                )
                // Installed outside `ChatDocument` so its `@Environment(\.openURL)`
                // routes UIKit text/heading/quote links through screen/file
                // link handling and the http/https-only allowlist.
                .opensScreenLinks(on: key.device)
                .browsesLinks(schemes: MarkdownView.webSchemes)
            } else if let problem = observer.problem {
                // No transcript, so no top chrome: the connection strip goes
                // here, where it explains why the chat can't load.
                VStack(spacing: 0) {
                    ChatLinkBanner(device: key.device).padding(.horizontal, 14)
                    ContentUnavailableView {
                        Label("Can't show this conversation", systemImage: "text.bubble")
                    } description: {
                        Text(problem)
                    } actions: {
                        if let route = terminalRoute {
                            RouteLink(route) { Text("Open the terminal") }.buttonStyle(.glassProminent)
                        }
                    }
                }
            } else {
                VStack(spacing: 0) {
                    ChatLinkBanner(device: key.device).padding(.horizontal, 14)
                    ProgressView("Loading the chat…").frame(maxHeight: .infinity)
                }
            }
        }
        // The title ribbon below the bar draws the chat's full name; the
        // navigation title is what Stage Manager and the app switcher use.
        .navigationTitle(LockState.shared.hidesNames ? "Sheprd" : observer.name)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .tabBar)
        .hidesConnectionToast()
        .toolbar {
            // The space pill takes the bar's leading side so the workspace
            // name stays visible alongside the trailing controls.
            if let pill = observer.workspacePill {
                ToolbarItem(placement: .topBarLeading) {
                    spacePill(pill)
                }
            }
            // Keeps the system from drawing a second truncated title between
            // the space pill and the trailing buttons; the full title lives in
            // the ribbon right under the bar.
            // An `EmptyView` counts as no item, and the title comes back.
            ToolbarItem(placement: .principal) {
                Color.clear.frame(width: 1, height: 1).accessibilityHidden(true)
            }
            ToolbarItem(placement: .topBarTrailing) { barButtons }
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { barWidth = $0 }
        .modifier(ConversationSheets(key: key, workspace: observer.workspacePill?.id, selection: $continuation))
        .sheet(isPresented: $showingSession, onDismiss: {
            if historyAfterSession { historyAfterSession = false; continuation = ConversationDestination() }
        }) {
            if let store {
                SessionSheet(key: key, store: store, name: observer.name, backend: observer.backendName, credit: observer.credit, history: {
                    historyAfterSession = true
                    showingSession = false
                }) {
                    showingSession = false
                    dismiss()
                }
                .environment(model)
                .presentationDetents([.medium, .large])
            }
        }
        .sheet(isPresented: $showingPanel) {
            if let store {
                AgentPanel(key: key, store: store, branchPullRequest: observer.branchPullRequest)
                    .environment(model)
                    .presentationDetents([.medium, .large], selection: $panelDetent)
                    .presentationBackground(Color(.systemGroupedBackground))
            }
        }
        .fullScreenCover(isPresented: $expandedMachine) {
            if let machine = activeMachine {
                LiveMachineSheet(device: key.device, machine: machine, stream: machineStream)
                    .environment(model)
            }
        }
        .onChange(of: activeMachine.map { "\($0.name)|\($0.hostId ?? "")" }, initial: true) {
            machineStream.syncTarget(device: key.device, machine: activeMachine)
        }
        .onChange(of: [nearbyVisit, openNearby == .automatic ? 1 : 0], initial: true) {
            if scenePhase == .active {
                nearby.update(key, computer: observer.computer, setting: openNearby, model: model)
            }
        }
        // Out of sight, or behind the lock, the chat is not being read:
        // nothing opens until the person is back.
        .onChange(of: LockState.shared.hidesNames) {
            if LockState.shared.hidesNames {
                nearby.stop()
            } else if scenePhase == .active {
                nearby.update(key, computer: observer.computer, setting: openNearby, model: model)
            }
        }
        .onChange(of: scenePhase) {
            if scenePhase == .active {
                nearby.update(key, computer: observer.computer, setting: openNearby, model: model)
            } else {
                nearby.stop()
            }
        }
        .sheet(item: question) { permission in
            QuestionSheet(key: key, permission: permission)
                .environment(model)
        }
        .onAppear {
            #if DEBUG
            if UserDefaults.standard.bool(forKey: "promptsOnly") { filter.promptsOnly = true }
            if key == .sample {
                let s = ChatStore(key: key, sample: .sample)
                store = s
                observer.attach(store: s, model: model)
                if UserDefaults.standard.bool(forKey: "session") { showingSession = true }
                return
            }
            if key == .benchSample {
                let s = ChatStore(key: key, sample: .benchSample)
                store = s
                observer.attach(store: s, model: model)
                return
            }
            if key == .activitySample {
                let s = ChatStore(key: key, sample: .activitySample)
                store = s
                observer.attach(store: s, model: model)
                openPanelForLaunchArgument()
                return
            }
            if key == .componentsSample {
                let s = ChatStore(key: key, sample: .componentsSample)
                store = s
                observer.attach(store: s, model: model)
                return
            }
            if key == .effectsSample {
                let play = UserDefaults.standard.string(forKey: "samplePlay")
                let sample = ChatStore(key: key, sample: .effectsSample(screen: play.flatMap(ScreenEffect.init(rawValue:)) ?? .confetti))
                store = sample
                observer.attach(store: sample, model: model)
                if let play {
                    Task {
                        try? await Task.sleep(for: .seconds(1))
                        sample.playSample(play)
                    }
                }
                return
            }
            #endif
            let s = model.fleet.openChat(key)
            store = s
            observer.attach(store: s, model: model)
            model.recentDevice = key.device
            #if DEBUG
            // The simulator loop's `-session YES` opens the session sheet.
            if UserDefaults.standard.bool(forKey: "session") { showingSession = true }
            // `-agentPanel YES` opens the activity panel, `-agentPanel large`
            // at full height.
            openPanelForLaunchArgument()
            #endif
        }
        .onDisappear {
            observer.detach()
            if let store { model.fleet.closeChat(store) }
            nearby.stop()
        }
        .readsPane(key)
        .onChange(of: inFront, initial: true) { _, now in observer.reading = now }
    }

    #if DEBUG
    private func openPanelForLaunchArgument() {
        let defaults = UserDefaults.standard
        if defaults.string(forKey: "agentPanel") == "large" { panelDetent = .large }
        if defaults.bool(forKey: "agentPanel") || defaults.string(forKey: "agentPanel") == "large" { showingPanel = true }
    }
    #endif

    /// The computer to offer opening this chat on, while near it.
    private var nearbyComputer: Computer? {
        model.openNearby.showsButton(visit: nearbyVisit, setting: openNearby) ? observer.computer : nil
    }

    /// How many buttons this chat has besides the three every chat keeps.
    private var extraButtons: Int {
        [nearbyComputer != nil, terminalRoute != nil, activeMachine != nil].count { $0 }
    }

    /// Whether the bar has room for every button and the workspace's name.
    private var roomyBar: Bool { barWidth >= 600 }

    /// The bar's trailing buttons, in one item: the system folds separate
    /// items into its own menu well before the bar is full, the last first.
    /// The prompts, the desktop rail's activity, and the session with its
    /// context are always there and end the row, so each keeps its place;
    /// what only some chats have comes before them.
    private var barButtons: some View {
        HStack(spacing: 0) {
            Group {
                if extraButtons > 1, !roomyBar {
                    Menu { extras(inMenu: true) } label: { Image(systemName: "ellipsis").modifier(BarButtonFrame()) }
                        .accessibilityLabel("More")
                } else {
                    extras(inMenu: false)
                }
                PromptsFilterButton(active: filter.promptsOnly, count: observer.promptCount) {
                    withAnimation(.snappy(duration: 0.34)) {
                        filter.toggleFilter()
                    }
                }
                .disabled(observer.promptCount == 0 && !filter.promptsOnly)
                AgentPanelButton(running: observer.runningActivities) { showingPanel = true }
                    .disabled(!observer.hasTranscript)
                Button { showingSession = true } label: {
                    ContextRing(percent: observer.usagePercent).modifier(BarButtonFrame())
                }
                .accessibilityIdentifier("chat-bar-session")
                .accessibilityHint("Shows the agent, model, and context window")
                .disabled(!observer.hasTranscript)
            }
            .buttonStyle(.plain)
        }
    }

    /// The buttons only some chats have: an icon each in the bar, a titled
    /// row each in the menu.
    @ViewBuilder
    private func extras(inMenu: Bool) -> some View {
        if let nearbyComputer {
            OpenNearbyButton(key: key, computer: nearbyComputer, nearby: nearby, inMenu: inMenu)
        }
        if let route = terminalRoute {
            if inMenu, let stackPush {
                // A navigation link does nothing inside a menu.
                Button("Open the terminal", systemImage: "apple.terminal") { stackPush.push(route) }
            } else if inMenu {
                RouteLink(route) { Label("Open the terminal", systemImage: "apple.terminal") }
            } else {
                RouteLink(route) { Image(systemName: "apple.terminal").modifier(BarButtonFrame()) }
                    .fixedSize()
                    .accessibilityLabel("Open the terminal")
            }
        }
        if let machine = activeMachine {
            if !inMenu {
                LiveMachineButton(machine: machine, active: showingMachine, action: toggleMachine)
            } else {
                Button(showingMachine ? "Hide \(machine.name)" : "Show \(machine.name)",
                       systemImage: machine.isAndroid ? "iphone" : "desktopcomputer", action: toggleMachine)
            }
        }
    }

    private func toggleMachine() {
        withAnimation(.snappy) { showingMachine.toggle() }
    }

    /// The widest the workspace pill's label may be. The buttons come first:
    /// short of room, the system folds them all into a menu of its own. 137
    /// is Back, the margins and gaps, and the pill's and buttons' own padding.
    private var pillWidth: CGFloat {
        if roomyBar { return 240 }
        let buttons = 3 + (extraButtons > 0 ? 1 : 0)
        return min(150, barWidth - 137 - CGFloat(buttons) * BarButtonFrame.width)
    }

    @ViewBuilder
    private func spacePill(_ workspace: ChatScreenObserver.WorkspacePill) -> some View {
        let workspaceKey = WorkspaceKey(device: key.device, workspace: workspace.id)
        switch workspaceDestination {
        case .pending:
            Button { model.pendingWorkspace = workspaceKey } label: {
                spacePillLabel(workspace)
            }
            .accessibilityLabel("Go to \(workspace.label)")
        case .dismiss:
            Button { dismiss() } label: {
                spacePillLabel(workspace)
            }
            .accessibilityLabel("Go to \(workspace.label)")
        case .push:
            if let stackPush {
                // Back to the workspace when it is on the path below.
                Button { stackPush.push(.workspace(workspaceKey)) } label: {
                    spacePillLabel(workspace)
                }
                .accessibilityLabel("Go to \(workspace.label)")
            } else {
                NavigationLink(value: Route.workspace(workspaceKey)) {
                    spacePillLabel(workspace)
                }
                .accessibilityLabel("Go to \(workspace.label)")
            }
        }
    }

    private func spacePillLabel(_ workspace: ChatScreenObserver.WorkspacePill) -> some View {
        HStack(spacing: 5) {
            Image(systemName: "square.stack.3d.up")
                .foregroundStyle(.tint)
            // Under this, a name is two letters and an ellipsis.
            if pillWidth >= 80 {
                Text(LockState.shared.hidesNames ? "Space" : workspace.label)
                    .font(.subheadline.weight(.semibold))
                    .lineLimit(1)
            }
        }
        .frame(maxWidth: max(24, pillWidth), alignment: .leading)
    }
}

struct ContextRing: View {
    /// How full the context is; nil, an empty ring, before the agent says.
    var percent: Int?
    var size: CGFloat = 20
    var lineWidth: CGFloat = 3

    var body: some View {
        ZStack {
            Circle().stroke(.quaternary, lineWidth: lineWidth)
            Circle().trim(from: 0, to: Double(percent ?? 0) / 100)
                .stroke((percent ?? 0) > 80 ? AnyShapeStyle(.orange) : AnyShapeStyle(.tint), style: StrokeStyle(lineWidth: lineWidth, lineCap: .round))
                .rotationEffect(.degrees(-90))
        }
        .frame(width: size, height: size)
        .accessibilityLabel(percent.map { "Context \($0) percent full" } ?? "Session")
    }
}

struct ChatDocument: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL
    let key: PaneKey
    let store: ChatStore
    let observer: ChatScreenObserver
    let composerTranscript: Transcript
    let canOpenSession: Bool
    let openSession: () -> Void
    let continueChat: (ResponsePoint?) -> Void
    @Binding var filter: TurnFilterState
    let nearby: OpenNearbyModel
    let activeMachine: Home.Machine?
    @Binding var showingMachine: Bool
    @Binding var expandedMachine: Bool
    let machineStream: LiveMachineStream
    @State private var problem: String?
    /// How many of the latest turns show; earlier ones load on request.
    @State private var shownTurns = 5
    /// Scroll chrome published by `ChatTableController` only when a flag flips.
    @State private var chrome = ChatChromeState()
    /// Whether the title's prompt panel is open; its scrim covers the
    /// composer's bar as well as the chat.
    @State private var promptPanelOpen = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var scenePhase

    /// Lines stay this wide at most on an iPad or an unfolded iPhone, so
    /// the answer reads like a page rather than a banner.
    static let readableWidth: CGFloat = 680

    var body: some View {
        let terminal = observer.terminal
        ChatTable(
            key: key,
            store: store,
            model: model,
            chrome: chrome,
            config: ChatTableController.Config(shownTurns: shownTurns, filter: filter, problem: problem),
            active: scenePhase == .active,
            actions: tableActions
        )
        .equatable()
        .task(id: model.responseJump?.1) {
            guard let (target, id) = model.responseJump, target == key else { return }
            model.responseJump = nil
            filter.clear()
            shownTurns = max(shownTurns, store.transcript?.entries.count ?? 0)
            try? await Task.sleep(for: .milliseconds(200))
            chrome.controller?.scrollToResponse(id)
        }
        .onChange(of: filter.promptsOnly) { _, now in
            chrome.showTopBars()
            if now {
                chrome.scrollToBottom(animated: true)
            }
        }
        // Back in the app, or a fresh snapshot replacing the cached one: a
        // reader at the latest stays there.
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { chrome.controller?.handleActiveOrFresh() }
        }
        .onChange(of: observer.stale) { _, stale in
            if !stale { chrome.controller?.handleActiveOrFresh() }
        }
        .coordinateSpace(.named(ChatEffectsModel.space))
        .modifier(WizzShake(since: store.effects.ledger.playing(at: .now).flatMap { $0.effect == .wizz ? $0.since : nil }))
        // A screen effect plays over the chat alone, never the composer,
        // and takes no touches.
        .overlay {
            let effects = store.effects
            ScreenEffectOverlay(playing: effects.ledger.playing(at: .now)) { [effects] playing in
                effects.target(of: playing)
            }
        }
        // Floating scroll chrome lives in isolated subviews over the safe area
        // (not inside `.safeAreaBar`), so toggling them during scroll neither
        // rebuilds `ChatDocument` nor changes `table.adjustedContentInset`.
        .overlay(alignment: .top) {
            ChatTopChromeOverlay(
                chrome: chrome,
                title: LockState.shared.hidesNames ? "Sheprd" : observer.name,
                subtitle: observer.subtitle,
                favorite: observer.favoriteTarget,
                canOpenSession: canOpenSession,
                promptsOnly: filter.promptsOnly,
                openSession: openSession,
                toggleFavorite: {
                    if let target = observer.favoriteTarget { model.toggleFavorite(target) }
                },
                device: key.device,
                activeMachine: activeMachine,
                showingMachine: $showingMachine,
                expandedMachine: $expandedMachine,
                machineStream: machineStream,
                panelOpen: $promptPanelOpen
            )
        }
        .overlay(alignment: .bottomTrailing) {
            ChatJumpButtonOverlay(chrome: chrome)
        }
        .opacity(observer.stale ? 0.6 : 1)
        // A bar, not an inset: what scrolls under it fades as under the
        // system's own toolbars.
        .safeAreaBar(edge: .bottom) {
            // The running turn's status sits where the turn grows, just
            // above the composer, not over the earlier answers at the top.
            VStack(spacing: 8) {
                if let terminal {
                    let waiting = terminal.agent?.pane == key.pane ? terminal.needsYou : false
                    PromptCard(key: key, agent: composerTranscript.agent, waiting: waiting, terminal: .term(key, title: terminal.terminal.label))
                }
                OpenNearbyCapsule(key: key, nearby: nearby, width: Self.readableWidth)
                if observer.isWorking {
                    RunningCapsule(startedMs: observer.turnStartedMs, tools: observer.workingTools)
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                }
                authOverlay
                Composer(
                    key: key,
                    store: store,
                    transcript: composerTranscript,
                    destination: terminal == nil ? .chat : .terminal,
                    credit: observer.credit,
                    problem: $problem, history: { continueChat(nil) }
                )
                .frame(maxWidth: Self.readableWidth + 40)
                .frame(maxWidth: .infinity)
            }
            .animation(.snappy, value: observer.isWorking)
            // The bar is drawn over the chat's own scrim, so it gets its own.
            .overlay {
                if promptPanelOpen {
                    PromptPanelScrim {
                        withAnimation(PromptTitleRibbon.motion(opening: false, reduceMotion: reduceMotion)) {
                            promptPanelOpen = false
                        }
                    }
                }
            }
        }
    }

    private var tableActions: ChatTableController.Actions {
        let fleet = model.fleet
        let key = key
        let terminal = observer.terminal
        let openURL = openURL
        return ChatTableController.Actions(
            fork: { continueChat($0) },
            openURL: { openURL($0) },
            togglePeek: { turnId in
                withAnimation(.snappy(duration: 0.34)) {
                    filter.togglePeek(turnId)
                }
            },
            showFullHere: { turnId, allTurns in
                shownTurns = TurnFilterState.expandedShownTurns(
                    current: shownTurns,
                    allTurns: allTurns,
                    jumpingTo: turnId
                )
                withAnimation(.snappy(duration: 0.34)) {
                    filter.clear()
                }
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(50))
                    chrome.scrollToPrompt(turnId, animated: true)
                }
            },
            loadEarlier: { shownTurns += 10 },
            sendNow: { sendNow($0) },
            unqueue: { unqueue($0) },
            sendChatReply: { text in
                if terminal != nil {
                    do {
                        try await fleet.call(key.device) { client, token in
                            try await client.termPaste(text, pane: key.pane, bearer: token)
                            try await client.termKeys(["enter"], pane: key.pane, bearer: token)
                        }
                        return nil
                    } catch {
                        return error.localizedDescription
                    }
                }
                return await fleet.send(.prompt(text: text, shortcuts: model.shortcuts.hints), to: key)
            }
        )
    }

    private func unqueue(_ queued: Queued) {
        Task { problem = await model.fleet.send(.unqueue(queued.id), to: key) }
    }

    @ViewBuilder
    private var authOverlay: some View {
        if let auth = observer.auth {
            AgentAuthCard(auth: auth) { command in
                Task { problem = await model.fleet.send(command, to: key) }
            }
            .frame(maxWidth: Self.readableWidth + 40)
            .frame(maxWidth: .infinity)
        }
    }

    private func sendNow(_ queued: Queued) {
        Task { problem = await model.fleet.send(.sendNow(queued.id), to: key) }
    }
}

/// Chat's UIKit transcript table (`ChatTableController`) in SwiftUI.
/// `Equatable` keeps SwiftUI from updating the controller on unrelated
/// streaming or churn redraws; the controller follows `ChatStore` itself.
private struct ChatTable: UIViewControllerRepresentable, Equatable {
    let key: PaneKey
    let store: ChatStore
    let model: AppModel
    let chrome: ChatChromeState
    let config: ChatTableController.Config
    let active: Bool
    let actions: ChatTableController.Actions

    nonisolated static func == (lhs: ChatTable, rhs: ChatTable) -> Bool {
        lhs.key == rhs.key && lhs.config == rhs.config && lhs.active == rhs.active
    }

    func makeUIViewController(context: Context) -> ChatTableController {
        let controller = ChatTableController(key: key, store: store, model: model)
        controller.chrome = chrome
        controller.actions = actions
        controller.active = active
        controller.configure(config)
        controller.loadViewIfNeeded()
        return controller
    }

    func updateUIViewController(_ controller: ChatTableController, context: Context) {
        controller.chrome = chrome
        controller.actions = actions
        controller.active = active
        controller.configure(config)
    }
}

/// Toolbar button that toggles prompts-only mode.
private struct PromptsFilterButton: View {
    let active: Bool
    let count: Int
    let toggle: () -> Void

    var body: some View {
        Button(action: toggle) {
            Image(systemName: "line.3.horizontal.decrease")
                .fontWeight(active ? .semibold : .regular)
                .foregroundStyle(active ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
                .background {
                    if active { Circle().fill(.tint).frame(width: 34, height: 34) }
                }
                .modifier(BarButtonFrame())
        }
        .haptic(.selection, trigger: active)
        .accessibilityIdentifier("chat-bar-prompts")
        .accessibilityLabel("My prompts only")
        .accessibilityValue(active ? "On, \(count) prompt\(count == 1 ? "" : "s")" : "Off")
        .accessibilityHint("Collapses responses so only prompts you sent show")
    }
}

/// The room each button takes in the chat's bar, all of it to tap.
struct BarButtonFrame: ViewModifier {
    static let width: CGFloat = 44

    func body(content: Content) -> some View {
        content
            .font(.body)
            .frame(width: Self.width, height: Tokens.Size.tapTargetIOS)
            .contentShape(.rect)
    }
}

/// Full-width Liquid Glass ribbon directly under the navigation bar: gives the
/// chat title and model line room to breathe. The prompts filter shows only
/// as the selected toolbar button, so filtering adds nothing here.
///
/// A chat named after its latest prompt has a `PromptTitleRibbon` instead.
private struct ChatTitleRibbon: View {
    let title: String
    let subtitle: String
    let favorite: FavoriteTarget?
    let canOpenSession: Bool
    let openSession: () -> Void
    let toggleFavorite: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            session
            if let favorite {
                Button(action: toggleFavorite) {
                    FavoriteStarIcon(favorite: favorite.favorite)
                        .font(.body.weight(.semibold))
                        .frame(width: 32, height: 32)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .haptic(.selection, trigger: favorite.favorite)
                .accessibilityIdentifier("chat-favorite-button")
                .accessibilityLabel(favorite.favorite ? "Remove from Favorites" : "Add to Favorites")
                .accessibilityAddTraits(favorite.favorite ? .isSelected : [])
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .chatBarGlass(.rect(cornerRadius: 18))
        .frame(maxWidth: ChatDocument.readableWidth + 40)
        .padding(.horizontal, 14)
        .padding(.top, 4)
        .padding(.bottom, 2)
    }

    /// What VoiceOver reads for the session button: every line it shows,
    /// or the title when it shows none.
    static func sessionLabel(title: String, subtitle: String, fallback: String) -> String {
        let lines = [title, subtitle].filter { !$0.isEmpty }
        return lines.isEmpty ? fallback : lines.joined(separator: ", ")
    }

    private var session: some View {
        Button(action: openSession) {
            VStack(alignment: .leading, spacing: 1) {
                Text(title).font(.subheadline.weight(.semibold)).lineLimit(1)
                if !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("chat-session-title")
        .accessibilityLabel(Self.sessionLabel(title: title, subtitle: subtitle, fallback: title))
        .disabled(!canOpenSession)
        .accessibilityHint(canOpenSession ? "Shows the session's settings" : "")
    }
}

extension View {
    /// Glass for the bars over the top of the chat. Plain glass over a white
    /// page all but vanishes, so a hairline and a soft shadow outline it.
    func chatBarGlass(_ shape: some InsettableShape) -> some View {
        glassEffect(.regular, in: shape)
            .overlay(shape.strokeBorder(.separator, lineWidth: 1))
            .shadow(color: .black.opacity(0.12), radius: 10, y: 3)
    }
}

/// Isolated overlay for the floating session title ribbon and pinned prompt so
/// scroll-driven visibility flips never rebuild `ChatDocument` or resize
/// `table.adjustedContentInset`.
private struct ChatTopChromeOverlay: View {
    let chrome: ChatChromeState
    let title: String
    let subtitle: String
    let favorite: FavoriteTarget?
    let canOpenSession: Bool
    let promptsOnly: Bool
    let openSession: () -> Void
    let toggleFavorite: () -> Void
    let device: String
    let activeMachine: Home.Machine?
    @Binding var showingMachine: Bool
    @Binding var expandedMachine: Bool
    let machineStream: LiveMachineStream
    @Binding var panelOpen: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let barsVisible = !chrome.topBarsHidden
        // A title cut from the latest prompt opens a panel with the whole
        // prompt, so the prompt is not pinned under it as well. A brief's
        // title repeats its goal; the panel still shows all of it.
        let titlePrompt = chrome.latestPrompt.flatMap { ChatTitle.repeats(title, prompt: $0) ? chrome.latestPromptFull ?? $0 : nil }
        let promptVisible = barsVisible && !promptsOnly && chrome.promptAbove && titlePrompt == nil
            && chrome.latestPrompt != nil && chrome.latestTurnId != nil
        VStack(spacing: 6) {
            if barsVisible {
                Group {
                    if let titlePrompt, let latestId = chrome.latestTurnId {
                        PromptTitleRibbon(
                            title: title,
                            subtitle: subtitle,
                            prompt: titlePrompt,
                            open: panelOpen,
                            favorite: favorite?.favorite,
                            toggle: { setPanel(open: !panelOpen) },
                            reveal: {
                                setPanel(open: false)
                                chrome.scrollToPrompt(latestId, animated: true)
                            },
                            openSession: canOpenSession ? {
                                setPanel(open: false)
                                openSession()
                            } : nil,
                            toggleFavorite: toggleFavorite
                        )
                    } else {
                        ChatTitleRibbon(
                            title: title,
                            subtitle: subtitle,
                            favorite: favorite,
                            canOpenSession: canOpenSession,
                            openSession: openSession,
                            toggleFavorite: toggleFavorite
                        )
                    }
                }
                .transition(.move(edge: .top).combined(with: .opacity))
            }

            ChatLinkBanner(device: device)
                .frame(maxWidth: ChatDocument.readableWidth + 40)
                .padding(.horizontal, 14)

            if showingMachine, !expandedMachine, let machine = activeMachine {
                LiveMachineBanner(
                    device: device,
                    machine: machine,
                    stream: machineStream,
                    onExpand: { expandedMachine = true },
                    onClose: { withAnimation(.snappy) { showingMachine = false } }
                )
                .frame(maxWidth: ChatDocument.readableWidth)
                .transition(.move(edge: .top).combined(with: .opacity))
            }

            if promptVisible, let prompt = chrome.latestPrompt, let latestId = chrome.latestTurnId {
                PinnedPrompt(text: prompt) {
                    chrome.scrollToPrompt(latestId, animated: true)
                }
                .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .animation(.snappy(duration: 0.25), value: barsVisible)
        .animation(.snappy(duration: 0.25), value: promptVisible)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background {
            if panelOpen {
                PromptPanelScrim { setPanel(open: false) }
            }
        }
        .onChange(of: barsVisible && titlePrompt != nil) { _, shown in
            if !shown { panelOpen = false }
        }
    }

    private func setPanel(open: Bool) {
        withAnimation(PromptTitleRibbon.motion(opening: open, reduceMotion: reduceMotion)) {
            panelOpen = open
        }
    }
}

/// Isolated overlay for the jump-to-latest button so `chrome.away` toggles
/// never rebuild `ChatDocument`, resize `.safeAreaBar(edge: .bottom)`, or
/// tear down and recreate its Liquid Glass backdrop mid-scroll.
private struct ChatJumpButtonOverlay: View {
    let chrome: ChatChromeState

    var body: some View {
        let shown = chrome.away
        Button {
            chrome.scrollToBottom(animated: true)
        } label: {
            Image(systemName: "arrow.down").font(.body.weight(.semibold)).frame(width: 36, height: 36)
        }
        .buttonStyle(.glass).buttonBorderShape(.circle)
        .accessibilityLabel("Jump to the latest")
        .padding(.trailing, 16)
        .padding(.bottom, 8)
        .opacity(shown ? 1 : 0)
        .scaleEffect(shown ? 1 : 0.85)
        .allowsHitTesting(shown)
        .accessibilityHidden(!shown)
        .animation(.snappy, value: shown)
    }
}

/// The latest prompt, three lines at most, over the top of the chat while
/// its heading is scrolled away; a tap scrolls back to it.
struct PinnedPrompt: View {
    static let anchor = "latest-prompt"
    let text: String
    let reveal: () -> Void

    var body: some View {
        Button(action: reveal) {
            HStack(alignment: .top, spacing: 10) {
                Rectangle().fill(.tint).frame(width: 3)
                Text(text).font(.subheadline.weight(.semibold)).lineLimit(3)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 14).padding(.vertical, 10)
            .chatBarGlass(.rect(cornerRadius: 16))
        }
        .buttonStyle(.plain)
        .frame(maxWidth: ChatDocument.readableWidth + 40)
        .padding(.horizontal, 14)
        .padding(.bottom, 2)
        .accessibilityIdentifier("chat-pinned-prompt")
        .accessibilityLabel("Your prompt: \(text)")
        .accessibilityHint("Scrolls to it")
    }
}

/// A prompt on its way, until the transcript shows it as a turn or queued.
struct OutgoingRow: View {
    let outgoing: Outgoing
    let computer: String
    let agent: String

    var body: some View {
        VStack(alignment: .trailing, spacing: 4) {
            VStack(alignment: .leading, spacing: 6) {
                if !outgoing.text.isEmpty { Text(outgoing.text).lineLimit(6) }
                let pictures = outgoing.uploads.count
                if pictures > 0 {
                    Label("\(pictures) picture\(pictures == 1 ? "" : "s")", systemImage: "photo")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
            .padding(.horizontal, 14).padding(.vertical, 10)
            .background(.tint.opacity(0.18), in: .rect(cornerRadius: 16))
            ThinProgress(value: outgoing.progress).frame(width: 140)
            Text(stageLine).font(.caption).foregroundStyle(.secondary).monospacedDigit()
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
        .transition(.move(edge: .bottom).combined(with: .opacity))
        .accessibilityElement(children: .combine)
    }

    private var stageLine: String {
        switch outgoing.stage {
        case .uploading:
            let pictures = outgoing.uploads.count == 1 ? "picture" : "pictures"
            return "Uploading \(pictures)… \(Int((outgoing.progress / 0.8 * 100).rounded()))%"
        case .toComputer: return "Sending to \(computer)…"
        case .toAgent: return "Sending to \(agent)…"
        }
    }
}

/// What the agent is doing now, pinned above the composer.
private struct RunningCapsule: View {
    let startedMs: UInt64?
    let tools: [Tool]

    var body: some View {
        let current = tools.last { $0.status == .inProgress } ?? tools.last { $0.status == .pending }
        HStack(spacing: 8) {
            ProgressView().controlSize(.small)
            Text(current?.title ?? "Thinking").font(.subheadline.weight(.medium)).lineLimit(1)
            Spacer()
            if let started = startedMs {
                Text(timerInterval: Date(timeIntervalSince1970: Double(started) / 1000)...Date.distantFuture, countsDown: false)
                    .font(.subheadline.monospacedDigit()).foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, 14).padding(.vertical, 9)
        .glassEffect(.regular, in: .capsule)
        .frame(maxWidth: ChatDocument.readableWidth)
        .padding(.horizontal, 16)
    }
}
