import Foundation
import Testing
@testable import SheprdRemoteCore

/// Mirrors `sheprd-chat-protocol/src/tests/action_button.rs`.
@Suite struct ActionButtonTests {
    /// The message's parts, in brief.
    private func shape(_ text: String) -> [String] {
        AgentMessage.parse(text).parts.map { part -> String in
            switch part {
            case let .markdown(blocks):
                "text:" + blocks.map { block in
                    if case let .paragraph(text) = block { text.replacingOccurrences(of: "\n", with: " ") } else { "\(block)" }
                }.joined(separator: " ")
            case let .bubble(effect, blocks): "bubble:\(effect.rawValue):\(blocks)"
            case let .interaction(item): "interaction:\(item.directive.rawValue)"
            case let .cue(cue): "cue:\(cue.rawValue)"
            case let .buttons(row): "buttons:" + row.map(\.label).joined(separator: ",")
            }
        }
    }

    @Test func aButtonLineIsItsLabelAndDestination() {
        #expect(ActionButton(line: "::button[Install with OTA](https://e.x/ota/abc)")
            == ActionButton(label: "Install with OTA", url: "https://e.x/ota/abc"))
        // Up to three spaces in, spaces after, and spaces inside trimmed.
        #expect(ActionButton(line: "   ::button[ Open ]( https://e.x )   ")
            == ActionButton(label: "Open", url: "https://e.x"))
    }

    @Test func anExpiringButtonNamesWhenItsLinkStops() throws {
        let button = try #require(ActionButton(line: "::button[Install](https://e.x/ota){expires=2026-12-11T18:42:05Z}"))
        #expect(button.url == "https://e.x/ota")
        #expect(button.expires == Date(timeIntervalSince1970: 1_797_014_525))
        #expect(!button.expired(at: Date(timeIntervalSince1970: 1_797_014_524)))
        #expect(button.expired(at: Date(timeIntervalSince1970: 1_797_014_525)))
        #expect(ActionButton(line: "::button[Leap](https://e.x){expires=2000-02-29T00:00:00Z}")?.expires
            == Date(timeIntervalSince1970: 951_782_400))
        #expect(ActionButton(line: "::button[Open](https://e.x)")?.expired(at: .distantFuture) == false)
        #expect(ActionButton.labels(in: "Ready: ::button[Install](https://e.x){expires=2026-12-11T18:42:05Z} now")
            == "Ready: Install now")
    }

    @Test func aMalformedExpiryIsNotAButton() {
        for line in [
            "::button[Open](https://e.x){expires=2026-12-11T18:42:05}",
            "::button[Open](https://e.x){expires=2026-12-11 18:42:05Z}",
            "::button[Open](https://e.x){expires=2026-02-30T00:00:00Z}",
            "::button[Open](https://e.x){expires=2026-13-01T00:00:00Z}",
            "::button[Open](https://e.x){expires=1969-12-31T23:59:59Z}",
            "::button[Open](https://e.x){expires=+026-12-11T18:42:05Z}",
            "::button[Open](https://e.x){until=2026-12-11T18:42:05Z}",
            "::button[Open](https://e.x) {expires=2026-12-11T18:42:05Z}",
        ] {
            #expect(ActionButton(line: line) == nil, "\(line)")
        }
    }

    @Test func otherLinesAreNotButtons() {
        let lines = [
            "    ::button[Open](https://e.x)", // four spaces is code
            "\t::button[Open](https://e.x)",
            " \t::button[Open](https://e.x)",
            "::button[Open](https://e.x) and more",
            "::button",
            "::button[]()",
            "::button[Op]en](https://e.x)",
            "Say ::button[Open](https://e.x)",
            "::button[](https://e.x)",
            "::button[   ](https://e.x)",
            "::button[Open]()",
            "::button[Open](https://e.x/a b)",
            "::button[Open](https://e.x/(a))",
            "::button[Op[en](https://e.x)",
            "::button[Op\u{7}en](https://e.x)",
            "::button[\(String(repeating: "a", count: 41))](https://e.x)",
            "::button[Open](https://e.x/\(String(repeating: "a", count: 2_048)))",
            "::button[Open] (https://e.x)",
            "::button[Open](https://e.x",
            "::buttons[Open](https://e.x)",
        ]
        for line in lines {
            #expect(ActionButton(line: line) == nil, "\(line)")
        }
    }

    @Test func aTrailingTabEndsTheLineAsRustTrimsIt() {
        // `str::trim_end` drops any whitespace, a tab included.
        #expect(ActionButton(line: "::button[Open](https://e.x)\t")?.url == "https://e.x")
    }

    @Test func theLimitsCountAsRustDoes() {
        // Forty scalars, though each "é" here is two.
        let label = String(repeating: "e\u{301}", count: 20)
        #expect(ActionButton(line: "::button[\(label)](https://e.x)")?.label == label)
        #expect(ActionButton(line: "::button[\(label)e](https://e.x)") == nil)
        let url = "https://e.x/" + String(repeating: "a", count: 2_048 - 12)
        #expect(ActionButton(line: "::button[Open](\(url))")?.url == url)
    }

    @Test func consecutiveButtonsMakeOneRowBlankLinesBetweenAllowed() {
        let text = """
        The Android build is ready.
        ::button[Install with OTA](https://e.x/ota)

        ::button[Open the PR](https://e.x/pr)
        """
        #expect(shape(text) == ["text:The Android build is ready.", "buttons:Install with OTA,Open the PR"])
        #expect(AgentMessage.parse(text).buttons.map(\.url) == ["https://e.x/ota", "https://e.x/pr"])
    }

    @Test func otherContentBetweenButtonsStartsANewRow() {
        let text = "::button[A](https://e.x/a)\nThen:\n::button[B](https://e.x/b)\n::cue done\n::button[C](https://e.x/c)"
        #expect(shape(text) == ["buttons:A", "text:Then:", "buttons:B", "cue:done", "buttons:C"])
        // A screen effect or next step line takes up no room in the row.
        #expect(shape("::button[A](https://e.x/a)\n::confetti\n::button[B](https://e.x/b)") == ["buttons:A,B"])
    }

    @Test func buttonsInCodeAreCode() {
        let text = "```\n::button[A](https://e.x/a)\n```"
        #expect(AgentMessage.parse(text).buttons.isEmpty)
        #expect(AgentMessage.parse(text).parts == [.markdown([.code(language: nil, text: "::button[A](https://e.x/a)")])])
    }

    @Test func aButtonInABubbleShowsAsALink() {
        let message = AgentMessage.parse(":::slam\nDone.\n::button[A](https://e.x/a)\n:::")
        #expect(message.parts == [.bubble(.slam, [.paragraph("Done.\n[A](https://e.x/a)")])])
    }

    @Test func buttonsPastTheCapShowAsLinks() {
        let text = (0..<10).map { "::button[B\($0)](https://e.x/\($0))" }.joined(separator: "\n")
        let message = AgentMessage.parse(text)
        #expect(message.buttons.count == ActionButton.maxButtons)
        #expect(message.parts.count == 2)
        #expect(message.parts.last == .markdown([.paragraph("[B8](https://e.x/8)\n[B9](https://e.x/9)")]))
    }

    @Test func aButtonOpensTheLinkProseWould() {
        #expect(ActionButton(label: "A", url: "https://e.x/a").link == URL(string: "https://e.x/a"))
        #expect(ActionButton(label: "A", url: "sheprd://chat/3").link == URL(string: "sheprd://chat/3"))
        #expect(ActionButton(label: "A", url: "javascript:alert(1)").link == nil)
        #expect(ActionButton(label: "A", url: "file:///etc/hosts").link == nil)
        #expect(ActionButton(label: "A", url: "https://e.x/a").markdown == "[A](https://e.x/a)")
    }

    @Test func aButtonToALinkProseRefusesShowsAsTheLinkText() {
        for url in ["javascript:alert`1`", "file:///etc/hosts", "tel:123", "x-app://open"] {
            let message = AgentMessage.parse("Done.\n::button[Open](\(url))")
            #expect(message.buttons.isEmpty, "\(url)")
            guard case let .markdown(blocks) = message.parts.first, case let .paragraph(text) = blocks.first else {
                Issue.record("\(url)")
                continue
            }
            #expect(text == "Done.\n[Open](\(url))")
            // Prose drops the link and shows the label alone.
            #expect(InlineMarkdown.attributed(text).runs.allSatisfy { $0.link == nil })
            #expect(InlineMarkdown.plain(text) == "Done.\nOpen")
        }
        // A refused one does not count toward the cap or split a row.
        #expect(shape("::button[A](https://e.x/a)\n::button[B](file:///b)\n::button[C](https://e.x/c)")
            == ["buttons:A", "text:[B](file:///b)", "buttons:C"])
    }

    @Test func aRowLineShowsTheLabels() {
        #expect(AgentMessage.rowLine("Ready. ::button[Install with OTA](https://e.x/ota) ::button[PR](https://e.x/1)")
            == "Ready. Install with OTA PR")
        #expect(AgentMessage.rowLine("::button[](https://e.x) stays") == "::button[](https://e.x) stays")
    }

    @Test func buttonsDoNotTouchTheGistOrCues() {
        let message = AgentMessage.parse("::button[A](https://e.x/a)\n\nAll done")
        #expect(message.gist() == "All done")
        #expect(message.allCues.isEmpty)
    }

    @Test func aListExcerptKeepsALabelWithParentheses() {
        #expect(AgentMessage.rowLine("Ready ::button[Review (optional)](https://example.com) now")
            == "Ready Review (optional) now")
    }
}
