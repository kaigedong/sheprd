import SheprdRemoteCore
import UIKit

/// The You and cost share cards.
@MainActor
enum ShareCards {
    static let you = ShareCardStore<YouCardDesign>()
    static let cost = ShareCardStore<CostCardDesign>()
}

/// A card the computer cannot draw as things stand, with what to do.
struct CardUnavailable: Error {
    let reason: String
}

/// Share cards drawn by the computers, per source and design, each with the
/// summary JSON it drew, so the design picker shows a card read a moment
/// ago at once and never one of other numbers. Bounded: the oldest cards go
/// once it holds more than `limit`.
@MainActor
@Observable
final class ShareCardStore<Design: ShareCardDesign> {
    struct Key: Hashable {
        /// Who draws it and of what: a computer, or all of them, and the range.
        var source: String
        var design: Design
    }

    /// Reads a card in a design: the PNG and the design it was drawn in.
    typealias Fetch = @MainActor (_ design: Design) async throws -> (png: Data, drawn: Design)

    /// How long a computer seen drawing only Classic is believed to.
    static var classicFor: TimeInterval { 5 * 60 }
    /// The most cards kept.
    static var limit: Int { 12 }

    private(set) var phases: [Key: CardPreviewPhase] = [:]
    /// The summary JSON each ready card drew.
    private var drawnFrom: [Key: Data] = [:]
    /// Sources whose computer drew Classic when asked for another design,
    /// so it predates the designs, with when that was seen. Rechecked after
    /// `classicFor`, in case Sheprd was updated there meanwhile.
    private var classicOnly: [String: Date] = [:]
    private var readAt: [Key: Date] = [:]

    /// Where `key`'s card of `body` stands; a card of other numbers is not it.
    func phase(_ key: Key, body: Data?) -> CardPreviewPhase {
        if drawsOnlyClassic(key) {
            return .unavailable("Update Sheprd on this computer to share the \(key.design.title) card.")
        }
        guard let phase = phases[key] else { return .loading }
        if phase.image != nil, body == nil || drawnFrom[key] != body { return .loading }
        return phase
    }

    /// Whether `key` is being read.
    func isLoading(_ key: Key) -> Bool {
        if case .loading? = phases[key] { return true }
        return false
    }

    /// Whether the computer is known to draw Classic whatever is asked, so
    /// `key` would come back as the wrong card.
    private func drawsOnlyClassic(_ key: Key) -> Bool {
        guard key.design != .classic, let at = classicOnly[key.source] else { return false }
        return Date.now.timeIntervalSince(at) < Self.classicFor
    }

    /// Reads `key`'s card of `body`, the summary JSON `fetch` posts, unless
    /// it is being read or is read.
    func load(_ key: Key, body: Data, fetch: Fetch) async {
        if drawsOnlyClassic(key) || isLoading(key) { return }
        if phases[key]?.image != nil, drawnFrom[key] == body { return }
        phases[key] = .loading
        do {
            let (data, drawn) = try await fetch(key.design)
            // An older computer draws Classic for every design; showing that
            // under another design's name would share the wrong card.
            guard drawn == key.design else {
                classicOnly[key.source] = .now
                phases[key] = nil
                return
            }
            if key.design != .classic { classicOnly[key.source] = nil }
            guard let image = await Self.decode(data) else {
                phases[key] = .failed("The card could not be read.")
                return
            }
            phases[key] = .ready(image)
            drawnFrom[key] = body
            readAt[key] = .now
            trim()
        } catch let unavailable as CardUnavailable {
            phases[key] = .unavailable(unavailable.reason)
        } catch is CancellationError {
            phases[key] = nil
        } catch let error as URLError where error.code == .cancelled {
            phases[key] = nil
        } catch {
            phases[key] = .failed("Could not make the card: \(error.localizedDescription)")
        }
    }

    private func trim() {
        guard readAt.count > Self.limit else { return }
        for (key, _) in readAt.sorted(by: { $0.value < $1.value }).prefix(readAt.count - Self.limit) {
            readAt[key] = nil
            drawnFrom[key] = nil
            phases[key] = nil
        }
    }

    /// Decodes the PNG off the main thread, ready to draw.
    private static func decode(_ data: Data) async -> UIImage? {
        await Task.detached(priority: .userInitiated) {
            UIImage(data: data)?.preparingForDisplay()
        }.value
    }
}
