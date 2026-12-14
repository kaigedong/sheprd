import SheprdRemoteCore
import UserNotifications

/// Keys a shown notification's `userInfo` carries once opened.
enum AlertKeys {
    static let computer = "computer"
    /// The computer's notification decision (`SealedAlert.event`), which
    /// a copy arriving again finds its first by.
    static let event = "event"
    static let pane = "pane"
    static let permission = "permission"
    /// The full `Permission` encoded as JSON (`SealedAlert.askedPermission`),
    /// so tapping the notification shows the question sheet before the chat loads.
    static let question = "question"
    /// A tap opens the pull request itself instead of a chat.
    static let prReady = "prReady"
    /// The pull request the alert can open
    /// (`AlertPullRequest`), as its address.
    static let pullRequest = "pr"
    /// The message a finished turn suggests sending next
    /// (`SealedAlert.nextStep`), which Send next step sends.
    static let next = "next"
    /// Its other suggestions, in order (`SealedAlert.nextSteps` after the
    /// first), which the `send-next:N` actions send.
    static let more = "more"
    /// Set when the pane is a terminal's, which a tap opens.
    static let terminal = "terminal"

    /// A chat's notification thread. Pane ids are only unique on one
    /// computer, so the thread names the computer too.
    static func thread(computer: String, pane: String) -> String {
        "\(computer)/\(pane)"
    }

    /// Whether `content` is one of the chat's notifications.
    static func belongs(_ content: UNNotificationContent, computer: String, pane: String) -> Bool {
        content.userInfo[Self.computer] as? String == computer && content.userInfo[Self.pane] as? String == pane
    }
}

/// Registers the category a notification's actions hang on. Questions get
/// one category per distinct set of answers, and finished turns one per
/// pull request number, with or without a suggested next message, or one
/// per set of several suggestions, whose actions are titled by them, so the
/// Notification Service Extension adds each
/// before showing its notification, keeping only the most recent few of
/// each family.
enum NotificationCategories {
    static let maxQuestionCategories = 16
    static let families = [
        "question.", AlertPresentation.pullRequestCategoryPrefix, AlertPresentation.nextStepPullRequestCategoryPrefix,
        AlertPresentation.nextStepsCategoryPrefix,
    ]

    static func register(_ presentation: AlertPresentation) async {
        guard let id = presentation.category else { return }
        let center = UNUserNotificationCenter.current()
        var categories = await center.notificationCategories()
        if categories.contains(where: { $0.identifier == id }) { return }
        if let family = families.first(where: id.hasPrefix) {
            let kin = categories.filter { $0.identifier.hasPrefix(family) }
            if kin.count >= maxQuestionCategories, let oldest = kin.first {
                categories.remove(oldest)
            }
        }
        categories.insert(category(id, presentation.actions))
        center.setNotificationCategories(categories)
    }

    static func category(_ id: String, _ actions: [AlertPresentation.Action]) -> UNNotificationCategory {
        UNNotificationCategory(
            identifier: id,
            actions: actions.map(action),
            intentIdentifiers: [],
            options: []
        )
    }

    private static func action(_ action: AlertPresentation.Action) -> UNNotificationAction {
        let icon = action.icon.map { UNNotificationActionIcon(systemImageName: $0) }
        return switch action.style {
        case let .textInput(placeholder):
            // A prompt can make an agent do anything, so a locked phone
            // asks for Face ID or the passcode first.
            UNTextInputNotificationAction(identifier: action.id, title: action.title, options: [.authenticationRequired], icon: icon, textInputButtonTitle: "Send", textInputPlaceholder: placeholder)
        case .destructive:
            UNNotificationAction(identifier: action.id, title: action.title, options: [.destructive], icon: icon)
        case .authenticated:
            UNNotificationAction(identifier: action.id, title: action.title, options: [.authenticationRequired], icon: icon)
        case .foreground:
            UNNotificationAction(identifier: action.id, title: action.title, options: [.foreground], icon: icon)
        case .plain:
            UNNotificationAction(identifier: action.id, title: action.title, options: [], icon: icon)
        }
    }
}
