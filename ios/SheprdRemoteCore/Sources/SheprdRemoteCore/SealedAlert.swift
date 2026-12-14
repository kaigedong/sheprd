import CryptoKit
import Foundation

/// What a sealed APNs alert holds once the Notification Service Extension
/// opens it (`NotificationSeal`): the daemon writes the same keys
/// (`crates/sheprd-remote-control/src/apns`), and `Fixtures/notify` holds
/// both sides to them. APNs itself only sees "Sheprd", "New activity", and
/// ciphertext.
public struct SealedAlert: Codable, Hashable, Sendable {
    public enum Kind: String, Codable, Hashable, Sendable {
        case prReady = "pr_ready"
        case question
        case turnEnded = "turn_ended"
        /// An agent in a plain terminal waits for the user, or finished:
        /// no chat to answer or reply in, so no actions.
        case terminalAsking = "terminal_asking"
        case terminalDone = "terminal_done"
        case error
        /// A commit waits for this phone's signature. Its `pane` names the
        /// request, not a chat.
        case signature
        /// A test push the user sent from Settings (`PushTestReceipts`).
        case test
        case other

        public init(from decoder: Decoder) throws {
            self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .other
        }

        /// Whether it is about an agent in a plain terminal.
        public var isTerminal: Bool { self == .terminalAsking || self == .terminalDone }
    }

    /// The request a signature alert's `pane` names (`sign:ID`), if it is one.
    public static func signatureRequest(pane: String) -> String? {
        pane.hasPrefix("sign:") ? String(pane.dropFirst(5)) : nil
    }

    public struct Permission: Codable, Hashable, Sendable {
        public var id: PermissionId
        public var options: [ChatActivityState.Option]
        /// Full permission title for showing the question sheet at once on
        /// tap; absent from older computers, generic privacy, or payloads
        /// where it did not fit APNs's 4 KB limit.
        public var title: String?
        /// Structured question with choices, when the agent asked one.
        public var question: AskedQuestion?

        public init(
            id: PermissionId,
            options: [ChatActivityState.Option],
            title: String? = nil,
            question: AskedQuestion? = nil
        ) {
            self.id = id
            self.options = options
            self.title = title
            self.question = question
        }
    }

    public var kind: Kind
    /// Closes the chat's notifications instead of showing one.
    public var clear: Bool
    /// The computer's CA fingerprint, 64 uppercase hex digits.
    public var computer: String
    public var pane: String
    public var title: String
    /// Optional context below the headline, such as the repository and PR number.
    /// Older computers leave it out and put the place in `body`.
    public var subtitle: String
    public var body: String
    public var badge: Int?
    public var permission: Permission?
    /// The agent asked for attention with `::wizz`: the alert buzzes.
    public var wizz: Bool
    /// A test push's id, which the extension records on arrival.
    public var test: String?
    /// The computer's notification decision this is a copy of, the same in
    /// every copy (`SeenAlerts`); older computers leave it out.
    public var event: String?
    /// The pull request a finished turn created or pushed to, as the
    /// computer wrote it; `pullRequest` is it once checked.
    public var pr: String?
    /// The message the agent suggested sending next (`::next`), for a
    /// finished turn under excerpt privacy; `nextStep` is it once checked.
    public var next: String?
    /// The other suggestions, in order, after `next`; older computers, and
    /// a payload too large to hold them, leave it out. `nextSteps` is them
    /// once checked.
    public var more: [String]?
    /// Whether a terminal agent's conversation opens as a read-only chat on
    /// its pane, beside the terminal; older computers leave it out.
    public var transcript: Bool

