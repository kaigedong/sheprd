import SheprdRemoteCore
import SwiftUI
import UIKit

/// An item of the Library full screen: a picture on black, swiping through
/// the others of its list, a page in the sandbox chats open theirs in, or a
/// file or video as a shared file shows. Below it are its caption, the chat
/// it came from, Save, and Show in Chat.
struct LibraryViewer: View {
    @Environment(\.dismiss) private var dismiss
    let opening: LibraryOpening
    /// Opens a chat, once the viewer has closed.
    let leave: (LibraryDestination) -> Void
    @State private var downloads = LibraryDownloads()

    var body: some View {
        let entry = opening.entry
        let show: (LibraryDestination) -> Void = { route in
            leave(route)
            dismiss()
        }
        Group {
            if entry.item.kind == .mockup {
                LibraryPage(entry: entry, downloads: downloads, show: show)
            } else if entry.item.kind == .media, !entry.item.isVideo {
                let pictures = opening.among.filter { $0.item.kind == .media && !$0.item.isVideo }
                LibraryPictures(
                    entries: pictures.contains { $0.id == entry.id } ? pictures : [entry],
                    selection: entry.id, downloads: downloads, show: show
                )
            } else {
                LibraryFile(entry: entry, downloads: downloads, show: show)
            }
        }
        // It covers the screen, so links in a page open over it.
        .browsesLinks()
    }
}

// MARK: Pictures

