import Foundation
import SheprdRemoteCore
import Synchronization

/// Bearer tokens per paired computer, kept until shortly before they
/// expire. Callers that ask the same way at once share one signing round;
/// a link that already found an address never waits behind a walk over
/// the others, which can take ten seconds for each one that does not
/// answer.
actor Sessions {
    // The relay limits connections across all URLSessions. Foreground
    // calls, diagnostics and work triggered by coming online share a pool.
    // Fleet replaces it synchronously with the link status on the main actor.
    private let live = Mutex<[String: RemoteClient]>([:])

    nonisolated func connected(_ computer: Computer, at origin: String) {
        let client = RemoteClient(origin: origin, fingerprint: computer.fingerprint)
        live.withLock { $0[computer.device] = client }
    }

    nonisolated func disconnected(_ device: String) {
        live.withLock { $0[device] = nil }
    }

    nonisolated func liveClient(for device: String) -> RemoteClient? {
        live.withLock { $0[device] }
    }

    private typealias Minted = (client: RemoteClient, token: String, expires: Date)
    // Keep the credential, never the signing connection. A cached session
    // must not hold a relay slot or direct calls to a previous proxy.
    private var cached: [String: (fingerprint: Fingerprint, token: String, expires: Date)] = [:]
    /// Signing rounds under way, by computer and the addresses they try.
    private var pending: [String: Task<Minted, Error>] = [:]
    /// The address each computer last signed at, tried first next time.
    private var reached: [String: String] = [:]

    /// A token from the first of the computer's addresses that answers,
    /// trying the last one that did first, then `fallback`: its relay
    /// proxy's, for a computer the phone may reach only through a relay.
    func session(for computer: Computer, fallback: [String] = []) async throws -> (client: RemoteClient, token: String) {
        if let client = liveClient(for: computer.device), client.fingerprint == computer.fingerprint {
            let token = try await token(for: computer, at: client.origin)
            guard liveClient(for: computer.device) === client else { throw URLError(.networkConnectionLost) }
            return (client, token)
        }
        let origins = computer.sessionOrigins(last: reached[computer.device], fallback: fallback)
        if let token = freshToken(for: computer), let last = reached[computer.device], origins.contains(last) {
            return (RemoteClient(origin: last, fingerprint: computer.fingerprint), token)
        }
        let minted = try await mint(computer, at: origins, round: computer.device)
        return (minted.client, minted.token)
    }

    /// A token from `origin` alone, for a link that already raced the
    /// addresses; reuses a fresh one from any address.
    func token(for computer: Computer, at origin: String) async throws -> String {
        if let token = freshToken(for: computer) { return token }
        return try await mint(computer, at: [origin], round: "\(computer.device) \(origin)").token
    }

    func forget(_ computer: Computer) {
        cached[computer.device] = nil
    }

    private func freshToken(for computer: Computer) -> String? {
        guard let hit = cached[computer.device], hit.fingerprint == computer.fingerprint,
              hit.expires > Date().addingTimeInterval(60) else { return nil }
        return hit.token
    }

    private func mint(_ computer: Computer, at origins: [String], round: String) async throws -> Minted {
        if let running = pending[round] {
            return try await running.value
        }
        let task = Task { try await sign(computer, at: origins) }
        pending[round] = task
        defer { pending[round] = nil }
        let minted = try await task.value
        cached[computer.device] = (computer.fingerprint, minted.token, minted.expires)
        reached[computer.device] = minted.client.origin
        return minted
    }

    private func sign(_ computer: Computer, at origins: [String]) async throws -> Minted {
        let key = try DeviceKey(kind: computer.keyKind, data: computer.keyData)
        var lastError: Error = RemoteError.unreachable
        for origin in origins {
            let client: RemoteClient
            if let current = liveClient(for: computer.device), current.origin == origin, current.fingerprint == computer.fingerprint {
                client = current
            } else {
                client = RemoteClient(origin: origin, fingerprint: computer.fingerprint)
            }
            do {
                let session = try await client.startSession(device: computer.device, key: key)
                return (client, session.token, Date(timeIntervalSince1970: Double(session.expiresMs) / 1000))
            } catch LinkError.unauthorized {
                throw LinkError.unauthorized
            } catch {
                lastError = error
            }
        }
        throw lastError
    }
}
