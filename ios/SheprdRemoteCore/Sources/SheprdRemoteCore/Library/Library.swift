import Foundation

/// What kind of thing the Library lists.
public enum LibraryKind: String, Codable, CaseIterable, Hashable, Identifiable, Sendable {
    /// A picture or a video.
    case media
    /// A web page an agent wrote, shown live in its chat.
    case mockup
    case file
    case link

    public var id: Self { self }

    public var title: String {
        switch self {
        case .media: "Media"
        case .mockup: "Mockups"
        case .file: "Files"
        case .link: "Links"
        }
    }

    public var symbol: String {
        switch self {
        case .media: "photo"
        case .mockup: "chevron.left.forwardslash.chevron.right"
        case .file: "doc.text"
        case .link: "link"
        }
    }
}

/// The computer an item was sent on. The id is the one Traces gives it,
/// not the one the phone paired with.
public struct LibraryHost: Codable, Hashable, Identifiable, Sendable {
    public var id: String
    public var label: String

    public init(id: String, label: String) {
        self.id = id
        self.label = label
    }
}

/// Where an item sits in the Library's order: newest first, and by id among
/// those sent at once. The last item's place is the cursor of its page.
public struct LibraryPlace: Codable, Hashable, Sendable {
    public var at: Int64
    public var id: String

    public init(at: Int64, id: String) {
        self.at = at
        self.id = id
    }

    public func isBefore(_ other: Self) -> Bool {
        (at, id) > (other.at, other.id)
    }
}

/// One thing sent or received in a chat (`GET /api/v2/library`).
/// Not `LibraryItem`, which SwiftUI has one of.
public struct LibrarySentItem: Codable, Hashable, Identifiable, Sendable {
    public var id: String
    public var kind: LibraryKind
    public var author: Author
    /// When it was sent, in Unix milliseconds.
    public var at: Int64
    /// The caption's first line, the link's text, or the page's title.
    public var title: String?
    /// The caption's other lines.
    public var detail: String?
    public var url: String?
    /// The file's name.
    public var name: String?
    public var mime: String?
    public var size: Int64?
    /// Grows each time its own computer changes it: the higher of two copies
    /// is the newer.
    public var version: Int64
    /// Whether its own computer still keeps a copy of it.
    public var kept: Bool
    public var hasThumb: Bool
    public var host: LibraryHost
    public var agent: String
    /// The title of the chat it was sent in.
    public var chat: String
    /// The thread (or provider session) and transcript entry at capture.
    public var session: String?
    public var entry: EntryId?
    /// The pane the chat ran in, which may be gone.
    public var pane: String?
    public var repository: String?
    /// How many times the same link was sent.
    public var shared: Int

    public init(
        id: String, kind: LibraryKind, author: Author = .agent, at: Int64, title: String? = nil, detail: String? = nil,
        url: String? = nil, name: String? = nil, mime: String? = nil, size: Int64? = nil, kept: Bool = true,
        hasThumb: Bool = false, host: LibraryHost, agent: String = "", chat: String = "", pane: String? = nil,
        repository: String? = nil, shared: Int = 1, version: Int64 = 0
    ) {
        self.id = id
        self.kind = kind
        self.author = author
        self.at = at
        self.title = title
        self.detail = detail
        self.url = url
        self.name = name
        self.mime = mime
        self.size = size
        self.version = version
        self.kept = kept
        self.hasThumb = hasThumb
        self.host = host
        self.agent = agent
        self.chat = chat
        self.pane = pane
        self.repository = repository
        self.shared = shared
    }

    enum CodingKeys: String, CodingKey {
        case id, kind, author, at, title, detail, url, name, mime, size, version, kept, host, agent, chat, session, entry, pane, repository, shared
        case hasThumb = "has_thumb"
    }