/// Pictures on black, one at a time, as `ImageViewer` shows a chat's.
private struct LibraryPictures: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let entries: [LibraryEntry]
    let downloads: LibraryDownloads
    let show: (LibraryDestination) -> Void
    @State private var selection: String
    @State private var scrolled: ScrollPosition
    @State private var chromeHidden = false
    /// The pictures decoded so far, kept only around the one shown.
    @State private var decoded: [String: UIImage] = [:]
    /// Pictures that came whole but that this phone cannot draw.
    @State private var undrawable: Set<String> = []

    init(entries: [LibraryEntry], selection: String, downloads: LibraryDownloads, show: @escaping (LibraryDestination) -> Void) {
        self.entries = entries
        self.downloads = downloads
        self.show = show
        _selection = State(initialValue: selection)
        _scrolled = State(initialValue: ScrollPosition(id: selection))
    }

    private var entry: LibraryEntry? { entries.first { $0.id == selection } }

    private var nearbyIDs: Set<String> {
        guard let index = entries.firstIndex(where: { $0.id == selection }) else { return [] }
        return Set(entries[max(index - 1, 0)...min(index + 1, entries.count - 1)].map(\.id))
    }

    var body: some View {
        let near = nearbyIDs
        ScrollView(.horizontal) {
            LazyHStack(spacing: 0) {
                ForEach(entries) { entry in
                    page(entry)
                        .containerRelativeFrame([.horizontal, .vertical])
                        .id(entry.id)
                        .task(id: near.contains(entry.id)) {
                            if near.contains(entry.id) { await load(entry) }
                        }
                }
            }
            .scrollTargetLayout()
        }
        .scrollTargetBehavior(.paging)
        .scrollPosition($scrolled)
        .onScrollTargetVisibilityChange(idType: String.self, threshold: 0.5) { visible in
            if let id = visible.first { selection = id }
        }
        .scrollIndicators(.hidden)
        .ignoresSafeArea()
        .background(.black)
        .onChange(of: selection) {
            decoded = decoded.filter { near.contains($0.key) }
            undrawable.formIntersection(near)
            downloads.keepPictures(near)
        }
        .overlay(alignment: .top) {
            if !chromeHidden { chrome.transition(.opacity) }
        }
        .overlay(alignment: .bottom) {
            if !chromeHidden, let entry {
                LibraryDetails(entry: entry, downloads: downloads, show: show)
                    .id(entry.id)
                    .padding(.top, 48)
                    .background {
                        LinearGradient(colors: [.clear, .black.opacity(0.85), .black], startPoint: .top, endPoint: .bottom)
                            .ignoresSafeArea()
                            .allowsHitTesting(false)
                    }
                    .transition(.opacity)
            }
        }
        .animation(.easeInOut(duration: 0.2), value: chromeHidden)
        .statusBarHidden(chromeHidden)
        .environment(\.colorScheme, .dark)
    }

    @ViewBuilder
    private func page(_ entry: LibraryEntry) -> some View {
        if let image = decoded[entry.id] {
            ZoomableImage(image: image, tapped: { chromeHidden.toggle() }, closed: { dismiss() })
        } else if undrawable.contains(entry.id) {
            ContentUnavailableView("Preview Unavailable", systemImage: "photo",
                                   description: Text("Use Share to save or open this file."))
        } else {
            // The preview at once, then the picture itself.
            LibraryStandIn(entry: entry, downloads: downloads, progress: nil) { await load(entry) }
                .contentShape(.rect)
                .onTapGesture { chromeHidden.toggle() }
        }
    }

    private var chrome: some View {
        HStack {
            IconCircleButton(systemImage: "xmark", label: String(localized: "Close")) { dismiss() }
            Spacer(minLength: Tokens.Space.l)
            if entries.count > 1, let index = entries.firstIndex(where: { $0.id == selection }) {
                Text("\(index + 1) of \(entries.count)").font(.subheadline.weight(.semibold)).monospacedDigit()
                    .padding(.horizontal, Tokens.Space.l).padding(.vertical, Tokens.Space.s)
                    .glassEffect(in: .capsule)
                Spacer(minLength: Tokens.Space.l)
            }
            if let file = downloads.file(selection) {
                ShareLink(item: file.url) {
                    Image(systemName: "square.and.arrow.up").font(.body.bold())
                        .frame(width: Tokens.Size.iconCircle, height: Tokens.Size.iconCircle)
                }
                .buttonStyle(.glass).buttonBorderShape(.circle)
                .accessibilityLabel("Share")
            }
            if let image = decoded[selection] {
                LibraryCopyButton { UIPasteboard.general.image = image }.id(selection)
            }
        }
        .padding(.horizontal, Tokens.Space.xl)
    }

    private func load(_ entry: LibraryEntry) async {
        guard decoded[entry.id] == nil else { return }
        await downloads.load(entry, fleet: model.fleet)
        guard let file = downloads.file(entry.id) else { return }
        // A download can finish after a fast swipe has already moved on.
        guard nearbyIDs.contains(entry.id) else {
            downloads.keepPictures(nearbyIDs)
            return
        }
        let read = await Task.detached(priority: .userInitiated) { () -> UIImage? in
            guard let data = try? Data(contentsOf: file.url), let image = UIImage(data: data) else { return nil }
            return image.preparingForDisplay() ?? image
        }.value
        guard !Task.isCancelled, nearbyIDs.contains(entry.id) else { return }
        guard let picture = read else {
            undrawable.insert(entry.id)
            return
        }
        decoded[entry.id] = picture
    }
}

// MARK: Pages

/// A page an agent wrote, in the same offline sandbox its chat opens it in.
private struct LibraryPage: View {
    @Environment(AppModel.self) private var model
    let entry: LibraryEntry
    let downloads: LibraryDownloads
    let show: (LibraryDestination) -> Void
    @State private var code: String?

    var body: some View {
        Group {
            if let code {
                HTMLFenceViewer(title: entry.item.label, code: code, previewable: HTMLFence.previewable(code),
                                tab: HTMLFence.previewable(code) ? .page : .source)
            } else {
                LibraryLoading(entry: entry, downloads: downloads, progress: String(localized: "Downloading page…"), load: load)
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            LibraryDetails(entry: entry, downloads: downloads, show: show).background(.bar)
        }
        .task { await load() }
    }

    private func load() async {
        guard code == nil else { return }
        await downloads.load(entry, fleet: model.fleet)
        guard let url = downloads.file(entry.id)?.url else { return }
        code = await Task.detached(priority: .userInitiated) {
            (try? Data(contentsOf: url)).map { String(decoding: $0, as: UTF8.self) }
        }.value
    }
}

// MARK: Files

/// A file or a video, shown as one shared in a chat is.
private struct LibraryFile: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let entry: LibraryEntry
    let downloads: LibraryDownloads
    let show: (LibraryDestination) -> Void

