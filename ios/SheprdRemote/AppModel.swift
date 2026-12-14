import ActivityKit
import Foundation
import os
import SheprdRemoteCore
import SheprdNearby
import SheprdRelay
import SheprdVoice
import Network
import UIKit

/// Where the app should go next: a chat or terminal opened from a Live
/// Activity, a notification, or a list.
private let log = Logger(subsystem: "so.pen.herdr.remote", category: "app")

enum Route: Codable, Hashable {
    case chat(PaneKey, title: String)
    case term(PaneKey, title: String)
    case workspace(WorkspaceKey)
    /// Every worktree of a workspace's repository (`WorktreesScreen`).
    case worktrees(WorkspaceKey)
    case changes(WorkspaceKey)
    /// A browser tab the computer serves (`ServedBrowserScreen`).
    case browser(BrowserKey, title: String)
    /// What the chats sent and received, on every computer (`LibraryScreen`).
    case library(LibraryQuery)

    /// Whether this opens the same tab as `other`, whatever either's title:
    /// a renamed chat, or a tab opened before its name arrived, is still it.
    func opensSameTab(as other: Route) -> Bool {
        switch (self, other) {
        case let (.chat(one, _), .chat(two, _)), let (.term(one, _), .term(two, _)): one == two
        case let (.workspace(one), .workspace(two)), let (.worktrees(one), .worktrees(two)),
             let (.changes(one), .changes(two)): one == two
        case let (.browser(one, _), .browser(two, _)): one == two
        case let (.library(one), .library(two)): one == two
        default: false
        }
    }

    /// Whether this and `other` show the same pane (as chat or terminal),
    /// under whatever title.
    func showsSamePane(as other: Route) -> Bool {
        switch (self, other) {
        case let (.chat(one, _), .chat(two, _)),
             let (.term(one, _), .term(two, _)),
             let (.chat(one, _), .term(two, _)),
             let (.term(one, _), .chat(two, _)):
            one == two
        default:
            false
        }
    }

    /// Whether this shows the terminal of `pane`, under whatever title.
    func showsTerminal(_ pane: PaneKey) -> Bool {
        if case let .term(key, _) = self { key == pane } else { false }
    }

    /// Applies an incoming `pendingRoute` to a compact navigation stack:
    /// drops a replaced terminal, pops back if the same tab is already in
    /// the stack, replaces the top when switching a pane between its chat
    /// and terminal views, and otherwise pushes.
    static func navigate(_ route: Route, in path: inout [Route], replacing replaced: PaneKey? = nil) {
        if let replaced { path.removeAll { $0.showsTerminal(replaced) } }
        if path.last?.opensSameTab(as: route) == true { return }
        if let index = path.lastIndex(where: { $0.opensSameTab(as: route) }) {
            path.removeSubrange((index + 1)...)
            return
        }
        if path.last?.showsSamePane(as: route) == true {
            path[path.count - 1] = route
            return
        }
        path.append(route)
    }
}

