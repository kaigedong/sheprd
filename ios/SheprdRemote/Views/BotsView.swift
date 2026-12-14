import SwiftUI
import SheprdRemoteCore

/// Launched from the computer on an owner device, or Settings on a recipient.
struct BotsView: View {
    let device: String?
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var page: BotPage?
    @State private var selected: String?
    @State private var thread: String?
    @State private var editing = false
    @State private var profile = BotProfile()
    @State private var acpCommandText = ""
    @State private var providerKeyDraft = ""
    @State private var inviting = false
    @State private var label = ""
    @State private var key = ""
    @State private var brief = ""
    @State private var draft = ""
    @State private var taskText = ""
    @State private var busy = false
    @State private var problem: String?
    @State private var confirmation: BotCommand?
    @Environment(\.scenePhase) private var phase
    @State private var accessPaused = false
    @State private var myKey = ""
    @State private var invitation = ""
    @State private var activeInvite = ""
    @AppStorage("bots.lastInvitation") private var saved = ""
    @State private var options: NewOptions?
    @State private var folder = ""
    @State private var agent = ""
    @State private var confirmWorkspace = false

    private var bot: BotPage.Bot? { selected == nil ? nil : page?.bots.first }
    private var current: BotPage.Chat? { page?.chats.first { $0.id == thread } }
    private var runtimeLocked: Bool { selected != nil && page?.chats.isEmpty == false }

    var body: some View {
        Form {
            if let problem {
                Section {
                    Text(problem).foregroundStyle(.red)
                    Button("Refresh") { reload() }
                }
            }
            if accessPaused {
                Section { Text("Access paused. Reconnect to check the invitation. Your draft has not been sent.") }
            } else if editing {
                editor
            } else if let page, let bot {
                Section {
                    Label(bot.profile.name, systemImage: "person.crop.circle").font(.headline)
                    if bot.profile.hasTextBackend || !bot.profile.model.isEmpty {
                        Text("\(bot.profile.backendSummary) · \(page.remaining) requests left today").foregroundStyle(.secondary)
                        Text(bot.profile.backend == .acp ? "Isolated text only · Resets at 00:00 UTC" : "Text only · Resets at 00:00 UTC").font(.caption)
                    }
                    if device == nil {
                        Text(bot.profile.instructions)
                        Text("The owner controls this computer and could read messages. No files, tools or owner memory.").font(.footnote)
                        Text("Expires \(Date(timeIntervalSince1970: page.expires).formatted())").font(.caption)
                        if !page.accepted { Button("Accept invitation") { chat("accept") } }
                    } else {
                        Button("Edit profile, backend & memory") {
                            profile = bot.profile
                            acpCommandText = BotCommandTokens.format(bot.profile.acpCommand)
                            providerKeyDraft = ""
                            editing = true
                        }
                    }
                }
                if page.accepted {
                    if bot.profile.hasTextBackend || !bot.profile.model.isEmpty { conversations(page) }
                    if let device {
                        workspace(device, bot.profile)
                        access(page, bot.id)
                    }
                }
            } else if device == nil {
                recipient
            } else if let page {
                Section("My bots") {
                    if page.bots.isEmpty { Text("No bots yet. Create one on this computer.").foregroundStyle(.secondary) }
                    ForEach(page.bots) { b in
                        Button(b.profile.name) { perform(BotCommand(op: "read", bot: b.id)) }
                    }
                    Button("New bot", systemImage: "plus") {
                        profile = BotProfile()
                        acpCommandText = ""
                        providerKeyDraft = ""
                        editing = true
                    }
                }
            }
        }
        .disabled(busy)
        .safeAreaInset(edge: .top) { if busy { ProgressView("Waiting for computer…").padding() } }
        .navigationTitle(device == nil ? "Shared Bots" : "Bots")
        .toolbar {
            ToolbarItem(placement: .cancellationAction) {
                Button(editing ? "Cancel" : selected == nil ? "Done" : "All bots") {
                    if editing { editing = false; options = nil }
                    else if selected == nil { dismiss() }
                    else { clear(); if device != nil { reload() } }
                }.disabled(busy)
            }
            if !editing && page != nil {
                ToolbarItem(placement: .primaryAction) {
                    Button("Refresh", systemImage: "arrow.clockwise") { reload() }.disabled(busy)
                }
            }
        }
        .confirmationDialog("Confirm change", isPresented: Binding(
            get: { confirmation != nil }, set: { if !$0 { confirmation = nil } }
        ), presenting: confirmation) { command in
            Button(command.op == "invite" ? "Grant access for seven days" : "Remove access or data",
                   role: command.op == "invite" ? nil : .destructive) { perform(command) }
        } message: { command in
            Text(command.op == "invite" ? "Verify this key with \(label). Only the name, backend label and shared brief will be available. Four requests per day." : "This removes the selected data on the host. Delivered copies cannot be recalled.")
        }
        .task(id: phase == .active && device == nil ? selected : nil) {
            guard phase == .active, device == nil, let id = selected else { return }
            while !Task.isCancelled {
                do {
                    try await Task.sleep(for: .seconds(15))
                    if busy || accessPaused { continue }
                    _ = try await BotAccess.request(activeInvite, .init(op: "check"))
                } catch {
                    guard !Task.isCancelled, id == selected else { return }
                    if case RemoteError.status(403, _) = error {
                        clear()
                        saved = ""; activeInvite = ""; invitation = ""
                        problem = "Access expired or was revoked."
                        return
                    }
                    accessPaused = true
                    problem = "Cannot reach the owner’s computer."
                }
            }
        }
        .task {
            if device == nil {
                invitation = saved
                do { myKey = try await BotAccess.publicKey() } catch { problem = error.localizedDescription }
            } else if page == nil { reload() }
        }
    }

