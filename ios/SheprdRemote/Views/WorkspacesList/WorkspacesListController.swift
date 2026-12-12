import Observation
import SheprdRemoteCore
import SwiftUI
import UIKit

/// Diffable data source that also supplies the native section index titles
/// when the Workspaces list is long enough to need one.
private final class IndexedWorkspacesDataSource: UITableViewDiffableDataSource<String, String> {
    var indexTitles: () -> [String]? = { nil }
    var sectionForIndex: (Int) -> Int = { $0 }

    override func sectionIndexTitles(for tableView: UITableView) -> [String]? {
        indexTitles()
    }

    override func tableView(_ tableView: UITableView, sectionForSectionIndexTitle title: String, at index: Int) -> Int {
        sectionForIndex(index)
    }
}

/// Workspaces tab's list in UIKit: a `UITableView` backed by `ModelFollower`,
/// pre-rendered bitmaps, cached heights, and manual cell layout.
@MainActor
final class WorkspacesListController: UIViewController, UITableViewDelegate {
    struct Actions {
        var openWorkspace: (WorkspaceKey) -> Void = { _ in }
        var openDetails: (String) -> Void = { _ in }
        var forget: (Computer) -> Void = { _ in }
        var pairAgain: () -> Void = {}
        var openServerDeploy: () -> Void = {}
        var dismissFailedDeploy: () -> Void = {}
    }

    var actions = Actions()
    let model: AppModel
    var summary: WorkspacesSummary?
    let table = UITableView(frame: .zero, style: .insetGrouped)
    private let follower = ModelFollower()
    private var dataSource: IndexedWorkspacesDataSource?
    private(set) var state = WorkspacesListState()
    private var currentStyle: WorkspacesStyle?
    private var indexSectionMap: [Int] = []
    private var cachedIndexTitles: [String]?

    private static let indexedFrom = 12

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
        table.sectionFooterHeight = 14
        table.estimatedSectionFooterHeight = 14
        table.keyboardDismissMode = .onDrag
        table.register(WorkspaceRowCell.self, forCellReuseIdentifier: WorkspaceRowCell.reuseID)
        table.register(WorkspacesHostCell.self, forCellReuseIdentifier: WorkspacesHostCell.reuseID)
        table.register(WorkspacesDeployingCell.self, forCellReuseIdentifier: WorkspacesDeployingCell.reuseID)
        table.register(WorkspacesEmptyMachineCell.self, forCellReuseIdentifier: WorkspacesEmptyMachineCell.reuseID)
        table.register(WorkspacesDeployingHeaderView.self, forHeaderFooterViewReuseIdentifier: WorkspacesDeployingHeaderView.reuseID)
        table.register(WorkspacesMachineHeaderView.self, forHeaderFooterViewReuseIdentifier: WorkspacesMachineHeaderView.reuseID)
        table.register(WorkspacesRepoHeaderView.self, forHeaderFooterViewReuseIdentifier: WorkspacesRepoHeaderView.reuseID)
        table.register(WorkspacesSessionHeaderView.self, forHeaderFooterViewReuseIdentifier: WorkspacesSessionHeaderView.reuseID)

        let refreshControl = UIRefreshControl()
        refreshControl.addTarget(self, action: #selector(pulledRefresh(_:)), for: .valueChanged)
        table.refreshControl = refreshControl

        let source = IndexedWorkspacesDataSource(tableView: table) { [unowned self] table, indexPath, id in
            makeCell(table, indexPath, id)
        }
        source.defaultRowAnimation = .fade
        source.indexTitles = { [weak self] in self?.cachedIndexTitles }
        source.sectionForIndex = { [weak self] idx in
            guard let self, indexSectionMap.indices.contains(idx) else { return 0 }
            return indexSectionMap[idx]
        }
        dataSource = source

        follower.follow(table)
        follower.read = { [weak self] in self?.readModel() }

        registerForTraitChanges([
            UITraitPreferredContentSizeCategory.self, UITraitUserInterfaceStyle.self, UITraitDisplayScale.self,
        ]) { (controller: WorkspacesListController, _) in
            controller.restyle()
        }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        table.frame = view.bounds
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        claimBars(for: table)
        follower.resume()
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        follower.pause()
    }

    override func didMove(toParent parent: UIViewController?) {
        super.didMove(toParent: parent)
        claimBars(for: table)
    }

    func refreshNow() {
        guard isViewLoaded else { return }
        follower.changed()
    }

    // MARK: Model reading & diffing

    private func readModel() {
        guard isViewLoaded else { return }
        let next = WorkspacesListState.build(model: model)
        let shown = model.shownComputers
        let showsTagFilter = !ComputerTags.all(in: shown).isEmpty || shown.count > 1
        let hasMachines = !model.fleet.machines.isEmpty
        let isEmpty = shown.isEmpty && !model.serverDeploy.hasWorkspaceEntry

        apply(next)
        summary?.update(
            machineIDs: next.machineIDs,
            hasMachines: hasMachines,
            showsTagFilter: showsTagFilter,
            isEmpty: isEmpty
        )
    }