/// The app's state: paired computers, their live links, and the tokens
/// Live Activities need.
@MainActor
@Observable
final class AppModel {
    let installVerification = InstallVerification()
    var responseJump: (PaneKey, EntryId)?
    private(set) var computers: [Computer] = [] {
        didSet {
            tokens.computers = computers
            fleet.sync(computers)
            presence.computers = computers
        }
    }
    /// The relays kept for later (`SavedRelays`): those the computers named
    /// and those typed in Settings. Kept on this phone across launches.
    private(set) var savedRelays = AppModel.loadRelays() {
        didSet {
            fleet.savedRelays = savedRelays.dialing
            if let data = try? JSONEncoder().encode(savedRelays) {
                UserDefaults.standard.set(data, forKey: Self.relaysKey)
            }
        }
    }
    private static let relaysKey = "savedRelays"
    var message: String?
    /// Set by a deep link; the root view shows it and clears it.
    var pendingRoute: Route?
    /// The terminal on screen that `pendingRoute` takes the place of, as
    /// when its pane became a chat: Back must not return to a terminal
    /// that is gone. The root view clears it with `pendingRoute`.
    var pendingRouteReplaces: PaneKey?
    /// The workspace a tab on Home asked to go to; the root view shows it
    /// and clears it.
    var pendingWorkspace: WorkspaceKey?
    /// A computer whose page the Workspaces tab opens, as an agent asked.
    var pendingComputer: String?
    /// The computer of the workspace or tab last opened, which a new
    /// workspace starts on. Kept on this phone across launches.
    @ObservationIgnored var recentDevice = UserDefaults.standard.string(forKey: "recentDevice") {
        didSet { UserDefaults.standard.set(recentDevice, forKey: "recentDevice") }
    }
    /// The agent last started from this phone, offered first for a new
    /// tab. Kept across launches.
    var recentAgent = UserDefaults.standard.string(forKey: "recentAgent") {
        didSet { UserDefaults.standard.set(recentAgent, forKey: "recentAgent") }
    }
    /// What the New Workspace form was last created with on this phone,
    /// for computers too old to keep it (`recentWorkspace`). Kept across
    /// launches.
    var ownRecentWorkspace: RecentWorkspace.Made? {
        get { ShareOptionsCache.recentWorkspace }
        set { ShareOptionsCache.recentWorkspace = newValue }
    }
    /// Agents picked while a chat's agent answered, which each chat switches
    /// to once that turn ends.
    var nextAgents: [PaneKey: NextAgent] = [:]
    /// Sends each chat's agent picks in order (`AgentPicks`).
    @ObservationIgnored let agentPicks = AgentPicks()
    /// When the workspace `ownRecentWorkspace` tells of was asked for: one
    /// asked for earlier that takes longer to make does not replace it.
    @ObservationIgnored var ownRecentAsked = Date.distantPast
    /// What new chats start with, by agent name, kept across launches.
    private(set) var startChoices = AppModel.savedStartChoices() {
        didSet {
            guard let saved = try? JSONEncoder().encode(startChoices) else { return }
            UserDefaults.standard.set(saved, forKey: "startChoices")
        }
    }
    /// Which picks in chats are the latest; see `pickStart`.
    @ObservationIgnored private var startPicks = StartPicks()
    /// A new workspace or chat being set up, as a sheet over every tab.
    var creating: Creating?
    /// A spoken command under way, shown as a sheet over every tab.
    var voice: VoiceSession?
    /// A pull request a notification's Open PR asked for, shown as a
    /// sheet over every tab (`openPullRequest`).
    var pendingPullRequest: PullRequestRoute?
    /// A command asked for while the app was locked; the unlock runs it.
    struct PendingTalk { var words: String? }
    @ObservationIgnored var pendingTalk: PendingTalk?
    /// What the last command was about, so the next can say "it".
    @ObservationIgnored var voiceContext = VoiceContext()
    /// What each computer last offered a new workspace, by device, so a
    /// spoken command need not wait for the computers to answer again.
    @ObservationIgnored var voiceOptions: [String: NewOptions] = [:]
    /// A tab to switch to, from a Control or an intent; the root view
    /// shows it and clears it.
    var pendingTab: RootTab?
    /// Whether `pendingTab` opens at its root, as an agent's open does:
    /// the pages on top of it close. Cleared with `pendingTab`.
    var pendingTabRoot = false
    /// Something to tell the person once, such as a first prompt that
    /// did not go; the root view shows it and clears it.
    var notice: String?
    /// New workspaces computers are making in the background.
    var creations: [PendingCreation] = []
    var unsentIssuePrompts: [UnsentIssuePrompt] = []
    var issueLinks: [WorkspaceKey: IssueRoute] = [:]
    /// Counts every move between screens, so a workspace made in the
    /// background knows whether the person moved since asking. Nothing
    /// draws it.
    @ObservationIgnored var navigations = 0
    /// The alert's title for `notice`, when it is not a send that failed.
    var noticeTitle: String?
    /// What each chat's composer held when the person left it, kept
    /// until they come back, for as long as the app runs.
    var draftContext: [PaneKey: [DraftContext]] = [:]
    @ObservationIgnored var drafts: [PaneKey: ComposerDraft] = [:]
    /// The agent message whose suggested next message (`NextStep`) each
    /// chat's composer no longer offers: dismissed, edited, or sent. Kept
    /// for as long as the app runs.
    var spentNextSteps: [PaneKey: EntryId] = [:]

    private static func savedStartChoices() -> [String: StartChoice] {
        UserDefaults.standard.data(forKey: "startChoices")
            .flatMap { try? JSONDecoder().decode([String: StartChoice].self, from: $0) } ?? [:]
    }

