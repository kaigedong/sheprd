import Foundation
import SheprdRemoteCore

extension RemoteClient {
    /// A page of what this computer's chats sent and received, and those of
    /// the computers it reads. An older computer answers 404.
    func library(_ query: LibraryQuery, after place: LibraryPlace?, limit: Int, bearer: String) async throws -> LibraryListing {
        let items = Self.query(query.parameters(after: place, limit: limit))
        return try await send("GET", "/api/v2/library?\(items)", bearer: bearer, timeout: 15)
    }

    func chatVideo(_ request: ChatVideoRequest, bearer: String) async throws -> LibrarySentItem {
        try await send("POST", "/api/v2/library/video", body: request, bearer: bearer, timeout: 15)
    }

    /// An item's JPEG preview.
    func libraryPreview(_ id: String, bearer: String) async throws -> Data {
        let request = try libraryRequest(id, "thumb", bearer: bearer, timeout: 20)
        let (data, response) = try await session.data(for: Self.tagged(request))
        guard let http = response as? HTTPURLResponse else { throw RemoteError.notHTTP }
        guard http.statusCode == 200 else {
            throw RemoteError.status(http.statusCode, Refusal.text(status: http.statusCode, body: data))
        }
        return data
    }

    /// Downloads an item's copy to disk; the caller owns the file.
    func libraryFile(_ id: String, bearer: String) async throws -> URL {
        let request = try libraryRequest(id, "file", bearer: bearer, timeout: 60)
        let (temporary, response) = try await session.download(for: Self.tagged(request))
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else {
            try? FileManager.default.removeItem(at: temporary)
            throw RemoteError.status(status, "The computer couldn’t send this file (HTTP \(status)).")
        }
        return temporary
    }

    /// Removes this computer's copies of what was sent before a time, or
    /// only says what that would remove.
    func purgeLibrary(_ purge: LibraryPurgeRequest, bearer: String) async throws -> LibraryPurged {
        try await send("POST", "/api/v2/library/purge", body: purge, bearer: bearer, timeout: 60)
    }

    private func libraryRequest(_ id: String, _ part: String, bearer: String, timeout: TimeInterval) throws -> URLRequest {
        guard let url = URL(string: origin + "/api/v2/library/\(Self.segment(id))/\(part)") else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.timeoutInterval = timeout
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        return request
    }
}
