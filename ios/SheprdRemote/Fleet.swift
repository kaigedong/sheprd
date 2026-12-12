import Foundation
import SheprdRemoteCore
import SheprdRelay
import Observation
import os
import WidgetKit

private let log = Logger(subsystem: "so.pen.herdr.remote", category: "fleet")

/// Every paired computer's link and what it last showed. Launch draws the
/// cached homes at once, marked stale until each link brings a fresh one.
@MainActor
@Observable
final class Fleet {
    struct Machine: Identifiable {
        var computer: Computer
        var status: LinkStatus = .connecting
        /// Changes even when a reconnect reaches the same address.
        var connectionID: UUID?
        var lastKnownStatus: LinkStatus?
        var home: Home?
        /// `home` came from the cache and the link has not refreshed it.
        var stale = true
        /// When the computer last sent `home`.
        var updated: Date?
        /// When `updated` was last persisted to `last-seen.json`.
        var lastSeenSaved: Date?
        /// When this phone saw its chats answer, for a computer that does
        /// not date them itself.
        var answers = AnswerTimes()
        /// `home` came over the link now up, so the next one shows what
        /// changed in between as it happened.
        var watching = false
        var id: String { computer.device }
        var presentedStatus: LinkStatus { status.presented(lastKnown: lastKnownStatus) }
        /// The computer answered and runs a Sheprd too old for this app. A
        /// cached `home` may predate an update, so only a fresh one counts.
        var needsUpdate: Bool { !stale && home?.needsUpdate == true }
    }

    private(set) var machines: [Machine] = [] {
        didSet { signals.update(from: machines) }
    }
    /// Low-frequency, value-deduplicated signals derived from `machines`
    /// so root/toolbar SwiftUI views never invalidate on routine status ticks.
    @ObservationIgnored let signals = FleetSignals()
    /// How each computer's addresses fared in its link's latest race, apart
    /// from `machines` so a retry redraws only the computer's page.
    private(set) var attempts: [String: AddressAttempts] = [:]
    /// Each computer's latest link events, for an agent's `sheprd phone links`.
    @ObservationIgnored private(set) var linkLogs: [String: LinkLog] = [:]
    /// The demo's computers are shown (`DemoFleet`), as none is paired.
    private(set) var demo = false
    private var drafts = DraftMarks<PaneKey>()
    var pendingFavorites = PendingFavorites<PaneKey>()
    @ObservationIgnored var favoriteWaiters: [PaneKey: [(UInt64, CheckedContinuation<Void, Error>)]] = [:]
    private var links: [String: ComputerLink] = [:]
    private var readers: [String: Task<Void, Never>] = [:]
    private var chats: [PaneKey: ChatStore] = [:]
    /// Questions from tapped notifications for chats not yet opened.
    @ObservationIgnored private var seededQuestions: [PaneKey: Permission] = [:]
    private var terms: [PaneKey: TermStore] = [:]
    /// How many views show each chat or terminal: iPad windows can show
    /// the same one, and only the last to close stops watching it.
    @ObservationIgnored private var chatViewers: [PaneKey: Int] = [:]
    @ObservationIgnored private var termViewers: [PaneKey: Int] = [:]
    /// The screens showing each chat or terminal in a window in front:
    /// one left open in a background iPad window does not count.
    @ObservationIgnored private var reading: [PaneKey: Set<UUID>] = [:]
    /// Chats followed with no screen showing them, so they open current.
    @ObservationIgnored private var warmth = WarmChats<PaneKey>()
    /// The chats followed with no screen showing them, so the computer
    /// neither marks their answers seen nor keeps a screen's view waiting.
    @ObservationIgnored private var background: Set<PaneKey> = []
    /// One client per computer, kept while its address and CA stay.
    @ObservationIgnored private var clients: [String: RemoteClient] = [:]
    /// Each computer's relay proxy while its link runs (`RelayProxy`).
    @ObservationIgnored private var proxies: [String: RelayProxy] = [:]
    /// Each running proxy's origin, raced after the computer's own
    /// addresses, so a direct path wins when there is one.
    @ObservationIgnored private var relayOrigins: [String: String] = [:]
    /// The relays typed in Settings, dialed for every computer after the
    /// ones it named, and those removed there, dialed for none. Relays another computer named are not
    /// dialed: that would show this computer's route to a relay the user never chose for it. A change
    /// restarts the running proxies, which open their sessions with the list they started with.
    @ObservationIgnored var savedRelays = RelayDialing() {
        didSet {
            guard savedRelays != oldValue else { return }
            for device in Array(proxies.keys) {
                stopRelay(device)
                if let computer = machines.first(where: { $0.id == device })?.computer { startRelay(computer) }
            }
        }
    }
    /// Computers whose relay keys are being checked or sent.
    @ObservationIgnored private var enrolling: Set<String> = []
    /// Gets relay keys to computers out of reach through ones online.
    @ObservationIgnored private var carrier: RelayCarrier?
    /// When each computer was last asked about its relays, so one that
    /// starts listening on a relay while this phone stays connected, such
    /// as one Sheprd on another computer shared, is learned within minutes.
    @ObservationIgnored private var relayAsked: [String: Date] = [:]
    private static let relayRecheck: TimeInterval = 600
    /// A computer's relay record changed, or it stopped listening on
    /// relays (nil): the app keeps it with the computer.
    var onRelay: ((String, RelayRecord?) -> Void)?
    /// Calls that got no answer, or a late one, for the computer's log.
    @ObservationIgnored private var unreported: [String: UnreportedFailures] = [:]
    /// Addresses named in a report, which the daemon cuts at 600 characters.
    private static let failuresReported = 6
    /// Computers a report is on its way to, so only one task sends them.
    @ObservationIgnored private var reporting: Set<String> = []
    /// A call that takes this long, though it got its answer, is reported.
    private static let slowCall: Duration = .seconds(5)
    /// Commands sent to chats that have not come back yet.
    let pending = PendingCommands()
    private var active = false
    let sessions: Sessions
    let cache: Cache

