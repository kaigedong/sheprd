import SheprdGitHub
import SheprdRemoteCore
import SwiftUI
import UIKit

/// A pull request: its title and reviewers as chips, the conversation as
/// GitHub's timeline reads (with reactions on its description), review
/// comments with their file and line, and the files it changes, each
/// opening its patch. A protected snapshot can seed a stale review. With no token
/// that reads it, the screen shows what the Changes screen knew and
/// GitHub's page.
struct PullRequestDetailScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var phase
    @Environment(\.openURL) private var openURL
    /// Where it lives; nil when the workspace names no GitHub repository.
    let target: PullRequestTarget?
    let summary: PullRequestSummary
    private var published: GitPullHandoff? { summary.publication }
    @State private var savedFiles: PullRequestFiles?
    @State private var reviewEpoch = -1
    /// What GitHub answered, stamped with `GitHubDirect.signOuts` when it
    /// was asked: an answer read before the phone signed out may have used
    /// that account, and is not shown.
    @State private var held: (reading: PullRequestReading, signOuts: Int)?
    @State private var tried = false
    /// Tracks reaction versions and in-flight toggles so stale refreshes and
    /// out-of-order writes cannot overwrite newer reaction state.
    @State private var reactions = PullRequestReactionTracker()
    @State private var reactionError: String?
    @State private var showingCheckouts = false
    /// A workspace on the pull request, opened from the "Checked out on" sheet.
    @State private var opened: WorkspaceKey?
    @State private var merging = false
    @State private var mergeError: String?
    /// Bumped by each merge GitHub accepted, for its haptic.
    @State private var merges = 0
    @State private var mergedWith: PullRequestMergeMethod?
    private var confirmedMerged: Bool {
        target.map { GitHubDirect.shared.merges.contains($0) } ?? false
    }
    @State private var hosted: HostedReview?
    @State private var reviewBusy = false
    @State private var draftUnavailable = false
    @State private var reactionProposal: ReactionProposal?

    private struct ReactionProposal {
        let reading: PullRequestReading
        let snapshot: HostedReview?
        let content: PullRequestDetail.ReactionContent
        let remove: Bool
    }
    @State private var drafts = ReviewDrafts()

    private var pendingFeedback: Bool {
        hosted?.pending == true || drafts.data.hasFeedback
    }

    @State private var reads = PullRequestReadFence()

    /// How often the screen reads again while it stays in front.
    static let refresh: Duration = .seconds(60)

    private var reading: PullRequestReading? {
        guard let held, held.signOuts == GitHubDirect.shared.signOuts else { return nil }
        return held.reading
    }

    private var page: URL? {
        reading.flatMap { PullRequestLink.https($0.detail.url) } ?? summary.page
    }

    var body: some View {
        ScrollViewReader { proxy in list(proxy) }
    }

    private func list(_ proxy: ScrollViewProxy) -> some View {
        List {
            Section { titleBlock }
            if let published {
                Section { Text("Published by @\(published.account) · \(published.workingBranch) → \(published.baseRef)") }
            }
            if draftUnavailable {
                Section { Text("Cannot open the protected draft. Unlock the phone and refresh. The draft was left untouched.") }
            }
            if let hosted, !confirmedMerged || hosted.state == "MERGED", drafts.session.belongs(to: hosted), reviewEpoch == GitHubDirect.shared.signOuts {
                HostedReviewSections(
                    review: hosted, files: reading?.files ?? savedFiles, checkouts: checkouts,
                    drafts: drafts, busy: $reviewBusy, merging: merging, reload: reloadAfterReview
                ).id(hosted.viewerID)
            } else if !confirmedMerged, let login = reading?.viewerLogin, !login.isEmpty {
                Section {
                    Text("@\(login) · Review tools unavailable. Pull to refresh or open GitHub.")
                        .font(.footnote).foregroundStyle(.secondary)
                }
            }
            if !confirmedMerged, let detail = reading?.detail, detail.offersMerge, pendingFeedback {
                Section("Merge") {
                    Label("Finish or remove pending review feedback before merging.", systemImage: "bubble.left")
                }
            } else if !confirmedMerged, let target, let detail = reading?.detail, detail.offersMerge {
                PullRequestMergeSection(
                    target: target, detail: detail, login: reading?.viewerLogin, merging: merging, error: mergeError, onMerge: merge
                ).disabled(reviewBusy || drafts.stale || drafts.uncertain || drafts.blocked)
            }
            if let detail = reading?.detail {
                PullRequestConversation(
                    detail: detail,
                    pendingReactions: reactions.pending,
                    reactionError: reactionError,
                    onToggleReaction: { content in
                        guard let reading else { return }
                        guard !drafts.stale, !drafts.blocked, !drafts.uncertain else {
                            reactionError = "Refresh and verify this account and revision first."
                            return
                        }
                        let remove = reading.detail.reactions.contains { $0.content == content && $0.viewerHasReacted }
                        reactionProposal = ReactionProposal(reading: reading, snapshot: hosted, content: content, remove: remove)
                    }
                )
                if hosted == nil { filesSection(detail) }
            } else if tried && hosted == nil {
                unavailable
            } else if hosted == nil {
                Section { ProgressView().frame(maxWidth: .infinity) }
            }
        }
        .listSectionSpacing(14)
        #if DEBUG
        // `-githubDemo detail-end` shows the end, for the simulator loop.
        .onChange(of: reading?.files?.files.last?.id) { _, last in
            if let last, PullRequestDemo.anchor != nil { proxy.scrollTo(last, anchor: .bottom) }
        }
        #endif
        .navigationTitle(Text(verbatim: "#\(summary.number)"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .tabBar)
        .toolbar {
            if let checkouts {
                ToolbarItem(placement: .topBarTrailing) {
                    PullRequestCheckoutsButton(computers: checkouts.places(in: computers).count) { showingCheckouts = true }
                }
                ToolbarSpacer(.fixed, placement: .topBarTrailing)
            }
            if let page {
                ToolbarItem(placement: .topBarTrailing) {
                    Link(destination: page) { Label("Open on GitHub", systemImage: "safari") }
                }
            }
        }
        .confirmationDialog(
            "Confirm reaction on GitHub",
            isPresented: Binding(get: { reactionProposal != nil }, set: { if !$0 { reactionProposal = nil } }),
            titleVisibility: .visible, presenting: reactionProposal
        ) { item in
            Button(item.remove ? "Remove \(item.content.emoji)" : "Add \(item.content.emoji)") {
                guard let reading, reading.sameViewer(as: item.reading), reading.detail.id == item.reading.detail.id,
                      reading.detail.reactions == item.reading.detail.reactions,
                      item.snapshot?.revision == hosted?.revision, item.snapshot?.viewerID == hosted?.viewerID else {
                    reactionError = "The account or reactions changed. Review again."
                    return
                }
                toggleReaction(item.content)
            }
            Button("Cancel", role: .cancel) {}
        } message: { item in
            Text("\(item.reading.detail.repository) #\(item.reading.detail.number) · @\(item.reading.viewerLogin ?? "demo")")
        }
        .sheet(isPresented: $showingCheckouts) {
            if let checkouts {
                PullRequestCheckoutsSheet(
                    checkouts: checkouts, computers: computers, title: reading?.detail.title ?? summary.title
                ) { opened = $0 }
                .presentationDetents([.large])
            }
        }
        .navigationDestination(item: $opened) { WorkspaceScreen(key: $0).makesRoomForConnectionToast().offStackPath() }
        .refreshable { await load() }
        .haptic(.success, trigger: merges)
        .onAppear {
            GitHubDirect.shared.watchSignIn()
            #if DEBUG
            // `-githubDemo detail-where` and `detail-checkout` open the sheet.
            if PullRequestDemo.opensCheckouts { showingCheckouts = true }
            #endif
        }
        // Reads on appearing and every minute while in front; leaving the
        // screen or the app cancels the loop, so nothing reads in the
        // background. Signing out reads again at once, with whatever token
        // is left.
        .task(id: Refresh(active: phase == .active, signOuts: GitHubDirect.shared.signOuts)) {
            if reviewEpoch != GitHubDirect.shared.signOuts {
                reviewEpoch = GitHubDirect.shared.signOuts
                savedFiles = nil
                draftUnavailable = false
                self.held = nil
                hosted = nil
                drafts = ReviewDrafts()
                tried = false
                reactions.reset()
                reactionError = nil
                mergeError = nil
            }
            guard phase == .active else { return }
            while !Task.isCancelled {
                await load()
                try? await Task.sleep(for: Self.refresh)
            }
        }
        // GitHub's text is untrusted: only `https` links, in the in-app
        // browser, which shows where they lead.
        .browsesLinks(schemes: ["https"])
    }

    /// Where the pull request is checked out, and could be; nil when the
    /// workspace it came from names no GitHub repository.
    private var checkouts: PullRequestCheckouts? {
        target.map { PullRequestCheckouts(target: $0, detail: reading?.detail, computers: computers) }
    }

    private var computers: [ComputerWorkspaces] {
        #if DEBUG
        if GitHubSample.enabled { return GitHubSample.computers }
        if PullRequestDemo.mode?.hasPrefix("detail") == true { return PullRequestDemo.computers(model.fleet.computerWorkspaces) }
        #endif
        return model.fleet.computerWorkspaces
    }

    private struct Refresh: Equatable {
        var active: Bool
        var signOuts: Int
    }

    private func reloadAfterReview() async {
        await load()
    }

    private func load() async {
        reads.invalidate()
        let signOuts = GitHubDirect.shared.signOuts
        let refreshToken = reactions.beginRefresh()
        let read = reads.begin()
        guard let target else {
            tried = true
            return
        }
        // The demo's own, which no GitHub account could read.
        if let demo = DemoPullRequest.reading(target) {
            guard reads.accepts(read) else { return }
            applyRefresh(demo, token: refreshToken, signOuts: signOuts)
            tried = true
            return
        }
        #if DEBUG
        if let demo = await PullRequestDemo.reading(target) {
            guard reads.accepts(read) else { return }
            applyRefresh(demo, token: refreshToken, signOuts: signOuts)
            tried = true
            return
        }
        #endif
        let login: String?
        if let signIn = await GitHubReads.reader.signIn, case let .signedIn(name, _) = await signIn.state {
            login = name
        } else { login = nil }
        if !confirmedMerged, hosted == nil, target.host.name == "github.com", let login,
           let cached = try? await ReviewArchive.shared.snapshot(target, login: login, epoch: signOuts) {
            let restored: ReviewDraft?
            do { restored = try await ReviewArchive.shared.load(cached.review, epoch: signOuts) }
            catch {
                guard reads.accepts(read), signOuts == GitHubDirect.shared.signOuts, !Task.isCancelled else { return }
                draftUnavailable = true
                drafts.blocked = true
                tried = true
                return
            }
            guard reads.accepts(read), signOuts == GitHubDirect.shared.signOuts, !Task.isCancelled else { return }
            draftUnavailable = false
            if !drafts.session.belongs(to: cached.review) { drafts = ReviewDrafts() }
            drafts.bind(cached.review, restored: restored, persistent: true, epoch: signOuts)
            drafts.blocked = published?.matches(cached.review) == false
            drafts.saved = cached.saved
            drafts.stale = true
            savedFiles = cached.files
            hosted = cached.review
        }
        let answer = await GitHubReads.reader.detail(target, source: model.fleet.gitHubLenders)
        var tools: HostedReview?
        var phone = false
        if let answer, let login = answer.viewerLogin, !login.isEmpty {
            let result = await GitHubReads.reader.review(target, login: login, source: model.fleet.gitHubLenders)
            tools = result?.review
            phone = answer.phoneCredential && result?.phone == true
        }
        let persistent = phone && login != nil && login?.lowercased() == tools?.login.lowercased()
        var restored: ReviewDraft?
        if let tools, persistent, drafts.session.needsRestore(for: tools) {
            do { restored = try await ReviewArchive.shared.load(tools, epoch: signOuts) }
            catch {
                guard reads.accepts(read), signOuts == GitHubDirect.shared.signOuts, !Task.isCancelled else { return }
                draftUnavailable = true
                drafts.blocked = true
                hosted = nil
                savedFiles = nil
                held = nil
                tried = true
                return
            }
        }
        // An answer begun before a sign-out may have used that account, and
        // one begun before a merge may still say the pull request is open.
        guard !Task.isCancelled, signOuts == GitHubDirect.shared.signOuts, reads.accepts(read) else { return }
        // A failed refresh keeps what was read before, unless that was read
        // before a sign-out.
        if let answer {
            if let tools, (!confirmedMerged && held?.reading.detail.state != .merged) || tools.state == "MERGED",
               tools.id == answer.detail.id, tools.head == answer.detail.merge?.headOid,
               tools.base == answer.detail.baseRef, tools.baseOid == answer.detail.merge?.baseOid,
               tools.branch == answer.detail.headRef, tools.state.lowercased() == answer.detail.state.rawValue.lowercased() {
                if !drafts.session.belongs(to: tools) { drafts = ReviewDrafts() }
                draftUnavailable = false
                drafts.bind(tools, restored: restored, persistent: persistent, epoch: signOuts)
                drafts.blocked = published?.matches(tools) == false
                drafts.stale = false
                if hosted?.matchesRevision(tools) != true || !persistent { savedFiles = nil }
                hosted = tools
                drafts.saved = nil
                savedFiles = answer.files ?? savedFiles
                if persistent {
                    let snapshot = ReviewSnapshot(review: tools, files: savedFiles)
                    Task {
                        do { try await ReviewArchive.shared.remember(snapshot, epoch: signOuts) }
                        catch { drafts.warning = "Could not save patches for offline use." }
                    }
                } else { drafts.warning = "Session only. Sign in on this phone to save drafts and patches." }
            } else {
                if let old = held?.reading, !old.sameViewer(as: answer) { drafts = ReviewDrafts() }
                hosted = nil
                savedFiles = nil
                drafts.blocked = true
                drafts.stale = true
            }
            applyRefresh(answer, token: refreshToken, signOuts: signOuts)
        } else {
            drafts.stale = true
            if let held, held.signOuts != signOuts {
                self.held = nil
                hosted = nil
                drafts = ReviewDrafts()
                reactions.reset()
            }
        }
        tried = true
    }

    private func applyRefresh(
        _ read: PullRequestReading,
        token: PullRequestReactionTracker.RefreshToken,
        signOuts: Int
    ) {
        var next = read
        if confirmedMerged { next.detail.state = .merged }
        if let existing = held, existing.signOuts == signOuts {
            if !existing.reading.sameViewer(as: read) {
                reactions.reset()
                reactionError = nil
            } else if !reactions.acceptsRefresh(token) {
                next.detail.reactions = existing.reading.detail.reactions
            }
            next.detail = next.detail.keepingMerge(of: existing.reading.detail)
        }
        held = (next, signOuts)
    }

    private func toggleReaction(_ content: PullRequestDetail.ReactionContent) {
        let snapshot = hosted
        guard !drafts.blocked, !drafts.stale, !drafts.uncertain,
              snapshot != nil || published == nil,
              let target, let current = reading, current.detail.canReact,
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
            #if DEBUG
            if let demo = PullRequestDemo.toggledReactions(current.detail, content: content, target: target) {
                guard reactions.isActive(toggle), signOuts == GitHubDirect.shared.signOuts else { return }
                applyReaction(demo, for: content, viewer: current, signOuts: signOuts)
                return
            }
            #endif
            let result = await GitHubReads.reader.setReaction(
                content, add: add, on: subjectId, host: target.host, snapshot: snapshot,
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

    /// Merges `confirmed`, the pull request as it read when someone chose
    /// to merge it, with `method` at that head commit, as the account that
    /// read it, then reads it again. A push read since stops it.
    private func merge(_ method: PullRequestMergeMethod, confirmed: PullRequestDetail) {
        let snapshot = hosted
        guard !confirmedMerged, !drafts.blocked, !drafts.stale, !drafts.uncertain, snapshot != nil || published == nil,
              let target, let current = reading, current.detail.offersMerge,
              current.detail.mergeBlocker == nil, !merging, !reviewBusy, !pendingFeedback
        else { return }
        guard current.detail.hasSameHead(as: confirmed), current.detail.baseRef == confirmed.baseRef,
              current.detail.merge?.baseOid == confirmed.merge?.baseOid,
              current.detail.merge?.methods.contains(method) == true else {
            mergeError = "New commits were pushed. Review them, then merge again."
            return
        }
        let signOuts = GitHubDirect.shared.signOuts
        merging = true
        mergeError = nil
        Task {
            defer { merging = false }
            #if DEBUG
            if let demo = await PullRequestDemo.merge(target) {
                if demo == .merged { markMerged(method, signOuts: signOuts) }
                return
            }
            #endif
            let result = await GitHubReads.reader.merge(
                confirmed, method: method, host: target.host,
                asLogin: current.viewerLogin, verifying: target, snapshot: snapshot, source: model.fleet.gitHubLenders
            )
            guard signOuts == GitHubDirect.shared.signOuts else { return }
            switch result {
            case .success:
                GitHubDirect.shared.recordMerge(target, login: current.viewerLogin, method: method)
                markMerged(method, signOuts: signOuts)
            case let .failure(error):
                mergeError = error.localizedDescription
            }
            await load()
        }
    }

    private func markMerged(_ method: PullRequestMergeMethod, signOuts: Int) {
        mergedWith = method
        hosted = nil
        merges += 1
        reads.invalidate()
        guard var latest = held, latest.signOuts == signOuts else { return }
        latest.reading.detail.state = .merged
        held = latest
    }

    /// Merges GitHub's authoritative reaction group for `content` alone so
    /// out-of-order concurrent writes for other emojis cannot overwrite each other.
    private func applyReaction(
        _ groups: [PullRequestDetail.ReactionGroup],
        for content: PullRequestDetail.ReactionContent,
        viewer: PullRequestReading,
        signOuts: Int
    ) {
        guard var latest = held, latest.signOuts == signOuts, latest.reading.sameViewer(as: viewer) else { return }
        latest.reading.detail.reactions = PullRequestReactionTracker.apply(
            groups, for: content, into: latest.reading.detail.reactions
        )
        held = latest
    }

    private var titleBlock: some View {
        let detail = reading?.detail
        let look = confirmedMerged ? PullRequestLook.merged : detail.map { PullRequestLook($0.state, draft: $0.isDraft) } ?? summary.look
        let title = detail?.title ?? summary.title
        let author = detail?.author ?? summary.author
        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                PullRequestStatePill(look: look)
                if let repository = detail?.repository ?? target.map({ "\($0.owner)/\($0.repo)" }) {
                    Text(repository).font(.caption.monospaced()).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            if let title, !title.isEmpty {
                Text(title).font(.title3.weight(.semibold)).fixedSize(horizontal: false, vertical: true)
            }
            if let mergedWith, let detail, detail.state == .merged {
                Label(mergedWith.receipt(base: detail.baseRef), systemImage: "arrow.triangle.merge")
                    .font(.subheadline.weight(.medium)).foregroundStyle(Tokens.ToneInk.merged)
            }
            if let author {
                HStack(spacing: 6) {
                    PullRequestAvatar(login: author, size: 18)
                    Text(byline(author: author, detail: detail)).font(.caption).foregroundStyle(.secondary)
                        .lineLimit(1).truncationMode(.middle)
                }
            }
            if let reviewers = detail?.reviewers, !reviewers.isEmpty {
                Divider().padding(.vertical, 2)
                ReviewerChips(reviewers: reviewers)
            }
        }
        .padding(.vertical, 4)
    }

    private func byline(author: String, detail: PullRequestDetail?) -> String {
        guard let detail, !detail.headRef.isEmpty, !detail.baseRef.isEmpty else { return author }
        return "\(author) · \(detail.headRef) → \(detail.baseRef)"
    }

    @ViewBuilder private var unavailable: some View {
        Section {
            EmptyState(
                symbol: "lock",
                title: "Not read from GitHub",
                message: target == nil
                    ? "This workspace's computer does not name its GitHub repository."
                    : "Sign in to GitHub on this phone, or share a computer's GitHub sign-in with it, to read the conversation here.",
                primary: page.map { page in SurfaceAction(label: "Open on GitHub") { openURL(page) } }
            )
        }
    }

    @ViewBuilder private func filesSection(_ detail: PullRequestDetail) -> some View {
        if let files = reading?.files {
            Section {
                ForEach(files.files) { file in
                    NavigationLink {
                        PatchScreen(file: file).makesRoomForConnectionToast()
                    } label: {
                        FileRow(file: file.file)
                    }
                }
                let unread = max(detail.changedFiles - files.files.count, 0)
                if files.truncated || unread > 0 {
                    Text(unread > 0 ? "\(unread) more files are on GitHub." : "More files are on GitHub.")
                        .font(.footnote).foregroundStyle(.secondary)
                }
            } header: {
                HStack {
                    Text(detail.changedFiles == 1 ? "1 file changed" : "\(detail.changedFiles) files changed")
                    Spacer()
                    Text(verbatim: "+\(detail.additions) −\(detail.deletions)").font(.caption.monospaced()).textCase(nil)
                }
            }
        } else {
            Section("Files changed") {
                Text("GitHub did not list the files. Pull to try again.").foregroundStyle(.secondary)
            }
        }
    }
}

/// Reviewers as a row of chips: initial, name, and their verdict.
private struct ReviewerChips: View {
    let reviewers: [PullRequestDetail.Reviewer]

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(reviewers) { reviewer in
                    HStack(spacing: 5) {
                        PullRequestAvatar(login: reviewer.name, team: reviewer.isTeam, size: 18)
                        Text(reviewer.name).font(.caption.weight(.medium)).lineLimit(1)
                        if let verdict = reviewer.verdict {
                            Image(systemName: verdict.symbol).font(.caption2).foregroundStyle(verdict.color)
                        }
                    }
                    .padding(.leading, 3).padding(.trailing, 8).padding(.vertical, 3)
                    .background(.fill.tertiary, in: .capsule)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(label(reviewer))
                }
            }
        }
    }

    private func label(_ reviewer: PullRequestDetail.Reviewer) -> String {
        switch reviewer.verdict {
        case .approved?: "\(reviewer.name) approved"
        case .changesRequested?: "\(reviewer.name) requested changes"
        case .commented?: "\(reviewer.name) commented"
        case .dismissed?: "\(reviewer.name)'s review was dismissed"
        case .pending?, nil: "\(reviewer.name), review requested"
        }
    }
}

/// One file's patch as GitHub sent it, in the Changes screen's diff view.
private struct PatchScreen: View {
    let file: PullRequestFile

    var body: some View {
        Group {
            if file.diff.lines.isEmpty {
                ContentUnavailableView("Nothing to show", systemImage: "doc.text", description: Text(file.diff.note ?? ""))
            } else {
                DiffView(diff: file.diff)
            }
        }
        .navigationTitle((file.file.path as NSString).lastPathComponent)
        .navigationBarTitleDisplayMode(.inline)
    }
}