    func startChoice(for agent: String) -> StartChoice {
        startChoices[agent] ?? StartChoice()
    }

    /// Changes what new chats with `agent` start with. Agents are few; a
    /// name past the bound is not kept, so the saved list stays small.
    func updateStart(for agent: String, _ change: (inout StartChoice) -> Void) {
        guard !agent.isEmpty, startChoices[agent] != nil || startChoices.count < 32 else { return }
        var choice = startChoice(for: agent)
        change(&choice)
        if choice != startChoices[agent] { startChoices[agent] = choice }
    }

    /// Notes `command`, sent to a chat with `agent`, as a pick new chats may
    /// follow, and returns what saves it once the chat took it. Requests
    /// finish in any order, so a pick the person has since replaced is not
    /// saved. `nil` when the command is not such a pick.
    func pickStart(_ command: ChatCommand, agent: String) -> (() -> Void)? {
        guard let setting = startChoice(for: agent).setting(of: command) else { return nil }
        let pick = startPicks.begin(agent: agent, setting: setting)
        return { [weak self] in
            guard let self, startPicks.isLatest(pick, agent: agent, setting: setting) else { return }
            updateStart(for: agent) { $0.follow(command) }
        }
    }

    /// Changes `setting` for new chats with `agent` directly, as the new tab
    /// row does. This is a pick too, so a slower one from a chat that is
    /// still on its way does not replace it.
    func chooseStart(_ setting: StartPicks.Setting, for agent: String, _ change: (inout StartChoice) -> Void) {
        _ = startPicks.begin(agent: agent, setting: setting)
        updateStart(for: agent, change)
    }

    /// Spotlight follows the app lock as soon as it changes, not at the
    /// next change to the chats.
    func appLockChanged() {
        spotlight.update(WidgetSummary.load())
    }

    /// The one model, for intents iOS runs in the app's process.
    static var current: AppModel?

    enum Shortcut { case home, newWorkspace, chat(Route), talk(saying: String? = nil) }

    /// Shows what a Control, an intent, or Spotlight asked for.
    func show(_ shortcut: Shortcut) {
        switch shortcut {
        case .home: pendingTab = .home
        case .newWorkspace: creating = .workspace(device: nil)
        case let .chat(route): pendingRoute = route
        case let .talk(words): talk(saying: words)
        }
    }

    /// Opens the voice sheet, listening, or with `words` already said.
    func talk(saying words: String? = nil) {
        // A locked app must not start listening behind its cover: this
        // waits for the unlock, which is why the Action button still works.
        if LockState.shared.hidesNames {
            pendingTalk = PendingTalk(words: words)
            return
        }
        guard voice == nil, !fleet.machines.isEmpty else { return }
        let session = VoiceSession(model: self)
        voice = session
        Task { await session.begin(saying: words) }
    }

    /// Native chats, then agents in terminal tabs that are not also one.
    private func voiceChats() -> [VoiceCatalog.Chat] {
        let chats = fleet.chatItems.map { item in
            VoiceCatalog.Chat(
                device: item.computer.device,
                pane: item.chat.pane,
                title: item.chat.title,
                computer: displayName(item.computer),
                question: item.question
            )
        }
        let panes = Set(chats.map(\.id))
        let terminals = fleet.agentTerminals.compactMap { item -> VoiceCatalog.Chat? in
            guard let pane = item.terminal.agentPane?.pane, !panes.contains("\(item.computer.device)/\(pane)") else { return nil }
            // A numbered tab cannot be told apart out loud; its workspace can.
            let title = Int(item.title) == nil ? item.title : item.workspace.label
            return VoiceCatalog.Chat(
                device: item.computer.device,
                pane: pane,
                title: title,
                computer: displayName(item.computer),
                terminal: true,
                terminalAgent: item.agent?.name
            )
        }
        return chats + terminals
    }