    init(sessions: Sessions, cache: Cache = .shared) {
        self.sessions = sessions
        self.cache = cache
        carrier = RelayCarrier(
            carry: { [weak self] near, request in
                guard let self else { throw CancellationError() }
                return try await self.call(near) { client, token in try await client.carryRelay(request, bearer: token) }
            },
            onRelay: { [weak self] device, record in
                // A record the phone made since, sending keys directly, wins.
                guard let self, machines.first(where: { $0.id == device })?.computer.relay == nil else { return }
                onRelay?(device, record)
            }
        )
    }

    /// Follows `computers`: new ones get a link, forgotten ones lose theirs.
    func sync(_ computers: [Computer]) {
        // The demo stands in for paired computers until there is one.
        if demo {
            guard !computers.isEmpty else { return }
            endDemo()
        }
        let wanted = Set(computers.map(\.device))
        for machine in machines where !wanted.contains(machine.id) {
            carrier?.forget(machine.id)
            stopLink(machine.id)
            cache.clear(machine.id)
            unreported[machine.id] = nil
            drafts.forget { $0.device == machine.id }
            forgetFavorites(for: machine.id)
            seededQuestions = seededQuestions.filter { $0.key.device != machine.id }
        }
        machines = computers.map { computer in
            if var known = machines.first(where: { $0.id == computer.device }) {
                // Addresses learned since (over Bluetooth, say) go to the
                // running link too, which otherwise keeps the old ones.
                if known.computer.origins != computer.origins, let link = links[computer.device] {
                    let origins = self.origins(computer)
                    Task {
                        await link.updateOrigins(origins)
                        await link.networkChanged()
                    }
                }
                // New relay keys, or none: the proxy follows.
                if known.computer.relay != computer.relay, links[computer.device] != nil {
                    stopRelay(computer.device)
                    startRelay(computer)
                }
                known.computer = computer
                return known
            }
            let lastSeen = cache.lastSeen(computer.device)
            return Machine(
                computer: computer,
                lastKnownStatus: cache.lastLinkStatus(computer.device),
                home: cache.home(computer.device),
                updated: lastSeen,
                lastSeenSaved: lastSeen,
                answers: cache.answers(computer.device)
            )
        }
        machines.forEach(discoverDrafts)
        if active { machines.forEach { startLink($0.computer) } }
        // From the cached homes at launch, and without forgotten ones.
        publishSummary()
        rewarm()
    }

    /// Shows the demo's computers, while none is paired.
    func startDemo() {
        guard machines.isEmpty else { return }
        demo = true
        machines = DemoFleet.machines()
    }

    #if DEBUG
    /// `-demoChurn YES`: the demo's computers report again, as live ones do with each agent's status.
    func demoChurn() { if demo { machines = DemoFleet.machines() } }
    #endif

    /// Hides the demo's computers, and forgets the chats followed on them.
    func endDemo() {
        guard demo else { return }
        demo = false
        machines = []
        for key in chats.keys where DemoFleet.owns(key.device) { drop(key, saving: false) }
    }

    /// The app came to the foreground: links connect and catch up.
    func activate() {
        active = true
        machines.forEach { startLink($0.computer) }
        for link in links.values { Task { await link.networkChanged() } }
    }

    /// The app left the foreground: sockets close; pushes cover the rest.
    func deactivate() {
        active = false
        // A launch after iOS ends the app opens them as they stand now.
        for store in chats.values { save(store) }
        for id in Array(links.keys) { stopLink(id) }
        for index in machines.indices {
            if let updated = machines[index].updated, machines[index].lastSeenSaved != updated {
                machines[index].lastSeenSaved = updated
                cache.save(lastSeen: updated, for: machines[index].id)
            }
            machines[index].stale = true
            machines[index].watching = false
        }
    }

    func networkChanged() {
        // The phone's round trips to relays were for the old network.
        Task { await RelayProbes.shared.forget() }
        for link in links.values { Task { await link.networkChanged() } }
    }

    // MARK: Drafts

    /// Keeps what a chat's composer holds across launches; `nil` removes it,
    /// unless another window's composer still holds a draft of that chat.
    func save(draft: Cache.Draft?, for key: PaneKey, by composer: UUID? = nil) {
        guard !DemoFleet.owns(key.device) else { return }
        let emptied = drafts.set(key, drafted: draft != nil, by: composer)
        guard draft != nil || emptied else { return }
        cache.save(draft: draft, device: key.device, pane: key.pane)
    }

