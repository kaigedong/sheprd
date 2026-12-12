import SheprdGitHub
import SwiftUI

/// Shared by the UIKit-backed and Luau issue lists. Keep both lists alive
/// below the project browser, including their separate filters and scroll.
struct ProjectsLink: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        if !model.fleet.demo {
            NavigationLink {
                ProjectsScreen()
                    .id(GitHubDirect.shared.signOuts)
                    .makesRoomForConnectionToast()
            } label: {
                HStack {
                    Label("GitHub Projects", systemImage: "rectangle.split.3x1")
                    Spacer()
                    Image(systemName: "chevron.forward").accessibilityHidden(true)
                }
                .contentShape(Rectangle())
            }
            .padding(.horizontal, Tokens.Space.xxl)
            .frame(minHeight: Tokens.Size.tapTargetIOS)
            .background(.bar)
        }
    }
}

struct ProjectItemLabel: View {
    let title: String
    let metadata: String

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Space.xs) {
            Text(verbatim: title)
            Text(verbatim: metadata).font(.caption).foregroundStyle(.secondary)
        }
        .frame(minHeight: Tokens.Size.tapTargetIOS)
        .accessibilityElement(children: .combine)
    }
}

private struct ProjectsScreen: View {
    @Environment(AppModel.self) private var model
    @State private var owner = ""
    @State private var input = ""
    @State private var organization = false
    @State private var login: String?
    @State private var project: ProjectChoice?
    @State private var view: ProjectChoice?
    @State private var choices: [ProjectChoice] = []
    @State private var rows: [ProjectTask] = []
    @State private var query = ""
    @State private var next: String?
    @State private var busy = false
    @State private var error: String?
    @State private var pageRequest = ProjectPageRequest()
    @State private var lastRead: Date?

    private var shown: [ProjectTask] {
        let words = query.split(whereSeparator: \.isWhitespace)
        return rows.filter { row in
            let text = [row.title, row.metadata, row.status].joined(separator: " ")
            return words.allSatisfy { text.localizedCaseInsensitiveContains(String($0)) }
        }
    }

    var body: some View {
        List {
            Section {
                if model.networkUnavailable { Text("Offline · Reconnect to refresh projects.") }
                if let lastRead {
                    Text("Updated \(lastRead, style: .relative) ago").font(.caption).foregroundStyle(.secondary)
                }
                if let login { Text(verbatim: "GitHub · @" + login).font(.caption).foregroundStyle(.secondary) }
                if project == nil {
                    HStack {
                        TextField("Owner or organization", text: $input)
                            .textInputAutocapitalization(.never).autocorrectionDisabled()
                            .onSubmit { browse() }
                        Button("Find") { browse() }.disabled(model.networkUnavailable || busy)
                    }
                    let owners = Set(model.fleet.gitHubRepositories.compactMap { $0.split(separator: "/").first.map(String.init) })
                    Menu("Choose owner") {
                        Button("My projects") { input = ""; browse() }
                        ForEach(owners.sorted(), id: \.self) { name in
                            Button(name) { input = name; browse() }
                        }
                    }.disabled(model.networkUnavailable || busy)
                } else if let project {
                    Button { reset(nil, nil) } label: {
                        Label(project.title, systemImage: "rectangle.split.3x1")
                    }.disabled(model.networkUnavailable)
                    if let view {
                        Button { reset(project, nil) } label: {
                            Label(view.title, systemImage: "list.bullet")
                        }.disabled(model.networkUnavailable)
                        TextField("Search loaded items", text: $query).autocorrectionDisabled()
                    }
                }
            }
            if let error {
                Section {
                    Text(error)
                    Button("Retry") { request(pageRequest.after) }.disabled(model.networkUnavailable)
                    NavigationLink("GitHub Settings") { GitHubSettingsView() }
                }
            }
            if view == nil {
                Section(project == nil ? "Projects · " + (owner.isEmpty ? login ?? "Me" : owner) : "Saved views") {
                    ForEach(choices) { choice in
                        Button(choice.title) {
                            if let project { reset(project, choice) } else { reset(choice, nil) }
                        }.disabled(model.networkUnavailable)
                    }
                    if !model.networkUnavailable && !busy && choices.isEmpty && error == nil {
                        Text(project == nil ? "No accessible projects. Try another owner." : "No saved views.")
                    }
                }
            } else {
                let groups = Dictionary(grouping: shown, by: \.status)
                ForEach(groups.keys.sorted(), id: \.self) { status in
                    Section(status.isEmpty ? "No status" : status) {
                        ForEach(groups[status] ?? []) { row in
                            if let issue = row.issue {
                                NavigationLink {
                                    destination(row, issue)
                                } label: { label(row) }
                            } else {
                                label(row)
                            }
                        }
                    }
                }
                if !model.networkUnavailable && shown.isEmpty && !busy && error == nil {
                    Text(query.isEmpty ? "No visible items in this view." : "No matching items on loaded pages.")
                    if !query.isEmpty { Button("Clear search") { query = "" } }
                }
            }
            if busy {
                ProgressView(view == nil ? "Loading projects and views…" : "Loading project items…")
            } else if let next, error == nil, !model.networkUnavailable {
                if max(rows.count, choices.count) < 500 {
                    Button("Load more") { request(next) }
                } else {
                    Text("Showing the first 500 results. Choose a narrower view.")
                }
            }
        }
        .navigationTitle("Projects")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { Button("Refresh", systemImage: "arrow.clockwise") { request(nil) }.disabled(model.networkUnavailable || busy) }
        .task(id: model.networkUnavailable ? -1 : pageRequest.generation) {
            guard !model.networkUnavailable else { busy = false; return }
            guard pageRequest.pending else { return }
            await load()
        }
        .onChange(of: GitHubDirect.shared.ownLogin) { _, _ in
            login = nil
            reset(nil, nil)
        }
    }

