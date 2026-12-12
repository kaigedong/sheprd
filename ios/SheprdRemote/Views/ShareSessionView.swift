import SheprdRemoteCore
import SheprdRelay
import SwiftUI
import UIKit

/// Share this session, as the desktop's dialog offers it: a read-only link
/// to the chat, made by its own computer over its relay. The person picks
/// what guests see and for how long, sees exactly that before sharing, and
/// can stop any share of the chat.
struct ShareSessionView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var scenePhase
    let key: PaneKey

    @State private var choice = SessionShare.Choice()
    @State private var overview: SessionShare.Overview?
    @State private var overviewGeneration = 0
    @State private var overviewProblem: String?
    @State private var addingRelay = false
    @State private var addRelayProblem: String?
    @State private var preview: SessionShare.Preview?
    @State private var cardApproval: SessionShare.CardApproval?
    @State private var previewNonce = 0
    @State private var previewing = false
    @State private var created: SessionShare.Created?
    @State private var createdCardRequested: SessionShare.Card = .none
    @State private var creating = false
    @State private var stopping: Set<UUID> = []
    @State private var copied = false
    @State private var problem: String?
    @State private var previewProblem: String?

    /// The parts of the choice the preview depends on, plus a nonce to force a
    /// fresh preview after a single-use card token is consumed or expires.
    private var previewKey: [String] {
        [
            choice.mode.rawValue,
            choice.history.rawValue,
            "\(choice.includeTools)",
            choice.card.rawValue,
            "\(choice.lifetimeSecs)",
            "\(previewNonce)",
        ]
    }

    private var destinations: [String] {
        #if DEBUG
        if key == .sample { return overview?.availableRelays ?? [] }
        #endif
        return overview?.destinations(saved: model.savedRelays.relays, removed: model.savedRelays.removed) ?? []
    }

    private var relayReady: Bool {
        guard !addingRelay, let overview, let relay = overview.relay, destinations.contains(relay) else { return false }
        return choice.relayReady(in: overview)
    }

    private var savedOnly: RelayEndpoint? {
        guard let overview, overview.relays != nil, let relay = choice.relay,
              destinations.contains(relay), !overview.availableRelays.contains(relay) else { return nil }
        return RelayEndpoint(relay)
    }

    private var displayedLifetimes: [Int] { choice.lifetimes(in: overview) }

    /// Whether the settled preview came back without a card to publish, as
    /// from a computer that can't draw one: the link then goes without it.
    private var noCardOffered: Bool {
        guard !previewing, let preview else { return false }
        return (preview.card?.token ?? "").isEmpty
    }

    private var canCreate: Bool {
        let modeReady = choice.mode == .live
            || (!displayedLifetimes.isEmpty && !(preview?.entries.isEmpty ?? true))
        return relayReady && !creating && !previewing && modeReady
            && (choice.card == .none || cardApproval?.usableToken() != nil || noCardOffered)
    }

    private var displayedProblem: String? {
        problem ?? previewProblem
    }

    var body: some View {
        Form {
            if let created {
                createdSection(created)
            }
            if let overview, !overview.active.isEmpty {
                activeSection(overview.active)
            }
            Section {
                Label {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("View only")
                        Text("Guests can read permitted messages. No prompts, approvals, files, or terminals.")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                } icon: {
                    Image(systemName: "eye")
                }
            } header: { Text("Access") }

            Section {
                Picker("Share type", selection: $choice.mode) {
                    Text("Live").tag(SessionShare.Mode.live)
                    Text("Snapshot").tag(SessionShare.Mode.static)
                }
                .pickerStyle(.segmented)
                relayRow
                if let savedOnly, let computer = model.computers.first(where: { $0.device == key.device }) {
                    if addingRelay {
                        HStack { ProgressView(); Text("Adding relay to \(model.displayName(computer))…") }
                    } else {
                        Button("Add Relay to \(model.displayName(computer))") {
                            addRelay(savedOnly, to: computer)
                        }
                    }
                }
            } header: {
                Text("Share type")
            } footer: {
                if let overviewProblem {
                    Text(overviewProblem).foregroundStyle(.red)
                } else if overview != nil && destinations.isEmpty {
                    Text("Add an HTTPS relay in Settings → Relays to make a link.")
                } else if overview != nil, overview?.relays == nil, !relayReady || destinations.count > 1 {
                    Text("Update Sheprd on this computer to choose from your saved relays.")
                } else if savedOnly != nil {
                    if let addRelayProblem { Text(addRelayProblem).foregroundStyle(.red) }
                    Text("Adding this saved relay lets this computer listen there until you remove the relay in Settings.")
                } else if overview?.relays != nil, !destinations.contains(choice.relay ?? "") {
                    Text("Choose a relay for this link.")
                } else if !relayReady {
                    Text("Checking relay…")
                } else if choice.mode == .live {
                    Text("Streams live while this computer stays on.")
                } else if displayedLifetimes.isEmpty {
                    Text("This relay does not host static snapshots.")
                        .foregroundStyle(.red)
                } else {
                    Text("Encrypted snapshot stays on the relay after this computer goes offline.")
                }
            }

            Section {
                if choice.mode == .live {
                    Picker("Conversation history", selection: $choice.history) {
                        Text("From this point").tag(SessionShare.History.fromNow)
                        Text("Entire conversation").tag(SessionShare.History.all)
                    }
                    .pickerStyle(.segmented)
                }
                Toggle("Include tool text", isOn: $choice.includeTools)
            } header: {
                Text("Conversation history")
            } footer: {
                Text("File paths, diffs, images, and terminal handles always stay excluded.")
            }

            if !displayedLifetimes.isEmpty {
                Section {
                    Picker("Link expires in", selection: $choice.lifetimeSecs) {
                        ForEach(displayedLifetimes, id: \.self) { seconds in
                            Text(Self.lifetimeName(seconds)).tag(seconds)
                        }
                    }
                    .pickerStyle(.segmented)
                } header: {
                    Text("Link expires in")
                } footer: {
                    if choice.mode == .static, let maxSecs = overview?.staticShareMaxSecs, maxSecs > 0 {
                        Text("Up to \(Self.lifetimeName(maxSecs)) on this relay. You can delete the snapshot earlier at any time.")
                    } else {
                        Text("You can stop sharing earlier at any time.")
                    }
                }
            }

            cardSection()
            previewSection()

            Section {
                Button(action: create) {
                    HStack {
                        Spacer()
                        if creating {
                            ProgressView()
                            Text(choice.mode == .static ? "Uploading snapshot…" : "Creating link…")
                        } else {
                            Label(
                                choice.mode == .static ? "Create Static Snapshot" : "Create Invitation Link",
                                systemImage: "link"
                            )
                        }
                        Spacer()
                    }
                    .font(.headline)
                }
                .disabled(!canCreate)
            }

            if let displayedProblem {
                Section { Text(displayedProblem).font(.footnote).foregroundStyle(.red) }
            }
        }
        .navigationTitle("Share This Session")
        .navigationBarTitleDisplayMode(.inline)
        .refreshable {
            await refreshOverview(reportErrors: true)
            if preview == nil || (choice.card != .none && cardApproval?.usableToken() == nil) {
                refreshPreview()
            }
        }
        .task(id: scenePhase) {
            guard scenePhase == .active else { return }
            await refreshOverview(reportErrors: overview == nil)
            refreshCardIfExpired()
            #if DEBUG
            if key == .sample { return }
            #endif
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(5))
                if Task.isCancelled { break }
                await refreshOverview(reportErrors: false)
                refreshCardIfExpired()
            }
        }
        .onChange(of: choice.mode) { _, _ in choice.clampLifetime(in: overview) }
        .task(id: choice.relay) {
            guard let relay = choice.relay, relay != overview?.relay else { return }
            await refreshOverview(reportErrors: true)
        }
        .task(id: previewKey) { await loadPreview() }
    }

    // MARK: Sections

    @ViewBuilder
    private var relayRow: some View {
        let relays = destinations
        if let overview, !relays.isEmpty {
            let selected = choice.relay ?? overview.relay ?? ""
            let available = relays.contains(selected)
            let value = available ? relayName(selected) : "Choose…"
            let selectable = relays.count > 1 || !available
            let label = HStack(spacing: Tokens.Space.xs) {
                Text("Relay").fixedSize().foregroundStyle(Color.primary)
                Spacer(minLength: Tokens.Space.l)
                Text(value).lineLimit(1)
                if selectable {
                    Image(systemName: "chevron.up.chevron.down").font(.footnote)
                }
            }
            if selectable {
                Menu {
                    Picker("Relay", selection: Binding(get: { selected }, set: selectRelay)) {
                        if !available {
                            Text("Choose…").tag(selected).disabled(true)
                        }
                        ForEach(relays, id: \.self) { relay in
                            Text(relayName(relay)).tag(relay)
                                .disabled(overview.relays == nil && relay != overview.relay)
                        }
                    }
                    .pickerStyle(.inline)
                } label: {
                    label
                        .foregroundStyle(.tint)
                        .frame(minHeight: Tokens.Size.tapTargetIOS)
                        .contentShape(.rect)
                }
                .listRowInsets(.vertical, 0)
                .accessibilityIdentifier("share-relay")
                .disabled(creating || addingRelay)
            } else {
                label.foregroundStyle(.secondary)
            }
        }
    }

    private func createdSection(_ created: SessionShare.Created) -> some View {
        Section {
            Text(created.link)
                .font(.footnote.monospaced())
                .lineLimit(3)
                .truncationMode(.middle)
                .textSelection(.enabled)
            if !created.link.isEmpty {
                // Share the verbatim string rather than a `URL` so iOS/Messages
                // link presentation does not drop the `#fragment` secret or
                // normalize `/share/` to `/share`.
                ShareLink(item: created.link) {
                    Label("Share Link…", systemImage: "square.and.arrow.up")
                }
            }
            Button {
                UIPasteboard.general.string = created.link
                copied = true
            } label: {
                Label(copied ? "Copied" : "Copy Link", systemImage: copied ? "checkmark" : "doc.on.doc")
            }
            .sensoryFeedback(.success, trigger: copied)
        } header: {
            Text(created.share.mode == .static ? "Static snapshot link" : "One-time invitation link")
        } footer: {
            let suffix = created.share.mode == .static
                ? "Anyone with this link can view this encrypted snapshot on the relay until it expires."
                : "Anyone with this link can view this session until it expires."
            if createdCardRequested != .none, created.share.card == .none {
                Text("This link was created without a preview image. \(suffix)")
            } else {
                Text(suffix)
            }
        }
    }

    private func activeSection(_ shares: [SessionShare.Summary]) -> some View {
        Section {
            ForEach(shares) { share in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        if share.mode == .static {
                            Text("Static snapshot")
                        } else {
                            Text(share.viewers == 1 ? "1 watching" : "\(share.viewers) watching")
                        }
                        Text(relayName(share.relay)).font(.caption).foregroundStyle(.secondary)
                        Text(Self.describe(share)).font(.caption).foregroundStyle(.secondary)
                        if share.expires > Date() {
                            Text("Ends \(share.expires, style: .relative)").font(.caption).foregroundStyle(.secondary)
                        } else {
                            Text("Expiring…").font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    Spacer()
                    if stopping.contains(share.share) {
                        ProgressView()
                    } else {
                        Button(share.mode == .static ? "Delete" : "Stop", role: .destructive) { stop(share) }
                            .buttonStyle(.bordered)
                    }
                }
            }
        } header: {
            Text("Active shares for this chat")
        }
    }

    @ViewBuilder
    private func cardSection() -> some View {
        Section {
            Picker("Link preview", selection: $choice.card) {
                Text("Activity").tag(SessionShare.Card.activity)
                Text("Transcript").tag(SessionShare.Card.transcript)
            }
            .pickerStyle(.segmented)
            if choice.card != .none {
                if let image = preview?.card?.data.flatMap(UIImage.init(data:)) {
                    Image(uiImage: image)
                        .resizable()
                        .aspectRatio(contentMode: .fit)
                        .clipShape(.rect(cornerRadius: 10))
                        .accessibilityLabel("Link preview image")
                    if previewing {
                        HStack { ProgressView(); Text("Refreshing link preview…").foregroundStyle(.secondary) }
                    }
                } else if previewing {
                    HStack { ProgressView(); Text("Drawing the link preview…").foregroundStyle(.secondary) }
                } else if preview != nil {
                    Text("This computer can't draw link previews yet.").foregroundStyle(.secondary)
                }
            }
        } header: {
            Text("Link preview")
        } footer: {
            if choice.card != .none {
                Text("Shown wherever the link is posted. Anyone with the link can see this image, and sites like X keep a copy.")
            }
        }
    }

    @ViewBuilder
    private func previewSection() -> some View {
        Section {
            if let preview {
                if preview.entries.isEmpty {
                    Text(choice.mode == .live && choice.history == .fromNow
                         ? "No prior messages will be shared. Guests only see messages sent after the link is created."
                         : "No shareable messages yet.")
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(Array(preview.entries.enumerated()), id: \.offset) { _, entry in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(Self.roleName(entry.role)).font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                            Text(entry.text).font(.subheadline).lineLimit(4)
                        }
                    }
                }
            } else if previewing {
                HStack { ProgressView(); Text("Loading guest preview…").foregroundStyle(.secondary) }
            }
        } header: {
            if let preview {
                Text(preview.totalEntries == 1 ? "1 message visible to guests" : "\(preview.totalEntries) messages visible to guests")
            } else {
                Text("Guest preview")
            }
        } footer: {
            Text("Selected text is shared as written and is not automatically redacted.")
        }
    }

    // MARK: Actions

    private func selectRelay(_ relay: String) {
        guard !creating, !addingRelay, overview?.relays != nil, choice.relay != relay else { return }
        choice.relay = relay
        addRelayProblem = nil
        overviewProblem = nil
        problem = nil
        overviewGeneration += 1
    }

    private func addRelay(_ relay: RelayEndpoint, to computer: Computer) {
        guard !addingRelay, !creating, savedOnly == relay else { return }
        addingRelay = true
        addRelayProblem = nil
        Task {
            defer { addingRelay = false }
            do {
                try await model.privateRelays.addForSharing(relay, on: computer)
                await refreshOverview(reportErrors: true)
                if savedOnly == relay {
                    addRelayProblem = model.privateRelays.failure(for: computer)
                        ?? "Waiting for this computer to confirm the relay. Pull to refresh."
                }
            } catch PrivateRelayTokens.Refusal.full {
                addRelayProblem = "Remove a relay in Settings before adding another."
            } catch {
                addRelayProblem = error.localizedDescription
            }
        }
    }

    private func loadOverview() async throws -> SessionShare.Overview {
        #if DEBUG
        if key == .sample { return .sample(relay: choice.relay) }
        #endif
        return try await model.fleet.shareOverview(key, relay: choice.relay)
    }

    private func refreshOverview(reportErrors: Bool) async {
        overviewGeneration += 1
        let generation = overviewGeneration
        do {
            let loaded = try await loadOverview()
            guard generation == overviewGeneration, !Task.isCancelled else { return }
            overviewProblem = nil
            choice.updateRelay(from: loaded)
            overview = loaded
            choice.clampLifetime(in: overview)
            if !creating, let current = created,
               !loaded.active.contains(where: { $0.share == current.share.share }) {
                created = nil
            }
            if reportErrors { problem = nil }
        } catch {
            guard generation == overviewGeneration, !Task.isCancelled else { return }
            if reportErrors || !relayReady { overviewProblem = error.localizedDescription }
        }
    }

    private func refreshCardIfExpired() {
        guard choice.card != .none, !creating, !previewing,
              let approval = cardApproval, approval.usableToken() == nil else {
            return
        }
        refreshPreview()
    }

    private func refreshPreview() {
        cardApproval = nil
        previewNonce += 1
    }

    private func loadPreview() async {
        #if DEBUG
        if key == .sample {
            preview = .sample(choice)
            cardApproval = choice.card == .none
                ? nil
                : SessionShare.CardApproval(token: "sample", fetchedAt: .now)
            previewProblem = nil
            previewing = false
            return
        }
        #endif
        previewing = true
        cardApproval = nil
        // Waits for the picks to settle before asking the computer.
        try? await Task.sleep(for: .milliseconds(150))
        if Task.isCancelled { return }
        do {
            var asked = choice
            asked.cardToken = nil
            let answer = try await model.fleet.sharePreview(key, choice: asked)
            if Task.isCancelled { return }
            preview = answer
            cardApproval = answer.card?.token.flatMap { token in
                token.isEmpty ? nil : SessionShare.CardApproval(token: token, fetchedAt: .now)
            }
            previewProblem = nil
        } catch {
            if Task.isCancelled { return }
            preview = nil
            cardApproval = nil
            previewProblem = error.localizedDescription
        }
        previewing = false
    }

    private func create() {
        guard relayReady, !creating else { return }
        let requestedCard = choice.card
        let cardToken: String?
        var asked = choice
        if requestedCard != .none, noCardOffered {
            // The computer drew no card, so the link goes without one.
            asked.card = .none
            cardToken = nil
        } else if requestedCard != .none {
            guard let token = cardApproval?.usableToken() else {
                // Token aged past its lifetime before the tap; fetch a fresh preview first.
                refreshPreview()
                return
            }
            cardApproval?.consumed = true
            cardToken = token
        } else {
            cardToken = nil
        }
        creating = true
        copied = false
        problem = nil
        asked.cardToken = cardToken
        Task {
            do {
                created = try await model.fleet.createShare(key, choice: asked)
                createdCardRequested = requestedCard
                problem = nil
                await refreshOverview(reportErrors: false)
            } catch {
                problem = error.localizedDescription
            }
            creating = false
            // The daemon consumes each card token once; refresh the preview so a
            // second link with the same choices gets a fresh approved image.
            if cardToken != nil, choice.card == requestedCard, cardApproval?.consumed == true {
                refreshPreview()
            }
        }
    }

    private func stop(_ share: SessionShare.Summary) {
        guard !stopping.contains(share.share) else { return }
        stopping.insert(share.share)
        problem = nil
        Task {
            do {
                try await model.fleet.stopShare(share.share, on: key.device)
                if created?.share.share == share.share { created = nil }
                await refreshOverview(reportErrors: false)
            } catch {
                problem = error.localizedDescription
            }
            stopping.remove(share.share)
        }
    }

    // MARK: Names

    private func relayName(_ relay: String) -> String {
        let address = String(relay.trimmingPrefix("https://"))
        guard let endpoint = RelayEndpoint(relay),
              let name = model.savedRelayLabel(for: endpoint)?.name, !name.isEmpty else { return address }
        return "\(name) · \(address)"
    }

    static func lifetimeName(_ seconds: Int) -> String {
        if seconds >= 86_400 && seconds % 86_400 == 0 {
            let days = seconds / 86_400
            return days == 1 ? "1 day" : "\(days) days"
        }
        return seconds < 3600 ? "\(seconds / 60) min" : (seconds == 3600 ? "1 hour" : "\(seconds / 3600) hours")
    }

    static func roleName(_ role: SessionShare.PreviewEntry.Role) -> String {
        switch role {
        case .user: "You"
        case .agent: "Agent"
        case .tool: "Tool"
        }
    }

    static func describe(_ share: SessionShare.Summary) -> String {
        let tools = share.includeTools ? "Tool text" : "No tool text"
        if share.mode == .static {
            return "Snapshot · \(tools)"
        }
        let history = share.history == .all ? "Entire conversation" : "From this point"
        return "\(history) · \(tools)"
    }
}