    /// The composer changed, for a list beside it on iPad.
    func composer(_ composer: UUID, in key: PaneKey, drafted: Bool) {
        drafts.set(key, drafted: drafted, by: composer)
    }

    func composerOpened(_ composer: UUID, in key: PaneKey) {
        drafts.open(key, composer: composer)
    }

    func composerClosed(_ composer: UUID, in key: PaneKey) {
        drafts.close(key, composer: composer)
    }

    /// Empties the cache, the drafts kept in it with the rest. A chat still
    /// open keeps its mark, as its composer holds its draft and saves it
    /// again on leaving.
    func clearCache() {
        cache.clear()
        // Followed chats no screen shows would be saved again on leaving.
        for key in Array(chats.keys) where chatViewers[key] == nil { drop(key, saving: false) }
        let open = chats
        drafts.forget { open[$0] == nil }
    }

    private func discoverDrafts(on machine: Machine) {
        let device = machine.id
        let panes = (machine.home?.workspaces ?? []).flatMap(\.chats).map { PaneKey(device: device, pane: $0.pane) }
        drafts.discover(panes) { cache.hasDraft($0.device, pane: $0.pane) }
    }

    // MARK: Lists

    var chatItems: [ChatItem] {
        machines.flatMap { machine in
            (machine.home?.workspaces ?? []).flatMap { workspace in
                workspace.chats.map { chat in
                    let key = PaneKey(device: machine.computer.device, pane: chat.pane)
                    var chat = chat
                    chat.favorite = pendingFavorites.favorite(for: key, server: chat.favorite == true)
                    let answered = chat.summary?.question.map { pending.answered(key, permission: $0.id) } ?? false
                    let ended = chat.summary?.lastTurnEndedMs.map { Date(timeIntervalSince1970: Double($0) / 1000) }
                    return ChatItem(
                        computer: machine.computer,
                        workspace: workspace,
                        chat: chat,
                        answered: answered,
                        restarting: chat.summary?.status.restarts == true && pending.restarting(key),
                        lastAnswer: ended ?? machine.answers[chat.pane],
                        drafted: drafts.marked.contains(key)
                    )
                }
            }
        }
    }

    var terminalItems: [TerminalItem] {
        machines.flatMap { machine in
            (machine.home?.workspaces ?? []).flatMap { workspace in
                workspace.terminals.map { terminal in
                    var terminal = terminal
                    if let pane = terminal.agent?.pane {
                        let key = PaneKey(device: machine.computer.device, pane: pane)
                        let favorite = pendingFavorites.favorite(for: key, server: terminal.agent?.favorite == true)
                        terminal.agent?.favorite = favorite
                    }
                    return TerminalItem(computer: machine.computer, workspace: workspace, terminal: terminal)
                }
            }
        }
    }

    func setDemoFavorite(_ favorite: Bool, for key: PaneKey) {
        DemoFleet.setFavorite(favorite, for: key, in: &machines)
    }

    /// Terminal tabs with an agent in them, listed beside the chats.
    var agentTerminals: [TerminalItem] { terminalItems.filter { $0.agent != nil } }

    var waiting: Int { machines.reduce(0) { $0 + ($1.home?.waiting ?? 0) } }

    /// Records each computer's waiting count where pushes find it, so a
    /// push from one computer adds to the others' counts rather than
    /// replacing them; the badge to show.
    func recordBadge() -> Int {
        guard !demo else { return 0 }
        let defaults = UserDefaults(suiteName: "group.so.pen.herdr.remote")
        var counts = BadgeCounts.load(from: defaults)
        for machine in machines {
            if let home = machine.home { counts.set(home.waiting, for: machine.computer.fingerprint.hex) }
        }
        counts.keep(only: Set(machines.map(\.computer.fingerprint.hex)))
        counts.save(to: defaults)
        return counts.total
    }

    /// Writes what widgets, Controls, Siri, Spotlight, and the share
    /// extension show, and reloads the widgets when it changed.
    func publishSummary() {
        // Widgets, Siri, and Spotlight offer only real computers' chats.
        guard !demo else { return }
        let chats = chatItems.map { item in
            WidgetSummary.Chat(
                device: item.computer.device,
                computerId: item.computer.fingerprint.hex,
                computer: item.computer.name,
                pane: item.chat.pane,
                title: item.chat.title,
                workspace: item.workspace.label,
                workspaceId: item.workspace.id,
                agent: item.chat.agent,
                needsYou: item.needsYou,
                working: item.working,
                question: item.question.map { question in
                    WidgetSummary.Question(
                        permission: question.id,
                        title: question.title,
                        options: question.options.prefix(4).map { .init(id: $0.id, name: $0.name, kind: $0.kind) }
                    )
                }
            )
        }
        if WidgetSummary(chats: chats, updated: .now).save() {
            WidgetCenter.shared.reloadTimelines(ofKind: WidgetSummary.kind)
        }
        onSummary?()
    }

