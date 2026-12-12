import Foundation
import SheprdRemoteCore

extension RemoteClient {
    private struct CreditDraft: Encodable {
        let draft: String
    }

    /// What the chat costs in plan credit, with a model suggested for
    /// `draft`; nil while its model is unknown. The draft goes in the body,
    /// never the URL, as it is the person's unsent words. An older computer
    /// answers 404.
    func chatCredit(pane: String, draft: String, bearer: String) async throws -> ChatCredit? {
        try await send(
            "POST", "/api/v2/chat/\(Self.segment(pane))/credit",
            body: CreditDraft(draft: ChatCredit.clipped(draft)), bearer: bearer, timeout: 15
        )
    }
}