    /// What can be named out loud right now.
    func voiceCatalog() -> VoiceCatalog {
        VoiceCatalog(
            computers: fleet.machines.map { machine in
                let online = if case .online = machine.status { machine.home?.connected != false } else { false }
                return VoiceCatalog.Computer(
                    id: machine.id,
                    name: displayName(machine.computer),
                    online: online,
                    home: machine.home,
                    options: voiceOptions[machine.id]
                )
            },
            chats: voiceChats(),
            recentDevice: recentDevice,
            recentAgent: recentAgent
        )
    }
    let sessions: Sessions
    let tokens: ActivityTokens
    let privateRelays: PrivateRelays
    /// Settings' "Send test push", per computer.
    let pushTests: PushTests
    /// Settings' "Start Test Activity".
    let activityTest: ActivityTest
    let fleet: Fleet
    /// DigitalOcean server deployment, shared across sheets and Workspaces so
    /// a VM being created stays visible immediately even when the sheet hides.
    let serverDeploy = ServerDeployModel()
    /// The vault on this phone, shared by Settings > Vault and the chats'
    /// `:::secret` cards, and by every window, so its changes run one at a time.
    let vault = VaultStore.shared
    /// Signing agents' commits from this device.
    let signing = SigningStore()
    /// Pairing with the hosts each computer's Sheprd knows.
    let hostLinks: HostLinks
    /// This phone as a member of the person's fleet.
    let fleetMembership: FleetMembership
    let nearby = NearbyBrowser()
    /// The maintainer's message pinned at the top of Home.
    let announcements = Announcements()
    let collapsed = CollapsedStore()
    let tagFilter = TagFilterStore()
    let asking = AskAgent()
    let quick = QuickAsk()
    let agentScopeStore = AgentScopeStore()
    let shortcuts = ShortcutStore()
    /// Agents on paired computers driving the app, where each is allowed.
    let agents: AgentControl
    let termKeys = TermKeyStore()
    let bluetooth = NearbyBluetooth()
    /// Bluetooth presence with the computers that have it on.
    let presence = PresenceCentral()
    /// What each chat did during the phone's stay near its computer
    /// (`OpenNearbyModel`), kept beyond any one chat screen.
    var openNearby = NearbyVisits<Fingerprint, PaneKey>()
    private let spotlight = SpotlightChats()
    /// Nearby computers the person closed the card for, this launch.
    var dismissedNearby: Set<String> = []
    /// Connection notices the person closed, until each computer is online
    /// again (`LinkNotice`).
    var dismissedNotices: Set<LinkNotice.Key> = []
    private let paths = NWPathMonitor()
    private(set) var networkUnavailable = false