    private func apply(_ next: WorkspacesListState) {
        let old = state
        var changedRowIDs: [String] = []
        var rowHeightChanged = false
        for (id, item) in next.rows {
            guard let previous = old.rows[id], previous != item else { continue }
            changedRowIDs.append(id)
            if !rowHeightChanged, rowHeight(previous) != rowHeight(item) {
                rowHeightChanged = true
            }
        }
        var headerHeightChanged = false
        for section in next.sections {
            if let oldKind = old.sectionByID[section.id], oldKind != section.kind {
                if headerHeight(oldKind) != headerHeight(section.kind) {
                    headerHeightChanged = true
                }
            }
        }

        let rearranged = next.arrangement != old.arrangement
        state = next
        let oldIndexCount = cachedIndexTitles?.count ?? 0
        rebuildIndexTitles()
        let indexChanged = (cachedIndexTitles?.count ?? 0) != oldIndexCount

        guard let dataSource else { return }
        if rearranged || dataSource.snapshot().numberOfSections == 0 {
            var snapshot = buildSnapshot()
            let present = Set(snapshot.itemIdentifiers)
            snapshot.reconfigureItems(changedRowIDs.filter(present.contains))
            dataSource.apply(snapshot, animatingDifferences: table.window != nil && !UIAccessibility.isReduceMotionEnabled)
            if indexChanged { table.reloadSectionIndexTitles() }
        } else if !changedRowIDs.isEmpty {
            var snapshot = dataSource.snapshot()
            snapshot.reconfigureItems(changedRowIDs)
            dataSource.apply(snapshot, animatingDifferences: false)
            if rowHeightChanged || headerHeightChanged {
                table.performBatchUpdates(nil)
            }
        } else if headerHeightChanged {
            table.performBatchUpdates(nil)
        }
        refreshVisibleHeadersAndRows()
    }

    private func rebuildIndexTitles() {
        guard state.openWorkspaces >= Self.indexedFrom else {
            cachedIndexTitles = nil
            indexSectionMap = []
            return
        }
        var titles: [String] = []
        var map: [Int] = []
        for (index, section) in state.sections.enumerated() {
            if let label = section.kind.indexLabel {
                titles.append(label)
                map.append(index)
            }
        }
        cachedIndexTitles = titles.isEmpty ? nil : titles
        indexSectionMap = map
    }

    private func buildSnapshot() -> NSDiffableDataSourceSnapshot<String, String> {
        var snapshot = NSDiffableDataSourceSnapshot<String, String>()
        for section in state.sections {
            snapshot.appendSections([section.id])
            snapshot.appendItems(section.rows, toSection: section.id)
        }
        return snapshot
    }

    private func refreshVisibleHeadersAndRows() {
        let style = style
        for cell in table.visibleCells {
            if let wsCell = cell as? WorkspaceRowCell,
               let id = wsCell.data?.id,
               case let .workspace(row)? = state.rows[id] {
                wsCell.show(row, style: style, last: state.unseparated.contains(id))
            } else if let deployCell = cell as? WorkspacesDeployingCell,
                      let id = deployCell.data?.id,
                      case let .deploying(row)? = state.rows[id] {
                deployCell.show(row, style: style)
            } else if let emptyCell = cell as? WorkspacesEmptyMachineCell,
                      let id = emptyCell.data?.id,
                      case let .emptyMachine(row)? = state.rows[id] {
                emptyCell.show(row, style: style)
            }
        }
        for sectionIndex in 0..<table.numberOfSections {
            guard let sectionID = dataSource?.sectionIdentifier(for: sectionIndex),
                  let kind = state.sectionByID[sectionID] else { continue }
            switch kind {
            case let .deploying(data):
                if let header = table.headerView(forSection: sectionIndex) as? WorkspacesDeployingHeaderView {
                    configureDeployingHeader(header, data: data)
                }
            case let .machine(data):
                if let header = table.headerView(forSection: sectionIndex) as? WorkspacesMachineHeaderView {
                    configureMachineHeader(header, data: data)
                }
            case let .repository(data):
                if let header = table.headerView(forSection: sectionIndex) as? WorkspacesRepoHeaderView {
                    configureRepoHeader(header, data: data)
                }
            case let .session(_, name):
                if let header = table.headerView(forSection: sectionIndex) as? WorkspacesSessionHeaderView {
                    header.show(name: name, style: style)
                }
            }
        }
    }

    private func restyle() {
        currentStyle = nil
        guard let dataSource else { return }
        var snapshot = buildSnapshot()
        snapshot.reloadItems(snapshot.itemIdentifiers)
        dataSource.applySnapshotUsingReloadData(snapshot)
    }