#if DEBUG
private extension SessionShare.Overview {
    /// One share three people are reading, for the sample chat.
    static func sample(relay: String?) -> Self {
        let live = "https://live.example.org/teams/engineering/remote-session-sharing"
        let snapshots = "https://relay.sheprd.org"
        let selected = relay ?? live
        let now = UInt64(Date().timeIntervalSince1970 * 1000)
        return Self(relay: selected, relays: [live, snapshots],
                    staticShareMaxSecs: selected == snapshots ? 3600 : nil, active: [
            SessionShare.Summary(share: UUID(), pane: "sample", history: .fromNow, includeTools: false,
                                 createdMs: now - 600_000, expiresMs: now + 3_000_000,
                                 relay: "https://relay.sheprd.org", card: .none, viewers: 3),
        ])
    }
}

private extension SessionShare.Preview {
    static func sample(_ choice: SessionShare.Choice) -> Self? {
        let json = choice.mode == .live && choice.history == .fromNow
            ? #"{"entries": [], "truncated": false, "total_entries": 0}"#
            : #"{"entries": [{"role": "user", "text": "Fix the flaky login test"}, {"role": "agent", "text": "The test races the session cookie. I made it wait for the redirect, and it passes 50 runs in a row."}], "truncated": false, "total_entries": 2}"#
        return try? JSONDecoder().decode(Self.self, from: Data(json.utf8))
    }
}
#endif
