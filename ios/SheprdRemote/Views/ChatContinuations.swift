import SheprdRemoteCore
import SwiftUI

struct ContinuationRequest: Encodable, Sendable {
    let action: String
    var workspace: String?
    var pane: String?
    var session: String?
    var through: EntryId?
    var ended: UInt64?
    var id: String?
    var ticket: String?
    var mode: String?
    var agent: String?
}

struct ContinuationReply: Decodable, Sendable {
    struct Previous: Decodable, Identifiable, Sendable {
        let id, title, agent, folder: String
        let branch, open: String?
        let missing: Bool
        let messages: Int
        let updated: Int64?
    }
    struct Relation: Decodable, Identifiable, Sendable {
        let pane, title: String
        let through: EntryId
        let parent: Bool
        var id: String { pane }
    }
    let ticket, text, latest, agent, folder, state, error, pane: String?
    let agents: [String]?
    let sessions: [Previous]?
    let links: [Relation]?
    let omitted: Int?
    let has_parent, native, latest_truncated: Bool?
}

extension Fleet {
    func continuation(_ request: ContinuationRequest, on device: String) async throws -> ContinuationReply {
        try await call(device) { client, token in
            try await client.send("POST", "/api/v2/continuations", body: request, bearer: token, timeout: 20)
        }
    }
}

struct ConversationDestination: Identifiable {
    let id = UUID()
    var point: ResponsePoint?
    var session: String?

    /// A late completion can only dismiss and navigate from its own sheet.
    func finish(ifPresented current: inout Self?) -> Bool {
        guard current?.id == id else { return false }
        current = nil
        return true
    }
}

