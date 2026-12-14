import Foundation
import Observation
import SheprdGitHub
import SheprdRemoteCore

/// Low-frequency, value-deduplicated signals derived from `Fleet.machines`.
///
/// SwiftUI views mounted at the root or in toolbars (`RootView` badge,
/// `ConnectionToast`, `AgentFilterMenu`, `GitHubIssueRefresh`) read from
/// `FleetSignals` instead of `Fleet.machines`. Because each property is only
/// written when its value actually changes, routine 0.3 s agent status and
/// load reports never trigger SwiftUI ViewGraph invalidations or UIKit trait
/// cascades while scrolling.
@MainActor
@Observable
final class FleetSignals {
    struct MachineConnection: Equatable {
        let id: String
        let computer: Computer
        let presentedStatus: LinkStatus
        let status: LinkStatus
        var isOnline: Bool { if case .online = status { true } else { false } }
        /// A fresh `home` says the computer's Sheprd is too old for this app.
        let needsUpdate: Bool
        /// Set only when offline, so online heartbeat timestamps never invalidate.
        let offlineSince: Date?

        static func == (lhs: MachineConnection, rhs: MachineConnection) -> Bool {
            lhs.id == rhs.id
                && lhs.computer.name == rhs.computer.name
                && lhs.presentedStatus == rhs.presentedStatus
                && lhs.status == rhs.status
                && lhs.needsUpdate == rhs.needsUpdate
                && lhs.offlineSince == rhs.offlineSince
        }
    }

    struct FilterWorkspace: Equatable {
        let device: String
        let id: String
        let label: String
        let branch: String?
        let repositoryName: String
        let runsAgent: Bool
    }

    private(set) var recapItems: [MorningRecap.Item] = []
    private(set) var waiting = 0
    private(set) var connections: [MachineConnection] = []
    /// The GitHub accounts each computer offers (`github_hosts`), for the
    /// avatar, which changes without the links changing.
    private(set) var gitHubAccounts: [[Home.GitHubAccount]] = []
    /// The commits waiting for this phone's signature, by computer.
    private(set) var signatures: [String: [String]] = [:]
    private(set) var gitHubRepositories: [String] = []
    private(set) var filterWorkspaces: [FilterWorkspace] = []

    func update(from machines: [Fleet.Machine]) {
        let nextWaiting = machines.reduce(0) { $0 + ($1.home?.waiting ?? 0) }
        if waiting != nextWaiting { waiting = nextWaiting }

        let nextConnections: [MachineConnection] = machines.map { machine in
            let presented = machine.presentedStatus
            let offlineSince: Date? = if case .offline = presented { machine.updated } else { nil }
            return MachineConnection(
                id: machine.id,
                computer: machine.computer,
                presentedStatus: presented,
                status: machine.status,
                needsUpdate: machine.needsUpdate,
                offlineSince: offlineSince
            )
        }
        if connections != nextConnections { connections = nextConnections }
        let nextAccounts = machines.map { $0.home?.githubHosts ?? [] }
        if gitHubAccounts != nextAccounts { gitHubAccounts = nextAccounts }
        let nextSignatures = machines.reduce(into: [String: [String]]()) { all, machine in
            if let waiting = machine.home?.signatures, !waiting.isEmpty { all[machine.id] = waiting }
        }
        if signatures != nextSignatures { signatures = nextSignatures }

        var badges: [MorningRecap.Item] = []
        var repoSet = Set<String>()
        var nextWorkspaces: [FilterWorkspace] = []
        for machine in machines {
            for ws in machine.home?.workspaces ?? [] {
                if !machine.stale, case .online = machine.status, let badge = ws.pullRequest,
                   let item = MorningRecap.Item(badge, desktopSeen: machine.home?.recapSeen) {
                    badges.append(item)
                }
                if let gh = ws.github, GitHubHost(gh.host)?.name == "github.com" {
                    repoSet.insert("\(gh.owner)/\(gh.repo)".lowercased())
                }
                nextWorkspaces.append(FilterWorkspace(
                    device: machine.id,
                    id: ws.id,
                    label: ws.label,
                    branch: ws.branch,
                    repositoryName: ws.repositoryName,
                    runsAgent: !ws.chats.isEmpty || ws.terminals.contains { $0.agent != nil }
                ))
            }
        }
        let nextRepos = repoSet.sorted()
        if gitHubRepositories != nextRepos { gitHubRepositories = nextRepos }
        if recapItems != badges { recapItems = badges }
        if filterWorkspaces != nextWorkspaces { filterWorkspaces = nextWorkspaces }
    }
}
