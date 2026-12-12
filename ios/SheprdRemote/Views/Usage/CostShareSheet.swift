import SheprdRemoteCore
import SwiftUI

/// Shares the cost card of exactly the token usage the Cost or Tokens tab
/// shows: one machine's, one computer's, or every computer's added up. The
/// summary is taken when the sheet opens and kept while it is open, so
/// the card and its text always show the same numbers.
struct CostShareSheet: View {
    /// The summary shown when Share was tapped.
    let summary: UsageSummary
    /// Who drew the summary: one computer, or `all` for the sum.
    let source: String
    /// The online computers that may draw the card, in the order to try.
    let computers: [CardComputer]

    @Environment(AppModel.self) private var model
    /// The summary as Share was tapped, kept while the tab reads on.
    @State private var taken: UsageSummary?

    static let designKey = "costCardDesign"

    var body: some View {
        let summary = taken ?? self.summary
        CardShareSheet(
            store: ShareCards.cost,
            source: source,
            content: CardContent(summary, text: UsageFormat.shareText),
            readingSummary: false,
            summaryFailure: nil,
            readingNote: "Reading token usage…",
            designKey: Self.designKey,
            reload: {},
            fetch: { [summary, computers, model] design in
                try await UsageCardFetch.cost(design, summary: summary, on: computers, model: model)
            }
        )
        .onAppear {
            if taken == nil { taken = self.summary }
        }
    }
}
