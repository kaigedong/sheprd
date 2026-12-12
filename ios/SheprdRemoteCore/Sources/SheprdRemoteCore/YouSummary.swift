import Foundation

/// The person's own use of Sheprd on one computer over a range, as
/// `GET /api/v2/usage/you` answers it (`crates/sheprd-traces/src/habits`):
/// prompts and estimated hours folded from their agents' session history,
/// and what the desktop app counted itself. Times are Unix milliseconds;
/// days start at the phone's midnight. Older computers answer 404.
/// Encodes to the same JSON, so the phone can post what it shows for the
/// computer to draw as a card.
public struct YouSummary: Codable, Equatable, Sendable {
    /// How far back the summary reaches.
    public enum Range: String, CaseIterable, Codable, Identifiable, Sendable {
        case week = "7d"
        case month = "30d"
        case quarter = "90d"
        case year = "365d"

        public var id: String { rawValue }

        /// Whether the page draws a square per day for it.
        public var showsEveryDay: Bool { self == .quarter || self == .year }
    }

    public var range: Range
    public var since: Int64
    public var until: Int64
    /// The query's offset from UTC in milliseconds, east positive: every
    /// day and time here is local under this fixed offset, whatever
    /// daylight saving did since. 0 from older computers.
    public var offset: Int64
    /// The oldest prompt the computer knows of, nil with none.
    public var historySince: Int64?
    public var totals: YouTotals
    /// The same span just before this one.
    public var previous: YouTotals
    /// One per day, oldest first.
    public var days: [YouDay]
    /// Prompts by local hour, midnight first; always 24 long.
    public var hours: [Int64]
    public var medianWords: Int64
    public var streak: YouStreak
    /// Averages per day since the person's history began; zeros from
    /// older computers.
    public var daily: YouDaily
    public var devices: [YouCount]
    public var agents: [YouCount]
    public var models: [YouCount]
    /// Agent milliseconds by project.
    public var projects: [YouCount]
    public var app: YouApp
    /// The machine the summary was filtered to, as the computer echoes
    /// it; nil for all of them, and from a computer that ignores `host`.
    public var host: String?
    /// Every machine with prompts in the span, most first; nil from a
    /// computer that predates the list.
    public var hosts: [YouHost]?
    /// Whether `medianWords` is estimated from several computers' medians,
    /// as a sum of computers cannot know the median of all their prompts.
    /// The phone's own; never sent or read.
    public var medianIsEstimate = false

    public init(
        range: Range,
        since: Int64,
        until: Int64,
        offset: Int64 = 0,
        historySince: Int64? = nil,
        totals: YouTotals = YouTotals(),
        previous: YouTotals = YouTotals(),
        days: [YouDay] = [],
        hours: [Int64] = Array(repeating: 0, count: 24),
        medianWords: Int64 = 0,
        streak: YouStreak = YouStreak(),
        daily: YouDaily = YouDaily(),
        devices: [YouCount] = [],
        agents: [YouCount] = [],
        models: [YouCount] = [],
        projects: [YouCount] = [],
        app: YouApp = YouApp(),
        host: String? = nil,
        hosts: [YouHost]? = nil
    ) {
        self.range = range
        self.since = since
        self.until = until
        self.offset = offset
        self.historySince = historySince
        self.totals = totals
        self.previous = previous
        self.days = days
        self.hours = Self.padded(hours)
        self.medianWords = medianWords
        self.streak = streak
        self.daily = daily
        self.devices = devices
        self.agents = agents
        self.models = models
        self.projects = projects
        self.app = app
        self.host = host
        self.hosts = hosts
    }

