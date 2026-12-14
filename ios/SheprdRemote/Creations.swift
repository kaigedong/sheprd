import Foundation
import SheprdRemoteCore
import SwiftUI

/// Survives dismissal of the creation toast when there is no pane to hold a draft.
struct UnsentIssuePrompt: Identifiable {
    let id: UUID
    let name: String
    let text: String
}

/// A new workspace its computer is making in the background
/// (`POST /api/v2/creations`): the form closes as soon as the computer
/// accepts it, and `CreationToast` follows each step until it is ready.
struct PendingCreation: Identifiable, Equatable {
    enum Outcome: Equatable {
        /// Made and waiting for an explicit tap on Open.
        case ready(Created)
        case failed(String)
    }

    let id = UUID()
    let device: String
    /// The computer's id for it.
    let remote: String
    let request: NewWorkspaceRequest
    /// The first prompt's pictures (JPEG), kept for its chat's composer
    /// should the prompt not go.
    var pictures: [Data] = []
    /// The tab the chat or terminal opens as.
    let tabTitle: String
    /// What the toast calls it: the workspace's name, else its branch or
    /// folder.
    var name: String {
        let candidates: [String?] = [request.title, request.branch, URL(fileURLWithPath: request.cwd).lastPathComponent]
        return candidates
            .compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }
            .first { !$0.isEmpty } ?? "workspace"
    }
    let started: Date
    /// `AppModel.navigations` when the form closed: the workspace opens by
    /// itself only if the person has not moved since.
    let navigations: Int
    /// Captured at submission so a later choice cannot change this job or its retry.
    var openAutomatically = true
    /// What the form was created with, remembered once it is made.
    let choices: RecentWorkspace.Made?
    var step: CreationStep
    /// The computer has not answered the last few checks.
    var waiting = false
    var outcome: Outcome?
    /// The person closed its toast while it was being made: it is followed
    /// to remember its choices, link its issue or give back a question.
    var closed = false
    /// Asked from the quick question composer, which gets its words back if
    /// it cannot be made.
    var question = false
    var issue: IssueRoute?

    /// It looks for what a search missed, rather than a quick question.
    var searches: Bool { request.find.map { $0.ask != true } ?? false }
}

/// A lost POST response can precede registration while the host checks
/// the folder. Only an unseen request gets a minute of half-second retries.
struct CreationRegistration {
    private var retries: Int

    init(acknowledged: Bool) {
        retries = acknowledged ? 0 : 120
    }

    mutating func retryMissing() -> Bool {
        guard retries > 0 else { return false }
        retries -= 1
        return true
    }

    mutating func found() { retries = 0 }
}

extension AppModel {
    /// A disconnected issue launch can still finish. Keep checking its
    /// original status URL at a lower rate, even with its toast hidden.
    static func creationPoll(for item: PendingCreation, misses: Int) -> Duration? {
        if misses < 120 { return .milliseconds(500) }
        return item.issue == nil ? nil : .seconds(5)
    }

    /// How long a made workspace the person moved away from stays offered.
    static let creationReadyFor: Duration = .seconds(30)

    /// What the last workspace was made with, from this phone or another:
    /// the New Workspace form opens with it. One still being made counts
    /// here, so the next can be asked for at once; if it fails, the one
    /// before it stands.
    var recentWorkspace: RecentWorkspace.Made? {
        creations.last { $0.outcome == nil && $0.choices != nil && $0.started > ownRecentAsked }?.choices
            ?? RecentWorkspace.latest(local: ownRecentWorkspace, homes: fleet.machines.map { ($0.id, $0.home) })
    }

    /// Keeps what a workspace was just made with, and tells its computer, whose
    /// home tells the person's other phones. One too old to answers 404,
    /// and this phone alone remembers. `asked` is when Create was tapped:
    /// of several made at once, the last asked for stands.
    func remember(_ made: RecentWorkspace.Made, asked: Date) {
        guard asked > ownRecentAsked else { return }
        ownRecentAsked = asked
        var made = made
        made.workspace.updatedMs = UInt64(max(Date.now.timeIntervalSince1970, 0) * 1000)
        ownRecentWorkspace = made
        Task { [made] in
            guard let kept = try? await fleet.call(made.device, { client, token in
                try await client.madeWorkspace(made.workspace, bearer: token)
            }), ownRecentWorkspace == made else { return }
            // By the computer's clock, as the other phones read it.
            ownRecentWorkspace?.workspace.updatedMs = kept.updatedMs
        }
    }

