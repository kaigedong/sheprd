import SheprdRemoteCore
import SwiftUI

/// New workspaces being made in the background, one capsule each above
/// the tab bar: what the computer is doing and for how long, then Open
/// when it is made while the person was elsewhere, or why it failed with
/// Retry. Shown with the connection toast, and kept away from screens with
/// their own input at the bottom, as it is.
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
            case .ready:
                ToastCapsule(
                    lead: .symbol("checkmark.circle.fill", Home.AgentStatus.idle.color), title: item.name,
                    action: SurfaceAction(label: "Open") { model.act(on: item.id) }, tap: tap, close: close
                ) { Text("Ready") }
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
