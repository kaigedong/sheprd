import SheprdRemoteCore
import SwiftUI

extension View {
    /// A navigation stack can draw its toolbar over a safe area inset.
    /// Keep the stack in place in the view hierarchy as notices come and go.
    func creationNoticesAbove(when shown: Bool) -> some View {
        VStack(spacing: 0) {
            if shown { CreationToast() }
            self
        }
    }
}

/// Shows progress for each new workspace, then Open for a workspace
/// waiting for a tap or Retry for a failed creation.
struct CreationToast: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(spacing: 0) {
            ForEach(model.creations.filter { !$0.closed }) { item in
                CreationCapsule(item: item)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .animation(.spring(duration: 0.35), value: model.creations)
    }
}

private struct CreationCapsule: View {
    @Environment(AppModel.self) private var model
    let item: PendingCreation

    var body: some View {
        // A tap closes one that ended; one still running keeps going
        // whether shown or not, so it stays.
        let tap = { if item.outcome != nil { model.dismissCreation(item.id) } }
        let close = { model.closeCreation(item.id) }
        Group {
            switch item.outcome {
            case nil:
                ToastCapsule(lead: .progress, title: item.name, tap: tap, close: close) {
                    TimelineView(.periodic(from: item.started, by: 1)) { context in
                        Text("\(step) · \(Int(max(0, context.date.timeIntervalSince(item.started)))) s")
                            .monospacedDigit()
                    }
                }
            case let .ready(created):
                ToastCapsule(
                    lead: .symbol("checkmark.circle.fill", Home.AgentStatus.idle.color), title: item.name,
                    action: created.pane == nil && created.workspace == nil ? nil
                        : SurfaceAction(label: "Open") { model.act(on: item.id) },
                    tap: tap, close: close
                ) { Text(item.openAutomatically ? "Ready" : "Workspace created") }
            case let .failed(error):
                ToastCapsule(
                    lead: .symbol("exclamationmark.triangle.fill", Home.PullRequest.Tone.held.color), title: item.name,
                    action: item.issue == nil ? SurfaceAction(label: "Retry") { model.act(on: item.id) } : nil, tap: tap, close: close
                ) { Text(item.issue == nil ? "Not created: \(error)" : "Check Workspaces · \(error)") }
            }
        }
        .padding(.horizontal, Tokens.Space.xl).padding(.bottom, Tokens.Space.m)
    }

    /// The step, as the computer last said.
    private var step: String {
        if item.waiting { return "Waiting for the computer" }
        return switch item.step {
        case .fetching: "Fetching the pull request"
        case .checkingOut: "Git is checking out files"
        case .opening: "Opening the workspace"
        case .startingChat: "Starting the chat"
        case .done, .failed, .working: "Creating the workspace"
        }
    }
}
