import Observation
import SheprdFleetLog
import SheprdRemoteCore
import SwiftUI
import UIKit

/// Chrome state published by `ChatTableController` to the SwiftUI overlays
/// (`PinnedPrompt`, jump-to-bottom button) only when a value actually flips,
/// so scrolling never triggers SwiftUI layout passes.
@MainActor
@Observable
final class ChatChromeState {
    private(set) var away = false
    private(set) var findingMessage = false
    private(set) var promptAbove = false
    private(set) var topBarsHidden = false
    /// The latest prompt as pinned: a brief's goal alone.
    private(set) var latestPrompt: String?
    /// The latest prompt whole, a brief included, as the prompt panel shows it.
    private(set) var latestPromptFull: String?
    private(set) var latestTurnId: EntryId?
    @ObservationIgnored weak var controller: ChatTableController?

    func update(away: Bool, promptAbove: Bool, topBarsHidden: Bool) {
        if self.away != away { self.away = away }
        if self.promptAbove != promptAbove { self.promptAbove = promptAbove }
        if self.topBarsHidden != topBarsHidden { self.topBarsHidden = topBarsHidden }
    }

    /// Navigation can precede the first snapshot on a cold subscription.
    func reveal(_ target: ChatJumps.Target, in store: ChatStore, shownTurns: Binding<Int>) async -> Bool {
        var previous: [Entry]?
        var previousID: EntryId?
        defer { findingMessage = false }
        for attempt in 0..<50 {
            guard !Task.isCancelled else { return false }
            if attempt == 2 { findingMessage = true }
            if let transcript = store.transcript {
                let id = target.resolve(in: transcript)
                if controller?.scrollToResponse(id) == true { return true }
                if previousID != id || previous != transcript.entries {
                    previous = transcript.entries
                    previousID = id
                    shownTurns.wrappedValue = TurnFilterState.expandedShownTurns(
                        current: shownTurns.wrappedValue, allTurns: ChatTurns.split(transcript.entries), jumpingTo: id
                    )
                }
            }
            try? await Task.sleep(for: .milliseconds(100))
        }
        return false
    }

    func showTopBars() {
        controller?.showTopBars()
    }

    func updateLatest(prompt: String?, full: String?, turnId: EntryId?) {
        if latestPrompt != prompt { latestPrompt = prompt }
        if latestPromptFull != full { latestPromptFull = full }
        if latestTurnId != turnId { latestTurnId = turnId }
    }

    /// A prompt's plain text as pinned, a brief's goal alone, and whole.
    nonisolated static func prompt(_ text: String, brief: Bool) -> (pinned: String, full: String) {
        let full = String(InlineMarkdown.plainSized(PastedEnvelope.unwrap(text)).characters)
        guard brief else { return (full, full) }
        return (String(InlineMarkdown.plainSized(BriefOutline(text).goal).characters), full)
    }

    func scrollToBottom(animated: Bool) {
        controller?.scrollToBottom(animated: animated)
    }

    func scrollToPrompt(_ turnId: EntryId, animated: Bool = true) {
        controller?.scrollToPrompt(turnId, animated: animated)
    }
}
