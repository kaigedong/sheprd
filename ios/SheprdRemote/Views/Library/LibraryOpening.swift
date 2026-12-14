import SheprdRemoteCore
import SwiftUI
import UIKit

/// An item the person asked for, from any list of the Library.
struct LibraryOpening: Identifiable, Equatable {
    enum Intent { case view, chat }

    let id = UUID()
    let entry: LibraryEntry
    /// The list it was in, whose pictures the viewer swipes through.
    var among: [LibraryEntry] = []
    var intent = Intent.view
}

extension View {
    /// Opens what `opened` is set to: a link where Settings says, anything
    /// else in the viewer over this view, or the chat it came from.
    func opensLibrary(_ opened: Binding<LibraryOpening?>) -> some View {
        modifier(OpensLibrary(opened: opened))
    }

    /// A Library row's long-press menu, also offered to VoiceOver.
    func libraryMenu(_ entry: LibraryEntry, opened: Binding<LibraryOpening?>) -> some View {
        contextMenu { LibraryMenu(entry: entry, opened: opened) }
            .accessibilityActions { LibraryMenu(entry: entry, opened: opened, shares: false) }
    }
}

/// A row that opens its item when tapped. A link opens in a browser, which
/// knows nothing of its chat, so its row also has a button for its menu;
/// the viewer has those actions for everything else.
struct LibraryRowButton: View {
    let entry: LibraryEntry
    var among: [LibraryEntry] = []
    @Binding var opened: LibraryOpening?

    var body: some View {
        HStack(spacing: 0) {
            Button { open() } label: { LibraryRow(entry: entry) }
                .buttonStyle(.plain)
            if entry.item.kind == .link {
                Menu {
                    Button("Open", systemImage: "safari") { open() }
                    LibraryMenu(entry: entry, opened: $opened)
                } label: {
                    Image(systemName: "ellipsis").font(.body.weight(.semibold)).foregroundStyle(.secondary)
                        .frame(width: Tokens.Size.tapTargetIOS, height: Tokens.Size.tapTargetIOS)
                        .contentShape(.rect)
                }
                // In a list, a plain button alone takes its own taps.
                .buttonStyle(.plain)
                .accessibilityLabel("Actions for \(entry.item.label)")
            }
        }
        .libraryMenu(entry, opened: $opened)
    }

    private func open() { opened = LibraryOpening(entry: entry, among: among) }
}

private struct LibraryMenu: View {
    let entry: LibraryEntry
    @Binding var opened: LibraryOpening?
    /// The share sheet cannot open from a VoiceOver action.
    var shares = true

    var body: some View {
        if let link = entry.item.link {
            Button("Copy Link", systemImage: "doc.on.doc") {
                UIPasteboard.general.url = link
                Feedback.shared.touch(.tap)
            }
            if shares { ShareLink(item: link) }
        }
        Button("Show in Chat", systemImage: "bubble.left") { opened = LibraryOpening(entry: entry, intent: .chat) }
    }
}

/// Opens a route from wherever a Library list is: a window of its own, the
/// iPad's sidebar, a tab's stack, or else as a link to it would.
@MainActor
enum LibraryNavigation {
    static func open(_ route: Route, window: WindowRoutes?, opener: RouteOpener?, stack: StackPush?, model: AppModel) {
        if let window {
            window.push(route)
        } else if let opener {
            opener.open(route)
        } else if let stack {
            stack.push(route)
        } else {
            model.pendingRoute = route
        }
    }
}

private struct OpensLibrary: ViewModifier {
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL
    @Environment(ChatJumps.self) private var jumps: ChatJumps?
    @Environment(\.windowRoutes) private var windowRoutes
    @Environment(\.routeOpener) private var opener
    @Environment(\.stackPush) private var stackPush
    @Binding var opened: LibraryOpening?
    @State private var viewed: LibraryOpening?
    /// The chat the viewer asked for as it closed: navigating while it is
    /// still up would push behind it.
    @State private var leavingFor: LibraryDestination?
    @State private var closed: LibraryEntry?

    func body(content: Content) -> some View {
        content
            .onChange(of: opened) { _, opening in
                guard let opening else { return }
                opened = nil
                open(opening)
            }
            .fullScreenCover(item: $viewed, onDismiss: {
                guard let route = leavingFor else { return }
                leavingFor = nil
                go(route)
            }) { opening in
                LibraryViewer(opening: opening) { leavingFor = $0 }.environment(model)
            }
            .libraryChatClosed($closed)
    }

    private func open(_ opening: LibraryOpening) {
        switch opening.intent {
        case .chat:
            if let route = model.fleet.libraryRoute(opening.entry) { go(route) } else { closed = opening.entry }
        case .view:
            guard opening.entry.item.kind == .link else {
                viewed = opening
                return
            }
            if let link = opening.entry.item.link { openURL(link) }
        }
    }

    private func go(_ destination: LibraryDestination) {
        if case let .chat(key, _) = destination.route, let id = destination.entry, id != 0 {
            jumps?.request(.saved(id), in: key)
        }
        LibraryNavigation.open(destination.route, window: windowRoutes, opener: opener, stack: stackPush, model: model)
    }
}

extension View {
    func libraryChatClosed(_ entry: Binding<LibraryEntry?>) -> some View {
        alert(
            "Couldn’t find the chat",
            isPresented: Binding(get: { entry.wrappedValue != nil }, set: { if !$0 { entry.wrappedValue = nil } }),
            presenting: entry.wrappedValue
        ) { _ in
            Button("OK", role: .cancel) {}
        } message: { entry in
            Text(entry.item.chat.isEmpty
                ? "Couldn’t locate the original chat on \(entry.item.host.label)."
                : "Couldn’t locate “\(entry.item.chat)” on \(entry.item.host.label).")
        }
    }
}
