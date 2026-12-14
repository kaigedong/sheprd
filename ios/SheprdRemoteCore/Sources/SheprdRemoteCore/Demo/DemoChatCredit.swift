import Foundation

extension DemoData {
    /// A demo chat's plan credit, the numbers of the wire fixture
    /// (`Fixtures/v2/chat_credit.json`), so the line under the composer,
    /// the pickers' factors, and the suggestion show with no computer. Any
    /// draft reads as a light task here.
    public static func chatCredit(draft: String) -> ChatCredit {
        ChatCredit(
            family: "claude-opus-5-5",
            prompt: "1.1%",
            chat: ChatCredit.Spent(amount: "11%", dollars: "$4.12"),
            hour: "4.5%",
            basis: .partly,
            spans: 18,
            factors: [
                "effort": ["low": "~0.6×", "max": "~1.7×"],
                "model": ["haiku": "~0.03×", "sonnet": "~0.4×"],
            ],
            suggestion: draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ? nil
                : ChatCredit.Suggestion(need: .light, option: "model", choice: "sonnet", name: "Sonnet", factor: "~0.4×"),
            pace: ChatCredit.Pace(
                rate: "1.5×",
                ratio: 1.5,
                window: .weekly,
                runsOut: "1d 4h",
                resetsIn: "3d 12h",
                exhausted: false
            )
        )
    }
}