    /// Asks `device` to make `request` in the background. False when the
    /// computer is too old to, and the caller waits for it instead.
    /// `choices` are remembered once it is made. `moves` is `navigations`
    /// when the person asked, if that was a while before this call.
    func startCreation(
        _ request: NewWorkspaceRequest, device: String, tabTitle: String, choices: RecentWorkspace.Made? = nil, moves: Int? = nil,
        question: Bool = false, pictures: [Data] = [], openAutomatically: Bool = true, issue: IssueRoute? = nil
    ) async throws -> Bool {
        let accepted: CreationAccepted
        let acknowledged: Bool
        do {
            accepted = try await fleet.call(device) { client, token in
                try await client.startCreation(request, bearer: token)
            }
            acknowledged = true
        } catch RemoteError.status(404, _) where request.task == nil {
            return false
        } catch RemoteError.status(let code, let message) where code < 500 {
            throw RemoteError.status(code, message)
        } catch {
            guard let task = request.task else { throw error }
            // A lost POST answer is never an invitation to POST again.
            accepted = CreationAccepted(id: task.creationID, step: .working)
            acknowledged = false
        }
        if request.opens != .shell, !request.agent.isEmpty {
            recentAgent = request.agent
        }
        let item = PendingCreation(
            device: device, remote: accepted.id, request: request, pictures: pictures, tabTitle: tabTitle,
            started: .now, navigations: moves ?? navigations, openAutomatically: openAutomatically,
            choices: choices, step: accepted.step,
            question: question, issue: issue
        )
        creations.append(item)
        Task {
            await follow(item.id, acknowledged: acknowledged)
            if question, case .failed = creations.first(where: { $0.id == item.id })?.outcome {
                quick.restore(request.prompt)
            }
            // Closed, its outcome has nowhere to show.
            if creations.contains(where: { $0.id == item.id && $0.closed }) { dismissCreation(item.id) }
        }
        return true
    }

    /// Opens a made workspace, or tries a failed one again.
    func act(on id: PendingCreation.ID) {
        guard let item = creations.first(where: { $0.id == id }) else { return }
        switch item.outcome {
        case let .ready(created):
            dismissCreation(id)
            if created.pane == nil, let workspace = created.workspace {
                pendingWorkspace = WorkspaceKey(device: item.device, workspace: workspace)
            } else {
                open(created, of: item, settled: true)
            }
        case .failed:
            guard item.issue == nil else { return }
            dismissCreation(id)
            Task {
                do {
                    // The pictures go again too, for its chat's composer should
                    // the prompt not go this time.
                    if try await startCreation(
                        item.request, device: item.device, tabTitle: item.tabTitle, choices: item.choices,
                        question: item.question, pictures: item.pictures, openAutomatically: item.openAutomatically
                    ) {
                        if item.question { quick.took(item.request.prompt) }
                    } else {
                        notice = "This computer's Sheprd is too old to create workspaces in the background. Update it, or create the workspace again."
                    }
                } catch {
                    notice = error.localizedDescription
                }
            }
        case nil:
            break
        }
    }

    /// Closes its toast. The computer still makes one that is under way.
    func closeCreation(_ id: PendingCreation.ID) {
        guard let item = creations.first(where: { $0.id == id }) else { return }
        if item.outcome == nil, item.choices != nil || item.question || item.issue != nil {
            update(id) { $0.closed = true }
        } else {
            dismissCreation(id)
        }
    }

    func dismissCreation(_ id: PendingCreation.ID) {
        creations.removeAll { $0.id == id }
    }

    private func follow(_ id: PendingCreation.ID, acknowledged: Bool) async {
        var registration = CreationRegistration(acknowledged: acknowledged)
        var misses = 0
        while let item = creations.first(where: { $0.id == id }), item.outcome == nil {
            guard let delay = Self.creationPoll(for: item, misses: misses) else {
                update(id) {
                    $0.outcome = .failed("The computer stopped answering. Look for the workspace in Workspaces once it is back.")
                }
                return
            }
            do {
                try await Task.sleep(for: delay)
            } catch { return }
            guard creations.contains(where: { $0.id == id }) else { return }
            let status: CreationStatus
            do {
                status = try await fleet.call(item.device) { client, token in
                    try await client.creation(item.remote, bearer: token)
                }
                registration.found()
                misses = 0
            } catch RemoteError.status(404, _) {
                if registration.retryMissing() {
                    misses = 0
                    update(id) { $0.waiting = true }
                    continue
                }
                update(id) {
                    $0.outcome = .failed("The computer lost track of this workspace, perhaps by restarting. Look for it in Workspaces.")
                }
                return
            } catch {
                misses += 1
                update(id) { $0.waiting = true }
                continue
            }
            if status.step == .done, let created = status.created {
                finishCreation(id, created)
                return
            }
            switch status.step {
            case .done, .failed:
                update(id) { $0.outcome = .failed(status.error ?? "The workspace could not be created.") }
                return
            default:
                update(id) {
                    $0.step = status.step
                    $0.waiting = false
                }
            }
        }
    }

