import SheprdGitHub
import SwiftUI

/// Merging an open pull request the reading account may write to: where
/// it stands, and a button that asks which of the repository's methods
/// to merge with before it does.
struct PullRequestMergeSection: View {
    let target: PullRequestTarget
    let detail: PullRequestDetail
    let login: String?
    let merging: Bool
    let error: String?
    /// Merges, with the chosen method, the detail as it read when the dialog opened.
    let onMerge: (PullRequestMergeMethod, PullRequestDetail) -> Void
    /// The pull request as it read when the dialog opened: what is merged,
    /// whatever a refresh reads meanwhile.
    @State private var confirmed: PullRequestDetail?

    private var blocker: PullRequestDetail.MergeBlocker? { detail.mergeBlocker }
    private var confirming: Binding<Bool> {
        Binding { confirmed != nil } set: { if !$0 { confirmed = nil } }
    }

    var body: some View {
        Section {
            VStack(alignment: .leading, spacing: 12) {
                status
                Button {
                    confirmed = detail
                } label: {
                    HStack(spacing: 8) {
                        if merging {
                            ProgressView().tint(.white)
                        } else {
                            Image(systemName: "arrow.triangle.merge")
                        }
                        Text(merging ? "Merging…" : "Merge pull request")
                    }
                    .font(.body.weight(.semibold))
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 4)
                }
                .buttonStyle(.glassProminent)
                .tint(.green)
                .disabled(blocker != nil || merging)
                if let error {
                    Label(error, systemImage: "exclamationmark.triangle.fill")
                        .font(.footnote).foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .padding(.vertical, 4)
            #if DEBUG
            // `-githubDemo detail-merge` asks how to merge, for the simulator loop.
            .onAppear { if PullRequestDemo.opensMerge { confirmed = detail } }
            #endif
            .sheet(isPresented: confirming) {
                if let confirmed, let merge = confirmed.merge {
                    let base = confirmed.baseRef.isEmpty ? "the base branch" : confirmed.baseRef
                    let saved = target.methodKey(login: login).flatMap { UserDefaults.standard.string(forKey: $0) }
                    let last = PullRequestMergeMethod.lastUsed(saved, allowed: merge.methods)
                    ScrollView {
                        VStack(alignment: .leading, spacing: Tokens.Space.l) {
                            HStack {
                                Text("Merge #\(String(confirmed.number)) into \(base)").font(.title2.bold())
                                Spacer()
                                IconCircleButton(systemImage: "xmark", label: "Cancel") { self.confirmed = nil }
                            }
                            Text(verbatim: [login.map { "@\($0)" }, confirmed.repository, String(merge.headOid.prefix(10))]
                                .compactMap { $0 }.joined(separator: " · "))
                                .font(.footnote).foregroundStyle(Color.primary.opacity(0.72))
                            if merge.state == .unstable { status }
                            MergeMethodPicker(methods: merge.methods, last: last, count: merge.commitCount, base: base) { method in
                                self.confirmed = nil
                                onMerge(method, confirmed)
                            }
                        }
                        .padding(Tokens.Space.xl).padding(.top, Tokens.Space.m)
                    }
                    .presentationBackground(Color(uiColor: .secondarySystemGroupedBackground))
                    .presentationDetents([.fraction(0.70), .large])
                    .presentationDragIndicator(.visible)
                }
            }
            .onChange(of: target) { confirmed = nil }
            .onChange(of: detail.merge?.methods) { confirmed = nil }
            .onChange(of: detail.merge?.state) { confirmed = nil }
            .onChange(of: detail.mergeBlocker) { confirmed = nil }
            // A push read while the dialog is open closes it, so what was
            // confirmed is always what was shown.
            .onChange(of: login) { confirmed = nil }
            .onChange(of: detail.baseRef) { confirmed = nil }
            .onChange(of: detail.merge?.baseOid) { confirmed = nil }
            .onChange(of: detail.merge?.headOid) { _, head in
                if head != confirmed?.merge?.headOid { confirmed = nil }
            }
        }
    }

    @ViewBuilder private var status: some View {
        let (symbol, color, text) = statusLine
        Label {
            Text(text).font(.subheadline).fixedSize(horizontal: false, vertical: true)
        } icon: {
            Image(systemName: symbol).foregroundStyle(color)
        }
    }

    private var statusLine: (String, Color, String) {
        if let blocker {
            let symbol = blocker == .checking || blocker == .queued ? "clock" : "exclamationmark.triangle.fill"
            return (symbol, blocker == .conflicts ? .red : .orange, blocker.reason)
        }
        if detail.merge?.state == .unstable {
            return ("checkmark.circle.fill", .orange, "Some checks did not pass, but none are required.")
        }
        return ("checkmark.circle.fill", .green, "Ready to merge.")
    }
}
