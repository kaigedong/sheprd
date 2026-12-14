import CryptoKit
import Foundation
import SheprdRemoteCore

struct FileQuery: Encodable, Sendable {
    enum Action: String, Encodable { case probe, list, name, content, read, video, save, copy }
    let action: Action
    let branch: String
    var checkout = ""
    var path = ""
    var query = ""
    var hidden = false
    var ignored = false
    var offset = 0
    var revision = ""
    var text = ""
    var destination = ""
    var crlf = false
    var bom = false
}

struct FileAnswer: Decodable, Sendable {
    struct Entry: Decodable, Sendable, Hashable {
        let path: String
        let directory: Bool
        let line: Int?
        let snippet: String?
    }
    let checkout: String
    let entries: [Entry]
    let more: Bool
    let partial: Bool
    let document: WorktreeDocument?
    let error: String?
}

struct WorktreeDocument: Codable, Sendable {
    let path: String
    let text: String
    let revision: String
    let editable: Bool
    let crlf: Bool
    let bom: Bool

    static func excerpt(_ lines: [String], _ range: ClosedRange<Int>) -> String? {
        guard range.lowerBound > 0, range.upperBound <= lines.count, range.count <= 100 else { return nil }
        let text = lines[(range.lowerBound - 1)...(range.upperBound - 1)].joined(separator: "\n")
        return text.utf8.count <= 8192 ? text : nil
    }
}

enum FileIssue: String, LocalizedError {
    case conflict, deleted, denied, binary, large, moved, readonly, exists, busy, io
    var errorDescription: String? {
        switch self {
        case .conflict: "The file changed on the computer. Your draft is safe."
        case .deleted: "The file was moved or deleted. You can save a draft as a copy."
        case .denied: "This file is protected or outside the worktree."
        case .binary: "Binary or unsupported text encoding."
        case .large: "Preview is limited to 1 MiB."
        case .moved: "The workspace changed. Reopen Files."
        case .readonly: "Cannot preserve this file’s format or permissions."
        case .exists: "That name is already taken."
        case .busy: "The computer is busy. Try again."
        case .io: "Couldn’t complete the file operation. Check the current file before retrying."
        }
    }
}

extension Fleet {
    func worktreeFiles(_ key: WorkspaceKey, _ query: FileQuery) async throws -> FileAnswer {
        let reply: FileAnswer = try await call(key.device) { client, token in
            try await client.send("POST", "/api/v2/workspaces/\(RemoteClient.segment(key.workspace))/files",
                                  body: query, bearer: token, timeout: 30)
        }
        if let error = reply.error { throw FileIssue(rawValue: error) ?? .io }
        return reply
    }
}

struct WorktreeDraft: Codable, Sendable {
    let base: WorktreeDocument
    let text: String
    var previous: String?
}

/// Only offer recovery once the matching host read has finished. A failed
/// read still permits recovering a deleted file as a separate copy.
struct WorktreeRecovery {
    private(set) var document: WorktreeDocument?
    private(set) var offered: WorktreeDraft?
    private(set) var path: String?
    var latest: WorktreeDocument?

    mutating func beginRead(_ path: String) {
        self.path = path
        install(nil)
    }

    mutating func install(_ file: WorktreeDocument?, saved: WorktreeDraft? = nil) {
        if let file { path = file.path }
        document = file
        offered = saved
        latest = nil
    }

    mutating func resume() -> WorktreeDraft? {
        guard let saved = offered else { return nil }
        let current = document
        install(saved.base)
        if current?.revision != saved.base.revision { latest = current }
        return saved
    }
}

/// Private device-only key. Never store source in navigation restoration,
/// shared composer drafts, preferences, or a backup.
actor FileDraftStore {
    static let shared = FileDraftStore()
    private func hash(_ value: String) -> String {
        SHA256.hash(data: Data(value.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    private func directory(_ device: String) -> URL {
        URL.applicationSupportDirectory.appending(path: "WorktreeDrafts").appending(path: hash(device))
    }

    private func file(_ key: WorkspaceKey, _ checkout: String) -> URL {
        directory(key.device).appending(path: hash(key.workspace + "\0" + checkout))
    }

    private func secret(_ device: String) throws -> SymmetricKey {
        let name = "workspace-files-" + hash(device)
        if let bytes = try Keychain.read(name, group: nil) { return SymmetricKey(data: bytes) }
        let fresh = SymmetricKey(size: .bits256)
        try Keychain.write(fresh.withUnsafeBytes { Data($0) }, account: name, group: nil)
        return fresh
    }

    func load(_ key: WorkspaceKey, _ checkout: String) throws -> [String: WorktreeDraft] {
        let url = file(key, checkout)
        guard FileManager.default.fileExists(atPath: url.path) else { return [:] }
        let box = try AES.GCM.SealedBox(combined: Data(contentsOf: url))
        let bytes = try AES.GCM.open(box, using: secret(key.device), authenticating: Data(url.lastPathComponent.utf8))
        return try JSONDecoder().decode([String: WorktreeDraft].self, from: bytes)
    }

    func update(_ key: WorkspaceKey, _ checkout: String, path: String, draft: WorktreeDraft?) throws {
        var all = try load(key, checkout)
        all[path] = draft
        let url = file(key, checkout)
        if all.isEmpty {
            if FileManager.default.fileExists(atPath: url.path) { try FileManager.default.removeItem(at: url) }
            return
        }
        let data = try JSONEncoder().encode(all)
        guard all.count <= 12, data.count <= 8 * 1024 * 1024 else { throw CocoaError(.fileWriteOutOfSpace) }
        var folder = directory(key.device)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try folder.setResourceValues(values)
        let sealed = try AES.GCM.seal(data, using: secret(key.device), authenticating: Data(url.lastPathComponent.utf8))
        guard let bytes = sealed.combined else { throw CocoaError(.fileWriteUnknown) }
        try bytes.write(to: url, options: [.atomic, .completeFileProtection])
    }

    func forget(_ device: String) {
        try? Keychain.delete("workspace-files-" + hash(device), group: nil)
        try? FileManager.default.removeItem(at: directory(device))
    }
}

extension RemoteClient {
    func workspaceVideo(_ workspace: String, query: FileQuery, bearer: String) async throws -> URL {
        let path = "/api/v2/workspaces/\(Self.segment(workspace))/files"
        guard let url = URL(string: origin + path) else { throw RemoteError.unreachable }
        var request = URLRequest(url: url, timeoutInterval: 60)
        request.httpMethod = "POST"
        request.httpBody = try JSONEncoder().encode(query)
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        let (temporary, response) = try await session.download(for: Self.tagged(request))
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200, response.mimeType == "application/octet-stream" else {
            defer { try? FileManager.default.removeItem(at: temporary) }
            if status == 200, response.expectedContentLength >= 0, response.expectedContentLength < 8192,
               let reply = try? JSONDecoder().decode(FileAnswer.self, from: Data(contentsOf: temporary)),
               let error = reply.error, let issue = FileIssue(rawValue: error) {
                if issue == .large { throw RemoteError.status(413, "Video preview is limited to 512 MiB.") }
                throw issue
            }
            throw RemoteError.status(status, "Couldn’t download video. Check that the computer is up to date.")
        }
        return temporary
    }
}