    enum CodingKeys: String, CodingKey {
        case range, since, until, offset, totals, previous, days, hours, streak, daily
        case devices, agents, models, projects, app, host, hosts
        case historySince = "history_since"
        case medianWords = "median_words"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        range = try container.decode(Range.self, forKey: .range)
        since = try container.decode(Int64.self, forKey: .since)
        until = try container.decode(Int64.self, forKey: .until)
        offset = try container.decodeIfPresent(Int64.self, forKey: .offset) ?? 0
        historySince = try container.decodeIfPresent(Int64.self, forKey: .historySince)
        totals = try container.decodeIfPresent(YouTotals.self, forKey: .totals) ?? YouTotals()
        previous = try container.decodeIfPresent(YouTotals.self, forKey: .previous) ?? YouTotals()
        days = try container.decodeIfPresent([YouDay].self, forKey: .days) ?? []
        hours = Self.padded(try container.decodeIfPresent([Int64].self, forKey: .hours) ?? [])
        medianWords = try container.decodeIfPresent(Int64.self, forKey: .medianWords) ?? 0
        streak = try container.decodeIfPresent(YouStreak.self, forKey: .streak) ?? YouStreak()
        daily = try container.decodeIfPresent(YouDaily.self, forKey: .daily) ?? YouDaily()
        devices = try container.decodeIfPresent([YouCount].self, forKey: .devices) ?? []
        agents = try container.decodeIfPresent([YouCount].self, forKey: .agents) ?? []
        models = try container.decodeIfPresent([YouCount].self, forKey: .models) ?? []
        projects = try container.decodeIfPresent([YouCount].self, forKey: .projects) ?? []
        app = try container.decodeIfPresent(YouApp.self, forKey: .app) ?? YouApp()
        host = try container.decodeIfPresent(String.self, forKey: .host)
        hosts = try container.decodeIfPresent([YouHost].self, forKey: .hosts)
    }

    /// Exactly 24 hours, whatever the computer sent.
    private static func padded(_ hours: [Int64]) -> [Int64] {
        Array((hours + Array(repeating: 0, count: 24)).prefix(24))
    }

    /// Whether the hour is late: 10 pm to 5 am.
    public static func isLate(hour: Int) -> Bool { !(5..<22).contains(hour) }

    /// The share of prompts sent between 10 pm and 5 am, 0...1, nil with
    /// none sent.
    public var nightShare: Double? {
        let total = hours.reduce(0, +)
        guard total > 0 else { return nil }
        let night = hours.enumerated().filter { Self.isLate(hour: $0.offset) }.reduce(Int64(0)) { $0 + $1.element }
        return Double(night) / Double(total)
    }

    /// The summary's own fixed zone: its offset, never the phone's zone
    /// now or at that date, so a day stays on its date across daylight
    /// saving changes.
    public var timeZone: TimeZone {
        TimeZone(secondsFromGMT: Int(offset / 1000)) ?? .gmt
    }

    /// A Gregorian calendar in the summary's zone.
    public var calendar: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = timeZone
        return calendar
    }

    /// The date of a time here, as a Date to format in `timeZone`.
    public func date(_ at: Int64) -> Date {
        Date(timeIntervalSince1970: TimeInterval(at) / 1000)
    }

    /// `Jan 15` (with the year, `Jan 15, 2026`) for a time here, in the
    /// summary's zone.
    public func dayLabel(_ at: Int64, year: Bool = false, locale: Locale = .current) -> String {
        var style = Date.FormatStyle(locale: locale, calendar: calendar, timeZone: timeZone)
            .month(.abbreviated).day()
        if year { style = style.year() }
        return date(at).formatted(style)
    }

    /// The row of a day's weekday, Monday 0 to Sunday 6.
    public func weekdayRow(_ at: Int64) -> Int {
        (calendar.component(.weekday, from: date(at)) + 5) % 7
    }

    /// The most prompts on any one day, at least 1.
    public var peakDayPrompts: Int64 { max(days.map(\.prompts).max() ?? 0, 1) }
}

