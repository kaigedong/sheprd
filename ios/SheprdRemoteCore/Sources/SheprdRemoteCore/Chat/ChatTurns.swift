import Foundation

/// Splitting a transcript into prompt turns, summarizing folded turns, and
/// tracking prompts-only filter state.
public enum ChatTurns {
    /// A transcript's entries split where each user prompt starts; whatever
    /// came before the first prompt is a turn of its own, without a heading.
    public static func split(_ entries: [Entry]) -> [ArraySlice<Entry>] {
        var turns: [ArraySlice<Entry>] = []
        var start = entries.startIndex
        for index in entries.indices where index > start {
            if case .user = entries[index].kind {
                turns.append(entries[start ..< index])
                start = index
            }
        }
        if start < entries.endIndex { turns.append(entries[start...]) }
        return turns
    }

    /// Number of user prompts sent in `entries`.
    public static func promptCount(in entries: [Entry]) -> Int {
        entries.count { if case .user = $0.kind { true } else { false } }
    }

    /// One-line summary of a turn's tool calls, matching the disclosure row.
    public static func stepsLine(_ tools: [Tool]) -> String {
        let edited = Set(tools.filter { $0.kind == .edit }.flatMap(\.locations)).count
        let steps = "\(tools.count) step\(tools.count == 1 ? "" : "s")"
        return edited > 0 ? "\(steps) · \(edited) file\(edited == 1 ? "" : "s") changed" : steps
    }

    /// One-line duration summary of how a turn ended.
    public static func turnLine(_ summary: TurnSummary) -> String {
        let time = duration(summary)
        return summary.end == .done ? "Done in \(time)" : "Ended (\(summary.end.rawValue)) after \(time)"
    }

    public static func completionLine(_ summary: TurnSummary) -> String {
        let time = duration(summary)
        switch summary.end {
        case .done: return "Finished in \(time)"
        case .cancelled: return "Cancelled after \(time)"
        case .limit: return "Limit reached after \(time)"
        case .refused: return "Refused after \(time)"
        case .failed: return "Failed after \(time)"
        case .other: return "Ended after \(time)"
        }
    }

    /// Steering can add another prompt mid-turn. Only a footer closes the step list.
    public static func steps(endingAt id: EntryId, in entries: [Entry]) -> [Tool] {
        guard let end = entries.lastIndex(where: { $0.id == id }), case .turn = entries[end].kind else { return [] }
        var tools: [Tool] = []
        for entry in entries[..<end].reversed() {
            if case .turn = entry.kind { break }
            if case let .tool(tool) = entry.kind { tools.append(tool) }
        }
        return tools.reversed()
    }

    private static func duration(_ summary: TurnSummary) -> String {
        let seconds = summary.durationMs / 1000
        return switch seconds {
        case 3600...: "\(seconds / 3600)h \(seconds / 60 % 60)m"
        case 60...: "\(seconds / 60)m \(seconds % 60)s"
        default: "\(seconds)s"
        }
    }

    /// When a turn's prompt was sent and its reply ended, as
    /// `Dec 3, 8:09 AM → 1:13 PM`; the end repeats the date when it fell on
    /// another day. `nil` when the chat program did not record the end.
    public static func timesLine(
        _ summary: TurnSummary,
        locale: Locale = .autoupdatingCurrent,
        timeZone: TimeZone = .autoupdatingCurrent
    ) -> String? {
        guard let interval = summary.interval else { return nil }
        var calendar = Calendar(identifier: .gregorian)
        calendar.locale = locale
        calendar.timeZone = timeZone
        let style = Date.FormatStyle(locale: locale, calendar: calendar, timeZone: timeZone)
        let time = style.hour().minute()
        let day = style.month(.abbreviated).day()
        let dated = { (date: Date) in "\(date.formatted(day)), \(date.formatted(time))" }
        let sameDay = calendar.isDate(interval.start, inSameDayAs: interval.end)
        let end = sameDay ? interval.end.formatted(time) : dated(interval.end)
        return "\(dated(interval.start)) → \(end)"
    }