    init() {
        let sessions = Sessions()
        self.sessions = sessions
        tokens = ActivityTokens(sessions: sessions)
        privateRelays = PrivateRelays(sessions: sessions)
        pushTests = PushTests(sessions: sessions, tokens: tokens)
        activityTest = ActivityTest(tokens: tokens)
        fleet = Fleet(sessions: sessions)
        agents = AgentControl()
        hostLinks = HostLinks(sessions: sessions)
        fleetMembership = FleetMembership(sessions: sessions)
        var loaded = false
        do {
            computers = try ComputerStore.load()
            loaded = true
        } catch {
            log.error("Could not read the paired computers: \(error.localizedDescription, privacy: .public)")
            message = error.localizedDescription
        }
        // Property observers do not run during `init`.
        tokens.computers = computers
        fleet.agentsAllowed = { [agents] in agents.allows($0) }
        fleet.sync(computers)
        // Every relay a paired computer named is kept, so it is there to
        // pick from, and to dial, when that computer cannot be asked.
        var relays = savedRelays
        let named = computers.compactMap(\.relay).flatMap(\.relays)
        // Which old relays were typed is decided only against the paired
        // computers: read wrong, every relay would look typed.
        if loaded {
            relays.settle(named: Set(named))
            relays.keepRemoved(named: Set(named))
        }
        relays.learn(named)
        keep(relays)
        // Unchanged, the property's observer did not run.
        fleet.savedRelays = savedRelays.dialing
        presence.onAddresses = { [weak self] fingerprint, origins in self?.update(fingerprint, origins: origins) }
        fleet.onRelay = { [weak self] device, record in self?.setRelay(device, record) }
        // Back in range after iOS relaunched the app: tokens may be stale.
        presence.onWake = { [weak self] in
            guard let self else { return }
            Task { await self.tokens.sync() }
        }
        presence.computers = computers
        hostLinks.computers = { [weak self] in self?.computers ?? [] }
        hostLinks.onPaired = { [weak self] in self?.add($0) }
        fleetMembership.computers = { [weak self] in self?.computers ?? [] }
        fleetMembership.links = fleet
        fleetMembership.onLinked = { [weak self] in self?.add($0) ?? false }
        tokens.relayOrigin = { [weak fleet] device in fleet?.relayOrigin(device) }
        privateRelays.computers = { [weak self] in self?.computers ?? [] }
        privateRelays.relayOrigin = { [weak fleet] device in fleet?.relayOrigin(device) }
        fleet.onOnline = { [weak self] computer in
            self?.tokens.online(computer)
            self?.privateRelays.online(computer)
            self?.hostLinks.check(computer)
            self?.fleetMembership.online(computer)
        }
        fleet.onTags = { [weak self] in self?.tagsArrived($0, for: $1) }
        fleet.onDrive = { [weak self] id, command, computer in
            guard let self else { return }
            agents.perform(id, command, from: computer, model: self)
        }
        fleet.onTagsAnswer = { [weak self] in self?.tagsAnswered($0, for: $1) }
        shortcuts.perform = { [weak fleet] actions in
            for action in actions {
                switch action {
                case let .fetch(device): fleet?.fetchShortcuts(from: device)
                case let .offer(copy, device): fleet?.offerShortcuts(copy, to: device)
                }
            }
        }
        fleet.onShortcutsReported = { [shortcuts] in shortcuts.reported($0, by: $1) }
        fleet.onShortcuts = { [shortcuts] in shortcuts.received($0, offered: $1, from: $2) }
        fleet.onShortcutsFetchFailed = { [shortcuts] in shortcuts.fetchFailed($0) }
        fleet.onOffline = { [shortcuts] in shortcuts.offline($0) }
        fleet.onSummary = { [weak self, spotlight] in
            let summary = WidgetSummary.load()
            spotlight.update(summary)
            WatchLink.shared.publish(summary)
            if let self {
                var snapshots: [String: [ShareOptionsCache.CachedWorkspace]] = [:]
                for machine in self.fleet.machines {
                    if let home = machine.home {
                        snapshots[machine.computer.fingerprint.hex] = home.workspaces.map(
                            ShareOptionsCache.CachedWorkspace.init(workspace:)
                        )
                    }
                }
                ShareOptionsCache.recordWorkspaces(snapshots)
            }
        }
        // At launch too: Spotlight may hold chats from before the lock.
        spotlight.update(WidgetSummary.load())
        WatchLink.shared.start()
        paths.pathUpdateHandler = { [weak self] path in
            let unavailable = path.status == .unsatisfied
            Task { @MainActor in
                self?.networkUnavailable = unavailable
                self?.fleet.networkChanged()
            }
        }
        paths.start(queue: .main)
    }

    /// The computers the lists show: the paired ones, or the demo's while
    /// it runs. Settings and pairing still read `computers`.
    var shownComputers: [Computer] { fleet.demo ? DemoFleet.computers : computers }

    /// Whether there is anything to list: a paired computer or the demo.
    /// Until then the app shows only its offer to install, pair, or explore
    /// the demo, with no search, buttons, or tabs leading nowhere.
    var hasComputers: Bool { !shownComputers.isEmpty }

    /// Shows the demo's made-up computers until one is paired (`DemoFleet`).
    func startDemo() {
        guard computers.isEmpty else { return }
        fleet.startDemo()
    }

    func endDemo() {
        fleet.endDemo()
        fleet.sync(computers)
    }

    /// Keeps `computer`; whether it was saved.
    @discardableResult
    func add(_ computer: Computer) -> Bool {
        var computer = computer
        computer.carryTags(from: computers)
        // A computer is its CA: pairing the same CA (or the same device id)
        // again replaces the old record. Names are display only.
        computers.removeAll { $0.fingerprint == computer.fingerprint || $0.device == computer.device }
        computers.append(computer)
        let saved = save()
        learnRelays(of: computer.relay)
        Task { await AppDelegate.enableAlerts() }
        Task { await tokens.sync(only: computer.fingerprint) }
        hostLinks.check(computer, force: true)
        // A computer in a fleet offers joining it.
        if computer.via == nil { Task { await fleetMembership.check(computer) } }
        return saved
    }

