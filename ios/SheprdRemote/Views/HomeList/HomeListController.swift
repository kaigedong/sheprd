import Observation
import SheprdFleetLog
import SheprdRemoteCore
import SwiftUI
import UIKit

/// Where Home's rows come from: its sections as the model has them now,
/// in the order the person chose. The list reads it under observation.
struct HomeListFeed {
    var sort: AgentSort
    /// Where the list says what it shows, for the toolbar.
    var summary: HomeSummary?
    /// The sections, with the unread agents' panes among them.
    var read: @MainActor () -> ([AgentSort.Section<HomeRow>], [PaneKey])
}

/// Home's list in UIKit: a table whose rows are sized and laid out ahead
/// and drawn from finished pictures, so it scrolls at the display's full
/// rate however many agents it lists.
///
/// The computers report several times a second while agents work. The
/// list follows the model itself, not through SwiftUI, so an update
/// touches no SwiftUI view: it rebuilds only the rows it changed, redraws
/// only those on screen, and coalesces bursts into one pass. While the
/// person scrolls it does nothing at all, so no frame waits on it and
/// nothing moves under their finger; the latest state lands as soon as
/// the list comes to rest.
@MainActor
final class HomeListController: UIViewController, UITableViewDelegate {
    /// What the list asks of the SwiftUI around it.
    struct Actions {
        var open: (Route) -> Void = { _ in }
        var toggle: (String) -> Void = { _ in }
        var close: (CloseTarget) -> Void = { _ in }
        var forget: (Computer) -> Void = { _ in }
        var refresh: () -> Void = {}
        /// Opens a web link, as the app opens others.
        var openURL: (URL) -> Void = { _ in }
    }

    typealias DataSource = UITableViewDiffableDataSource<String, String>

    var actions = Actions()
    let model: AppModel
    private weak var window: WindowState?
    let table = UITableView(frame: .zero, style: .insetGrouped)
    private let strip = HomeIndexStrip()
    private var dataSource: DataSource?
    private let builder = HomeListBuilder()
    private var feed: HomeListFeed?
    private(set) var state = HomeListState()
    private var unseparated = Set<String>()
    /// The model changed while the person scrolled; read it at rest.
    private(set) var stale = false
    /// Paused while off-screen (inactive tab or pushed over) so Home does
    /// zero diffing/layout work while another tab or chat scrolls.
    private var visible = true
    /// A read of the model is on its way, so more changes add none.
    private var queued = false
    private var lines = (title: RowLines.titleDefault, detail: RowLines.detailDefault)
    private var currentStyle: HomeRowStyle?
    /// The width and margins rows were last laid out at.
    private var geometry: RowGeometry?
    /// Unpaired cards' heights as last shown, the best guess for the next
    /// time.
    private var cardHeights: [String: CGFloat] = [:]
    /// Question cards with an answer on its way or refused.
    private var answering: [String: HomeCardState] = [:]
    private var ticker: Timer?
    private var minutes: Timer?
    /// When the list last moved, by a finger or not.
    private var lastScrolled: CFTimeInterval = 0
    /// How long the list stays still before it counts as at rest.
    private static let restAfter: CFTimeInterval = 0.15
    /// Says whether the list is moving; tests stand in for a finger.
    var isScrolling: () -> Bool = { false }

    /// Rows open at once before the list needs its index: about a
    /// screenful on a phone, as in Workspaces.
    private static let indexedFrom = 12

