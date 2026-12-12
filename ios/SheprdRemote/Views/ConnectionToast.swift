import SheprdRemoteCore
import SwiftUI
import UIKit

/// Connection C: a capsule above the tab bar that says which computers
/// are not live. Connecting shows only after a moment, since the link is
/// usually back before anyone could read it; it slides away once live.
///
/// It never stands in the way: it hides while the keyboard is up and on
/// screens with their own input at the bottom (chats, terminals), and a
/// tap anywhere on it keeps it away for those computers until each is
/// online again (`LinkNotice`). Links retry by themselves, sooner when the
/// network changes or the app comes back, so it offers no Retry.
struct ConnectionToast: View {
    @Environment(AppModel.self) private var model
    @Environment(WindowState.self) private var window: WindowState?
    @Binding var pairing: Bool
    /// Whether connecting has lasted long enough to mention.
    @State private var patient = false
    @State private var keyboard = false

    /// How long a link may connect before the toast says so.
    static let grace: Duration = .seconds(1.5)

    var body: some View {
        let connections = model.fleet.signals.connections
        let connecting = connections.filter { $0.presentedStatus == .connecting }.map(\.id)
        let online = Set(connections.filter(\.isOnline).map(\.id))
        let notice = keyboard || (window?.typing ?? 0) > 0 ? nil : LinkNotice.worst(
            connections.map { ($0.id, $0.presentedStatus) },
            patient: patient,
            dismissed: model.dismissedNotices,
            // Home's cards ask about unpaired computers instead.
            skipping: window?.home == true ? [.revoked] : []
        )
        Group {
            if let notice {
                toast(notice, connections: connections)
                    .padding(.horizontal, Tokens.Space.xl).padding(.bottom, Tokens.Space.m)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .animation(.spring(duration: 0.35), value: notice)
        .task(id: connecting) {
            patient = false
            guard !connecting.isEmpty else { return }
            try? await Task.sleep(for: Self.grace)
            patient = !Task.isCancelled
        }
        .onChange(of: online) { _, online in
            model.dismissedNotices = LinkNotice.cleared(model.dismissedNotices, online: online)
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { _ in keyboard = true }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in keyboard = false }
    }

    @ViewBuilder
    private func toast(_ notice: LinkNotice, connections: [FleetSignals.MachineConnection]) -> some View {
        let named = connections.filter { notice.devices.contains($0.id) }
        let names = named.map { model.displayName($0.computer) }
        let close = { model.dismissedNotices.formUnion(notice.keys) }
        switch notice.kind {
        case .connecting:
            ToastCapsule(lead: .progress, title: "Connecting to \(Self.list(names))", tap: close)
        case .relayBanned:
            ToastCapsule(lead: .symbol("nosign", .red), title: "Relay banned your network address", tap: close) {
                Text(Self.list(names))
            }
        case .offline:
            // The oldest view still shown is the one worth dating.
            let since = named.compactMap(\.offlineSince).min()
            let reason = named.lazy.compactMap { if case let .offline(reason) = $0.presentedStatus { reason } else { nil } }.first ?? ""
            ToastCapsule(
                lead: .symbol("wifi.slash", .orange),
                title: names.count == 1 ? "\(names[0]) is offline" : "\(names.count) computers are offline",
                tap: close
            ) {
                Text(since.map { "Showing chats as of \(Self.time($0))" } ?? reason).lineLimit(1)
            }
        case .outdated:
            ToastCapsule(
                lead: .symbol("arrow.up.circle", .orange),
                title: names.count == 1 ? "\(names[0]) needs a newer Sheprd" : "\(names.count) computers need a newer Sheprd",
                tap: close
            ) {
                Text("Update Sheprd there to see its chats").lineLimit(1)
            }
        case .revoked:
            ToastCapsule(
                lead: .symbol("laptopcomputer.slash", .red),
                title: "\(Self.list(names)) unpaired this phone",
                action: SurfaceAction(label: "Pair") { pairing = true },
                tap: close
            ) {
                Text("Pair again to see its chats").lineLimit(1)
            }
        }
    }

    static func list(_ names: [String]) -> String {
        names.count == 1 ? names[0] : "\(names.count) computers"
    }

    /// The time alone today, the day and time before.
    static func time(_ date: Date) -> String {
        Calendar.current.isDateInToday(date)
            ? date.formatted(date: .omitted, time: .shortened)
            : date.formatted(.dateTime.month(.abbreviated).day().hour().minute())
    }
}

/// How tall the connection toast over a screen is, 0 when none shows. An
/// object rather than an environment value: a changed value redraws every
/// open menu below it, and iOS scrolls a menu drawn again back to its top.
@MainActor
@Observable
private final class ConnectionToastSpace {
    var height: CGFloat = 0
}

extension View {
    /// Says at the bottom which computers are not live, on this view and
    /// on every screen a navigation stack it wraps pushes. Those screens
    /// make room for it with `makesRoomForConnectionToast`.
    func connectionToast(pairing: Binding<Bool>) -> some View {
        modifier(ConnectionToastHost(pairing: pairing))
    }

    /// Lets this screen scroll its last rows above the connection toast.
    /// A `safeAreaInset` around a navigation stack never reaches the lists
    /// of the screens inside it, so each screen insets itself.
    func makesRoomForConnectionToast() -> some View {
        modifier(ConnectionToastRoom())
    }

    /// For a screen with its own input at the bottom: its window's
    /// connection toast stays away while it shows.
    func hidesConnectionToast() -> some View {
        modifier(HidesConnectionToast())
    }
}

private struct ConnectionToastHost: ViewModifier {
    @Environment(WindowState.self) private var window: WindowState?
    @Binding var pairing: Bool
    @State private var space = ConnectionToastSpace()

    func body(content: Content) -> some View {
        let hasInput = (window?.typing ?? 0) > 0
        // A chat or terminal may be in the other iPad column. Reserve
        // space outside navigation so neither toolbar nor input is covered.
        content
            .environment(space)
            .creationNoticesAbove(when: hasInput)
            .overlay(alignment: .bottom) {
                VStack(spacing: 0) {
                    if !hasInput {
                        AnnouncementToast()
                        CreationToast()
                    }
                    ConnectionToast(pairing: $pairing)
                }
                .onGeometryChange(for: CGFloat.self, of: \.size.height) { space.height = $0 }
            }
    }
}

private struct ConnectionToastRoom: ViewModifier {
    @Environment(ConnectionToastSpace.self) private var space: ConnectionToastSpace?

    func body(content: Content) -> some View {
        content.safeAreaInset(edge: .bottom, spacing: 0) { Color.clear.frame(height: space?.height ?? 0) }
    }
}

private struct HidesConnectionToast: ViewModifier {
    @Environment(WindowState.self) private var window: WindowState?

    func body(content: Content) -> some View {
        content
            .onAppear { window?.typing += 1 }
            .onDisappear { window.map { $0.typing = max(0, $0.typing - 1) } }
    }
}
