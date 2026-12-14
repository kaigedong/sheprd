import SheprdRemoteCore
import SwiftUI

/// The chat's plan credit under the composer: one prompt, the chat so far,
/// the last hour, and the plan's budget pace on a second line when known, in
/// the "Time and counts" role (footnote, monospaced digits).
struct CreditLine: View {
    let credit: ChatCredit

    private func paceColor(_ pace: ChatCredit.Pace) -> Color {
        if pace.exhausted { return Tokens.ToneInk.attention }
        if pace.runsOut != nil { return Tokens.ToneInk.waiting }
        return .secondary
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
            Text(verbatim: credit.line)
                .font(.footnote.monospacedDigit())
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .truncationMode(.tail)
            if let pace = credit.pace {
                Text(verbatim: pace.line)
                    .font(.footnote.monospacedDigit())
                    .foregroundStyle(paceColor(pace))
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Tokens.Space.l)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(credit.spokenLine)
    }
}

/// A model suggested for the draft above the composer: the reason as a
/// caption, then a quiet button that sends the setting. It never switches
/// on its own.
struct CreditSuggestionLine: View {
    let suggestion: ChatCredit.Suggestion
    let use: () -> Void

    var body: some View {
        HStack(alignment: .center, spacing: Tokens.Space.m) {
            Text(verbatim: suggestion.text)
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button(suggestion.useLabel, action: use)
                .font(.caption.weight(.semibold))
                .buttonKind(.quiet)
                .frame(minHeight: Tokens.Size.tapTargetIOS)
                .contentShape(.rect)
        }
        .padding(.horizontal, Tokens.Space.l)
    }
}

/// A choice's credit against the current one on a `Pill`: green-ish when
/// cheaper, amber when dearer, neutral otherwise. The number says it too.
struct CreditFactorPill: View {
    let factor: String

    var body: some View {
        switch ChatCredit.lean(factor) {
        case .cheaper:
            Pill(text: factor, color: Tokens.Tone.ready, ink: Tokens.ToneInk.ready, monospacedDigits: true)
        case .dearer:
            Pill(text: factor, color: Tokens.Tone.waiting, ink: Tokens.ToneInk.waiting, monospacedDigits: true)
        case nil:
            Pill(text: factor, look: .neutral, monospacedDigits: true)
        }
    }
}

extension ChatCredit {
    /// A choice's name with its factor after it, for a menu row or a
    /// segment, where a pill cannot go.
    func label(_ name: String, option: String?, choice: String) -> String {
        factor(option, choice).map { "\(name)  \($0)" } ?? name
    }
}
