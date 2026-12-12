import Foundation

/// What the Usage screen measures: estimated cost or processed tokens.
public enum UsageMetric: String, CaseIterable, Identifiable, Sendable {
    case cost
    case tokens

    public var id: String { rawValue }

    public func value(tokens: Int64, cost: Double) -> Double {
        switch self {
        case .cost: cost
        case .tokens: Double(tokens)
        }
    }

    public func value(of share: UsageShare) -> Double { value(tokens: share.tokens, cost: share.cost) }
    public func value(of point: UsageAgentPoint) -> Double { value(tokens: point.tokens, cost: point.cost) }
    public func value(of session: UsageSession) -> Double { value(tokens: session.tokens, cost: session.cost) }

    /// The value as the screen writes it: `$114.8k` or `364M`.
    public func text(_ value: Double, compact: Bool = true) -> String {
        switch self {
        case .cost: compact ? UsageFormat.compactCost(value) : UsageFormat.cost(value)
        case .tokens: UsageFormat.tokens(Int64(value.rounded()))
        }
    }
}

/// How a summary changed against the span before it.
public struct UsageChange: Equatable, Sendable {
    public enum Direction: Equatable, Sendable { case up, down, flat }

    public let direction: Direction
    /// `▲ 12% vs previous 30d`.
    public let text: String

    public init(direction: Direction, text: String) {
        self.direction = direction
        self.text = text
    }
}

/// The Usage screen's numbers, written the same way everywhere.
public enum UsageFormat {
    /// `364B`, `4.05B`, `118M`, `12K`, `950`: three significant digits at
    /// most, trailing zeros dropped.
    public static func tokens(_ value: Int64) -> String {
        let sign = value < 0 ? "-" : ""
        var scaled = Double(value.magnitude)
        if scaled < 1000 { return sign + String(value.magnitude) }
        let units = ["K", "M", "B", "T"]
        var unit = 0
        scaled /= 1000
        while true {
            let decimals = scaled >= 100 ? 0 : scaled >= 10 ? 1 : 2
            let rounded = round(scaled, decimals: decimals)
            if rounded >= 1000, unit < units.count - 1 {
                scaled /= 1000
                unit += 1
                continue
            }
            return sign + trimmed(rounded, decimals: decimals) + units[unit]
        }
    }

    /// `$114,841.73`; `<$0.01` for a cost too small to show.
    public static func cost(_ value: Double) -> String {
        guard value.isFinite else { return "$0.00" }
        if value > 0, value < 0.005 { return "<$0.01" }
        let sign = value < 0 ? "-" : ""
        let cents = Int64((abs(value) * 100).rounded())
        let fraction = String(format: "%02lld", cents % 100)
        return "\(sign)$\(grouped(cents / 100)).\(fraction)"
    }

    /// `$114.8k`, `$1.2M`, `$950`, `$12.34`: for where space is tight.
    public static func compactCost(_ value: Double) -> String {
        guard value.isFinite else { return "$0" }
        let sign = value < 0 ? "-" : ""
        let magnitude = abs(value)
        if magnitude == 0 { return "$0" }
        if magnitude < 0.005 { return "<$0.01" }
        if magnitude < 100 { return sign + "$" + String(format: "%.2f", magnitude) }
        if round(magnitude, decimals: 0) < 1000 { return sign + "$" + String(format: "%.0f", magnitude) }
        let thousands = magnitude / 1000
        if round(thousands, decimals: 1) < 1000 {
            return sign + "$" + trimmed(round(thousands, decimals: 1), decimals: 1) + "k"
        }
        let millions = magnitude / 1_000_000
        return sign + "$" + trimmed(round(millions, decimals: 1), decimals: 1) + "M"
    }

    /// A share of 0...1 as `87%`; `<1%` for a share above zero that rounds
    /// away.
    public static func percent(_ share: Double) -> String {
        guard share.isFinite, share > 0 else { return "0%" }
        let whole = (share * 100).rounded()
        if whole < 1 { return "<1%" }
        return "\(Int(whole))%"
    }

    /// `13×` or `2.4×`.
    public static func multiple(_ value: Double) -> String {
        guard value.isFinite, value > 0 else { return "0×" }
        if value >= 10 { return "\(Int(value.rounded()))×" }
        return trimmed(round(value, decimals: 1), decimals: 1) + "×"
    }

