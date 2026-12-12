import Foundation

/// Token use and its estimated cost on one computer over a range, as
/// `GET /api/v2/usage/activity` answers them
/// (`crates/sheprd-traces/src/usage/summary.rs`). Times are Unix
/// milliseconds and costs are USD at API prices; older computers answer 404.
/// Encodes to the same JSON, so the phone can post what it shows for the
/// computer to draw as a cost card.
public struct UsageSummary: Codable, Equatable, Sendable {
    /// How far back the summary reaches.
    public enum Range: String, CaseIterable, Codable, Identifiable, Sendable {
        case day = "24h"
        case week = "7d"
        case month = "30d"
        case quarter = "90d"

        public var id: String { rawValue }
    }

    /// How long one point of the series is.
    public enum Bucket: String, Codable, Equatable, Sendable {
        case hour
        case day
    }

    public var range: Range
    public var since: Int64
    public var until: Int64
    public var bucket: Bucket
    public var totals: UsageTotals
    /// The same span just before this one.
    public var previous: UsageTotals
    /// One point per bucket, oldest first.
    public var series: [UsagePoint]
    public var agents: [UsageShare]
    public var models: [UsageShare]
    public var hosts: [UsageShare]
    public var projects: [UsageShare]
    public var sessions: [UsageSession]
    /// Every machine with usage in the range, for the machine filter.
    public var machines: [UsageMachine]

    public init(
        range: Range,
        since: Int64,
        until: Int64,
        bucket: Bucket,
        totals: UsageTotals,
        previous: UsageTotals = UsageTotals(),
        series: [UsagePoint] = [],
        agents: [UsageShare] = [],
        models: [UsageShare] = [],
        hosts: [UsageShare] = [],
        projects: [UsageShare] = [],
        sessions: [UsageSession] = [],
        machines: [UsageMachine] = []
    ) {
        self.range = range
        self.since = since
        self.until = until
        self.bucket = bucket
        self.totals = totals
        self.previous = previous
        self.series = series
        self.agents = agents
        self.models = models
        self.hosts = hosts
        self.projects = projects
        self.sessions = sessions
        self.machines = machines
    }

    enum CodingKeys: String, CodingKey {
        case range, since, until, bucket, totals, previous, series
        case agents, models, hosts, projects, sessions, machines
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        range = try container.decode(Range.self, forKey: .range)
        since = try container.decode(Int64.self, forKey: .since)
        until = try container.decode(Int64.self, forKey: .until)
        bucket = try container.decodeIfPresent(Bucket.self, forKey: .bucket) ?? (range == .day ? .hour : .day)
        totals = try container.decodeIfPresent(UsageTotals.self, forKey: .totals) ?? UsageTotals()
        previous = try container.decodeIfPresent(UsageTotals.self, forKey: .previous) ?? UsageTotals()
        series = try container.decodeIfPresent([UsagePoint].self, forKey: .series) ?? []
        agents = try container.decodeIfPresent([UsageShare].self, forKey: .agents) ?? []
        models = try container.decodeIfPresent([UsageShare].self, forKey: .models) ?? []
        hosts = try container.decodeIfPresent([UsageShare].self, forKey: .hosts) ?? []
        projects = try container.decodeIfPresent([UsageShare].self, forKey: .projects) ?? []
        sessions = try container.decodeIfPresent([UsageSession].self, forKey: .sessions) ?? []
        machines = try container.decodeIfPresent([UsageMachine].self, forKey: .machines) ?? []
    }

    /// Agents in the order the series should stack them: the summary's
    /// own order (by cost, then tokens), then any only the series names.
    public var stackOrder: [String] {
        var order = agents.map(\.key)
        for point in series {
            for share in point.agents where !order.contains(share.agent) {
                order.append(share.agent)
            }
        }
        return order
    }

    /// How many machines had usage: the hosts that used tokens.
    public var machineCount: Int {
        hosts.filter { $0.tokens > 0 }.count
    }
}

/// Tokens by type. `input` is only input read neither from nor into the
/// cache; `reasoning` is part of `output`, not added to it.
public struct UsageTokens: Codable, Equatable, Sendable {
    public var input: Int64
    public var cacheWrite5m: Int64
    public var cacheWrite1h: Int64
    public var cacheRead: Int64
    public var output: Int64
    public var reasoning: Int64

    public init(
        input: Int64 = 0,
        cacheWrite5m: Int64 = 0,
        cacheWrite1h: Int64 = 0,
        cacheRead: Int64 = 0,
        output: Int64 = 0,
        reasoning: Int64 = 0
    ) {
        self.input = input
        self.cacheWrite5m = cacheWrite5m
        self.cacheWrite1h = cacheWrite1h
        self.cacheRead = cacheRead
        self.output = output
        self.reasoning = reasoning
    }

