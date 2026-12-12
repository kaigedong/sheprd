import Foundation
import SheprdRemoteCore

extension Fleet {
    func connectionID(for device: String) -> UUID? {
        machines.first { $0.id == device }?.connectionID
    }
}

/// Token usage summaries read from each computer, kept per computer, range,
/// and machine so a range picked again shows at once and the Usage screen
/// keeps what it read while it reads again.
@MainActor
@Observable
final class UsageSummaryStore {
    static let shared = UsageSummaryStore()

    struct Key: Hashable {
        var device: String
        var range: UsageSummary.Range
        /// One machine's host id, nil for all of them.
        var host: String?
    }

    struct Entry {
        var summary: UsageSummary?
        fileprivate var failure: String?
        var error: String? { loading ? nil : failure }
        fileprivate var request: Task<UsageSummary?, Error>?
        fileprivate var connection: UUID?
        var loading: Bool { request != nil }
        /// When the last read of it finished, successful or not.
        var readAt: Date?
    }

    /// How long a summary read stays current before the screen reads it
    /// again on its own.
    static let freshFor: TimeInterval = 60

    /// Whether `key` needs reading: never read, failed, or read more than
    /// `freshFor` ago.
    private func needsRead(_ key: Key, at now: Date = .now) -> Bool {
        guard let entry = entries[key] else { return true }
        guard entry.summary != nil, entry.failure == nil, let readAt = entry.readAt else { return true }
        return now.timeIntervalSince(readAt) >= Self.freshFor
    }

    private(set) var entries: [Key: Entry] = [:]
    /// Computers whose Sheprd has no usage summary yet (they answer 404).
    private(set) var tooOld: Set<String> = []
    /// Each computer's machines, from its last summary of all of them, so
    /// the machine picker keeps them while one is picked.
    private(set) var machines: [String: [UsageMachine]] = [:]

    func load(_ key: Key, model: AppModel, force: Bool = true) async {
        let connection = model.fleet.connectionID(for: key.device)
        await load(key, connection: connection, force: force) {
            let offsetMinutes = TimeZone.current.secondsFromGMT() / 60
            if DemoFleet.owns(key.device) {
                return DemoData.usageSummary(
                    of: key.device, range: key.range, host: key.host, offsetMinutes: offsetMinutes
                )
            }
            return try await model.fleet.call(key.device) { client, token in
                try await client.usageSummary(key.range, offsetMinutes: offsetMinutes, host: key.host, bearer: token)
            }
        }
    }

    /// A reconnect can arrive before the old session challenge finishes.
    /// Replace that read immediately and ignore its eventual result.
    func load(
        _ key: Key, connection: UUID?, force: Bool,
        read: @escaping @MainActor () async throws -> UsageSummary?
    ) async {
        guard !Task.isCancelled else { return }
        var entry = entries[key] ?? Entry()
        if let pending = entry.request {
            guard pending.isCancelled || entry.connection != connection else { return }
            pending.cancel()
        } else if !force, !needsRead(key) {
            return
        }

        let request = Task { try await read() }
        entry.connection = connection
        entry.request = request
        entries[key] = entry
        let result = await withTaskCancellationHandler {
            await request.result
        } onCancel: {
            request.cancel()
        }
        guard entries[key]?.request == request else { return }
        entry.request = nil
        defer { entries[key] = entry }
        guard !request.isCancelled else { return }
        do {
            entry.summary = try result.get()
            entry.failure = nil
            tooOld.remove(key.device)
            if key.host == nil, let summary = entry.summary {
                machines[key.device] = summary.machines
            }
        } catch RemoteError.status(404, _) {
            entry.failure = nil
            tooOld.insert(key.device)
        } catch is CancellationError {
            return
        } catch let error as URLError where error.code == .cancelled {
            return
        } catch {
            entry.failure = error.localizedDescription
        }
        entry.readAt = .now
    }

    // MARK: All computers

    /// The all-computers summary of `range` over `devices`, from what was
    /// read so far: each computer's own machines, each machine once.
    func combined(_ range: UsageSummary.Range, devices: [String]) -> UsageCombine.Combined {
        let wholes = wholeSummaries(range, devices: devices)
        return UsageCombine.combine(
            UsageCombine.plan(wholes),
            wholes: Dictionary(wholes.map { ($0.device, $0.summary) }, uniquingKeysWith: { first, _ in first })
        ) { device, host in
            self.entries[Key(device: device, range: range, host: host)]?.summary
        }
    }

    /// The computer that counts machine `host` in `range`, nil until the
    /// computers' summaries of `range` that list it are read.
    func owner(of host: String, range: UsageSummary.Range, devices: [String]) -> String? {
        UsageCombine.owners(wholeSummaries(range, devices: devices))[host]
    }

    /// Every machine of `devices`, each once, for the machine picker.
    func allMachines(of devices: [String]) -> [UsageMachine] {
        var seen = Set<String>()
        return devices.flatMap { machines[$0] ?? [] }.filter { seen.insert($0.id).inserted }
    }

    /// Whether any read the all-computers view waits on is under way.
    func combinedLoading(_ range: UsageSummary.Range, devices: [String]) -> Bool {
        entries.contains { $0.key.range == range && devices.contains($0.key.device) && $0.value.loading }
    }

    /// Whether every one of `online` has answered for `range`, read or not.
    func combinedSettled(_ range: UsageSummary.Range, online: [String]) -> Bool {
        online.allSatisfy { entries[Key(device: $0, range: range, host: nil)]?.readAt != nil }
    }

    /// Reads what the all-computers view of `range` needs: each online
    /// computer's whole summary, then, with `parts`, the machines an online
    /// computer must add alone. Owners are chosen over every computer of
    /// `devices` read so far, as `combined` chooses them. `force` reads
    /// even what is still fresh.
    func loadCombined(
        _ range: UsageSummary.Range,
        devices: [String],
        online: [String],
        parts: Bool,
        model: AppModel,
        force: Bool
    ) async {
        let wholes = online.map { Key(device: $0, range: range, host: nil) }
        await loadAll(wholes, model: model, force: force)
        guard parts else { return }
        let hostKeys = UsageCombine.plan(wholeSummaries(range, devices: devices)).parts.flatMap { device, part -> [Key] in
            guard online.contains(device), case .hosts(let hosts) = part else { return [] }
            return hosts.map { Key(device: device, range: range, host: $0) }
        }
        await loadAll(hostKeys, model: model, force: force)
    }

    private func loadAll(_ keys: [Key], model: AppModel, force: Bool) async {
        await withTaskGroup(of: Void.self) { group in
            for key in keys {
                group.addTask { await self.load(key, model: model, force: force) }
            }
        }
    }

    private func wholeSummaries(_ range: UsageSummary.Range, devices: [String]) -> [(device: String, summary: UsageSummary)] {
        devices.compactMap { device in
            entries[Key(device: device, range: range, host: nil)]?.summary.map { (device, $0) }
        }
    }
}
