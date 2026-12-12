import SheprdRemoteCore
import SwiftUI
import UIKit

/// Settings: a short hub of pages, as the system's is. What repeats per
/// computer (alerts at the desk, push delivery, test pushes) lives on each
/// computer's page, and a problem shows once, on top.
struct SettingsView: View {
    @Environment(AppModel.self) private var model
    /// In a phone's account sheet, headed by its quick section.
    var account = false
    @AppStorage(PushRelaySetting.key, store: PushRelaySetting.store) private var pushRelay = true
    @AppStorage(AppAppearance.key) private var appearance = AppAppearance.system
    @AppStorage(AppFont.key) private var appFont = AppFont.system
    @AppStorage(LinkOpening.key) private var linkOpening = LinkOpening.sheprd
    #if DEBUG
    @State private var showingComputers = false
    @State private var showingRelays = false
    @State private var showingGitHub = false
    @State private var showingProviders = false
    @State private var showingNotifications = false
    @State private var showingSigning = false
    #endif

    var body: some View {
        List {
            if account { AccountQuickSections() }
            // The relay's error comes first and opens its controls. A
            // registration copies it into `tokens.lastError`, so the last
            // problem shows only when it says something else.
            let relayError = pushRelay ? model.tokens.pushRelay.lastError : nil
            let problem = (model.tokens.lastError ?? model.message).flatMap { $0 == relayError ? nil : $0 }
            if relayError != nil || problem != nil {
                Section {
                    if let relayError {
                        NavigationLink(value: AgentSettingsPage.notifications) {
                            ProblemRow(title: "Push relay refused this \(UIDevice.current.model)", detail: relayError)
                        }
                    }
                    if let problem {
                        ProblemRow(title: "Last problem", detail: problem)
                    }
                }
            }
            Section {
                SettingsLink("Computers", symbol: "desktopcomputer", color: .blue, value: model.fleetHealthSummary.settingsValue, page: .computers)
                SettingsLink("Fleet", symbol: "point.3.connected.trianglepath.dotted", color: .indigo, value: fleetSummary, page: .fleet)
                SettingsLink("Relays", symbol: "antenna.radiowaves.left.and.right", color: .teal,
                             value: "\(model.savedRelays.relays.count)", page: .relays)
                NavigationLink { BotsView(device: nil) } label: { Label("Shared Bots", systemImage: "person.2") }
                GitHubSettingsRow()
                ProvidersSettingsRow()
            }
            Section {
                SettingsLink("Notifications", symbol: "bell.badge.fill", color: .red, page: .notifications)
                SettingsLink("Chats", symbol: "bubble.left.and.bubble.right.fill", color: .green, page: .chats)
                SettingsLink("Voice", symbol: "waveform", color: .pink, page: .voice)
                SettingsLink("Terminal Keys", symbol: "terminal.fill", color: .gray,
                             value: "\(model.termKeys.layout.top.count + model.termKeys.layout.bottom.count)", page: .terminalKeys)
                SettingsLink("Sounds & Haptics", symbol: "speaker.wave.2.fill", color: .orange, page: .sounds)
            }
            Section {
                Picker(selection: $appearance) {
                    ForEach(AppAppearance.allCases) { Text($0.title).tag($0) }
                } label: {
                    Label { Text("Appearance") } icon: { SettingsIcon(symbol: "circle.lefthalf.filled", color: .blue) }
                }
                .pickerStyle(.menu)
                NavigationLink {
                    FontSettingsView().makesRoomForConnectionToast().raisesSheet()
                } label: {
                    LabeledContent {
                        Text(appFont.title)
                    } label: {
                        Label { Text("Font & Text Size") } icon: { SettingsIcon(symbol: "textformat", color: .purple) }
                    }
                }
                Picker(selection: $linkOpening) {
                    ForEach(LinkOpening.allCases) { Text($0.title).tag($0) }
                } label: {
                    Label { Text("Open Links In") } icon: { SettingsIcon(symbol: "safari.fill", color: .blue) }
                }
                .pickerStyle(.menu)
                SettingsLink("Privacy & Storage", symbol: "hand.raised.fill", color: .blue, page: .privacy)
                // Not an `AgentSettingsPage`: agents do not open the vault.
                NavigationLink {
                    VaultView().makesRoomForConnectionToast().raisesSheet()
                } label: {
                    Label { Text("Vault") } icon: { SettingsIcon(symbol: "lock.rectangle.stack.fill", color: .gray) }
                }
                .accessibilityIdentifier("vault")
                // As the vault: no agent sets up what approves its commits.
                NavigationLink {
                    SigningSettingsView().makesRoomForConnectionToast().raisesSheet()
                } label: {
                    Label { Text("Commit Signing") } icon: { SettingsIcon(symbol: "signature", color: .green) }
                }
                .accessibilityIdentifier("signing")
            } footer: {
                Text("Terminals stay dark in either appearance.")
            }
            DeveloperSettingsSection()
            FeedbackSection()
            Section {
                NavigationLink {
                    ChangelogView().makesRoomForConnectionToast().raisesSheet()
                } label: {
                    LabeledContent("Version", value: MobileRelease.versionName)
                }
                .accessibilityHint("Show changelog")
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .navigationDestination(for: AgentSettingsPage.self) { page in
            AgentSettingsDestination(page: page).makesRoomForConnectionToast().raisesSheet()
        }
        #if DEBUG
        .navigationDestination(isPresented: $showingComputers) { ComputersSettingsView().makesRoomForConnectionToast() }
        .task { if UserDefaults.standard.bool(forKey: "editComputers") { showingComputers = true } }
        .navigationDestination(isPresented: $showingRelays) { RelaysView().makesRoomForConnectionToast() }
        .task { if UserDefaults.standard.bool(forKey: "openRelays") { showingRelays = true } }
        .navigationDestination(isPresented: $showingGitHub) { GitHubSettingsView().makesRoomForConnectionToast() }
        .task { if UserDefaults.standard.bool(forKey: "openGitHub") { showingGitHub = true } }
        .navigationDestination(isPresented: $showingProviders) { UsageScreen().makesRoomForConnectionToast() }
        .task { if UserDefaults.standard.bool(forKey: "openProviders") { showingProviders = true } }
        .navigationDestination(isPresented: $showingNotifications) { NotificationSettingsView().makesRoomForConnectionToast() }
        .task { if UserDefaults.standard.bool(forKey: "openNotifications") { showingNotifications = true } }
        .navigationDestination(isPresented: $showingSigning) { SigningSettingsView().makesRoomForConnectionToast() }
        .task { if UserDefaults.standard.bool(forKey: "openSigning") { showingSigning = true } }
        #endif
    }

    /// Where this phone stands with the fleet, beside its row.
    private var fleetSummary: String {
        let membership = model.fleetMembership
        if membership.admitted {
            let count = membership.status?.view?.members.count ?? 0
            return count == 1 ? "1 member" : "\(count) members"
        }
        return membership.record == nil ? "Not joined" : "Waiting"
    }
}


/// One of the hub's rows: an icon, a title, a value, and the page it opens.
private struct SettingsLink: View {
    let title: LocalizedStringKey
    let symbol: String
    let color: Color
    var value: String?
    let page: AgentSettingsPage

    init(_ title: LocalizedStringKey, symbol: String, color: Color, value: String? = nil,
         page: AgentSettingsPage) {
        self.title = title
        self.symbol = symbol
        self.color = color
        self.value = value
        self.page = page
    }

    var body: some View {
        NavigationLink(value: page) {
            LabeledContent {
                if let value { Text(verbatim: value) }
            } label: {
                Label { Text(title) } icon: { SettingsIcon(symbol: symbol, color: color) }
            }
        }
    }
}

/// A review for the App Store, or a problem for GitHub, whenever the person
/// has one in mind: the rating prompt itself comes rarely (`ReviewPrompt`).
private struct FeedbackSection: View {
    @Environment(\.openURL) private var openURL

    var body: some View {
        Section {
            row("Rate Sheprd", symbol: "star.fill", color: .yellow) {
                // The App Store app, not the in-app browser.
                UIApplication.shared.open(AppFeedback.reviewURL)
            }
            row("Report a Problem", symbol: "ladybug.fill", color: .green) {
                let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? ""
                let device = UIDevice.current
                if let url = AppFeedback.issueURL(version: version, system: "\(device.systemName) \(device.systemVersion)") {
                    openURL(url)
                }
            }
        } footer: {
            Text("Problems open as public GitHub issues.")
        }
    }

    private func row(_ title: LocalizedStringKey, symbol: String, color: Color, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label { Text(title).foregroundStyle(Color.primary) } icon: { SettingsIcon(symbol: symbol, color: color) }
        }
    }
}

/// The one problem Settings shows, above everything else.
private struct ProblemRow: View {
    let title: String
    let detail: String