    /// The line under a finished turn: when it ran, then how it ended, as
    /// `Dec 3, 8:09 AM → 1:13 PM · Done in 5h 4m`.
    public static func footerLine(
        _ summary: TurnSummary,
        locale: Locale = .autoupdatingCurrent,
        timeZone: TimeZone = .autoupdatingCurrent
    ) -> String {
        let outcome = turnLine(summary)
        guard let times = timesLine(summary, locale: locale, timeZone: timeZone) else { return outcome }
        return "\(times) · \(outcome)"
    }

    /// Concise metadata shown under a prompt while its turn is collapsed in
    /// prompts-only mode, or `nil` when nothing has answered yet.
    public static func collapsedSummary(for entries: ArraySlice<Entry>) -> String? {
        let tools = entries.compactMap { if case let .tool(tool) = $0.kind { tool } else { nil } }
        var turnSummary: TurnSummary?
        var hasBody = false
        for entry in entries.dropFirst() {
            switch entry.kind {
            case let .turn(summary):
                turnSummary = summary
            case .agent, .thought, .image, .notice:
                hasBody = true
            case .tool, .user:
                break
            }
        }

        var parts: [String] = []
        if !tools.isEmpty { parts.append(stepsLine(tools)) }
        if let turnSummary { parts.append(turnLine(turnSummary)) }
        if !parts.isEmpty { return parts.joined(separator: " · ") }
        return hasBody ? "Response" : nil
    }
}

/// Filter state for showing only the user's sent prompts, with per-turn
/// inline accordion peek while filtered.
public struct TurnFilterState: Equatable, Sendable {
    public var promptsOnly: Bool
    /// Prompt entry IDs temporarily expanded inline while `promptsOnly` is on.
    public var peeked: Set<EntryId>

    public init(promptsOnly: Bool = false, peeked: Set<EntryId> = []) {
        self.promptsOnly = promptsOnly
        self.peeked = peeked
    }

    /// Toggles prompts-only mode; leaving prompts-only clears inline peeks.
    public mutating func toggleFilter() {
        promptsOnly.toggle()
        if !promptsOnly { peeked.removeAll() }
    }

    /// Exits prompts-only mode and clears any inline peeks.
    public mutating func clear() {
        promptsOnly = false
        peeked.removeAll()
    }

    /// Expands or collapses a single turn inline while prompts-only is active.
    public mutating func togglePeek(_ id: EntryId) {
        guard promptsOnly else { return }
        if peeked.contains(id) {
            peeked.remove(id)
        } else {
            peeked.insert(id)
        }
    }

    /// Whether a turn is currently peeked inline during prompts-only mode.
    public func isPeeked(_ id: EntryId?) -> Bool {
        guard promptsOnly, let id else { return false }
        return peeked.contains(id)
    }

    /// Whether a turn's steps, response, and diffs should be visible.
    public func isBodyVisible(for id: EntryId?) -> Bool {
        !promptsOnly || isPeeked(id)
    }

    /// Turns to render and how many earlier turns stay folded behind
    /// "Show earlier". In prompts-only mode, all prompt-bearing turns show so
    /// the reader sees every prompt without tapping to load more.
    public func visibleTurns(
        from turns: [ArraySlice<Entry>],
        shownTurns: Int
    ) -> (turns: [ArraySlice<Entry>], hidden: Int) {
        if promptsOnly {
            let promptTurns = turns.filter { turn in
                if case .user = turn.first?.kind { true } else { false }
            }
            return (promptTurns, 0)
        }
        let hidden = max(turns.count - shownTurns, 0)
        return (Array(turns.dropFirst(hidden)), hidden)
    }

    /// Reveal just enough earlier turns to include a prompt or its reply.
    public static func expandedShownTurns(
        current: Int,
        allTurns: [ArraySlice<Entry>],
        jumpingTo id: EntryId
    ) -> Int {
        guard let index = allTurns.lastIndex(where: { turn in turn.contains { $0.id == id } }) else {
            return current
        }
        return max(current, allTurns.count - index)
    }
}

