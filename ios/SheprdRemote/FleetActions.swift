import Foundation
import SheprdRemoteCore

private struct ReadFailures: LocalizedError {
    let messages: [String]
    var errorDescription: String? { messages.joined(separator: "\n") }
}

/// What the phone asks a computer to do to its chats, tabs, and
/// workspaces, each one call to the daemon at the address its link uses.
extension Fleet {
    /// Waits briefly while `device`'s link is still connecting, so an answer
    /// tapped right after opening from a notification lands once the link is up.
    func waitWhileConnecting(_ device: String, timeout: Duration = .seconds(10)) async {
        let deadline = ContinuousClock.now + timeout
        while status(of: device) == .connecting, ContinuousClock.now < deadline {
            try? await Task.sleep(for: .milliseconds(50))
            if Task.isCancelled { return }
        }
    }

    /// Closes the pane a chat runs in, which stops its agent in Sheprd.
    func closeChatPane(_ key: PaneKey) async throws {
        let pane = key.pane
        _ = try await call(key.device) { client, token in
            try await client.termAction(.closePane, pane: pane, bearer: token)
        }
    }

    /// Stars or unstars the agent in `key`'s pane on its computer, which
    /// every device then lists first. Updates optimistically, serializes
    /// writes per pane so rapid reversals coalesce in order, and reverts if
    /// the latest request fails.
    func setFavorite(_ favorite: Bool, for key: PaneKey) async throws {
        if demo {
            updateDemo { DemoFleet.setFavorite(favorite, for: key, in: &$0) }
            return
        }
        let (token, shouldStart) = pendingFavorites.begin(key, favorite: favorite)
        // Earlier taps for this pane were superseded by the newer choice.
        resumeFavoriteWaiters(for: key, result: .success(()))
        try await withCheckedThrowingContinuation { continuation in
            favoriteWaiters[key, default: []].append((token, continuation))
            if shouldStart {
                Task { await runFavoriteLoop(for: key) }
            }
        }
    }

    private func runFavoriteLoop(for key: PaneKey) async {
        let pane = key.pane
        while let next = pendingFavorites.takeNext(for: key) {
            do {
                try await call(key.device) { client, bearer in
                    try await client.setFavorite(next.favorite, pane: pane, bearer: bearer)
                }
                let current = machines.first { $0.id == key.device }?.home.flatMap { Self.favoriteState(for: pane, in: $0) }
                let keepGoing = pendingFavorites.complete(key, token: next.token, matchesServer: current == next.favorite)
                if !keepGoing {
                    resumeFavoriteWaiters(for: key, upTo: next.token, result: .success(()))
                    return
                }
            } catch {
                let keepGoing = pendingFavorites.fail(key, token: next.token)
                if !keepGoing {
                    resumeFavoriteWaiters(for: key, upTo: next.token, result: .failure(error))
                    return
                }
            }
        }
        resumeFavoriteWaiters(for: key, result: .success(()))
    }

    private func resumeFavoriteWaiters(for key: PaneKey, upTo token: UInt64? = nil, result: Result<Void, Error>) {
        guard let waiters = favoriteWaiters[key] else { return }
        var remaining: [(UInt64, CheckedContinuation<Void, Error>)] = []
        for (waiterToken, continuation) in waiters {
            if let token, waiterToken > token {
                remaining.append((waiterToken, continuation))
            } else {
                continuation.resume(with: result)
            }
        }
        favoriteWaiters[key] = remaining.isEmpty ? nil : remaining
    }

    func forgetFavorites(for device: String) {
        pendingFavorites.forget { $0.device == device }
        for key in Array(favoriteWaiters.keys) where key.device == device {
            resumeFavoriteWaiters(for: key, result: .success(()))
        }
    }

    /// Drops pending favorite overrides for `device` once the latest write is
    /// confirmed and `home` reflects it, or once `home` no longer lists the pane.
    func settleFavorites(for device: String, home: Home) {
        pendingFavorites.settle(where: { $0.device == device }) { key in
            Self.favoriteState(for: key.pane, in: home)
        }
    }

    private static func favoriteState(for pane: String, in home: Home) -> Bool? {
        for workspace in home.workspaces {
            if let chat = workspace.chats.first(where: { $0.pane == pane }) {
                return chat.favorite == true
            }
            if let terminal = workspace.terminals.first(where: { $0.agent?.pane == pane }) {
                return terminal.agent?.favorite == true
            }
        }
        return nil
    }

