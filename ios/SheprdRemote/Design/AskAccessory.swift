import SheprdRemoteCore
import SwiftUI

/// The bar above a phone's tabs (`tabViewBottomAccessory`): a quick question
/// to an agent across it, and New Workspace as a button at its end. While the
/// tabs are minimized after scrolling down, it is gone; it comes back with
/// them, at the top of the list or on a tap on the minimized tab.
struct AskAccessory: View {
    /// A stack, as the Workspaces tab's mark, gaining one. Not a bare +,
    /// which in a chat's composer, shaped like this bar, attaches pictures
    /// and text.
    private static let createSymbol = "rectangle.stack.badge.plus"

    /// The agent asked last, whose mark leads the bar.
    var agent: String?
    var enabled = true
    var showsRecap = false
    var ask: () -> Void
    var create: () -> Void
    @Environment(\.tabViewBottomAccessoryPlacement) private var placement

    /// Beside the minimized tabs.
    private var folded: Bool { placement == .inline }

    var body: some View {
        ZStack {
            if !folded { bar }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(AccessoryFade(hidden: folded))
    }

    private var bar: some View {
        HStack(spacing: 0) {
            Button(action: ask) {
                HStack(spacing: Tokens.Space.m) {
                    AgentIcon(agent: agent ?? "claude", size: Tokens.Size.agentIconSmall)
                    Text("Ask anything…").foregroundStyle(.secondary)
                        .lineLimit(1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.leading, Tokens.Space.xl)
                .frame(maxHeight: .infinity)
                .contentShape(.rect)
            }
            .accessibilityLabel("Ask anything")
            .accessibilityIdentifier("ask")
            if showsRecap { MorningButton(ask: ask) }
            Divider().padding(.vertical, Tokens.Space.l)
            Button(action: create) {
                Image(systemName: Self.createSymbol).font(.body.weight(.semibold))
                    .foregroundStyle(Color.accentColor)
                    .frame(width: 52).frame(maxHeight: .infinity)
                    .contentShape(.rect)
            }
            .accessibilityLabel("New Workspace")
            .accessibilityIdentifier("newWorkspace")
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
    }
}

/// Fades out the whole accessory, the system's glass included, which stays
/// as a blank capsule around empty content. Turning the accessory off
/// instead would lose its placement, the only word of when the tabs come
/// back. The glass is drawn by a view around the content, so this fades the
/// outermost one no taller than a bar; if a later iOS draws it elsewhere, the
/// blank capsule shows and nothing else changes.
private struct AccessoryFade: UIViewRepresentable {
    var hidden: Bool

    func makeUIView(context: Context) -> FadeView {
        let view = FadeView()
        view.isUserInteractionEnabled = false
        return view
    }

    func updateUIView(_ view: FadeView, context: Context) { view.hides = hidden }

    static func dismantleUIView(_ view: FadeView, coordinator: ()) { view.hides = false }

    final class FadeView: UIView {
        private static let tallestBar: CGFloat = 100
        private weak var faded: UIView?
        var hides = false { didSet { if hides != oldValue { apply() } } }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            apply()
        }

        private func apply() {
            let target = hides ? capsule : nil
            guard faded !== target else { return }
            let shown = faded
            faded = target
            UIView.animate(withDuration: hides ? Tokens.Motion.leave : Tokens.Motion.quick) {
                shown?.alpha = 1
                target?.alpha = 0
            }
        }

        private var capsule: UIView? {
            guard window != nil else { return nil }
            var outermost: UIView?
            var next = superview
            while let view = next, !(view is UIWindow), view.bounds.height < Self.tallestBar {
                outermost = view
                next = view.superview
            }
            return outermost
        }
    }
}

/// A choice under a field: its mark, its value, and that it opens a menu.
struct ChoiceChip<Mark: View>: View {
    var title: String
    @ViewBuilder var mark: Mark

    var body: some View {
        HStack(spacing: 6) {
            mark
            Text(title).lineLimit(1)
            Image(systemName: "chevron.down").font(.caption2.bold()).foregroundStyle(.secondary)
        }
        .font(.subheadline)
        .foregroundStyle(.primary)
        .padding(.horizontal, Tokens.Space.l)
        .frame(minHeight: 34)
        .background(.fill.tertiary, in: .capsule)
        .fixedSize()
        .frame(minHeight: Tokens.Size.tapTargetIOS)
        .contentShape(.rect)
    }
}