/// One flat row in a chat's `LazyVStack`. Flattening turns into direct
/// `LazyVStack` children lets SwiftUI materialize only the rows near the
/// viewport instead of building an entire long turn's entries, markdown
/// blocks, and diffs synchronously during a navigation push.
public struct ChatTurnRow: Identifiable, Sendable {
    public enum ID: Hashable, Sendable {
        case divider(EntryId)
        case prompt(EntryId)
        case steps(EntryId)
        case entry(EntryId)
        case markdownBlock(EntryId, Int)
        case changes(EntryId)
        case showFullHere(EntryId)
    }

    public enum Kind: Sendable {
        case divider
        /// `spoken`: the person said it aloud, and heard the answer.
        case prompt(turnId: EntryId, text: String, isLatest: Bool, collapsedMeta: String?, spoken: Bool = false)
        case steps(tools: [Tool])
        case entry(Entry)
        case agentMessage(id: EntryId, text: String, message: AgentMessage)
        case markdownBlock(MarkdownBlock)
        /// A turn's file edits folded into one row, one file per path in
        /// first-edit order.
        case changes(files: [FileEdits])
        case showFullHere(turnId: EntryId)
    }

    public let id: ID
    public let kind: Kind

    public init(id: ID, kind: Kind) {
        self.id = id
        self.kind = kind
    }
}

extension ChatTurns {
    /// Flattens visible turns into direct `LazyVStack` rows with stable,
    /// unique IDs. Plain agent replies (without bubble or screen effects) are
    /// flattened to individual `MarkdownBlock` rows so even a single long
    /// reply stays lazy; replies with effects carry their pre-parsed
    /// `AgentMessage` so `AgentMessageView` never parses them again.
    public static func rows(
        from turns: [ArraySlice<Entry>],
        latestTurnId: EntryId?,
        filter: TurnFilterState,
        parse: (EntryId, String) -> AgentMessage = { _, text in AgentMessage.parse(text) },
        count: (EditKey, ChangedText) -> LineCounts = { $1.lineCounts }
    ) -> [ChatTurnRow] {
        var rows: [ChatTurnRow] = []
        for (offset, turn) in turns.enumerated() {
            guard let turnId = turn.first?.id else { continue }
            if offset > 0 {
                rows.append(ChatTurnRow(id: .divider(turnId), kind: .divider))
            }
            let prompt: (text: String, rest: ArraySlice<Entry>)? = if case let .user(text, _) = turn.first?.kind {
                (text, turn.dropFirst())
            } else {
                nil
            }
            let showBody = filter.isBodyVisible(for: turnId)
            if let prompt {
                let collapsedMeta = filter.promptsOnly && !showBody ? collapsedSummary(for: turn) : nil
                rows.append(ChatTurnRow(
                    id: .prompt(turnId),
                    kind: .prompt(
                        turnId: turnId,
                        text: prompt.text,
                        isLatest: turnId == latestTurnId,
                        collapsedMeta: collapsedMeta,
                        spoken: turn.first?.spoken ?? false
                    )
                ))
            }
            guard showBody else { continue }
            let tools = turn.compactMap { if case let .tool(tool) = $0.kind { tool } else { nil } }
            if !tools.isEmpty {
                rows.append(ChatTurnRow(id: .steps(turnId), kind: .steps(tools: tools)))
            }
            for entry in prompt?.rest ?? turn {
                switch entry.kind {
                case .tool:
                    continue
                case let .agent(text):
                    let message = parse(entry.id, text)
                    let plainMarkdown = message.screen == nil && message.parts.allSatisfy {
                        if case .markdown = $0 { true } else { false }
                    }
                    if plainMarkdown {
                        var blockIndex = 0
                        for part in message.parts {
                            if case let .markdown(blocks) = part {
                                for block in blocks {
                                    // Only the Play button needs a hosted row. Keep adjacent
                                    // text, code and interactive fences in their usual cells.
                                    let kind: ChatTurnRow.Kind
                                    if case let .paragraph(line) = block, ChatVideo(block) != nil {
                                        kind = .agentMessage(
                                            id: entry.id, text: line, message: AgentMessage(parts: [.markdown([block])])
                                        )
                                    } else {
                                        kind = .markdownBlock(block)
                                    }
                                    rows.append(ChatTurnRow(id: .markdownBlock(entry.id, blockIndex), kind: kind))
                                    blockIndex += 1
                                }
                            }
                        }
                    } else {
                        rows.append(ChatTurnRow(
                            id: .entry(entry.id),
                            kind: .agentMessage(id: entry.id, text: text, message: message)
                        ))
                    }
                default:
                    rows.append(ChatTurnRow(id: .entry(entry.id), kind: .entry(entry)))
                }
            }
            let files = fileEdits(tools, count: count)
            if !files.isEmpty {
                rows.append(ChatTurnRow(id: .changes(turnId), kind: .changes(files: files)))
            }
            if filter.promptsOnly, filter.isPeeked(turnId) {
                rows.append(ChatTurnRow(id: .showFullHere(turnId), kind: .showFullHere(turnId: turnId)))
            }
        }
        return rows
    }
}