    /// Adds a newly deployed cloud server, saving its relay first (so the new
    /// link's proxy starts once), clearing any filter that would hide it, and
    /// leaving it expanded in Workspaces.
    @discardableResult
    func addDeployedServer(_ computer: Computer, relayURL: String?) -> Bool {
        if let relayURL {
            _ = addRelay(relayURL)
        }
        let saved = add(computer)
        collapsed.computers.forget(computer.device)
        if !tagFilter.shown(among: shownComputers).contains(computer.device) {
            tagFilter.tag = nil
            tagFilter.device = nil
        }
        return saved
    }

    /// Turns Bluetooth presence on or off for one computer.
    func setPresence(_ on: Bool, for computer: Computer) {
        guard let index = computers.firstIndex(where: { $0.device == computer.device }) else { return }
        computers[index].presence = on
        save()
    }

    /// Replaces one computer's tags.
    func setTags(_ tags: [String], for computer: Computer) {
        guard let index = computers.firstIndex(where: { $0.device == computer.device }) else { return }
        computers[index].tags = tags
        computers[index].tagsUpdatedMs = UInt64(Date.now.timeIntervalSince1970 * 1000)
        save()
        // An edit made away from the computer goes when its home next arrives.
        fleet.offerTags(for: computers[index])
    }

    /// What stands after this phone offered tags, which replaces its copy
    /// even when older: a fast clock here is why they may be.
    private func tagsAnswered(_ remote: Home.Tags, for computer: Computer) {
        guard let index = computers.firstIndex(where: { $0.device == computer.device }),
              computers[index].tagsUpdatedMs == computer.tagsUpdatedMs else { return }
        computers[index].adopt(remote)
        save()
    }

    /// The tags `computer` keeps, as its home or an answer reports them.
    private func tagsArrived(_ remote: Home.Tags, for computer: Computer) {
        guard let index = computers.firstIndex(where: { $0.device == computer.device }) else { return }
        switch ComputerTags.step(for: computers[index], remote: remote) {
        case .none: break
        case .adopt:
            computers[index].adopt(remote)
            save()
        case .send: fleet.offerTags(for: computers[index])
        }
    }

    /// How this phone reaches a computer through its relays, once sent.
    private func setRelay(_ device: String, _ record: RelayRecord?) {
        guard let index = computers.firstIndex(where: { $0.device == device }),
              computers[index].relay != record
        else { return }
        // The highest fleet record checked for it stays, so a lagging
        // computer cannot roll it back to an older one.
        computers[index].relay = record?.keepingSignedRev(of: computers[index].relay)
        save()
        learnRelays(of: record)
    }

    private static func loadRelays() -> SavedRelays {
        UserDefaults.standard.data(forKey: relaysKey)
            .flatMap { try? JSONDecoder().decode(SavedRelays.self, from: $0) } ?? SavedRelays()
    }

    /// Replaces the kept relays, when they changed; the property saves
    /// them and hands them to the fleet.
    private func keep(_ relays: SavedRelays) {
        guard relays != savedRelays else { return }
        savedRelays = relays
    }

    /// Keeps the relays a computer named over a path the phone trusted.
    private func learnRelays(of record: RelayRecord?) {
        guard let record else { return }
        var relays = savedRelays
        relays.learn(record.relays)
        keep(relays)
    }

    /// Keeps the relay typed in Settings, and says what became of it.
    func addRelay(_ text: String) -> SavedRelays.Added {
        var relays = savedRelays
        let added = relays.add(text)
        keep(relays)
        return added
    }

    /// Commit the address only once its private token has been saved.
    func addRelay(_ text: String, token: String) throws -> SavedRelays.Added {
        var relays = savedRelays
        let added = relays.add(text)
        switch added {
        case .invalid, .full: return added
        case .added, .known:
            guard let relay = RelayEndpoint(text) else { return .invalid }
            try privateRelays.set(token, for: relay)
        }
        keep(relays)
        return added
    }

    /// Forgets a relay. One a paired computer names is remembered as
    /// removed, so it is neither learned again nor dialed for that
    /// computer until the user types it back.
    func removeRelay(_ relay: RelayEndpoint) throws {
        // Its computers stop listening there for this phone too.
        try privateRelays.remove(relay)
        var relays = savedRelays
        if computers(naming: relay).isEmpty {
            relays.remove(relay)
        } else {
            relays.drop(relay)
        }
        keep(relays)
    }

    /// The same label in Settings and the session share picker.
    func savedRelayLabel(for relay: RelayEndpoint) -> RelayLabel? {
        computers(naming: relay).lazy.compactMap { $0.relay?.label(for: relay) }.first
    }