    /// Called after each summary, for Spotlight.
    @ObservationIgnored var onSummary: (() -> Void)?
    /// Called when a computer's link comes online, for host pairing.
    @ObservationIgnored var onOnline: ((Computer) -> Void)?
    /// The tags a computer's home reports.
    @ObservationIgnored var onTags: ((Home.Tags, Computer) -> Void)?
    /// What stood after this phone offered `Computer`'s tags.
    @ObservationIgnored var onTagsAnswer: ((Home.Tags, Computer) -> Void)?
    /// Devices with an offer of tags on its way, so a home arriving
    /// meanwhile does not send it again.
    @ObservationIgnored var tagOffers = TagOffers<Computer>()
    /// When the text shortcuts a computer's home reports were edited; `nil`
    /// from a computer too old to keep them.
    @ObservationIgnored var onShortcutsReported: ((UInt64?, String) -> Void)?
    /// An agent on `Computer` asks the app to do something (`AgentControl`).
    @ObservationIgnored var onDrive: ((UInt64, AgentCommand, Computer) -> Void)?
    /// Whether the person lets agents on a computer drive the app.
    @ObservationIgnored var agentsAllowed: ((Computer) -> Bool)?
    /// A computer's copy of the text shortcuts, as fetched, or as it stood
    /// after the offer that goes with it.
    @ObservationIgnored var onShortcuts: ((TextShortcuts, _ offered: TextShortcuts?, String) -> Void)?
    /// A computer's shortcuts could not be read.
    @ObservationIgnored var onShortcutsFetchFailed: ((String) -> Void)?
    /// A computer's link is not online, or the computer was forgotten.
    @ObservationIgnored var onOffline: ((String) -> Void)?
    /// Offers of text shortcuts on their way, one at a time per computer.
    @ObservationIgnored var shortcutOffers = TagOffers<TextShortcuts>()

    // MARK: Views

    /// Opens a chat, current at once when it was followed (`WarmChats`).
    func openChat(_ key: PaneKey) -> ChatStore {
        if let sample = DemoFleet.transcript(key) {
            DemoFleet.markOpened(key, in: &machines)
            return ChatStore(key: key, sample: sample)
        }
        chatViewers[key, default: 0] += 1
        let store = follow(key, background: false)
        store.shown(true)
        return store
    }

    func closeChat(_ store: ChatStore) {
        guard chats[store.key] === store, Self.release(store.key, from: &chatViewers) else { return }
        store.shown(false)
        save(store)
        warmth.closed(store.key, at: .now)
        rewarm()
        Task {
            try? await Task.sleep(for: .seconds(WarmChats<PaneKey>.lingers))
            rewarm()
        }
    }

    /// Keeps the question a tapped notification carried so the chat shows it
    /// immediately before the computer sends a fresh transcript, without
    /// restoring a question already answered on a live chat.
    func seedQuestion(_ permission: Permission, for key: PaneKey) {
        if let store = chats[key] {
            let live: Bool = if !store.stale, case .online = status(of: key.device) { true } else { false }
            switch store.seedQuestion(permission, live: live) {
            case .ignoredResolved, .reopenedLive:
                break
            case .refreshLive, .seeded:
                watch(store, background: background.contains(key))
            }
        } else {
            seededQuestions[key] = permission
        }
    }

    /// Follows a chat, on screen or in the `background`; one already
    /// followed the other way is followed again, as the computer tells
    /// the two apart.
    private func follow(_ key: PaneKey, background: Bool) -> ChatStore {
        if let open = chats[key] {
            if self.background.contains(key) != background { watch(open, background: background) }
            return open
        }
        let store = ChatStore(key: key, cached: cache.chat(key.device, pane: key.pane))
        if let seeded = seededQuestions.removeValue(forKey: key) {
            _ = store.seedQuestion(seeded, live: false)
        }
        chats[key] = store
        watch(store, background: background)
        return store
    }

    private func watch(_ store: ChatStore, background: Bool) {
        let (key, since) = (store.key, store.cursor)
        if background { self.background.insert(key) } else { self.background.remove(key) }
        Task { await links[key.device]?.watch(.chat(pane: key.pane), since: since, background: background) }
    }

    /// Lets go of a chat no screen shows, saving what it holds.
    /// Stops following a chat no screen shows, saving it for the next
    /// opening unless its computer was forgotten and its cache cleared.
    private func drop(_ key: PaneKey, saving: Bool = true) {
        guard let store = chats.removeValue(forKey: key) else { return }
        background.remove(key)
        if saving, machines.contains(where: { $0.id == key.device }) { save(store) }
        Task { await links[key.device]?.unwatch(.chat(pane: key.pane)) }
    }

    private func save(_ store: ChatStore) {
        guard let transcript = store.transcript else { return }
        cache.save(chat: transcript, cursor: store.cursor, effects: store.effects.ledger.mark, device: store.key.device, pane: store.key.pane)
    }

    /// Follows the chats `WarmChats` picks and lets go of the rest no
    /// screen shows, saving what they hold for the next opening.
    private func rewarm() {
        let listed = chatItems.map {
            WarmChats.Listed(key: $0.key, computer: $0.key.device, busy: $0.working || $0.needsYou, lastAnswer: $0.lastAnswer)
        }
        let wanted = warmth.keys(listed, at: .now)
        for key in wanted where chatViewers[key] == nil { _ = follow(key, background: true) }
        for key in Array(chats.keys) where chatViewers[key] == nil && !wanted.contains(key) { drop(key) }
    }

