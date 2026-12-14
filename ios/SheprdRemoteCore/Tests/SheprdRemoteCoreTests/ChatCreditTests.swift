import Foundation
import SheprdRemoteCore
import Testing

struct ChatCreditTests {
    private func fixture() throws -> ChatCredit {
        try JSONDecoder().decode(ChatCredit.self, from: WireTests.fixture("chat_credit"))
    }

    @Test func decodesTheFixture() throws {
        let credit = try fixture()
        #expect(credit.family == "claude-opus-5-5")
        #expect(credit.prompt == "1.1%")
        #expect(credit.chat == ChatCredit.Spent(amount: "11%", dollars: "$4.12"))
        #expect(credit.hour == "4.5%")
        #expect(credit.basis == .partly)
        #expect(credit.spans == 18)
        #expect(credit.factor("model", "sonnet") == "~0.4×")
        #expect(credit.factor("effort", "max") == "~1.7×")
        #expect(credit.factor("effort", "high") == nil)
        #expect(credit.factor(nil, "low") == nil)
        let suggestion = try #require(credit.suggestion)
        #expect(suggestion.need == .light)
        #expect(suggestion.command == .setOption(id: "model", value: .choice("sonnet")))
        #expect(suggestion.text == "Light task: Sonnet would likely do, at ~0.4× the credit.")
        #expect(suggestion.useLabel == "Use Sonnet")
        let pace = try #require(credit.pace)
        #expect(pace.rate == "1.5×")
        #expect(pace.ratio == 1.5)
        #expect(pace.window == .weekly)
        #expect(pace.runsOut == "1d 4h")
        #expect(pace.resetsIn == "3d 12h")
        #expect(!pace.exhausted)
    }

    /// The demo shows the fixture's numbers.
    @Test func demoMatchesTheFixture() throws {
        #expect(DemoData.chatCredit(draft: "rename it") == (try fixture()))
        #expect(DemoData.chatCredit(draft: "  ").suggestion == nil)
    }

    @Test func nullIsNothingKnown() throws {
        let credit = try JSONDecoder().decode(ChatCredit?.self, from: Data("null".utf8))
        #expect(credit == nil)
    }

    @Test func absentPartsLeaveTheLine() throws {
        let json = #"{"family":"gpt-5","prompt":null,"chat":null,"hour":"$0.40","basis":"estimated","spans":0,"factors":{},"suggestion":null}"#
        let credit = try JSONDecoder().decode(ChatCredit.self, from: Data(json.utf8))
        #expect(credit.line == "$0.40 last hour")
        #expect(credit.spokenLine == "the last hour used $0.40")
        #expect(credit.suggestion == nil)
    }

    @Test func lineAndSpokenLine() throws {
        let credit = try fixture()
        #expect(credit.line == "1.1%/prompt · 11% this chat · 4.5% last hour")
        #expect(credit.pace?.line == "Using 1.5× weekly credit · runs out in 1d 4h")
        #expect(
            credit.spokenLine
                == "About 1.1% of plan credit per prompt, this chat used 11%, the last hour used 4.5%, using 1.5× your weekly credit pace, runs out in 1d 4h, resets in 3d 12h"
        )
    }

    @Test func paceWordingForCalmAndExhaustedWindows() {
        let calm = ChatCredit.Pace(rate: "0.6×", ratio: 0.6, window: .weekly, runsOut: nil, resetsIn: "3d 12h")
        #expect(calm.line == "Using 0.6× weekly credit · lasts until reset")
        #expect(calm.spokenLine == "using 0.6× your weekly credit pace, lasts until reset in 3d 12h")

        let spent = ChatCredit.Pace(rate: "2.0×", ratio: 2.0, window: .monthly, runsOut: nil, resetsIn: "4d 2h", exhausted: true)
        #expect(spent.line == "Monthly credit spent · resets in 4d 2h")
        #expect(spent.spokenLine == "Monthly credit is spent, resets in 4d 2h")
    }

    @Test func deepSuggestionWording() {
        let deep = ChatCredit.Suggestion(need: .deep, option: "model", choice: "opus", name: "Opus", factor: "~2.1×")
        #expect(deep.text == "Deep work: Opus may do better, at ~2.1× the credit.")
    }

    @Test func factorLean() {
        #expect(ChatCredit.ratio("~0.4×") == 0.4)
        #expect(ChatCredit.ratio("2.1×") == 2.1)
        #expect(ChatCredit.ratio("soon") == nil)
        #expect(ChatCredit.lean("~0.03×") == .cheaper)
        #expect(ChatCredit.lean("~1.7×") == .dearer)
        #expect(ChatCredit.lean("1.0×") == nil)
    }

    @Test func unknownBasisReadsAsEstimated() throws {
        let json = #"{"family":"x","hour":"1%","basis":"guessed","spans":1,"factors":{}}"#
        #expect(try JSONDecoder().decode(ChatCredit.self, from: Data(json.utf8)).basis == .estimated)
    }

    @Test func draftsAreClippedAtACharacter() {
        #expect(ChatCredit.clipped("short") == "short")
        let long = String(repeating: "é", count: ChatCredit.draftLimit)
        let clipped = ChatCredit.clipped(long)
        #expect(clipped.utf8.count == ChatCredit.draftLimit)
        #expect(clipped.allSatisfy { $0 == "é" })
        let odd = "a" + long
        #expect(ChatCredit.clipped(odd).utf8.count == ChatCredit.draftLimit - 1)
    }

    @Test func suggestionIsTakenOnceTheChatRunsIt() throws {
        let options = try JSONDecoder().decode([ConfigOption].self, from: Data(#"""
        [{"id":"model","name":"Model","category":"model","kind":{"type":"select","current":"sonnet",
          "choices":[{"id":"opus","name":"Opus"},{"id":"sonnet","name":"Sonnet"}]}},
         {"id":"effort","name":"Thinking","category":"thought_level","kind":{"type":"select","current":"high",
          "choices":[{"id":"low","name":"Low"},{"id":"high","name":"High"}]}}]
        """#.utf8))
        var transcript = try ExpectedTests().transcript()
        transcript.options = options
        let suggestion = try #require(try fixture().suggestion)
        #expect(suggestion.taken(in: transcript))
        let trigger = ChatCreditTrigger(transcript)
        #expect(trigger.model == "sonnet")
        #expect(trigger.effort == "high")
    }

    @Test func aUsedSuggestionHidesOnlyWhileItsSwitchIsPending() throws {
        let suggestion = try #require(DemoData.chatCredit(draft: "fix the typo").suggestion)
        let start = ContinuousClock.now
        var dismissal = CreditDismissal()
        #expect(!dismissal.hides(suggestion, model: "opus", now: start))
        dismissal.used(suggestion, model: "opus", at: start)
        #expect(dismissal.hides(suggestion, model: "opus", now: start + .seconds(1)))
        // The switch landed: back on Opus later, the same suggestion shows.
        #expect(!dismissal.hides(suggestion, model: "sonnet", now: start + .seconds(1)))
        // A switch that never landed stops hiding it.
        #expect(!dismissal.hides(suggestion, model: "opus", now: start + CreditDismissal.pending))
    }
}
