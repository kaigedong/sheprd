import Observation
import SheprdRemoteCore
import SwiftUI

/// Watches `ChatStore` and `Fleet` outside SwiftUI so `ChatScreen`,
/// `ChatDocument`, and `Composer` only re-evaluate when a chrome property
/// (title, subtitle, toolbar badges, working status, composer config, or
/// active question) actually changes — never on `transcript.clients` ticks,
/// streaming text chunks, or unrelated computer status reports.
@MainActor
@Observable
final class ChatScreenObserver {
    struct WorkspacePill: Equatable {
        let id: String
        let label: String
    }

    struct ComposerKey: Equatable {
        let readOnly: Bool
        let agent: String
        let draft: Draft?
        let isWorking: Bool
        let commands: [SlashCommand]
        let hasModel: Bool
        let nextStep: NextStep.Offer?
    }

    private(set) var hasTranscript = false
    private(set) var problem: String?
    private(set) var stale = true
    private(set) var name: String
    private(set) var subtitle = ""
    private(set) var promptCount = 0
    private(set) var runningActivities = 0
    private(set) var usagePercent: Int?
    private(set) var isWorking = false
    private(set) var workingTools: [Tool] = []
    private(set) var turnStartedMs: UInt64?
    private(set) var activeQuestion: Permission?
    private(set) var auth: AuthPrompt?
    private(set) var workspacePill: WorkspacePill?
    /// The pull request of the branch the workspace has out, with the
    /// state the computer's badge gives it.
    private(set) var branchPullRequest: Home.PullRequest?
    private(set) var computer: Computer?
    private(set) var terminal: TerminalItem?
    private(set) var favoriteTarget: FavoriteTarget?
    private(set) var backendName: String?
    /// Snapshot handed to `Composer`, updated only when `ComposerKey` changes.
    private(set) var composerTranscript: Transcript?
    /// The chat's plan credit, for the composer and the Session sheet.
    let credit: ChatCreditFeed

    @ObservationIgnored private var composerKey: ComposerKey?
    @ObservationIgnored private var dismissedQuestion: PermissionId?
    @ObservationIgnored private var lastPushedGeneration = 0
    @ObservationIgnored private var lastLearnedChoices: [OfferedMode]?
    /// The chat is in front, with nothing over it: what a quick question
    /// found opens only then, and waits for it otherwise.
    @ObservationIgnored var reading = false {
        didSet { if reading, !oldValue { refresh() } }
    }
    @ObservationIgnored private var queued = false
    @ObservationIgnored private var active = false
    @ObservationIgnored private weak var store: ChatStore?
    @ObservationIgnored private weak var model: AppModel?
    @ObservationIgnored private let key: PaneKey
    @ObservationIgnored private let fallbackTitle: String

    init(key: PaneKey, fallbackTitle: String) {
        self.key = key
        self.fallbackTitle = fallbackTitle
        self.name = fallbackTitle
        credit = ChatCreditFeed(key: key)
    }

    func attach(store: ChatStore, model: AppModel) {
        self.store = store
        self.model = model
        active = true
        credit.start(model: model)
        refresh()
    }

    func detach() {
        active = false
        queued = false
        store = nil
        credit.stop()
    }

    func dismissActiveQuestion() {
        dismissedQuestion = activeQuestion?.id
        refresh()
    }

    private func scheduleRefresh() {
        guard active, !queued else { return }
        queued = true
        Task { @MainActor [weak self] in
            guard let self, self.queued, self.active else { return }
            self.refresh()
        }
    }

    private struct Snapshot {
        var workspacePill: WorkspacePill?
        var branchPullRequest: Home.PullRequest?
        var computer: Computer?
        var terminal: TerminalItem?
        var favoriteTarget: FavoriteTarget?
        var name: String
        var backendName: String?
        var problem: String?
        var stale: Bool
        var olderPrompts: Int
        var raw: Transcript?
        var live: Transcript?
        var pushedQuestion: Permission?
        var pushGen: Int
        var reopenedQuestion: PermissionId?
        var pushedAnswered: Bool
    }