extension ChatTurns {
    /// The diffs `tools` made, grouped by path in first-edit order, each
    /// edit's line counts taken from `count` so callers can cache them.
    public static func fileEdits(
        _ tools: [Tool],
        count: (EditKey, ChangedText) -> LineCounts = { $1.lineCounts }
    ) -> [FileEdits] {
        var files: [FileEdits] = []
        var index: [String: Int] = [:]
        for tool in tools {
            var diffIndex = 0
            for case let .diff(path, old, new) in tool.content {
                let edit = ChangedText(path: path, old: old, new: new)
                let counts = count(EditKey(callId: tool.callId, index: diffIndex), edit)
                diffIndex += 1
                if let at = index[path] {
                    files[at].edits.append(edit)
                    files[at].counts.added += counts.added
                    files[at].counts.removed += counts.removed
                } else {
                    index[path] = files.count
                    files.append(FileEdits(path: path, edits: [edit], counts: counts))
                }
            }
        }
        return files
    }
}

/// One diff's place in a transcript: its tool call and position there.
public struct EditKey: Hashable, Sendable {
    public var callId: String
    public var index: Int
}

/// Every edit a turn made to one file, oldest first, with their summed
/// line counts.
public struct FileEdits: Hashable, Sendable, Identifiable {
    public var path: String
    public var edits: [ChangedText]
    public var counts: LineCounts
    public var id: String { path }
}

/// Caches split turns, flattened `LazyVStack` rows, and parsed `AgentMessage`s
/// per open chat so scroll-state updates, filter toggles, and streaming edits
/// never re-parse unchanged replies.
public final class ChatRowCache {
    public struct Snapshot {
        public let turns: [ArraySlice<Entry>]
        public let hidden: Int
        public let latestTurnId: EntryId?
        public let rows: [ChatTurnRow]
        /// Confirmed replies from `entries` for visible agent messages that
        /// hold an interaction block.
        public let interactionReplies: [EntryId: InteractionReply]
        /// Visible agent messages holding an interaction block that have no
        /// user reply in `entries` yet.
        public let unansweredInteractions: [EntryId]

        /// Replies for visible interaction cards, overlaying the first non-held
        /// queued prompt onto unanswered cards without re-scanning history.
        public func interactionStates(queued: [Queued]) -> [EntryId: InteractionReply] {
            guard !unansweredInteractions.isEmpty,
                  let reply = InteractionReplies.nextQueuedReply(in: queued) else {
                return interactionReplies
            }
            var states = interactionReplies
            for id in unansweredInteractions {
                states[id] = reply
            }
            return states
        }
    }