    var body: some View {
        Group {
            if let file = downloads.file(entry.id) {
                NavigationStack {
                    preview(file)
                        .navigationTitle(Text(verbatim: entry.item.name ?? entry.item.label))
                        .navigationBarTitleDisplayMode(.inline)
                        .toolbar {
                            ToolbarItem(placement: .cancellationAction) {
                                Button("Close", systemImage: "xmark") { dismiss() }
                            }
                            ToolbarItem(placement: .primaryAction) {
                                LibraryCopyButton(plain: true) { copy(file) }
                            }
                            ToolbarItem(placement: .primaryAction) { ShareLink(item: file.url) }
                        }
                }
            } else {
                LibraryLoading(entry: entry, downloads: downloads, progress: String(localized: "Downloading file…"), load: load)
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            LibraryDetails(entry: entry, downloads: downloads, show: show).background(.bar)
        }
        .task { await load() }
    }

    @ViewBuilder
    private func preview(_ file: PreviewFile) -> some View {
        if entry.item.isVideo {
            MoviePreview(url: file.url)
        } else if FilePreview.canShow(file) {
            FilePreview(file: file)
        } else {
            ContentUnavailableView("Preview Unavailable", systemImage: "doc",
                                   description: Text("Use Share to save or open this file."))
        }
    }

    private func copy(_ file: PreviewFile) {
        guard let provider = NSItemProvider(contentsOf: file.url) else { return }
        UIPasteboard.general.itemProviders = [provider]
    }

    private func load() async {
        await downloads.load(entry, fleet: model.fleet)
    }
}

// MARK: Parts

/// The screen while a page or file downloads, and when it cannot be had.
private struct LibraryLoading: View {
    @Environment(\.dismiss) private var dismiss
    let entry: LibraryEntry
    let downloads: LibraryDownloads
    let progress: String
    let load: @MainActor () async -> Void

    var body: some View {
        NavigationStack {
            LibraryStandIn(entry: entry, downloads: downloads, progress: progress, retry: load)
                .navigationTitle(Text(verbatim: entry.item.label))
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Close", systemImage: "xmark") { dismiss() }
                    }
                }
        }
    }
}

/// What stands where a file will show: its preview, with how the download
/// goes, why it failed, or that it was purged.
private struct LibraryStandIn: View {
    @Environment(AppModel.self) private var model
    let entry: LibraryEntry
    let downloads: LibraryDownloads
    /// Says what is under way; nil shows a spinner alone.
    let progress: String?
    let retry: @MainActor () async -> Void
    @State private var preview: UIImage?

    var body: some View {
        let image = preview ?? LibraryPreviews.shared.known(entry.id)
        VStack(spacing: Tokens.Space.xl) {
            if let image {
                Image(uiImage: image).resizable().scaledToFit()
                    .clipShape(.rect(cornerRadius: Tokens.Radius.sm))
                    .frame(maxHeight: 420)
                    .accessibilityLabel(entry.item.label)
            }
            if downloads.isPurged(entry) {
                Label("File purged", systemImage: "trash").font(.headline)
                Text("Its copy was removed to free space. The Library keeps its name and preview.")
                    .font(.subheadline).foregroundStyle(.secondary).multilineTextAlignment(.center)
            } else if let problem = downloads.problem(entry.id) {
                Label("Couldn’t Open File", systemImage: "exclamationmark.triangle").font(.headline)
                Text(problem).font(.subheadline).foregroundStyle(.secondary).multilineTextAlignment(.center)
                Button("Try Again") { Task { await retry() } }.buttonKind(.secondary)
            } else if let progress {
                ProgressView(progress)
            } else {
                ProgressView()
            }
        }
        .padding(Tokens.Space.xxxl)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task(id: entry.id) { preview = await LibraryPreviews.shared.image(entry, fleet: model.fleet) }
    }
}