    func openTerm(_ key: PaneKey) -> TermStore {
        if DemoFleet.owns(key.device) {
            let store = TermStore(key: key)
            if let screen = DemoFleet.screen(key) { store.apply(screen) }
            return store
        }
        termViewers[key, default: 0] += 1
        if let open = terms[key] { return open }
        let store = TermStore(key: key)
        terms[key] = store
        let status = machines.first { $0.id == key.device }.map { String(describing: $0.status) } ?? "not paired"
        log.notice("opening terminal \(key.pane, privacy: .public) on \(key.device, privacy: .public), which is \(status, privacy: .public)")
        Task { await links[key.device]?.watch(.term(pane: key.pane)) }
        return store
    }

    /// Asks for a terminal again, from scratch, after it did not show.
    func retryTerm(_ store: TermStore) {
        guard terms[store.key] === store else { return }
        store.askedAgain()
        let key = store.key
        let size = store.size
        log.notice("asking again for terminal \(key.pane, privacy: .public) on \(key.device, privacy: .public)")
        let offline = if case .online = status(of: key.device) { false } else { true }
        // One task, so the computer drops the old view before the new one.
        Task {
            guard let link = links[key.device] else { return }
            await link.unwatch(.term(pane: key.pane))
            // Closed while the old view was dropped: nobody watches it now.
            guard terms[key] === store else { return }
            await link.watch(.term(pane: key.pane), size: size)
            // Down: try every address now rather than after the backoff.
            if offline { await link.networkChanged() }
        }
    }

    /// The link status of `device`, nil when it is not paired.
    func status(of device: String) -> LinkStatus? {
        machines.first { $0.id == device }?.status
    }

    /// Scrolls a terminal's history by `lines`, above zero going back.
    func scrollTerm(_ key: PaneKey, lines: Int) {
        Task { await links[key.device]?.scroll(pane: key.pane, lines: lines) }
    }

    /// Asks the computer to size the terminal to fit this screen while
    /// it is watched; Sheprd gives it back to the desktop afterwards.
    func sizeTerm(_ store: TermStore, to size: TermSize) {
        guard terms[store.key] === store, store.size != size else { return }
        store.size = size
        let key = store.key
        Task { await links[key.device]?.watch(.term(pane: key.pane), size: size) }
    }

    func closeTerm(_ store: TermStore) {
        guard terms[store.key] === store, Self.release(store.key, from: &termViewers) else { return }
        terms[store.key] = nil
        Task { await links[store.key.device]?.unwatch(.term(pane: store.key.pane)) }
    }

    /// Whether a screen in a window in front shows `key`, as a chat or as
    /// a terminal.
    func shows(_ key: PaneKey) -> Bool {
        reading[key]?.isEmpty == false
    }

    /// The screen `id` shows `key` in a window in front, or stopped (`ReadsPane`).
    func reading(_ key: PaneKey, by id: UUID, _ shown: Bool) {
        if shown {
            reading[key, default: []].insert(id)
        } else if reading[key]?.remove(id) != nil, reading[key]?.isEmpty == true {
            reading[key] = nil
        }
    }

    /// One view of `key` closed; whether it was the last.
    private static func release(_ key: PaneKey, from viewers: inout [PaneKey: Int]) -> Bool {
        let left = (viewers[key] ?? 1) - 1
        viewers[key] = left > 0 ? left : nil
        return left <= 0
    }

    /// Sends a command to a chat; answers a reason to show when it failed
    /// or the chat refused it. Until the chat shows it, `chat(_:for:)`
    /// draws it as done; a prompt has its own outgoing row instead.
    func send(_ command: ChatCommand, to key: PaneKey) async -> String? {
        let tracked: PendingCommand.ID? = command.isTracked ? pending.start(command, to: key) : nil
        let failure: String?
        do {
            await waitWhileConnecting(key.device)
            failure = try await call(key.device) { client, token in
                try await client.command(command, pane: key.pane, bearer: token)
            }
        } catch {
            failure = error.localizedDescription
        }
        if let tracked {
            pending.finished(tracked, failure: failure) { shown($0) }
        }
        return failure
    }

    /// The chat with the changes this phone sent that it does not show yet.
    func chat(_ transcript: Transcript, for key: PaneKey) -> Transcript {
        pending.apply(to: transcript, for: key)
    }

    /// Whether the chat shows what `command` changes: its open transcript,
    /// or for what a row sent, the summary the home lists.
    private func shown(_ command: PendingCommand) -> Bool {
        guard let expected = command.expected else { return true }
        if let transcript = chats[command.key]?.transcript { return expected.shown(in: transcript) }
        let item = machines.first { $0.id == command.key.device }?.home?.workspaces
            .flatMap(\.chats).first { $0.pane == command.key.pane }
        return expected.shown(in: item?.summary)
    }

