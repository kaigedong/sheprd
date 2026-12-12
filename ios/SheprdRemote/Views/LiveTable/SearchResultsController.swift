import Observation
import SheprdGitHub
import SheprdRemoteCore
import SwiftUI
import UIKit

private final class TitledSearchDataSource: UITableViewDiffableDataSource<String, String> {
    var titleForSection: (Int) -> String? = { _ in nil }

    override func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        titleForSection(section)
    }
}

/// UIKit table controller for `SearchResults`: shows matching workspaces,
/// chats, message hits, and terminals across every computer without SwiftUI
/// list overhead or live-churn jank, then, with `includesGitHub`, the pull
/// requests and issues the GitHub tab has read, in its own rows.
@MainActor
final class SearchResultsController: UIViewController, UITableViewDelegate {
    struct GitHubActions {
        var openPullRequest: (PullRequestRoute) -> Void = { _ in }
        var openIssue: (IssueRoute) -> Void = { _ in }
    }

    struct Actions {
        var gitHub = GitHubActions()
        var openWorkspace: (WorkspaceKey) -> Void = { _ in }
        var openRoute: (Route) -> Void = { _ in }
        var openLibrary: (LibraryOpening) -> Void = { _ in }
    }

    enum RowKind {
        case workspace(WorkspaceRowData)
        case chat(HomeRowContent)
        case message(MessageHit, query: String)
        case terminal(title: String, route: Route)
        case pullRequest(PullRequestRowData)
        case issue(IssueRowData)
        case library(LibraryEntry)
        /// Everything the Library finds for the query.
        case wholeLibrary(query: String)
        /// Nothing running matched: an agent can look for it.
        case askAgent(query: String)
    }

    /// The most pull requests, and issues, a search lists.
    static let gitHubLimit = 25

    private struct SectionModel: Equatable {
        let id: String
        let title: String
        let rows: [String]
    }

    var actions = Actions()
    var includesGitHub = false
    let model: AppModel
    var onEmptyChanged: ((Bool) -> Void)?

    let table = UITableView(frame: .zero, style: .insetGrouped)
    private let follower = ModelFollower()
    private var dataSource: TitledSearchDataSource?
    private var query = ""
    private var messages: [MessageHit] = []
    private var searching = false
    private var searchTask: Task<Void, Never>?
    private var messageSearchDone = false
    private var library: [LibraryEntry] = []
    private var librarySearch: Task<Void, Never>?
    private var librarySearchDone = false

    private var sections: [SectionModel] = []
    private var rowsByID: [String: RowKind] = [:]
    private var unseparated: Set<String> = []
    private var wsStyle: WorkspacesStyle?
    private var homeStyle: HomeRowStyle?
    private var gitStyle: GitHubRowStyle?
    private var lastEmpty: Bool?

    private static let messageCellID = "SearchMessage"
    private static let terminalCellID = "SearchTerminal"
    private static let libraryCellID = "SearchLibrary"
    private static let askAgentCellID = "SearchAskAgent"
    /// Items listed here; the Library itself has the rest.
    private static let libraryShown = 5

