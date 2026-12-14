import Foundation

/// What a chat costs in plan credit, as the computer reads it for
/// `POST /api/v2/chat/{pane}/credit` (`sheprd_traces::credit::chat::ChatCredit`):
/// one prompt at the chat's model and thinking level, the chat so far, the
/// last hour, each other choice's factor, and a model suggested for the
/// draft. Every amount comes ready to show.
public struct ChatCredit: Decodable, Hashable, Sendable {
    /// How much of the estimate the plan's own reads measured.
    public enum Basis: String, Decodable, Hashable, Sendable {
        case measured, partly, estimated

        public init(from decoder: Decoder) throws {
            self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .estimated
        }
    }

    /// What the chat used so far: a share of the plan's window, or API
    /// dollars before the plan is measured, and its API price.
    public struct Spent: Decodable, Hashable, Sendable {
        public var amount: String
        public var dollars: String

        public init(amount: String, dollars: String) {
            self.amount = amount
            self.dollars = dollars
        }
    }

    /// A choice the draft may be better off with. Never picked on its own.
    public struct Suggestion: Decodable, Hashable, Sendable {
        public enum Need: String, Decodable, Hashable, Sendable {
            /// A light task: a cheaper choice would likely do.
            case light
            /// Deep work: a stronger choice may do better.
            case deep
        }

        public var need: Need
        /// The setting it changes, such as `model`.
        public var option: String
        /// The choice to send.
        public var choice: String
        /// The choice's name, such as Sonnet.
        public var name: String
        /// Its credit against the current choice, such as `~0.4×`.
        public var factor: String

        public init(need: Need, option: String, choice: String, name: String, factor: String) {
            self.need = need
            self.option = option
            self.choice = choice
            self.name = name
            self.factor = factor
        }

        /// The line above the composer, as the desktop words it.
        public var text: String {
            switch need {
            case .light: "Light task: \(name) would likely do, at \(factor) the credit."
            case .deep: "Deep work: \(name) may do better, at \(factor) the credit."
            }
        }

        /// The button's verb.
        public var useLabel: String { "Use \(name)" }

        /// What Use sends.
        public var command: ChatCommand { .setOption(id: option, value: .choice(choice)) }

        /// Whether `transcript` already runs on the suggested choice, so the
        /// suggestion is spent.
        public func taken(in transcript: Transcript) -> Bool {
            transcript.options.contains { option in
                guard option.id == self.option, case let .select(_, current) = option.kind else { return false }
                return current == choice
            }
        }
    }

    /// Whether a choice costs less or more than the current one.
    public enum Lean: Hashable, Sendable {
        case cheaper, dearer
    }

    /// How fast the plan's budget window (usually weekly) is being used
    /// compared to an even pace across it.
    public struct Pace: Decodable, Hashable, Sendable {
        public enum Window: String, Decodable, Hashable, Sendable {
            case weekly, monthly, daily, session

            public init(from decoder: Decoder) throws {
                self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .session
            }

            var adjective: String {
                switch self {
                case .weekly: "weekly"
                case .monthly: "monthly"
                case .daily: "daily"
                case .session: "5h"
                }
            }

            var spokenAdjective: String {
                switch self {
                case .weekly: "weekly"
                case .monthly: "monthly"
                case .daily: "daily"
                case .session: "5-hour"
                }
            }

            var title: String {
                switch self {
                case .weekly: "Weekly"
                case .monthly: "Monthly"
                case .daily: "Daily"
                case .session: "5h"
                }
            }
        }

        /// Pace multiplier against an even spend, such as `1.5×`.
        public var rate: String
        /// Numeric pace multiplier (`1.5` for `1.5×`).
        public var ratio: Double
        /// Which budget window this pace measures.
        public var window: Window
        /// Time until the window runs out at this pace (e.g. `1d 4h`), when
        /// ahead of pace and not yet spent.
        public var runsOut: String?
        /// Time until the window resets (e.g. `3d 12h`).
        public var resetsIn: String
        /// Whether the window is already at 100% used.
        public var exhausted: Bool

