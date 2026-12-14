import Foundation

/// Keep the computer's suggested title short enough for a phone.
public enum WorkspaceNaming {
    public static let maxLength = 28

    /// The reply's first line, without the quotes, emphasis, label, or
    /// final period agents add anyway, cut on a word to ``maxLength``.
    public static func name(from reply: String) -> String? {
        let line = reply.split(whereSeparator: \.isNewline)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .first { !$0.isEmpty } ?? ""
        let wrapping = CharacterSet(charactersIn: "\"'`*_#“”‘’ .")
        var name = line.trimmingCharacters(in: wrapping)
        for label in ["Name:", "name:", "Workspace name:"] where name.hasPrefix(label) {
            name = String(name.dropFirst(label.count)).trimmingCharacters(in: wrapping)
        }
        let words = name.split(whereSeparator: \.isWhitespace)
        guard !words.isEmpty, name.uppercased() != "NONE" else { return nil }
        var kept = String(words[0].prefix(maxLength))
        for word in words.dropFirst() {
            guard kept.count + 1 + word.count <= maxLength else { break }
            kept += " " + word
        }
        return kept
    }
}
