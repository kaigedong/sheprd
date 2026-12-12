import SheprdGitHub
import SheprdRemoteCore
import SwiftUI

/// Lists existing worktrees for an issue or jumps straight into creating a new
/// worktree from the issue on a paired computer that holds its repository.
/// Mirrors `PullRequestCheckoutsSheet` and `PullRequestCheckOutForm`.
struct IssueWorktreeSheet: View {
    @Environment(\.dismiss) private var dismiss
    let worktrees: IssueWorktrees
    let computers: [ComputerWorkspaces]
    let title: String?
    let issueURL: URL?
    var startsInForm = false
    let open: (WorkspaceKey) -> Void
    @State private var creating = false

    var body: some View {
        let places = worktrees.places(in: computers)
        NavigationStack {
            if startsInForm || places.isEmpty {
                IssueWorktreeForm(
                    worktrees: worktrees,
                    computers: computers,
                    title: title,
                    issueURL: issueURL,
                    showsCancel: true
                ) { dismiss() }
            } else {
                List {
                    Section {
                        Text(summary(places))
                            .font(.subheadline).foregroundStyle(.secondary)
                            .listRowBackground(Color.clear)
                            .listRowInsets(EdgeInsets(top: 0, leading: 4, bottom: 0, trailing: 4))
                    }
                    ForEach(places) { place in
                        Section {
                            ForEach(place.workspaces) { workspace in
                                Button {
                                    dismiss()
                                    open(WorkspaceKey(device: place.device, workspace: workspace.id))
                                } label: {
                                    HStack(spacing: 8) {
                                        WorkspaceRow(workspace: workspace, repositoryLabel: workspace.repositoryName)
                                        Image(systemName: "chevron.forward")
                                            .font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                                            .accessibilityHidden(true)
                                    }
                                }
                                .foregroundStyle(.primary)
                            }
                        } header: {
                            ComputerHeader(device: place.device)
                        }
                    }
                    Section {
                        Button {
                            creating = true
                        } label: {
                            Label("Create Another Worktree", systemImage: "arrow.triangle.branch")
                                .font(.body.weight(.semibold)).frame(maxWidth: .infinity).padding(.vertical, 6)
                        }
                        .buttonStyle(.glassProminent)
                        .listRowBackground(Color.clear)
                        .listRowInsets(EdgeInsets())
                    }
                }
                .listSectionSpacing(12)
                .navigationTitle(Text(verbatim: "Worktrees for #\(worktrees.target.number)"))
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Close", systemImage: "xmark") { dismiss() }
                    }
                }
                .navigationDestination(isPresented: $creating) {
                    IssueWorktreeForm(
                        worktrees: worktrees,
                        computers: computers,
                        title: title,
                        issueURL: issueURL,
                        showsCancel: false
                    ) { dismiss() }
                }
            }
        }
    }

    private func summary(_ places: [ComputerCheckouts]) -> String {
        let count = places.reduce(0) { $0 + $1.workspaces.count }
        let number = String(worktrees.target.number)
        return count == 1
            ? String(localized: "1 workspace is working on #\(number).")
            : String(localized: "\(count) workspaces are working on #\(number).")
    }
}

/// Creates a new worktree & branch named for a GitHub issue on a computer that
/// holds a checkout of its repository, opening a chat or a terminal. The
/// chat's first prompt starts from the person's issue prompt template
/// (`IssuePrompt`), which they can still change or clear.
struct IssueWorktreeForm: View {
    @Environment(AppModel.self) private var model
    let worktrees: IssueWorktrees
    let computers: [ComputerWorkspaces]
    let title: String?
    let issueURL: URL?
    var showsCancel = false
    let done: () -> Void

    @AppStorage("createWorkspaceInBackground") private var stayHere = false
    @State private var cloneDevice: String?
    @State private var clonedPaths: [String: String] = [:]
    @State private var branch: String
    @State private var device: String?
    @State private var options: NewOptions?
    /// Whether the chosen computer supports `opens: .shell` (checked via `newSources`).
    @State private var supportsShell = false
    @State private var loadedFrom: String?
    @State private var opens = NewWorkspaceRequest.Opens.chat
    @State private var agent = ""
    /// Filled once from the issue prompt template (only the issue number,
    /// repository, and link; no untrusted prose).
    @State private var prompt = ""
    @State private var seeded = false
    @State private var problem: String?
    @State private var creating = false

    init(
        worktrees: IssueWorktrees,
        computers: [ComputerWorkspaces],
        title: String?,
        issueURL: URL?,
        showsCancel: Bool = false,
        done: @escaping () -> Void
    ) {
        self.worktrees = worktrees
        self.computers = computers
        self.title = title
        self.issueURL = issueURL
        self.showsCancel = showsCancel
        self.done = done
        _branch = State(initialValue: worktrees.defaultBranch)
    }

