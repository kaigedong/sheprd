import SheprdGitHub
import SwiftUI

extension PullRequestMergeMethod {
    func receipt(base: String) -> String {
        switch self {
        case .merge: "Merged into \(base) with a merge commit"
        case .squash: "Squashed into \(base)"
        case .rebase: "Rebased and merged into \(base)"
        }
    }

    func explanation(count: Int?, base: String) -> String {
        let commits = count.map { $0 == 1 ? "1 commit" : "\($0) commits" } ?? "the commits"
        switch self {
        case .merge: return "Keep \(commits) and add a merge commit on \(base)."
        case .squash: return count == 1 ? "Create one new commit on \(base)." : "Combine \(commits) into one new commit on \(base)."
        case .rebase: return "Replay \(commits) on \(base) with new commit IDs and no merge commit."
        }
    }
}

struct MergeMethodPicker: View {
    let methods: [PullRequestMergeMethod]
    let last: PullRequestMergeMethod?
    let count: Int?
    let base: String
    let confirm: (PullRequestMergeMethod) -> Void
    @State private var choice: PullRequestMergeMethod?
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let selected = choice ?? last ?? methods.first
        VStack(spacing: Tokens.Space.l) {
            ForEach(PullRequestMergeMethod.allCases.filter(methods.contains)) { method in
                let active = method == selected
                let shape = RoundedRectangle(cornerRadius: Tokens.Radius.md)
                Button { choice = method } label: {
                    HStack(spacing: Tokens.Space.l) {
                        if !typeSize.isAccessibilitySize {
                            MergeDiagram(method: method, count: count)
                                .foregroundStyle(active ? Tokens.Tone.ready : Color.secondary)
                        }
                        VStack(alignment: .leading, spacing: Tokens.Space.xs) {
                            Text(method.title).font(.headline)
                            if method == last {
                                Text("Last used here").font(.caption.bold()).foregroundStyle(Tokens.ToneInk.ready)
                            }
                            Text(method.explanation(count: count, base: base))
                                .font(.subheadline).foregroundStyle(Color.primary.opacity(0.78))
                        }
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        Image(systemName: active ? "checkmark.circle.fill" : "circle")
                            .foregroundStyle(active ? Tokens.Tone.ready : Color.secondary)
                    }
                    .padding(Tokens.Space.l)
                    .background(active ? Tokens.Tone.ready.opacity(0.15) : Color.secondary.opacity(0.08), in: shape)
                    .overlay(shape.stroke(active ? Tokens.Tone.ready : Color.clear))
                    .contentShape(shape)
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(active ? .isSelected : [])
            }
            Text("We’ll remember your choice for this repository.")
                .font(.footnote).foregroundStyle(Color.primary.opacity(0.72))
            if let selected, methods.contains(selected) {
                Button { confirm(selected) } label: {
                    Label(selected.title, systemImage: "arrow.triangle.merge")
                        .font(.headline).frame(maxWidth: .infinity).padding(.vertical, Tokens.Space.xs)
                }
                .buttonStyle(.glassProminent).tint(Tokens.ToneSolid.ready)
            }
        }
    }
}

private struct MergeDiagram: View {
    let method: PullRequestMergeMethod
    let count: Int?

    var body: some View {
        Canvas { context, size in
            let ink = GraphicsContext.Shading.foreground
            let n = method == .squash ? 1 : min(4, max(1, count ?? 3))
            let branch = method == .merge
            var path = Path()
            path.move(to: CGPoint(x: 0, y: 26))
            path.addLine(to: CGPoint(x: size.width, y: 26))
            if branch {
                path.move(to: CGPoint(x: 5, y: 26))
                path.addCurve(to: CGPoint(x: 16, y: 6), control1: CGPoint(x: 14, y: 26), control2: CGPoint(x: 7, y: 6))
                path.addLine(to: CGPoint(x: 44, y: 6))
                path.addCurve(to: CGPoint(x: 55, y: 26), control1: CGPoint(x: 53, y: 6), control2: CGPoint(x: 46, y: 26))
            }
            context.stroke(path, with: ink, lineWidth: 2)
            func dot(_ x: CGFloat, _ y: CGFloat) -> Path {
                Path(ellipseIn: CGRect(x: x - 3.5, y: y - 3.5, width: 7, height: 7))
            }
            context.stroke(dot(5, 26), with: ink, lineWidth: 2)
            if branch { context.fill(dot(55, 26), with: ink) }
            for index in 0..<n {
                let fraction = n == 1 ? 0.5 : CGFloat(index) / CGFloat(n - 1)
                context.fill(dot(16 + fraction * (branch ? 28 : 38), branch ? 6 : 26), with: ink)
            }
        }
        .frame(width: 60, height: 32).accessibilityHidden(true)
    }
}
