import SheprdRemoteCore
import SwiftUI

/// A row of an agent's action buttons (`::button[label](url)` lines),
/// wrapping to the width on offer: the first filled in the accent color,
/// the others tinted. A tap opens the link through the environment's
/// `openURL`, the handler a tapped Markdown link in the same chat goes
/// through, so screen links, shared files, app installs, and the in-app
/// browser follow the same rules. A button whose link has expired draws
/// muted with a dashed outline and opens nothing; the row redraws the
/// moment one does.
struct ActionButtonRow: View {
    let buttons: [ActionButton]
    @Environment(\.openURL) private var openURL
    @State private var taps = 0

    var body: some View {
        TimelineView(.explicit(buttons.compactMap(\.expires).sorted())) { context in
            PillFlow(spacing: 8) {
                ForEach(Array(buttons.enumerated()), id: \.offset) { index, button in
                    if let link = button.link {
                        let expired = button.expired(at: context.date)
                        Button {
                            taps += 1
                            openURL(link)
                        } label: {
                            Text(verbatim: button.label)
                        }
                        .buttonStyle(ActionPillStyle(primary: index == 0 && !expired, expired: expired))
                        .disabled(expired)
                        .accessibilityAddTraits(.isLink)
                        .accessibilityValue(expired ? Text("Expired") : Text(verbatim: ""))
                    }
                }
            }
        }
        .haptic(.impact(weight: .light), trigger: taps)
    }
}

/// A capsule at least 44 points high that dims and shrinks the moment it
/// is pressed. Drawn without glass, which can lose its label inside the
/// chat's table cells.
struct ActionPillStyle: ButtonStyle {
    let primary: Bool
    var expired = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.subheadline.weight(.semibold))
            .lineLimit(2)
            .multilineTextAlignment(.center)
            .foregroundStyle(expired ? AnyShapeStyle(.secondary) : primary ? AnyShapeStyle(.white) : AnyShapeStyle(.tint))
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .frame(minHeight: 44)
            .background(
                expired ? AnyShapeStyle(.clear) : primary ? AnyShapeStyle(.tint) : AnyShapeStyle(.tint.opacity(0.14)),
                in: .capsule
            )
            .overlay {
                if expired {
                    Capsule().strokeBorder(.secondary.opacity(0.5), style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
                } else if !primary {
                    Capsule().strokeBorder(.tint.opacity(0.35), lineWidth: 1)
                }
            }
            .contentShape(.capsule)
            .opacity(configuration.isPressed ? 0.7 : 1)
            .scaleEffect(configuration.isPressed ? 0.96 : 1)
            .animation(.easeOut(duration: 0.08), value: configuration.isPressed)
    }
}