    private var style: WorkspacesStyle {
        if let currentStyle { return currentStyle }
        let style = WorkspacesStyle(traits: table.traitCollection)
        currentStyle = style
        return style
    }

    // MARK: Cells & Headers

    private func makeCell(_ table: UITableView, _ indexPath: IndexPath, _ id: String) -> UITableViewCell {
        guard let item = state.rows[id] else {
            return table.dequeueReusableCell(withIdentifier: WorkspaceRowCell.reuseID, for: indexPath)
        }
        switch item {
        case let .workspace(row):
            let cell = table.dequeueReusableCell(withIdentifier: WorkspaceRowCell.reuseID, for: indexPath)
            if let wsCell = cell as? WorkspaceRowCell {
                wsCell.show(row, style: style, last: state.unseparated.contains(id))
            }
            return cell
        case let .host(row):
            let cell = table.dequeueReusableCell(withIdentifier: WorkspacesHostCell.reuseID, for: indexPath)
            if let hostCell = cell as? WorkspacesHostCell {
                hostCell.show(row, style: style) { [weak self] in
                    self?.model.hostLinks.pair(row.host, through: row.computer)
                }
            }
            return cell
        case let .deploying(row):
            let cell = table.dequeueReusableCell(withIdentifier: WorkspacesDeployingCell.reuseID, for: indexPath)
            if let deployCell = cell as? WorkspacesDeployingCell {
                deployCell.show(row, style: style)
            }
            return cell
        case let .emptyMachine(row):
            let cell = table.dequeueReusableCell(withIdentifier: WorkspacesEmptyMachineCell.reuseID, for: indexPath)
            if let emptyCell = cell as? WorkspacesEmptyMachineCell {
                emptyCell.show(row, style: style)
            }
            return cell
        }
    }

    private func configureDeployingHeader(_ header: WorkspacesDeployingHeaderView, data: DeployingHeaderData) {
        header.show(
            data,
            style: style,
            onTap: { [weak self] in self?.actions.openServerDeploy() },
            onDismiss: { [weak self] in self?.actions.dismissFailedDeploy() }
        )
    }

    private func configureMachineHeader(_ header: WorkspacesMachineHeaderView, data: MachineHeaderData) {
        header.show(
            data,
            style: style,
            toggle: { [weak self] in
                guard let self else { return }
                model.collapsed.computers.toggle(data.device)
                follower.changed()
            },
            menu: { [weak self] in
                self?.machineMenu(for: data) ?? UIMenu()
            }
        )
    }

    private func configureRepoHeader(_ header: WorkspacesRepoHeaderView, data: RepoHeaderData) {
        let onAdd: (() -> Void)? = data.ownCheckoutCwd.map { cwd in
            { [weak self] in
                self?.model.creating = .workspace(device: data.device, folder: cwd, session: data.ownCheckoutSession)
            }
        }
        header.show(data, style: style, onAdd: onAdd)
    }

    private func machineMenu(for data: MachineHeaderData) -> UIMenu {
        var topItems: [UIAction] = []
        topItems.append(UIAction(title: "Bots", image: UIImage(systemName: "person.2")) { [weak self] _ in
            self?.model.creating = .bots(device: data.device)
        })
        if case .online = data.status {
            topItems.append(UIAction(
                title: "New Chat…",
                image: UIImage(systemName: "bubble.left.and.text.bubble.right")
            ) { [weak self] _ in
                self?.model.creating = .loose(device: data.device)
            })
            topItems.append(UIAction(
                title: "New Project…",
                image: UIImage(systemName: "folder.badge.plus")
            ) { [weak self] _ in
                self?.model.creating = .project(device: data.device)
            })
        }
        let presenceState: UIMenuElement.State = data.computer.presence ? .on : .off
        topItems.append(UIAction(
            title: "Hold Alerts at the Desk",
            image: UIImage(systemName: "bell.badge"),
            state: presenceState
        ) { [weak self] _ in
            self?.model.setPresence(!data.computer.presence, for: data.computer)
        })
        topItems.append(UIAction(
            title: "Computer Details",
            image: UIImage(systemName: "info.circle")
        ) { [weak self] _ in
            self?.actions.openDetails(data.device)
        })
        if data.status == .revoked {
            topItems.append(UIAction(
                title: "Pair Again",
                image: UIImage(systemName: "arrow.triangle.2.circlepath")
            ) { [weak self] _ in
                self?.actions.pairAgain()
            })
        }
        let forget = UIMenu(options: .displayInline, children: [
            UIAction(
                title: "Forget \(data.displayName)…",
                image: UIImage(systemName: "trash"),
                attributes: .destructive
            ) { [weak self] _ in
                self?.actions.forget(data.computer)
            },
        ])
        return UIMenu(children: topItems + [forget])
    }