    private func refresh() {
        queued = false
        guard active, let store, let model else { return }
        let fleet = model.fleet
        let key = key
        let fallbackTitle = fallbackTitle

        // Read ONLY external observable state inside `withObservationTracking`
        // so mutating our own published properties never retriggers tracking.
        let snap: Snapshot = withObservationTracking {
            let isSample = key.device == "sample"
            let item: ChatItem? = isSample ? nil : fleet.chatItems.first { $0.key == key }
            let term: TerminalItem? = (isSample || item != nil)
                ? nil
                : fleet.terminalItems.first {
                    $0.computer.device == key.device && $0.terminal.panes.contains { $0.pane == key.pane }
                }
            let raw = store.transcript
            let live = raw.map { fleet.chat($0, for: key) }
            let pushed = store.pushedQuestion
            let pushedAnswered = pushed.map { fleet.pending.answered(key, permission: $0.id) } ?? false
            let name: String = if let title = item?.chat.title {
                title
            } else if let term {
                if term.agent?.pane == key.pane {
                    term.title
                } else {
                    term.terminal.panes.first { $0.pane == key.pane }?.label ?? term.terminal.label
                }
            } else {
                fallbackTitle
            }
            let favoriteTarget: FavoriteTarget? = if let item {
                FavoriteTarget(key: item.key, favorite: item.chat.favorite == true)
            } else if let term, let pane = term.agent?.pane {
                FavoriteTarget(key: PaneKey(device: term.computer.device, pane: pane), favorite: term.agent?.favorite == true)
            } else {
                nil
            }
            return Snapshot(
                workspacePill: (item?.workspace ?? term?.workspace).map { WorkspacePill(id: $0.id, label: $0.label) },
                branchPullRequest: (item?.workspace ?? term?.workspace)?.pullRequest,
                computer: item?.computer ?? term?.computer,
                terminal: term,
                favoriteTarget: favoriteTarget,
                name: name,
                backendName: item?.chat.backendName,
                problem: store.problem,
                stale: store.stale,
                olderPrompts: ChatTurns.promptCount(in: store.history.entries),
                raw: raw,
                live: live,
                pushedQuestion: pushed,
                pushGen: store.pushedQuestionGeneration,
                reopenedQuestion: store.reopenedQuestion,
                pushedAnswered: pushedAnswered
            )
        } onChange: { [weak self] in
            Task { @MainActor in self?.scheduleRefresh() }
        }

        if snap.pushGen != lastPushedGeneration {
            lastPushedGeneration = snap.pushGen
            if let reopened = snap.reopenedQuestion, dismissedQuestion == reopened {
                dismissedQuestion = nil
            }
        }

        if workspacePill != snap.workspacePill { workspacePill = snap.workspacePill }
        if branchPullRequest != snap.branchPullRequest { branchPullRequest = snap.branchPullRequest }
        if computer?.device != snap.computer?.device || computer?.name != snap.computer?.name {
            computer = snap.computer
        }
        if terminal?.id != snap.terminal?.id
            || terminal?.needsYou != snap.terminal?.needsYou
            || terminal?.terminal.label != snap.terminal?.terminal.label
            || terminal?.agent?.pane != snap.terminal?.agent?.pane {
            terminal = snap.terminal
        }
        if favoriteTarget != snap.favoriteTarget { favoriteTarget = snap.favoriteTarget }
        if name != snap.name { name = snap.name }
        if backendName != snap.backendName { backendName = snap.backendName }
        if problem != snap.problem { problem = snap.problem }
        if stale != snap.stale { stale = snap.stale }

        // Compute notification-pushed questions even before the transcript loads,
        // so tapping a push notification while the computer reconnects still
        // presents the question sheet.
        let nextQuestion: Permission? = if let pushed = snap.pushedQuestion,
                                           pushed.id != dismissedQuestion,
                                           !snap.pushedAnswered {
            pushed
        } else {
            snap.live?.permissions.first(where: { $0.id != dismissedQuestion })
        }
        if activeQuestion?.id != nextQuestion?.id { activeQuestion = nextQuestion }

        guard let raw = snap.raw, let live = snap.live else {
            if hasTranscript { hasTranscript = false }
            if auth != nil { auth = nil }
            if composerTranscript != nil { composerTranscript = nil; composerKey = nil }
            return
        }

        if !hasTranscript { hasTranscript = true }
        if auth != live.auth { auth = live.auth }
        if reading { model.followAnswer(in: live, of: key) }

        let offered = StartChoice.offered(in: raw)
        if offered != lastLearnedChoices {
            lastLearnedChoices = offered
            model.updateStart(for: raw.agent) { $0.learn(from: raw) }
        }

        let nextSubtitle = Self.sessionLine(live)
        if subtitle != nextSubtitle { subtitle = nextSubtitle }

        let nextPrompts = snap.olderPrompts + ChatTurns.promptCount(in: raw.entries)
        if promptCount != nextPrompts { promptCount = nextPrompts }

        let nextRunning = raw.runningActivities
        if runningActivities != nextRunning { runningActivities = nextRunning }

        let nextUsage = raw.usage?.percent
        if usagePercent != nextUsage { usagePercent = nextUsage }

        let nextWorking = live.status == .working
        if isWorking != nextWorking { isWorking = nextWorking }
        if nextWorking {
            let tools: [Tool] = (ChatTurn.split(live.entries).last ?? []).compactMap { entry in
                if case let .tool(tool) = entry.kind { tool } else { nil }
            }
            if workingTools != tools { workingTools = tools }
            let started = live.turn?.startedMs
            if turnStartedMs != started { turnStartedMs = started }
        } else {
            if !workingTools.isEmpty { workingTools = [] }
            if turnStartedMs != nil { turnStartedMs = nil }
        }

        let nextComposerKey = ComposerKey(
            readOnly: live.readOnly,
            agent: live.agent,
            draft: live.draft,
            isWorking: live.status == .working,
            commands: live.commands,
            hasModel: live.options.contains { $0.category == .model },
            nextStep: NextStep.offer(in: live)
        )
        // A terminal agent's composer types into its terminal: no credit.
        if snap.terminal == nil { credit.update(ChatCreditTrigger(live)) }

        if composerKey != nextComposerKey {
            composerKey = nextComposerKey
            composerTranscript = live
        }
    }

    private static func sessionLine(_ transcript: Transcript) -> String {
        let model = transcript.options.first { $0.category == .model }.map(currentName)
        let effort = transcript.options.first { $0.category == .thoughtLevel }.map(currentName)
        let mode = transcript.modes.flatMap { modes in modes.available.first { $0.id == modes.current }?.name }
        return [model, effort, mode].compactMap { $0 }.joined(separator: " · ")
    }

    private static func currentName(_ option: ConfigOption) -> String {
        switch option.kind {
        case let .select(choices, current): choices.first { $0.id == current }?.name ?? current
        case let .toggle(current): current ? "On" : "Off"
        }
    }
}