    init(model: AppModel, window: WindowState?) {
        self.model = model
        self.window = window
        super.init(nibName: nil, bundle: nil)
        isScrolling = { [unowned self] in
            table.isTracking || table.isDragging || table.isDecelerating
                || CACurrentMediaTime() - lastScrolled < Self.restAfter
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func loadView() {
        let view = UIView()
        view.addSubview(table)
        view.addSubview(strip)
        self.view = view
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        table.delegate = self
        table.separatorStyle = .none
        table.register(HomeRowCell.self, forCellReuseIdentifier: HomeRowCell.reuseID)
        table.register(UITableViewCell.self, forCellReuseIdentifier: Self.cardID)
        table.register(HomeCardCell.self, forCellReuseIdentifier: HomeCardCell.reuseID)
        table.register(HomeHeaderView.self, forHeaderFooterViewReuseIdentifier: HomeHeaderView.reuseID)
        table.keyboardDismissMode = .onDrag
        let refresh = UIRefreshControl()
        refresh.addTarget(self, action: #selector(refreshed(_:)), for: .valueChanged)
        table.refreshControl = refresh
        let source = DataSource(tableView: table) { [unowned self] table, indexPath, id in
            cell(table, indexPath, id)
        }
        source.defaultRowAnimation = .fade
        dataSource = source
        strip.jump = { [unowned self] in jumpToEntry($0) }
        registerForTraitChanges([
            UITraitPreferredContentSizeCategory.self, UITraitUserInterfaceStyle.self, UITraitDisplayScale.self,
        ]) { (controller: HomeListController, _) in
            controller.restyle()
        }
        NotificationCenter.default.addObserver(
            self, selector: #selector(differentiateWithoutColorChanged),
            name: UIAccessibility.differentiateWithoutColorDidChangeNotification, object: nil
        )
    }

    @objc private func differentiateWithoutColorChanged() {
        restyle()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        table.frame = view.bounds
        // Between the bars, as the SwiftUI list's overlay was.
        let inset = table.adjustedContentInset
        let top = inset.top + 24, bottom = inset.bottom + 24
        strip.frame = CGRect(
            x: view.bounds.width - HomeIndexStrip.width - 2, y: top,
            width: HomeIndexStrip.width, height: max(view.bounds.height - top - bottom, 0)
        )
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        claimBars()
        setVisible(true)
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        setVisible(false)
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        setVisible(false)
    }

    /// Pauses or resumes observation and timers. Called by UIKit lifecycle
    /// hooks and SwiftUI's `onAppear`/`onDisappear` so pushing a screen onto
    /// `NavigationStack` stops Home from refreshing behind it.
    func setVisible(_ shown: Bool) {
        if shown {
            let wasHidden = !visible
            visible = true
            if ticker == nil {
                let ticker = Timer(timeInterval: 1, repeats: true) { [weak self] _ in
                    MainActor.assumeIsolated { self?.tick() }
                }
                ticker.tolerance = 0.1
                // In the common modes, so running turns keep counting while the
                // list scrolls.
                RunLoop.main.add(ticker, forMode: .common)
                self.ticker = ticker
            }
            if minutes == nil {
                // Times such as "5m" age on the minute.
                let next = (Date.now.timeIntervalSinceReferenceDate / 60).rounded(.down) * 60 + 60
                let minutes = Timer(fire: Date(timeIntervalSinceReferenceDate: next), interval: 60, repeats: true) { [weak self] _ in
                    MainActor.assumeIsolated { self?.modelChanged() }
                }
                minutes.tolerance = 1
                RunLoop.main.add(minutes, forMode: .default)
                self.minutes = minutes
            }
            if wasHidden || state.sections.isEmpty {
                // Before the first frame, outside any SwiftUI update.
                refresh()
            }
        } else {
            visible = false
            queued = false
            stale = false
            ticker?.invalidate()
            ticker = nil
            minutes?.invalidate()
            minutes = nil
        }
    }

    #if DEBUG
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        followJumpArgument()
    }
    #endif

    override func didMove(toParent parent: UIViewController?) {
        super.didMove(toParent: parent)
        claimBars()
    }

    /// Tells the navigation and tab bars this table is what scrolls under
    /// them, as a SwiftUI list would, so they blur its edge and the tab bar
    /// can shrink.
    private func claimBars() {
        var ancestor = parent
        while let controller = ancestor, !(controller is UINavigationController) {
            controller.setContentScrollView(table, for: [.top, .bottom])
            ancestor = controller.parent
        }
    }

    // MARK: Updates

    /// Lists `feed`'s rows, with titles and details in those many lines at
    /// most. SwiftUI calls this only when the order or settings change;
    /// the model's own changes come through `modelChanged`.
    ///
    /// It reads the model on the next turn, never here: SwiftUI watches
    /// what its update reads, and would otherwise update the list, and
    /// push its traits through every cell, on each of the model's changes.
    func show(_ feed: HomeListFeed, titleLines: Int, detailLines: Int) {
        self.feed = feed
        if lines != (titleLines, detailLines) {
            lines = (titleLines, detailLines)
            currentStyle = nil
            restyled = true
        }
        queued = false
        modelChanged()
    }

    /// The line settings changed; every row is measured again.
    private var restyled = false

    /// Reads the model now and shows it, watching what it read.
    func refresh() {
        guard visible else { return }
        queued = false
        stale = false
        guard let feed, isViewLoaded else { return }
        let model = model
        let builder = builder
        var unread: [PaneKey] = []
        var listsNothing = false
        var hasMachines = false
        let next = withObservationTracking {
            let (sections, waiting) = feed.read()
            unread = waiting
            let machines = model.fleet.machines
            hasMachines = !machines.isEmpty
            listsNothing = !machines.contains { $0.status == .revoked } && machines.allSatisfy { machine in
                (machine.home?.workspaces ?? []).allSatisfy { $0.chats.isEmpty && !$0.terminals.contains { $0.agent != nil } }
            }
            return builder.state(
                sections, sort: feed.sort, folded: model.collapsed.home.contains,
                showsComputer: model.shownComputers.count > 1,
                unpaired: machines.filter { $0.status == .revoked }.map(\.computer),
                announcement: model.announcements.shown, now: .now,
                pullRequest: GitHubDirect.shared.badge(for:)
            )
        } onChange: { [weak self] in
            Task { @MainActor in self?.modelChanged() }
        }
        apply(next)
        feed.summary?.update(
            unread: unread, sectionKeys: next.sections.map(\.key), listsNothing: listsNothing, hasMachines: hasMachines
        )
        if restyled {
            restyled = false
            restyle()
        }
    }

    /// Something the list showed changed: read it again once this burst of
    /// changes is over, or once the list comes to rest.
    func modelChanged() {
        guard visible else { return }
        if isScrolling() {
            if !stale { settleSoon() }
            stale = true
            return
        }
        guard !queued else { return }
        queued = true
        Task { @MainActor in
            guard queued, visible else { return }
            refresh()
        }
    }

    private var scrolling: Bool { isScrolling() }

    private static func usesCardCell(_ content: HomeRowContent) -> Bool {
        content.card?.question != nil
    }

    /// The rows `next` draws differently, partitioned into same-cell-type
    /// reconfigurations vs cell-type changes (row <-> question card) that must
    /// reload instead of reconfigure, plus whether any row changed height.
    private func changed(_ next: HomeListState) -> (reconfigure: [String], reload: [String], heights: Bool) {
        var reconfigure: [String] = []
        var reload: [String] = []
        var heights = false
        for (id, content) in next.contents {
            guard let old = state.contents[id], old !== content, !old.looks(like: content) else { continue }
            if Self.usesCardCell(old) != Self.usesCardCell(content) {
                reload.append(id)
                heights = true
            } else {
                reconfigure.append(id)
                if !heights, let style = currentStyle, let geometry {
                    heights = height(old, style, geometry) != height(content, style, geometry)
                }
            }
        }
        // A corrected announcement keeps its id, so the snapshot alone would
        // leave its card showing the old text, level, or link.
        if let old = state.announcement, let new = next.announcement, old.id == new.id, old != new {
            reload.append(HomeListState.announcementID(new))
            heights = true
        }
        return (reconfigure, reload, heights)
    }

    private func apply(_ next: HomeListState) {
        let (reconfigure, reload, heights) = changed(next)
        let rearranged = next.arrangement != state.arrangement
        state = next
        unseparated = next.unseparated
        guard let dataSource else { return }
        if rearranged || dataSource.snapshot().numberOfSections == 0 {
            var snapshot = snapshot()
            let present = Set(snapshot.itemIdentifiers)
            let toReload = reload.filter(present.contains)
            let toReconfigure = reconfigure.filter(present.contains)
            if !toReload.isEmpty { snapshot.reloadItems(toReload) }
            if !toReconfigure.isEmpty { snapshot.reconfigureItems(toReconfigure) }
            dataSource.apply(snapshot, animatingDifferences: table.window != nil && !UIAccessibility.isReduceMotionEnabled)
        } else if !reconfigure.isEmpty || !reload.isEmpty {
            var snapshot = dataSource.snapshot()
            if !reload.isEmpty { snapshot.reloadItems(reload) }
            if !reconfigure.isEmpty { snapshot.reconfigureItems(reconfigure) }
            dataSource.apply(snapshot, animatingDifferences: false)
            // Rows asked their heights again, animating the change.
            if heights { table.performBatchUpdates(nil) }
        }
        refreshVisible()
        showIndex()
    }

    /// The edge index, once the list is long enough to need it.
    private func showIndex() {
        let open = state.sections.reduce(0) { $0 + $1.rows.count }
        strip.isHidden = open < Self.indexedFrom
        guard !strip.isHidden else { return }
        strip.show(state.sections.map { section in
            EdgeIndex.Part(
                target: ChatList.headerID(section.key), title: section.title,
                rows: section.rows.map { ($0, state.contents[$0]?.status ?? .unknown) }
            )
        })
    }

    private func snapshot() -> NSDiffableDataSourceSnapshot<String, String> {
        var snapshot = NSDiffableDataSourceSnapshot<String, String>()
        if let announcement = state.announcement {
            snapshot.appendSections([HomeListState.announcementSection])
            snapshot.appendItems([HomeListState.announcementID(announcement)], toSection: HomeListState.announcementSection)
        }
        if !state.unpaired.isEmpty {
            snapshot.appendSections([HomeListState.unpairedSection])
            snapshot.appendItems(state.unpaired.map(HomeListState.unpairedID), toSection: HomeListState.unpairedSection)
        }
        for section in state.sections {
            snapshot.appendSections([section.key])
            snapshot.appendItems(section.rows, toSection: section.key)
        }
        return snapshot
    }

    /// Everything again: the style changed, so every height did.
    private func reload() {
        guard let dataSource else { return }
        unseparated = state.unseparated
        var snapshot = snapshot()
        snapshot.reloadItems(snapshot.itemIdentifiers)
        dataSource.applySnapshotUsingReloadData(snapshot)
    }

    /// Headers and separators on screen, which moving rows can change
    /// without reconfiguring them.
    private func refreshVisible() {
        guard let style = currentStyle else { return }
        for case let cell as HomeRowCell in table.visibleCells {
            guard let content = cell.content else { continue }
            cell.show(state.contents[content.id] ?? content, style: style, last: unseparated.contains(content.id), now: .now)
        }
        for index in 0..<table.numberOfSections {
            guard let header = table.headerView(forSection: index) as? HomeHeaderView,
                  let section = section(at: index) else { continue }
            header.show(section, toggle: actions.toggle)
        }
    }

    private func restyle() {
        currentStyle = nil
        reload()
    }

    /// Reads what changed while the list moved, now it is at rest.
    private func settle() {
        guard !scrolling, stale else { return }
        refresh()
    }

    /// Settles once the list stops, however it was moved.
    private func settleSoon() {
        Task { @MainActor in
            while stale {
                try? await Task.sleep(for: .milliseconds(200))
                if !scrolling {
                    settle()
                    return
                }
            }
        }
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        lastScrolled = CACurrentMediaTime()
    }

    private func tick() {
        let now = Date.now
        for case let cell as HomeRowCell in table.visibleCells { cell.tick(now) }
    }

    @objc private func refreshed(_ control: UIRefreshControl) {
        actions.refresh()
        // The computers answer by themselves; the pull only nudges them.
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(400))
            control.endRefreshing()
        }
    }

