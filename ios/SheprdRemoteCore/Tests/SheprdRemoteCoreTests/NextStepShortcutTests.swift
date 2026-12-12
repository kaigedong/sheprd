import Foundation
@testable import SheprdRemoteCore
import Testing

/// A suggested next message naming one of the person's text shortcuts
/// (`::next shortcut:ID`), and the shortcuts a prompt names so the agent
/// can (`sheprd-chat-protocol` `shortcut_hint`).
@Suite struct NextStepShortcutTests {
    private let deploy = TextShortcut(id: "deploy-1", title: "Deploy", text: "Deploy to staging and report back.")
    private let untitled = TextShortcut(id: "ship.it", title: "", text: "Ship it\nthen tag the release.")

    @Test func aShortcutStepNamesItsID() {
        #expect(ShortcutHint.shortcutID(in: "shortcut:deploy-1") == "deploy-1")
        #expect(ShortcutHint.shortcutID(in: "  shortcut:ship.it \n") == "ship.it")
        #expect(ShortcutHint.shortcutID(in: "shortcut:A_b-9.z") == "A_b-9.z")
        #expect(ShortcutHint.shortcutID(in: "shortcut:" + String(repeating: "a", count: 64)) != nil)
    }

    @Test func anythingElseIsASuggestionInWords() {
        #expect(ShortcutHint.shortcutID(in: "Commit and open a PR") == nil)
        #expect(ShortcutHint.shortcutID(in: "shortcut:") == nil)
        #expect(ShortcutHint.shortcutID(in: "shortcut:has space") == nil)
        #expect(ShortcutHint.shortcutID(in: "shortcut:é") == nil)
        #expect(ShortcutHint.shortcutID(in: "shortcut:a/b") == nil)
        #expect(ShortcutHint.shortcutID(in: "Shortcut:deploy-1") == nil)
        #expect(ShortcutHint.shortcutID(in: "use shortcut:deploy-1") == nil)
        #expect(ShortcutHint.shortcutID(in: "shortcut:" + String(repeating: "a", count: 65)) == nil)
    }

    @Test func aKnownShortcutShowsItsLabelAndSendsItsText() throws {
        let titled = try #require(NextStep.Suggestion(text: "shortcut:deploy-1", shortcuts: [untitled, deploy]))
        #expect(titled.label == "Deploy")
        #expect(titled.text == "Deploy to staging and report back.")
        #expect(titled.shortcut == "deploy-1")
        #expect(titled.id == "shortcut:deploy-1")
        let bare = try #require(NextStep.Suggestion(text: "shortcut:ship.it", shortcuts: [untitled, deploy]))
        #expect(bare.label == "Ship it")
        #expect(bare.text == "Ship it\nthen tag the release.")
    }

    @Test func anUnknownShortcutIsDroppedAndWordsStay() {
        let offer = NextStep.Offer(entry: EntryId(7), texts: ["shortcut:gone", "Run it again", "shortcut:deploy-1"])
        let shown = offer.suggestions(shortcuts: [deploy])
        #expect(shown.map(\.label) == ["Run it again", "Deploy"])
        #expect(shown.map(\.text) == ["Run it again", "Deploy to staging and report back."])
        #expect(shown.map(\.shortcut) == [nil, "deploy-1"])
        #expect(NextStep.Offer(entry: EntryId(7), texts: ["shortcut:gone"]).suggestions(shortcuts: [deploy]).isEmpty)
        // An invalid id names no shortcut, so it reads as words.
        #expect(NextStep.Suggestion(text: "shortcut:a b", shortcuts: [])?.text == "shortcut:a b")
    }

    @Test func hintsListPinnedThenMostUsedTiesInListOrder() {
        let shortcuts = [
            TextShortcut(id: "a", title: "A", text: "a", uses: 1),
            TextShortcut(id: "b", title: "B", text: "b", uses: 5),
            TextShortcut(id: "c", title: "C", text: "c", uses: 1),
            TextShortcut(id: "d", title: "D", text: "d", uses: 0, pinned: true),
            TextShortcut(id: "bad id", title: "Bad", text: "x", uses: 9),
        ]
        #expect(ShortcutHint.hints(for: shortcuts).map(\.id) == ["d", "b", "a", "c"])
    }

    @Test func hintTitlesAreOneShortLine() throws {
        let long = TextShortcut(id: "long", title: "  Run\tthe   whole " + String(repeating: "x", count: 80), text: "go")
        let hints = ShortcutHint.hints(for: [long, untitled])
        let first = try #require(hints.first)
        #expect(first.title.hasPrefix("Run the whole x"))
        #expect(first.title.unicodeScalars.count == ShortcutHint.maxTitle)
        #expect(hints.last?.title == "Ship it")
        #expect(ShortcutHint(id: "x", title: " \n ")?.title == "x")
    }

    @Test func hintsStopAtTen() {
        let many = (0..<14).map { TextShortcut(id: "s\($0)", title: "S\($0)", text: "t", uses: UInt64($0)) }
        let hints = ShortcutHint.hints(for: many)
        #expect(hints.count == ShortcutHint.maxCount)
        #expect(hints.first?.id == "s13")
        #expect(hints.last?.id == "s4")
    }

    private func origin(_ command: ChatCommand) throws -> [String: Any] {
        let json = try #require(JSONSerialization.jsonObject(with: JSONEncoder().encode(command)) as? [String: Any])
        return try #require(json["origin"] as? [String: Any])
    }

    @Test func aPromptsOriginNamesTheHintsInOrder() throws {
        let hints = ShortcutHint.hints(for: [untitled, deploy.pinnedCopy])
        let named = try #require(origin(.prompt(text: "hi", shortcuts: hints))["shortcuts"] as? [[String: String]])
        #expect(named == [["id": "deploy-1", "title": "Deploy"], ["id": "ship.it", "title": "Ship it"]])
    }

    @Test func aPromptsOriginCarriesAtMostTen() throws {
        let many = (0..<12).map { TextShortcut(id: "s\($0)", title: "S\($0)", text: "t") }
        let named = try #require(origin(.prompt(text: "hi", shortcuts: ShortcutHint.hints(for: many)))["shortcuts"] as? [[String: String]])
        #expect(named.count == 10)
        #expect(named.first?["id"] == "s0")
    }

    @Test func aPromptWithoutHintsLeavesTheKeyOut() throws {
        #expect(try origin(.prompt(text: "hi"))["shortcuts"] == nil)
        #expect(try origin(.prompt(text: "hi", shortcuts: ShortcutHint.hints(for: [])))["shortcuts"] == nil)
    }
}

private extension TextShortcut {
    var pinnedCopy: TextShortcut {
        var copy = self
        copy.pinned = true
        return copy
    }
}
