import SheprdRemoteCore
import SwiftUI

/// The agent's suggested next message (`::next`, `NextStep`), offered just
/// above the composer row: tapping it or its ↑ sends it as the send button
/// would, a long press offers it for editing first, and ✕ puts it away.
/// One naming a text shortcut (`shortcut`) shows the shortcut's label and
/// sends its whole text.
struct NextStepPill: View {
    let text: String
    var shortcut = false
    let send: () -> Void
    let edit: () -> Void
    let dismiss: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            Button(action: send) {
                VStack(alignment: .leading, spacing: 1) {
                    Text("Next").font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
                    SuggestionText(text: text, shortcut: shortcut)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(SuggestionText.accessibilityLabel(text, shortcut: shortcut))
            .accessibilityAction(named: "Edit", edit)
            .accessibilityAction(named: "Dismiss", dismiss)
            Button(action: dismiss) {
                Image(systemName: "xmark").font(.footnote.weight(.semibold)).foregroundStyle(.secondary)
                    .frame(width: 28, height: 28)
                    .contentShape(.circle)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Dismiss suggestion")
            Button(action: send) {
                Image(systemName: "arrow.up").font(.body.bold()).frame(width: 32, height: 32)
            }
            .buttonStyle(.glassProminent).buttonBorderShape(.circle)
            // The text's button already says it, with Edit and Dismiss.
            .accessibilityHidden(true)
        }
        .padding(.leading, 16).padding(.trailing, 6).padding(.vertical, 6)
        .glassEffect(.regular.interactive(), in: .rect(cornerRadius: 22))
        .contentShape(.contextMenuPreview, .rect(cornerRadius: 22))
        .contextMenu {
            Button("Send", systemImage: "arrow.up", action: send)
            Button("Edit", systemImage: "pencil", action: edit)
            Button("Dismiss", systemImage: "xmark", action: dismiss)
        }
    }
}

/// The agent's suggested next messages above the composer row: one pill,
/// exactly as before, for a single suggestion, or for several one card
/// with a "Next" header whose ✕ puts them all away, and a row each, best
/// first. Tapping a row or its ↑ sends that row's text, a long press
/// offers it for editing first; only the first row's ↑ is prominent.
struct NextStepCard: View {
    let suggestions: [NextStep.Suggestion]
    let send: (NextStep.Suggestion) -> Void
    let edit: (NextStep.Suggestion) -> Void
    let dismiss: () -> Void

    var body: some View {
        if suggestions.count == 1, let one = suggestions.first {
            NextStepPill(
                text: one.label, shortcut: one.shortcut != nil,
                send: { send(one) }, edit: { edit(one) }, dismiss: dismiss
            )
        } else {
            card
        }
    }

    private var card: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack {
                Text("Next").font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
                Spacer()
                Button(action: dismiss) {
                    Image(systemName: "xmark").font(.footnote.weight(.semibold)).foregroundStyle(.secondary)
                        .frame(width: 28, height: 28)
                        .contentShape(.circle)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Dismiss suggestions")
            }
            .padding(.leading, 16).padding(.trailing, 8)
            ForEach(Array(suggestions.enumerated()), id: \.element.id) { index, suggestion in
                if index > 0 { Divider().padding(.leading, 16) }
                row(suggestion, main: index == 0)
            }
        }
        .padding(.top, 2).padding(.bottom, 6)
        .glassEffect(.regular, in: .rect(cornerRadius: 22))
    }

    private func row(_ text: NextStep.Suggestion, main: Bool) -> some View {
        HStack(spacing: 8) {
            Button { send(text) } label: {
                SuggestionText(text: text.label, shortcut: text.shortcut != nil)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(SuggestionText.accessibilityLabel(text.label, shortcut: text.shortcut != nil))
            .accessibilityAction(named: "Edit") { edit(text) }
            .accessibilityAction(named: "Dismiss suggestions", dismiss)
            sendButton(text, main: main)
                // The text's button already says it, with Edit.
                .accessibilityHidden(true)
        }
        .padding(.leading, 16).padding(.trailing, 6).padding(.vertical, 4)
        .contentShape(.contextMenuPreview, .rect(cornerRadius: 16))
        .contextMenu {
            Button("Send", systemImage: "arrow.up") { send(text) }
            Button("Edit", systemImage: "pencil") { edit(text) }
            Button("Dismiss All", systemImage: "xmark", action: dismiss)
        }
    }

    @ViewBuilder
    private func sendButton(_ text: NextStep.Suggestion, main: Bool) -> some View {
        let arrow = Image(systemName: "arrow.up").font(.body.bold()).frame(width: 32, height: 32)
        if main {
            Button { send(text) } label: { arrow }
                .buttonStyle(.glassProminent).buttonBorderShape(.circle)
        } else {
            Button { send(text) } label: {
                arrow.foregroundStyle(.tint).background(.tint.opacity(0.15), in: .circle)
            }
            .buttonStyle(.plain)
        }
    }
}

/// A suggestion's words, whole and never truncated: a tap sends every word,
/// so every word shows. One naming a text shortcut shows the shortcut's
/// label, and VoiceOver says it is a shortcut.
private struct SuggestionText: View {
    let text: String
    let shortcut: Bool

    var body: some View {
        Text(text).font(.subheadline).fixedSize(horizontal: false, vertical: true)
            .multilineTextAlignment(.leading)
    }

    static func accessibilityLabel(_ text: String, shortcut: Bool) -> String {
        shortcut ? "Send suggested shortcut: \(text)" : "Send suggested next message: \(text)"
    }
}
