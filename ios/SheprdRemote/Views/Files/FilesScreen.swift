import SheprdRemoteCore
import SwiftUI

struct CheckoutFiles: Hashable {
    let key: WorkspaceKey
    let branch: String
    let checkout: String

    func query(_ action: FileQuery.Action, _ path: String = "") -> FileQuery {
        FileQuery(action: action, branch: branch, checkout: checkout, path: path)
    }
}

struct SourceTarget: Hashable, Identifiable {
    var id: String { path }
    let path: String
    var line: Int?
    var expected: String?
}

extension Fleet {
    func fileAccess(_ key: WorkspaceKey, branch: String?) async -> CheckoutFiles? {
        guard let branch, !branch.isEmpty,
              let answer = try? await worktreeFiles(key, FileQuery(action: .probe, branch: branch)),
              !Task.isCancelled else { return nil }
        return CheckoutFiles(key: key, branch: branch, checkout: answer.checkout)
    }
}

struct FileBreadcrumb: View {
    let path: String
    let open: (String) -> Void
    var body: some View {
        let parts = path.split(separator: "/")
        ScrollView(.horizontal) {
            HStack(spacing: Tokens.Space.xs) {
                Button("Root", systemImage: "folder") { open("") }
                ForEach(parts.indices, id: \.self) { i in
                    Image(systemName: "chevron.right").foregroundStyle(.secondary)
                    Button(String(parts[i])) { open(parts[...i].joined(separator: "/")) }
                }
            }
            .buttonStyle(.borderless)
            .frame(minHeight: Tokens.Size.tapTargetIOS)
        }
        .scrollIndicators(.hidden)
    }
}

typealias AttachSource = (CheckoutFiles, WorktreeDocument, ClosedRange<Int>?, String?) -> Void

struct FilesScreen: View {
    @Environment(AppModel.self) private var model
    let files: CheckoutFiles
    var attach: AttachSource? = nil
    @State private var folder = ""
    @State private var query = ""
    @State private var content = false
    @State private var hidden = false
    @State private var ignored = false
    @State private var offset = 0
    @State private var entries: [FileAnswer.Entry] = []
    @State private var drafts: [String] = []
    @State private var partial = false
    @State private var more = false
    @State private var loading = true
    @State private var problem: String?
    @State private var refresh = 0
    @State private var selected: SourceTarget?
    @State private var video: SourceTarget?

    private struct Search: Hashable {
        let folder, query: String
        let content, hidden, ignored: Bool
        let offset, refresh: Int
    }

    private func visit(_ path: String) {
        query = ""
        folder = path
        offset = 0
    }

    var body: some View {
        let search = Search(folder: folder, query: query, content: content, hidden: hidden, ignored: ignored, offset: offset, refresh: refresh)
        let machine = model.fleet.machines.first { $0.id == files.key.device }
        let workspace = machine?.home?.workspaces.first { $0.id == files.key.workspace }
        List {
            Section {
                Text(workspace?.label ?? files.key.workspace).font(.headline)
                Label("\(files.branch) · \(machine?.computer.name ?? "")", systemImage: "arrow.triangle.branch")
                    .font(.subheadline).foregroundStyle(.secondary)
                if query.isEmpty {
                    FileBreadcrumb(path: folder, open: visit)
                } else {
                    Picker("Search", selection: $content) {
                        Text("Name").tag(false)
                        Text("Content").tag(true)
                    }.pickerStyle(.segmented)
                }
            }
            if !drafts.isEmpty {
                Section("Drafts on this device") {
                    ForEach(drafts, id: \.self) { path in
                        Button { selected = SourceTarget(path: path) } label: { Label(path, systemImage: "pencil") }
                    }
                }
            }
            Section {
                ForEach(entries, id: \.self) { entry in
                    Button {
                        if entry.directory { visit(entry.path) }
                        else if VideoSource.isFile(entry.path) { video = SourceTarget(path: entry.path) }
                        else { selected = SourceTarget(path: entry.path, line: entry.line) }
                    } label: {
                        Label {
                            VStack(alignment: .leading) {
                                Text(query.isEmpty ? (entry.path as NSString).lastPathComponent : entry.path)
                                    .foregroundStyle(.primary)
                                if let line = entry.line, let snippet = entry.snippet {
                                    Text("\(line)  \(snippet)").font(.caption.monospaced()).lineLimit(2).foregroundStyle(.secondary)
                                }
                            }
                        } icon: { Image(systemName: entry.directory ? "folder" : VideoSource.isFile(entry.path) ? "film" : "doc.text") }
                    }.tint(.primary)
                }
                if loading { ProgressView(query.isEmpty ? "Listing files" : "Searching worktree") }
                else if let problem {
                    Text(problem)
                    Button("Retry") { refresh += 1 }
                } else if entries.isEmpty {
                    ContentUnavailableView(query.isEmpty ? "No visible files" : "No matches", systemImage: "magnifyingglass")
                }
                if partial { Text("Partial results. Refine your search.").foregroundStyle(.secondary) }
                if more && !loading { Button("Load more") { offset = entries.count } }
            }
        }
        .navigationTitle("Files")
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: $query, prompt: "Search this worktree")
        .toolbar {
            Menu("Visibility", systemImage: "line.3.horizontal.decrease") {
                Toggle("Show hidden files", isOn: $hidden)
                Toggle("Include ignored files", isOn: $ignored)
                Button("Refresh") { offset = 0; refresh += 1 }
            }
        }
        .onChange(of: query) { offset = 0 }
        .onChange(of: content) { offset = 0 }
        .onChange(of: hidden) { visit("") }
        .onChange(of: ignored) { visit("") }
        .sheet(item: $video) { target in
            SharedFileViewer(source: .workspace(files, target.path))
        }
        .navigationDestination(item: $selected) { SourceScreen(files: files, target: $0, attach: attach) }
        .onAppear { if offset != 0 { offset = 0 } }
        .task(id: search) { await load(search) }
    }

    private func load(_ search: Search) async {
        loading = true
        problem = nil
        partial = false
        more = false
        if search.offset == 0 { entries = [] }
        defer { if !Task.isCancelled { loading = false } }
        do {
            if !search.query.isEmpty { try await Task.sleep(for: .milliseconds(240)) }
            let local = try await FileDraftStore.shared.load(files.key, files.checkout)
            try Task.checkCancellation()
            drafts = local.keys.sorted()
            let action: FileQuery.Action = search.query.isEmpty ? .list : search.content ? .content : .name
            var request = files.query(action, search.folder)
            request.hidden = search.hidden
            request.ignored = search.ignored
            request.query = search.query
            request.offset = search.offset
            let answer = try await model.fleet.worktreeFiles(files.key, request)
            try Task.checkCancellation()
            let existing = Set(entries)
            entries += answer.entries.filter { !existing.contains($0) }
            more = answer.more && entries.count > search.offset
            partial = answer.partial
        } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
        }
    }
}
