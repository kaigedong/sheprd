import Foundation
import SheprdRemoteCore

/// Token activity and the You page, with their share cards.
extension RemoteClient {
    /// Token use and its estimated cost over `range`, in days that start at
    /// the phone's midnight, of one machine or all of them. An older
    /// computer answers 404.
    func usageSummary(_ range: UsageSummary.Range, offsetMinutes: Int, host: String?, bearer: String) async throws -> UsageSummary {
        var items = ["range": range.rawValue, "tz": String(offsetMinutes)]
        if let host { items["host"] = host }
        return try await send("GET", "/api/v2/usage/activity?\(Self.query(items))", bearer: bearer, timeout: 30)
    }

    /// The person's own prompts, hours, and app counts over `range`, in
    /// days that start at the phone's midnight, of one machine or all of
    /// them. An older computer answers 404; one that predates `host`
    /// answers every machine and echoes no `host`.
    func youSummary(_ range: YouSummary.Range, offsetMinutes: Int, host: String?, bearer: String) async throws -> YouSummary {
        var items = ["range": range.rawValue, "tz": String(offsetMinutes)]
        if let host { items["host"] = host }
        return try await send("GET", "/api/v2/usage/you?\(Self.query(items))", bearer: bearer, timeout: 30)
    }

    /// The You page's share card for `range` in `design`, a PNG the
    /// computer draws, so every platform shares the same one, with the
    /// design it was drawn in. An older computer draws Classic whatever the
    /// design and says so by naming none; a very old one answers 404.
    func youCard(
        _ range: YouSummary.Range, design: YouCardDesign, offsetMinutes: Int, bearer: String
    ) async throws -> (png: Data, drawn: YouCardDesign) {
        let items = ["range": range.rawValue, "tz": String(offsetMinutes), "design": design.rawValue]
        let (data, response) = try await fleetResponse(
            "GET", "/api/v2/usage/you/card?\(Self.query(items))", body: nil, bearer: bearer
        )
        return (data, YouCardDesign.drawn(response.value(forHTTPHeaderField: YouCardDesign.drawnHeader)))
    }

    /// The You card of exactly `summary`, as the phone shows it, drawn in
    /// `design`. A computer from before posted cards answers 404 or 405.
    func postYouCard(_ summary: YouSummary, design: YouCardDesign, bearer: String) async throws -> (png: Data, drawn: YouCardDesign) {
        try await postCard("/api/v2/usage/you/card", summary: summary, design: design, bearer: bearer)
    }

    /// The cost card of exactly `summary`, as the Cost or Tokens tab shows
    /// it, drawn in `design`. A computer from before it answers 404 or 405.
    func postCostCard(_ summary: UsageSummary, design: CostCardDesign, bearer: String) async throws -> (png: Data, drawn: CostCardDesign) {
        try await postCard("/api/v2/usage/activity/card", summary: summary, design: design, bearer: bearer)
    }

    private func postCard<Summary: Encodable, Design: ShareCardDesign>(
        _ path: String, summary: Summary, design: Design, bearer: String
    ) async throws -> (png: Data, drawn: Design) {
        let body = try JSONEncoder().encode(CardRequest(design: design, summary: summary))
        let (data, response) = try await fleetResponse("POST", path, body: body, bearer: bearer)
        return (data, Design.drawn(response.value(forHTTPHeaderField: Design.drawnHeader)))
    }
}

/// The body of a card post: the design and the summary to draw.
private struct CardRequest<Design: Encodable, Summary: Encodable>: Encodable {
    let design: Design
    let summary: Summary
}