    /// Calls the daemon of `device` at the address its link is using, over
    /// one session per computer so later calls skip the TLS handshake.
    func call<Answer: Sendable>(
        _ device: String,
        _ body: @Sendable (RemoteClient, String) async throws -> Answer
    ) async throws -> Answer {
        if DemoFleet.owns(device) { throw FleetError.demo }
        guard let machine = machines.first(where: { $0.id == device }),
              case let .online(origin) = machine.status
        else { throw FleetError.offline(machines.first { $0.id == device }?.computer.name ?? "The computer") }
        let started = ContinuousClock.now
        let tags = CallTags()
        // Before any request went out, as when a token could not be had.
        let unsent = PathFailure.call(tag: "none", origin: origin, began: .now)
        do {
            let answer = try await RemoteClient.$callTags.withValue(tags) {
                let token = try await sessions.token(for: machine.computer, at: origin)
                let client: RemoteClient
                if let known = clients[device], known.origin == origin, known.fingerprint == machine.computer.fingerprint {
                    client = known
                } else {
                    client = RemoteClient(origin: origin, fingerprint: machine.computer.fingerprint)
                    clients[device] = client
                }
                return try await body(client, token)
            }
            let elapsed = ContinuousClock.now - started
            if elapsed >= Self.slowCall {
                // An answer that nearly came too late, which the computer
                // logs as quick when the time went on the way.
                let call = tags.report(origin: origin) ?? unsent
                report("slow \(call): answered after \(PathFailure.seconds(elapsed))", device: device)
            }
            return answer
        } catch where PathFailure.isDead(error) {
            pathFailed(error, tags: tags, device: device, origin: origin, started: started)
            throw error
        } catch {
            let call = tags.report(origin: origin) ?? unsent
            log.error("\(call, privacy: .public) failed: \(String(describing: error), privacy: .public)")
            throw error
        }
    }

    /// A call got no answer: the link looks for an address that gives one,
    /// and the client goes, as its open connections use the dead path. The
    /// call is not sent again, as it may have reached the computer. The
    /// report names the request that failed, the call's last, and how long
    /// it went unanswered.
    private func pathFailed(_ error: Error, tags: CallTags, device: String, origin: String, started: ContinuousClock.Instant) {
        let began = tags.requests.last?.began
        let waited = began.map { Duration.seconds(Date.now.timeIntervalSince($0)) } ?? ContinuousClock.now - started
        let summary = PathFailure.summary(error, after: waited)
        let call = tags.report(origin: origin) ?? PathFailure.call(tag: "none", origin: origin, began: .now)
        clients[device] = nil
        Task { await links[device]?.pathFailed(origin, started: started) }
        report("\(PathFailure.route((error as? URLError)?.failingURL)) \(call): \(summary)", device: device)
    }

    /// Keeps `line` for the computer's log and sends it, now if the link
    /// is up, which it may already be again elsewhere, with no update to
    /// come; otherwise once it is.
    private func report(_ line: String, device: String) {
        log.error("\(device, privacy: .public): \(line, privacy: .public)")
        unreported[device, default: UnreportedFailures()].add(line)
        reportFailures(of: device)
    }

    /// Tells the computer, while it answers, what this phone saw while it
    /// did not: the daemon's log otherwise shows only silence. What it does
    /// not take waits for the next failure or the next time it comes online.
    private func reportFailures(of device: String) {
        guard !reporting.contains(device) else { return }
        reporting.insert(device)
        Task {
            defer { reporting.remove(device) }
            var client: RemoteClient?
            var refused: String?
            while let line = unreported[device]?.lines.first,
                  let computer = machines.first(where: { $0.id == device })?.computer,
                  case let .online(origin)? = machines.first(where: { $0.id == device })?.status,
                  origin != refused {
                let reporter = client?.origin == origin ? client : RemoteClient(origin: origin, fingerprint: computer.fingerprint)
                client = reporter
                do {
                    try await reporter?.report(context: "ios network", message: "\(line); back at \(origin)")
                    unreported[device]?.accepted(line)
                } catch {
                    refused = origin
                    log.error("could not report to \(computer.name, privacy: .public): \(String(describing: error), privacy: .public)")
                }
            }
        }
    }

    // MARK: Links

    private func startLink(_ computer: Computer) {
        guard links[computer.device] == nil, !DemoFleet.owns(computer.device) else { return }
        var io = LiveSocket.io(for: computer, sessions: sessions)
        io.bannedRelay = { [weak self] in await self?.bannedRelay(for: computer.device) }
        let link = ComputerLink(
            fingerprint: computer.fingerprint.hex,
            origins: origins(computer),
            io: io
        )
        links[computer.device] = link
        startRelay(computer)
        let device = computer.device
        let watching = chats.filter { $0.key.device == device }.map { ($0.key.pane, $0.value.cursor, self.background.contains($0.key)) }
        let terminals = terms.filter { $0.key.device == device }.map { ($0.key.pane, $0.value.size) }
        let agents = agentsAllowed?(computer) == true
        readers[device] = Task {
            if agents { await link.setAgentControl(true) }
            await link.watch(.home)
            for (pane, cursor, background) in watching { await link.watch(.chat(pane: pane), since: cursor, background: background) }
            for (pane, size) in terminals { await link.watch(.term(pane: pane), size: size) }
            await link.start()
            for await update in link.updates {
                self.handle(update, from: device)
            }
        }
    }

    // MARK: Relays

    /// The addresses a computer's link races: its own, then its relay's.
    /// Whether the computer's link is online through its relay proxy.
    func throughRelay(_ device: String) -> Bool {
        guard let relay = relayOrigins[device],
              case let .online(origin) = machines.first(where: { $0.id == device })?.status
        else { return false }
        return origin == relay
    }