    private func label(_ row: ProjectTask) -> some View {
        ProjectItemLabel(title: row.title, metadata: row.metadata)
    }

    @ViewBuilder
    private func destination(_ row: ProjectTask, _ target: IssueTarget) -> some View {
        let path = target.host.web + "/" + target.repository
        if row.isPull {
            PullRequestDetailScreen(route: PullRequestRoute(host: target.host, owner: target.owner, repo: target.repo,
                number: target.number, url: URL(string: path + "/pull/\(target.number)")), title: row.title)
        } else {
            IssueDetailScreen(route: IssueRoute(host: target.host, owner: target.owner, repo: target.repo,
                number: target.number, url: URL(string: path + "/issues/\(target.number)")), listed: nil)
        }
    }

    private func browse() {
        guard !model.networkUnavailable else { return }
        owner = input.trimmingCharacters(in: .whitespacesAndNewlines)
        reset(nil, nil)
    }

    private func reset(_ project: ProjectChoice?, _ view: ProjectChoice?) {
        self.project = project
        self.view = view
        choices = []
        rows = []
        query = ""
        next = nil
        lastRead = nil
        request(nil)
    }

    private func request(_ cursor: String?) {
        pageRequest.request(after: cursor)
        busy = !model.networkUnavailable
        error = nil
    }

    private func load() async {
        #if DEBUG
        if GitHubSample.enabled { error = "Projects are unavailable in demo mode."; busy = false; return }
        #endif
        let ticket = pageRequest.generation
        let after = pageRequest.after
        busy = true
        error = nil
        defer {
            if !Task.isCancelled, pageRequest.generation == ticket {
                pageRequest.finish(ticket)
                busy = false
            }
        }
        let source = model.fleet.gitHubLenders
        do {
            if let project, let view, let login {
                let page = try await GitHubReads.reader.projectTasks(owner: owner, organization: organization,
                    project: project, view: view, after: after, login: login, source: source)
                guard !Task.isCancelled, pageRequest.generation == ticket else { return }
                var kept = after == nil ? [] : rows
                var seen = Set(kept.map(\.id))
                kept += page.rows.filter { seen.insert($0.id).inserted }
                rows = kept
                next = page.after
            } else {
                let page = try await GitHubReads.reader.projectChoices(owner: owner, project: project?.id, after: after,
                                                                         login: login, source: source)
                guard !Task.isCancelled, pageRequest.generation == ticket else { return }
                if project == nil { organization = page.organization }
                login = page.login
                var kept = after == nil ? [] : choices
                var seen = Set(kept.map(\.id))
                kept += page.rows.filter { seen.insert($0.id).inserted }
                choices = kept
                next = page.after
            }
            lastRead = .now
        } catch {
            guard !Task.isCancelled, pageRequest.generation == ticket else { return }
            self.error = error.localizedDescription
        }
    }
}
