import SheprdRemoteCore
import SwiftUI

/// Shares the You card of exactly the summary the You page shows: one
/// computer's, or every computer's added up. The summary is taken once it
/// is read and kept while the sheet is open, so the card and its text
/// always show the same numbers.
struct YouShareSheet: View {
    let source: YouSource
    let range: YouSummary.Range
    /// The online computers that may draw the card, in the order to try.
    let computers: [CardComputer]

    @Environment(AppModel.self) private var model
    @State private var content: CardContent?
    @State private var summary: YouSummary?

    static let designKey = "youCardDesign"

    private var you: YouSummaryStore { YouSummaryStore.shared }

    var body: some View {
        Group {
            if case .one(let device) = source, you.tooOld.contains(device), summary == nil {
                EmptyState(
                    symbol: "arrow.down.circle",
                    title: "Update Sheprd",
                    message: "Update Sheprd on this computer to share your use of it."
                )
            } else {
                CardShareSheet(
                    store: ShareCards.you,
                    source: cardSource,
                    content: content,
                    readingSummary: you.loading(source, range: range),
                    summaryFailure: you.failure(source, range: range).map { "Could not read your history: \($0)" },
                    readingNote: "Reading your history…",
                    designKey: Self.designKey,
                    reload: { await read(force: true) },
                    fetch: { [summary, computers, model, source] design in
                        guard let summary else { throw CancellationError() }
                        return try await UsageCardFetch.you(
                            design, summary: summary, ofOneComputer: source.isOne, on: computers, model: model
                        )
                    }
                )
            }
        }
        .task(id: source) { await read(force: false) }
        .onChange(of: you.summary(source, range: range), initial: true) { _, shown in
            take(shown)
        }
        .onChange(of: you.loading(source, range: range)) { _, _ in
            take(you.summary(source, range: range))
        }
    }

    /// Who draws the card and of which range.
    private var cardSource: String {
        switch source {
        case .one(let device): "\(device)/\(range.rawValue)"
        case .all: "all/\(range.rawValue)"
        }
    }

    /// Keeps the first whole summary read: for all computers, only once
    /// every read it waits on has ended.
    private func take(_ shown: YouSummary?) {
        guard summary == nil, let shown, !you.loading(source, range: range) else { return }
        summary = shown
        content = CardContent(shown, text: YouFormat.shareText)
    }

    private func read(force: Bool) async {
        await you.load(source, range: range, online: computers.map(\.device), model: model, force: force)
        take(you.summary(source, range: range))
    }
}