    /// The local address of `device`'s relay proxy while it listens, which
    /// reaches a computer no direct address does.
    func relayOrigin(_ device: String) -> String? {
        relayOrigins[device]
    }

    private func origins(_ computer: Computer) -> [String] {
        AddressOrder.preferred(computer.origins) + (relayOrigins[computer.device].map { [$0] } ?? [])
    }

    /// Starts the computer's relay proxy, when it has relays, and adds its
    /// origin to the running link once it listens.
    private func startRelay(_ computer: Computer) {
        let saved = savedRelays
        guard let relay = computer.relay, proxies[computer.device] == nil,
              let proxy = try? RelayProxy(open: { try await relay.open(saved) })
        else { return }
        let device = computer.device
        proxies[device] = proxy
        Task {
            guard let port = try? await proxy.start() else { return }
            guard proxies[device] === proxy, let link = links[device],
                  let computer = machines.first(where: { $0.id == device })?.computer
            else {
                proxy.stop()
                return
            }
            relayOrigins[device] = "https://127.0.0.1:\(port)"
            await link.updateOrigins(origins(computer))
            await link.networkChanged()
        }
    }

    private func stopRelay(_ device: String) {
        proxies.removeValue(forKey: device)?.stop()
        relayOrigins[device] = nil
    }

    /// Asks the computer how to reach it through its relays. While it
    /// answers directly, sends this phone's keys when they are new; through
    /// a relay, only refreshes the record's order and labels, which a
    /// record carried through another computer starts without.
    private func enrollRelay(_ device: String, direct: Bool = true) {
        guard !enrolling.contains(device) else { return }
        enrolling.insert(device)
        relayAsked[device] = .now
        let known = machines.first { $0.id == device }?.computer.relay
        Task {
            defer { enrolling.remove(device) }
            let answer: API.RelayInfo?
            do {
                answer = try await call(device) { client, token in try await client.relayInfo(bearer: token) }
            } catch {
                return
            }
            guard let info = answer else {
                if direct, known != nil { onRelay?(device, nil) }
                return
            }
            if let known, known.matches(info) {
                // Same keys; only the computer's nearest relays, or what its
                // owner calls them, may differ.
                if let refreshed = known.refreshed(with: info) { onRelay?(device, refreshed) }
                return
            }
            // New keys go only over a path the phone already trusts.
            guard direct else { return }
            guard let record = RelayRecord.make(from: info), let keys = record.enrollment else { return }
            do {
                try await call(device) { client, token in try await client.enrollRelay(keys, bearer: token) }
                log.notice("sent relay keys to \(device, privacy: .public)")
                onRelay?(device, record)
            } catch {
                log.error("could not send relay keys: \(error.localizedDescription, privacy: .public)")
            }
        }
    }

    /// Reconnects `device`'s link now, even one that looks online, or
    /// retries every link not online.
    /// Waits for `reply` first, which a restart of its own link would drop.
    func retry(only device: String?, after reply: Task<Void, Never>? = nil) {
        for machine in machines where device.map({ $0 == machine.id }) ?? !Self.isOnline(machine.status) {
            guard let link = links[machine.id] else { continue }
            Task {
                await reply?.value
                device == nil ? await link.networkChanged() : await link.restart()
            }
        }
    }

    static func isOnline(_ status: LinkStatus) -> Bool { if case .online = status { true } else { false } }

    /// Tells `device` whether its agents may drive the app.
    func setAgentControl(_ allowed: Bool, device: String) {
        Task { await links[device]?.setAgentControl(allowed) }
    }

    /// Answers `device`'s `drive` numbered `id`.
    @discardableResult
    func driven(_ id: UInt64, _ outcome: AgentOutcome, device: String) -> Task<Void, Never> {
        Task { await links[device]?.reply(id: id, outcome: outcome) }
    }

    private func stopLink(_ device: String) {
        stopRelay(device)
        clients[device] = nil
        attempts[device] = nil
        readers.removeValue(forKey: device)?.cancel()
        if let link = links.removeValue(forKey: device) { Task { await link.stop() } }
        for store in chats.values where store.key.device == device { store.markStale() }
    }

