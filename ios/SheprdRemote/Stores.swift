import Foundation
import SheprdRemoteCore
import SheprdTerminal
import Observation

/// Which computer and pane a view is about.
struct PaneKey: Codable, Hashable, Sendable {
    let device: String
    let pane: String
}

/// One open chat: its transcript as the reducer keeps it, starting from
/// the cache and following the live socket.
@MainActor
@Observable
final class ChatStore {
    let key: PaneKey
    /// One line of the unsent composer, never included in a review prompt.
    var draftPreview = ""
    private(set) var transcript: Transcript?
    private(set) var history = ChatHistory()

    var displayedTranscript: Transcript? {
        guard var live = transcript, !history.entries.isEmpty else { return transcript }
        live.entries = history.entries + live.entries
        return live
    }

    private(set) var cursor: Cursor?
    private(set) var connected = false
    /// The transcript came from the cache and nothing newer arrived yet.
    private(set) var stale = true
    /// Set when a change did not fit; the fleet fetches a snapshot.
    private(set) var diverged = false
    var resumeCursor: Cursor? { diverged ? nil : cursor }
    /// Prompts this phone sent that the transcript does not show yet.
    private(set) var outgoing: [Outgoing] = []
    /// Why the computer would not show the chat, while nothing came.
    var problem: String?
    /// Question carried in a tapped push notification, shown at once until
    /// the computer sends a fresh transcript or refuses the chat.
    private var pushed = PushedQuestion()
    var pushedQuestion: Permission? { pushed.pending }
    /// Bumped each time a push wants to show or re-open a question.
    var pushedQuestionGeneration: Int { pushed.generation }
    /// Which question `pushedQuestionGeneration` asks to un-dismiss.
    var reopenedQuestion: PermissionId? { pushed.reopened }
    /// The message effects of this chat: a transcript from the cache or a
    /// snapshot only notes them, and live changes play the new ones.
    let effects = ChatEffectsModel()
    /// The Luau components its messages show.
    @ObservationIgnored let components = ChatComponents()
    /// Caches flattened `LazyVStack` rows and parsed agent replies across
    /// scroll and filter updates.
    @ObservationIgnored let rowCache = ChatRowCache()

    init(key: PaneKey, cached: Cache.CachedChat?) {
        self.key = key
        transcript = cached?.transcript
        cursor = cached?.cursor
        pushed = PushedQuestion(cursor: cached?.cursor)
        if let transcript { effects.history(transcript, epoch: cursor?.epoch, mark: cached?.effects) }
    }

    /// A chat no computer sends, current as it is: the demo's chats and
    /// the simulator loop's `-sampleChat YES`.
    init(key: PaneKey, sample: Transcript) {
        self.key = key
        transcript = sample
        connected = true
        stale = false
        effects.onScreen = true
        effects.history(sample)
        #if DEBUG
        // `-demoChurn YES`: the chat changes every 0.3 s, as one streaming
        // does (`MenuScrollTests`), until it is closed.
        guard UserDefaults.standard.bool(forKey: "demoChurn") else { return }
        Task { [weak self] in
            while true {
                try? await Task.sleep(for: .milliseconds(300))
                guard let self else { return }
                let clients: UInt32 = transcript?.clients == 0 ? 1 : 0
                transcript?.clients = clients
            }
        }
        #endif
    }

    func loadHistory(using fleet: Fleet, reveal: @escaping () -> Void) {
        guard let transcript, let epoch = cursor?.epoch,
              let request = history.begin(transcript, epoch: epoch) else { return }
        Task { [key] in
            do {
                let page: ChatHistory.Page = try await fleet.call(key.device) { client, token in
                    let path = "/api/v2/chat/\(RemoteClient.segment(key.pane))/history"
                    return try await client.send(
                        "GET", path + "?epoch=\(request.epoch.uuidString)&before=\(request.before.value)",
                        bearer: token, timeout: 30
                    )
                }
                if history.receive(page, for: request) { reveal() }
            } catch RemoteError.status(404, _) {
                history.fail(request, message: "Update Sheprd on the computer to load older messages.")
            } catch {
                history.fail(request, message: error.localizedDescription)
            }
        }
    }