    // MARK: Heights (exact, zero self-sizing)

    private func rowHeight(_ item: WorkspacesRowItem) -> CGFloat {
        switch item {
        case let .workspace(row):
            row.counts == nil ? style.singleRowHeight : style.doubleRowHeight
        case .host:
            62
        case .deploying:
            style.deployingRowHeight
        case .emptyMachine:
            style.doubleRowHeight
        }
    }

    private func headerHeight(_ kind: WorkspacesSectionKind) -> CGFloat {
        switch kind {
        case .deploying:
            return style.deployingHeaderHeight
        case let .machine(data):
            let margins = table.layoutMargins
            let width = max(table.bounds.width - margins.left - margins.right, 280)
            return style.machineHeaderHeight(data, width: width)
        case .repository:
            return style.repoHeaderHeight
        case .session:
            return style.sessionHeaderHeight
        }
    }

    func tableView(_ tableView: UITableView, heightForRowAt indexPath: IndexPath) -> CGFloat {
        guard let id = dataSource?.itemIdentifier(for: indexPath), let item = state.rows[id] else {
            return style.singleRowHeight
        }
        return rowHeight(item)
    }

    func tableView(_ tableView: UITableView, estimatedHeightForRowAt indexPath: IndexPath) -> CGFloat {
        self.tableView(tableView, heightForRowAt: indexPath)
    }

    func tableView(_ tableView: UITableView, heightForHeaderInSection section: Int) -> CGFloat {
        guard let id = dataSource?.sectionIdentifier(for: section), let kind = state.sectionByID[id] else {
            return 0
        }
        return headerHeight(kind)
    }

    func tableView(_ tableView: UITableView, estimatedHeightForHeaderInSection section: Int) -> CGFloat {
        self.tableView(tableView, heightForHeaderInSection: section)
    }

    func tableView(_ tableView: UITableView, viewForHeaderInSection section: Int) -> UIView? {
        guard let id = dataSource?.sectionIdentifier(for: section), let kind = state.sectionByID[id] else {
            return nil
        }
        switch kind {
        case let .deploying(data):
            guard let header = tableView.dequeueReusableHeaderFooterView(withIdentifier: WorkspacesDeployingHeaderView.reuseID) as? WorkspacesDeployingHeaderView else { return nil }
            configureDeployingHeader(header, data: data)
            return header
        case let .machine(data):
            guard let header = tableView.dequeueReusableHeaderFooterView(withIdentifier: WorkspacesMachineHeaderView.reuseID) as? WorkspacesMachineHeaderView else { return nil }
            configureMachineHeader(header, data: data)
            return header
        case let .repository(data):
            guard let header = tableView.dequeueReusableHeaderFooterView(withIdentifier: WorkspacesRepoHeaderView.reuseID) as? WorkspacesRepoHeaderView else { return nil }
            configureRepoHeader(header, data: data)
            return header
        case let .session(_, name):
            guard let header = tableView.dequeueReusableHeaderFooterView(withIdentifier: WorkspacesSessionHeaderView.reuseID) as? WorkspacesSessionHeaderView else { return nil }
            header.show(name: name, style: style)
            return header
        }
    }

    func tableView(_ tableView: UITableView, heightForFooterInSection section: Int) -> CGFloat {
        // Keep empty computer/session sections tight so repositories follow cleanly.
        guard let id = dataSource?.sectionIdentifier(for: section),
              let sec = state.sections.first(where: { $0.id == id }) else { return 14 }
        return sec.rows.isEmpty ? 4 : 14
    }

    func tableView(_ tableView: UITableView, estimatedHeightForFooterInSection section: Int) -> CGFloat {
        self.tableView(tableView, heightForFooterInSection: section)
    }

    func tableView(_ tableView: UITableView, shouldHighlightRowAt indexPath: IndexPath) -> Bool {
        guard let id = dataSource?.itemIdentifier(for: indexPath), let item = state.rows[id] else { return false }
        switch item {
        case .workspace, .deploying, .emptyMachine: return true
        case .host: return false
        }
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        guard let id = dataSource?.itemIdentifier(for: indexPath), let item = state.rows[id] else { return }
        switch item {
        case let .workspace(row):
            actions.openWorkspace(row.key)
        case .deploying:
            actions.openServerDeploy()
        case let .emptyMachine(row):
            switch row.action {
            case let .newWorkspace(device):
                model.creating = .workspace(device: device)
            case let .openDetails(device):
                actions.openDetails(device)
            case .pairAgain:
                actions.pairAgain()
            }
        case .host:
            break
        }
    }

    // MARK: Scrolling & Refresh

    @objc private func pulledRefresh(_ control: UIRefreshControl) {
        model.fleet.networkChanged()
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(400))
            control.endRefreshing()
        }
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        follower.scrolled()
    }
}