    /// Marks `keys` read or unread, one request per computer.
    func setRead(_ read: Bool, for keys: [PaneKey]) async throws {
        var failures: [String] = []
        for (device, keys) in Dictionary(grouping: keys, by: \.device) {
            let panes = keys.map(\.pane)
            do {
                try await call(device) { client, token in
                    try await client.setRead(read, panes: panes, bearer: token)
                }
            } catch {
                let computer = machines.first { $0.id == device }?.computer.name ?? device
                failures.append("\(computer) — \(error.localizedDescription)")
            }
        }
        if !failures.isEmpty { throw ReadFailures(messages: failures) }
    }

    /// Asks for a chat's row summary; every phone's list shows it when the
    /// computer has it.
    func summarize(_ key: PaneKey) async throws {
        let pane = key.pane
        try await call(key.device) { client, token in
            try await client.summarize(pane: pane, bearer: token)
        }
    }

    /// The relay a new share of `key`'s chat would use, and its shares.
    func shareOverview(_ key: PaneKey, relay: String?) async throws -> SessionShare.Overview {
        let pane = key.pane
        return try await call(key.device) { client, token in
            try await client.shareOverview(pane: pane, relay: relay, bearer: token)
        }
    }

    /// What a guest of `key`'s chat would see under `choice`.
    func sharePreview(_ key: PaneKey, choice: SessionShare.Choice) async throws -> SessionShare.Preview {
        let pane = key.pane
        return try await call(key.device) { client, token in
            try await client.sharePreview(pane: pane, choice: choice, bearer: token)
        }
    }

    /// Shares `key`'s chat read-only from its own computer.
    func createShare(_ key: PaneKey, choice: SessionShare.Choice) async throws -> SessionShare.Created {
        let pane = key.pane
        return try await call(key.device) { client, token in
            try await client.createShare(pane: pane, choice: choice, bearer: token)
        }
    }

    /// Ends one of `device`'s shares.
    func stopShare(_ share: UUID, on device: String) async throws {
        try await call(device) { client, token in
            try await client.stopShare(share, bearer: token)
        }
    }

    /// Shows a chat in front in Sheprd on its own computer.
    func showOnComputer(_ key: PaneKey, automatic: Bool) async throws {
        let pane = key.pane
        try await call(key.device) { client, token in
            try await client.showChat(pane: pane, automatic: automatic, bearer: token)
        }
    }

    /// A short title for a chat from its agent in a separate session.
    func suggestTitle(_ key: PaneKey) async throws -> String {
        let pane = key.pane
        return try await call(key.device) { client, token in
            try await client.suggestTitle(pane: pane, bearer: token)
        }
    }

    /// Closes the terminal tab a pane is in, with every pane in it.
    func closeTab(_ key: PaneKey) async throws {
        let pane = key.pane
        _ = try await call(key.device) { client, token in
            try await client.termAction(.closeTab, pane: pane, bearer: token)
        }
    }

    /// Names a chat or the terminal tab a pane is in; the next `home` from
    /// the computer carries the name to every list.
    func rename(_ key: PaneKey, to label: String) async throws {
        let pane = key.pane
        try await call(key.device) { client, token in
            try await client.rename(label, pane: pane, bearer: token)
        }
    }

    /// Names a workspace; the next `home` from the computer carries the
    /// name to every list.
    func renameWorkspace(_ key: WorkspaceKey, to label: String) async throws {
        let workspace = key.workspace
        try await call(key.device) { client, token in
            try await client.renameWorkspace(workspace, to: label, bearer: token)
        }
    }

    /// Closes a workspace; the next `home` drops it from every list.
    func closeWorkspace(_ key: WorkspaceKey) async throws {
        let workspace = key.workspace
        try await call(key.device) { client, token in
            try await client.closeWorkspace(workspace, bearer: token)
        }
    }

    /// Deletes a workspace's linked worktree and closes the workspace;
    /// `discard` loses its uncommitted changes, as the person confirmed.
    func removeWorktree(_ key: WorkspaceKey, discard: Bool) async throws {
        let workspace = key.workspace
        try await call(key.device) { client, token in
            try await client.removeWorktree(workspace, discard: discard, bearer: token)
        }
    }
}

extension Fleet {
    func saveLabels(_ labels: AgentLabelDraft) async throws {
        guard let edit = labels.edit else { return }
        if demo {
            updateDemo { machines in
                if let i = machines.firstIndex(where: { $0.id == labels.key.device }), var home = machines[i].home {
                    labels.apply(to: &home)
                    machines[i].home = home
                }
            }
            return
        }
        do {
            try await call(labels.key.device) { client, bearer in
                try await client.saveLabels(edit, bearer: bearer)
            }
        } catch RemoteError.status(404, _) {
            throw RemoteError.status(404, String(localized: "Update Sheprd on this computer to edit labels."))
        }
    }
}