    private struct CachedMessage {
        let text: String
        let message: AgentMessage
        let hasInteraction: Bool
    }

    private let parseMessage: (String) -> AgentMessage
    private var parsed: [EntryId: CachedMessage] = [:]
    private struct CachedCounts {
        let edit: ChangedText
        let counts: LineCounts
    }

    /// Line counts per diff so streaming updates never rescan unchanged
    /// edits; the stored edit is compared to catch a diff that changed.
    private var counted: [EditKey: CachedCounts] = [:]
    private var lastEntries: [Entry]?
    private var lastShownTurns = -1
    private var lastFilter = TurnFilterState()
    private var lastSnapshot: Snapshot?

    public init(parse: @escaping (String) -> AgentMessage = AgentMessage.parse) {
        self.parseMessage = parse
    }

    /// Returns the flattened view data for `entries`, `shownTurns`, and `filter`,
    /// reusing the last snapshot when inputs are unchanged and reusing cached
    /// `AgentMessage` parses for every unchanged agent reply.
    public func snapshot(
        entries: [Entry],
        shownTurns: Int,
        filter: TurnFilterState
    ) -> Snapshot {
        if let lastSnapshot,
           lastShownTurns == shownTurns,
           lastFilter == filter,
           lastEntries == entries {
            return lastSnapshot
        }
        let turns = ChatTurns.split(entries)
        let visible = filter.visibleTurns(from: turns, shownTurns: shownTurns)
        let latestTurnId = turns.last?.first?.id
        var seen: Set<EntryId> = []
        var liveEdits: [EditKey: CachedCounts] = [:]
        let rows = ChatTurns.rows(
            from: visible.turns,
            latestTurnId: latestTurnId,
            filter: filter,
            parse: { id, text in
                seen.insert(id)
                if let cached = parsed[id], cached.text == text {
                    return cached.message
                }
                let message = parseMessage(text)
                parsed[id] = CachedMessage(text: text, message: message, hasInteraction: message.hasInteraction)
                return message
            },
            count: { key, edit in
                let cached = counted[key].flatMap { $0.edit == edit ? $0 : nil }
                    ?? CachedCounts(edit: edit, counts: edit.lineCounts)
                liveEdits[key] = cached
                return cached.counts
            }
        )
        // Only edits in the visible rows stay cached.
        counted = liveEdits
        var interactionReplies: [EntryId: InteractionReply] = [:]
        var unansweredInteractions: [EntryId] = []
        for (offset, turn) in visible.turns.enumerated() {
            guard filter.isBodyVisible(for: turn.first?.id) else { continue }
            var nextUserRaw: String?
            if offset + 1 < visible.turns.count,
               case let .user(text, _) = visible.turns[offset + 1].first?.kind {
                nextUserRaw = text
            }
            var unwrapped: String?
            for entry in turn {
                guard case .agent = entry.kind, parsed[entry.id]?.hasInteraction == true else { continue }
                if let raw = nextUserRaw {
                    let reply = unwrapped ?? PastedEnvelope.unwrap(raw)
                    unwrapped = reply
                    interactionReplies[entry.id] = .answered(reply)
                } else {
                    unansweredInteractions.append(entry.id)
                }
            }
        }
        // Keep the parsed cache bounded to entries still present in the transcript.
        if lastEntries != entries {
            let liveIds = Set(entries.compactMap { entry -> EntryId? in
                if case .agent = entry.kind { entry.id } else { nil }
            })
            parsed = parsed.filter { liveIds.contains($0.key) || seen.contains($0.key) }
        }
        let snapshot = Snapshot(
            turns: turns,
            hidden: visible.hidden,
            latestTurnId: latestTurnId,
            rows: rows,
            interactionReplies: interactionReplies,
            unansweredInteractions: unansweredInteractions
        )
        lastEntries = entries
        lastShownTurns = shownTurns
        lastFilter = filter
        lastSnapshot = snapshot
        return snapshot
    }
}