    /// The paired computers that said they listen on `relay`.
    func computers(naming relay: RelayEndpoint) -> [Computer] {
        computers.filter { $0.relay?.relays.contains(relay) == true }
    }

    /// Addresses a computer sent over Bluetooth, sealed to this phone.
    private func update(_ fingerprint: Fingerprint, origins: [String]) {
        guard let index = computers.firstIndex(where: { $0.fingerprint == fingerprint }) else { return }
        let merged = Presence.merged(known: computers[index].origins, received: origins)
        guard merged != computers[index].origins else { return }
        computers[index].origins = merged
        save()
        fleet.networkChanged()
    }

    func forget(_ computer: Computer) {
        privateRelays.forget(computer)
        creations.removeAll { $0.device == computer.device && $0.issue != nil }
        draftContext = draftContext.filter { $0.key.device != computer.device }
        Task { await FileDraftStore.shared.forget(computer.device) }
        computers.removeAll { $0.device == computer.device }
        save()
        if ownRecentWorkspace?.device == computer.device { ownRecentWorkspace = nil }
        try? NotifyKey.forget(computer.fingerprint)
        if ActivityGrouping.shared(for: computer.fingerprint) {
            Task { await tokens.groupingChanged(sharedChanged: true) }
        }
        hostLinks.forget(computer)
        collapsed.computers.forget(computer.device)
        shortcuts.offline(computer.device)
        Task { await sessions.forget(computer) }
        Task { await GitHubReads.reader.tokens.forget(lender: computer.device) }
    }

    /// Saves the paired computers; whether that landed.
    @discardableResult
    private func save() -> Bool {
        do {
            try ComputerStore.save(computers)
            return true
        } catch {
            log.error("Could not save the paired computers: \(error.localizedDescription, privacy: .public)")
            message = error.localizedDescription
            return false
        }
    }

    /// Whether the person is reading the chat or terminal of `pane` on the
    /// computer whose CA has the hex fingerprint `computer`: a screen shows
    /// it and the app lock does not cover it.
    func shows(computer: String, pane: String) -> Bool {
        guard !LockState.shared.hidesNames,
              let fingerprint = Fingerprint(computer),
              let device = computers.first(where: { $0.fingerprint == fingerprint })?.device
        else { return false }
        return fleet.shows(PaneKey(device: device, pane: pane))
    }

    /// Opens a Live Activity's or notification's link in the app. When a
    /// question notification carried the full `question`, seeds it on the
    /// chat so the sheet shows at once before the computer answers.
    func open(_ url: URL, question: Permission? = nil) {
        guard let link = ChatLink(url: url) else { return }
        // The test activity this phone started on itself opens no chat.
        guard link.computerId != SelfTestPush.sender else { return }
        guard let fingerprint = link.fingerprint,
              let computer = computers.first(where: { $0.fingerprint == fingerprint })
        else {
            message = "\(link.computer.isEmpty ? "That computer" : link.computer) is not paired with this phone."
            return
        }
        // An agent in a plain terminal alerts too, and opens its terminal,
        // even before this phone has heard of a new one. When the computer
        // shows its conversation as a chat, links open the chat view even if
        // an older daemon's alert or Live Activity carried `terminal: true`.
        let terminal = fleet.terminalItems.first { $0.computer.device == computer.device && $0.terminal.panes.contains { $0.pane == link.pane } }
        let chat = fleet.chatItems.first { $0.computer.device == computer.device && $0.chat.pane == link.pane }
        let route = Self.route(for: link, device: computer.device, terminal: terminal, chat: chat)
        if case let .chat(key, _) = route, let question {
            fleet.seedQuestion(question, for: key)
        }
        pendingRoute = route
    }

    static func route(for link: ChatLink, device: String, terminal: TerminalItem?, chat: ChatItem?) -> Route {
        let key = PaneKey(device: device, pane: link.pane)
        if let terminal {
            if terminal.terminal.opensAsChat(pane: link.pane) || !link.terminal {
                let title = terminal.agent?.pane == link.pane
                    ? terminal.title
                    : terminal.terminal.panes.first { $0.pane == link.pane }?.label ?? terminal.terminal.label
                return .chat(key, title: title)
            }
            return .term(key, title: terminal.terminal.label)
        }
        if link.terminal {
            return .term(key, title: "Terminal")
        }
        return .chat(key, title: chat?.chat.title ?? "Chat")
    }