    public init(from decoder: Decoder) throws {
        let fields = try decoder.container(keyedBy: CodingKeys.self)
        id = try fields.decode(String.self, forKey: .id).lowercased()
        kind = try fields.decode(LibraryKind.self, forKey: .kind)
        author = try fields.decode(Author.self, forKey: .author)
        at = try fields.decode(Int64.self, forKey: .at)
        title = try fields.decodeIfPresent(String.self, forKey: .title)
        detail = try fields.decodeIfPresent(String.self, forKey: .detail)
        url = try fields.decodeIfPresent(String.self, forKey: .url)
        name = try fields.decodeIfPresent(String.self, forKey: .name)
        mime = try fields.decodeIfPresent(String.self, forKey: .mime)
        size = try fields.decodeIfPresent(Int64.self, forKey: .size)
        version = try fields.decodeIfPresent(Int64.self, forKey: .version) ?? 0
        kept = try fields.decodeIfPresent(Bool.self, forKey: .kept) ?? false
        hasThumb = try fields.decodeIfPresent(Bool.self, forKey: .hasThumb) ?? false
        host = try fields.decode(LibraryHost.self, forKey: .host)
        agent = try fields.decodeIfPresent(String.self, forKey: .agent) ?? ""
        chat = try fields.decodeIfPresent(String.self, forKey: .chat) ?? ""
        session = try fields.decodeIfPresent(String.self, forKey: .session)
        entry = try fields.decodeIfPresent(EntryId.self, forKey: .entry)
        pane = try fields.decodeIfPresent(String.self, forKey: .pane)
        repository = try fields.decodeIfPresent(String.self, forKey: .repository)
        shared = try fields.decodeIfPresent(Int.self, forKey: .shared) ?? 1
    }
}

extension LibrarySentItem {
    public var place: LibraryPlace { LibraryPlace(at: at, id: id) }
    public var date: Date { Date(timeIntervalSince1970: Double(at) / 1000) }

    /// What to call it: its caption, else its file name, else its address.
    public var label: String {
        [title, name, address].compactMap { $0 }.first { !$0.isEmpty } ?? kind.title
    }

    public var isVideo: Bool { mime?.hasPrefix("video/") == true }

    /// A link's address, only for the web: what a chat holds is untrusted.
    public var link: URL? {
        guard let url = url.flatMap(URL.init(string:)), let scheme = url.scheme?.lowercased(),
              scheme == "http" || scheme == "https", url.host()?.isEmpty == false
        else { return nil }
        return url
    }

    /// The link as rows show it, without its scheme: `github.com/sheprd-labs`.
    public var address: String? {
        guard var text = url else { return nil }
        if let scheme = text.range(of: "://") { text.removeSubrange(..<scheme.upperBound) }
        if text.hasPrefix("www.") { text.removeFirst(4) }
        if text.hasSuffix("/") { text.removeLast() }
        return text
    }

    /// The file's type as its tile names it (`IPA`), when it is short.
    public var badge: String? {
        guard let name, let dot = name.lastIndex(of: "."), dot != name.startIndex else { return nil }
        let text = name[name.index(after: dot)...]
        guard (1...4).contains(text.count), text.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber) }) else { return nil }
        return text.uppercased()
    }

    /// A plain file name for its copy on this phone: its own, or its caption
    /// with the extension its type has. No name a chat chose reaches a path.
    public var filename: String {
        let type = switch mime {
        case "image/gif": ".gif"
        case "image/jpeg": ".jpg"
        case "image/png": ".png"
        case "image/webp": ".webp"
        case "text/html": ".html"
        case "video/mp4": ".mp4"
        case "video/quicktime": ".mov"
        default: ""
        }
        let named = name.flatMap { $0.isEmpty ? nil : $0 }
        let source = named ?? label
        let plain = String(source.map(Self.plain).suffix(80)).trimmingCharacters(in: .whitespaces)
        let safe = String(plain.drop { $0 == "." })
        return (safe.isEmpty ? "item" : safe) + (named == nil ? type : "")
    }

    private static func plain(_ character: Character) -> Character {
        let refused: Set<Character> = ["/", "\\", ":", "*", "?", "\"", "<", ">", "|"]
        let control = character.unicodeScalars.contains { $0.value < 32 || $0.value == 127 }
        return control || refused.contains(character) ? "-" : character
    }
}