    @ViewBuilder private var recipient: some View {
        Section("Your device key") {
            Text("Send this public key directly to someone you trust. Verify it with them before they invite you.")
            if !myKey.isEmpty { ShareLink("Share public key", item: myKey) }
        }
        Section("From the owner") {
            TextField("Paste invitation", text: $invitation, axis: .vertical)
                .textInputAutocapitalization(.never).autocorrectionDisabled()
            Button("Review invitation or reconnect") { activeInvite = invitation; reload() }.disabled(invitation.isEmpty)
            if !saved.isEmpty { Button("Forget saved invitation", role: .destructive) { saved = ""; invitation = "" } }
        }
    }

    @ViewBuilder private var editor: some View {
        Section("Private profile") {
            TextField("Name", text: $profile.name)
            TextField("Instructions", text: $profile.instructions, axis: .vertical)
            TextField("Skill instructions", text: $profile.skill, axis: .vertical)
            TextField("Private memory", text: $profile.memory, axis: .vertical)
            Text("Clear memory to stop including it in new prompts. Earlier messages remain.").font(.caption)
        }
        Section("Text chats and sharing backend") {
            Picker("Backend", selection: $profile.backend) {
                ForEach(BotBackend.allCases) { Text($0.label).tag($0) }
            }
            .disabled(runtimeLocked)
            if runtimeLocked {
                Text("Delete existing text conversations before changing backend or model.").font(.caption)
            }
            if profile.backend == .acp {
                if let agents = page?.agents, !agents.isEmpty {
                    Picker("ACP agent", selection: $profile.agent) {
                        Text("Custom command").tag("")
                        ForEach(agents) { a in
                            Text(a.installed ? a.name : "\(a.name) (not installed)").tag(a.id)
                        }
                    }
                    .disabled(runtimeLocked)
                    .onChange(of: profile.agent) { _, next in
                        if profile.backend == .acp && !next.isEmpty { acpCommandText = "" }
                    }
                } else {
                    TextField("ACP agent ID (e.g. claude, codex, gemini)", text: $profile.agent)
                        .autocorrectionDisabled().textInputAutocapitalization(.never)
                        .disabled(runtimeLocked)
                        .onChange(of: profile.agent) { _, next in
                            if profile.backend == .acp && !next.isEmpty { acpCommandText = "" }
                        }
                }
                TextField("Custom ACP command (optional, e.g. my-acp --acp)", text: $acpCommandText)
                    .autocorrectionDisabled().textInputAutocapitalization(.never)
                    .disabled(runtimeLocked)
                TextField(profile.backend.modelPlaceholder, text: $profile.model)
                    .autocorrectionDisabled().textInputAutocapitalization(.never)
                    .disabled(runtimeLocked)
                Text("Runs in an isolated empty directory with no MCP servers and all tool permissions denied.").font(.caption)
            } else {
                TextField(profile.backend.modelPlaceholder, text: $profile.model)
                    .autocorrectionDisabled().textInputAutocapitalization(.never)
                    .disabled(runtimeLocked)
                if profile.backend.usesEndpoint {
                    TextField(
                        profile.backend == .ollama ? "Optional Ollama URL (default http://127.0.0.1:11434)" : "Endpoint URL (HTTPS or local HTTP)",
                        text: $profile.endpoint
                    )
                    .autocorrectionDisabled().textInputAutocapitalization(.never)
                    .disabled(runtimeLocked)
                }
                if profile.backend.acceptsKey {
                    let status = page?.providers.first { $0.backend == profile.backend }
                    if status?.saved == true {
                        Text("\(profile.backend.label) API key saved in ~/.config/sheprd on this computer.").font(.caption)
                    } else if status?.configured == true && profile.backend.requiresKey {
                        Text("\(profile.backend.label) API key detected from host environment.").font(.caption)
                    } else if profile.backend.requiresKey {
                        Text("Save an API key below or set the host environment variable.").font(.caption)
                    }
                    SecureField("Provider API key (stored privately on host)", text: $providerKeyDraft)
                        .autocorrectionDisabled().textInputAutocapitalization(.never)
                    Button("Save \(profile.backend.label) key") {
                        perform(BotCommand(op: "set_key", bot: selected, key: providerKeyDraft, provider: profile.backend))
                    }.disabled(providerKeyDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    if status?.saved == true {
                        Button("Clear saved \(profile.backend.label) key", role: .destructive) {
                            perform(BotCommand(op: "set_key", bot: selected, key: "", provider: profile.backend))
                        }
                    }
                }
                if profile.backend == .ollama {
                    Text("Leave model blank to use workspace agents only.").font(.caption)
                }
            }
        }
        if let device {
            Section("Workspace defaults") {
                if let options {
                    Picker("Installed agent", selection: $profile.agent) {
                        Text("Choose at launch").tag("")
                        ForEach(options.agents, id: \.id) { Text($0.name).tag($0.id) }
                    }
                    Picker("Folder", selection: $profile.folder) {
                        Text("Choose at launch").tag("")
                        ForEach(options.folders, id: \.self) { Text($0).tag($0) }
                    }
                } else {
                    Button("Choose installed agent and folder") {
                        busy = true
                        Task {
                            defer { busy = false }
                            do { options = try await model.fleet.newOptions(device) }
                            catch { problem = error.localizedDescription }
                        }
                    }
                }
            }
        }
        Button("Save bot") {
            var toSave = profile
            toSave.endpoint = toSave.backend.usesEndpoint ? toSave.endpoint.trimmingCharacters(in: .whitespacesAndNewlines) : ""
            toSave.acpCommand = toSave.backend == .acp ? BotCommandTokens.parse(acpCommandText) : []
            perform(BotCommand(op: selected == nil ? "create" : "edit", bot: selected,
                               revision: page?.revision, profile: toSave))
        }.disabled(profile.name.isEmpty)
        if let selected {
            Button("Delete bot and all grants", role: .destructive) {
                confirmation = BotCommand(op: "delete", bot: selected, revision: page?.revision)
            }
        }
    }

    @ViewBuilder private func conversations(_ data: BotPage) -> some View {
        Section("Your conversations") {
            ForEach(data.chats) { c in
                Button {
                    if thread != c.id { thread = c.id; draft = "" }
                } label: {
                    HStack {
                        Text(c.turns.first?.question ?? "New conversation").lineLimit(1)
                        if c.id == thread { Spacer(); Image(systemName: "checkmark") }
                    }
                }
            }
            Button("New conversation", systemImage: "plus") { chat("new") }
        }
        if let current {
            Section {
                ForEach(current.turns, id: \.id) { turn in
                    VStack(alignment: .leading, spacing: 8) {
                        Text(turn.question).bold()
                        Text(turn.answer)
                    }.textSelection(.enabled)
                }
                TextField("Message", text: $draft, axis: .vertical)
                if data.busy {
                    Button("Discard pending reply") { chat("stop") }
                } else {
                    Button("Send") { chat("send") }.disabled(data.remaining == 0 || draft.isEmpty)
                }
                Button("Delete conversation", role: .destructive) {
                    confirmation = BotCommand(op: "chat", bot: selected, request: .init(op: "forget", revision: data.revision, chat: current.id))
                }
            }
        }
    }

    @ViewBuilder private func access(_ data: BotPage, _ id: String) -> some View {
        Section("People & access") {
            ForEach(data.invitations) { g in
                VStack(alignment: .leading) {
                    Text(g.label).bold()
                    Text(g.accepted ? "Active" : "Invited")
                    Text("\(g.remaining) left · Expires \(Date(timeIntervalSince1970: g.expires).formatted())").font(.caption)
                    Text(g.brief)
                }
                if !data.address.isEmpty { ShareLink("Share invitation", item: "\(data.address) \(g.id)") }
                else { Text("Enable direct remote access on this computer.") }
                Button("Revoke \(g.label)", role: .destructive) {
                    confirmation = BotCommand(op: "revoke", bot: id, grant: g.id)
                }
            }
            if bot?.profile.hasTextBackend == true {
                DisclosureGroup("Invite a trusted device", isExpanded: $inviting) {
                    TextField("Person", text: $label)
                    TextField("Their verified public key", text: $key, axis: .vertical)
                        .autocorrectionDisabled().textInputAutocapitalization(.never)
                    TextField("Exact shared instructions", text: $brief, axis: .vertical)
                    Button("Review access") {
                        confirmation = BotCommand(op: "invite", bot: id, revision: data.revision,
                                                  label: label, key: key, brief: brief)
                    }.disabled(label.isEmpty || key.isEmpty || brief.isEmpty || data.address.isEmpty)
                }
            }
        }
    }

    @ViewBuilder private func workspace(_ host: String, _ p: BotProfile) -> some View {
        Section("Workspace agent") {
            if let options {
                Picker("Agent", selection: $agent) {
                    ForEach(options.agents, id: \.id) { Text($0.name).tag($0.id) }
                }
                Picker("Folder", selection: $folder) {
                    Text("Choose…").tag("")
                    ForEach(options.folders, id: \.self) { Text($0).tag($0) }
                }
                TextField("Task", text: $taskText, axis: .vertical)
                Button("Start workspace chat…") { confirmWorkspace = true }
                    .disabled(!options.folders.contains(folder) || !options.agents.contains(where: { $0.id == agent }) || taskText.isEmpty)
                    .confirmationDialog("Send the saved profile, private memory and task to \(agent) in \(folder)? The agent’s normal tool permissions apply.", isPresented: $confirmWorkspace, titleVisibility: .visible) {
                        Button("Start chat") { start(host, p) }
                    }
            } else {
                Button("Choose installed agent and folder") {
                    busy = true
                    Task {
                        defer { busy = false }
                        do {
                            options = try await model.fleet.newOptions(host)
                            agent = p.agent.isEmpty ? (options?.agents.first?.id ?? "") : p.agent
                            folder = p.folder
                        } catch { problem = error.localizedDescription }
                    }
                }
            }
        }
    }

    private func start(_ host: String, _ p: BotProfile) {
        let text = "You are \(p.name). \(p.instructions)\n\(p.skill)\n\(p.memory)\n\n\(taskText)"
        let request = NewWorkspaceRequest(cwd: folder, agent: agent, prompt: text, title: p.name, separate: true)
        busy = true
        Task {
            defer { busy = false }
            do {
                let created = try await model.fleet.call(host) { client, token in try await client.createWorkspace(request, bearer: token) }
                dismiss()
                model.opened(created, prompt: text, start: request.start, device: host, title: p.name)
            } catch { problem = error.localizedDescription }
        }
    }

    private func clear() {
        accessPaused = false
        selected = nil; thread = nil; page = nil; options = nil; folder = ""
        taskText = ""; draft = ""; label = ""; brief = ""; key = ""; inviting = false; problem = nil
        acpCommandText = ""; providerKeyDraft = ""
    }

    private func chat(_ op: String) {
        perform(BotCommand(op: "chat", bot: selected, request: .init(op: op, revision: page?.revision,
            chat: op == "send" ? thread : nil, id: op == "send" ? UUID().uuidString : nil, text: op == "send" ? draft : nil)))
    }

    private func reload() {
        if device == nil {
            guard !activeInvite.isEmpty else { return }
            perform(BotCommand(op: "chat", request: .init(op: "read")))
        } else { perform(BotCommand(op: selected == nil ? "list" : "read", bot: selected)) }
    }

    private func perform(_ cmd: BotCommand) {
        guard !busy else { return }
        busy = true; problem = nil
        Task {
            defer { busy = false }
            do {
                let updated: BotPage
                if let device {
                    updated = try await model.fleet.call(device) { client, token in
                        try await client.send("POST", "/api/v2/bots", body: cmd, bearer: token, timeout: 65)
                    }
                } else if let request = cmd.request {
                    updated = try await BotAccess.request(activeInvite, request)
                    if updated.accepted { saved = activeInvite }
                } else { return }
                if cmd.op == "delete" { clear() }
                accessPaused = false
                page = updated
                if cmd.op != "set_key" {
                    selected = ["list", "delete"].contains(cmd.op) ? nil : updated.bots.first?.id
                    editing = false
                } else {
                    providerKeyDraft = ""
                }
                if cmd.op == "edit" || cmd.op == "create" {
                    folder = profile.folder
                    agent = profile.agent
                }
                if cmd.op == "invite" { label = ""; key = ""; brief = ""; inviting = false }
                if cmd.request?.op == "new" || !updated.chats.contains(where: { $0.id == thread }) {
                    thread = updated.chats.first?.id
                }
                if ["send", "new", "forget"].contains(cmd.request?.op ?? "") { draft = "" }
            } catch RemoteError.status(403, _) {
                clear()
                if device == nil { saved = ""; activeInvite = ""; invitation = "" }
                problem = "Access has expired or was revoked. Check with the owner."
            } catch RemoteError.status(404, _) {
                problem = "Update Sheprd on this computer to use bots."
            } catch { problem = "\(error.localizedDescription) Refresh to check delivery before resending." }
        }
    }
}