    // MARK: Rows

    private static let cardID = "HomeCard"

    var style: HomeRowStyle {
        if let currentStyle, currentStyle.serves(table.traitCollection, titleLines: lines.title, detailLines: lines.detail) {
            return currentStyle
        }
        let style = HomeRowStyle(traits: table.traitCollection, titleLines: lines.title, detailLines: lines.detail)
        currentStyle = style
        return style
    }

    func content(at indexPath: IndexPath) -> HomeRowContent? {
        dataSource?.itemIdentifier(for: indexPath).flatMap { state.contents[$0] }
    }

    func section(at index: Int) -> HomeListSection? {
        guard let key = dataSource?.sectionIdentifier(for: index) else { return nil }
        return state.sections.first { $0.key == key }
    }

    private func cell(_ table: UITableView, _ indexPath: IndexPath, _ id: String) -> UITableViewCell {
        if let message = state.announcement, HomeListState.announcementID(message) == id {
            return card(table, indexPath) {
                AnnouncementBanner(
                    message: message, open: { [weak self] in self?.actions.openURL($0) },
                    close: { [weak self] in self?.closeAnnouncement() }
                )
            }
        }
        if let computer = state.unpaired.first(where: { HomeListState.unpairedID($0) == id }) {
            return card(table, indexPath) {
                UnpairedCard(computer: computer, forget: { [weak self] in self?.actions.forget($0) })
            }
        }
        guard let content = state.contents[id] else {
            return table.dequeueReusableCell(withIdentifier: Self.cardID, for: indexPath)
        }
        if let item = content.card, let asked = item.question,
           let layout = content.cardLayout(style, width: rowGeometry.width, problem: answering[id]?.problem) {
            let cell = table.dequeueReusableCell(withIdentifier: HomeCardCell.reuseID, for: indexPath)
            guard let card = cell as? HomeCardCell else { return cell }
            card.show(item, asked: asked, layout: layout, state: answering[id] ?? HomeCardState(), style: style)
            card.open = { [weak self] in self?.actions.open(.chat(item.key, title: item.chat.title)) }
            card.answer = { [weak self] in self?.answer($0, to: asked, in: item, id: id) }
            card.reportsGeometry = { [weak self] in self?.reported($0) }
            return card
        }
        let cell = table.dequeueReusableCell(withIdentifier: HomeRowCell.reuseID, for: indexPath)
        guard let row = cell as? HomeRowCell else { return cell }
        row.reportsGeometry = { [weak self] in self?.reported($0) }
        row.act = { [weak self] in self?.act($0, on: content) }
        row.show(content, style: style, last: unseparated.contains(id), now: .now)
        return row
    }