    enum CodingKeys: String, CodingKey {
        case input, output, reasoning
        case cacheWrite5m = "cache_write_5m"
        case cacheWrite1h = "cache_write_1h"
        case cacheRead = "cache_read"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        input = try container.decodeIfPresent(Int64.self, forKey: .input) ?? 0
        cacheWrite5m = try container.decodeIfPresent(Int64.self, forKey: .cacheWrite5m) ?? 0
        cacheWrite1h = try container.decodeIfPresent(Int64.self, forKey: .cacheWrite1h) ?? 0
        cacheRead = try container.decodeIfPresent(Int64.self, forKey: .cacheRead) ?? 0
        output = try container.decodeIfPresent(Int64.self, forKey: .output) ?? 0
        reasoning = try container.decodeIfPresent(Int64.self, forKey: .reasoning) ?? 0
    }

    /// Tokens written into the cache, at either lifetime.
    public var cacheWrite: Int64 { cacheWrite5m + cacheWrite1h }

    /// Every input token: uncached, written to the cache, and read from it.
    public var allInput: Int64 { input + cacheWrite + cacheRead }
}

/// Estimated cost by token type, in USD.
public struct UsageCost: Codable, Equatable, Sendable {
    public var input: Double
    public var cacheWrite: Double
    public var cacheRead: Double
    public var output: Double

    public init(input: Double = 0, cacheWrite: Double = 0, cacheRead: Double = 0, output: Double = 0) {
        self.input = input
        self.cacheWrite = cacheWrite
        self.cacheRead = cacheRead
        self.output = output
    }

    enum CodingKeys: String, CodingKey {
        case input, output
        case cacheWrite = "cache_write"
        case cacheRead = "cache_read"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        input = try container.decodeIfPresent(Double.self, forKey: .input) ?? 0
        cacheWrite = try container.decodeIfPresent(Double.self, forKey: .cacheWrite) ?? 0
        cacheRead = try container.decodeIfPresent(Double.self, forKey: .cacheRead) ?? 0
        output = try container.decodeIfPresent(Double.self, forKey: .output) ?? 0
    }

    public var total: Double { input + cacheWrite + cacheRead + output }
}

/// The totals of a span.
public struct UsageTotals: Codable, Equatable, Sendable {
    public var tokens: UsageTokens
    /// Every token the model read or wrote.
    public var processed: Int64
    public var cost: UsageCost
    /// Cost of replies served in fast mode, and what that cost above the
    /// standard price.
    public var fastCost: Double
    public var fastPremium: Double
    /// What cache reads saved against paying full input price for them.
    public var cacheSavings: Double
    /// Tokens of models with no known price, left out of the cost.
    public var unpriced: Int64
    public var sessions: Int64
    /// Buckets with any usage.
    public var active: Int64

    public init(
        tokens: UsageTokens = UsageTokens(),
        processed: Int64 = 0,
        cost: UsageCost = UsageCost(),
        fastCost: Double = 0,
        fastPremium: Double = 0,
        cacheSavings: Double = 0,
        unpriced: Int64 = 0,
        sessions: Int64 = 0,
        active: Int64 = 0
    ) {
        self.tokens = tokens
        self.processed = processed
        self.cost = cost
        self.fastCost = fastCost
        self.fastPremium = fastPremium
        self.cacheSavings = cacheSavings
        self.unpriced = unpriced
        self.sessions = sessions
        self.active = active
    }

    enum CodingKeys: String, CodingKey {
        case tokens, processed, cost, unpriced, sessions, active
        case fastCost = "fast_cost"
        case fastPremium = "fast_premium"
        case cacheSavings = "cache_savings"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        tokens = try container.decodeIfPresent(UsageTokens.self, forKey: .tokens) ?? UsageTokens()
        processed = try container.decodeIfPresent(Int64.self, forKey: .processed) ?? 0
        cost = try container.decodeIfPresent(UsageCost.self, forKey: .cost) ?? UsageCost()
        fastCost = try container.decodeIfPresent(Double.self, forKey: .fastCost) ?? 0
        fastPremium = try container.decodeIfPresent(Double.self, forKey: .fastPremium) ?? 0
        cacheSavings = try container.decodeIfPresent(Double.self, forKey: .cacheSavings) ?? 0
        unpriced = try container.decodeIfPresent(Int64.self, forKey: .unpriced) ?? 0
        sessions = try container.decodeIfPresent(Int64.self, forKey: .sessions) ?? 0
        active = try container.decodeIfPresent(Int64.self, forKey: .active) ?? 0
    }

    /// Processed tokens per active bucket, nil with none active.
    public var processedPerActive: Int64? {
        active > 0 ? processed / active : nil
    }

    /// Cache savings as a multiple of what was paid, nil with nothing paid.
    public var savingsMultiple: Double? {
        cost.total > 0 ? cacheSavings / cost.total : nil
    }

