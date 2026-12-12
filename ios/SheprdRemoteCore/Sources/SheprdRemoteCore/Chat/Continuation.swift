import Foundation

/// Response actions belong to the summary that closed the turn. Steers can
/// add another user message while the same turn is still active.
public struct ResponsePoint: Identifiable, Equatable, Sendable {
    public let id: EntryId
    public let ended: UInt64

    public static func points(_ entries: [Entry]) -> [EntryId: Self] {
        var result: [EntryId: Self] = [:]
        var point: Self?
        for entry in entries.reversed() {
            switch entry.kind {
            case let .turn(summary):
                point = summary.end == .done ? summary.endedMs.map { Self(id: entry.id, ended: $0) } : nil
                result[entry.id] = point
            case .agent: result[entry.id] = point
            default: break
            }
        }
        return result
    }
}
