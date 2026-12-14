import SheprdRemoteCore
import SwiftUI

extension ChatTableController {
    @ViewBuilder
    func historyButton(promptsOnly: Bool) -> some View {
        let state = store.history.state
        VStack {
            switch state {
            case .loading:
                ProgressView("Loading older messages…")
                    .font(.footnote)
            case .trimmed:
                Text("Older messages are no longer available.")
                    .font(.footnote).foregroundStyle(.secondary)
            case .limit:
                Text("Open this chat on the computer to read further back.")
                    .font(.footnote).foregroundStyle(.secondary)
            case .complete:
                EmptyView()
            case .available, .failed:
                if case let .failed(message) = state {
                    Text(message).font(.footnote).foregroundStyle(.red)
                } else if promptsOnly, !store.history.entries.isEmpty {
                    Text("Loaded \(store.history.entries.count) older entries")
                        .font(.footnote).foregroundStyle(.secondary)
                }
                Button { [weak self] in
                    guard let self else { return }
                    store.loadHistory(using: model.fleet, reveal: actions.loadEarlier)
                } label: {
                    Label(state == .available ? "Load earlier messages" : "Try again", systemImage: "arrow.up.circle")
                        .font(.subheadline.weight(.medium))
                }
                .buttonStyle(.glass)
                .disabled(store.cursor == nil)
            }
        }
        .frame(maxWidth: .infinity)
    }
}
