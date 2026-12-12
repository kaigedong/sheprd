import Foundation
import os
import SheprdRemoteCore

private let log = Logger(subsystem: "so.pen.herdr.remote", category: "relay")

/// The phone's keychain is authoritative. Each pairing receives the whole
/// list, including an empty list when the phone withdraws its last relay.
@MainActor
@Observable
final class PrivateRelays {
    private(set) var stored = PrivateRelayTokens()
    private(set) var storageError: String?
    private var loaded = false
    private var failures: [Pairing: String] = [:]
    var lastError: String? { storageError ?? failures.values.sorted().first }
    var computers: () -> [Computer] = { [] }
    var relayOrigin: (String) -> String? = { _ in nil }

    private struct Pairing: Hashable {
        let fingerprint: Fingerprint
        let device: String

        // Addresses only. Tokens stay in the keychain. A replacement
        // pairing never inherits approval to listen on these relays.
        var extraKey: String { "shareRelays.\(fingerprint.hex).\(device)" }

        init(_ computer: Computer) {
            fingerprint = computer.fingerprint
            device = computer.device
        }
    }

    @ObservationIgnored private var current: Set<Pairing> = []
    @ObservationIgnored private var sending: Set<Pairing> = []
    private static let account = "private-relays"
    private static let owedKey = "privateRelaysShared"
    private let defaults: UserDefaults
    private let read: () throws -> PrivateRelayTokens
    private let write: (PrivateRelayTokens) throws -> Void
    private let send: (Computer, [String], PrivateRelayTokens.Offer) async throws -> Void

    convenience init(sessions: Sessions) {
        self.init(defaults: .standard, read: {
            guard let data = try Keychain.read(Self.account, group: nil) else { return PrivateRelayTokens() }
            return try JSONDecoder().decode(PrivateRelayTokens.self, from: data)
        }, write: {
            try Keychain.write(JSONEncoder().encode($0), account: Self.account, group: nil)
        }, send: { computer, relay, offer in
            let session = try await sessions.session(for: computer, fallback: relay)
            try await session.client.shareRelays(offer, bearer: session.token)
        })
    }

    init(defaults: UserDefaults, read: @escaping () throws -> PrivateRelayTokens,
         write: @escaping (PrivateRelayTokens) throws -> Void,
         send: @escaping (Computer, [String], PrivateRelayTokens.Offer) async throws -> Void) {
        self.defaults = defaults
        self.read = read
        self.write = write
        self.send = send
        try? load()
    }

    private func load() throws {
        guard !loaded else { return }
        do {
            stored = try read()
            loaded = true
            storageError = nil
        } catch {
            storageError = error.localizedDescription
            throw error
        }
    }

    func token(for relay: RelayEndpoint) -> String? { stored.token(for: relay) }

    func set(_ token: String, for relay: RelayEndpoint) throws {
        try load()
        var next = stored
        try next.set(token, for: relay)
        try save(next)
    }

    func remove(_ relay: RelayEndpoint) throws {
        try load()
        var next = stored
        next.remove(relay)
        try save(next)
        for computer in computers() {
            let key = Pairing(computer)
            let extra = additional(key)
            guard extra.contains(relay) else { continue }
            // An empty list is a pending withdrawal until the host replies.
            defaults.set(extra.filter { $0 != relay }.map(\.description), forKey: key.extraKey)
            current.remove(key)
            online(computer)
        }
    }

    func forget(_ computer: Computer) {
        defaults.removeObject(forKey: Pairing(computer).extraKey)
    }

    private func additional(_ key: Pairing) -> [RelayEndpoint] {
        (defaults.stringArray(forKey: key.extraKey) ?? []).compactMap(RelayEndpoint.init)
    }

    private func offer(for key: Pairing) -> PrivateRelayTokens.Offer {
        stored.offer(including: additional(key))
    }

    /// Called only after the person chooses to add this saved relay to
    /// the chat's computer. Other computers keep their existing offers.
    func addForSharing(_ relay: RelayEndpoint, on computer: Computer) async throws {
        try load()
        let key = Pairing(computer)
        guard relay.secure, computers().contains(where: { Pairing($0) == key }) else {
            throw RemoteError.unreachable
        }
        var extra = additional(key)
        if stored.token(for: relay) == nil, !extra.contains(relay) {
            extra.append(relay)
            guard stored.offer(including: extra).relays.contains(relay.description) else {
                throw PrivateRelayTokens.Refusal.full
            }
            defaults.set(extra.map(\.description), forKey: key.extraKey)
        }
        current.remove(key)
        await share(with: computer)
    }

    func failure(for computer: Computer) -> String? { failures[Pairing(computer)] }

    private func save(_ next: PrivateRelayTokens) throws {
        guard next != stored else { return }
        try write(next)
        stored = next
        current.removeAll()
        defaults.set(true, forKey: Self.owedKey)
        Task { await shareAll() }
    }

    func online(_ computer: Computer) {
        Task { await share(with: computer) }
    }

    func shareAll() async {
        let paired = Set(computers().map(Pairing.init))
        current.formIntersection(paired)
        failures = failures.filter { paired.contains($0.key) }
        for computer in computers() {
            await share(with: computer)
        }
    }

    private func share(with computer: Computer) async {
        guard (try? load()) != nil else { return }
        let key = Pairing(computer)
        guard !current.contains(key), sending.insert(key).inserted else { return }
        defer { sending.remove(key) }
        while computers().contains(where: { Pairing($0) == key }) {
            let offer = offer(for: key)
            guard !offer.relays.isEmpty || defaults.bool(forKey: Self.owedKey)
                    || defaults.object(forKey: key.extraKey) != nil else { return }
            do {
                try await send(computer, relayOrigin(computer.device).map { [$0] } ?? [], offer)
            } catch RemoteError.status(404, _), RemoteError.status(405, _) {
                // Older computers do not support phone relay offers.
            } catch {
                if offer != self.offer(for: key) { continue }
                failures[key] = "\(computer.name): \(error.localizedDescription)"
                log.error("could not share private relays with \(computer.name, privacy: .public)")
                return
            }
            // A change during the request is still owed, even on withdrawal.
            guard offer == self.offer(for: key) else { continue }
            let paired = Set(computers().map(Pairing.init))
            guard paired.contains(key) else { return }
            current.insert(key)
            failures[key] = nil
            if additional(key).isEmpty { defaults.removeObject(forKey: key.extraKey) }
            if stored.tokens.isEmpty, paired.isSubset(of: current) {
                defaults.set(false, forKey: Self.owedKey)
            }
            return
        }
    }
}