    /// A screen shows the chat, or stopped showing it. Shown, the effects
    /// of a reply that came while it was not play now.
    func shown(_ onScreen: Bool) {
        if !onScreen { history = ChatHistory() }
        effects.onScreen = onScreen
        if let transcript { effects.catchUp(transcript) }
    }

    /// Marks the transcript stale after its link drops or the app backgrounds.
    func markStale() {
        problem = nil
        stale = true
    }

    /// Shows `permission` from a tapped notification until fresh live data arrives,
    /// without resurrecting a question already answered on a live chat.
    @discardableResult
    func seedQuestion(_ permission: Permission, live: Bool) -> PushedQuestion.SeedOutcome {
        pushed.seed(permission, live: live, transcript: transcript)
    }

    func clearPushedQuestion() {
        pushed.clear()
    }

    func apply(_ event: LiveEvent) {
        switch event {
        case let .chatSnapshot(snapshot):
            problem = nil
            let previous = transcript
            history.update(from: previous, epoch: cursor?.epoch, to: snapshot.transcript, epoch: snapshot.cursor?.epoch)
            transcript = snapshot.transcript
            effects.history(snapshot.transcript, epoch: snapshot.cursor?.epoch, mark: effects.ledger.mark)
            effects.catchUp(snapshot.transcript)
            cursor = snapshot.cursor
            connected = snapshot.connected
            stale = false
            diverged = false
            pushed.applySnapshot(previous: previous, snapshot: snapshot.transcript, cursor: snapshot.cursor)
        case let .chatResumed(_, cursor, connected):
            // A late acknowledgement for a previous subscription cannot
            // make a different (or absent) transcript safe to send against.
            guard transcript != nil, self.cursor == cursor, !diverged else {
                stale = true
                diverged = true
                return
            }
            problem = nil
            self.connected = connected
            stale = false
            pushed.applyResumed(cursor: cursor)
        case let .chatChanges(_, changes):
            // After a change that did not fit, wait for the snapshot.
            guard !diverged, var current = transcript else { return }
            let previousEpoch = cursor?.epoch
            for item in changes {
                do {
                    try current.apply(item.change)
                } catch {
                    stale = true
                    diverged = true
                    return
                }
            }
            if let last = changes.last { cursor = last.cursor }
            if previousEpoch != cursor?.epoch || transcript?.entries.first?.id != current.entries.first?.id {
                history.update(from: transcript, epoch: previousEpoch, to: current, epoch: cursor?.epoch)
            }
            transcript = current
            pushed.applyChanges(changes)
            effects.live(current, changed: changes.compactMap(\.change.entry))
        case let .chatConnection(_, connected):
            self.connected = connected
        default:
            break
        }
        settle()
    }

    /// Shows a prompt at once, before the daemon has it, with the uploads
    /// of the pictures it carries.
    func sending(_ text: String, uploads: [UploadProgress]) -> Outgoing.ID {
        let prompt = Outgoing(
            text: text.trimmingCharacters(in: .whitespacesAndNewlines),
            uploads: uploads,
            after: transcript?.entries.last?.id
        )
        outgoing.append(prompt)
        return prompt.id
    }

    /// Its pictures are on the computer; the prompt itself is on its way.
    func uploaded(_ id: Outgoing.ID) {
        guard let index = outgoing.firstIndex(where: { $0.id == id }) else { return }
        outgoing[index].stage = .toComputer
    }

    /// A refused prompt goes back to the composer, so it leaves here. An
    /// accepted one waits for its echo, but not forever: a turn whose
    /// text the agent rewrote would never match.
    func sent(_ id: Outgoing.ID, failed: Bool) {
        guard !failed else {
            outgoing.removeAll { $0.id == id }
            return
        }
        if let index = outgoing.firstIndex(where: { $0.id == id }) { outgoing[index].stage = .toAgent }
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(30))
            self?.outgoing.removeAll { $0.id == id }
        }
    }

    /// Drops the prompts the transcript now shows, as a turn or queued.
    private func settle() {
        guard !outgoing.isEmpty, let transcript else { return }
        outgoing.removeAll { $0.echoed(in: transcript) }
    }
}

/// How much of one picture's upload has been sent.
@MainActor
@Observable
final class UploadProgress {
    var fraction = 0.0
}