/// How many items of each kind match.
public struct LibraryCounts: Codable, Hashable, Sendable {
    public var media: Int
    public var mockup: Int
    public var file: Int
    public var link: Int

    public init(media: Int = 0, mockup: Int = 0, file: Int = 0, link: Int = 0) {
        self.media = media
        self.mockup = mockup
        self.file = file
        self.link = link
    }

    public subscript(kind: LibraryKind) -> Int {
        switch kind {
        case .media: media
        case .mockup: mockup
        case .file: file
        case .link: link
        }
    }

    /// The larger count of each kind.
    func larger(_ other: Self) -> Self {
        Self(media: max(media, other.media), mockup: max(mockup, other.mockup), file: max(file, other.file), link: max(link, other.link))
    }
}

/// Copies a purge removed from a computer, or would.
public struct LibraryPurged: Codable, Hashable, Sendable {
    public var files: Int64
    public var bytes: Int64

    public init(files: Int64 = 0, bytes: Int64 = 0) {
        self.files = files
        self.bytes = bytes
    }
}

/// What a purge is asked: the copies of what was sent before a time.
public struct LibraryPurgeRequest: Codable, Hashable, Sendable {
    public var before: Int64
    public var dryRun: Bool

    public init(before: Int64, dryRun: Bool) {
        self.before = before
        self.dryRun = dryRun
    }

    enum CodingKeys: String, CodingKey {
        case before
        case dryRun = "dry_run"
    }
}

/// How old files must be for a purge to remove them.
public enum LibraryPurgeAge: Int, CaseIterable, Identifiable, Sendable {
    case month = 30
    case quarter = 90
    case year = 365

    public var id: Self { self }

    public var title: String {
        switch self {
        case .month: "30 days"
        case .quarter: "90 days"
        case .year: "1 year"
        }
    }

    /// The time, in Unix milliseconds, before which files go.
    public func before(_ now: Date) -> Int64 {
        Int64(now.addingTimeInterval(-Double(rawValue) * 24 * 60 * 60).timeIntervalSince1970 * 1000)
    }
}

/// One computer's page of the Library. An item this app cannot read, as a
/// newer computer may send, is left out; the rest still show.
public struct LibraryListing: Codable, Hashable, Sendable {
    public var items: [LibrarySentItem]
    /// Whether older items match.
    public var more: Bool
    public var counts: LibraryCounts
    public var hosts: [LibraryHost]
    public var repositories: [String]
    /// The computer that answered, as its own items name it; nil before it
    /// recorded any, and from an older one.
    public var here: LibraryHost?
    /// Where the page ends, past any item left out, for the next page.
    public var end: LibraryPlace?

    public init(
        items: [LibrarySentItem] = [], more: Bool = false, counts: LibraryCounts = LibraryCounts(),
        hosts: [LibraryHost] = [], repositories: [String] = [], here: LibraryHost? = nil
    ) {
        self.items = items
        self.more = more
        self.counts = counts
        self.hosts = hosts
        self.repositories = repositories
        self.here = here
        end = items.last?.place
    }

    enum CodingKeys: String, CodingKey {
        case items, more, counts, hosts, repositories, here
    }

    private struct Row: Decodable {
        var item: LibrarySentItem?
        var place: LibraryPlace?

        init(from decoder: Decoder) throws {
            item = try? LibrarySentItem(from: decoder)
            place = item?.place ?? (try? LibraryPlace(from: decoder))
        }
    }