        public init(
            rate: String,
            ratio: Double,
            window: Window,
            runsOut: String? = nil,
            resetsIn: String,
            exhausted: Bool = false
        ) {
            self.rate = rate
            self.ratio = ratio
            self.window = window
            self.runsOut = runsOut
            self.resetsIn = resetsIn
            self.exhausted = exhausted
        }

        enum CodingKeys: String, CodingKey {
            case rate, ratio, window, exhausted
            case runsOut = "runs_out"
            case resetsIn = "resets_in"
        }

        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            rate = try c.decode(String.self, forKey: .rate)
            ratio = try c.decode(Double.self, forKey: .ratio)
            window = try c.decodeIfPresent(Window.self, forKey: .window) ?? .session
            runsOut = try c.decodeIfPresent(String.self, forKey: .runsOut)
            resetsIn = try c.decode(String.self, forKey: .resetsIn)
            exhausted = try c.decodeIfPresent(Bool.self, forKey: .exhausted) ?? false
        }

        /// The pace line under the spend line, such as
        /// `Using 1.5× weekly credit · runs out in 1d 4h`.
        public var line: String {
            if exhausted {
                return "\(window.title) credit spent · resets in \(resetsIn)"
            }
            if let runsOut {
                return "Using \(rate) \(window.adjective) credit · runs out in \(runsOut)"
            }
            return "Using \(rate) \(window.adjective) credit · lasts until reset"
        }

        /// The pace sentence for VoiceOver.
        public var spokenLine: String {
            if exhausted {
                return "\(window.title) credit is spent, resets in \(resetsIn)"
            }
            if let runsOut {
                return "using \(rate) your \(window.spokenAdjective) credit pace, runs out in \(runsOut), resets in \(resetsIn)"
            }
            return "using \(rate) your \(window.spokenAdjective) credit pace, lasts until reset in \(resetsIn)"
        }
    }

    /// The model family the numbers are for, such as `claude-opus-5-5`.
    public var family: String
    /// One prompt at the chat's model and thinking level.
    public var prompt: String?
    /// What the chat used so far.
    public var chat: Spent?
    /// What the last hour used.
    public var hour: String
    public var basis: Basis
    /// Stretches between two plan reads that measured it.
    public var spans: Int
    /// Each other choice's factor, by setting id, then choice id.
    public var factors: [String: [String: String]]
    public var suggestion: Suggestion?
    /// Pace against the plan's budget window (usually weekly), when known.
    public var pace: Pace?

    public init(
        family: String,
        prompt: String?,
        chat: Spent?,
        hour: String,
        basis: Basis,
        spans: Int,
        factors: [String: [String: String]],
        suggestion: Suggestion?,
        pace: Pace? = nil
    ) {
        self.family = family
        self.prompt = prompt
        self.chat = chat
        self.hour = hour
        self.basis = basis
        self.spans = spans
        self.factors = factors
        self.suggestion = suggestion
        self.pace = pace
    }

    enum CodingKeys: String, CodingKey { case family, prompt, chat, hour, basis, spans, factors, suggestion, pace }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        family = try c.decode(String.self, forKey: .family)
        prompt = try c.decodeIfPresent(String.self, forKey: .prompt)
        chat = try c.decodeIfPresent(Spent.self, forKey: .chat)
        hour = try c.decode(String.self, forKey: .hour)
        basis = try c.decodeIfPresent(Basis.self, forKey: .basis) ?? .estimated
        spans = try c.decodeIfPresent(Int.self, forKey: .spans) ?? 0
        factors = try c.decodeIfPresent([String: [String: String]].self, forKey: .factors) ?? [:]
        suggestion = try c.decodeIfPresent(Suggestion.self, forKey: .suggestion)
        pace = try c.decodeIfPresent(Pace.self, forKey: .pace)
    }

    /// The line under the composer, in parts: `1.1%/prompt`,
    /// `11% this chat`, `4.5% last hour`.
    public var parts: [String] {
        [prompt.map { "\($0)/prompt" }, chat.map { "\($0.amount) this chat" }, "\(hour) last hour"].compactMap { $0 }
    }

    /// The line as one string, its parts apart by a middle dot.
    public var line: String { parts.joined(separator: " · ") }

    /// The line as VoiceOver reads it.
    public var spokenLine: String {
        var sentences: [String] = []
        if let prompt { sentences.append("About \(prompt) of plan credit per prompt") }
        if let chat { sentences.append("this chat used \(chat.amount)") }
        sentences.append("the last hour used \(hour)")
        if let pace { sentences.append(pace.spokenLine) }
        return sentences.joined(separator: ", ")
    }

    /// The choice's factor against the current one, nil for the current
    /// choice or one the computer gave none for.
    public func factor(_ option: String?, _ choice: String) -> String? {
        option.flatMap { factors[$0]?[choice] }
    }

    /// The factor a label such as `~0.4×` or `2.1×` stands for.
    public static func ratio(_ label: String) -> Double? {
        var text = Substring(label.trimmingCharacters(in: .whitespaces))
        if text.first == "~" { text = text.dropFirst() }
        if text.last == "×" || text.last == "x" { text = text.dropLast() }
        return Double(text.trimmingCharacters(in: .whitespaces))
    }

    /// Whether `label`'s choice costs less or more; nil for about the same
    /// or a label that is no factor.
    public static func lean(_ label: String) -> Lean? {
        guard let ratio = ratio(label) else { return nil }
        if ratio < 1 { return .cheaper }
        if ratio > 1 { return .dearer }
        return nil
    }

    /// The most of a draft the computer reads, in UTF-8 bytes.
    public static let draftLimit = 16 * 1024

    /// `draft` cut to `draftLimit` bytes at a character's end.
    public static func clipped(_ draft: String) -> String {
        guard draft.utf8.count > draftLimit else { return draft }
        var bytes = 0
        var clipped = ""
        for character in draft {
            let size = character.utf8.count
            guard bytes + size <= draftLimit else { break }
            bytes += size
            clipped.append(character)
        }
        return clipped
    }
}

