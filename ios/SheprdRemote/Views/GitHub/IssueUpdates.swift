import SheprdGitHub
import SwiftUI

/// A comment publishes to the issue. A status belongs to one project item.
/// Neither operation is part of creating or finishing a workspace.
struct IssueUpdates: View {
    @Environment(AppModel.self) private var model
    let issue: String
    let login: String
    let refresh: () async -> Void
    @State private var projects: [IssueProject] = []
    @State private var problem: String?
    @State private var writing = false
    @State private var loading = false
    @State private var reload = 0
    @State private var draft = ""
    @State private var composing = false
    @State private var confirmation: Update?
    @State private var posted = false
    @State private var commentError: String?
    @State private var outcomeUnknown = false

    private struct Update: Identifiable {
        var item: IssueProject
        var option: IssueProject.Option
        var id: String { item.id }
    }

    var body: some View {
        Section {
            if model.networkUnavailable { Text("Offline · Reconnect to update GitHub.") }
            ForEach(projects) { item in
                VStack(alignment: .leading, spacing: 6) {
                    Text(item.title).font(.headline)
                    if item.options.isEmpty {
                        Text(item.status?.name ?? "No status").foregroundStyle(.secondary)
                        Text("Read only").font(.caption)
                    } else {
                        Menu {
                            ForEach(item.options) { option in
                                Button(option.name) { confirmation = Update(item: item, option: option) }
                                    .disabled(item.status == option)
                            }
                        } label: {
                            Label("Status · \(item.status?.name ?? "Unset")", systemImage: "chevron.up.chevron.down")
                        }
                        .disabled(model.networkUnavailable || writing || loading || problem != nil)
                        .frame(minHeight: Tokens.Size.tapTargetIOS)
                    }
                    ForEach(Array(item.fields.enumerated()), id: \.offset) { _, field in
                        Text(field).font(.subheadline).foregroundStyle(.secondary)
                    }
                }
            }
            if loading || writing { ProgressView(writing ? "Updating GitHub…" : "Reading projects…") }
            if let problem {
                Text(problem).font(.subheadline)
                Button("Reload projects") { reload += 1 }.disabled(loading || writing)
            }
            Button {
                composing = true
            } label: {
                Label("Add comment as @\(login)", systemImage: "bubble.left")
            }.disabled(writing)
            if posted { Text("Comment posted").foregroundStyle(.secondary) }
        }
        .task(id: model.networkUnavailable ? -1 : reload) {
            guard !model.networkUnavailable else { loading = false; return }
            loading = true
            defer { if !Task.isCancelled { loading = false } }
            do {
                let values = try await GitHubReads.reader.memberships(issue, login: login, source: model.fleet.gitHubLenders)
                guard !Task.isCancelled else { return }
                projects = values
                problem = nil
            } catch {
                guard !Task.isCancelled else { return }
                projects = []
                problem = error.localizedDescription
            }
        }
        .alert("Update project status?", isPresented: Binding(get: { confirmation != nil }, set: { if !$0 { confirmation = nil } }),
               presenting: confirmation) { update in
            Button("Update status") { change(update) }.disabled(model.networkUnavailable)
            Button("Cancel", role: .cancel) {}
        } message: { update in
            Text("\(update.item.title) · \(update.item.status?.name ?? "Unset") → \(update.option.name) as @\(login). The issue stays unchanged.")
        }
        .sheet(isPresented: $composing) {
            NavigationStack {
                Form {
                    Section("Visible to everyone with issue access") {
                        TextEditor(text: $draft).frame(minHeight: 140).disabled(writing)
                            .accessibilityLabel("Comment")
                    }
                    if model.networkUnavailable { Text("Offline · Reconnect to post your comment.") }
                    if draft.utf8.count > 65536 { Text("Shorten the comment to 64 KiB or less.") }
                    if writing { ProgressView("Posting comment…") }
                    if let commentError {
                        Text(commentError)
                        if outcomeUnknown {
                            Button("I checked GitHub · Allow retry") { outcomeUnknown = false }
                        }
                    }
                    Button("Post to GitHub as @\(login)") { post() }
                        .disabled(model.networkUnavailable || writing || outcomeUnknown || draft.utf8.count > 65536 ||
                            draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
                .navigationTitle("Add comment")
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Cancel") { composing = false }.disabled(writing) }
                }
            }.interactiveDismissDisabled(writing)
        }
    }

    private func change(_ update: Update) {
        guard !writing else { return }
        writing = true
        Task {
            defer { writing = false }
            do {
                try await GitHubReads.reader.setStatus(update.option, item: update.item, issue: issue,
                                                       login: login, source: model.fleet.gitHubLenders)
                reload += 1
            } catch TaskAccessError.changed {
                reload += 1
                model.notice = TaskAccessError.changed.localizedDescription
            } catch { problem = error.localizedDescription }
        }
    }

    private func post() {
        guard !writing else { return }
        writing = true
        commentError = nil
        posted = false
        Task {
            defer { writing = false }
            do {
                try await GitHubReads.reader.comment(draft, issue: issue, login: login, source: model.fleet.gitHubLenders)
                draft = ""
                composing = false
                posted = true
                await refresh()
            } catch {
                commentError = error.localizedDescription
                outcomeUnknown = true
            }
        }
    }
}