    enum CodingKeys: String, CodingKey {
        case kind, clear, computer, pane, title, subtitle, body, badge, permission, wizz, test, event, pr, next, more, transcript
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        kind = try c.decodeIfPresent(Kind.self, forKey: .kind) ?? .other
        clear = try c.decodeIfPresent(Bool.self, forKey: .clear) ?? false
        computer = try c.decode(String.self, forKey: .computer)
        pane = try c.decode(String.self, forKey: .pane)
        title = try c.decodeIfPresent(String.self, forKey: .title) ?? ""
        subtitle = try c.decodeIfPresent(String.self, forKey: .subtitle) ?? ""
        body = try c.decodeIfPresent(String.self, forKey: .body) ?? ""
        badge = try c.decodeIfPresent(Int.self, forKey: .badge)
        permission = try c.decodeIfPresent(Permission.self, forKey: .permission)
        wizz = try c.decodeIfPresent(Bool.self, forKey: .wizz) ?? false
        test = try c.decodeIfPresent(String.self, forKey: .test)
        event = try c.decodeIfPresent(String.self, forKey: .event)
        pr = try c.decodeIfPresent(String.self, forKey: .pr)
        next = try c.decodeIfPresent(String.self, forKey: .next)
        more = try c.decodeIfPresent([String].self, forKey: .more)
        transcript = try c.decodeIfPresent(Bool.self, forKey: .transcript) ?? false
    }

    /// Whether tapping this alert opens the terminal rather than a chat.
    public var opensTerminal: Bool { kind.isTerminal && !transcript }

    /// The verified destination for a ready alert or a finished turn’s Open PR action.
    public var pullRequest: AlertPullRequest? {
        guard kind == .turnEnded || kind == .prReady else { return nil }
        return pr.flatMap(AlertPullRequest.init)
    }

    /// The message a finished turn offers to send next: its `next`, when
    /// it holds one to `NextDirective.maxLength` characters.
    public var nextStep: String? { nextSteps.first }

    /// The messages a finished turn offers to send next, the main one
    /// first: its `next`, then its `more`, each holding one to
    /// `NextDirective.maxLength` characters, without duplicates, at most
    /// `NextDirective.maxOffered`. Empty without a valid `next`.
    public var nextSteps: [String] {
        guard kind == .turnEnded, !clear, let next, let main = Self.suggestion(next) else { return [] }
        var offered = [main]
        for text in more ?? [] {
            NextDirective.offer(Self.suggestion(text), to: &offered)
        }
        return offered
    }

    private static func suggestion(_ raw: String) -> String? {
        let text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, text.unicodeScalars.count <= NextDirective.maxLength else { return nil }
        return text
    }

    /// The text the notification shows: the body, then each suggested next
    /// message on a line of its own, whole, as an action's title may be cut.
    public var shownBody: String {
        let lines = nextSteps.map { "Next: \($0)" }
        guard !lines.isEmpty else { return body }
        return ([body].filter { !$0.isEmpty } + lines).joined(separator: "\n")
    }

    /// The full permission request to show at once when the person taps a
    /// question notification, before the chat finishes loading. `nil` when
    /// the push did not carry enough to show it faithfully (older computers,
    /// generic privacy, or a question too large for APNs's 4 KB limit).
    public var askedPermission: SheprdRemoteCore.Permission? {
        guard kind == .question, !clear, let permission else { return nil }
        let options = permission.options.map {
            PermissionOption(id: $0.id, kind: $0.kind, name: $0.name)
        }
        if let question = permission.question {
            let title = permission.title.flatMap { $0.isEmpty ? nil : $0 } ?? question.text
            return SheprdRemoteCore.Permission(
                id: permission.id,
                title: title,
                options: options,
                question: question
            )
        }
        guard let title = permission.title, !title.isEmpty, !options.isEmpty else { return nil }
        return SheprdRemoteCore.Permission(
            id: permission.id,
            title: title,
            options: options
        )
    }

    /// Opens an APNs payload's `sealed` field with the device's key.
    public static func open(
        _ sealed: String,
        device: P256.KeyAgreement.PublicKey,
        agree: (P256.KeyAgreement.PublicKey) throws -> SharedSecret
    ) throws -> SealedAlert {
        guard let bytes = Base64URL.decode(sealed) else { throw NotificationSeal.Failure.format }
        let plaintext = try NotificationSeal.open(bytes, device: device, agree: agree)
        return try JSONDecoder().decode(SealedAlert.self, from: plaintext)
    }

    /// The notification's category and its actions.
    public var presentation: AlertPresentation { AlertPresentation(self) }
}

