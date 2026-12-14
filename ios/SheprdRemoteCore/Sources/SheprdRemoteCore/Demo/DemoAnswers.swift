import Foundation

/// What the demo's computers answer when asked, as Android's `DemoData`
/// does: the agents and folders a new tab or workspace offers, and a
/// workspace's uncommitted changes with a diff for each file. Decoded
/// through the same types as a real answer.
extension DemoData {
    /// `GET /api/v2/new`: the agents Android's demo offers, and the
    /// demo's project folders. `nil` only if the JSON below stopped
    /// decoding, which `DemoDataTests` catches.
    public static let newOptions: NewOptions? = decode(#"""
    {"agents": [{"id": "claude", "name": "Claude",
                 "models": [{"id": "sonnet", "name": "Sonnet"}, {"id": "opus", "name": "Opus"}],
                 "model_option": "model", "default_model": "sonnet",
                 "thought_levels": [{"id": "medium", "name": "Medium"}, {"id": "high", "name": "High"}],
                 "thought_option": "effort", "default_thought": "medium",
                 "modes": [{"id": "agent", "name": "Agent"}, {"id": "plan", "name": "Plan"}],
                 "mode_option": "mode", "default_mode": "agent"},
                {"id": "codex", "name": "Codex"},
                {"id": "copilot", "name": "Copilot"}, {"id": "gemini", "name": "Gemini"},
                {"id": "opencode", "name": "OpenCode"}],
     "backends": ["herdr-core", "herdr", "tmux", "t3code"], "terminals": ["claude", "codex"],
     "home": "/Users/demo",
     "recent": ["/Users/demo/forecast", "/Users/demo/website"],
     "roots": [{"path": "/Users/demo", "folders": ["/Users/demo/forecast", "/Users/demo/website"]}]}
    """#)

    /// `GET /api/v2/new/sources`: the branches a new worktree may start from.
    public static let newSources = NewSources(branches: ["main", "feat/chart-legend"])

    /// A demo workspace's changes, the same for either comparison.
    public static let changes = ChangeList(base: "main", files: [
        ChangedFile(path: "Widgets/ForecastWidget.swift", status: .modified, added: 48, removed: 12, shown: .text),
        ChangedFile(path: "Tests/ForecastWidgetTests.swift", status: .added, added: 44, removed: 0, shown: .text),
    ], total: 2)

    /// The diff shown for any of `changes`' files.
    public static func fileDiff(path: String) -> FileDiff {
        FileDiff(path: path, shown: .text, lines: [
            DiffLine(kind: .hunk, text: "@@ -12,6 +12,10 @@ struct ForecastProvider: TimelineProvider {"),
            DiffLine(kind: .context, old: 12, new: 12, text: "    func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {"),
            DiffLine(kind: .removed, old: 13, text: "        let entry = Entry(date: .now, forecast: .placeholder)"),
            DiffLine(kind: .added, new: 13, text: "        let forecast = ForecastStore.shared.latest ?? .placeholder"),
            DiffLine(kind: .added, new: 14, text: "        let entry = Entry(date: .now, forecast: forecast)"),
            DiffLine(kind: .added, new: 15, text: "        // Reload after the next background fetch."),
            DiffLine(kind: .added, new: 16, text: "        let next = Date.now.addingTimeInterval(15 * 60)"),
            DiffLine(kind: .context, old: 14, new: 17, text: "        completion(Timeline(entries: [entry], policy: .after(next)))"),
            DiffLine(kind: .context, old: 15, new: 18, text: "    }"),
        ])
    }

    private static func decode<Value: Decodable>(_ json: String) -> Value? {
        try? JSONDecoder().decode(Value.self, from: Data(json.utf8))
    }
}
