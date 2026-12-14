import Foundation
import Synchronization

/// One budget across computers. Only replaceable chat snapshots and Library
/// previews participate. Drafts, answer times, and connection state never do.
final class CacheStorage: Sendable {
    struct Size: Sendable, Equatable {
        var chats = 0
        var previews = 0
        var other = 0
        var total: Int { chats + previews + other }
    }

    private struct Copy {
        let url: URL
        let bytes: Int
        let date: Date
    }

    let folder: URL
    private let chatBytes: Int
    private let previewBytes: Int
    private let pending = Mutex(false)
    private struct PendingChat: Sendable {
        let id = UUID()
        let snapshot: Cache.CachedChat
    }
    private let chats = Mutex<[URL: PendingChat]>([:])
    private let queue = DispatchQueue(label: "so.pen.herdr.remote.cache.media", qos: .utility)

    init(folder: URL, chatBytes: Int = 32 * 1024 * 1024, previewBytes: Int = 12 * 1024 * 1024) {
        self.folder = folder
        self.chatBytes = chatBytes
        self.previewBytes = previewBytes
    }

    /// Serialize replacements with eviction. Neither large writes nor scans
    /// should delay the composer's synchronous draft reads.
    func write(_ save: @escaping @Sendable () -> Void) {
        queue.async {
            save()
            self.scheduleTrim()
        }
    }

    /// A quick reopen sees the newest cursor and transcript together even
    /// while the disk queue is busy. Superseded writes skip encoding.
    func pendingChat(at file: URL) -> Cache.CachedChat? {
        chats.withLock { $0[file]?.snapshot }
    }

    func writeChat(_ snapshot: Cache.CachedChat, to file: URL) {
        let entry = PendingChat(snapshot: snapshot)
        let id = entry.id
        chats.withLock { $0[file] = entry }
        write {
            guard let current = self.chats.withLock({ $0[file] }), current.id == id else { return }
            Cache.store(current.snapshot, to: file)
            let cleared = self.chats.withLock { chats in
                guard let pending = chats[file] else { return true }
                if pending.id == id { chats[file] = nil }
                return false
            }
            if cleared { try? FileManager.default.removeItem(at: file) }
        }
    }

    func forgetChats(in directory: URL) {
        chats.withLock { chats in
            chats = chats.filter { !$0.key.path.hasPrefix(directory.path + "/") }
        }
    }

    /// Batch a burst of thumbnail writes into one scan.
    func scheduleTrim() {
        let scheduled = pending.withLock { scheduled in
            let previous = scheduled
            scheduled = true
            return previous
        }
        guard !scheduled else { return }
        queue.asyncAfter(deadline: .now() + .milliseconds(250)) {
            self.pending.withLock { $0 = false }
            self.trim()
        }
    }

    func trim() {
        let copies = scan()
        prune(copies.chats, bytes: chatBytes, perComputer: 24)
        prune(copies.previews, bytes: previewBytes, perComputer: 300)
    }

    private func prune(_ copies: [Copy], bytes: Int, perComputer: Int) {
        var remaining = bytes
        var kept: [URL: Int] = [:]
        for copy in copies.sorted(by: { $0.date > $1.date }) {
            let directory = copy.url.deletingLastPathComponent()
            if copy.bytes > remaining || kept[directory, default: 0] >= perComputer {
                try? FileManager.default.removeItem(at: copy.url)
            } else {
                remaining -= copy.bytes
                kept[directory, default: 0] += 1
            }
        }
    }

    func size() -> Size {
        let copies = scan()
        return Size(chats: copies.chats.reduce(0) { $0 + $1.bytes },
                    previews: copies.previews.reduce(0) { $0 + $1.bytes }, other: copies.other)
    }

    private func scan() -> (chats: [Copy], previews: [Copy], other: Int) {
        let keys: Set<URLResourceKey> = [.fileSizeKey, .contentModificationDateKey, .isRegularFileKey]
        var chats: [Copy] = []
        var previews: [Copy] = []
        var other = 0
        if let files = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: Array(keys), options: .skipsHiddenFiles) {
            for case let url as URL in files {
                guard let info = try? url.resourceValues(forKeys: keys), info.isRegularFile == true,
                      let bytes = info.fileSize else { continue }
                let copy = Copy(url: url, bytes: bytes, date: info.contentModificationDate ?? .distantPast)
                let parent = url.deletingLastPathComponent()
                if parent.lastPathComponent == "chats", url.pathExtension == "json" {
                    chats.append(copy)
                } else if parent.lastPathComponent == "previews", parent.deletingLastPathComponent().lastPathComponent == "library",
                          url.pathExtension == "jpg" {
                    previews.append(copy)
                } else {
                    other += bytes
                }
            }
        }
        return (chats, previews, other)
    }
}