    private struct Choice: Identifiable {
        var machine: Fleet.Machine
        var cwd: String?
        var session: String?
        var blocked: String?
        var id: String { machine.id }
    }

    private var choices: [Choice] {
        let target = worktrees.target
        return model.fleet.machines.map { machine in
            let workspaces = computers.first { $0.device == machine.id }
                ?? ComputerWorkspaces(device: machine.id, computer: machine.computer.name, workspaces: [])
            let checkout = worktrees.checkout(on: workspaces)
            let cloned = clonedPaths[machine.id]
            let cwd = cloned ?? checkout?.cwd
            let blocked: String? = if case .online = machine.status {
                cwd == nil ? String(localized: "No checkout of \(target.owner)/\(target.repo)") : nil
            } else {
                String(localized: "Not connected")
            }
            return Choice(machine: machine, cwd: cwd, session: cloned == nil ? checkout?.session : nil, blocked: blocked)
        }
        .sorted { ($0.blocked == nil ? 0 : 1) < ($1.blocked == nil ? 0 : 1) }
    }

    private var chosen: Choice? {
        let open = choices.filter { $0.blocked == nil }
        if let device { return open.first { $0.id == device } }
        return open.first { $0.id == model.recentDevice } ?? open.first
    }

    var body: some View {
        Form {
            Section {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: "#\(worktrees.target.number) \(title ?? "")")
                        .font(.subheadline.weight(.semibold)).lineLimit(2)
                    Text(verbatim: worktrees.target.repository)
                        .font(.caption.monospaced()).foregroundStyle(.secondary)
                        .lineLimit(1).truncationMode(.middle)
                }
                HStack(spacing: 8) {
                    Text("Branch").foregroundStyle(.secondary)
                    TextField("Branch", text: $branch)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .font(.body.monospaced())
                        .multilineTextAlignment(.trailing)
                }
            } footer: {
                Text("Creates a new worktree and branch from the checkout's branch.")
            }
            Section("Computer") {
                if choices.isEmpty {
                    Text("No paired computers.").foregroundStyle(.secondary)
                } else {
                    ForEach(choices) { choice in
                        computerRow(choice)
                        if choice.cwd == nil, worktrees.target.host.name == "github.com", case .online = choice.machine.status {
                            Button("Clone repository on \(model.displayName(choice.machine.computer))") { cloneDevice = choice.id }
                        }
                    }
                    if device != nil && chosen == nil {
                        Text("Choose a connected computer with this checkout.")
                    }
                }
            }
            if loadedFrom == chosen?.id, chosen != nil {
                if supportsShell {
                    Section("Opens in") {
                        Picker("Opens in", selection: $opens.animation()) {
                            Text("Chat").tag(NewWorkspaceRequest.Opens.chat)
                            Text("Terminal").tag(NewWorkspaceRequest.Opens.shell)
                        }
                        .pickerStyle(.segmented)
                        .labelsHidden()
                    }
                }
                if !supportsShell || opens == .chat {
                    Section("Agent") {
                        AgentGrid(agents: options?.agents ?? [], selection: $agent)
                        if let name = options?.agents.first(where: { $0.id == agent })?.name {
                            StartChoiceRow(agent: name)
                        }
                    }
                    Section {
                        FirstPromptField(prompt: $prompt)
                    } header: {
                        Text("First prompt")
                    } footer: {
                        Text("Filled with only the issue number, repository, and link, never its title or body. Change the template in Settings > Chats.")
                    }
                }
            }
            Section {
                Toggle("Create in background", isOn: $stayHere)
            }
            Section {
                Button(action: create) {
                    Group {
                        if creating {
                            ProgressView("Creating worktree…")
                        } else if let chosen {
                            Text("Create on \(model.displayName(chosen.machine.computer))")
                        } else {
                            Text("Create Worktree")
                        }
                    }
                    .font(.body.weight(.semibold)).frame(maxWidth: .infinity).padding(.vertical, 6)
                }
                .buttonStyle(.glassProminent)
                .disabled(!ready || creating)
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets())
            } footer: {
                if model.networkUnavailable { Text("Offline · Reconnect to create the worktree.") }
                if let problem { Text(problem).foregroundStyle(.red) }
            }
        }
        .disabled(creating)
        .sheet(isPresented: Binding(get: { cloneDevice != nil }, set: { if !$0 { cloneDevice = nil } })) {
            if let cloneDevice {
                NewProjectSheet(device: cloneDevice, issueRepository: worktrees.target.repository, onCloned: { path in
                    clonedPaths[cloneDevice] = path
                    device = cloneDevice
                })
            }
        }
        .followsFirstPrompt(prompt)
        .navigationTitle(Text(verbatim: "Worktree for #\(worktrees.target.number)"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if showsCancel {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { done() }.disabled(creating)
                }
            }
        }
        .interactiveDismissDisabled(creating)
        .onAppear {
            guard !seeded else { return }
            seeded = true
            prompt = worktrees.firstPrompt(template: model.shortcuts.issuePromptTemplate, url: issueURL)
        }
        .task(id: [chosen?.id, chosen?.cwd]) {
            loadedFrom = nil
            if device == nil { device = chosen?.id }
            await load()
        }
    }

    private func computerRow(_ choice: Choice) -> some View {
        Button {
            device = choice.id
        } label: {
            HStack(spacing: 10) {
                Image(systemName: choice.machine.computer.via == nil ? "laptopcomputer" : "server.rack")
                    .font(.system(size: 14, weight: .medium)).foregroundStyle(Color.accentColor)
                    .frame(width: 30, height: 30)
                    .background(Color.accentColor.opacity(0.14), in: .rect(cornerRadius: 8))
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 1) {
                    Text(model.displayName(choice.machine.computer)).foregroundStyle(.primary).lineLimit(1)
                    Text(choice.blocked ?? choice.cwd ?? "")
                        .font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.head)
                }
                Spacer(minLength: 4)
                if choice.id == chosen?.id {
                    Image(systemName: "checkmark").font(.body.weight(.semibold)).foregroundStyle(Color.accentColor)
                }
            }
        }
        .tint(.primary)
        .disabled(choice.blocked != nil)
        .accessibilityAddTraits(choice.id == chosen?.id ? .isSelected : [])
    }

    private var ready: Bool {
        !model.networkUnavailable && chosen != nil && loadedFrom == chosen?.id
            && NewWorkspaceSheet.plausibleBranch(branch)
            && ((supportsShell && opens == .shell) || !agent.isEmpty)
    }

    private func load() async {
        guard let chosen, let cwd = chosen.cwd, chosen.id != loadedFrom else { return }
        let device = chosen.id
        loadedFrom = nil
        options = nil
        supportsShell = false
        opens = .chat
        problem = nil
        do {
            let loaded = try await model.fleet.newOptions(device)
            let sources = try await model.fleet.newSources(device, cwd: cwd)
            guard !Task.isCancelled else { return }
            options = loaded
            agent = loaded.agent(preferring: [agent, model.recentAgent, "claude"])?.id ?? ""
            supportsShell = sources != nil
            if !supportsShell { opens = .chat }
            loadedFrom = device
        } catch where !Task.isCancelled {
            problem = error.localizedDescription
        } catch {}
    }

    private func create() {
        guard ready, !creating, let chosen, let cwd = chosen.cwd else { return }
        let device = chosen.id
        let trimmedBranch = branch.trimmingCharacters(in: .whitespaces)
        guard NewWorkspaceSheet.plausibleBranch(trimmedBranch) else { return }
        let opensShell = supportsShell && opens == .shell
        let chatTitle = opensShell ? "Terminal" : options?.agents.first { $0.id == agent }?.name ?? "Chat"
        let name = WorkspaceStart.Picks.bounded("#\(worktrees.target.number) \(title ?? "")".trimmingCharacters(in: .whitespaces))
        var new = NewWorkspaceRequest(
            cwd: cwd,
            branch: trimmedBranch,
            agent: agent,
            prompt: opensShell ? "" : prompt.trimmingCharacters(in: .whitespacesAndNewlines),
            start: opensShell ? nil : model.startChoice(for: chatTitle).start,
            session: chosen.session,
            title: name,
            source: nil,
            opens: opensShell ? .shell : nil
        )
        let target = worktrees.target
        if options?.issueTasks == true, target.host.name == "github.com" {
            new.task = .init(repository: target.repository, number: target.number)
        }
        let request = new
        let issue = IssueRoute(host: target.host, owner: target.owner, repo: target.repo, number: target.number, url: issueURL)
        let openAutomatically = !stayHere
        let moves = model.navigations
        creating = true
        problem = nil
        Task {
            defer { creating = false }
            do {
                if try await model.startCreation(request, device: device, tabTitle: chatTitle, moves: moves,
                                                 openAutomatically: openAutomatically, issue: issue) {
                    done()
                    return
                }
                let created = try await model.fleet.call(device) { client, token in
                    try await client.createWorkspace(request, bearer: token)
                }
                let item = PendingCreation(
                    device: device, remote: "", request: request, tabTitle: chatTitle,
                    started: .now, navigations: moves, openAutomatically: openAutomatically,
                    choices: nil, step: .done, issue: issue
                )
                model.creations.append(item)
                done()
                model.finishCreation(item.id, created)
            } catch {
                problem = error.localizedDescription + " Check Workspaces before trying again."
            }
        }
    }
}