    /// The change from `previous` to `current`, nil when there was nothing
    /// before to compare with.
    public static func change(current: Double, previous: Double, range: UsageSummary.Range) -> UsageChange? {
        guard previous > 0, current.isFinite, previous.isFinite else { return nil }
        let percent = ((current - previous) / previous * 100).rounded()
        let span = "previous \(range.rawValue)"
        if percent == 0 {
            return UsageChange(direction: .flat, text: "Same as \(span)")
        }
        let magnitude = abs(percent) >= 1000 ? grouped(Int64(abs(percent))) : String(Int(abs(percent)))
        return percent > 0
            ? UsageChange(direction: .up, text: "▲ \(magnitude)% vs \(span)")
            : UsageChange(direction: .down, text: "▼ \(magnitude)% vs \(span)")
    }

    /// `Across 133 sessions · 2 machines`.
    public static func across(sessions: Int64, machines: Int) -> String {
        let sessionText = sessions == 1 ? "1 session" : "\(grouped(sessions)) sessions"
        guard machines > 0 else { return "Across \(sessionText)" }
        let machineText = machines == 1 ? "1 machine" : "\(machines) machines"
        return "Across \(sessionText) · \(machineText)"
    }

    /// The text shared with the cost card: `My last 30 days with Sheprd:
    /// $1,234 of tokens (182M) across 412 sessions, mostly Claude Opus 4.5.
    /// https://sheprd.org`. Whole dollars from $100; the sessions clause is
    /// left out with none, the model's without models.
    public static func shareText(_ summary: UsageSummary) -> String {
        let period = switch summary.range {
        case .day: "last 24 hours"
        case .week: "week"
        case .month: "last 30 days"
        case .quarter: "last 90 days"
        }
        let total = summary.totals.cost.total
        let spent = total >= 100 ? "$\(grouped(Int64(total.rounded())))" : cost(total)
        var text = "My \(period) with Sheprd: \(spent) of tokens (\(tokens(summary.totals.processed)))"
        let sessions = summary.totals.sessions
        if sessions > 0 {
            text += sessions == 1 ? " across 1 session" : " across \(grouped(sessions)) sessions"
        }
        if let model = summary.models.first {
            text += ", mostly \(model.label)"
        }
        return text + ". https://sheprd.org"
    }

    private static func round(_ value: Double, decimals: Int) -> Double {
        let scale = pow(10, Double(decimals))
        return (value * scale).rounded() / scale
    }

    private static func trimmed(_ value: Double, decimals: Int) -> String {
        var text = String(format: "%.\(decimals)f", value)
        guard text.contains(".") else { return text }
        while text.hasSuffix("0") { text.removeLast() }
        if text.hasSuffix(".") { text.removeLast() }
        return text
    }

    static func grouped(_ value: Int64) -> String {
        let digits = String(value.magnitude)
        var out = ""
        for (index, character) in digits.enumerated() {
            if index > 0, (digits.count - index) % 3 == 0 { out.append(",") }
            out.append(character)
        }
        return (value < 0 ? "-" : "") + out
    }
}

/// An agent's name and color on the Usage screen. Colors are 0xRRGGBB,
/// with a separate one for dark mode where the light one would vanish.
public struct UsageAgentStyle: Equatable, Sendable {
    public let name: String
    public let light: UInt32
    public let dark: UInt32

    /// A grey for agents the screen does not know.
    public static let neutral: UInt32 = 0x8E8E93

    public init(name: String, light: UInt32, dark: UInt32? = nil) {
        self.name = name
        self.light = light
        self.dark = dark ?? light
    }

    public init(agent: String) {
        switch agent.lowercased() {
        case "claude": self.init(name: "Claude Code", light: 0xD9825B)
        case "codex": self.init(name: "Codex", light: 0x3A3936, dark: 0xE4E2DC)
        case "pi": self.init(name: "Pi", light: 0x5B8DEF)
        case "omp": self.init(name: "omp", light: 0x4FA88A)
        case "opencode": self.init(name: "OpenCode", light: 0xC9A227)
        case "gemini": self.init(name: "Gemini", light: 0x9A8EE0)
        case "agy": self.init(name: "Antigravity", light: 0x9A8EE0)
        default: self.init(name: Self.capitalized(agent), light: Self.neutral)
        }
    }

    private static func capitalized(_ agent: String) -> String {
        let trimmed = agent.trimmingCharacters(in: .whitespaces)
        guard let first = trimmed.first else { return "Unknown" }
        return first.uppercased() + trimmed.dropFirst()
    }
}