    /// The computers nearby whose pairing dialog is open now, by
    /// fingerprint, as one can be found over both routes. A dismissed offer
    /// stays dismissed only while it is here: one that closes and opens its
    /// dialog again offers again.
    var offeredNearby: Set<String> {
        Set((nearby.computers + bluetooth.computers).filter(\.pairing).map(\.fingerprintPrefix))
    }

    /// A computer nearby with its pairing dialog open that this phone has
    /// not paired, for the proximity card and its banner.
    var nearbyOffer: NearbyComputer? {
        // The network first when a computer is found both ways: it is faster.
        (nearby.computers + bluetooth.computers).first { candidate in
            candidate.pairing && !dismissedNearby.contains(candidate.fingerprintPrefix)
                && !computers.contains { candidate.matches($0.fingerprint) }
        }
    }

    /// The name to show for `computer`: its own, plus the start of its
    /// fingerprint when another paired computer has the same name.
    func displayName(_ computer: Computer) -> String {
        shownComputers.displayName(of: computer)
    }

    /// The paired computer that vouched for `computer`, for one paired
    /// through another.
    func vouching(_ computer: Computer) -> Computer? {
        guard let via = computer.via else { return nil }
        return computers.first { $0.fingerprint == via }
    }

    /// The paired computer an activity names by fingerprint, if any.
    func computer(for facts: ChatActivityFacts) -> Computer? {
        guard let fingerprint = facts.fingerprint else { return nil }
        return computers.first { $0.fingerprint == fingerprint }
    }

    #if DEBUG
    /// Where the sample activity is, for Settings: iOS shows activities
    /// only outside the app, so the button says what happened.
    var sampleStatus: String?

    /// Starts a local activity with sample content and plays it through a
    /// few steps to done, to check the layouts and updates on a device
    /// without any push. Its content is plain, so it shows the sealed
    /// cover while the push relay is on.
    func startSample() {
        let facts = ChatActivityFacts(
            computer: computers.first?.name ?? "studio",
            computerId: computers.first?.fingerprint.hex ?? String(repeating: "0", count: 64),
            workspace: "sheprd",
            chatTitle: "split tests",
            agent: "Codex",
            pane: "sample"
        )
        let state = ChatActivityState(
            phase: .working,
            step: "Writing mockups/index.html",
            startedAt: Date().addingTimeInterval(-250),
            planDone: 2,
            planTotal: 4,
            working: 2,
            waiting: 1
        )
        let id: String
        do {
            id = try Activity.request(
                attributes: ChatActivityAttributes(facts: facts),
                content: .init(state: .plain(state), staleDate: nil)
            ).id
        } catch {
            sampleStatus = "Could not start: \(error.localizedDescription)"
            return
        }
        sampleStatus = "Started. Go to the Home Screen or lock the phone: it shows in the Dynamic Island and on the Lock Screen, and updates every few seconds."
        // The app is suspended soon after it leaves the screen, which is
        // when the activity shows; the updates need the background time.
        let background = UIApplication.shared.beginBackgroundTask(withName: "Sample activity")
        Task { [weak self] in
            await Self.playSample(id, from: state)
            self?.sampleStatus = "Finished. It leaves the Lock Screen in a minute."
            UIApplication.shared.endBackgroundTask(background)
        }
    }

    /// Steps the sample activity `id` through a few updates, then ends it.
    private nonisolated static func playSample(_ id: String, from start: ChatActivityState) async {
        var state = start
        for (index, step) in ["Running cargo test", "Fixing split_tests.rs", "Running just ci"].enumerated() {
            try? await Task.sleep(for: .seconds(5))
            state.step = step
            state.planDone = min(3 + index, 4)
            await Activity<ChatActivityAttributes>.activities.first { $0.id == id }?.update(.init(state: .plain(state), staleDate: nil))
        }
        try? await Task.sleep(for: .seconds(5))
        state.phase = .finished
        state.summary = "Split the tests into four files; just ci passes."
        state.working = 1
        await Activity<ChatActivityAttributes>.activities.first { $0.id == id }?
            .end(.init(state: .plain(state), staleDate: nil), dismissalPolicy: .after(.now + 60))
    }
    #endif
}
