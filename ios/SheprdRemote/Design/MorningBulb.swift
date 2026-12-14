import SwiftUI

struct MorningBulb: View {
    var seen: Bool
    var count: Int
    var animate: Bool
    var markAnimated: () -> Void
    var open: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var wiggle = false

    var body: some View {
        Button(action: open) {
            Image(systemName: "lightbulb")
                .font(.system(size: Tokens.Icon.md, weight: .medium))
                .foregroundStyle(seen ? Color.secondary : Tokens.Tone.waiting)
                .symbolEffect(.wiggle, options: .nonRepeating, value: wiggle)
                .frame(width: Tokens.Size.tapTargetIOS, height: Tokens.Size.tapTargetIOS)
                .contentShape(.rect)
        }
        .accessibilityLabel("While you were away")
        .accessibilityValue("\(count) pull requests")
        .accessibilityIdentifier("morningRecap")
        .task(id: animate) {
            guard animate else { return }
            do { try await Task.sleep(for: .seconds(Tokens.Motion.arrive)) }
            catch { return }
            if !reduceMotion { wiggle.toggle() }
            markAnimated()
        }
    }
}