    /// Closes the announcement and takes its row away at once, with the
    /// banners' spring, or without moving under Reduce Motion.
    private func closeAnnouncement() {
        model.announcements.close()
        guard !UIAccessibility.isReduceMotionEnabled else { return refresh() }
        UIView.animate(springDuration: Tokens.Motion.arrive) { refresh() }
    }

    /// Does what a row's button offers: opens the chat to sign in, or starts
    /// its agent again.
    private func act(_ action: ChatStatusLine.Action, on content: HomeRowContent) {
        guard let route = content.route else { return }
        if action == .signIn {
            actions.open(route)
        } else if case let .chat(key, _) = route {
            Task { await model.restart(key, row: content.id, in: table) }
        }
    }

    /// A SwiftUI card as a row, for a computer that unpaired this phone, or
    /// the announcement: rare, so it keeps its SwiftUI buttons and glass.
    private func card(_ table: UITableView, _ indexPath: IndexPath, @ViewBuilder _ view: () -> some View) -> UITableViewCell {
        let cell = table.dequeueReusableCell(withIdentifier: Self.cardID, for: indexPath)
        let model = model
        let window = window
        cell.contentConfiguration = UIHostingConfiguration {
            view().environment(model).environment(window)
        }
        .margins(.horizontal, 0)
        .margins(.vertical, 4)
        cell.backgroundConfiguration = .clear()
        cell.selectionStyle = .none
        return cell
    }

