import SheprdGitHub
import SheprdRemoteCore
import SwiftUI

/// An issue's detail screen: title card with labels & assignees, a prominent
/// Create Worktree card, and the GitHub conversation timeline with reactions.
/// Mirrors `PullRequestDetailScreen`.
struct IssueDetailScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var phase
    @Environment(\.openURL) private var openURL
    let target: IssueTarget
    let summary: IssueSummary

    @State private var held: (reading: IssueReading, signOuts: Int)?
    @State private var tried = false
    @State private var reactions = PullRequestReactionTracker()
    @State private var reactionError: String?
    @State private var sheetMode: WorktreeSheetMode?
    @State private var opened: WorkspaceKey?

    private enum WorktreeSheetMode: Identifiable {
        case list
        case create

        var id: Self { self }
    }

    static let refresh: Duration = .seconds(60)

    init(route: IssueRoute, listed: GitHubSearchIssue?) {
        target = route.target
        if let listed {
            summary = IssueSummary(listed)
        } else {
            summary = IssueSummary(number: route.number, url: route.url)
        }
    }

    private var reading: IssueReading? {
        guard let held, held.signOuts == GitHubDirect.shared.signOuts else { return nil }
        return held.reading
    }

    private var isSample: Bool {
        #if DEBUG
        GitHubSample.enabled
        #else
        false
        #endif
    }

    private var page: URL? {
        reading.flatMap { PullRequestLink.https($0.detail.url) } ?? summary.url
    }

    private var issueTitle: String? {
        reading?.detail.title ?? summary.title
    }

    private var worktrees: IssueWorktrees {
        IssueWorktrees(target: target, title: issueTitle)
    }

    private var computers: [ComputerWorkspaces] {
        #if DEBUG
        if GitHubSample.enabled { return GitHubSample.computers }
        #endif
        return model.fleet.computerWorkspaces
    }

    var body: some View {
        let activePlaces = worktrees.places(in: computers)
        List {
            Section { titleBlock }
            Section {
                worktreeActionCard(activeCount: activePlaces.reduce(0) { $0 + $1.workspaces.count })
                    .listRowBackground(Color.clear)
                    .listRowInsets(EdgeInsets())
            }
            if let detail = reading?.detail {
                if let login = reading?.viewerLogin, !login.isEmpty, !detail.id.isEmpty,
                   target.host.name == "github.com", !model.fleet.demo, !isSample {
                    IssueUpdates(issue: detail.id, login: login, refresh: load)
                        .id([detail.id, login, String(GitHubDirect.shared.signOuts)])
                }
                IssueConversation(
                    detail: detail,
                    pendingReactions: reactions.pending,
                    reactionError: reactionError,
                    onToggleReaction: toggleReaction
                )
            } else if tried {
                unavailable
            } else {
                Section { ProgressView().frame(maxWidth: .infinity) }
            }
        }
        .listSectionSpacing(14)
        .navigationTitle(Text(verbatim: "#\(summary.number)"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .tabBar)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                PullRequestCheckoutsButton(computers: activePlaces.count) {
                    sheetMode = activePlaces.isEmpty ? .create : .list
                }
            }
            ToolbarSpacer(.fixed, placement: .topBarTrailing)
            if let page {
                ToolbarItem(placement: .topBarTrailing) {
                    Link(destination: page) { Label("Open on GitHub", systemImage: "safari") }
                }
            }
        }
        .sheet(item: $sheetMode) { mode in
            IssueWorktreeSheet(
                worktrees: worktrees,
                computers: computers,
                title: issueTitle,
                issueURL: page,
                startsInForm: mode == .create
            ) { opened = $0 }
            .presentationDetents([.large])
        }
        .navigationDestination(item: $opened) { WorkspaceScreen(key: $0).makesRoomForConnectionToast().offStackPath() }
        .refreshable { await load() }
        .onAppear { GitHubDirect.shared.watchSignIn() }
        .task(id: Refresh(active: phase == .active, signOuts: GitHubDirect.shared.signOuts)) {
            if let held, held.signOuts != GitHubDirect.shared.signOuts {
                self.held = nil
                tried = false
                reactions.reset()
                reactionError = nil
            }
            guard phase == .active else { return }
            while !Task.isCancelled {
                await load()
                try? await Task.sleep(for: Self.refresh)
            }
        }
        .browsesLinks(schemes: ["https"])
    }

    private struct Refresh: Equatable {
        var active: Bool
        var signOuts: Int
    }

    private var titleBlock: some View {
        let detail = reading?.detail
        let look = detail.map { IssueLook($0.state, reason: $0.stateReason) } ?? summary.look
        let title = detail?.title ?? summary.title
        let author = detail?.author ?? summary.author
        let labels = detail?.labels ?? summary.labels
        let assignees = detail?.assignees ?? summary.assignees
        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                IssueStatePill(look: look)
                Text(detail?.repository ?? target.repository)
                    .font(.caption.monospaced()).foregroundStyle(.secondary).lineLimit(1)
            }
            if let title, !title.isEmpty {
                Text(title).font(.title3.weight(.semibold)).fixedSize(horizontal: false, vertical: true)
            }
            if let author {
                HStack(spacing: 6) {
                    PullRequestAvatar(login: author, size: 18)
                    Text(byline(author: author, detail: detail)).font(.caption).foregroundStyle(.secondary)
                        .lineLimit(1).truncationMode(.middle)
                }
            }
            if !labels.isEmpty || !assignees.isEmpty {
                Divider().padding(.vertical, 2)
                PillFlow(spacing: 6) {
                    ForEach(labels) { label in
                        IssueLabelPill(label: label)
                    }
                    ForEach(assignees, id: \.self) { login in
                        HStack(spacing: 5) {
                            PullRequestAvatar(login: login, size: 16)
                            Text(verbatim: login).font(.caption.weight(.medium)).lineLimit(1)
                        }
                        .padding(.leading, 3).padding(.trailing, 8).padding(.vertical, 2)
                        .background(.fill.tertiary, in: .capsule)
                    }
                }
            }
        }
        .padding(.vertical, 4)
    }

    private func worktreeActionCard(activeCount: Int) -> some View {
        let ready = worktrees.repoComputers(in: computers)
        let subtitle: String = if let first = ready.first {
            ready.count == 1 ? "\(worktrees.defaultBranch) · \(first)" : "\(worktrees.defaultBranch) · \(first) +\(ready.count - 1)"
        } else {
            "\(worktrees.defaultBranch) · No checkout on any computer"
        }
        return Button {
            sheetMode = .create
        } label: {
            HStack(spacing: 12) {
                Image(systemName: "arrow.triangle.branch")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(width: 34, height: 34)
                    .background(Color.accentColor.gradient, in: .rect(cornerRadius: 10))
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text("Create Worktree from #\(String(summary.number))")
                            .font(.subheadline.weight(.semibold)).foregroundStyle(.primary)
                        if activeCount > 0 {
                            Text(verbatim: "\(activeCount) active")
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(.secondary)
                                .padding(.horizontal, 6).padding(.vertical, 1)
                                .background(.fill.tertiary, in: .capsule)
                        }
                    }
                    Text(verbatim: subtitle)
                        .font(.caption.monospaced()).foregroundStyle(.secondary)
                        .lineLimit(1).truncationMode(.middle)
                }
                Spacer(minLength: 4)
                Image(systemName: "chevron.forward")
                    .font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                    .accessibilityHidden(true)
            }
            .padding(12)
            .background(Color.accentColor.opacity(0.12), in: .rect(cornerRadius: 16))
            .overlay {
                RoundedRectangle(cornerRadius: 16).strokeBorder(Color.accentColor.opacity(0.28), lineWidth: 1)
            }
        }
        .buttonStyle(.plain)
    }

    private func byline(author: String, detail: IssueDetail?) -> String {
        guard let createdAt = detail?.createdAt else { return author }
        let age = PullRequestLink.age(createdAt)
        return age.isEmpty ? author : "\(author) · opened \(age) ago"
    }

    @ViewBuilder private var unavailable: some View {
        Section {
            EmptyState(
                symbol: "lock",
                title: "Not read from GitHub",
                message: "Sign in to GitHub on this \(UIDevice.current.model), or share a computer's GitHub sign-in with it, to read the conversation here.",
                primary: page.map { page in SurfaceAction(label: "Open on GitHub") { openURL(page) } }
            )
        }
    }

    private func load() async {
        let signOuts = GitHubDirect.shared.signOuts
        let refreshToken = reactions.beginRefresh()
        #if DEBUG
        if let sample = GitHubSample.issueReading(for: target) {
            applyRefresh(sample, token: refreshToken, signOuts: signOuts)
            tried = true
            return
        }
        #endif
        let read = await GitHubReads.reader.issueDetail(target, source: model.fleet.gitHubLenders)
        guard !Task.isCancelled, signOuts == GitHubDirect.shared.signOuts else { return }
        if let read {
            applyRefresh(read, token: refreshToken, signOuts: signOuts)
        } else if let held, held.signOuts != signOuts {
            self.held = nil
            reactions.reset()
        }
        tried = true
    }

    private func applyRefresh(
        _ read: IssueReading,
        token: PullRequestReactionTracker.RefreshToken,
        signOuts: Int
    ) {
        var next = read
        if let existing = held, existing.signOuts == signOuts {
            if !existing.reading.sameViewer(as: read) {
                reactions.reset()
                reactionError = nil
            } else if !reactions.acceptsRefresh(token) {
                next.detail.reactions = existing.reading.detail.reactions
            }
        }
        held = (next, signOuts)
    }

    private func toggleReaction(_ content: PullRequestDetail.ReactionContent) {
        guard let current = reading, current.detail.canReact,
              let toggle = reactions.beginToggle(content)
        else { return }
        let add = !(current.detail.reactions.first { $0.content == content }?.viewerHasReacted ?? false)
        let subjectId = current.detail.id
        let signOuts = GitHubDirect.shared.signOuts
        reactionError = nil
        if var latest = held, latest.signOuts == signOuts {
            latest.reading.detail = latest.reading.detail.togglingReaction(content)
            held = latest
        }
        Task {
            defer { reactions.finishToggle(toggle) }
            let result = await GitHubReads.reader.setReaction(
                content, add: add, on: subjectId, host: target.host,
                asLogin: current.viewerLogin, source: model.fleet.gitHubLenders
            )
            guard reactions.isActive(toggle), signOuts == GitHubDirect.shared.signOuts else { return }
            switch result {
            case let .success(groups):
                applyReaction(groups, for: content, viewer: current, signOuts: signOuts)
            case let .failure(error):
                if var latest = held, latest.signOuts == signOuts, latest.reading.sameViewer(as: current) {
                    latest.reading.detail = latest.reading.detail.togglingReaction(content)
                    held = latest
                    reactionError = error.localizedDescription
                }
            }
        }
    }

    private func applyReaction(
        _ groups: [PullRequestDetail.ReactionGroup],
        for content: PullRequestDetail.ReactionContent,
        viewer: IssueReading,
        signOuts: Int
    ) {
        guard var latest = held, latest.signOuts == signOuts, latest.reading.sameViewer(as: viewer) else { return }
        latest.reading.detail.reactions = PullRequestReactionTracker.apply(
            groups, for: content, into: latest.reading.detail.reactions
        )
        held = latest
    }
}
