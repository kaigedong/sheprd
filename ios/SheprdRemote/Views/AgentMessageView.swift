import SheprdRemoteCore
import SwiftUI

/// An agent's reply: its Markdown, the bubbles it wraps in effects, its
/// rows of action buttons, and,
/// for a reply that asked for a screen effect, the link that plays it
/// again. The open chat's `ChatEffectsModel` says what plays now; without
/// one, every effect shows at rest.
struct AgentMessageView: View {
    let id: EntryId
    let text: String
    /// Pre-parsed message from `ChatRowCache` when available, avoiding a
    /// second `AgentMessage.parse` pass.
    var parsed: AgentMessage?
    var epoch: UUID?
    @Environment(\.chatEffects) private var effects
    @Environment(\.interactionReplies) private var replies

    @Environment(\.chatPane) private var pane
    @Environment(AppModel.self) private var model
    @State private var finding: ChatVideo?
    @State private var opened: LibraryOpening?

    var body: some View {
        let message = parsed ?? AgentMessage.parse(text)
        let bubbles = bubbleOrders(message)
        VStack(alignment: .leading, spacing: 10) {
            ForEach(Array(message.parts.enumerated()), id: \.offset) { index, part in
                switch part {
                case let .markdown(blocks):
                    ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                        if let video = ChatVideo(block), pane != nil, epoch != nil {
                            Button {
                                finding = video
                            } label: {
                                if finding == video {
                                    ProgressView("Finding video…")
                                } else {
                                    Label("Play \(video.name)", systemImage: "play.fill")
                                }
                            }
                            .buttonStyle(ActionPillStyle(primary: true))
                            .disabled(finding != nil)
                        } else {
                            BlockView(block: block)
                        }
                    }
                case let .bubble(effect, blocks):
                    let key = ChatEffects.BubbleKey(entry: id, order: bubbles[index] ?? 0)
                    BubbleEffectView(
                        effect: effect,
                        since: effects?.ledger.bubbleSince(key),
                        replay: effects.map { effects in { effects.replayBubble(key, effect: effect) } }
                    ) {
                        MarkdownView(blocks: blocks)
                    }
                case let .interaction(interaction):
                    AgentInteractionCard(interaction: interaction, reply: replies[id])
                case let .buttons(row):
                    ActionButtonRow(buttons: row)
                case .cue:
                    EmptyView()
                }
            }
            if let screen = message.screen, let effects {
                ReplayLink(label: screen.label) {
                    effects.replayScreen(Entry(id: id, kind: .agent(text: text)))
                }
            }
        }
        .opensLibrary($opened)
        .task(id: finding) {
            guard let video = finding, let pane, let epoch else { return }
            let device = pane.device
            defer { finding = nil }
            do {
                let request = video.request(pane: pane.pane, epoch: epoch, entry: id)
                let item = try await model.fleet.call(device) { client, token in
                    try await client.chatVideo(request, bearer: token)
                }
                try Task.checkCancellation()
                guard item.kind == .media, item.author == .agent, item.isVideo else {
                    model.message = "Couldn’t find this video in the computer’s Library."
                    return
                }
                opened = LibraryOpening(entry: LibraryEntry(item: item, sources: [device], owner: device))
            } catch RemoteError.status(404, _) {
                if !Task.isCancelled { model.message = "Video unavailable. Check the Library or update Sheprd on the computer." }
            } catch {
                if !Task.isCancelled { model.message = error.localizedDescription }
            }
        }
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(ChatEffectsModel.space)) } action: { frame in
            effects?.frames[id] = frame
        }
    }

    /// Each bubble part's order among the message's bubbles, by its index
    /// among the parts.
    private func bubbleOrders(_ message: AgentMessage) -> [Int: Int] {
        var orders: [Int: Int] = [:]
        for (index, part) in message.parts.enumerated() {
            if case .bubble = part { orders[index] = orders.count }
        }
        return orders
    }
}