    private func update(_ id: PendingCreation.ID, _ change: (inout PendingCreation) -> Void) {
        guard let index = creations.firstIndex(where: { $0.id == id }) else { return }
        change(&creations[index])
    }

    /// Opens it when requested and the person is still where they asked from;
    /// otherwise the toast offers it for a while.
    func finishCreation(_ id: PendingCreation.ID, _ created: Created) {
        guard let item = creations.first(where: { $0.id == id }) else { return }
        if let choices = item.choices { remember(choices, asked: item.started) }
        noteAsked(created, of: item.request, device: item.device)
        checkTerminalPrompt(item.request, created: created)
        if let issue = item.issue { rememberIssue(issue, created: created, device: item.device) }
        let recover = item.issue != nil && created.pane == nil && !created.prompted
            && item.request.opens != .shell && !item.request.prompt.isEmpty
        if recover {
            unsentIssuePrompts.append(UnsentIssuePrompt(id: id, name: item.name, text: item.request.prompt))
        }
        if item.closed {
            // Hiding progress must not lose a draft or hide a failed permission choice.
            if item.request.start != nil, item.request.opens != .shell, !recover {
                settle(created, prompt: item.request.prompt, pictures: item.pictures,
                       start: item.request.start, device: item.device)
            } else if item.issue != nil, item.request.opens != .shell, created.pane != nil {
                settle(created, prompt: item.request.prompt, pictures: item.pictures,
                       start: item.request.start, device: item.device, notify: false)
            }
            return dismissCreation(id)
        }
        if item.openAutomatically, navigations == item.navigations {
            dismissCreation(id)
            open(created, of: item)
            return
        }
        // Not opened now: an unsent prompt still waits in its composer,
        // and the person still hears what did not go.
        if item.request.opens != .shell {
            recentAgent = item.request.agent
            if recover {
                if let problem = startProblem(created, start: item.request.start, device: item.device) { notice = problem }
            } else {
                settle(created, prompt: item.request.prompt, pictures: item.pictures, start: item.request.start, device: item.device)
            }
        }
        update(id) { $0.outcome = .ready(created) }
        Task {
            try? await Task.sleep(for: Self.creationReadyFor)
            dismissCreation(id)
        }
    }

    func checkTerminalPrompt(_ request: NewWorkspaceRequest, created: Created) {
        guard request.terminal != nil, !request.prompt.isEmpty, !created.prompted else { return }
        notice = "The terminal opened. Check whether the agent received your prompt before sending it again.\n\n\(request.prompt)"
    }

    /// Opens it now that it is made. `settled` when `finish` already kept
    /// its prompt and said what did not go.
    private func open(_ created: Created, of item: PendingCreation, settled: Bool = false) {
        if item.issue != nil, created.pane == nil, let workspace = created.workspace {
            pendingWorkspace = WorkspaceKey(device: item.device, workspace: workspace)
            if !unsentIssuePrompts.contains(where: { $0.id == item.id }) {
                notice = "Worktree created. Open a chat there to continue."
            }
            return
        }
        if item.request.opens == .shell {
            if let pane = created.pane {
                pendingRoute = .term(PaneKey(device: item.device, pane: pane), title: item.request.title ?? item.tabTitle)
            }
            return
        }
        if settled {
            if let pane = created.pane {
                pendingRoute = .chat(PaneKey(device: item.device, pane: pane), title: item.tabTitle)
            }
            return
        }
        recentAgent = item.request.agent
        opened(created, prompt: item.request.prompt, pictures: item.pictures, start: item.request.start, device: item.device, title: item.tabTitle)
    }
}

extension View {
    /// Counts each change of `place`, where the window stands, in
    /// `AppModel.navigations`.
    func countsMoves(_ place: some Equatable) -> some View {
        modifier(CountsMoves(place: place))
    }
}

private struct CountsMoves<Place: Equatable>: ViewModifier {
    @Environment(AppModel.self) private var model
    let place: Place

    func body(content: Content) -> some View {
        content.onChange(of: place) { model.navigations += 1 }
    }
}
