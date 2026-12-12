import Foundation

/// One of the person's text shortcuts as the agent hears of it, so it can
/// suggest it as the next message with `::next shortcut:ID`
/// (`sheprd-chat-protocol` `shortcut_hint` on the computer). A prompt's
/// origin names the few shortcuts the person uses most: their ids and
/// titles, never their text, which only this app sends when the chip is
/// tapped.
public struct ShortcutHint: Encodable, Hashable, Sendable {
    /// How a `::next` suggestion names a shortcut, ahead of its id.
    public static let prefix = "shortcut:"
    /// The most shortcuts a prompt names.
    public static let maxCount = 10
    /// The longest id a hint keeps, in Unicode scalars.
    public static let maxID = 64
    /// The longest title a hint keeps, in Unicode scalars as Rust counts
    /// characters; a longer one is cut.
    public static let maxTitle = 60

    public let id: String
    /// What the chip shows: the shortcut's label, on one line.
    public let title: String

    /// The hint for shortcut `id` titled `title`, when `id` is one a
    /// suggestion can name (`isValidID`). The title is one line of single
    /// spaces without control characters, at most `maxTitle` long, and the
    /// id when blank, as the computer tidies it.
    public init?(id: String, title: String) {
        guard Self.isValidID(id) else { return nil }
        let words = title.unicodeScalars
            .split { $0.properties.isWhitespace }
            .map { String(String.UnicodeScalarView($0)) }
            .joined(separator: " ")
        let kept = words.unicodeScalars.filter { !$0.isControl }.prefix(Self.maxTitle)
        let line = String(String.UnicodeScalarView(kept))
        self.id = id
        self.title = line.isEmpty ? id : line
    }

    /// 1 to `maxID` ASCII letters, digits, `-`, `_`, or `.`.
    public static func isValidID(_ id: String) -> Bool {
        (1...maxID).contains(id.unicodeScalars.count) && id.unicodeScalars.allSatisfy { scalar in
            switch scalar.value {
            case 0x30...0x39, 0x41...0x5A, 0x61...0x7A, 0x2D, 0x2E, 0x5F: true
            default: false
            }
        }
    }

    /// The shortcut id `step`, a `::next` suggestion, names: `shortcut:ID`
    /// with a valid id and nothing else, after trimming. `nil` for a
    /// suggestion in words.
    public static func shortcutID(in step: String) -> String? {
        let trimmed = step.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix(prefix) else { return nil }
        let id = trimmed.dropFirst(prefix.count).trimmingCharacters(in: .whitespacesAndNewlines)
        return isValidID(id) ? id : nil
    }

    /// The hints a prompt carries for `shortcuts`, the ones the composer
    /// offers: pinned first, then the most used, ties in list order, each
    /// titled with its label, without invalid or repeated ids, at most
    /// `maxCount`.
    public static func hints(for shortcuts: [TextShortcut]) -> [ShortcutHint] {
        let ranked = shortcuts.enumerated().sorted { a, b in
            if a.element.pinned != b.element.pinned { return a.element.pinned }
            if a.element.uses != b.element.uses { return a.element.uses > b.element.uses }
            return a.offset < b.offset
        }
        var kept: [ShortcutHint] = []
        for (_, shortcut) in ranked {
            guard kept.count < maxCount else { break }
            guard let hint = ShortcutHint(id: shortcut.id, title: shortcut.label),
                  !kept.contains(where: { $0.id == hint.id })
            else { continue }
            kept.append(hint)
        }
        return kept
    }
}