    /// A row said where it was laid out. Rows measured for another width
    /// are measured again.
    private func reported(_ reported: RowGeometry) {
        guard reported.width > 0, reported != geometry else { return }
        let measured = rowGeometry
        geometry = reported
        guard reported != measured, !remeasuring else { return }
        remeasuring = true
        // After this layout pass, not within it.
        Task { @MainActor in
            remeasuring = false
            UIView.performWithoutAnimation {
                // Cards were laid out for the guessed width too.
                if let dataSource {
                    var snapshot = dataSource.snapshot()
                    let shown = (table.indexPathsForVisibleRows ?? []).compactMap(dataSource.itemIdentifier(for:))
                    snapshot.reconfigureItems(shown)
                    dataSource.apply(snapshot, animatingDifferences: false)
                }
                table.performBatchUpdates(nil)
            }
        }
    }

    private var remeasuring = false

    /// The geometry rows have, or until one is shown, the table's guess.
    private var rowGeometry: RowGeometry {
        if let geometry { return geometry }
        let margins = table.layoutMargins
        return RowGeometry(
            width: max(table.bounds.width - margins.left - margins.right, 0), leading: RowGeometry.inset, trailing: RowGeometry.inset
        )
    }

    private func height(_ content: HomeRowContent, _ style: HomeRowStyle, _ geometry: RowGeometry) -> CGFloat {
        if let card = content.cardLayout(style, width: geometry.width, problem: answering[content.id]?.problem) {
            return card.height
        }
        return content.layout(style, width: geometry.width, leading: geometry.leading, trailing: geometry.trailing).height
    }

    func tableView(_ tableView: UITableView, heightForRowAt indexPath: IndexPath) -> CGFloat {
        guard let content = content(at: indexPath) else { return UITableView.automaticDimension }
        return height(content, style, rowGeometry)
    }