    public init(from decoder: Decoder) throws {
        let fields = try decoder.container(keyedBy: CodingKeys.self)
        let rows = try fields.decode([Row].self, forKey: .items)
        items = rows.compactMap(\.item)
        end = rows.last?.place
        more = try fields.decodeIfPresent(Bool.self, forKey: .more) ?? false
        counts = try fields.decodeIfPresent(LibraryCounts.self, forKey: .counts) ?? LibraryCounts()
        hosts = try fields.decodeIfPresent([LibraryHost].self, forKey: .hosts) ?? []
        repositories = try fields.decodeIfPresent([String].self, forKey: .repositories) ?? []
        // Only says whose items are whose: the list shows without it.
        let answering = try? fields.decode(LibraryHost.self, forKey: .here)
        here = answering?.id.isEmpty == false ? answering : nil
    }
}

/// What the Library shows: everything, or what these narrow it to.
public struct LibraryQuery: Codable, Hashable, Sendable {
    public var kind: LibraryKind?
    public var author: Author?
    /// A host's id.
    public var host: String?
    public var repository: String?
    public var words: String

    /// The longest text a filter takes there, in bytes.
    static let maxText = 512

    public init(kind: LibraryKind? = nil, author: Author? = nil, host: String? = nil, repository: String? = nil, words: String = "") {
        self.kind = kind
        self.author = author
        self.host = host
        self.repository = repository
        self.words = words
    }

    /// Whether a filter from the menu applies.
    public var isFiltered: Bool { author != nil || host != nil || repository != nil }

    /// Whether its first page is kept on the phone: the plain lists are.
    public var isKept: Bool { !isFiltered && trimmedWords.isEmpty }

    public var trimmedWords: String { words.trimmingCharacters(in: .whitespacesAndNewlines) }

    /// The query string of one page, after the item at `place`.
    public func parameters(after place: LibraryPlace?, limit: Int) -> [String: String] {
        var items = ["limit": String(limit)]
        if let kind { items["kind"] = kind.rawValue }
        if let author { items["author"] = author.rawValue }
        if let host { items["host"] = host }
        if let repository { items["repository"] = repository }
        var text = String(trimmedWords.prefix(Self.maxText))
        while text.utf8.count > Self.maxText { text.removeLast() }
        if !text.isEmpty { items["q"] = text }
        if let place {
            items["before"] = String(place.at)
            items["before_id"] = place.id
        }
        return items
    }

    /// The name the Library files a checkout's items under, from its
    /// worktree's key, the repository's Git directory.
    public static func repository(gitDirectory: String) -> String? {
        var parts = gitDirectory.split(separator: "/").map(String.init)
        if parts.last == ".git" { parts.removeLast() }
        guard let name = parts.last else { return nil }
        return name.hasSuffix(".git") ? String(name.dropLast(4)) : name
    }
}

extension LibrarySentItem {
    /// Search only eligible computers. Imported items have no pane, and a
    /// restored thread can occupy a different pane with a different title.
    public func chatIndex(in chats: [Home.ChatRow], ownerKnown: Bool) -> Int? {
        if let session, !session.isEmpty {
            let matches = chats.indices.filter { chats[$0].summary?.threadID == session }
            if !matches.isEmpty { return matches.count == 1 ? matches.first : nil }
        }

        // Older computers have no thread ID. Never override a known
        // mismatch with a reused pane number or a similar first prompt.
        let matches = chats.indices.filter { index in
            let row = chats[index]
            if session?.isEmpty == false, row.summary?.threadID != nil { return false }
            if let pane {
                return ScreenLink.pane(row.pane, isNamed: pane) && (ownerKnown || (!chat.isEmpty && row.title == chat))
            }
            guard ownerKnown, !chat.isEmpty else { return false }
            if row.title == chat { return true }
            guard let prompt = row.summary?.firstPrompt, !prompt.isEmpty else { return false }
            let line = chat.split(whereSeparator: \.isWhitespace).joined(separator: " ")
            return prompt == line || (prompt.hasSuffix("…") && prompt.count == 80 && line.hasPrefix(prompt.dropLast()))
        }
        return matches.count == 1 ? matches.first : nil
    }
}
