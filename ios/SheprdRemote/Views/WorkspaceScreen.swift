import SheprdGitHub
import SheprdRemoteCore
import SwiftUI

/// One workspace, opened from the Workspaces tab: its branch and pull
/// request, its tabs, and buttons to start another tab: a terminal and the
/// agent last started, with the other agents folded below them.
struct WorkspaceScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.routeOpener) private var opener
    @Environment(\.stackPush) private var stackPush
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let key: WorkspaceKey
    @State private var history: ConversationDestination?
    @State private var liveTab: Home.Browser?
    @State private var agents: [AgentChoice] = []
    /// What a tap is starting: an agent's id, or `terminal`.
    @State private var starting: String?
    @State private var problem: String?
    /// The agents beyond the two large buttons are unfolded.
    @State private var showsOthers = false
    /// A tab just started, shown as soon as it exists, where the stack
    /// takes no routes (`show`).
    @State private var opened: Route?
    /// Files changed and not committed; `nil` until Sheprd says.
    @State private var changedFiles: Int?
    @State private var fileAccess: CheckoutFiles?
    @State private var renaming = false
    @State private var newName = ""
    /// Why the last rename failed, shown apart from a tab that did not start.
    @State private var renameProblem: String?
    /// The name a rename asked for, shown with a spinner until the
    /// computer's next `home` carries it, the request fails, or it times out.
    @State private var pendingName: String?
    /// What a row's swipe asked to close, waiting for confirmation.
    @State private var closing: CloseTarget?
    @State private var labels: AgentLabelDraft?
    #if DEBUG
    /// `-openChanges` has opened the changes.
    @State private var openedChanges = false
    #endif
    /// The repository's worktrees are open, for the simulator loop.
    @State private var showsWorktrees = false
    /// The agent asked for a name, shown with a spinner until it answers.
    @State private var askedAgent: String?
    /// The pictures in the workspace's chats, its tabs combined.
    @State private var pictures = WorkspacePictureStore()
    /// What the person is asked to confirm: closing, or deleting the worktree.
    @State private var confirming: Ending?
    /// Whether the deletion asked about discards uncommitted changes.
    @State private var discarding = false
    /// What is on its way to the computer.
    @State private var ending: Ending?
    /// Why the last close or deletion failed.
    @State private var endProblem: EndProblem?
    @Environment(\.dismiss) private var dismiss

    private static let terminal = "terminal"

    var body: some View {
        let machine = model.fleet.machines.first { $0.id == key.device }
        if let machine, let workspace = machine.home?.workspaces.first(where: { $0.id == key.workspace }) {
            content(machine, workspace)
                .sheet(item: $history) { request in
                    ChatContinuations(workspace: key, selection: request) { target, title, _ in
                        guard request.finish(ifPresented: &history) else { return }
                        show(.chat(target, title: title))
                    }
                }
                .sheet(item: $labels) { draft in
                    LabelEditor(draft: draft, fleet: model.fleet)
                        .presentationDetents([.height(draft.canShare ? 540 : 340), .large])
                        .presentationDragIndicator(.visible)
                }
        } else {
            ContentUnavailableView("This workspace is gone", systemImage: "folder.badge.questionmark",
                                   description: Text("It was closed in Sheprd, or its computer is not connected."))
        }
    }

    private func manageLabels(_ key: PaneKey?) -> (@MainActor @Sendable () -> Void)? {
        guard let key else { return nil }
        return {
            guard let machine = model.fleet.machines.first(where: { $0.id == key.device }), let home = machine.home else { return }
            labels = AgentLabelDraft(key: key, host: machine.computer.name, home: home)
        }
    }

    private func content(_ machine: Fleet.Machine, _ workspace: Home.Workspace) -> some View {
        let chats = model.fleet.chatItems.filter { $0.computer.device == key.device && $0.workspace.id == key.workspace }
        let terminals = model.fleet.terminalItems.filter { $0.computer.device == key.device && $0.workspace.id == key.workspace }
        let namer = chats.filter { $0.chat.summary?.connected == true }
            .max { namingActivity($0) < namingActivity($1) }
        return endingDialogs(List {
            Section {
                StackLink(.worktrees(key)) {
                    WorkspaceRowLabel { Summary(workspace: workspace) }
                }
                NavigationLink {
                    ComputerScreen(device: key.device).makesRoomForConnectionToast()
                } label: {
                    WorkspaceRowLabel {
                        ComputerRow(computer: machine.computer, name: model.displayName(machine.computer), status: machine.presentedStatus)
                    }
                }
                LinkedIssue(key: key)
                if let pullRequest = workspace.pullRequest, DemoPullRequest.shows(pullRequest, on: key.device) {
                    // The demo's has a conversation of its own to show.
                    NavigationLink {
                        PullRequestDetailScreen(target: DemoPullRequest.target, summary: DemoPullRequest.summary)
                            .makesRoomForConnectionToast()
                    } label: {
                        WorkspaceRowLabel { PullRequestRow(pullRequest: pullRequest) }
                    }
                } else if let badge = workspace.pullRequest, let target = PullRequestTarget.badge(workspace) {
                    let pullRequest = GitHubDirect.shared.merges.contains(target)
                        ? Home.PullRequest(number: badge.number, url: badge.url, tone: .merged) : badge
                    let route = PullRequestRoute(
                        host: target.host, owner: target.owner, repo: target.repo, number: target.number,
                        url: PullRequestLink.https(pullRequest.url)
                    )
                    let title = GitHubDirect.shared.title(for: route)
                    NavigationLink {
                        PullRequestDetailScreen(
                            target: target,
                            summary: PullRequestSummary(number: pullRequest.number, title: title, url: pullRequest.url,
                                                        look: PullRequestLook(tone: pullRequest.tone))
                        ).makesRoomForConnectionToast()
                    } label: {
                        WorkspaceRowLabel { PullRequestRow(pullRequest: pullRequest, title: title) }
                    }
                } else if let pullRequest = workspace.pullRequest, let url = PullRequestLink.https(pullRequest.url) {
                    Link(destination: url) { WorkspaceRowLabel { PullRequestRow(pullRequest: pullRequest) } }.tint(.primary)
                }
                Button("Agent history", systemImage: "clock.arrow.circlepath") { history = ConversationDestination() }
                if workspace.branch != nil {
                    RouteLink(.changes(key)) {
                        WorkspaceRowLabel(showsDisclosure: opener == nil) {
                            ChangesRow(count: changedFiles, uncommitted: workspace.uncommitted ?? false)
                        }
                    }
                    if let fileAccess, fileAccess.branch == workspace.branch {
                        NavigationLink {
                            FilesScreen(files: fileAccess).makesRoomForConnectionToast()
                        } label: {
                            WorkspaceRowLabel { Label("Files", systemImage: "folder") }
                        }
                    }
                }
                NavigationLink {
                    AutomationScreen(device: key.device, workspace: key.workspace)
                } label: {
                    WorkspaceRowLabel {
                        HStack(spacing: Tokens.Space.l) {
                            Image(systemName: "bolt").font(.system(size: Tokens.Icon.sm, weight: .semibold))
                                .frame(width: 28, height: 28).background(.fill.secondary, in: .rect(cornerRadius: 28 * 0.28))
                            Text("Automations")
                        }
                    }
                }
            }
            .navigationLinkIndicatorVisibility(.hidden)
            Section {
                ForEach(chats) { item in
                    RouteLink(.chat(item.key, title: item.chat.title), manageLabels: manageLabels(item.key)) {
                        WorkspaceRowLabel(showsDisclosure: opener == nil, unread: item.unread) {
                            ChatRowLabel(item: item, showsComputer: false, showsWorkspace: false, showsPullRequest: false)
                        }
                    }
                    .closeSwipe(.chat(item.key, title: item.chat.title), closing: $closing)
                    .summarizeSwipe(item.key)
                }
                ForEach(terminals.filter { $0.agent != nil }) { item in
                    if let route = item.route {
                        RouteLink(route, manageLabels: manageLabels(HomeRow.agent(item).readTarget?.key)) {
                            WorkspaceRowLabel(showsDisclosure: opener == nil, unread: item.unread) {
                                AgentTerminalRowLabel(item: item, showsComputer: false, showsWorkspace: false, showsPullRequest: false)
                            }
                        }
                        .closeSwipe(item.closeTarget, closing: $closing)
                    }
                }
                ForEach(terminals.filter { $0.agent == nil }) { item in
                    if let pane = item.terminal.firstPane {
                        RouteLink(.term(PaneKey(device: key.device, pane: pane.pane), title: item.terminal.label)) {
                            WorkspaceRowLabel(showsDisclosure: opener == nil) {
                                TerminalRowLabel(terminal: item.terminal)
                            }
                        }
                        .closeSwipe(item.closeTarget, closing: $closing)
                    }
                }
                ForEach(workspace.browserTabs) { browser in
                    if browser.live == true && browser.kind == .web {
                        Button { liveTab = browser } label: {
                            WorkspaceRowLabel {
                                HStack {
                                    BrowserRowLabel(browser: browser)
                                    Spacer()
                                    Image(systemName: "desktopcomputer")
                                }
                            }
                        }.tint(.primary)
                    } else if browser.served {
                        RouteLink(.browser(BrowserKey(device: key.device, tab: browser.tab), title: browser.title)) {
                            WorkspaceRowLabel(showsDisclosure: opener == nil) { BrowserRowLabel(browser: browser) }
                        }
                    } else if let url = browser.publicURL {
                        // Opened as any link here is, where Settings says.
                        Link(destination: url) {
                            WorkspaceRowLabel { BrowserRowLabel(browser: browser) }
                        }.tint(.primary)
                    } else {
                        BrowserRowLabel(browser: browser)
                    }
                }
            } header: {
                let count = chats.count + terminals.count + workspace.browserTabs.count
                Text(count == 1 ? "1 tab" : "\(count) tabs")
                    .contentTransition(.numericText(value: Double(count)))
            }
            .navigationLinkIndicatorVisibility(.hidden)
            attachments(workspace, chats)
            launcher(workspace, online: isOnline(machine))
            endings(workspace, online: isOnline(machine))
        }
        // Tabs the computer opens or closes slide in and out, and the
        // count rolls, rather than the rows jumping into place.
        .fullScreenCover(item: $liveTab) { tab in
            NavigationStack {
                LiveBrowserScreen(key: key, tab: tab)
            }
        }
        .animation(reduceMotion ? nil : .snappy, value: chats.map(\.id) + terminals.map(\.id) + workspace.browserTabs.map { "browser \($0.tab)" })
        // The iPad shows this screen in a sheet, which the app's own link
        // browsing cannot open over.
        .browsesLinks(othersToSystem: true)
        .navigationTitle(workspace.label)
        .navigationBarTitleDisplayMode(.inline)
        // The iPad's sidebar keeps its tabs below a workspace.
        .toolbar(opener == nil ? .hidden : .automatic, for: .tabBar)
        .toolbar {
            ToolbarItem(placement: .principal) {
                Button {
                    // A rename on its way ends before another starts. Not
                    // `.disabled`, which would fade the dimmed name further.
                    guard pendingName == nil, askedAgent == nil else { return }
                    newName = workspace.label
                    renaming = true
                } label: {
                    let busy = pendingName != nil || askedAgent != nil
                    HStack(spacing: 4) {
                        Text(pendingName ?? workspace.label).font(.headline).lineLimit(1)
                            .foregroundStyle(busy ? .secondary : .primary)
                        if busy {
                            ProgressView().controlSize(.mini)
                        } else {
                            Image(systemName: "pencil.circle.fill").font(.caption).foregroundStyle(.tertiary)
                        }
                    }
                    .animation(.default, value: pendingName)
                    .animation(.default, value: askedAgent)
                }
                .buttonStyle(.plain)
                .accessibilityHint("Renames the workspace")
                .accessibilityValue(askedAgent.map { "Asking \($0) for a name" } ?? (pendingName == nil ? "" : "Renaming"))
            }
        }
        // The computer's next `home` carries the new name; stop waiting then.
        .onChange(of: workspace.label) { pendingName = nil }
        #if DEBUG
        // `-askAgentName YES` asks the workspace's chat for a name, as Ask
        // does, once the chat is listed.
        .onChange(of: namer?.id, initial: true) {
            guard let namer, askedAgent == nil, UserDefaults.standard.bool(forKey: "askAgentName") else { return }
            UserDefaults.standard.removeObject(forKey: "askAgentName")
            askName(of: namer, current: workspace.label)
        }
        #endif
        .onAppear {
            model.recentDevice = key.device
            #if DEBUG
            // The simulator loop's `-otherAgents YES` unfolds the agents,
            // and `-renameWorkspace YES` opens the rename alert.
            if UserDefaults.standard.bool(forKey: "otherAgents") { showsOthers = true }
            // `-openChanges YES` opens the workspace's changes.
            // Once: this screen appears again on the way back.
            if UserDefaults.standard.bool(forKey: "openChanges"), !openedChanges {
                openedChanges = true
                show(.changes(key))
            }
            // `-openWorktrees YES` opens the repository's worktrees.
            if UserDefaults.standard.bool(forKey: "openWorktrees") { showsWorktrees = true }
            // `-summarizeFirst YES` asks for the summary of the first chat
            // with a reply, as its row's swipe does.
            if UserDefaults.standard.bool(forKey: "summarizeFirst"),
               let chat = model.fleet.chatItems.first(where: { $0.computer.device == key.device && $0.workspace.id == key.workspace && $0.chat.summary?.lastText != nil }) {
                Task { try? await model.fleet.summarize(chat.key) }
            }
            // `-renamePending NAME` shows a rename on its way, sending nothing.
            if let name = UserDefaults.standard.string(forKey: "renamePending") { pendingName = name }
            if UserDefaults.standard.bool(forKey: "renameWorkspace") {
                newName = workspace.label
                renaming = true
            }
            #endif
        }
        // This screen is right behind what it opens, so Back is the way here.
        .navigationDestination(isPresented: $showsWorktrees) { WorktreesScreen(key: key).makesRoomForConnectionToast() }
        .navigationDestination(item: $opened) { $0.screen.makesRoomForConnectionToast().environment(\.workspaceDestination, .dismiss) }
        // Keyed on the whole status, so a link that comes back at another
        // address loads again: a phone waking from sleep still shows the
        // address it had, and the first try there fails.
        .task(id: FilesLoad(status: machine.status, branch: workspace.branch)) {
            guard isOnline(machine) else { return }
            let access = await model.fleet.fileAccess(key, branch: workspace.branch)
            if !Task.isCancelled { fileAccess = access }
        }
        .task(id: machine.status) {
            guard isOnline(machine) else { return }
            while agents.isEmpty, !Task.isCancelled {
                if let loaded = try? await model.fleet.newOptions(key.device).agents {
                    agents = loaded
                    return
                }
                try? await Task.sleep(for: .seconds(3))
            }
        }
        // Again on each return, as the chats may hold more pictures since.
        .task(id: WorkspacePictureStore.Load(panes: chats.map(\.chat.pane), online: isOnline(machine))) {
            await pictures.load(.init(panes: chats.map(\.chat.pane), online: isOnline(machine)), device: key.device, fleet: model.fleet)
        }
        // Again on each return, as an agent may have changed more since,
        // and when the computer's pencil comes or goes, so the count follows it.
        .task(id: ChangesLoad(status: machine.status, uncommitted: workspace.uncommitted)) {
            guard isOnline(machine), workspace.branch != nil else { return }
            let (device, id) = (key.device, key.workspace)
            changedFiles = try? await model.fleet.changes(device, workspace: id, scope: .uncommitted).total
        }
        .closeConfirmation($closing)
        .alert("The tab did not start", isPresented: Binding(get: { problem != nil }, set: { if !$0 { problem = nil } })) {
        } message: {
            Text(problem ?? "")
        }
        .selectsAllOnEdit(while: renaming)
        .alert("Rename Workspace", isPresented: $renaming) {
            TextField("Name", text: $newName)
                .textInputAutocapitalization(.never)
            Button("Cancel", role: .cancel) {}
            if let namer {
                Button("Ask \(agentName(namer))") { askName(of: namer, current: workspace.label) }
            }
            Button("Rename") { rename(to: newName, from: workspace.label) }
                .disabled(newName.trimmingCharacters(in: .whitespaces).isEmpty)
        } message: {
            if let namer {
                Text("The name shows in Sheprd and in your lists. \(agentName(namer)) can suggest a short one from its chat.")
            } else {
                Text("The name shows in Sheprd and in your lists.")
            }
        }
        .alert("The workspace was not renamed", isPresented: Binding(get: { renameProblem != nil }, set: { if !$0 { renameProblem = nil } })) {
        } message: {
            Text(renameProblem ?? "")
        })
    }

    /// The failure of closing the workspace or deleting its worktree; apart
    /// from the screen's other modifiers, which together are more than the
    /// type checker takes in one expression. A deletion the computer refused
    /// as a conflict, with changes the phone had not counted, offers to
    /// discard them; the computer's reason always shows.
    private func endingDialogs(_ content: some View) -> some View {
        content
            .alert(endProblem?.action.failure ?? "", isPresented: Binding(get: { endProblem != nil }, set: { if !$0 { endProblem = nil } }),
                   presenting: endProblem) { problem in
                if problem.changes > 0 {
                    Button("Discard Changes and Delete", role: .destructive) { end(.removeWorktree, discard: true) }
                    Button("Cancel", role: .cancel) {}
                }
            } message: { problem in
                Text(problem.changes > 0 ? problem.reason + "\n\n" + Ending.discardWarning(problem.changes) : problem.reason)
            }
    }

    /// Closing the workspace, and deleting its worktree when it is a linked
    /// one, as its menu in Sheprd offers.
    private func endings(_ workspace: Home.Workspace, online: Bool) -> some View {
        Section {
            endingButton(.close)
            if workspace.worktree?.linked == true { endingButton(.removeWorktree) }
        } footer: {
            if workspace.worktree?.linked == true {
                Text("Deleting asks before discarding uncommitted changes, and leaves a checkout with an archive script for Sheprd.")
            }
        }
        .disabled(!online || ending != nil)
    }

    /// A button and its confirmation, attached to the button so the popover
    /// points at the row that asked.
    private func endingButton(_ action: Ending) -> some View {
        Button(role: .destructive) {
            discarding = action == .removeWorktree && (changedFiles ?? 0) > 0
            confirming = action
        } label: {
            HStack {
                Label(action.title, systemImage: action.symbol)
                Spacer()
                if ending == action { ProgressView() }
            }
            .contentShape(.rect)
        }
        .confirmationDialog(action.question(discarding: discarding),
                            isPresented: Binding(get: { confirming == action }, set: { if !$0 { confirming = nil } }),
                            titleVisibility: .visible) {
            Button(discarding ? "Discard Changes and Delete" : action.title, role: .destructive) {
                end(action, discard: discarding)
            }
        } message: {
            Text(action.consequence(discarding: discarding ? changedFiles ?? 0 : 0))
        }
    }

    private func end(_ action: Ending, discard: Bool = false) {
        ending = action
        Task {
            defer { ending = nil }
            do {
                switch action {
                case .close: try await model.fleet.closeWorkspace(key)
                case .removeWorktree: try await model.fleet.removeWorktree(key, discard: discard)
                }
                // Gone from the computer: its lists drop it on the next home.
                if opener == nil { dismiss() }
            } catch {
                // Changes made since the phone counted them are a conflict
                // (409); an archive script or a main checkout is not, and
                // discarding would not get past it.
                let conflict = if case RemoteError.status(409, _) = error { true } else { false }
                let changes = action == .removeWorktree && !discard && conflict ? await uncommitted() : 0
                endProblem = EndProblem(action: action, reason: error.localizedDescription, changes: changes)
            }
        }
    }

    /// The checkout's uncommitted changes as the computer counts them now;
    /// 0 when it cannot say.
    private func uncommitted() async -> Int {
        let (device, id) = (key.device, key.workspace)
        let count = try? await model.fleet.changes(device, workspace: id, scope: .uncommitted).total
        if let count { changedFiles = count }
        return count ?? 0
    }

    private func rename(to label: String, from current: String) {
        let label = label.trimmingCharacters(in: .whitespaces)
        // The same name changes nothing, so no `home` would end the wait.
        guard label != current else { return }
        pendingName = label
        Task {
            do {
                try await model.fleet.renameWorkspace(key, to: label)
            } catch {
                pendingName = nil
                renameProblem = error.localizedDescription
                return
            }
            // Accepted; the name usually arrives with the next `home`, but
            // a computer that does not resend it must not spin forever.
            try? await Task.sleep(for: .seconds(10))
            if pendingName == label { pendingName = nil }
        }
    }

    private func agentName(_ item: ChatItem) -> String {
        let agent = item.chat.agent ?? ""
        return agents.first { $0.id == agent }?.name ?? (agent.isEmpty ? String(localized: "Agent") : agent.capitalized)
    }

    private func namingActivity(_ item: ChatItem) -> Date {
        guard let started = item.chat.summary?.turnStartedMs else { return item.lastAnswer ?? .distantPast }
        return max(item.lastAnswer ?? .distantPast, Date(timeIntervalSince1970: Double(started) / 1000))
    }

    /// The computer runs a separate session, even while this chat is busy.
    private func askName(of item: ChatItem, current: String) {
        guard askedAgent == nil, pendingName == nil else { return }
        askedAgent = agentName(item)
        Task {
            defer { askedAgent = nil }
            do {
                let title = try await model.fleet.suggestTitle(item.key)
                let machine = model.fleet.machines.first { $0.id == key.device }
                guard let workspace = machine?.home?.workspaces.first(where: { $0.id == key.workspace }),
                      workspace.label == current, workspace.chats.contains(where: { $0.pane == item.chat.pane }) else { return }
                guard let name = WorkspaceNaming.name(from: title) else {
                    renameProblem = String(localized: "\(agentName(item)) did not suggest a name.")
                    return
                }
                rename(to: name, from: current)
            } catch {
                renameProblem = error.localizedDescription
            }
        }
    }

    /// One tap starts a terminal or the agent last started, as the two
    /// most likely tabs, with the other agents folded below them. A long
    /// press on an agent opens the form with a first prompt.
    private func launcher(_ workspace: Home.Workspace, online: Bool) -> some View {
        let recent = agents.first { $0.id == model.recentAgent } ?? agents.first
        let others = agents.filter { $0.id != recent?.id }
        return Section("New tab") {
            HStack(spacing: 10) {
                bigButton("Terminal", id: Self.terminal) {
                    Image(systemName: "apple.terminal").font(.system(size: 19, weight: .semibold))
                        .frame(width: 40, height: 40).background(.fill.secondary, in: .rect(cornerRadius: 40 * 0.28))
                } action: {
                    openTerminal(in: workspace)
                }
                if let recent {
                    bigButton(recent.name, id: recent.id) { AgentIcon(agent: recent.id, size: 40) } action: {
                        start(recent, in: workspace)
                    }
                    .contextMenu { firstPrompt(recent, in: workspace) }
                }
            }
            .listRowInsets(EdgeInsets(top: 12, leading: 12, bottom: 12, trailing: 12))
            .listRowSeparator(.hidden, edges: .bottom)
            if let recent { StartChoiceRow(agent: recent.name) }
            if !others.isEmpty {
                Button {
                    withAnimation { showsOthers.toggle() }
                } label: {
                    HStack(spacing: 12) {
                        Text("Other agents")
                        Spacer()
                        if !showsOthers {
                            if others.contains(where: { model.startChoice(for: $0.name).bypasses }) { Self.unasked }
                            HStack(spacing: 4) { ForEach(others) { AgentIcon(agent: $0.id, size: 22) } }
                                .transition(.opacity)
                                .accessibilityHidden(true)
                        }
                        Image(systemName: "chevron.down").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                            .rotationEffect(.degrees(showsOthers ? 180 : 0))
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityValue(showsOthers ? "Shown" : "Hidden")
                if showsOthers {
                    ForEach(others) { agent in
                        Button {
                            start(agent, in: workspace)
                        } label: {
                            HStack(spacing: 12) {
                                AgentIcon(agent: agent.id, size: 28)
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(agent.name)
                                    if let label = model.startChoice(for: agent.name).label {
                                        Text(label).font(.caption).foregroundStyle(.secondary)
                                    }
                                }
                                Spacer()
                                if model.startChoice(for: agent.name).bypasses { Self.unasked }
                                if starting == agent.id { ProgressView() }
                            }
                            .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("New \(agent.name) tab")
                        .accessibilityValue(model.startChoice(for: agent.name).label ?? "")
                        .contextMenu { firstPrompt(agent, in: workspace) }
                    }
                }
            }
        }
        .disabled(!online || starting != nil)
    }

    /// Says a new tab would run tools without asking.
    private static var unasked: some View {
        Image(systemName: "bolt.shield.fill").foregroundStyle(.red).accessibilityLabel("Runs without asking")
    }

    private func firstPrompt(_ agent: AgentChoice, in workspace: Home.Workspace) -> some View {
        Button("With a First Prompt…", systemImage: "text.bubble") {
            model.creating = .chat(device: key.device, workspace: workspace.id, label: workspace.label, agent: agent.id)
        }
    }

    private func bigButton(_ name: String, id: String, @ViewBuilder icon: () -> some View, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(spacing: 8) {
                if starting == id { ProgressView().frame(width: 40, height: 40) } else { icon() }
                Text(name).font(.subheadline.weight(.semibold)).lineLimit(1)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 14)
            .background(.fill.quinary, in: .rect(cornerRadius: 16))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("New \(name) tab")
    }

    private func isOnline(_ machine: Fleet.Machine) -> Bool {
        if case .online = machine.status { true } else { false }
    }

    /// A tab just started: beside the sidebar on an iPad, else pushed.
    private func attachments(_ workspace: Home.Workspace, _ chats: [ChatItem]) -> some View {
        let repository = workspace.worktree.flatMap { LibraryQuery.repository(gitDirectory: $0.key) }
        return WorkspacePictures(pictures: pictures, chats: chats, repository: repository, open: show)
    }

    private func show(_ route: Route) {
        // On the stack's path, so what it opens in turn stacks above it.
        if let opener { opener.open(route) } else if let stackPush { stackPush.push(route) } else { opened = route }
    }

    private func start(_ agent: AgentChoice, in workspace: Home.Workspace) {
        let (device, id) = (key.device, workspace.id)
        let start = model.startChoice(for: agent.name).start
        starting = agent.id
        Task {
            defer { starting = nil }
            do {
                let created = try await model.fleet.call(device) { client, token in
                    try await client.startChat(NewChatRequest(agent: agent.id, start: start), workspace: id, bearer: token)
                }
                model.recentAgent = agent.id
                if let problem = model.startProblem(created, start: start, device: device) { model.notice = problem }
                if let pane = created.pane { show(.chat(PaneKey(device: device, pane: pane), title: agent.name)) }
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    /// Sheprd opens a tab in the workspace of the pane an action names, so
    /// any of its panes will do.
    /// A terminal tab beside the workspace's panes, or its first one, which
    /// the computer starts in the workspace's folder.
    private func openTerminal(in workspace: Home.Workspace) {
        let pane = workspace.anyPane
        let id = workspace.id
        let device = key.device
        starting = Self.terminal
        Task {
            defer { starting = nil }
            do {
                let created = try await model.fleet.call(device) { client, token -> String? in
                    if let pane {
                        return try await client.termAction(.newTab, pane: pane, bearer: token)
                    }
                    return try await client.newTerminal(workspace: id, bearer: token)
                }
                if let created { show(.term(PaneKey(device: device, pane: created), title: "Terminal")) }
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}

/// How a workspace ends from the phone.
private enum Ending: Hashable, Identifiable {
    case close
    case removeWorktree

    var id: Self { self }

    var title: String {
        switch self {
        case .close: "Close Workspace"
        case .removeWorktree: "Delete Worktree"
        }
    }

    var symbol: String {
        switch self {
        case .close: "xmark.circle"
        case .removeWorktree: "trash"
        }
    }

    func question(discarding: Bool) -> String {
        switch self {
        case .close: "Close this workspace?"
        case .removeWorktree: discarding ? "Delete this worktree and its changes?" : "Delete this worktree?"
        }
    }

    /// What ending does; `changes` uncommitted ones are lost with it.
    func consequence(discarding changes: Int) -> String {
        switch self {
        case .close: "Its tabs close in Sheprd and their agents and programs stop. Its files stay on the computer."
        case .removeWorktree where changes > 0:
            Self.discardWarning(changes) + " Its checkout is removed and the workspace closes, ending its tabs. Its branch stays."
        case .removeWorktree: "Its checkout is removed from the computer and the workspace closes, ending its tabs. Its branch stays."
        }
    }

    static func discardWarning(_ changes: Int) -> String {
        changes == 1
            ? "Its uncommitted change is lost and cannot be recovered."
            : "Its \(changes) uncommitted changes are lost and cannot be recovered."
    }

    var failure: String {
        switch self {
        case .close: "The workspace was not closed"
        case .removeWorktree: "The worktree was not deleted"
        }
    }
}

/// Why ending a workspace failed, and the uncommitted changes a refused
/// deletion could discard instead.
private struct EndProblem: Identifiable {
    let id = UUID()
    let action: Ending
    let reason: String
    let changes: Int
}

/// The project, with the checkout shown beneath it.
private struct Summary: View {
    var workspace: Home.Workspace

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: "arrow.triangle.branch").font(.system(size: 14, weight: .semibold))
                .foregroundStyle(.tint)
                .frame(width: 28, height: 28).background(.tint.opacity(0.15), in: .rect(cornerRadius: 28 * 0.28))
            VStack(alignment: .leading, spacing: 2) {
                Text(workspace.repositoryName).font(.body).lineLimit(1)
                if let checkout = workspace.checkoutSubtitle {
                    Text(checkout).font(.subheadline.monospaced()).foregroundStyle(.secondary)
                        .lineLimit(1).truncationMode(.middle)
                }
            }
        }
    }
}

struct WorkspaceRowLabel<Content: View>: View {
    var showsDisclosure = true
    var unread = false
    @ViewBuilder var content: Content
    @ScaledMetric private var disclosureWidth = 12

    var body: some View {
        HStack(spacing: 8) {
            content.frame(maxWidth: .infinity, alignment: .leading)
            Group {
                if unread {
                    UnreadDot(unread: true, side: Tokens.Size.unreadDot)
                } else {
                    Image(systemName: "chevron.forward")
                        .font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                        .opacity(showsDisclosure ? 1 : 0)
                        .accessibilityHidden(true)
                }
            }
            .frame(width: disclosureWidth)
        }
    }
}

private struct WorkspaceRowStatus<Content: View>: View {
    @ViewBuilder var content: Content
    @ScaledMetric private var width = 28

    var body: some View {
        content.frame(minWidth: width)
    }
}

/// The computer the workspace is on, and whether the phone reaches it now;
/// opens that computer's page.
private struct ComputerRow: View {
    var computer: Computer
    var name: String
    var status: LinkStatus

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: computer.via == nil ? "laptopcomputer" : "server.rack").font(.system(size: 13, weight: .semibold))
                .foregroundStyle(.tint)
                .frame(width: 28, height: 28).background(.tint.opacity(0.15), in: .rect(cornerRadius: 28 * 0.28))
            Text(name).lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
            WorkspaceRowStatus {
                ComputerStatusLine(status: status).font(.subheadline).labelStyle(.iconOnly).imageScale(.small)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// The workspace's pull request: its number, its state as an icon, and native detail destination.
private struct PullRequestRow: View {
    var pullRequest: Home.PullRequest
    var title: String?

    var body: some View {
        let tone = pullRequest.tone
        HStack(spacing: 12) {
            Image(systemName: "arrow.triangle.pull").font(.system(size: 14, weight: .semibold))
                .foregroundStyle(tone.color)
                .frame(width: 28, height: 28).background(tone.color.opacity(0.15), in: .rect(cornerRadius: 28 * 0.28))
            VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                Text(verbatim: "Pull request #\(pullRequest.number)").foregroundStyle(.primary)
                if let title { Text(title).font(.subheadline).foregroundStyle(.secondary).lineLimit(2) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            WorkspaceRowStatus {
                Image(systemName: tone.symbol).foregroundStyle(tone.color).imageScale(.large)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Pull request \(pullRequest.number), \(tone.label)")
        .accessibilityAddTraits(.isLink)
    }
}

/// When the workspace's uncommitted count is read again.
private struct ChangesLoad: Equatable {
    var status: LinkStatus
    var uncommitted: Bool?
}

/// Opens the workspace's changes, saying how many files are uncommitted,
/// with the desktop's pencil while there are any.
private struct ChangesRow: View {
    var count: Int?
    var uncommitted: Bool

    var body: some View {
        HStack(spacing: 12) {
            if uncommitted || (count ?? 0) > 0 {
                UncommittedMark(size: 28)
            } else {
                Image(systemName: "plusminus").font(.system(size: 14, weight: .semibold))
                    .frame(width: 28, height: 28).background(.fill.secondary, in: .rect(cornerRadius: 28 * 0.28))
            }
            Text("Changes").frame(maxWidth: .infinity, alignment: .leading)
            if let count {
                WorkspaceRowStatus {
                    Text(count, format: .number).foregroundStyle(.secondary).monospacedDigit()
                }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
    }

    private var label: String {
        switch count {
        case nil: "Changes"
        case 1?: "Changes, 1 file"
        case let count?: "Changes, \(count) files"
        }
    }
}

/// A terminal tab without an agent: its name, and what runs in it. A
/// computer that does not say (Herdr 1) gets its folder's name instead,
/// so the second line is never blank.
private struct TerminalRowLabel: View {
    var terminal: Home.TerminalRow

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: "apple.terminal").font(.system(size: 14, weight: .semibold))
                .frame(width: 28, height: 28).background(.fill.secondary, in: .rect(cornerRadius: 28 * 0.28))
            VStack(alignment: .leading, spacing: 2) {
                Text(terminal.label).lineLimit(1)
                switch terminal.firstPane?.job {
                case let .running(command)?:
                    Text(verbatim: command).font(.subheadline.monospaced()).foregroundStyle(.secondary)
                        .lineLimit(1).truncationMode(.tail)
                case .idle?:
                    Text("Idle").font(.subheadline).foregroundStyle(.tertiary)
                case .other?, nil:
                    Text(folder).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                }
            }
        }
    }

    /// The last part of the tab's folder, or a plain word when it has none.
    private var folder: String {
        let path = terminal.firstPane?.cwd ?? terminal.cwd ?? ""
        let name = URL(fileURLWithPath: path).lastPathComponent
        return path.isEmpty || name.isEmpty || name == "/" ? String(localized: "Terminal") : name
    }
}


private struct FilesLoad: Equatable {
    let status: LinkStatus
    let branch: String?
}