/// The category a notification shows its actions under. iOS ties actions
/// to categories, so each distinct set of answers gets its own category,
/// named by a digest of the answers, which the extension registers before
/// it hands the notification over.
public struct AlertPresentation: Hashable, Sendable {
    public struct Action: Hashable, Sendable {
        public enum Style: Hashable, Sendable {
            case plain
            /// Shown in red.
            case destructive
            /// Asks for Face ID or the passcode first: "always" answers.
            case authenticated
            /// A text field; its text becomes the next prompt.
            case textInput(placeholder: String)
            /// Brings the app to the front, unlocking the phone first.
            case foreground
        }

        public var id: String
        public var title: String
        public var style: Style
        /// An SF Symbol shown beside the title.
        public var icon: String?
    }

    public var category: String?
    public var actions: [Action]

    /// Answers from a notification, at most four as iOS shows.
    public static let maxAnswers = 4
    static let answerPrefix = "answer:"
    static let replyAction = "reply"
    /// Opens the pull request a finished turn created or pushed to.
    public static let openPullRequestAction = "open-pr"
    /// Sends the message the agent suggested next, which the notification
    /// keeps as `AlertKeys.next`.
    public static let sendNextAction = "send-next"
    /// What the action sending one of the other suggestions is named by,
    /// before its place in `AlertKeys.more`: `send-next:0`, `send-next:1`.
    public static let sendMoreActionPrefix = "send-next:"
    public static let finishedCategory = "finished"
    /// A finished turn's category when it offers its suggested next message.
    public static let nextStepCategory = "finished.next"
    /// What a finished turn's category starts with when it offers a pull
    /// request: the action's title names its number, so each number gets
    /// its own category.
    public static let pullRequestCategoryPrefix = "finished.pr."
    /// The same, for a finished turn that offers its suggested next message too.
    public static let nextStepPullRequestCategoryPrefix = "finished.next.pr."
    /// What a finished turn's category starts with when it offers several
    /// suggestions: each action is titled by its text, so each set of
    /// suggestions, and pull request, gets its own category, named by a digest.
    public static let nextStepsCategoryPrefix = "finished.nexts."

    static let reply = Action(id: replyAction, title: "Reply", style: .textInput(placeholder: "Next prompt"), icon: "arrowshape.turn.up.left")
    /// Sends a prompt, which can make an agent do anything, so a locked
    /// phone asks for Face ID or the passcode first, as Reply does.
    static let sendNext = Action(id: sendNextAction, title: "Send next step", style: .authenticated, icon: "arrow.up.circle")

    /// A finished turn's Reply, which the app registers at launch.
    public static let finished = AlertPresentation(category: finishedCategory, actions: [reply])

    init(category: String?, actions: [Action]) {
        self.category = category
        self.actions = actions
    }

    init(_ alert: SealedAlert) {
        switch alert.kind {
        case .question:
            let options = Array((alert.permission?.options ?? []).prefix(Self.maxAnswers))
            guard !options.isEmpty else {
                category = nil
                actions = []
                return
            }
            actions = options.map { option in
                let style: Action.Style = switch option.kind {
                case .allowAlways, .rejectAlways: .authenticated
                case .rejectOnce: .destructive
                default: .plain
                }
                return Action(id: Self.answerPrefix + option.id, title: option.name, style: style)
            }
            let digest = SHA256.hash(data: Data(options.map { "\($0.id)\u{1f}\($0.name)\u{1f}\($0.kind.rawValue)" }.joined(separator: "\u{1e}").utf8))
            category = "question." + digest.prefix(8).map { String(format: "%02x", $0) }.joined()
        case .turnEnded:
            let steps = alert.nextSteps
            if steps.count > 1 {
                self = Self.offering(steps, pull: alert.pullRequest)
                return
            }
            let next = !steps.isEmpty
            actions = (next ? [Self.sendNext] : []) + [Self.reply]
            guard let pull = alert.pullRequest else {
                category = next ? Self.nextStepCategory : Self.finishedCategory
                return
            }
            category = (next ? Self.nextStepPullRequestCategoryPrefix : Self.pullRequestCategoryPrefix) + String(pull.number)
            actions.append(Self.openPullRequest(pull))
        case .prReady, .terminalAsking, .terminalDone, .error, .signature, .test, .other:
            category = nil
            actions = []
        }
    }

    static func openPullRequest(_ pull: AlertPullRequest) -> Action {
        Action(id: openPullRequestAction, title: "Open PR #\(pull.number)", style: .foreground, icon: "arrow.triangle.pull")
    }