/// A prompt sent from this phone, shown until the transcript echoes it.
struct Outgoing: Identifiable, Equatable {
    enum Stage: Equatable {
        /// Its pictures are uploading.
        case uploading
        /// The prompt is on its way to the computer.
        case toComputer
        /// The computer took it; the agent's chat has not shown it yet.
        case toAgent
    }

    let id = UUID()
    let text: String
    let uploads: [UploadProgress]
    /// The transcript's last entry when it was sent; the echo follows it.
    let after: EntryId?
    var stage: Stage

    init(text: String, uploads: [UploadProgress], after: EntryId?) {
        self.text = text
        self.uploads = uploads
        self.after = after
        stage = uploads.isEmpty ? .toComputer : .uploading
    }

    static func == (lhs: Outgoing, rhs: Outgoing) -> Bool {
        lhs.id == rhs.id && lhs.stage == rhs.stage
    }

    /// How far along the whole send is: uploads fill most of the bar, the
    /// computer and the agent each the rest.
    @MainActor
    var progress: Double {
        switch stage {
        case .uploading:
            let sent = uploads.map(\.fraction).reduce(0, +) / Double(max(uploads.count, 1))
            return 0.8 * sent
        case .toComputer: return uploads.isEmpty ? 0.3 : 0.85
        case .toAgent: return 0.95
        }
    }

    func echoed(in transcript: Transcript) -> Bool {
        if transcript.queued.contains(where: { $0.text.trimmingCharacters(in: .whitespacesAndNewlines) == text }) {
            return true
        }
        let entries = transcript.entries
        // A trimmed transcript may have dropped `after`; then look at all.
        let start = after.flatMap { id in entries.firstIndex { $0.id == id }.map { $0 + 1 } } ?? 0
        return entries[start...].contains { entry in
            // Attached files follow the text as extra lines.
            guard case let .user(said, _) = entry.kind else { return false }
            return said.trimmingCharacters(in: .whitespacesAndNewlines).hasPrefix(text)
        }
    }
}

/// One open terminal pane's screen.
@MainActor
@Observable
final class TermStore {
    let key: PaneKey
    private(set) var screen: TermScreen?
    /// Why the computer cannot show it, until a screen comes.
    var problem: String?
    /// When this phone last asked for it, which times the wait for a screen.
    @ObservationIgnored private(set) var asked = ContinuousClock.now
    /// The size the terminal was asked to take on this screen.
    @ObservationIgnored var size: TermSize?

    init(key: PaneKey) { self.key = key }

    func apply(_ screen: TermScreen) {
        self.screen = screen
        problem = nil
    }

    /// Asked again: the wait starts over.
    func askedAgain() {
        problem = nil
        asked = .now
    }
}

/// The computers collapsed in the Workspaces tab and the sections
/// collapsed on Home, kept on this phone and shared by its windows.
@MainActor
@Observable
final class CollapsedStore {
    private static let key = "collapsedComputers"

    private static let homeKey = "collapsedHomeSections"

    var computers: CollapsedComputers {
        didSet { UserDefaults.standard.set(computers.devices.sorted(), forKey: Self.key) }
    }

    /// Home's sections fold as computers do, by `ChatList.key(_:sort:)`.
    var home: CollapsedComputers {
        didSet { UserDefaults.standard.set(home.devices.sorted(), forKey: Self.homeKey) }
    }

    init() {
        computers = CollapsedComputers(UserDefaults.standard.stringArray(forKey: Self.key) ?? [])
        home = CollapsedComputers(UserDefaults.standard.stringArray(forKey: Self.homeKey) ?? [])
    }
}

/// The terminal key rows' buttons, kept on this phone.
@MainActor
@Observable
final class TermKeyStore {
    private static let key = "terminalKeys"

    private static let symbolsKey = "terminalKeySymbols"

    var layout: TermKeyLayout {
        didSet {
            guard let data = try? TermKeyLayout.save(layout) else { return }
            UserDefaults.standard.set(data, forKey: Self.key)
        }
    }

    /// Keys written as words show symbols: esc ⎋, ctrl ⌃, alt ⌥, shift ⇧.
    var symbols: Bool {
        didSet { UserDefaults.standard.set(symbols, forKey: Self.symbolsKey) }
    }

    init() {
        layout = TermKeyLayout.load(UserDefaults.standard.data(forKey: Self.key))
        symbols = UserDefaults.standard.bool(forKey: Self.symbolsKey)
    }
}

