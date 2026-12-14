import CryptoKit
import Foundation
import SheprdGitHub
import SheprdRemoteCore

/// The last state of every computer and of recently opened chats, so the
/// app draws at once on launch and a chat resumes from its cursor rather
/// than a snapshot. Files use complete data protection: readable only
/// while the phone is unlocked.
struct Cache: Sendable {
    private let storage: CacheStorage
    var folder: URL { storage.folder }

    init(folder: URL) {
        storage = CacheStorage(folder: folder)
        storage.scheduleTrim()
    }

    /// Entries kept per cached chat, newest last.
    static let entriesKept = 200

    struct CachedChat: Codable, Sendable {
        var cursor: Cursor?
        var transcript: Transcript
        /// How far its effects were shown (`ChatEffects.Mark`).
        var effects: ChatEffects.Mark?
    }

    /// A chat's unsent words and pictures, as the composer prepared them.
    struct Draft: Codable, Sendable {
        var text: String
        var pictures: [Data]
    }

    /// The app group's folder, which the cache and the message index share.
    static let base = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group.so.pen.herdr.remote")
        ?? URL.applicationSupportDirectory

    static let shared = Cache(folder: base.appending(path: "Cache", directoryHint: .isDirectory))

    private func computerFolder(_ device: String) -> URL {
        folder.appending(path: Self.name(device), directoryHint: .isDirectory)
    }