/// A Copy button that says it did.
private struct LibraryCopyButton: View {
    /// Drawn by a navigation bar, which brings its own glass.
    var plain = false
    let copy: () -> Void
    @State private var copied = false

    var body: some View {
        let symbol = copied ? "checkmark" : "doc.on.doc"
        let label = copied ? String(localized: "Copied") : String(localized: "Copy")
        if plain {
            Button(label, systemImage: symbol, action: perform)
        } else {
            IconCircleButton(systemImage: symbol, label: label, action: perform)
        }
    }

    private func perform() {
        copy()
        copied = true
        Feedback.shared.touch(.tap)
        Task {
            try? await Task.sleep(for: .seconds(2))
            copied = false
        }
    }
}

/// What an item is and where it came from, with Save and Show in Chat.
private struct LibraryDetails: View {
    private enum Saving: Equatable {
        case idle, working, saved
    }

    @Environment(AppModel.self) private var model
    let entry: LibraryEntry
    let downloads: LibraryDownloads
    let show: (LibraryDestination) -> Void
    @State private var saving = Saving.idle
    @State private var problem: String?
    @State private var exporting = false
    @State private var closed: LibraryEntry?

    var body: some View {
        let item = entry.item
        VStack(alignment: .leading, spacing: Tokens.Space.s) {
            Text(item.label).font(.headline).lineLimit(2)
            if let detail = item.detail, !detail.isEmpty {
                Text(detail).font(.subheadline).foregroundStyle(.secondary).lineLimit(4)
            }
            HStack(spacing: Tokens.Space.s) {
                AgentIcon(agent: item.agent, size: Tokens.Size.agentIconSmall)
                Text("\(LibraryWords.source(item)) · \(item.date, format: .dateTime.day().month().hour().minute())")
                    .font(.caption).foregroundStyle(.secondary).lineLimit(2)
            }
            HStack(spacing: Tokens.Space.l) {
                Button { save() } label: { saveLabel.frame(maxWidth: .infinity) }
                    .buttonKind(.secondary)
                    .disabled(downloads.file(entry.id) == nil || saving == .working)
                Button { showChat() } label: {
                    Label("Show in Chat", systemImage: "bubble.left").frame(maxWidth: .infinity)
                }
                .buttonKind(.prominent)
            }
            .controlSize(.large)
            .lineLimit(1)
            .padding(.top, Tokens.Space.s)
        }
        .padding(.horizontal, Tokens.Space.xl).padding(.vertical, Tokens.Space.l)
        .frame(maxWidth: .infinity, alignment: .leading)
        .haptic(.success, trigger: saving) { _, now in now == .saved }
        .sheet(isPresented: $exporting) {
            if let file = downloads.file(entry.id) { FileSavePicker(url: file.url).ignoresSafeArea() }
        }
        .alert("Not saved", isPresented: Binding(get: { problem != nil }, set: { if !$0 { problem = nil } })) {
        } message: {
            Text(problem ?? "")
        }
        .libraryChatClosed($closed)
    }

    @ViewBuilder
    private var saveLabel: some View {
        switch saving {
        case .idle: Label("Save", systemImage: "square.and.arrow.down")
        case .working: Text("Saving…")
        case .saved: Label("Saved", systemImage: "checkmark")
        }
    }

    /// Pictures and videos go to Photos, anything else where the person
    /// picks in Files.
    private func save() {
        guard let file = downloads.file(entry.id) else { return }
        guard entry.item.kind == .media else {
            exporting = true
            return
        }
        saving = .working
        let video = entry.item.isVideo
        Task {
            do {
                defer { withExtendedLifetime(file) {} }
                try await LibrarySaver.saveToPhotos(file.url, video: video)
                saving = .saved
            } catch {
                saving = .idle
                problem = error.localizedDescription
            }
        }
    }

    private func showChat() {
        if let route = model.fleet.libraryRoute(entry) { show(route) } else { closed = entry }
    }
}