/// The totals of a span.
public struct YouTotals: Codable, Equatable, Sendable {
    public var prompts: Int64
    public var phonePrompts: Int64
    public var imagePrompts: Int64
    public var words: Int64
    /// Your estimated time prompting.
    public var activeMs: Int64
    /// Agents' estimated working time, summed across agents.
    public var agentMs: Int64
    public var sessions: Int64
    public var activeDays: Int64
    /// Worktrees first used in the span.
    public var worktrees: Int64

    public init(
        prompts: Int64 = 0,
        phonePrompts: Int64 = 0,
        imagePrompts: Int64 = 0,
        words: Int64 = 0,
        activeMs: Int64 = 0,
        agentMs: Int64 = 0,
        sessions: Int64 = 0,
        activeDays: Int64 = 0,
        worktrees: Int64 = 0
    ) {
        self.prompts = prompts
        self.phonePrompts = phonePrompts
        self.imagePrompts = imagePrompts
        self.words = words
        self.activeMs = activeMs
        self.agentMs = agentMs
        self.sessions = sessions
        self.activeDays = activeDays
        self.worktrees = worktrees
    }

    enum CodingKeys: String, CodingKey {
        case prompts, words, sessions, worktrees
        case phonePrompts = "phone_prompts"
        case imagePrompts = "image_prompts"
        case activeMs = "active_ms"
        case agentMs = "agent_ms"
        case activeDays = "active_days"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        prompts = try container.decodeIfPresent(Int64.self, forKey: .prompts) ?? 0
        phonePrompts = try container.decodeIfPresent(Int64.self, forKey: .phonePrompts) ?? 0
        imagePrompts = try container.decodeIfPresent(Int64.self, forKey: .imagePrompts) ?? 0
        words = try container.decodeIfPresent(Int64.self, forKey: .words) ?? 0
        activeMs = try container.decodeIfPresent(Int64.self, forKey: .activeMs) ?? 0
        agentMs = try container.decodeIfPresent(Int64.self, forKey: .agentMs) ?? 0
        sessions = try container.decodeIfPresent(Int64.self, forKey: .sessions) ?? 0
        activeDays = try container.decodeIfPresent(Int64.self, forKey: .activeDays) ?? 0
        worktrees = try container.decodeIfPresent(Int64.self, forKey: .worktrees) ?? 0
    }

    /// Agent hours per hour of yours, nil until both are above zero.
    public var leverage: Double? {
        activeMs > 0 && agentMs > 0 ? Double(agentMs) / Double(activeMs) : nil
    }
}

/// One day of the range.
public struct YouDay: Codable, Equatable, Sendable {
    /// The day's local midnight.
    public var at: Int64
    public var prompts: Int64
    public var activeMs: Int64
    public var agentMs: Int64

    public init(at: Int64, prompts: Int64 = 0, activeMs: Int64 = 0, agentMs: Int64 = 0) {
        self.at = at
        self.prompts = prompts
        self.activeMs = activeMs
        self.agentMs = agentMs
    }

    enum CodingKeys: String, CodingKey {
        case at, prompts
        case activeMs = "active_ms"
        case agentMs = "agent_ms"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        at = try container.decode(Int64.self, forKey: .at)
        prompts = try container.decodeIfPresent(Int64.self, forKey: .prompts) ?? 0
        activeMs = try container.decodeIfPresent(Int64.self, forKey: .activeMs) ?? 0
        agentMs = try container.decodeIfPresent(Int64.self, forKey: .agentMs) ?? 0
    }

    public var date: Date { Date(timeIntervalSince1970: TimeInterval(at) / 1000) }
}

/// Days in a row with a prompt.
public struct YouStreak: Codable, Equatable, Sendable {
    public var current: Int64
    public var longest: Int64

    public init(current: Int64 = 0, longest: Int64 = 0) {
        self.current = current
        self.longest = longest
    }
}

/// Averages per day over the days since the person's history began, so
/// days before they started never pull an average down.
public struct YouDaily: Codable, Equatable, Sendable {
    /// Days counted, today included; zero without any history.
    public var days: Int64
    /// The person's estimated time a day.
    public var activeMs: Int64
    /// The agents' estimated time a day.
    public var agentMs: Int64