    var body: some View {
        Label {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                Text(detail).font(.footnote).foregroundStyle(.secondary)
            }
        } icon: {
            SettingsIcon(symbol: "exclamationmark.triangle.fill", color: .orange)
        }
    }
}

/// Settings > Font & Text Size: live-previewed system & geek monospace fonts plus text scaling.
private struct FontSettingsView: View {
    @AppStorage(AppFont.key) private var appFont = AppFont.system
    @AppStorage(AppTextSize.key) private var textSize = AppTextSize.standard

    var body: some View {
        List {
            Section("Preview") {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Sheprd · \(appFont.title)")
                        .font(appFont.font(for: .headline, weight: .semibold))
                    Text("The quick brown fox jumps over 0123456789 -> != []")
                        .font(appFont.font(for: .subheadline))
                        .foregroundStyle(.secondary)
                }
                .padding(.vertical, 4)
            }
            Section("Text Size") {
                Picker("Text Size", selection: $textSize) {
                    ForEach(AppTextSize.allCases) { size in
                        Text(size.title).tag(size)
                    }
                }
                .pickerStyle(.segmented)
            }
            Section("Typeface") {
                ForEach(AppFont.allCases) { font in
                    Button {
                        appFont = font
                    } label: {
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(font.title)
                                    .font(font.font(for: .body, weight: .medium))
                                    .foregroundStyle(.primary)
                                Text(font.subtitle)
                                    .font(font.font(for: .footnote))
                                    .foregroundStyle(.secondary)
                            }
                            Spacer()
                            if appFont == font {
                                Image(systemName: "checkmark")
                                    .foregroundStyle(.tint)
                                    .fontWeight(.semibold)
                            }
                        }
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                }
            }
        }
        .navigationTitle("Font & Text Size")
        .navigationBarTitleDisplayMode(.inline)
    }
}