    /// Cache reads' share of all input, 0...1, nil with no input.
    public var cachedInputShare: Double? {
        let all = tokens.allInput
        return all > 0 ? Double(tokens.cacheRead) / Double(all) : nil
    }

    /// Unpriced tokens' share of processed ones, 0...1, nil with none.
    public var unpricedShare: Double? {
        processed > 0 ? Double(unpriced) / Double(processed) : nil
    }
}

/// One agent's use in a point of the series.
public struct UsageAgentPoint: Codable, Equatable, Sendable {
    public var agent: String
    public var tokens: Int64
    public var cost: Double

    public init(agent: String, tokens: Int64, cost: Double) {
        self.agent = agent
        self.tokens = tokens
        self.cost = cost
    }
}

/// One bucket of the series, by agent; empty buckets have no agents.
public struct UsagePoint: Codable, Equatable, Sendable {
    public var start: Int64
    public var agents: [UsageAgentPoint]

    public init(start: Int64, agents: [UsageAgentPoint] = []) {
        self.start = start
        self.agents = agents
    }

    enum CodingKeys: String, CodingKey { case start, agents }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        start = try container.decode(Int64.self, forKey: .start)
        agents = try container.decodeIfPresent([UsageAgentPoint].self, forKey: .agents) ?? []
    }

    public var startDate: Date { Date(timeIntervalSince1970: TimeInterval(start) / 1000) }
    public var tokens: Int64 { agents.reduce(0) { $0 + $1.tokens } }
    public var cost: Double { agents.reduce(0) { $0 + $1.cost } }
}

/// One agent's, model's, machine's, or project's part of the range.
public struct UsageShare: Codable, Equatable, Identifiable, Sendable {
    public var key: String
    public var label: String
    /// The agent a model belongs to.
    public var agent: String?
    public var tokens: Int64
    public var cost: Double
    /// False when some of its tokens had no known price.
    public var priced: Bool

    public init(key: String, label: String, agent: String? = nil, tokens: Int64, cost: Double, priced: Bool = true) {
        self.key = key
        self.label = label
        self.agent = agent
        self.tokens = tokens
        self.cost = cost
        self.priced = priced
    }

    enum CodingKeys: String, CodingKey { case key, label, agent, tokens, cost, priced }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        key = try container.decode(String.self, forKey: .key)
        label = try container.decodeIfPresent(String.self, forKey: .label) ?? key
        agent = try container.decodeIfPresent(String.self, forKey: .agent)
        tokens = try container.decodeIfPresent(Int64.self, forKey: .tokens) ?? 0
        cost = try container.decodeIfPresent(Double.self, forKey: .cost) ?? 0
        priced = try container.decodeIfPresent(Bool.self, forKey: .priced) ?? true
    }

    public var id: String { key }
}

/// A machine to filter by.
public struct UsageMachine: Codable, Equatable, Hashable, Identifiable, Sendable {
    public var id: String
    public var label: String

    public init(id: String, label: String) {
        self.id = id
        self.label = label
    }
}

/// One of the heaviest sessions of the range.
public struct UsageSession: Codable, Equatable, Identifiable, Sendable {
    public var id: String
    public var title: String?
    public var agent: String
    public var host: String
    public var project: String?
    public var startedAt: Int64?
    public var updatedAt: Int64?
    public var tokens: Int64
    public var cost: Double

    public init(
        id: String,
        title: String? = nil,
        agent: String,
        host: String,
        project: String? = nil,
        startedAt: Int64? = nil,
        updatedAt: Int64? = nil,
        tokens: Int64,
        cost: Double
    ) {
        self.id = id
        self.title = title
        self.agent = agent
        self.host = host
        self.project = project
        self.startedAt = startedAt
        self.updatedAt = updatedAt
        self.tokens = tokens
        self.cost = cost
    }

    enum CodingKeys: String, CodingKey {
        case id, title, agent, host, project, tokens, cost
        case startedAt = "started_at"
        case updatedAt = "updated_at"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        title = try container.decodeIfPresent(String.self, forKey: .title)
        agent = try container.decodeIfPresent(String.self, forKey: .agent) ?? ""
        host = try container.decodeIfPresent(String.self, forKey: .host) ?? ""
        project = try container.decodeIfPresent(String.self, forKey: .project)
        startedAt = try container.decodeIfPresent(Int64.self, forKey: .startedAt)
        updatedAt = try container.decodeIfPresent(Int64.self, forKey: .updatedAt)
        tokens = try container.decodeIfPresent(Int64.self, forKey: .tokens) ?? 0
        cost = try container.decodeIfPresent(Double.self, forKey: .cost) ?? 0
    }

    /// The title, or "Untitled" when there is none.
    public var shownTitle: String {
        let trimmed = title?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return trimmed.isEmpty ? "Untitled" : trimmed
    }
}