/// The tag and computer Home, the iPad sidebar, and Workspaces show agents
/// and workspaces of (`AgentFilterMenu`, `TagFilterMenu`), kept on this
/// phone and shared by its windows. Read them through `ComputerTags.active`
/// or `shown`: the tag may have left every computer since, and the computer
/// been forgotten.
@MainActor
@Observable
final class TagFilterStore {
    private static let key = "computerTagFilter"
    private static let deviceKey = "computerDeviceFilter"

    var tag: String? {
        didSet { UserDefaults.standard.set(tag, forKey: Self.key) }
    }

    var device: String? {
        didSet { UserDefaults.standard.set(device, forKey: Self.deviceKey) }
    }

    init() {
        tag = UserDefaults.standard.string(forKey: Self.key)
        device = UserDefaults.standard.string(forKey: Self.deviceKey)
    }

    /// Filters by `tag`, dropping a chosen computer that lacks it.
    func choose(tag: String?, among computers: [Computer]) {
        self.tag = tag
        if ComputerTags.active(device: device, tag: tag, among: computers) == nil { device = nil }
    }

    /// The devices the filter leaves among `computers`.
    func shown(among computers: [Computer]) -> Set<String> {
        ComputerTags.shown(tag: tag, device: device, among: computers)
    }
}

/// The composer's text shortcuts: one list this phone shares with every
/// paired computer, and through them with Sheprd on the desktop
/// (`ShortcutSync`). Saved here too, so it works offline and beside
/// computers too old to keep shortcuts.
@MainActor
@Observable
final class ShortcutStore {
    private static let key = "sharedTextShortcuts"
    /// Where the list was saved before it synced, with no edit time. Left in
    /// place, so an earlier build still finds its list.
    private static let legacyKey = "textShortcuts"

    private(set) var shortcuts: [TextShortcut]
    private(set) var sort: ShortcutSort
    @ObservationIgnored private var sync: ShortcutSync
    /// Fetches from and offers to the computers; the app model sets it.
    @ObservationIgnored var perform: (([ShortcutSync.Action]) -> Void)?

    init() {
        let defaults = UserDefaults.standard
        let (saved, migrated) = TextShortcuts.load(
            defaults.data(forKey: Self.key), legacy: defaults.data(forKey: Self.legacyKey), now: Self.nowMs
        )
        sync = ShortcutSync(local: saved)
        shortcuts = saved.shortcuts
        sort = saved.sort
        if migrated { persist() }
    }

    /// No more fit: computers keep at most `TextShortcuts.maxCount`,
    /// reserved entries included.
    var isFull: Bool { shortcuts.count >= TextShortcuts.maxCount }

    /// The shortcuts the composer and the shortcut settings show: all but
    /// reserved entries such as the issue prompt template.
    var visible: [TextShortcut] { TextShortcuts.visible(shortcuts) }

    /// The shortcuts the composer offers, and a suggested next message
    /// (`::next shortcut:ID`) may name: the visible ones worth sending.
    var offered: [TextShortcut] { visible.filter(\.isUsable) }

    /// What a prompt tells the agent of the shortcuts it may suggest.
    var hints: [ShortcutHint] { ShortcutHint.hints(for: offered) }

    /// The issue prompt template the person set, or `nil` for the default.
    var customIssuePrompt: String? { TextShortcuts.customIssuePrompt(in: shortcuts) }

    /// The issue prompt template in use.
    var issuePromptTemplate: String { TextShortcuts.issuePromptTemplate(in: shortcuts) }

    /// An issue prompt the person changed but that could not be saved yet,
    /// such as while every shortcut place is taken. Kept in memory only, so
    /// leaving and reopening its settings page does not lose it.
    var unsavedIssuePrompt: String?

    /// Whether saving `template` needs a shortcut place none is free for: a
    /// custom template takes one, the default (or blank) none.
    func issuePromptNeedsPlace(_ template: String) -> Bool {
        let text = template.trimmingCharacters(in: .whitespacesAndNewlines)
        return customIssuePrompt == nil && isFull
            && !text.isEmpty && text != IssuePrompt.defaultTemplate
    }