    private func handle(_ update: LinkUpdate, from device: String) {
        guard let index = machines.firstIndex(where: { $0.id == device }) else { return }
        switch update {
        case let .status(status):
            log.notice("\(self.machines[index].computer.name, privacy: .public) is \(String(describing: status), privacy: .public)")
            if status != .connecting, status != machines[index].status { linkLogs[device, default: LinkLog()].add(String(describing: status)) }
            machines[index].status = status
            if status != .connecting, machines[index].lastKnownStatus != status {
                machines[index].lastKnownStatus = status
                cache.save(linkStatus: status, for: device)
            }
            if case .online = status {} else {
                if let updated = machines[index].updated, machines[index].lastSeenSaved != updated {
                    machines[index].lastSeenSaved = updated
                    cache.save(lastSeen: updated, for: device)
                }
                machines[index].watching = false
                for store in chats.values where store.key.device == device { store.markStale() }
                onOffline?(device)
            }
            if case .revoked = status { stopLink(device) }
            // A race is over once the link is up or down: the addresses
            // still trying lost to the winner, which may then have failed.
            if status != .connecting, attempts[device]?.byOrigin.values.contains(.trying) == true { attempts[device]?.settle() }
            if case let .online(origin) = status {
                machines[index].connectionID = UUID()
                onOnline?(machines[index].computer)
                reportFailures(of: device)
                // Learn relays directly, only refresh their order and labels through a relay.
                enrollRelay(device, direct: origin != relayOrigins[device])
            }
            // A computer out of reach may be reached through another.
            carrier?.check(machines.map { ($0.computer, $0.status) })
        case let .attempt(origin, attempt):
            if attempts[device]?[origin] != attempt { attempts[device, default: AddressAttempts()].record(attempt, for: origin) }
        case let .unreachable(failures):
            // Kept for the computer's log, which shows only silence for
            // this: nothing here reached it.
            let line = "offline from \(Date.now.ISO8601Format()): " + failures.prefix(Self.failuresReported).joined(separator: "; ")
            log.error("\(self.machines[index].computer.name, privacy: .public) \(line, privacy: .public)")
            unreported[device, default: UnreportedFailures()].add(line)
            for failure in failures.prefix(Self.failuresReported) { linkLogs[device, default: LinkLog()].add(failure) }
        case let .event(.home(home)):
            if let tags = home.tags { onTags?(tags, machines[index].computer) }
            if case let .online(origin) = machines[index].status,
               relayAsked[device].map({ Date.now.timeIntervalSince($0) >= Self.relayRecheck }) ?? true {
                enrollRelay(device, direct: origin != relayOrigins[device])
            }
            onShortcutsReported?(home.shortcutsMs, device)
            // The computer's load moves every few seconds; only the header
            // shows it, so the cache, widgets, and Spotlight wait for a
            // change to the workspaces.
            if machines[index].watching, machines[index].home?.sameApartFromLoad(home) == true {
                let now = Date.now
                machines[index].home = home
                settleFavorites(for: device, home: home)
                machines[index].updated = now
                if FleetHealth.shouldPersistLastSeen(lastSaved: machines[index].lastSeenSaved, now: now) {
                    machines[index].lastSeenSaved = now
                    cache.save(lastSeen: now, for: device)
                }
                return
            }
            // Only a change seen between two live homes is dated now.
            let now = Date.now
            if machines[index].watching, let previous = machines[index].home {
                let before = machines[index].answers
                machines[index].answers.update(from: previous, to: home, now: now)
                if machines[index].answers != before { cache.save(answers: machines[index].answers, device: device) }
            }
            machines[index].home = home
            settleFavorites(for: device, home: home)
            machines[index].stale = false
            machines[index].watching = true
            machines[index].updated = now
            machines[index].lastSeenSaved = now
            discoverDrafts(on: machines[index])
            cache.save(home: home, device: device)
            cache.save(lastSeen: now, for: device)
            for key in Set(pending.items.filter { $0.key.device == device }.map(\.key)) {
                pending.settle(key) { shown($0) }
            }
            publishSummary()
            rewarm()
        case let .event(.error(message)):
            log.error("\(self.machines[index].computer.name, privacy: .public) refused: \(message, privacy: .public)")
        case let .event(.refused(view, message)):
            log.error("\(self.machines[index].computer.name, privacy: .public) refused \(String(describing: view), privacy: .public): \(message, privacy: .public)")
            if case let .term(pane) = view, let store = terms[PaneKey(device: device, pane: pane)], store.screen == nil {
                store.problem = message
            }
            if case let .chat(pane) = view {
                let key = PaneKey(device: device, pane: pane)
                if background.contains(key), chatViewers[key] == nil {
                    // Stopped for a view on screen: left alone a while.
                    warmth.stopped(key, at: .now)
                    drop(key)
                } else if let store = chats[key] {
                    store.clearPushedQuestion()
                    if store.transcript == nil { store.problem = message }
                }
            }
        case let .event(.drive(id, command)):
            onDrive?(id, command, machines[index].computer)
        case let .event(.reload(.term(pane))):
            log.notice("\(self.machines[index].computer.name, privacy: .public) reloads terminal \(pane, privacy: .public)")
        case let .event(.termScreen(screen)):
            guard let store = terms[PaneKey(device: device, pane: screen.pane)] else { return }
            if store.screen == nil {
                let waited = ContinuousClock.now - store.asked
                log.notice("terminal \(screen.pane, privacy: .public) showed after \(waited, privacy: .public)")
            }
            store.apply(screen)
        case let .event(event):
            guard let pane = event.pane, let store = chats[PaneKey(device: device, pane: pane)] else { return }
            let before = store.diverged
            store.apply(event)
            pending.settle(store.key) { shown($0) }
            if store.diverged, !before {
                // A change that did not fit: start over from a snapshot.
                let background = self.background.contains(store.key)
                Task { await links[device]?.watch(.chat(pane: pane), since: nil, background: background) }
            }
        }
    }
}

extension LiveEvent {
    /// The chat pane a chat event is about.
    var pane: String? {
        switch self {
        case let .chatSnapshot(snapshot): snapshot.pane
        case let .chatResumed(pane, _, _), let .chatChanges(pane, _), let .chatConnection(pane, _): pane
        default: nil
        }
    }
}
