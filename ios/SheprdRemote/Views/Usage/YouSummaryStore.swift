import Foundation
import SheprdRemoteCore

/// Whose You summary shows: one computer's, or every computer's added up.
enum YouSource: Hashable {
    case one(String)
    /// These computers, in the order they are listed.
    case all([String])

    /// The computers it reads.
    var devices: [String] {
        switch self {
        case .one(let device): [device]
        case .all(let devices): devices
        }
    }

    /// Whether it is one computer's own summary, not a sum of computers.
    var isOne: Bool {
        if case .one = self { true } else { false }
    }
}

/// You summaries read from each computer, kept per computer, range, and
/// machine so a range picked again shows at once and the You page keeps
/// what it read while it reads again. Every computer's are added up for
/// All computers, each machine counted once (`YouCombine`).
@MainActor
@Observable
final class YouSummaryStore {
    static let shared = YouSummaryStore()

    struct Key: Hashable {
        var device: String
        var range: YouSummary.Range
        /// One machine's host id, nil for all of them.
        var host: String?
    }

    struct Entry {
        var summary: YouSummary?
        var error: String?
        var loading = false
        /// When the last read of it finished, successful or not.
        var readAt: Date?
    }

    /// How long a summary read stays current before the page reads it again
    /// on its own.
    static let freshFor: TimeInterval = 60

    private(set) var entries: [Key: Entry] = [:]
    /// Computers whose Sheprd has no You page yet (they answer 404).
    private(set) var tooOld: Set<String> = []

    /// Whether `key` needs reading: never read, failed, or read more than
    /// `freshFor` ago.
    func needsRead(_ key: Key, at now: Date = .now) -> Bool {
        guard let entry = entries[key] else { return true }
        if entry.loading { return false }
        guard entry.summary != nil, entry.error == nil, let readAt = entry.readAt else { return true }
        return now.timeIntervalSince(readAt) >= Self.freshFor
    }

    /// Reads `key` unless a read of it is already under way. Marks it
    /// loading at once so the page can show progress before any answer.
    func load(_ key: Key, model: AppModel) async {
        guard entries[key]?.loading != true else { return }
        entries[key, default: Entry()].loading = true
        let offsetMinutes = TimeZone.current.secondsFromGMT() / 60
        var entry = entries[key] ?? Entry()
        entry.loading = false
        if DemoFleet.owns(key.device) {
            entry.summary = DemoData.youSummary(of: key.device, range: key.range, host: key.host, offsetMinutes: offsetMinutes)
            entry.error = nil
        } else {
            do {
                entry.summary = try await model.fleet.call(key.device) { client, token in
                    try await client.youSummary(key.range, offsetMinutes: offsetMinutes, host: key.host, bearer: token)
                }
                entry.error = nil
                tooOld.remove(key.device)
            } catch RemoteError.status(404, _) {
                tooOld.insert(key.device)
            } catch is CancellationError {
                // The page moved on; what was read stands.
            } catch let error as URLError where error.code == .cancelled {
                // The same, from the URL session.
            } catch {
                entry.error = error.localizedDescription
            }
        }
        entry.readAt = .now
        entries[key] = entry
    }

    // MARK: One computer or all

    /// The summary `source` shows for `range`, from what was read so far.
    func summary(_ source: YouSource, range: YouSummary.Range) -> YouSummary? {
        switch source {
        case .one(let device): entries[Key(device: device, range: range)]?.summary
        case .all(let devices): combined(range, devices: devices).summary
        }
    }

    /// Whether any read `source` waits on is under way.
    func loading(_ source: YouSource, range: YouSummary.Range) -> Bool {
        let devices = source.devices
        return entries.contains { $0.key.range == range && devices.contains($0.key.device) && $0.value.loading }
    }

    /// Why `source`'s summary could not be read, when none shows.
    func failure(_ source: YouSource, range: YouSummary.Range) -> String? {
        guard summary(source, range: range) == nil else { return nil }
        return source.devices.lazy.compactMap { self.entries[Key(device: $0, range: range)]?.error }.first
    }

    /// Reads what `source` needs of `range` from the `online` computers:
    /// one summary, or each computer's whole one and then the machines a
    /// computer must add alone. `force` reads even what is still fresh.
    func load(_ source: YouSource, range: YouSummary.Range, online: [String], model: AppModel, force: Bool) async {
        let wholes = source.devices.filter(online.contains).map { Key(device: $0, range: range) }
        await loadAll(wholes.filter { force || needsRead($0) }, model: model)
        guard case .all(let devices) = source else { return }
        let hostKeys = YouCombine.plan(wholeSummaries(range, devices: devices)).parts.flatMap { device, part -> [Key] in
            guard online.contains(device), case .hosts(let hosts) = part else { return [] }
            return hosts.map { Key(device: device, range: range, host: $0) }
        }
        await loadAll(hostKeys.filter { force || needsRead($0) }, model: model)
    }

    /// The all-computers summary of `range` over `devices`, from what was
    /// read so far: each computer's own machines, each machine once.
    func combined(_ range: YouSummary.Range, devices: [String]) -> YouCombine.Combined {
        let wholes = wholeSummaries(range, devices: devices)
        return YouCombine.combine(
            YouCombine.plan(wholes),
            wholes: Dictionary(wholes.map { ($0.device, $0.summary) }, uniquingKeysWith: { first, _ in first })
        ) { device, host in
            self.entries[Key(device: device, range: range, host: host)]?.summary
        }
    }

    /// Whether every one of `online` has answered for `range`, read or not.
    func settled(_ range: YouSummary.Range, online: [String]) -> Bool {
        online.allSatisfy { entries[Key(device: $0, range: range)]?.readAt != nil }
    }

    private func loadAll(_ keys: [Key], model: AppModel) async {
        await withTaskGroup(of: Void.self) { group in
            for key in keys {
                group.addTask { await self.load(key, model: model) }
            }
        }
    }

    private func wholeSummaries(_ range: YouSummary.Range, devices: [String]) -> [(device: String, summary: YouSummary)] {
        devices.compactMap { device in
            entries[Key(device: device, range: range)]?.summary.map { (device, $0) }
        }
    }
}
