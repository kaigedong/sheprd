import Foundation

/// Both the + sheet and slash completion use the current chat's choices.
public struct ComposerChoice: Hashable, Sendable, Identifiable {
    public enum Tab: String, CaseIterable, Sendable {
        case commands = "Commands", shortcuts = "Shortcuts", skills = "Skills"
    }

    public let tab: Tab
    public let title: String
    public let detail: String
    public let insertion: String
    public var shortcut: TextShortcut?
    public var id: String { tab.rawValue + ":" + (shortcut?.id ?? title) }
    public var opensSession: Bool { insertion.isEmpty }

    public static func choices(commands: [SlashCommand], shortcuts: [TextShortcut],
                               session: Bool, model: Bool) -> [Self] {
        var seen = Set<String>()
        var rows: [Self] = []
        for command in commands where !command.name.isEmpty && seen.insert(command.name).inserted {
            let skill = command.name.hasPrefix("skill:")
            let title = skill ? String(command.name.dropFirst(6)) : "/" + command.name
            let detail = [command.hint, command.description].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
            rows.append(Self(tab: skill ? .skills : .commands, title: title, detail: detail, insertion: "/\(command.name) "))
        }
        if session {
            if model && !seen.contains("model") {
                rows.append(Self(tab: .commands, title: "/model", detail: "Change the model or reasoning effort", insertion: ""))
            }
            if !seen.contains("status") {
                rows.append(Self(tab: .commands, title: "/status", detail: "Check context and usage", insertion: ""))
            }
        }
        return rows + shortcuts.map {
            Self(tab: .shortcuts, title: $0.label, detail: $0.text, insertion: $0.text, shortcut: $0)
        }
    }

    public static func slashQuery(_ draft: String) -> String? {
        guard draft.first == "/", !draft.dropFirst().contains(where: { $0.isWhitespace || $0 == "/" }) else { return nil }
        return String(draft.dropFirst())
    }

    public func matches(_ query: String, inline: Bool) -> Bool {
        query.isEmpty || title.localizedCaseInsensitiveContains(query)
            || (tab == .skills && query.contains(":") && insertion.localizedCaseInsensitiveContains(query))
            || (!inline && detail.localizedCaseInsensitiveContains(query))
    }

    /// Codex accepts these two commands only as the whole prompt.
    public func applying(to draft: String, agent: String, hasAttachments: Bool = false) -> String? {
        let query = Self.slashQuery(draft)
        if tab == .commands, agent.lowercased() == "codex", title == "/review" || title == "/compact" {
            guard !hasAttachments else { return nil }
            if draft.allSatisfy({ $0.isWhitespace }) { return insertion }
            guard let query, matches(query, inline: true) else { return nil }
        }
        if query != nil { return insertion }
        if opensSession { return draft }
        if tab == .shortcuts {
            return draft + (draft.last?.isWhitespace == false ? " " : "") + insertion
        }
        return insertion + draft
    }
}