    /// A file name for an id the daemon chose: its SHA-256 in hex, so no
    /// id (`..`, a slash) can name a path outside the cache.
    static func name(_ id: String) -> String {
        SHA256.hash(data: Data(id.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    func home(_ device: String) -> Home? {
        read(Home.self, at: computerFolder(device).appending(path: "home.json"))
    }

    /// When `home(_:)` was saved, which is when the computer last showed it.
    func homeDate(_ device: String) -> Date? {
        let file = computerFolder(device).appending(path: "home.json")
        return try? file.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate
    }

    /// When this phone last heard from `device`: prefers the lightweight
    /// `last-seen.json` timestamp (updated even across load-only heartbeats)
    /// and falls back to `home.json`'s modification time for older caches.
    func lastSeen(_ device: String) -> Date? {
        let saved = read(Date.self, at: computerFolder(device).appending(path: "last-seen.json"))
        let home = homeDate(device)
        switch (saved, home) {
        case let (saved?, home?): return max(saved, home)
        case let (saved?, nil): return saved
        case let (nil, home?): return home
        case (nil, nil): return nil
        }
    }

    func save(lastSeen date: Date, for device: String) {
        write(date, to: computerFolder(device).appending(path: "last-seen.json"))
    }

    func lastLinkStatus(_ device: String) -> LinkStatus? {
        read(LinkStatus.self, at: computerFolder(device).appending(path: "link-status.json"))
    }

    func save(linkStatus: LinkStatus, for device: String) {
        write(linkStatus, to: computerFolder(device).appending(path: "link-status.json"))
    }

    func save(home: Home, device: String) {
        write(home, to: computerFolder(device).appending(path: "home.json"))
    }

    /// The pull request lists last read from GitHub, so the Pull Requests
    /// tab shows them at once while it reads them again.
    func pullRequestLists() -> PullRequestLists? {
        read(PullRequestLists.self, at: pullRequestListsFile)
    }

    /// Keeps `lists`; `nil` forgets them, as signing out does.
    func save(pullRequestLists lists: PullRequestLists?) {
        let file = pullRequestListsFile
        guard let lists else {
            Self.writes.async { try? FileManager.default.removeItem(at: file) }
            return
        }
        write(lists, to: file)
    }

    private var pullRequestListsFile: URL {
        folder.appending(path: "github/pull-requests.json")
    }

    /// The issue lists last read from GitHub, so the GitHub tab's Issues
    /// segment shows them at once while it reads them again.
    func issueLists() -> IssueLists? {
        read(IssueLists.self, at: issueListsFile)
    }

    /// Keeps `lists`; `nil` forgets them, as signing out does.
    func save(issueLists lists: IssueLists?) {
        let file = issueListsFile
        guard let lists else {
            Self.writes.async { try? FileManager.default.removeItem(at: file) }
            return
        }
        write(lists, to: file)
    }

    private var issueListsFile: URL {
        folder.appending(path: "github/issues.json")
    }

    // MARK: Library

    /// The first page of `kind`, or of everything, as `device` last listed
    /// it, so the Library opens at once and without a connection.
    func library(_ device: String, kind: LibraryKind?) -> LibraryListing? {
        read(LibraryListing.self, at: libraryFile(device, kind))
    }

    func save(library listing: LibraryListing, device: String, kind: LibraryKind?) {
        write(listing, to: libraryFile(device, kind))
    }

    /// An item's preview, which never changes.
    func libraryPreview(_ id: String, device: String) -> Data? {
        try? Data(contentsOf: previewFolder(device).appending(path: "\(Self.name(id)).jpg"))
    }

    func save(libraryPreview jpeg: Data, id: String, device: String) {
        let folder = previewFolder(device)
        let file = folder.appending(path: "\(Self.name(id)).jpg")
        storage.write {
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try? jpeg.write(to: file, options: [.atomic, .completeFileProtection])
        }
    }

    private func libraryFile(_ device: String, _ kind: LibraryKind?) -> URL {
        computerFolder(device).appending(path: "library/\(kind?.rawValue ?? "all").json")
    }

    private func previewFolder(_ device: String) -> URL {
        computerFolder(device).appending(path: "library/previews", directoryHint: .isDirectory)
    }

    /// When this phone saw the computer's chats answer.
    func answers(_ device: String) -> AnswerTimes {
        read(AnswerTimes.self, at: computerFolder(device).appending(path: "answers.json")) ?? AnswerTimes()
    }

    func save(answers: AnswerTimes, device: String) {
        write(answers, to: computerFolder(device).appending(path: "answers.json"))
    }

    func chat(_ device: String, pane: String) -> CachedChat? {
        let file = chatFile(device, pane)
        return storage.pendingChat(at: file) ?? read(CachedChat.self, at: file)
    }

    func save(chat transcript: Transcript, cursor: Cursor?, effects: ChatEffects.Mark?, device: String, pane: String, index: Bool = true) {
        var kept = transcript
        if kept.entries.count > Self.entriesKept {
            kept.entries.removeFirst(kept.entries.count - Self.entriesKept)
            kept.truncated = true
        }
        let file = chatFile(device, pane)
        let snapshot = CachedChat(cursor: cursor, transcript: kept, effects: effects)
        storage.writeChat(snapshot, to: file)
        guard index else { return }
        Task.detached(priority: .utility) {
            // All of it, so search finds more than the cache keeps.
            try? await MessageIndex.shared.save(transcript, device: device, pane: pane)
        }
    }

    /// Forgets one computer, as unpairing does, or everything, messages
    /// in the search index included.
    func clear(_ device: String? = nil) {
        let directory = device.map(computerFolder) ?? folder
        storage.forgetChats(in: directory)
        try? FileManager.default.removeItem(at: directory)
        Task { try? await MessageIndex.shared.forget(device: device) }
    }

    /// Bytes on disk, the search index included, for Settings.
    func size() -> CacheStorage.Size {
        var size = storage.size()
        size.other += MessageIndex.shared.size()
        return size
    }

    /// After every save queued before it, so a draft just left or just
    /// sent reads as it was last saved.
    func draft(_ device: String, pane: String) -> Draft? {
        let file = draftFile(device, pane)
        return Self.writes.sync { read(Draft.self, at: file) }
    }

    /// Whether a draft is on disk, without reading it.
    func hasDraft(_ device: String, pane: String) -> Bool {
        FileManager.default.fileExists(atPath: draftFile(device, pane).path())
    }

    /// Keeps the draft across launches; `nil` removes it, as sending does.
    /// Saves run in the order they were made: a write left running must not
    /// bring back a draft that was sent after it, nor a removal erase a
    /// newer one.
    func save(draft: Draft?, device: String, pane: String) {
        let file = draftFile(device, pane)
        guard let draft else {
            Self.writes.async { try? FileManager.default.removeItem(at: file) }
            return
        }
        write(draft, to: file)
    }

    private func draftFile(_ device: String, _ pane: String) -> URL {
        computerFolder(device).appending(path: "drafts/\(Self.name(pane)).json")
    }

    private func chatFile(_ device: String, _ pane: String) -> URL {
        computerFolder(device).appending(path: "chats/\(Self.name(pane)).json")
    }

    private func read<Value: Decodable>(_ type: Value.Type, at url: URL) -> Value? {
        guard let data = try? Data(contentsOf: url) else { return nil }
        return try? JSONDecoder().decode(type, from: data)
    }

    /// One queue for the cache's small writes, which then land in order.
    private static let writes = DispatchQueue(label: "so.pen.herdr.remote.cache", qos: .utility)

    private func write<Value: Encodable & Sendable>(_ value: Value, to url: URL) {
        Self.writes.async { Self.store(value, to: url) }
    }

    static func store<Value: Encodable>(_ value: Value, to url: URL) {
        guard let data = try? JSONEncoder().encode(value) else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: url, options: [.atomic, .completeFileProtection])
    }
}
