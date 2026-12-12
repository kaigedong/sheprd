import SheprdRemoteCore
import SwiftUI

/// What a share card draws, once its summary is read: the summary's JSON,
/// which names the card, and the post's text.
struct CardContent: Equatable {
    let body: Data
    let text: String

    /// The content of `summary`, with `text` written from it.
    init?<Summary: Encodable>(_ summary: Summary?, text: (Summary) -> String) {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        guard let summary, let body = try? encoder.encode(summary) else { return nil }
        self.body = body
        self.text = text(summary)
    }
}

/// Picks a design for a share card, then shares the card with its post text
/// through the system share sheet, so X gets the image attached. Opens at
/// once with placeholders; the summary and each card are read as needed. A
/// tap on Share before they are read shows progress at once, and the share
/// sheet opens once both are there.
struct CardShareSheet<Design: ShareCardDesign>: View {
    let store: ShareCardStore<Design>
    /// Who draws the card and of what, for the store.
    let source: String
    /// What the card draws; nil until the summary is read.
    let content: CardContent?
    /// Whether the summary is being read.
    let readingSummary: Bool
    /// Why the summary could not be read.
    let summaryFailure: String?
    /// What the line over the button says while the summary is read.
    let readingNote: String
    /// Reads the summary again.
    let reload: () async -> Void
    let fetch: ShareCardStore<Design>.Fetch

    @Environment(\.dismiss) private var dismiss
    /// The design last shared, picked first next time.
    @AppStorage private var stored: String
    @State private var selection: Design = .preferred
    @State private var anchor = ShareAnchor()
    /// Share was tapped before the summary or the card was read.
    @State private var waiting = false
    @State private var error: String?

    init(
        store: ShareCardStore<Design>,
        source: String,
        content: CardContent?,
        readingSummary: Bool,
        summaryFailure: String?,
        readingNote: String,
        designKey: String,
        reload: @escaping () async -> Void,
        fetch: @escaping ShareCardStore<Design>.Fetch
    ) {
        self.store = store
        self.source = source
        self.content = content
        self.readingSummary = readingSummary
        self.summaryFailure = summaryFailure
        self.readingNote = readingNote
        self.reload = reload
        self.fetch = fetch
        _stored = AppStorage(wrappedValue: Design.preferred.rawValue, designKey)
    }

    var body: some View {
        NavigationStack {
            CardDesignPicker(
                selection: $selection,
                phase: { store.phase(key($0), body: content?.body) },
                load: load,
                preparing: waiting,
                note: note,
                share: share
            )
            .padding(.vertical, Tokens.Space.l)
            .background(ShareAnchorView(anchor: anchor))
            .navigationTitle("Share on X")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close", systemImage: "xmark") { dismiss() }
                }
            }
        }
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .onAppear { selection = Design.stored(stored) }
        // Once the summary is read, the picked card is read of it.
        .task(id: content?.body) { load(selection) }
        .onChange(of: ready) { _, ready in
            if ready, waiting { present() }
        }
        .onChange(of: failure) { _, failure in
            if waiting, let failure {
                waiting = false
                error = failure
            }
        }
        .onChange(of: reading) { _, reading in
            if !reading { settle() }
        }
    }

    private func key(_ design: Design) -> ShareCardStore<Design>.Key {
        ShareCardStore<Design>.Key(source: source, design: design)
    }

    private func load(_ design: Design) {
        guard let content else { return }
        Task { await store.load(key(design), body: content.body, fetch: fetch) }
    }

    /// The line over the button: an error, else what is still read.
    private var note: String? {
        if let error { return error }
        if content == nil, let summaryFailure { return summaryFailure }
        if waiting, content == nil { return readingNote }
        return nil
    }

    /// Whether the post can go: the summary and the picked card are read.
    private var ready: Bool {
        content != nil && store.phase(key(selection), body: content?.body).image != nil
    }

    /// Why the post cannot go, once reading the summary or card failed.
    private var failure: String? {
        switch store.phase(key(selection), body: content?.body) {
        case let .failed(reason), let .unavailable(reason): return reason
        default: return content == nil ? summaryFailure : nil
        }
    }

    /// Whether the summary or the picked card is still being read.
    private var reading: Bool {
        readingSummary || store.isLoading(key(selection))
    }

    /// Ends a wait once nothing is read any more: presents the sheet, or
    /// shows why it cannot open. A retry that fails as before changes
    /// neither `ready` nor `failure`, so this runs when the reads end.
    private func settle() {
        guard waiting, !reading else { return }
        if ready {
            present()
            return
        }
        waiting = false
        error = failure ?? "Could not prepare the card. Try again."
    }

    private func share() {
        error = nil
        stored = selection.rawValue
        if ready {
            present()
            return
        }
        waiting = true
        // Reads again whatever failed or is missing; anything under way
        // carries on. Each read flips `reading`, so `settle` presents the
        // sheet or says why not once the reads end, from the view as it is
        // then rather than as this tap saw it.
        if let body = content?.body {
            let picked = key(selection)
            Task { await store.load(picked, body: body, fetch: fetch) }
        } else if !readingSummary {
            Task { await reload() }
        }
    }

    private func present() {
        waiting = false
        guard let content, let image = store.phase(key(selection), body: content.body).image else { return }
        anchor.present(items: [ShareCardItem(image: image), content.text]) {
            dismiss()
        }
    }
}