    init(model: AppModel) {
        self.model = model
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func loadView() {
        let root = UIView()
        root.addSubview(table)
        view = root
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        table.delegate = self
        table.separatorStyle = .none
        table.keyboardDismissMode = .onDrag
        table.register(WorkspaceRowCell.self, forCellReuseIdentifier: WorkspaceRowCell.reuseID)
        table.register(HomeRowCell.self, forCellReuseIdentifier: HomeRowCell.reuseID)
        table.register(UITableViewCell.self, forCellReuseIdentifier: Self.messageCellID)
        table.register(UITableViewCell.self, forCellReuseIdentifier: Self.terminalCellID)
        table.register(PullRequestRowCell.self, forCellReuseIdentifier: PullRequestRowCell.reuseID)
        table.register(IssueRowCell.self, forCellReuseIdentifier: IssueRowCell.reuseID)
        table.register(UITableViewCell.self, forCellReuseIdentifier: Self.libraryCellID)
        table.register(UITableViewCell.self, forCellReuseIdentifier: Self.askAgentCellID)

        let source = TitledSearchDataSource(tableView: table) { [unowned self] table, indexPath, id in
            makeCell(table, indexPath, id)
        }
        source.titleForSection = { [weak self] section in
            guard let self, sections.indices.contains(section) else { return nil }
            return sections[section].title
        }
        source.defaultRowAnimation = .fade
        dataSource = source

        follower.follow(table)
        follower.read = { [weak self] in self?.readModel() }

        registerForTraitChanges([
            UITraitPreferredContentSizeCategory.self, UITraitUserInterfaceStyle.self, UITraitDisplayScale.self,
        ]) { (controller: SearchResultsController, _) in
            controller.wsStyle = nil
            controller.homeStyle = nil
            controller.gitStyle = nil
            controller.reloadAll()
        }
        NotificationCenter.default.addObserver(
            self, selector: #selector(differentiateWithoutColorChanged),
            name: UIAccessibility.differentiateWithoutColorDidChangeNotification, object: nil
        )
    }

    @objc private func differentiateWithoutColorChanged() {
        homeStyle = nil
        reloadAll()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        table.frame = view.bounds
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        claimBars(for: table)
        follower.resume()
        if !query.isEmpty, !messageSearchDone, searchTask == nil {
            startMessageSearch(for: query)
        }
        if !query.isEmpty, !librarySearchDone, librarySearch == nil {
            startLibrarySearch(for: query)
        }
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        follower.pause()
        searchTask?.cancel()
        searchTask = nil
        librarySearch?.cancel()
        librarySearch = nil
    }

    override func didMove(toParent parent: UIViewController?) {
        super.didMove(toParent: parent)
        claimBars(for: table)
    }

    func setQuery(_ next: String) {
        guard next != query else { return }
        query = next
        messages = []
        messageSearchDone = next.isEmpty
        searchTask?.cancel()
        searchTask = nil
        library = []
        librarySearchDone = next.isEmpty
        librarySearch?.cancel()
        librarySearch = nil
        if next.isEmpty {
            searching = false
            follower.changed()
            return
        }
        startMessageSearch(for: next)
        startLibrarySearch(for: next)
    }

    private func startMessageSearch(for q: String) {
        searchTask?.cancel()
        searching = true
        follower.changed()
        let fleet = model.fleet
        searchTask = Task { @MainActor [weak self] in
            let found = await fleet.searchMessages(q)
            guard !Task.isCancelled, let self, self.query == q else { return }
            self.messages = found
            self.searching = false
            self.messageSearchDone = true
            self.searchTask = nil
            self.follower.changed()
        }
    }

    private func startLibrarySearch(for q: String) {
        librarySearch?.cancel()
        let fleet = model.fleet
        librarySearch = Task { @MainActor [weak self] in
            let found = await fleet.searchLibrary(q, limit: Self.libraryShown)
            guard !Task.isCancelled, let self, self.query == q else { return }
            self.library = found
            self.librarySearchDone = true
            self.librarySearch = nil
            self.follower.changed()
        }
    }

    private var workspacesStyle: WorkspacesStyle {
        if let wsStyle { return wsStyle }
        let s = WorkspacesStyle(traits: table.traitCollection)
        wsStyle = s
        return s
    }

    private var chatStyle: HomeRowStyle {
        if let homeStyle { return homeStyle }
        let s = HomeRowStyle(
            traits: table.traitCollection,
            titleLines: RowLines.titleDefault,
            detailLines: RowLines.detailDefault
        )
        homeStyle = s
        return s
    }

    private var gitHubStyle: GitHubRowStyle {
        if let gitStyle { return gitStyle }
        let s = GitHubRowStyle(traits: table.traitCollection)
        gitStyle = s
        return s
    }

    private var rowWidth: CGFloat {
        max(table.bounds.width - table.layoutMargins.left - table.layoutMargins.right, 280)
    }

    private func readModel() {
        guard isViewLoaded else { return }
        let search = ListSearch(query)
        let now = Date.now

        let chats = model.fleet.chatItems.filter { Self.finds(search, [$0.chat.title], in: $0.workspace) }
        let terminals = model.fleet.terminalItems.filter { Self.finds(search, [$0.title, $0.terminal.label], in: $0.workspace) }
        let workspaces = model.fleet.machines.flatMap { machine in
            (machine.home?.workspaces ?? []).filter { Self.finds(search, [], in: $0) }
            .map { (machine: machine, workspace: $0) }
        }

        var nextSections: [SectionModel] = []
        var nextRows: [String: RowKind] = [:]
        var nextUnseparated: Set<String> = []

        if !workspaces.isEmpty {
            var ids: [String] = []
            for (machine, ws) in workspaces {
                let id = "s/ws/\(machine.id)/\(ws.id)"
                let subtitle = [model.displayName(machine.computer), ws.branch].compactMap { $0 }.joined(separator: " · ")
                let badge = GitHubDirect.shared.badge(for: ws)
                let mark: WorkspaceMarkKind = if ws.asking { .blocked } else {
                    switch ws.status {
                    case .blocked: .blocked
                    case .working: .working
                    case .done: .done
                    case .idle: .idle
                    case .unknown, nil: .none
                    }
                }
                let data = WorkspaceRowData(
                    id: id,
                    key: WorkspaceKey(device: machine.id, workspace: ws.id),
                    title: ws.label,
                    monospacedTitle: false,
                    counts: subtitle.isEmpty ? nil : subtitle,
                    mark: mark,
                    uncommitted: false,
                    pullRequest: badge,
                    unopenedCommits: badge == nil ? ws.unopenedCommits : nil,
                    accessibilityLabel: "\(ws.label), \(subtitle)"
                )
                ids.append(id)
                nextRows[id] = .workspace(data)
            }
            if let last = ids.last { nextUnseparated.insert(last) }
            nextSections.append(SectionModel(id: "workspaces", title: "Workspaces", rows: ids))
        }

        if !chats.isEmpty {
            let showsComputer = model.shownComputers.count > 1
            var ids: [String] = []
            for item in chats {
                let row = HomeRow.chat(item)
                let content = HomeRowContent.make(
                    row, grouped: false, showsComputer: showsComputer,
                    pullRequest: GitHubDirect.shared.badge(for: item.workspace), now: now
                )
                let id = "s/chat/\(item.id)"
                ids.append(id)
                nextRows[id] = .chat(content)
            }
            if let last = ids.last { nextUnseparated.insert(last) }
            nextSections.append(SectionModel(id: "chats", title: "Chats", rows: ids))
        }

        if !messages.isEmpty {
            var ids: [String] = []
            for hit in messages {
                let id = "s/msg/\(hit.id)"
                ids.append(id)
                nextRows[id] = .message(hit, query: query)
            }
            if let last = ids.last { nextUnseparated.insert(last) }
            nextSections.append(SectionModel(id: "messages", title: "Messages", rows: ids))
        }

        if !terminals.isEmpty {
            var ids: [String] = []
            for item in terminals {
                if let route = item.route ?? item.terminal.firstPane.map({
                    Route.term(PaneKey(device: item.computer.device, pane: $0.pane), title: item.terminal.label)
                }) {
                    let id = "s/term/\(item.id)"
                    let title = "\(item.terminal.label) · \(item.computer.name) · \(item.workspace.label)"
                    ids.append(id)
                    nextRows[id] = .terminal(title: title, route: route)
                }
            }
            if !ids.isEmpty {
                if let last = ids.last { nextUnseparated.insert(last) }
                nextSections.append(SectionModel(id: "terminals", title: "Terminals", rows: ids))
            }
        }

        if !library.isEmpty {
            var ids: [String] = []
            for entry in library {
                let id = "s/lib/\(entry.id)"
                ids.append(id)
                nextRows[id] = .library(entry)
            }
            let all = "s/lib/all"
            ids.append(all)
            nextRows[all] = .wholeLibrary(query: query)
            nextUnseparated.insert(all)
            nextSections.append(SectionModel(id: "library", title: "Library", rows: ids))
        }

        if includesGitHub, !query.isEmpty {
            appendGitHub(to: &nextSections, rows: &nextRows, unseparated: &nextUnseparated, now: now)
        }

        let searched = !searching && librarySearchDone
        let isEmpty = nextSections.isEmpty && searched
        let agentIDs: Set = ["workspaces", "chats", "terminals"]
        if searched, !isEmpty, !nextSections.contains(where: { agentIDs.contains($0.id) }), model.canAskAgent(toFind: query) {
            let id = "s/ask"
            nextRows[id] = .askAgent(query: query)
            nextUnseparated.insert(id)
            nextSections.append(SectionModel(id: "ask", title: "No Agents Matched", rows: [id]))
        }

        sections = nextSections
        rowsByID = nextRows
        unseparated = nextUnseparated

        if lastEmpty != isEmpty {
            lastEmpty = isEmpty
            onEmptyChanged?(isEmpty)
        }

        guard let dataSource else { return }
        var snapshot = NSDiffableDataSourceSnapshot<String, String>()
        for sec in sections {
            snapshot.appendSections([sec.id])
            snapshot.appendItems(sec.rows, toSection: sec.id)
        }
        snapshot.reconfigureItems(snapshot.itemIdentifiers)
        dataSource.apply(snapshot, animatingDifferences: false)
    }

    /// Whether `search` finds something called one of `names` in
    /// `workspace`, by its name, its workspace's, its branch, or the number
    /// of its pull request.
    private static func finds(_ search: ListSearch, _ names: [String], in workspace: Home.Workspace) -> Bool {
        search.matches(names + [workspace.label, workspace.branch], pullRequest: GitHubDirect.shared.badge(for: workspace)?.number)
    }

    /// The pull requests, then the issues, matching the query among those
    /// the GitHub tab has read, as its own search finds them.
    private func appendGitHub(to sections: inout [SectionModel], rows: inout [String: RowKind], unseparated: inout Set<String>, now: Date) {
        let direct = GitHubDirect.shared
        let computers = model.fleet.computerWorkspaces
        if let lists = direct.lists.lists?.matching(query) {
            var seen = Set<String>()
            let pulls = (lists.reviewRequested + lists.mine).filter { seen.insert($0.id).inserted }.prefix(Self.gitHubLimit)
            let ids = pulls.map { "s/pull/\($0.id)" }
            for (pull, id) in zip(pulls, ids) {
                let places = ComputerWorkspaces.places(of: pull, in: computers)
                rows[id] = .pullRequest(PullRequestRowData.make(id: id, pull: pull, showsAuthor: true, places: places, now: now))
            }
            if let last = ids.last {
                unseparated.insert(last)
                sections.append(SectionModel(id: "pulls", title: "Pull Requests", rows: ids))
            }
        }
        if let lists = direct.issueLists.lists?.matching(query) {
            let issues = lists.items.prefix(Self.gitHubLimit)
            let ids = issues.map { "s/issue/\($0.id)" }
            for (issue, id) in zip(issues, ids) {
                let worktrees = IssueWorktrees(issue)
                rows[id] = .issue(IssueRowData.make(
                    id: id, issue: issue, places: worktrees.workspacePlaces(in: computers),
                    repoComputers: worktrees.repoComputers(in: computers), now: now
                ))
            }
            if let last = ids.last {
                unseparated.insert(last)
                sections.append(SectionModel(id: "issues", title: "Issues", rows: ids))
            }
        }
    }

    private func reloadAll() {
        guard let dataSource else { return }
        var snapshot = dataSource.snapshot()
        snapshot.reloadItems(snapshot.itemIdentifiers)
        dataSource.applySnapshotUsingReloadData(snapshot)
    }

    private func makeCell(_ table: UITableView, _ indexPath: IndexPath, _ id: String) -> UITableViewCell {
        guard let row = rowsByID[id] else {
            return table.dequeueReusableCell(withIdentifier: Self.terminalCellID, for: indexPath)
        }
        switch row {
        case let .workspace(data):
            let cell = table.dequeueReusableCell(withIdentifier: WorkspaceRowCell.reuseID, for: indexPath)
            (cell as? WorkspaceRowCell)?.show(data, style: workspacesStyle, last: unseparated.contains(id))
            return cell
        case let .chat(content):
            let cell = table.dequeueReusableCell(withIdentifier: HomeRowCell.reuseID, for: indexPath)
            (cell as? HomeRowCell)?.show(content, style: chatStyle, last: unseparated.contains(id), now: .now)
            return cell
        case let .message(hit, query):
            let cell = table.dequeueReusableCell(withIdentifier: Self.messageCellID, for: indexPath)
            cell.contentConfiguration = UIHostingConfiguration {
                MessageHitRow(hit: hit, query: query)
            }
            cell.accessoryType = .disclosureIndicator
            return cell
        case let .pullRequest(data):
            let cell = table.dequeueReusableCell(withIdentifier: PullRequestRowCell.reuseID, for: indexPath)
            (cell as? PullRequestRowCell)?.show(data, style: gitHubStyle, last: unseparated.contains(id))
            return cell
        case let .issue(data):
            let cell = table.dequeueReusableCell(withIdentifier: IssueRowCell.reuseID, for: indexPath)
            (cell as? IssueRowCell)?.show(data, style: gitHubStyle, last: unseparated.contains(id))
            return cell
        case let .terminal(title, _):
            let cell = table.dequeueReusableCell(withIdentifier: Self.terminalCellID, for: indexPath)
            var config = cell.defaultContentConfiguration()
            config.text = title
            config.image = UIImage(systemName: "apple.terminal")
            config.textProperties.numberOfLines = 1
            cell.contentConfiguration = config
            cell.accessoryType = .disclosureIndicator
            return cell
        case let .library(entry):
            let cell = table.dequeueReusableCell(withIdentifier: Self.libraryCellID, for: indexPath)
            let opened = Binding<LibraryOpening?>(get: { nil }, set: { [weak self] opening in
                if let opening { self?.actions.openLibrary(opening) }
            })
            cell.contentConfiguration = UIHostingConfiguration {
                LibraryRowButton(entry: entry, among: library, opened: opened).id(entry.id).environment(model)
            }
            cell.accessoryType = .none
            return cell
        case .wholeLibrary:
            let cell = table.dequeueReusableCell(withIdentifier: Self.terminalCellID, for: indexPath)
            var config = cell.defaultContentConfiguration()
            config.text = String(localized: "See All in Library")
            config.image = UIImage(systemName: "photo.on.rectangle.angled")
            cell.contentConfiguration = config
            cell.accessoryType = .disclosureIndicator
            return cell
        case let .askAgent(query):
            let cell = table.dequeueReusableCell(withIdentifier: Self.askAgentCellID, for: indexPath)
            cell.contentConfiguration = UIHostingConfiguration { AskAgentRow(query: query).environment(model) }
            // Its button takes the taps.
            cell.selectionStyle = .none
            return cell
        }
    }

    func tableView(_ tableView: UITableView, heightForRowAt indexPath: IndexPath) -> CGFloat {
        guard let id = dataSource?.itemIdentifier(for: indexPath), let row = rowsByID[id] else {
            return UITableView.automaticDimension
        }
        switch row {
        case let .workspace(data):
            return data.counts == nil ? workspacesStyle.singleRowHeight : workspacesStyle.doubleRowHeight
        case let .chat(content):
            let margins = table.layoutMargins
            let w = max(table.bounds.width - margins.left - margins.right, 280)
            return content.layout(chatStyle, width: w, leading: RowGeometry.inset, trailing: RowGeometry.inset).height
        case .terminal, .wholeLibrary:
            return 44
        case let .pullRequest(data):
            return PullRequestRowCell.height(for: data, width: rowWidth, style: gitHubStyle)
        case let .issue(data):
            return IssueRowCell.height(for: data, width: rowWidth, style: gitHubStyle)
        case .message, .library, .askAgent:
            return UITableView.automaticDimension
        }
    }

    func tableView(_ tableView: UITableView, estimatedHeightForRowAt indexPath: IndexPath) -> CGFloat {
        guard let id = dataSource?.itemIdentifier(for: indexPath), let row = rowsByID[id] else { return 56 }
        switch row {
        case .message: return 74
        case .library: return 88
        case .askAgent: return 66
        default: return self.tableView(tableView, heightForRowAt: indexPath)
        }
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        guard let id = dataSource?.itemIdentifier(for: indexPath), let row = rowsByID[id] else { return }
        switch row {
        case let .workspace(data):
            actions.openWorkspace(data.key)
        case let .chat(content):
            if let route = content.route { actions.openRoute(route) }
        case let .message(hit, _):
            actions.openRoute(.chat(hit.item.key, title: hit.item.chat.title))
        case let .terminal(_, route):
            actions.openRoute(route)
        case let .pullRequest(data):
            actions.gitHub.openPullRequest(PullRequestRoute(data.pull))
        case let .issue(data):
            actions.gitHub.openIssue(IssueRoute(data.issue))
        case let .library(entry):
            actions.openLibrary(LibraryOpening(entry: entry, among: library))
        case let .wholeLibrary(query):
            actions.openRoute(.library(LibraryQuery(words: query)))
        case .askAgent:
            break
        }
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        follower.scrolled()
    }
}