    func tableView(_ tableView: UITableView, estimatedHeightForRowAt indexPath: IndexPath) -> CGFloat {
        guard let id = dataSource?.itemIdentifier(for: indexPath) else { return 160 }
        guard let content = state.contents[id] else { return cardHeights[id] ?? 160 }
        return height(content, style, rowGeometry)
    }

    func tableView(_ tableView: UITableView, willDisplay cell: UITableViewCell, forRowAt indexPath: IndexPath) {
        guard !(cell is HomeRowCell || cell is HomeCardCell), let id = dataSource?.itemIdentifier(for: indexPath) else { return }
        cardHeights[id] = cell.bounds.height
    }

    /// Sends `option` as the answer to the card `id`'s question, its
    /// buttons off until the computer has it, and says why it was not sent.
    private func answer(_ option: PermissionOption, to asked: Permission, in item: ChatItem, id: String) {
        guard answering[id]?.sending != true else { return }
        answering[id] = HomeCardState(sending: true)
        redrawCard(id)
        Task { [model] in
            let problem = await model.answer(option, to: asked, in: item.key)
            answering[id] = problem.map { HomeCardState(problem: $0) }
            redrawCard(id)
        }
    }

    /// Shows card `id` as it stands now, taller or shorter if its problem
    /// came or went.
    private func redrawCard(_ id: String) {
        guard let dataSource, dataSource.indexPath(for: id) != nil,
              let content = state.contents[id], Self.usesCardCell(content) else { return }
        var snapshot = dataSource.snapshot()
        snapshot.reconfigureItems([id])
        dataSource.apply(snapshot, animatingDifferences: false)
        table.performBatchUpdates(nil)
    }

    func tableView(_ tableView: UITableView, viewForHeaderInSection index: Int) -> UIView? {
        guard let section = section(at: index),
              let header = tableView.dequeueReusableHeaderFooterView(withIdentifier: HomeHeaderView.reuseID) as? HomeHeaderView
        else { return nil }
        header.show(section, toggle: actions.toggle)
        return header
    }

    func tableView(_ tableView: UITableView, shouldHighlightRowAt indexPath: IndexPath) -> Bool {
        content(at: indexPath).map { $0.card == nil && $0.route != nil } ?? false
    }

    func tableView(_ tableView: UITableView, willSelectRowAt indexPath: IndexPath) -> IndexPath? {
        // A card opens from its title, and answers from its buttons.
        content(at: indexPath).map { $0.card == nil } ?? false ? indexPath : nil
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        if let route = content(at: indexPath)?.route { actions.open(route) }
    }

    // MARK: Jumps

    /// Room left between the bars and a header jumped to.
    private static let jumpGap: CGFloat = 8

    /// Brings a header (`ChatList.headerID`) to just below the bars, or a
    /// row to their edge. Every row's height is known, so the list lands
    /// there at once, wherever it was.
    func jump(to target: String) {
        guard let dataSource else { return }
        let snapshot = dataSource.snapshot()
        let top: CGFloat
        if target.hasPrefix("section/"), let index = snapshot.indexOfSection(String(target.dropFirst("section/".count))) {
            top = table.rectForHeader(inSection: index).minY - Self.jumpGap
        } else if let indexPath = dataSource.indexPath(for: target) {
            top = table.rectForRow(at: indexPath).minY
        } else {
            return
        }
        let inset = table.adjustedContentInset
        let lowest = -inset.top
        let highest = max(lowest, table.contentSize.height + inset.bottom - table.bounds.height)
        table.setContentOffset(CGPoint(x: table.contentOffset.x, y: min(max(top - inset.top, lowest), highest)), animated: false)
    }

    /// Jumps to an edge index entry: a section's first row shows its
    /// header too.
    private func jumpToEntry(_ target: String) {
        let header = state.sections.first { $0.rows.first == target }.map { ChatList.headerID($0.key) }
        jump(to: header ?? target)
    }

    #if DEBUG
    func scrollToBottom() {
        let inset = table.adjustedContentInset
        let y = max(-inset.top, table.contentSize.height + inset.bottom - table.bounds.height)
        table.setContentOffset(CGPoint(x: 0, y: y), animated: false)
    }

