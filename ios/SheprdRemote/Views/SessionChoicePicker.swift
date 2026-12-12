import SheprdRemoteCore
import SwiftUI

/// Picks one of a session setting's choices: a segmented control while
/// there are few and their names fit, with the picked one described below,
/// else a list with a checkmark, so no name is cut off. Segments do not
/// grow with the text size, so accessibility sizes always get the list.
struct SessionChoicePicker: View {
    let setting: SessionSettings.Picker
    /// Each other choice's plan credit against the current one, by choice
    /// id, such as `~0.4×`.
    var factors: [String: String] = [:]
    let pick: (String) -> Void
    @Environment(\.dynamicTypeSize) private var textSize

    /// More choices than this are always a list.
    private static let mostSegments = 4

    var body: some View {
        Group {
            if setting.choices.count <= Self.mostSegments, !textSize.isAccessibilitySize {
                // The control's ideal width is the one that shows every name whole.
                ViewThatFits(in: .horizontal) {
                    segments
                    list
                }
            } else {
                list
            }
        }
        .haptic(.selection, trigger: setting.current)
    }

    private var segments: some View {
        VStack(alignment: .leading, spacing: Tokens.Space.s) {
            Picker(setting.name, selection: Binding(get: { setting.current }, set: choose)) {
                // A segment takes no pill: the factor follows the name, and
                // the list takes over when that no longer fits.
                ForEach(setting.choices) { choice in
                    Text(verbatim: factors[choice.id].map { "\(choice.name) \($0)" } ?? choice.name).tag(choice.id)
                }
            }
            .pickerStyle(.segmented)
            if let description = setting.picked?.description {
                Text(description).font(.caption).foregroundStyle(.secondary)
                    // Wraps under the control rather than widening the ideal width.
                    .frame(minWidth: 0, idealWidth: 0, maxWidth: .infinity, alignment: .leading)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var list: some View {
        VStack(spacing: 0) {
            ForEach(setting.choices) { choice in
                let selected = choice.id == setting.current
                if choice.id != setting.choices.first?.id { Divider() }
                Button { choose(choice.id) } label: {
                    HStack(spacing: Tokens.Space.m) {
                        VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                            Text(choice.name).font(.body)
                            if let description = choice.description {
                                Text(description).font(.caption).foregroundStyle(.secondary)
                                    .multilineTextAlignment(.leading)
                            }
                        }
                        Spacer(minLength: 0)
                        if !selected, let factor = factors[choice.id] { CreditFactorPill(factor: factor) }
                        if selected { Image(systemName: "checkmark").foregroundStyle(.tint).fontWeight(.semibold) }
                    }
                    .padding(.vertical, Tokens.Space.s)
                    .frame(minHeight: Tokens.Size.tapTargetIOS)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
    }

    private func choose(_ id: String) {
        if id != setting.current { pick(id) }
    }
}