struct ChatContinuations: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let workspace: WorkspaceKey
    var pane: String?
    var selection = ConversationDestination()
    let open: (PaneKey, String, EntryId?) -> Void
    @State private var query = ""
    @State private var rows: [ContinuationReply.Previous] = []
    @State private var sourceUnavailable = false
    @State private var expired = false
    @State private var links: [ContinuationReply.Relation] = []
    @State private var previous: ContinuationReply.Previous?
    @State private var prepared: ContinuationReply?
    @State private var agent = ""
    @State private var name = ""
    @State private var mode = "context"
    @State private var busy: String?
    @State private var problem: String?
    @State private var uncertain = false
    @State private var resuming = false
    @State private var launched: PaneKey?

    var body: some View {
        NavigationStack {
            Form {
                if let busy {
                    Section { ProgressView(busy) }
                }
                if let problem {
                    Section {
                        Text(problem).foregroundStyle(.secondary)
                        if let launched {
                            Button("Open chat") { open(launched, name, nil) }
                        } else if uncertain && !expired {
                            Button("Check request status") { launch(check: true) }
                        } else if prepared == nil {
                            Button("Try again") { Task { await load(previous) } }
                        }
                    }
                }
                if let prepared {
                    setup(prepared)
                } else if selection.point == nil && previous == nil {
                    history
                }
            }
            .disabled(busy != nil)
            .navigationTitle(selection.point != nil ? "Fork from response" : previous != nil ? "Continue session" : "Agent history")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    if previous != nil && !uncertain && launched == nil {
                        Button("Back") { previous = nil; prepared = nil; problem = nil }
                            .disabled(busy != nil)
                    } else {
                        Button("Cancel") { dismiss() }
                            .disabled(uncertain && busy != nil)
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy != nil)
        .task { await load(nil) }
    }

    private var filtered: [ContinuationReply.Previous] {
        rows.filter { row in
            query.isEmpty || [row.title, row.agent, row.branch ?? "", row.folder].contains { $0.localizedCaseInsensitiveContains(query) }
        }
    }

    @ViewBuilder private var history: some View {
        if sourceUnavailable {
            Text("The original chat is closed or unavailable.").foregroundStyle(.secondary)
        }
        if !links.isEmpty {
            Section("Related chats") {
                ForEach(links) { link in
                    Button {
                        open(PaneKey(device: workspace.device, pane: link.pane), link.title, link.parent ? link.through : nil)
                    } label: {
                        Label((link.parent ? "From " : "Fork · ") + link.title, systemImage: "arrow.triangle.branch")
                    }
                }
            }
        }
        Section("This project · All worktrees") {
            TextField("Title, branch or agent", text: $query)
            if filtered.isEmpty && busy == nil && problem == nil {
                Text(query.isEmpty ? "No indexed Claude or Codex sessions." : "No matching sessions.").foregroundStyle(.secondary)
            }
            ForEach(filtered) { row in
                Button {
                    if let existing = row.open {
                        open(PaneKey(device: workspace.device, pane: existing), row.title, nil)
                    } else {
                        Task { await load(row) }
                    }
                } label: {
                    HStack {
                        AgentIcon(agent: row.agent, size: 28)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(row.title).foregroundStyle(.primary)
                            Text("\(row.agent) · \(row.branch ?? row.folder) · \(row.messages) messages")
                            if let date = row.updated { Text(Date(timeIntervalSince1970: Double(date) / 1000), style: .relative) }
                        }.font(.subheadline)
                        Spacer()
                        if row.open != nil { Text("Open") }
                        else if row.missing { Text("Folder missing") }
                        else { Image(systemName: "chevron.right") }
                    }
                }
            }
        }
    }

    @ViewBuilder private func setup(_ plan: ContinuationReply) -> some View {
        let text = mode == "status" ? plan.latest ?? "" : plan.text ?? ""
        let provider = mode == "provider"
        let locked = uncertain || launched != nil
        Group {
            if let previous {
                Section(previous.title) {
                    Text("\(previous.agent) · \(previous.branch ?? previous.folder)")
                    Button("Resume session") { launch(resume: true) }.disabled(previous.missing)
                    Text("Continue in the original folder. Check for partial edits. No prompt or tool will be retried.").font(.footnote)
                }
            }
            Section(previous == nil ? "New chat" : "Hand off in a new chat") {
                TextField("Chat name", text: $name)
                Picker("Agent", selection: $agent) {
                    ForEach(plan.agents ?? [], id: \.self) { Text($0).tag($0) }
                }
                .onChange(of: agent) { _, value in
                    if value != plan.agent && provider { mode = "context" }
                }
                Picker("Context", selection: $mode) {
                    Text(previous == nil ? "Visible transcript" : "Indexed transcript").tag("context")
                    Text("Last recorded reply").tag("status")
                    if plan.native == true && agent == "codex" {
                        Text("Codex session fork").tag("provider")
                    }
                }
                if provider {
                    Text("Codex keeps provider history through this turn, including private tool data or media absent from the preview. Usage may count toward your plan. Requires a compatible Codex version.")
                }
                if selection.point != nil {
                    Text("Through this response only. Later messages, pending sends and drafts stay in the original.")
                }
                if agent != plan.agent { Text("A different provider will receive this text. Check for private details.") }
                Text("Shared files · \(plan.folder ?? ""). The original agent may still be editing these files. Nothing rolls back.")
            }
            Section(provider ? "Visible excerpt only" : "Preview · About \(text.utf8.count / 4) tokens") {
                if text.isEmpty { Text("No transferable text available.") }
                else { Text(verbatim: text).font(.subheadline).textSelection(.enabled) }
                if mode == "status" && plan.latest_truncated == true {
                    Text("This reply was shortened. Only the text shown will be included.")
                }
                if mode == "context" && (plan.omitted ?? 0) > 0 { Text("Earlier text was trimmed to fit. Only the text shown will be included.") }
                if !provider {
                    Text("Text only. No media, tools or hidden notes. Usage may count toward your plan on first send.").font(.footnote)
                }
            }
            Section {
                Button(provider ? "Fork Codex session" : "Create new chat") { launch() }
                    .disabled(text.isEmpty || agent.isEmpty || name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }.disabled(locked)
    }

    private func load(_ row: ContinuationReply.Previous?) async {
        previous = row
        problem = nil
        busy = "Reading history…"
        defer { busy = nil }
        do {
            let request: ContinuationRequest
            if let point = selection.point {
                request = .init(action: "response", pane: pane, session: selection.session, through: point.id, ended: point.ended)
            } else if let row {
                request = .init(action: "session", workspace: workspace.workspace, id: row.id)
            } else {
                if let pane {
                    let related = try? await model.fleet.continuation(.init(action: "links", pane: pane), on: workspace.device)
                    links = related?.links ?? []
                    sourceUnavailable = related?.has_parent == true && !links.contains { $0.parent }
                }
                rows = try await model.fleet.continuation(.init(action: "history", workspace: workspace.workspace), on: workspace.device).sessions ?? []
                return
            }
            let plan = try await model.fleet.continuation(request, on: workspace.device)
            agent = (plan.agents ?? []).first { row == nil ? $0 == plan.agent : $0 != plan.agent } ?? plan.agents?.first ?? ""
            mode = row == nil ? "context" : "status"
            name = row.map { String($0.title.prefix(80)) + " · Handoff" } ?? "Alternative · \(plan.folder ?? "Chat")"
            prepared = plan
        } catch RemoteError.status(404, _) {
            problem = "History unavailable. Update the computer or refresh the original conversation."
        } catch { problem = error.localizedDescription }
    }

    private func launch(resume: Bool = false, check: Bool = false) {
        guard busy == nil, let ticket = prepared?.ticket else { return }
        if !check { resuming = resume }
        busy = "Opening chat…"
        problem = nil
        uncertain = true
        Task {
            defer { busy = nil }
            do {
                let status = ContinuationRequest(action: "status", ticket: ticket)
                let request = ContinuationRequest(action: "open", ticket: ticket, mode: resuming ? "resume" : mode, agent: resuming ? prepared?.agent : agent)
                var result = try await model.fleet.continuation(check ? status : request, on: workspace.device)
                for step in 1...40 where result.state == "opening" {
                    try await Task.sleep(for: .milliseconds(500))
                    busy = "Opening chat… \(step / 2)s"
                    result = try await model.fleet.continuation(status, on: workspace.device)
                }
                guard let pane = result.pane else {
                    uncertain = result.state == "opening"
                    problem = result.error ?? (uncertain ? "Check the existing request before starting another." : "The request has not started.")
                    if result.state == "failed" { prepared = nil }
                    return
                }
                let key = PaneKey(device: workspace.device, pane: pane)
                launched = key
                if !resuming { try await model.fleet.rename(key, to: name) }
                open(key, resuming ? previous?.title ?? "Chat" : name, nil)
            } catch RemoteError.status(404, _) where launched == nil {
                expired = true
                problem = "Request unavailable. Check the workspace for an open chat before starting again."
            } catch { problem = launched == nil ? "Opening unconfirmed. Check status after reconnecting." : "Chat opened, but its name could not be saved." }
        }
    }
}

struct ConversationSheets: ViewModifier {
    @Environment(AppModel.self) private var model
    @Environment(ChatJumps.self) private var jumps: ChatJumps?
    @Environment(\.windowRoutes) private var window
    @Environment(\.routeOpener) private var opener
    @Environment(\.stackPush) private var stack
    let key: PaneKey
    let workspace: String?
    @Binding var selection: ConversationDestination?
    @State private var route: Route?

    func body(content: Content) -> some View {
        content.sheet(item: $selection, onDismiss: {
            if let route {
                self.route = nil
                LibraryNavigation.open(route, window: window, opener: opener, stack: stack, model: model)
            }
        }) { request in
            if let workspace {
                ChatContinuations(workspace: WorkspaceKey(device: key.device, workspace: workspace),
                                  pane: key.pane, selection: request) { target, title, through in
                    guard request.finish(ifPresented: &selection) else { return }
                    if let through { jumps?.request(.display(through), in: target) }
                    if target != key { route = .chat(target, title: title) }
                }
            } else {
                ContentUnavailableView("Workspace unavailable", systemImage: "folder.badge.questionmark")
            }
        }
    }
}
