import SheprdGitHub
import SheprdRemoteCore
import SwiftUI

/// New workspace A: one form for the computer, the project, what its
/// worktree starts from (as the desktop's new worktree dialog: a new
/// branch, a local branch, a pull request, an issue, or a checkout that
/// exists), what it opens in, the agent, and an optional first prompt. It
/// opens as the last workspace was created, from this phone or another
/// (`AppModel.recentWorkspace`).
struct NewWorkspaceSheet: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var device: String?
    /// The computer was chosen for its load. It stays the one chosen, as
    /// the desktop's ranking settles, so the form does not move under the
    /// person with every sample.
    @State private var automatic = false
    @State private var loadedOptions: NewOptions?
    /// The computer `options` came from. The form reappears after the
    /// folder picker, which restarts `load`; this keeps the chosen folder.
    @State private var loadedFrom: String?
    private var options: NewOptions? { loadedFrom == device ? loadedOptions : nil }
    @State private var folder: String?
    /// Always a new branch when the form opens, whatever the last
    /// workspace started from: a workspace in the folder itself shares its
    /// checkout, which is rarely what was meant.
    @State private var start = WorkspaceStart.Kind.newBranch
    /// The last workspace made when the form opened: another phone making
    /// one meanwhile does not change the form under the person.
    @State private var recent: RecentWorkspace.Made?
    /// The last workspace's choices were put in the form, which reappears
    /// after each list it pushes.
    @State private var restored = false
    /// What the folder's repository may start from; `nil` until read, or
    /// from a computer too old to say.
    @State private var sources: NewSources?
    /// Whether the computer answered for `sources` at all: an older one
    /// offers only a new branch and a chat.
    @State private var sourcesKnown = false
    /// The computer and folder `sources` came from. The form reappears
    /// after each list it pushes, which restarts the read; this keeps the
    /// picks made there.
    @State private var sourcesFrom: String?
    @State private var picks = WorkspaceStart.Picks()
    /// Proposed up front, as on the desktop, so Create needs no typing.
    @State private var proposal = NewWorkspaceRequest.proposedBranch()
    @State private var editedBranch: String?
    @State private var base: String?
    @State private var preferredBackend: String?
    @State private var terminal: String?

    /// The branch follows the title until the first manual edit.
    private var branch: String {
        if let editedBranch { return editedBranch }
        return NewWorkspaceRequest.branch(title: title, proposal: proposal)
    }

    private var backend: WorktreeBackend? {
        options?.backend(preferring: preferredBackend)
    }

    private var landing: NewWorkspaceRequest.Opens { backend == .t3 ? .chat : opens }

    private var chatDefaults: WorkspaceAgentStart? {
        guard landing == .chat, backend != .t3, let device,
              let choice = options?.agents.first(where: { $0.id == agent }) else { return nil }
        return WorkspaceAgentStart(device: device, agent: choice, fallback: model.startChoice(for: choice.name))
    }

    private var terminalAgent: String? {
        guard landing == .shell, let terminal, options?.terminals?.contains(terminal) == true else { return nil }
        return terminal
    }

    @State private var terminalPrompt = ""
    private var promptsTerminal: Bool { backend == .core && terminalAgent != nil }

    /// The workspace's name; empty, the computer names it.
    @State private var title = ""
    @AppStorage("createWorkspaceInBackground") private var createInBackground = false
    @State private var opens = NewWorkspaceRequest.Opens.chat
    @State private var agent = ""
    @State private var prompt = ""
    /// Sent with the first prompt; uploaded when Create is tapped.
    @State private var pictures: [PreparedImage] = []
    /// How many pictures are still uploading after Create.
    @State private var uploading = 0
    @State private var problem: String?
    /// When Create was tapped, while the computer works on it.
    @State private var creatingSince: Date?
    private var creating: Bool { creatingSince != nil }

    /// The checkout the person came from, chosen once its computer's
    /// folders load, unless they pick another computer.
    private let preset: (device: String, folder: String)?
    /// The checkout's Herdr session, which the workspace opens in while
    /// the checkout stays the one chosen.
    private let session: String?

    init(device: String?, folder: String? = nil, session: String? = nil) {
        _device = State(initialValue: device)
        preset = device.flatMap { device in folder.map { (device, $0) } }
        self.session = session
    }

    var body: some View {
        NavigationStack {
            Form {
                computerSection
                projectSection
                Section("Starts with") {
                    if sourcesKnown && backend != .t3 {
                        Picker("Starts with", selection: $opens.animation()) {
                            Text("Chat").tag(NewWorkspaceRequest.Opens.chat)
                            Text("Terminal").tag(NewWorkspaceRequest.Opens.shell)
                        }
                        .pickerStyle(.segmented)
                        .labelsHidden()
                        if opens == .shell, let terminals = options?.terminals, !terminals.isEmpty {
                            Picker("Run", selection: Binding(get: { terminalAgent }, set: { terminal = $0 })) {
                                Text("Shell").tag(String?.none)
                                ForEach(terminals, id: \.self) { id in
                                    Text(options?.agents.first { $0.id == id }?.name ?? id).tag(Optional(id))
                                }
                            }
                        }
                        if promptsTerminal {
                            TextField("First prompt (optional)", text: $terminalPrompt, axis: .vertical)
                                .lineLimit(1...5)
                        }
                    }
                    Toggle("Create in background", isOn: $createInBackground)
                }
                if landing == .chat && backend != .t3 {
                    Section("Agent") {
                        AgentGrid(agents: options?.agents ?? [], selection: $agent)
                        if let defaults = chatDefaults {
                            WorkspaceAgentSettings(defaults: defaults).id(defaults.key)
                        }
                    }
                }
                if let problem {
                    Section { problemNote(problem) }
                }
            }
            .disabled(creating)
            // Pinned, so it shows wherever the form is scrolled to: the
            // chat's composer for the first prompt, as the chat will be.
            .safeAreaInset(edge: .bottom) {
                if let creatingSince {
                    CreatingBar(since: creatingSince, kind: start, uploading: uploading, background: createInBackground)
                } else if landing == .chat {
                    FirstPromptComposer(
                        prompt: $prompt, pictures: $pictures, ready: ready, create: create
                    )
                }
            }
            .navigationTitle("New Workspace")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    if creating {
                        ProgressView()
                    } else {
                        Button("Create") { create() }.disabled(!ready)
                    }
                }
            }
            .onAppear {
                restore()
                guard device == nil else { return }
                let online = model.fleet.machines.filter { if case .online = $0.status { true } else { false } }
                device = [recent?.device, model.recentDevice].lazy
                    .compactMap { id in online.first { $0.id == id }?.id }.first ?? online.first?.id
            }
            .task(id: device) { await load() }
            .task(id: sourcesKey) { await loadSources() }
        }
        .interactiveDismissDisabled(creating)
    }

    /// Why Create did not go through: an error, or on the demo's
    /// computers, the notice that nothing is sent.
    @ViewBuilder private func problemNote(_ problem: String) -> some View {
        if let device, DemoFleet.owns(device) {
            Label(problem, systemImage: "info.circle").foregroundStyle(.secondary)
        } else {
            Text(problem).foregroundStyle(.red)
        }
    }

    private var computerSection: some View {
        Section {
            Picker("Computer", selection: computerChoice) {
                if offersLeastBusy {
                    Text(leastBusyName).tag(String?.none)
                }
                ForEach(model.fleet.machines) { machine in
                    Text(model.displayName(machine.computer)).tag(Optional(machine.id))
                }
            }
            .pickerStyle(.menu)
            if let backend, let options {
                Picker("Backend", selection: Binding(
                    get: { backend }, set: { preferredBackend = $0.rawValue }
                )) {
                    ForEach(options.offeredBackends, id: \.self) { choice in
                        Text(choice.label).tag(choice)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
            } else if options != nil {
                LabeledContent("Backend", value: "Automatic")
            }
        } header: {
            Text("Computer")
        } footer: {
            if let hint = backend?.availabilityHint {
                Text(hint).font(.footnote).foregroundStyle(.secondary)
            } else if options != nil, backend == nil {
                Text("Update Sheprd on this computer to choose a backend.")
            }
            if automatic, let load = model.fleet.machines.first(where: { $0.id == device })?.home?.load {
                Text("Chosen for its room: \(load.spareCores, format: .number.precision(.fractionLength(0...1))) cores spare, \(load.memory)% memory in use.")
            }
        }
    }

    private var projectSection: some View {
        Section {
            NavigationLink {
                FolderPicker(options: options, selection: $folder)
            } label: {
                if let folder {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(URL(filePath: folder).lastPathComponent).font(.headline)
                        Text(folder).font(.caption.monospaced()).foregroundStyle(.secondary).lineLimit(1).truncationMode(.head)
                    }
                } else if options == nil, problem == nil {
                    HStack { Text("Loading folders…").foregroundStyle(.secondary); Spacer(); ProgressView() }
                } else {
                    Text("Choose a folder").foregroundStyle(.secondary)
                }
            }
            .disabled(options == nil)
            Picker("Start from", selection: $start.animation()) {
                ForEach(offered, id: \.self) { kind in
                    Label(kind.title, systemImage: kind.symbol).tag(kind)
                }
            }
            .pickerStyle(.menu)
            startRow
            TextField(picks.title(for: start) ?? "Title (optional)", text: $title)
        } header: {
            Text("Project")
        } footer: {
            if let note = WorkspaceStart.note(for: start, older: !sourcesKnown && folder != nil) {
                Text(note)
            }
        }
    }

    /// The row choosing what `start` names.
    @ViewBuilder
    private var startRow: some View {
        switch start {
        case .folder:
            EmptyView()
        case .newBranch:
            if let bases = sources?.bases, let first = bases.first {
                let chosen = bases.first { $0.name == base } ?? first
                NavigationLink {
                    BranchList(branches: bases.map(\.name), selection: $base, bases: bases)
                } label: {
                    LabeledContent("Base", value: chosen.label).lineLimit(1)
                }
            }
            TextField("Branch", text: Binding(get: { branch }, set: { editedBranch = NewWorkspaceRequest.branchText($0) }))
                .textInputAutocapitalization(.never).autocorrectionDisabled()
                .font(.body.monospaced())
        case .branch:
            NavigationLink {
                BranchList(branches: sources?.branches ?? [], selection: $picks.branch)
            } label: {
                PickedRow(text: picks.branch, placeholder: "Choose a branch", monospaced: true)
            }
        case .pull, .issue:
            NavigationLink {
                if let repository = sources?.repository {
                    RepositoryItemList(kind: start == .pull ? .pull : .issue, repository: repository, selection: $picks.item)
                }
            } label: {
                PickedRow(text: picks.item(for: start)?.label, placeholder: start == .pull ? "Choose a pull request" : "Choose an issue")
            }
        case .checkout:
            NavigationLink {
                CheckoutList(checkouts: sources?.checkouts ?? [], selection: $picks.checkout)
            } label: {
                PickedRow(text: picks.checkout.map { $0.branch ?? URL(filePath: $0.path).lastPathComponent }, placeholder: "Choose a worktree", monospaced: true)
            }
        }
    }

    /// What the form offers to start from: everything once the computer
    /// says what the repository has, only the folder or a new branch
    /// before, and pull requests and issues only for a repository a forge
    /// hosts.
    private var offered: [WorkspaceStart.Kind] {
        WorkspaceStart.Kind.allCases.filter { kind in
            switch kind {
            case .folder, .newBranch: true
            case .branch, .checkout: sources != nil
            case .pull, .issue: sources?.repository != nil
            }
        }
    }

    /// The online computers that can take a workspace, best first.
    private var ranked: [Home.Candidate] { ranked(for: repository) }

    private func ranked(for repository: String?) -> [Home.Candidate] {
        let candidates = model.fleet.machines.compactMap { machine -> Home.Candidate? in
            guard case .online = machine.status, let home = machine.home else { return nil }
            return Home.Candidate(id: machine.id, label: model.displayName(machine.computer), home: home)
        }
        return Home.leastBusy(candidates, current: device, repository: repository)
    }

    /// The repository of the chosen folder, by the name every computer
    /// knows it by, else the folder's own name.
    private var repository: String? {
        guard let folder else { return nil }
        let homes = model.fleet.machines.lazy.compactMap(\.home)
        return homes.compactMap { $0.workspaces.first { $0.cwd == folder }?.worktree?.label }.first
            ?? URL(filePath: folder).lastPathComponent
    }

    /// One computer alone is no choice.
    private var offersLeastBusy: Bool { ranked.count > 1 }

    private var leastBusyName: String {
        guard automatic, let machine = model.fleet.machines.first(where: { $0.id == device }) else { return "Least busy" }
        return "Least busy: \(model.displayName(machine.computer))"
    }


    /// The picker's selection: a computer, or nil for the least busy one.
    private var computerChoice: Binding<String?> {
        Binding {
            automatic && offersLeastBusy ? nil : device
        } set: { choice in
            automatic = choice == nil
            if let chosen = choice ?? ranked.first?.id { device = chosen }
        }
    }

    private var ready: Bool {
        // Until this computer says what it can do, a choice made for the
        // last one (a terminal, say) could reach one too old to honour it.
        guard loadedFrom == device, folder != nil, sourcesFrom == sourcesKey,
              landing == .shell || backend == .t3 || !agent.isEmpty else { return false }
        if start == .newBranch { return Self.plausibleBranch(branch) }
        return picks.chosen(for: start)
    }

    static func plausibleBranch(_ name: String) -> Bool {
        NewWorkspaceRequest.plausibleBranch(name)
    }

    /// Sources are read again for each computer and folder.
    private var sourcesKey: String { "\(device ?? "")\n\(folder ?? "")" }

    /// Puts the last workspace's choices in the form, once, except what it
    /// started from (`start`). A checkout the person came from keeps its
    /// computer and folder.
    private func restore() {
        guard !restored else { return }
        restored = true
        recent = model.recentWorkspace
        guard let last = recent?.workspace else { return }
        preferredBackend = last.backend
        terminal = last.terminal
        opens = NewWorkspaceRequest.Opens(rawValue: last.opens) ?? .chat
        if device == nil, last.leastBusy {
            let best = ranked(for: last.project)
            if best.count > 1 {
                automatic = true
                device = best.first?.id
            }
        }
    }

    private func load() async {
        // Choosing the computer here would change the task's id and
        // cancel this load; `onAppear` chooses it first.
        guard let device, device != loadedFrom else { return }
        // Moving to another computer keeps the project when it has it;
        // paths differ between computers.
        let project = repository
        let name = folder.map { URL(filePath: $0).lastPathComponent }
        loadedFrom = nil
        loadedOptions = nil
        folder = nil
        problem = nil
        do {
            let loaded = try await model.fleet.newOptions(device)
            guard !Task.isCancelled else { return }
            if let fp = model.fleet.machines.first(where: { $0.id == device })?.computer.fingerprint.hex {
                ShareOptionsCache.recordOptions(loaded, forComputer: fp)
            }
            loadedOptions = loaded
            loadedFrom = device
            let home = model.fleet.machines.first { $0.id == device }?.home
            let checkout = project.flatMap { home?.checkout(ofRepository: $0) }
            folder = (preset?.device == device ? preset?.folder : nil)
                ?? checkout.flatMap { loaded.folders.contains($0) ? $0 : nil }
                ?? loaded.folders.first { URL(filePath: $0).lastPathComponent == name }
                ?? recent?.folder(on: device, options: loaded, home: home)
                ?? loaded.recent.first
            agent = loaded.agent(preferring: [agent, recent?.workspace.agent, model.recentAgent, "claude"])?.id ?? ""
        } catch where !Task.isCancelled {
            problem = error.localizedDescription
        } catch {}
    }

    /// Reads what the chosen folder's repository may start from. Picks
    /// made for another folder go; a start it no longer offers falls back
    /// to a new branch.
    private func loadSources() async {
        guard sourcesKey != sourcesFrom else { return }
        picks = WorkspaceStart.Picks()
        sourcesFrom = nil
        base = nil
        sources = nil
        guard let device, let folder else { return }
        do {
            let read = try await model.fleet.newSources(device, cwd: folder)
            guard !Task.isCancelled else { return }
            sources = read
            base = read?.bases?.first?.name
            sourcesKnown = read != nil
        } catch {
            // Not a repository, or not reachable: a new branch still is.
            guard !Task.isCancelled else { return }
            sourcesKnown = true
        }
        sourcesFrom = sourcesKey
        if !offered.contains(start) { start = .newBranch }
        if !sourcesKnown { opens = .chat }
    }

    private func create() {
        guard ready, !creating, let device, let folder else { return }
        let openAutomatically = !createInBackground
        let chatTitle = backend == .t3 ? "T3 Code" : landing == .shell ? (terminalAgent ?? "Terminal")
            : options?.agents.first { $0.id == agent }?.name ?? "Chat"
        let sessionApplies = (backend == nil || backend == .herdr) && preset?.device == device && preset?.folder == folder
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let picked = picks.request(for: start, branch: branch)
        let firstPrompt = landing == .chat ? prompt : (promptsTerminal ? terminalPrompt : "")
        let unsent = NewWorkspaceRequest(
            cwd: folder,
            branch: picked.branch,
            agent: agent.isEmpty ? "codex" : agent,
            prompt: firstPrompt.trimmingCharacters(in: .whitespacesAndNewlines),
            start: chatDefaults?.start(),
            session: sessionApplies ? session : nil,
            title: trimmed.isEmpty ? picked.title : trimmed,
            source: picked.source,
            opens: landing == .shell ? .shell : nil,
            backend: backend,
            base: start == .newBranch ? sources?.bases?.first { $0.name == base }?.commit : nil,
            terminal: terminalAgent
        )
        let choices = RecentWorkspace.Made(device: device, workspace: RecentWorkspace(
            folder: folder, project: repository ?? URL(filePath: folder).lastPathComponent,
            start: start.rawValue, opens: landing.rawValue, agent: agent, leastBusy: automatic,
            updatedMs: UInt64(max(Date.now.timeIntervalSince1970, 0) * 1000),
            backend: backend?.rawValue ?? preferredBackend, terminal: terminalAgent
        ))
        problem = nil
        let asked = Date.now
        creatingSince = asked
        let jpegs = landing == .chat ? pictures.map(\.jpeg) : []
        Task {
            defer { creatingSince = nil; uploading = 0 }
            do {
                var withPictures = unsent
                withPictures.attachments = try await upload(jpegs, to: device)
                let request = withPictures
                // The computer accepts it at once and the toast follows it;
                // one too old for that is waited for here.
                if try await model.startCreation(
                    request, device: device, tabTitle: chatTitle, choices: choices,
                    pictures: jpegs, openAutomatically: openAutomatically
                ) {
                    dismiss()
                    return
                }
                let created = try await model.fleet.call(device) { client, token in
                    try await client.createWorkspace(request, bearer: token)
                }
                // Older computers return the result directly. Give it the
                // same routing, prompt recovery and Open action as a polled job.
                let item = PendingCreation(
                    device: device, remote: "", request: request, pictures: jpegs, tabTitle: chatTitle,
                    started: asked, navigations: model.navigations, openAutomatically: openAutomatically,
                    choices: choices, step: .done
                )
                model.creations.append(item)
                dismiss()
                model.finishCreation(item.id, created)
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}

extension NewWorkspaceSheet {
    /// Uploads the first prompt's pictures before the workspace is asked
    /// for, so the computer holds them when its chat starts; nil when there
    /// are none. The demo's computers take none.
    fileprivate func upload(_ jpegs: [Data], to device: String) async throws -> [String]? {
        guard !jpegs.isEmpty, !DemoFleet.owns(device) else { return nil }
        uploading = jpegs.count
        var ids: [String] = []
        for jpeg in jpegs {
            ids.append(try await model.fleet.call(device) { client, token in
                try await client.uploadImage(jpeg, bearer: token)
            })
            uploading -= 1
        }
        return ids
    }
}

/// Shown from the moment Create is tapped until the computer accepts it,
/// or, for one too old to create in the background, until Git is done.
private struct CreatingBar: View {
    let since: Date
    let kind: WorkspaceStart.Kind
    /// Pictures still uploading, which come before the computer's steps.
    var uploading = 0
    let background: Bool

    var body: some View {
        TimelineView(.periodic(from: since, by: 1)) { context in
            HStack(spacing: 12) {
                ProgressView()
                VStack(alignment: .leading, spacing: 2) {
                    Text(step)
                    let seconds = Int(max(0, context.date.timeIntervalSince(since)))
                    Text(background ? "\(seconds) s · Creating in background" : "\(seconds) s · Opens once its computer is done")
                        .font(.footnote.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
                Spacer(minLength: 0)
            }
            .padding()
            .frame(maxWidth: .infinity)
            .background(.bar)
            .accessibilityElement(children: .combine)
        }
    }

    private var step: String {
        if uploading > 0 { return uploading == 1 ? "Uploading a picture…" : "Uploading \(uploading) pictures…" }
        return switch kind {
        case .folder: "Opening the folder…"
        case .newBranch, .branch, .issue: "Git is checking out files…"
        case .pull: "Fetching the pull request, then checking out files…"
        case .checkout: "Opening the worktree…"
        }
    }
}

/// A picked value, or what to pick, as a form row.
private struct PickedRow: View {
    let text: String?
    let placeholder: String
    var monospaced = false

    var body: some View {
        if let text {
            Text(text).font(monospaced ? .body.monospaced() : .body).lineLimit(1).truncationMode(.middle)
        } else {
            Text(placeholder).foregroundStyle(.secondary)
        }
    }
}
