import Foundation
import Observation
import SheprdRemoteCore

/// A chat's plan credit, read from its computer while the chat is open:
/// when it opens, when its model, thinking level, or answering changes,
/// a pause after the draft changes while the chat is idle, and otherwise
/// every `every`. A failed read keeps what was read. A 404, from a computer
/// too old to answer or a chat briefly gone while its computer restarts,
/// shows nothing and waits `afterMissing` before timed reads try again; the
/// chat reopening or changing reads at once. Demo and sample chats show
/// `DemoData`'s numbers.
@MainActor
@Observable
final class ChatCreditFeed {
    /// The last good read; nil while nothing is known.
    private(set) var credit: ChatCredit?
    /// The suggestion the person just used, hidden while its switch lands.
    private(set) var spent = CreditDismissal()

    /// The suggestion to show, unless it was just used.
    var suggestion: ChatCredit.Suggestion? {
        guard let suggestion = credit?.suggestion,
              !spent.hides(suggestion, model: trigger?.model, now: .now)
        else { return nil }
        return suggestion
    }

    /// The pause after typing before the draft is read.
    static let draftPause: Duration = .milliseconds(600)
    /// How often an open chat reads its credit again with nothing changed.
    static let every: Duration = .seconds(30)
    /// How long timed and draft reads wait after a 404.
    static let afterMissing: Duration = .seconds(5 * 60)

    @ObservationIgnored private let key: PaneKey
    @ObservationIgnored private weak var model: AppModel?
    // Read by `suggestion`, so a model change redraws it.
    private var trigger: ChatCreditTrigger?
    @ObservationIgnored private var draft = ""
    @ObservationIgnored private var reading: Task<Void, Never>?
    @ObservationIgnored private var pause: Task<Void, Never>?
    @ObservationIgnored private var ticking: Task<Void, Never>?
    @ObservationIgnored private var readAt: ContinuousClock.Instant?
    /// When the computer last answered 404.
    @ObservationIgnored private var missingAt: ContinuousClock.Instant?

    init(key: PaneKey) {
        self.key = key
    }

    /// Whether the chat's numbers are made up here rather than read.
    private var demo: Bool { key.device == PaneKey.sample.device || DemoFleet.owns(key.device) }

    func start(model: AppModel) {
        self.model = model
        missingAt = nil
        ticking?.cancel()
        ticking = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: Self.every)
                guard let self, !Task.isCancelled else { return }
                if let readAt = self.readAt, ContinuousClock.now - readAt < Self.every { continue }
                self.read()
            }
        }
    }

    /// The chat closed: nothing more is read, and a read under way stops.
    func stop() {
        for task in [reading, pause, ticking] { task?.cancel() }
        reading = nil
        pause = nil
        ticking = nil
        trigger = nil
        model = nil
    }

    /// The chat's model, thinking level, or answering changed: reads again
    /// at once.
    func update(_ next: ChatCreditTrigger) {
        guard next != trigger else { return }
        trigger = next
        pause?.cancel()
        read(force: true)
    }

    /// The composer's draft changed: reads again after a pause, while the
    /// chat is idle, so a light or deep task can be suggested.
    func draftChanged(_ text: String) {
        guard text != draft else { return }
        draft = text
        guard trigger?.working == false else { return }
        pause?.cancel()
        pause = Task { [weak self] in
            try? await Task.sleep(for: Self.draftPause)
            guard !Task.isCancelled else { return }
            self?.read()
        }
    }

    /// Use was tapped: the suggestion goes at once, before the chat
    /// shows the new choice.
    func used(_ suggestion: ChatCredit.Suggestion) {
        spent.used(suggestion, model: trigger?.model, at: .now)
    }

    /// Reads the credit; `force` reads even within `afterMissing` of a 404.
    private func read(force: Bool = false) {
        guard let model, trigger != nil else { return }
        if !force, let missingAt, ContinuousClock.now - missingAt < Self.afterMissing { return }
        // Only an idle chat's draft is read; one answering gets no suggestion.
        let draft = trigger?.working == true ? "" : draft
        readAt = .now
        if demo {
            credit = DemoData.chatCredit(draft: draft)
            return
        }
        reading?.cancel()
        let key = key
        reading = Task { [weak self] in
            do {
                let credit = try await model.fleet.call(key.device) { client, token in
                    try await client.chatCredit(pane: key.pane, draft: draft, bearer: token)
                }
                guard !Task.isCancelled else { return }
                self?.missingAt = nil
                self?.credit = credit
            } catch RemoteError.status(404, _) {
                self?.missingAt = .now
                self?.credit = nil
            } catch {
                // Offline, cancelled, or refused: what was read stands.
            }
        }
    }
}
