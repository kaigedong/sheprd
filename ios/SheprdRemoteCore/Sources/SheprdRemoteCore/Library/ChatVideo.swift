import Foundation

/// Direct movies share the same filename rules in Files, chat and the Library.
public enum VideoSource {
    public static func isFile(_ path: String) -> Bool {
        guard let dot = path.lastIndex(of: ".") else { return false }
        return ["mp4", "mov", "m4v", "webm"].contains(path[path.index(after: dot)...].lowercased())
    }

    public static func isStream(_ url: URL) -> Bool {
        guard url.scheme?.lowercased() == "https", url.host()?.isEmpty == false,
              url.user() == nil, url.password() == nil else { return false }
        return isFile(url.lastPathComponent) || url.pathExtension.lowercased() == "m3u8"
    }
}

/// A desktop file card. The path only identifies a Library item. It is
/// never opened as a URL or used to request a file from the host.
public struct ChatVideo: Hashable, Sendable {
    let path: String
    public let name: String

    public init?(_ block: MarkdownBlock) {
        guard case let .paragraph(text) = block, text.first == "[", text.last == ")",
              text.utf8.count <= 8192, let split = text.firstIndex(of: "]"),
              text[split...].hasPrefix("]("), !text.contains("\n") else { return nil }
        var target = text[split...].dropFirst(2).dropLast()
        if target.first == "<", target.last == ">" {
            target = target.dropFirst().dropLast()
        } else if target.contains(where: \.isWhitespace) || target.contains("](") {
            return nil
        }
        guard target.first == "/", !target.hasPrefix("//"), !target.contains("<"), !target.contains(">"),
              let filename = target.split(separator: "/", omittingEmptySubsequences: false).last,
              VideoSource.isFile(String(filename))
        else { return nil }
        path = String(target)
        name = String(filename)
    }

    public func request(pane: String, epoch: UUID, entry: EntryId) -> ChatVideoRequest {
        ChatVideoRequest(pane: pane, epoch: epoch, entry: entry, path: path)
    }
}

public struct ChatVideoRequest: Encodable, Sendable {
    let pane: String
    let epoch: UUID
    let entry: EntryId
    let path: String
}
