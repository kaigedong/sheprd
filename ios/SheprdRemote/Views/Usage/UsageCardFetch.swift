import Foundation
import SheprdRemoteCore

/// A computer a share card may be drawn on.
struct CardComputer: Hashable {
    let device: String
    let name: String
}

/// Reads share cards of exactly what the phone shows: posts the summary to
/// the computer read, or for all computers to the first online one that
/// draws posted cards. Demo computers answer with the bundled samples.
@MainActor
enum UsageCardFetch {
    /// The You card of `summary`. When `summary` is one computer's own,
    /// that computer from before posted cards draws its own summary of the
    /// range instead, as it did before; a sum of computers is never drawn
    /// that way, as the card would show one computer under the sum's text.
    static func you(
        _ design: YouCardDesign,
        summary: YouSummary,
        ofOneComputer: Bool,
        on computers: [CardComputer],
        model: AppModel
    ) async throws -> (png: Data, drawn: YouCardDesign) {
        try await draw(design, on: computers, model: model) { client, token in
            try await client.postYouCard(summary, design: design, bearer: token)
        } older: { computer in
            guard ofOneComputer else { return nil }
            let offsetMinutes = TimeZone.current.secondsFromGMT() / 60
            do {
                return try await model.fleet.call(computer.device) { client, token in
                    try await client.youCard(summary.range, design: design, offsetMinutes: offsetMinutes, bearer: token)
                }
            } catch RemoteError.status(404, _) {
                throw CardUnavailable(reason: "Update Sheprd on \(computer.name) to share your use of it.")
            }
        }
    }

    /// The cost card of `summary`.
    static func cost(
        _ design: CostCardDesign,
        summary: UsageSummary,
        on computers: [CardComputer],
        model: AppModel
    ) async throws -> (png: Data, drawn: CostCardDesign) {
        try await draw(design, on: computers, model: model) { client, token in
            try await client.postCostCard(summary, design: design, bearer: token)
        } older: { _ in nil }
    }

    /// Posts to each of `computers` in turn until one draws the card; one
    /// that answers 404 or 405 predates posted cards, and one that cannot
    /// be reached or fails is passed over for the next. With only one, and
    /// it that old, `older` draws the card if it can. When none draws it,
    /// the last failure is thrown, else that they all need an update.
    private static func draw<Design: ShareCardDesign>(
        _ design: Design,
        on computers: [CardComputer],
        model: AppModel,
        post: @escaping @Sendable (RemoteClient, String) async throws -> (png: Data, drawn: Design),
        older: (CardComputer) async throws -> (png: Data, drawn: Design)?
    ) async throws -> (png: Data, drawn: Design) {
        var failure: Error?
        var outdated = false
        for computer in computers {
            if DemoFleet.owns(computer.device) { return try bundled(design) }
            do {
                return try await model.fleet.call(computer.device, post)
            } catch RemoteError.status(let code, _) where code == 404 || code == 405 {
                outdated = true
            } catch is CancellationError {
                throw CancellationError()
            } catch let error as URLError where error.code == .cancelled {
                throw error
            } catch {
                failure = error
            }
        }
        if outdated, computers.count == 1, let only = computers.first, let card = try await older(only) {
            return card
        }
        if let failure { throw failure }
        let name = computers.first?.name ?? "a computer"
        throw CardUnavailable(reason: "Update Sheprd on \(name) to share this card.")
    }

    /// The demo's sample card of `design`.
    private static func bundled<Design: ShareCardDesign>(_ design: Design) throws -> (png: Data, drawn: Design) {
        guard let url = Bundle.main.url(forResource: design.demoResource, withExtension: "png") else {
            throw CocoaError(.fileNoSuchFile)
        }
        return (try Data(contentsOf: url), design)
    }
}
