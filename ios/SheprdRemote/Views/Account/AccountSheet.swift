import SheprdRemoteCore
import SwiftUI

/// A phone's account sheet: it opens at half height on what is used
/// often (`AccountQuickSections`), and scrolling up raises it into every
/// setting below, in the same list. Settings pages push inside it, so
/// Back returns to the sheet where it was left. iPad and wide windows
/// keep Settings as a sidebar tab instead.
struct AccountSheet: View {
    @Environment(AppModel.self) private var model
    @Environment(WindowState.self) private var window
    @State private var detent = PresentationDetent.medium

    var body: some View {
        @Bindable var window = window
        NavigationStack(path: Bindable(model.agents).settingsPath) {
            SettingsView(account: true)
                // Tighter, so the plan limits show at half height.
                .listSectionSpacing(.compact)
                .makesRoomForConnectionToast()
                // The quick section heads the list instead of a title.
                .toolbar(.hidden, for: .navigationBar)
        }
        .connectionToast(pairing: $window.pairing)
        .environment(\.raiseSheet, RaiseSheet { detent = .large })
        .presentationDetents([.medium, .large], selection: $detent)
        .presentationDragIndicator(.visible)
        // An agent's open, a highlight, or a guide shows a page at once.
        .onChange(of: model.agents.settingsPath, initial: true) { _, path in
            if !path.isEmpty { detent = .large }
        }
        // As the iPad's workspace sheet does: what the window would present
        // goes over this sheet rather than behind it.
        .browsesLinks(othersToSystem: true)
        .sheet(isPresented: $window.pairing) { PairView().environment(model) }
        .sheet(item: Bindable(model).creating) { CreatingSheet(creating: $0).environment(model) }
        .sheet(item: Bindable(model).voice) { VoiceSheet(session: $0).environment(model) }
        .signingSheet(model, when: true)
        .sheet(item: Bindable(model).pendingPullRequest) { PullRequestSheet(route: $0).environment(model) }
        .alert(model.noticeTitle ?? "Not sent", isPresented: Binding(
            get: { model.notice != nil },
            set: { if !$0 { model.notice = nil; model.noticeTitle = nil } }
        )) {
        } message: {
            Text(model.notice ?? "")
        }
        .nearbyCard(window)
        .onAppear { window.panelOpen = true }
        .onDisappear { window.panelOpen = false }
        #if DEBUG
        .task { if UserDefaults.standard.string(forKey: "accountDetent") == "large" { detent = .large } }
        #endif
    }
}

/// Raises the account sheet to full height, for a page pushed in it.
struct RaiseSheet {
    let action: () -> Void
    func callAsFunction() { action() }
}

extension EnvironmentValues {
    @Entry var raiseSheet: RaiseSheet?
}

extension View {
    /// A settings page raises the account sheet it opens in.
    func raisesSheet() -> some View {
        modifier(RaisesSheet())
    }
}

private struct RaisesSheet: ViewModifier {
    @Environment(\.raiseSheet) private var raise

    func body(content: Content) -> some View {
        content.onAppear { raise?() }
    }
}