    /// Sets the issue prompt template, synced like any edit; `nil` (or the
    /// default text) goes back to the default.
    func setIssuePrompt(_ template: String?) {
        edit(TextShortcuts.settingIssuePrompt(template, in: shortcuts))
    }

    /// Adds the shortcut, or replaces the one with its id (keeping its use
    /// count).
    func save(_ shortcut: TextShortcut) {
        guard !shortcut.isReserved else { return }
        var edited = shortcuts
        if let index = edited.firstIndex(where: { $0.id == shortcut.id }) {
            var updated = shortcut
            updated.uses = max(edited[index].uses, shortcut.uses)
            edited[index] = updated
        } else {
            edited.append(shortcut)
        }
        edit(edited)
    }

    /// Switches how shortcuts are ordered below pinned items.
    func setSort(_ next: ShortcutSort) {
        run { $0.edit(shortcuts, sort: next, now: Self.nowMs) }
    }

    /// Records that the shortcut with `id` was used, raising its count and
    /// (under `.mostUsed`) moving it ahead of shortcuts in the same pin group
    /// used no more often.
    func recordUse(_ id: String) {
        guard let edited = TextShortcuts.recordingUse(of: id, in: shortcuts, sort: sort) else { return }
        edit(edited)
    }

    /// Pins or unpins the shortcut with `id`, keeping pinned shortcuts at the
    /// top whatever the sort order.
    func togglePin(_ id: String) {
        guard let edited = TextShortcuts.togglingPin(of: id, in: shortcuts, sort: sort) else { return }
        edit(edited)
    }

    /// Deletes at `offsets` among the visible pinned or unpinned shortcuts,
    /// as the settings list shows them; reserved entries stay.
    func delete(pinned: Bool, at offsets: IndexSet) {
        var pinnedItems = visible.filter(\.pinned)
        var unpinnedItems = visible.filter { !$0.pinned }
        if pinned {
            pinnedItems.remove(atOffsets: offsets)
        } else {
            unpinnedItems.remove(atOffsets: offsets)
        }
        edit(TextShortcuts.keepingReserved(pinnedItems + unpinnedItems, from: shortcuts))
    }

    /// Moves among the visible pinned or unpinned shortcuts, as the
    /// settings list shows them; reserved entries stay.
    func move(pinned: Bool, from offsets: IndexSet, to destination: Int) {
        var pinnedItems = visible.filter(\.pinned)
        var unpinnedItems = visible.filter { !$0.pinned }
        if pinned {
            pinnedItems.move(fromOffsets: offsets, toOffset: destination)
        } else {
            unpinnedItems.move(fromOffsets: offsets, toOffset: destination)
        }
        edit(TextShortcuts.keepingReserved(pinnedItems + unpinnedItems, from: shortcuts))
    }

    /// A computer's home reported when its copy was edited.
    func reported(_ updatedMs: UInt64?, by device: String) {
        run { $0.home(updatedMs, from: device, now: Self.nowMs) }
    }

    /// A computer's copy, as fetched, or as it stood after `offered`.
    func received(_ copy: TextShortcuts, offered: TextShortcuts?, from device: String) {
        let now = Self.nowMs
        run { sync in
            guard let offered else { return sync.fetched(copy, from: device, now: now) }
            return sync.answered(copy, offered: offered, by: device, now: now)
        }
    }

    func fetchFailed(_ device: String) {
        run { $0.fetchFailed(device) }
    }

    func offline(_ device: String) {
        sync.offline(device)
    }

    private func edit(_ edited: [TextShortcut]) {
        run { $0.edit(edited, now: Self.nowMs) }
    }

    /// Runs one step of the sync, keeps the list it leaves, and does what
    /// the computers need.
    private func run(_ step: (inout ShortcutSync) -> [ShortcutSync.Action]) {
        let before = sync.local
        let actions = step(&sync)
        if sync.local != before {
            if shortcuts != sync.local.shortcuts { shortcuts = sync.local.shortcuts }
            if sort != sync.local.sort { sort = sync.local.sort }
            persist()
        }
        if !actions.isEmpty { perform?(actions) }
    }

    private func persist() {
        guard let data = try? sync.local.save() else { return }
        UserDefaults.standard.set(data, forKey: Self.key)
    }

    private static var nowMs: UInt64 { UInt64(Date.now.timeIntervalSince1970 * 1000) }
}
