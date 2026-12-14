import Foundation
import SheprdRemoteCore

/// Why an item's file cannot be had.
enum LibraryFileError: Error, LocalizedError {
    /// No computer keeps a copy any more.
    case purged
    /// The only copy is on a computer the phone does not reach.
    case elsewhere(String)

    var errorDescription: String? {
        switch self {
        case .purged: String(localized: "File purged")
        case let .elsewhere(host): String(localized: "The file is on \(host), which is not connected.")
        }
    }
}

extension Fleet {
    private var libraryOnline: [String] {
        machines.filter { Self.isOnline($0.status) }.map(\.id)
    }

    /// A page of `device`'s Library.
    func library(_ device: String, query: LibraryQuery, after place: LibraryPlace? = nil, limit: Int = 60) async throws -> LibraryListing {
        if DemoFleet.owns(device) { return DemoData.library(query, on: device, after: place, limit: limit) }
        return try await call(device) { client, token in
            try await client.library(query, after: place, limit: limit, bearer: token)
        }
    }

    /// What `words` find in the Library of every online computer, newest
    /// first. Waits a moment first, so typing cancels it before it asks.
    func searchLibrary(_ words: String, limit: Int) async -> [LibraryEntry] {
        let query = LibraryQuery(words: words)
        guard !query.trimmedWords.isEmpty else { return [] }
        try? await Task.sleep(for: .milliseconds(250))
        guard !Task.isCancelled else { return [] }
        var merge = LibraryMerge()
        await withTaskGroup(of: (String, LibraryListing?).self) { group in
            for device in libraryOnline {
                group.addTask { (device, try? await self.library(device, query: query, limit: limit)) }
            }
            for await (device, listing) in group {
                if let listing { merge.show(listing, from: device, live: false) }
            }
        }
        return Array(merge.entries.prefix(limit))
    }

    /// The paired computer `entry` was sent on, if it can be told.
    func libraryOwner(_ entry: LibraryEntry) -> String? {
        let computers = machines.map { (device: $0.id, name: $0.computer.name) }
        return LibraryOwner.device(of: entry, among: computers)
    }

    /// `entry`'s JPEG preview from a computer that listed it, and which.
    func libraryPreview(_ entry: LibraryEntry) async -> (device: String, jpeg: Data)? {
        let online = Set(libraryOnline)
        let id = entry.id
        for device in entry.sources where online.contains(device) && !DemoFleet.owns(device) {
            if let jpeg = try? await call(device, { client, token in try await client.libraryPreview(id, bearer: token) }) {
                return (device, jpeg)
            }
            if Task.isCancelled { return nil }
        }
        return nil
    }

    /// Downloads `entry`'s file: from the computer it was sent on when that
    /// is known, else from any other that has it.
    func libraryFile(_ entry: LibraryEntry) async throws -> PreviewFile {
        let item = entry.item
        if entry.sources.contains(where: DemoFleet.owns) { return try DemoLibrary.file(item) }
        let owner = libraryOwner(entry)
        let online = libraryOnline
        var seen = Set<String>()
        let devices = ([owner].compactMap { $0 } + entry.sources + online).filter { online.contains($0) && seen.insert($0).inserted }
        let id = item.id
        let filename = item.filename
        var failure: (any Error)?
        var purged = false
        for device in devices {
            do {
                return try await call(device) { client, token in
                    let url = try await client.libraryFile(id, bearer: token)
                    defer { try? FileManager.default.removeItem(at: url) }
                    return try PreviewFile(temporary: url, filename: filename)
                }
            } catch RemoteError.status(410, _) {
                // A computer that read it earlier may still hold a copy.
                purged = true
            } catch RemoteError.status(404, _), RemoteError.status(409, _) {
                // Another computer may hold it.
                continue
            } catch {
                if Task.isCancelled { throw error }
                failure = failure ?? error
            }
        }
        throw failure ?? (purged ? LibraryFileError.purged : LibraryFileError.elsewhere(item.host.label))
    }

    /// Removes `device`'s copies of what was sent before `time`, or only
    /// says what that would remove.
    func purgeLibrary(_ device: String, before time: Int64, dryRun: Bool) async throws -> LibraryPurged {
        if DemoFleet.owns(device) {
            guard dryRun else { throw FleetError.demo }
            return DemoData.libraryPurgeable(before: time)
        }
        return try await call(device) { client, token in
            try await client.purgeLibrary(LibraryPurgeRequest(before: time, dryRun: dryRun), bearer: token)
        }
    }

    func libraryRoute(_ entry: LibraryEntry) -> LibraryDestination? {
        let owner = libraryOwner(entry)
        let chats = chatItems.filter { item in
            if let owner { return item.computer.device == owner }
            return !entry.others.contains(item.computer.device)
        }
        let source = entry.item
        if let index = source.chatIndex(in: chats.map(\.chat), ownerKnown: owner != nil) {
            let item = chats[index]
            return LibraryDestination(route: .chat(item.key, title: item.chat.title), entry: source.entry)
        }

        // Preserve terminal conversations, but never reopen a rejected chat
        // through the more permissive pane-only route.
        guard let owner, let pane = source.pane,
              !chats.contains(where: { ScreenLink.pane($0.chat.pane, isNamed: pane) }),
              let route = AgentControl.route(for: .chat(pane: pane), on: owner, fleet: self)
        else { return nil }
        return LibraryDestination(route: route, entry: source.entry)
    }
}

struct LibraryDestination {
    let route: Route
    let entry: EntryId?
}