    /// For the simulator loop, which cannot drag the edge index:
    /// `-homeJump N` scrolls to the bottom, then jumps to section N, or
    /// with `-homeJumpRow YES` to its first row, as its first dot does;
    /// `-homeJumpSweep YES` first crosses every entry from the bottom up,
    /// a frame apart, as a finger dragging up the index does.
    private func followJumpArgument() {
        let defaults = UserDefaults.standard
        guard defaults.object(forKey: "homeJump") != nil, !followedJump else { return }
        followedJump = true
        let index = defaults.integer(forKey: "homeJump")
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(5))
            scrollToBottom()
            try? await Task.sleep(for: .seconds(2))
            guard state.sections.indices.contains(index) else { return }
            let section = state.sections[index]
            if defaults.bool(forKey: "homeJumpSweep") {
                for part in state.sections.reversed() {
                    for row in part.rows.reversed() {
                        jumpToEntry(row)
                        try? await Task.sleep(for: .milliseconds(16))
                    }
                    jump(to: ChatList.headerID(part.key))
                    try? await Task.sleep(for: .milliseconds(16))
                }
            }
            let row = defaults.bool(forKey: "homeJumpRow") ? section.rows.first : nil
            jumpToEntry(row ?? ChatList.headerID(section.key))
        }
    }

    private var followedJump = false
    #endif

    func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate decelerate: Bool) {
        if !decelerate { settle() }
    }

    func scrollViewDidEndDecelerating(_ scrollView: UIScrollView) { settle() }

    func scrollViewDidEndScrollingAnimation(_ scrollView: UIScrollView) { settle() }

    func scrollViewDidScrollToTop(_ scrollView: UIScrollView) { settle() }
}

/// A section's title and count, folding it on a tap.
final class HomeHeaderView: UITableViewHeaderFooterView {
    static let reuseID = "HomeHeader"

    private var key: String?
    private var toggle: ((String) -> Void)?

    override init(reuseIdentifier: String?) {
        super.init(reuseIdentifier: reuseIdentifier)
        addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped)))
        isAccessibilityElement = true
        accessibilityTraits = [.button, .header]
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(_ section: HomeListSection, toggle: @escaping (String) -> Void) {
        key = section.key
        self.toggle = toggle
        var configuration = defaultContentConfiguration()
        let font = configuration.textProperties.font
        let color = configuration.textProperties.color
        configuration.image = UIImage(systemName: section.folded ? "chevron.right" : "chevron.down")
        let caption = UIFont.preferredFont(forTextStyle: .caption1, compatibleWith: traitCollection)
        configuration.imageProperties.preferredSymbolConfiguration = UIImage.SymbolConfiguration(font: caption)
            .applying(UIImage.SymbolConfiguration(weight: .bold))
        configuration.imageProperties.tintColor = color
        configuration.imageToTextPadding = 6
        let text = NSMutableAttributedString()
        let mark: (String, UIColor)? = section.starred ? ("star.fill", .systemYellow)
            : section.status.map { (Self.symbol($0), UIColor($0.color)) }
        if let (symbol, tint) = mark,
           let image = UIImage(systemName: symbol, withConfiguration: UIImage.SymbolConfiguration(font: font)) {
            text.append(NSAttributedString(attachment: NSTextAttachment(image: image.withTintColor(tint, renderingMode: .alwaysOriginal))))
            text.append(NSAttributedString(string: " ", attributes: [.font: font]))
        }
        text.append(NSAttributedString(string: section.title, attributes: [.font: font, .foregroundColor: color]))
        let count = UIFont.monospacedDigitSystemFont(ofSize: font.pointSize, weight: .regular)
        text.append(NSAttributedString(
            string: "  \(section.count.formatted())",
            attributes: [.font: count, .foregroundColor: UIColor.tertiaryLabel]
        ))
        configuration.attributedText = text
        configuration.textProperties.numberOfLines = 1
        contentConfiguration = configuration
        accessibilityLabel = String(localized: "\(section.folded ? "Expand" : "Collapse") \(section.title), \(section.count)")
    }

    /// A status as a filled round icon, idle included.
    private static func symbol(_ status: Home.AgentStatus) -> String {
        switch status {
        case .blocked: "exclamationmark.circle.fill"
        case .working: "ellipsis.circle.fill"
        case .done: "checkmark.circle.fill"
        case .idle, .unknown: "moon.circle.fill"
        }
    }

    @objc private func tapped() {
        guard let key else { return }
        toggle?(key)
    }
}
