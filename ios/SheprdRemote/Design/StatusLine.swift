import SheprdRemoteCore
import SwiftUI

/// The status at the trailing edge of a chat row’s footer: a `StatusGlyph` and
/// words in the status's ink (`ChatStatusLine`). A running turn counts up by
/// the second, and "3m ago" ages by the minute.
struct StatusLine: View {
    @Environment(\.appFont) private var appFont
    @ScaledMetric(relativeTo: .caption) private var scaled = Tokens.Icon.xs
    var line: ChatStatusLine

    private var side: CGFloat { max(scaled, Tokens.Icon.xs) }

    var body: some View {
        HStack(spacing: Tokens.Space.s) {
            StatusGlyph(glyph: line.glyph).frame(width: side, height: side)
            switch line.clock {
            case .none:
                words(at: .now)
            case let .running(start):
                TimelineView(.periodic(from: start, by: 1)) { words(at: $0.date) }
            case .ago:
                TimelineView(.everyMinute) { words(at: $0.date) }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(line.spoken)
    }

    private func words(at now: Date) -> some View {
        Text(line.text(at: now))
            .font(appFont.font(for: .caption, weight: .medium).monospacedDigit())
            .foregroundStyle(line.tone?.ink ?? Color.secondary)
            .lineLimit(1)
    }
}

/// A chat's standing as a small mark: the orbit while it works, a dot when
/// it needs you or finished, a cross when it failed, a ring around a small
/// dot while only background work goes on, a dashed ring while it starts,
/// and a ring at rest. Differentiate Without Color gives the two dots
/// symbols of their own.
struct StatusGlyph: View {
    @Environment(\.accessibilityDifferentiateWithoutColor) private var differentiateWithoutColor
    var glyph: ChatStatusLine.Glyph
    /// Draws the symbols whatever the setting, as the catalog shows them;
    /// `nil` follows Differentiate Without Color.
    var symbols: Bool?

    var body: some View {
        GeometryReader { proxy in
            let side = min(proxy.size.width, proxy.size.height)
            if glyph == .working {
                WorkingOrbit().padding(Tokens.Size.orbitStroke / 2)
            } else if symbols ?? differentiateWithoutColor, let symbol = glyph.symbol {
                Image(systemName: symbol).resizable().scaledToFit().foregroundStyle(glyph.color)
            } else {
                ZStack {
                    ForEach(Array(glyph.marks(side: side).enumerated()), id: \.offset) { _, mark in
                        if let stroke = mark.stroke {
                            Path(mark.path).stroke(glyph.color.opacity(mark.opacity), style: stroke)
                        } else {
                            Path(mark.path).fill(glyph.color.opacity(mark.opacity))
                        }
                    }
                }
            }
        }
        // The words beside it say the same.
        .accessibilityHidden(true)
    }
}

extension ChatStatusLine {
    /// What VoiceOver reads for the line: its words and when the chat last
    /// answered, but no turn's time, which would be old once read.
    var spoken: String {
        guard case let .ago(date) = clock else { return spokenWords }
        let ago = date.formatted(.relative(presentation: .named))
        return "\(spokenWords), \(String(localized: "Last answered \(ago)"))"
    }
}

extension ChatStatusLine.Glyph {
    /// The mark's color (`Tokens.Status`).
    var color: Color {
        switch self {
        case .working, .background: Tokens.Status.working
        case .blocked, .failed: Tokens.Status.blocked
        case .finished: Tokens.Status.done
        case .starting: Tokens.Status.unknown
        case .idle: Tokens.Status.idle
        }
    }

    /// The symbol drawn when Differentiate Without Color is on, for the
    /// marks whose shape alone does not tell them apart.
    var symbol: String? {
        switch self {
        case .blocked: Home.AgentStatus.blocked.railSymbol
        case .finished: Home.AgentStatus.done.railSymbol
        case .working, .failed, .background, .starting, .idle: nil
        }
    }

    /// A shape of the mark: stroked, or filled without a `stroke`.
    struct Mark {
        var path: CGPath
        var stroke: StrokeStyle?
        var opacity: Double = 1
    }

    /// The mark's shapes in a square `side` wide, which `StatusGlyph` and
    /// Home's UIKit rows (`HomeRowArt.statusGlyph`) both draw. The orbit is
    /// drawn at the top of its turn.
    func marks(side: CGFloat) -> [Mark] {
        // Drawn on a 16 point grid.
        let unit = side / 16
        let middle = CGPoint(x: side / 2, y: side / 2)
        func circle(_ radius: CGFloat) -> CGPath {
            CGPath(
                ellipseIn: CGRect(x: middle.x - radius * unit, y: middle.y - radius * unit, width: radius * 2 * unit, height: radius * 2 * unit),
                transform: nil
            )
        }
        switch self {
        case .working:
            let width = Tokens.Size.orbitStroke
            let radius = (side - width) / 2
            let arc = CGMutablePath()
            arc.addArc(center: middle, radius: radius, startAngle: -.pi / 2, endAngle: 0, clockwise: false)
            return [
                Mark(path: circle(radius / unit), stroke: StrokeStyle(lineWidth: width), opacity: Tokens.Opacity.orbitTrack),
                Mark(path: arc, stroke: StrokeStyle(lineWidth: width, lineCap: .round)),
            ]
        case .blocked, .finished:
            return [Mark(path: circle(5.4))]
        case .failed:
            let cross = CGMutablePath()
            cross.move(to: CGPoint(x: 4 * unit, y: 4 * unit))
            cross.addLine(to: CGPoint(x: 12 * unit, y: 12 * unit))
            cross.move(to: CGPoint(x: 12 * unit, y: 4 * unit))
            cross.addLine(to: CGPoint(x: 4 * unit, y: 12 * unit))
            return [Mark(path: cross, stroke: StrokeStyle(lineWidth: 2.6 * unit, lineCap: .round))]
        case .background:
            return [Mark(path: circle(5.6), stroke: StrokeStyle(lineWidth: 1.8 * unit)), Mark(path: circle(2.1))]
        case .starting:
            return [Mark(path: circle(5.4), stroke: StrokeStyle(lineWidth: 1.8 * unit, dash: [2.6 * unit, 3 * unit]))]
        case .idle:
            return [Mark(path: circle(5), stroke: StrokeStyle(lineWidth: 1.8 * unit))]
        }
    }
}