    public init(days: Int64 = 0, activeMs: Int64 = 0, agentMs: Int64 = 0) {
        self.days = days
        self.activeMs = activeMs
        self.agentMs = agentMs
    }

    enum CodingKeys: String, CodingKey {
        case days
        case activeMs = "active_ms"
        case agentMs = "agent_ms"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        days = try container.decodeIfPresent(Int64.self, forKey: .days) ?? 0
        activeMs = try container.decodeIfPresent(Int64.self, forKey: .activeMs) ?? 0
        agentMs = try container.decodeIfPresent(Int64.self, forKey: .agentMs) ?? 0
    }
}

/// A device's, agent's, model's, or project's part of the range.
public struct YouCount: Codable, Equatable, Identifiable, Sendable {
    public var label: String
    public var count: Int64

    public init(label: String, count: Int64) {
        self.label = label
        self.count = count
    }

    public var id: String { label }
}

/// A machine with prompts in the span.
public struct YouHost: Codable, Equatable, Identifiable, Sendable {
    /// Its host id, as `host=` takes it.
    public var id: String
    public var label: String
    public var prompts: Int64
    /// Its prompts in the span just before, so a machine used only then
    /// is still counted once for the change.
    public var previousPrompts: Int64

    public init(id: String, label: String, prompts: Int64, previousPrompts: Int64 = 0) {
        self.id = id
        self.label = label
        self.prompts = prompts
        self.previousPrompts = previousPrompts
    }

    enum CodingKeys: String, CodingKey {
        case id, label, prompts
        case previousPrompts = "previous_prompts"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        label = try container.decodeIfPresent(String.self, forKey: .label) ?? id
        prompts = try container.decodeIfPresent(Int64.self, forKey: .prompts) ?? 0
        previousPrompts = try container.decodeIfPresent(Int64.self, forKey: .previousPrompts) ?? 0
    }
}

/// One command run from the desktop app.
public struct YouCommand: Codable, Equatable, Identifiable, Sendable {
    public var name: String
    public var count: Int64

    public init(name: String, count: Int64) {
        self.name = name
        self.count = count
    }

    public var id: String { name }
}

/// What the desktop app counted itself: only counts, never which keys.
public struct YouApp: Codable, Equatable, Sendable {
    /// The day it started counting, `YYYY-MM-DD`, nil before it has.
    public var since: String?
    public var clicks: Int64
    public var keys: Int64
    /// Keys pressed as part of a shortcut.
    public var shortcuts: Int64
    public var pointerMeters: Double
    public var commands: [YouCommand]

    public init(
        since: String? = nil,
        clicks: Int64 = 0,
        keys: Int64 = 0,
        shortcuts: Int64 = 0,
        pointerMeters: Double = 0,
        commands: [YouCommand] = []
    ) {
        self.since = since
        self.clicks = clicks
        self.keys = keys
        self.shortcuts = shortcuts
        self.pointerMeters = pointerMeters
        self.commands = commands
    }

    enum CodingKeys: String, CodingKey {
        case since, clicks, keys, shortcuts, commands
        case pointerMeters = "pointer_meters"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        since = try container.decodeIfPresent(String.self, forKey: .since)
        clicks = try container.decodeIfPresent(Int64.self, forKey: .clicks) ?? 0
        keys = try container.decodeIfPresent(Int64.self, forKey: .keys) ?? 0
        shortcuts = try container.decodeIfPresent(Int64.self, forKey: .shortcuts) ?? 0
        pointerMeters = try container.decodeIfPresent(Double.self, forKey: .pointerMeters) ?? 0
        commands = try container.decodeIfPresent([YouCommand].self, forKey: .commands) ?? []
    }

    /// Shortcut keys' share of all keys, 0...1, nil with no keys.
    public var shortcutShare: Double? {
        keys > 0 ? Double(shortcuts) / Double(keys) : nil
    }
}