/// What a chat's credit estimate depends on besides the draft: its model,
/// its thinking level, and whether it is answering. A change reads the
/// credit again.
public struct ChatCreditTrigger: Hashable, Sendable {
    public var model: String?
    public var effort: String?
    public var working: Bool

    public init(model: String?, effort: String?, working: Bool) {
        self.model = model
        self.effort = effort
        self.working = working
    }

    public init(_ transcript: Transcript) {
        func current(_ category: OptionCategory) -> String? {
            for option in transcript.options where option.category == category {
                if case let .select(_, current) = option.kind { return current }
            }
            return nil
        }
        self.init(model: current(.model), effort: current(.thoughtLevel), working: transcript.answering)
    }
}

/// A suggestion the person used, hidden only while the switch it asked for
/// is pending: until the chat's model changes, and at most `pending` if the
/// switch never lands. The same suggestion offered later, as after
/// switching back, shows again.
public struct CreditDismissal: Sendable, Equatable {
    /// How long a used suggestion stays hidden when the model never changes.
    public static let pending: Duration = .seconds(10)

    private var suggestion: ChatCredit.Suggestion?
    private var model: String?
    private var at: ContinuousClock.Instant?

    public init() {}

    public mutating func used(_ suggestion: ChatCredit.Suggestion, model: String?, at: ContinuousClock.Instant) {
        self.suggestion = suggestion
        self.model = model
        self.at = at
    }

    /// Whether `suggestion` is the one just used, for a chat on `model`.
    public func hides(_ suggestion: ChatCredit.Suggestion, model: String?, now: ContinuousClock.Instant) -> Bool {
        guard let used = self.suggestion, let at, used == suggestion else { return false }
        return model == self.model && now - at < Self.pending
    }
}