    /// A finished turn offering several suggestions: one action each,
    /// titled by its text, the main one first, then Reply and Open PR.
    /// iOS shows at most `maxAnswers` actions, so Reply and Open PR keep
    /// their place and the last suggestions give way; the body lists them all.
    private static func offering(_ all: [String], pull: AlertPullRequest?) -> AlertPresentation {
        let steps = Array(all.prefix(maxAnswers - 1 - (pull == nil ? 0 : 1)))
        let sends = steps.enumerated().map { index, text in
            Action(
                id: index == 0 ? sendNextAction : sendMoreActionPrefix + String(index - 1),
                title: text, style: .authenticated, icon: index == 0 ? "arrow.up.circle.fill" : "arrow.up.circle"
            )
        }
        let named = steps + (pull.map { ["\u{1d}#\($0.number)"] } ?? [])
        let digest = SHA256.hash(data: Data(named.joined(separator: "\u{1e}").utf8))
        return AlertPresentation(
            category: nextStepsCategoryPrefix + digest.prefix(8).map { String(format: "%02x", $0) }.joined(),
            actions: sends + [reply] + (pull.map { [openPullRequest($0)] } ?? [])
        )
    }

    /// The command a tapped action sends, given the notification's
    /// permission, for Reply the text typed, and for a Send next step the
    /// message the notification suggested: `next`, or one of `more`.
    public static func command(
        action: String, permission: PermissionId?, text: String?, next: String? = nil, more: [String] = []
    ) -> ChatCommand? {
        if action == sendNextAction, let next = next?.trimmingCharacters(in: .whitespacesAndNewlines), !next.isEmpty {
            return .prompt(text: next)
        }
        if action.hasPrefix(sendMoreActionPrefix), let index = Int(action.dropFirst(sendMoreActionPrefix.count)),
           more.indices.contains(index) {
            let chosen = more[index].trimmingCharacters(in: .whitespacesAndNewlines)
            return chosen.isEmpty ? nil : .prompt(text: chosen)
        }
        if action.hasPrefix(answerPrefix), let permission {
            let option = String(action.dropFirst(answerPrefix.count))
            return option.isEmpty ? nil : .answer(permission: permission, option: option)
        }
        if action == replyAction, let text = text?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty {
            return .prompt(text: text)
        }
        return nil
    }
}

/// Checks a Live Activity's answer against the chat it names. Every paired
/// computer holds the push-to-start token, so any of them can start an
/// activity that names another computer's chat; answering only when that
/// chat really waits on the question the activity showed, with the same
/// answer under the same name and kind, keeps one computer from steering
/// an answer to another.
public enum ActivityAnswer {
    /// The daemon's cut of a question for an activity
    /// (`push::triggers::EXCERPT_CHARS`), in Unicode scalars as Rust counts.
    public static let excerptLength = 120

    /// Whether `permission` in `transcript` is the question the activity
    /// showed as `question`, and offers `option` exactly as it was shown.
    /// "Always" answers never go from the lock screen, judged by the real
    /// chat's kind, not the activity's.
    public static func matches(
        question: String,
        permission: PermissionId,
        option: ChatActivityState.Option,
        in transcript: Transcript
    ) -> Bool {
        guard let waiting = transcript.permissions.first(where: { $0.id == permission }),
              let real = waiting.options.first(where: { $0.id == option.id }),
              real.kind == option.kind, real.name == option.name,
              real.kind != .allowAlways, real.kind != .rejectAlways
        else { return false }
        return excerpt(waiting.title) == question
    }

    /// The daemon's `excerpt`: whitespace collapsed to single spaces, and
    /// past `excerptLength` scalars, cut and ended with an ellipsis.
    public static func excerpt(_ text: String) -> String {
        let words = text.unicodeScalars
            .split(whereSeparator: { $0.properties.isWhitespace })
            .map { String(String.UnicodeScalarView($0)) }
        let line = words.joined(separator: " ")
        guard line.unicodeScalars.count > excerptLength else { return line }
        var cut = String.UnicodeScalarView(line.unicodeScalars.prefix(excerptLength - 1))
        while let last = cut.last, last.properties.isWhitespace { cut.removeLast() }
        return String(cut) + "\u{2026}"
    }
}
