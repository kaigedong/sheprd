import Observation
import SheprdFleetLog
import SheprdRemoteCore
import SwiftUI
import UIKit

/// UIKit table controller for a chat transcript (`ChatDocument`), replacing
/// SwiftUI `ScrollView` + `LazyVStack`. Uses true `UITableView` cell
/// recycling, `ModelFollower` outside SwiftUI, cached `NSAttributedString`
/// rendering, and exact cached row heights for all common blocks.
@MainActor
final class ChatTableController: UIViewController, UITableViewDelegate {
    struct Actions {
        var fork: (ResponsePoint) -> Void = { _ in }
        var review: (EntryId) -> Void = { _ in }
        var openURL: (URL) -> Void = { _ in }
        var togglePeek: (EntryId) -> Void = { _ in }
        var showFullHere: (EntryId, [ArraySlice<Entry>]) -> Void = { _, _ in }
        var loadEarlier: () -> Void = {}
        var sendNow: (Queued) -> Void = { _ in }
        var editQueued: (Queued) -> Void = { _ in }
        var unqueue: (Queued) -> Void = { _ in }
        var sendChatReply: (@MainActor (String) async -> String?)?
    }

    struct Config: Equatable {
        var shownTurns: Int
        var filter: TurnFilterState
        var problem: String?
    }

    /// One flattened row rendered in the chat table.
    enum ItemKind {
        case loadMore(nextCount: Int, hidden: Int)
        case truncated
        case divider
        case prompt(turnId: EntryId, text: String, isLatest: Bool, collapsedMeta: String?, spoken: Bool, brief: Brief?, peeked: Bool)
        case steps(turnId: EntryId, tools: [Tool], expanded: Bool)
        case tool(Tool)
        case markdownBlock(MarkdownBlock)
        case changes(turnId: EntryId, files: [FileEdits], expanded: Bool)
        case entry(Entry)
        case agentMessage(id: EntryId, text: String, message: AgentMessage)
        case showFullHere(turnId: EntryId)
        case secret(Home.Secret, asked: Bool)
        case queued(Queued)
        case outgoing(Outgoing, computer: String, agent: String)
        case problem(String)
    }

    struct RowModel {
        let id: String
        let kind: ItemKind
        let signature: Int
    }

    let key: PaneKey
    let store: ChatStore
    let model: AppModel
    var chrome: ChatChromeState? {
        didSet { chrome?.controller = self }
    }
    var actions = Actions()

    let table = UITableView(frame: .zero, style: .plain)
    private let follower = ModelFollower()
    private var dataSource: UITableViewDiffableDataSource<Int, String>?
    private var config = Config(shownTurns: 5, filter: TurnFilterState(), problem: nil)
    private var currentStyle: ChatRowStyle?

    private var orderedIDs: [String] = []
    private var rowsByID: [String: RowModel] = [:]
    private var allTurns: [ArraySlice<Entry>] = []
    private var interactionStates: [EntryId: InteractionReply] = [:]
    private var chatPictures: [GalleryPicture] = []
    private var latestPromptRowID: String?
    /// Secrets commands asked for, kept once seen so an answered card shows
    /// its receipt until the chat is left.
    private var askedSecrets: [Home.Secret] = []

    private var expandedSteps: Set<EntryId> = []
    private var expandedChanges: Set<EntryId> = []

    private var cachedHeights: [String: CGFloat] = [:]
    private var hostedHeights: [String: CGFloat] = [:]
    private var heightCacheWidth: CGFloat = 0

    /// Whether the app is in use, as leaving it does not make the chat disappear.
    var active = true {
        didSet { store.components.onScreen = appeared && active }
    }
    private var appeared = false {
        didSet { store.components.onScreen = appeared && active }
    }

    private var didInitialScroll = false
    private var atLatest = true
    private var overshot = false
    private var userScrolling = false
    private var topBars = ChatScroll.TopBars()

    private static let hostedID = "ChatHosted"

    init(key: PaneKey, store: ChatStore, model: AppModel) {
        self.key = key
        self.store = store
        self.model = model
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func loadView() {
        let root = UIView()
        root.backgroundColor = .clear
        root.addSubview(table)
        view = root
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        table.delegate = self
        table.separatorStyle = .none
        table.backgroundColor = .clear
        table.keyboardDismissMode = .interactive
        // Leaves room for the floating title ribbon at the top of a short thread.
        table.contentInset = UIEdgeInsets(top: 64, left: 0, bottom: 24, right: 0)
        table.register(ChatDividerCell.self, forCellReuseIdentifier: ChatDividerCell.reuseID)
        table.register(ChatLabelCell.self, forCellReuseIdentifier: ChatLabelCell.reuseID)
        table.register(ChatTextBlockCell.self, forCellReuseIdentifier: ChatTextBlockCell.reuseID)
        table.register(ChatQuoteCell.self, forCellReuseIdentifier: ChatQuoteCell.reuseID)
        table.register(ChatPromptCell.self, forCellReuseIdentifier: ChatPromptCell.reuseID)
        table.register(ChatCodeCell.self, forCellReuseIdentifier: ChatCodeCell.reuseID)
        table.register(ChatStepsCell.self, forCellReuseIdentifier: ChatStepsCell.reuseID)
        table.register(ChatChangesCollapsedCell.self, forCellReuseIdentifier: ChatChangesCollapsedCell.reuseID)
        table.register(UITableViewCell.self, forCellReuseIdentifier: Self.hostedID)

        let source = UITableViewDiffableDataSource<Int, String>(tableView: table) { [unowned self] table, indexPath, id in
            makeCell(table, indexPath, id)
        }
        source.defaultRowAnimation = .fade
        dataSource = source

        follower.follow(table)
        follower.read = { [weak self] in self?.readModel() }

        registerForTraitChanges([
            UITraitPreferredContentSizeCategory.self, UITraitUserInterfaceStyle.self, UITraitDisplayScale.self,
        ]) { (controller: ChatTableController, _) in
            controller.restyle()
        }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let oldWidth = table.bounds.width
        let oldHeight = table.bounds.height
        table.frame = view.bounds
        if abs(table.bounds.width - oldWidth) > 0.5, !orderedIDs.isEmpty {
            cachedHeights.removeAll()
            heightCacheWidth = 0
            table.performBatchUpdates(nil)
        }
        if !didInitialScroll, !orderedIDs.isEmpty, table.bounds.height > 0 {
            didInitialScroll = true
            scrollToBottom(animated: false)
        } else if abs(table.bounds.height - oldHeight) > 0.5, atLatest, !userScrolling, !orderedIDs.isEmpty {
            scrollToBottom(animated: false)
        }
    }

    override func viewSafeAreaInsetsDidChange() {
        super.viewSafeAreaInsetsDidChange()
        if atLatest, !userScrolling, !orderedIDs.isEmpty {
            scrollToBottom(animated: false)
        } else {
            updateScrollChrome()
        }
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        claimBars(for: table)
        follower.resume()
        appeared = true
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        follower.pause()
        appeared = false
    }

    override func didMove(toParent parent: UIViewController?) {
        super.didMove(toParent: parent)
        claimBars(for: table)
    }

    func configure(_ next: Config) {
        guard next != config else { return }
        let promptsChanged = next.filter.promptsOnly != config.filter.promptsOnly
        config = next
        if promptsChanged {
            cachedHeights.removeAll()
        }
        follower.changed()
    }

    func handleActiveOrFresh() {
        if atLatest { scrollToBottom(animated: false) }
    }

    func showTopBars() {
        topBars.show()
        chrome?.update(away: chrome?.away ?? false, promptAbove: chrome?.promptAbove ?? false, topBarsHidden: false)
    }

    func scrollToBottom(animated: Bool) {
        guard table.bounds.height > 0 else { return }
        showTopBars()
        table.layoutIfNeeded()
        let inset = table.adjustedContentInset
        let minY = -inset.top
        let maxY = max(minY, table.contentSize.height + inset.bottom - table.bounds.height)
        table.setContentOffset(CGPoint(x: 0, y: maxY), animated: animated)
        if !animated { updateScrollChrome() }
    }

    func scrollToPrompt(_ turnId: EntryId, animated: Bool) {
        let targetID = "prompt/\(turnId)"
        guard let ip = dataSource?.indexPath(for: targetID) else { return }
        table.scrollToRow(at: ip, at: .top, animated: animated)
    }

    func scrollToResponse(_ id: EntryId) -> Bool {
        guard table.window != nil, didInitialScroll, let dataSource else { return false }
        let targets: [ChatTurnRow.ID] = [.entry(id), .prompt(id), .markdownBlock(id, 0)]
        guard let index = targets.lazy.compactMap({ dataSource.indexPath(for: Self.idString($0)) }).first
        else { return false }
        table.scrollToRow(at: index, at: .middle, animated: !UIAccessibility.isReduceMotionEnabled)
        return true
    }

    private func responseAction(_ id: String) -> UIAction? {
        guard let entry = Self.markdownEntry(id), let transcript = store.transcript, !transcript.readOnly,
              let agent = transcript.entries.first(where: { String(describing: $0.id) == entry }),
              let point = ResponsePoint.points(transcript.entries)[agent.id] else { return nil }
        return UIAction(title: "Fork from this response", image: UIImage(systemName: "arrow.triangle.branch")) { [weak self] _ in
            self?.actions.fork(point)
        }
    }

    // MARK: Model observation

    private var style: ChatRowStyle {
        if let currentStyle { return currentStyle }
        let style = ChatRowStyle(traits: table.traitCollection)
        currentStyle = style
        return style
    }

    private var spacing: CGFloat {
        config.filter.promptsOnly ? 8 : 12
    }

    private func readModel() {
        guard isViewLoaded else { return }
        guard let raw = store.displayedTranscript else { return }
        let transcript = model.fleet.chat(raw, for: key)
        let outgoing = store.outgoing
        let computerName = model.shownComputers.first { $0.device == key.device }?.name ?? "your computer"

        let snapshot = store.rowCache.snapshot(entries: transcript.entries, shownTurns: config.shownTurns, filter: config.filter)
        allTurns = snapshot.turns
        interactionStates = snapshot.interactionStates(queued: transcript.queued)
        chatPictures = transcript.pictures.map(GalleryPicture.init)

        let latest: (pinned: String, full: String)? = if case let .user(text, _) = snapshot.turns.last?.first?.kind {
            ChatChromeState.prompt(text, brief: snapshot.latestTurnId.flatMap(transcript.brief) != nil)
        } else {
            nil
        }
        chrome?.updateLatest(prompt: latest?.pinned, full: latest?.full, turnId: snapshot.latestTurnId)

        var nextIDs: [String] = []
        var nextRows: [String: RowModel] = [:]
        var nextLatestPromptID: String?

        func append(_ id: String, _ kind: ItemKind, signature: Int) {
            nextIDs.append(id)
            nextRows[id] = RowModel(id: id, kind: kind, signature: signature)
        }

        if snapshot.hidden > 0 {
            var h = Hasher()
            h.combine(snapshot.hidden)
            append("banner/loadMore", .loadMore(nextCount: min(snapshot.hidden, 10), hidden: snapshot.hidden), signature: h.finalize())
        } else if transcript.truncated, !transcript.entries.isEmpty, store.history.state != .complete {
            var h = Hasher()
            h.combine(store.history.state)
            h.combine(store.history.entries.count)
            h.combine(config.filter.promptsOnly)
            h.combine(store.cursor != nil)
            append("banner/truncated", .truncated, signature: h.finalize())
        }

        var hasReview = false
        for row in snapshot.rows {
            switch row.kind {
            case .divider:
                hasReview = false
                let id = Self.idString(row.id)
                append(id, .divider, signature: config.filter.promptsOnly ? 1 : 0)
            case let .prompt(turnId, text, isLatest, collapsedMeta, spoken):
                let id = "prompt/\(turnId)"
                if isLatest { nextLatestPromptID = id }
                let brief = transcript.brief(turnId)
                let peeked = config.filter.isPeeked(turnId)
                var h = Hasher()
                h.combine(text); h.combine(isLatest); h.combine(collapsedMeta); h.combine(spoken)
                h.combine(config.filter.promptsOnly); h.combine(peeked); h.combine(brief != nil)
                append(id, .prompt(turnId: turnId, text: text, isLatest: isLatest, collapsedMeta: collapsedMeta, spoken: spoken, brief: brief, peeked: peeked), signature: h.finalize())
            case let .steps(tools):
                let turnId = Self.entryID(from: row.id)
                let expanded = expandedSteps.contains(turnId)
                let id = "steps/\(turnId)"
                var h = Hasher()
                h.combine(tools.count); h.combine(expanded)
                for t in tools { h.combine(t.callId); h.combine(t.title); h.combine(t.status) }
                append(id, .steps(turnId: turnId, tools: tools, expanded: expanded), signature: h.finalize())
                if expanded {
                    for tool in tools {
                        let tid = "tool/\(turnId)/\(tool.callId)"
                        var th = Hasher()
                        th.combine(tool.title); th.combine(tool.status); th.combine(tool.kind)
                        append(tid, .tool(tool), signature: th.finalize())
                    }
                }
            case let .markdownBlock(block):
                let id = Self.idString(row.id)
                append(id, .markdownBlock(block), signature: block.hashValue)
            case let .changes(files):
                if hasReview { continue }
                let turnId = Self.entryID(from: row.id)
                let expanded = expandedChanges.contains(turnId)
                let id = "changes/\(turnId)"
                var h = Hasher()
                h.combine(expanded); h.combine(files.count)
                for f in files { h.combine(f.path); h.combine(f.counts.added); h.combine(f.counts.removed) }
                append(id, .changes(turnId: turnId, files: files, expanded: expanded), signature: h.finalize())
            case let .entry(entry):
                let id = Self.idString(row.id)
                var h = Hasher()
                h.combine(entry.id)
                switch entry.kind {
                case let .user(t, f): h.combine(1); h.combine(t); h.combine(f)
                case let .agent(t): h.combine(2); h.combine(t)
                case let .thought(t): h.combine(3); h.combine(t)
                case let .tool(t): h.combine(4); h.combine(t.callId); h.combine(t.status); h.combine(t.title)
                case let .turn(s):
                    hasReview = s.end == .done && !transcript.readOnly
                    h.combine(5); h.combine(s.end); h.combine(s.durationMs); h.combine(s.endedMs); h.combine(s.tokens)
                case let .notice(n): h.combine(6); h.combine(n.text); h.combine(n.details)
                case .image: h.combine(7)
                }
                append(id, .entry(entry), signature: h.finalize())
            case let .agentMessage(entryId, text, message):
                let id = Self.idString(row.id)
                var h = Hasher()
                h.combine(text)
                h.combine(store.cursor?.epoch)
                switch interactionStates[entryId] {
                case nil:
                    h.combine(0)
                case let .answered(replyText):
                    h.combine(1)
                    h.combine(replyText)
                case let .queued(qid, replyText):
                    h.combine(2)
                    h.combine(qid)
                    h.combine(replyText)
                }
                append(id, .agentMessage(id: entryId, text: text, message: message), signature: h.finalize())
            case let .showFullHere(turnId):
                append("showFull/\(turnId)", .showFullHere(turnId: turnId), signature: 1)
            }
        }

        let home = model.fleet.machines.first { $0.id == key.device }?.home
        let asked = home?.secrets(forPane: key.pane) ?? []
        for secret in asked where !askedSecrets.contains(where: { $0.id == secret.id }) {
            askedSecrets.append(secret)
        }
        for secret in askedSecrets {
            // Still listed or not: a card whose request closed checks again.
            let open = asked.contains { $0.id == secret.id }
            append("secret/\(secret.id)", .secret(secret, asked: open), signature: open ? 1 : 2)
        }
        for queued in transcript.queued {
            var h = Hasher()
            h.combine(queued)
            append("queued/\(queued.id)", .queued(queued), signature: h.finalize())
        }
        for out in outgoing {
            var h = Hasher()
            h.combine(out.id); h.combine(out.text); h.combine(out.progress); h.combine(out.uploads.count)
            append("outgoing/\(out.id)", .outgoing(out, computer: computerName, agent: transcript.agent), signature: h.finalize())
        }
        if let problem = config.problem {
            append("problem", .problem(problem), signature: problem.hashValue)
        }

        // Components go with their messages, not when a filter hides them.
        if !store.components.isEmpty {
            let entries = Set(transcript.entries.map { "\($0.id)" })
            let drawn = Set(nextIDs.compactMap(Self.markdownEntry))
            store.components.retain { id in
                guard let entry = Self.markdownEntry(id), entries.contains(entry) else { return false }
                if case let .markdownBlock(.code(language, text, closed))? = nextRows[id]?.kind {
                    return ComponentFence.runs(language, text, closed: closed)
                }
                return !drawn.contains(entry)
            }
        }

        let oldIDs = orderedIDs
        let oldRows = rowsByID
        var reconfigureIDs: [String] = []
        var reloadIDs: [String] = []
        for id in nextIDs {
            if let old = oldRows[id], let next = nextRows[id], old.signature != next.signature {
                if Self.reuseID(for: old.kind) != Self.reuseID(for: next.kind) {
                    reloadIDs.append(id)
                } else {
                    reconfigureIDs.append(id)
                }
                cachedHeights.removeValue(forKey: id)
                hostedHeights.removeValue(forKey: id)
            }
        }
        let rearranged = nextIDs != oldIDs
        latestPromptRowID = nextLatestPromptID

        // Fast path: churn tick with identical transcript rows does ZERO table work!
        guard rearranged || !reconfigureIDs.isEmpty || !reloadIDs.isEmpty || (dataSource?.snapshot().numberOfItems ?? 0) == 0 else {
            return
        }

        // When a page arrives in a short chat, following the bottom would
        // hide the messages just requested. Keep the old first row in view.
        let anchor = oldIDs.first { !$0.hasPrefix("banner/") }
        let prepended = rearranged && oldIDs.first?.hasPrefix("banner/") == true
            && table.indexPathsForVisibleRows?.contains(where: { $0.row == 0 }) == true
            && anchor != nextIDs.first(where: { !$0.hasPrefix("banner/") })
        let wasAtLatest = atLatest
        orderedIDs = nextIDs
        rowsByID = nextRows

        guard let dataSource else { return }
        if rearranged || dataSource.snapshot().numberOfSections == 0 {
            var ds = NSDiffableDataSourceSnapshot<Int, String>()
            ds.appendSections([0])
            ds.appendItems(orderedIDs, toSection: 0)
            let present = Set(orderedIDs)
            let toReload = reloadIDs.filter(present.contains)
            let toReconfigure = reconfigureIDs.filter(present.contains)
            if !toReload.isEmpty { ds.reloadItems(toReload) }
            if !toReconfigure.isEmpty { ds.reconfigureItems(toReconfigure) }
            let animate = didInitialScroll && table.window != nil && !UIAccessibility.isReduceMotionEnabled
            dataSource.apply(ds, animatingDifferences: animate && !prepended)
        } else if !reconfigureIDs.isEmpty || !reloadIDs.isEmpty {
            var ds = dataSource.snapshot()
            if !reloadIDs.isEmpty { ds.reloadItems(reloadIDs) }
            if !reconfigureIDs.isEmpty { ds.reconfigureItems(reconfigureIDs) }
            dataSource.apply(ds, animatingDifferences: false)
            table.performBatchUpdates(nil)
        }

        if !didInitialScroll, !orderedIDs.isEmpty, table.bounds.height > 0 {
            didInitialScroll = true
            scrollToBottom(animated: false)
        } else if prepended, !userScrolling, let anchor, let path = dataSource.indexPath(for: anchor) {
            table.scrollToRow(at: path, at: .bottom, animated: false)
            updateScrollChrome()
        } else if wasAtLatest, !userScrolling {
            scrollToBottom(animated: false)
        } else {
            updateScrollChrome()
        }
    }

    private func restyle() {
        currentStyle = nil
        cachedHeights.removeAll()
        hostedHeights.removeAll()
        guard let dataSource else { return }
        var ds = dataSource.snapshot()
        ds.reloadItems(ds.itemIdentifiers)
        dataSource.applySnapshotUsingReloadData(ds)
    }

    /// The message a Markdown block's row is part of.
    private static func markdownEntry(_ id: String) -> String? {
        let parts = id.split(separator: "/")
        return parts.count == 3 && parts[0] == "md" ? String(parts[1]) : nil
    }

    private static func idString(_ id: ChatTurnRow.ID) -> String {
        switch id {
        case let .divider(e): "div/\(e)"
        case let .prompt(e): "prompt/\(e)"
        case let .steps(e): "steps/\(e)"
        case let .entry(e): "entry/\(e)"
        case let .markdownBlock(e, i): "md/\(e)/\(i)"
        case let .changes(e): "changes/\(e)"
        case let .showFullHere(e): "showFull/\(e)"
        }
    }

    private static func entryID(from id: ChatTurnRow.ID) -> EntryId {
        switch id {
        case let .divider(e), let .prompt(e), let .steps(e), let .entry(e),
             let .markdownBlock(e, _), let .changes(e), let .showFullHere(e):
            return e
        }
    }

    private static func reuseID(for kind: ItemKind) -> String {
        switch kind {
        case .divider:
            ChatDividerCell.reuseID
        case let .prompt(_, _, _, _, _, brief, _):
            brief == nil ? ChatPromptCell.reuseID : Self.hostedID
        case .steps:
            ChatStepsCell.reuseID
        case .tool, .agentMessage, .showFullHere, .loadMore, .truncated, .secret, .queued, .outgoing:
            Self.hostedID
        case let .markdownBlock(block):
            switch block {
            case .paragraph, .heading, .list: ChatTextBlockCell.reuseID
            case .quote: ChatQuoteCell.reuseID
            case let .code(language, text, closed):
                HTMLFence.isHTML(language) || ComponentFence.runs(language, text, closed: closed)
                    || FenceDiagram.draws(language: language, source: text, closed: closed) ? Self.hostedID : ChatCodeCell.reuseID
            case .rule: ChatDividerCell.reuseID
            case .table: Self.hostedID
            }
        case let .changes(_, _, expanded):
            expanded ? Self.hostedID : ChatChangesCollapsedCell.reuseID
        case let .entry(entry):
            switch entry.kind {
            case .thought: ChatLabelCell.reuseID
            default: Self.hostedID
            }
        case .problem:
            ChatTextBlockCell.reuseID
        }
    }

    // MARK: Cells

    private func makeCell(_ table: UITableView, _ indexPath: IndexPath, _ id: String) -> UITableViewCell {
        guard let row = rowsByID[id] else {
            return table.dequeueReusableCell(withIdentifier: Self.hostedID, for: indexPath)
        }
        let gap = spacing
        let openURL = actions.openURL

        switch row.kind {
        case .divider:
            let cell = table.dequeueReusableCell(withIdentifier: ChatDividerCell.reuseID, for: indexPath)
            (cell as? ChatDividerCell)?.show()
            return cell

        case let .prompt(_, text, _, collapsedMeta, spoken, brief, peeked):
            if let brief {
                return hostedCell(table, indexPath, id: id) {
                    BriefCard(text: text, brief: brief)
                }
            }
            let cell = table.dequeueReusableCell(withIdentifier: ChatPromptCell.reuseID, for: indexPath)
            (cell as? ChatPromptCell)?.show(
                text: text,
                spoken: spoken,
                promptsOnly: config.filter.promptsOnly,
                peeked: peeked,
                collapsedMeta: collapsedMeta,
                bottomPadding: gap,
                style: style
            )
            return cell

        case let .steps(_, tools, expanded):
            let cell = table.dequeueReusableCell(withIdentifier: ChatStepsCell.reuseID, for: indexPath)
            (cell as? ChatStepsCell)?.show(tools: tools, expanded: expanded, bottomPadding: expanded ? 4 : gap, style: style)
            return cell

        case let .tool(tool):
            return hostedCell(table, indexPath, id: id, bottomPadding: 6) {
                ToolRow(tool: tool)
            }

        case let .markdownBlock(block):
            switch block {
            case let .paragraph(text):
                let cell = table.dequeueReusableCell(withIdentifier: ChatTextBlockCell.reuseID, for: indexPath)
                let attr = style.attributedMarkdown(text)
                (cell as? ChatTextBlockCell)?.fork = { [weak self] in self?.responseAction(id) }
                (cell as? ChatTextBlockCell)?.show(attributed: attr, topPadding: 0, bottomPadding: gap, copySource: text, onOpenURL: openURL)
                return cell
            case let .heading(level, text):
                let cell = table.dequeueReusableCell(withIdentifier: ChatTextBlockCell.reuseID, for: indexPath)
                let h = style.headingStyle(level)
                let attr = style.attributedMarkdown(text, textStyle: h.textStyle, weight: h.weight, color: .label)
                (cell as? ChatTextBlockCell)?.fork = { [weak self] in self?.responseAction(id) }
                (cell as? ChatTextBlockCell)?.show(attributed: attr, topPadding: h.topPadding, bottomPadding: gap, isHeader: true, copySource: text, onOpenURL: openURL)
                return cell
            case let .list(ordered, start, items):
                let cell = table.dequeueReusableCell(withIdentifier: ChatTextBlockCell.reuseID, for: indexPath)
                let attr = style.attributedList(ordered: ordered, start: start, items: items)
                let copy = items.map(\.text).joined(separator: "\n")
                (cell as? ChatTextBlockCell)?.fork = { [weak self] in self?.responseAction(id) }
                (cell as? ChatTextBlockCell)?.show(attributed: attr, topPadding: 0, bottomPadding: gap, copySource: copy, onOpenURL: openURL)
                return cell
            case let .quote(text):
                let cell = table.dequeueReusableCell(withIdentifier: ChatQuoteCell.reuseID, for: indexPath)
                let attr = style.attributedMarkdown(text, color: .secondaryLabel)
                (cell as? ChatQuoteCell)?.fork = { [weak self] in self?.responseAction(id) }
                (cell as? ChatQuoteCell)?.show(attributed: attr, bottomPadding: gap, onOpenURL: openURL)
                return cell
            case let .code(language, text, _) where HTMLFence.isHTML(language):
                return hostedCell(table, indexPath, id: id) {
                    HTMLFenceCard(code: text)
                }
            case let .code(language?, text, closed) where FenceDiagram.draws(language: language, source: text, closed: closed):
                return hostedCell(table, indexPath, id: id) {
                    DiagramFenceCard(language: language, text: text)
                }
            case let .code(language, text, closed) where ComponentFence.runs(language, text, closed: closed):
                let component = store.components.component(id, source: text)
                return hostedCell(table, indexPath, id: id) {
                    ChatComponentCard(component: component)
                }
            case let .code(language, text, _):
                let cell = table.dequeueReusableCell(withIdentifier: ChatCodeCell.reuseID, for: indexPath)
                (cell as? ChatCodeCell)?.show(language: language, text: text, bottomPadding: gap, style: style)
                return cell
            case .rule:
                let cell = table.dequeueReusableCell(withIdentifier: ChatDividerCell.reuseID, for: indexPath)
                (cell as? ChatDividerCell)?.show()
                return cell
            case .table:
                return hostedCell(table, indexPath, id: id) {
                    BlockView(block: block)
                }
            }

        case let .changes(turnId, files, expanded):
            if !expanded {
                let cell = table.dequeueReusableCell(withIdentifier: ChatChangesCollapsedCell.reuseID, for: indexPath)
                (cell as? ChatChangesCollapsedCell)?.show(files: files, bottomPadding: gap, style: style)
                return cell
            }
            return hostedCell(table, indexPath, id: id) {
                VStack(alignment: .leading, spacing: 6) {
                    Button { [weak self] in
                        self?.toggleChanges(turnId)
                    } label: {
                        HStack(spacing: 8) {
                            Label("\(files.count) file\(files.count == 1 ? "" : "s") changed", systemImage: "doc.on.doc")
                                .foregroundStyle(.secondary)
                            Spacer(minLength: 4)
                            Image(systemName: "chevron.down").font(.caption.weight(.semibold)).foregroundStyle(.tertiary)
                        }
                        .font(.subheadline)
                        .padding(.vertical, 4)
                    }
                    .buttonStyle(.plain)
                    ForEach(files) { DiffBlock(file: $0) }
                }
            }

        case let .entry(entry):
            switch entry.kind {
            case let .turn(summary):
                return hostedCell(table, indexPath, id: id) {
                    ReviewFooter(entry: entry.id, summary: summary, store: store, open: actions.review,
                                 point: ResponsePoint.points([entry])[entry.id], fork: actions.fork) { [weak self] in
                        guard let self, !self.userScrolling, let path = self.dataSource?.indexPath(for: id),
                              self.table.cellForRow(at: path) != nil else { return }
                        self.table.scrollToRow(at: path, at: .none, animated: !UIAccessibility.isReduceMotionEnabled)
                    }.id(entry.id)
                }
            case let .thought(text):
                let cell = table.dequeueReusableCell(withIdentifier: ChatLabelCell.reuseID, for: indexPath)
                let attr = NSAttributedString(string: text, attributes: [.font: style.thoughtFont, .foregroundColor: UIColor.secondaryLabel])
                (cell as? ChatLabelCell)?.show(attributed: attr, topPadding: 0, bottomPadding: gap, maxLines: 4)
                return cell
            default:
                return hostedCell(table, indexPath, id: id) {
                    EntryView(entry: entry)
                }
            }

        case let .agentMessage(entryId, text, message):
            let epoch = store.cursor?.epoch
            return hostedCell(table, indexPath, id: id) {
                AgentMessageView(id: entryId, text: text, parsed: message, epoch: epoch)
            }

        case let .showFullHere(turnId):
            let turns = allTurns
            let showFull = actions.showFullHere
            return hostedCell(table, indexPath, id: id) {
                ChatShowFullRow { showFull(turnId, turns) }
            }

        case let .loadMore(nextCount, hidden):
            let loadEarlier = actions.loadEarlier
            return hostedCell(table, indexPath, id: id) {
                Button(action: loadEarlier) {
                    Label("Show \(nextCount) earlier of \(hidden)", systemImage: "arrow.up.circle")
                        .font(.subheadline.weight(.medium))
                }
                .buttonStyle(.glass)
                .frame(maxWidth: .infinity)
            }

        case .truncated:
            return hostedCell(table, indexPath, id: id) { historyButton(promptsOnly: config.filter.promptsOnly) }

        case let .secret(secret, asked):
            return hostedCell(table, indexPath, id: id) {
                AgentInteractionCard(interaction: secret.interaction, secretRequest: secret.id, secretAsked: asked)
                    .id(secret.id)
            }

        case let .queued(queued):
            let sendNow = actions.sendNow
            let edit = actions.editQueued
            let unqueue = actions.unqueue
            return hostedCell(table, indexPath, id: id) {
                QueuedRow(queued: queued, sendNow: { sendNow(queued) }, remove: { unqueue(queued) }, edit: { edit(queued) })
            }

        case let .outgoing(out, computer, agent):
            return hostedCell(table, indexPath, id: id) {
                OutgoingRow(outgoing: out, computer: computer, agent: agent)
            }

        case let .problem(text):
            let cell = table.dequeueReusableCell(withIdentifier: ChatTextBlockCell.reuseID, for: indexPath)
            let attr = NSAttributedString(string: text, attributes: [.font: style.footnoteFont, .foregroundColor: UIColor.systemRed])
            (cell as? ChatTextBlockCell)?.show(attributed: attr, topPadding: 0, bottomPadding: gap, selectable: false, onOpenURL: nil)
            return cell
        }
    }

    private func hostedCell<Content: View>(
        _ table: UITableView,
        _ indexPath: IndexPath,
        id: String,
        bottomPadding: CGFloat? = nil,
        @ViewBuilder content: () -> Content
    ) -> UITableViewCell {
        let cell = table.dequeueReusableCell(withIdentifier: Self.hostedID, for: indexPath)
        let model = model
        let effects = store.effects
        let replies = interactionStates
        let replyAction = actions.sendChatReply
        let pictures = chatPictures
        let device = key.device
        let pane = key
        let padBottom = bottomPadding ?? spacing
        cell.contentConfiguration = UIHostingConfiguration {
            content()
                .frame(maxWidth: ChatColumn.maxReadableWidth, alignment: .leading)
                .frame(maxWidth: .infinity)
                .environment(model)
                .environment(\.chatEffects, effects)
                .environment(\.interactionReplies, replies)
                .environment(\.sendChatReply, replyAction)
                .environment(\.chatPane, pane)
                .environment(\.chatPictures, pictures)
                .opensScreenLinks(on: device)
                .browsesLinks(schemes: MarkdownView.webSchemes)
        }
        .margins(.horizontal, ChatColumn.minPadding)
        .margins(.top, 0)
        .margins(.bottom, padBottom)
        cell.backgroundConfiguration = .clear()
        cell.selectionStyle = .none
        return cell
    }

    // MARK: Exact Cached Heights

    private func columnWidth() -> CGFloat {
        let w = table.bounds.width > 0 ? table.bounds.width : 393
        return ChatColumn.frame(in: w).width
    }

    private func exactHeight(for id: String) -> CGFloat? {
        let width = columnWidth()
        if abs(width - heightCacheWidth) > 0.5 {
            cachedHeights.removeAll()
            heightCacheWidth = width
        }
        if let h = cachedHeights[id] { return h }
        guard let row = rowsByID[id] else { return nil }
        let gap = spacing

        let computed: CGFloat?
        switch row.kind {
        case .divider:
            computed = config.filter.promptsOnly ? 5 : 13
        case let .prompt(_, text, _, collapsedMeta, spoken, brief, _):
            if brief != nil {
                computed = nil
            } else {
                computed = ChatPromptCell.height(
                    text: text, spoken: spoken, promptsOnly: config.filter.promptsOnly,
                    collapsedMeta: collapsedMeta, width: width, bottomPadding: gap, style: style
                )
            }
        case let .steps(_, _, expanded):
            computed = ChatStepsCell.height(bottomPadding: expanded ? 4 : gap, style: style)
        case let .changes(_, _, expanded):
            computed = expanded ? nil : ChatChangesCollapsedCell.height(bottomPadding: gap, style: style)
        case let .markdownBlock(block):
            switch block {
            case let .paragraph(text):
                computed = style.measureTextView(style.attributedMarkdown(text), width: width) + gap
            case let .heading(level, text):
                let h = style.headingStyle(level)
                let attr = style.attributedMarkdown(text, textStyle: h.textStyle, weight: h.weight, color: .label)
                computed = h.topPadding + style.measureTextView(attr, width: width) + gap
            case let .list(ordered, start, items):
                let attr = style.attributedList(ordered: ordered, start: start, items: items)
                computed = style.measureTextView(attr, width: width) + gap
            case let .quote(text):
                let attr = style.attributedMarkdown(text, color: .secondaryLabel)
                computed = style.measureTextView(attr, width: max(width - 13, 20)) + gap
            case let .code(language, text, closed) where HTMLFence.isHTML(language) || ComponentFence.runs(language, text, closed: closed)
                || FenceDiagram.draws(language: language, source: text, closed: closed):
                computed = nil
            case let .code(_, text, _):
                computed = ChatCodeCell.height(text: text, bottomPadding: gap, style: style)
            case .rule:
                computed = 9 + gap
            case .table:
                computed = nil
            }
        case let .entry(entry):
            switch entry.kind {
            case let .thought(text):
                let attr = NSAttributedString(string: text, attributes: [.font: style.thoughtFont])
                computed = min(ceil(style.thoughtFont.lineHeight) * 4, style.measureTextView(attr, width: width)) + gap
            default:
                computed = nil
            }
        case let .problem(text):
            let attr = NSAttributedString(string: text, attributes: [.font: style.footnoteFont])
            computed = style.measureTextView(attr, width: width) + gap
        default:
            computed = nil
        }
        if let computed { cachedHeights[id] = computed }
        return computed
    }

    func tableView(_ tableView: UITableView, heightForRowAt indexPath: IndexPath) -> CGFloat {
        guard let id = dataSource?.itemIdentifier(for: indexPath) else { return UITableView.automaticDimension }
        return exactHeight(for: id) ?? UITableView.automaticDimension
    }

    func tableView(_ tableView: UITableView, estimatedHeightForRowAt indexPath: IndexPath) -> CGFloat {
        guard let id = dataSource?.itemIdentifier(for: indexPath) else { return 48 }
        return exactHeight(for: id) ?? hostedHeights[id] ?? 64
    }

    func tableView(_ tableView: UITableView, willDisplay cell: UITableViewCell, forRowAt indexPath: IndexPath) {
        guard let id = dataSource?.itemIdentifier(for: indexPath), exactHeight(for: id) == nil else { return }
        hostedHeights[id] = cell.bounds.height
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        guard let id = dataSource?.itemIdentifier(for: indexPath), let row = rowsByID[id] else { return }
        switch row.kind {
        case let .prompt(turnId, _, _, _, _, brief, _) where config.filter.promptsOnly && brief == nil:
            actions.togglePeek(turnId)
        case let .steps(turnId, _, _):
            toggleSteps(turnId)
        case let .changes(turnId, _, false):
            toggleChanges(turnId)
        default:
            break
        }
    }

    private func toggleSteps(_ turnId: EntryId) {
        if expandedSteps.contains(turnId) {
            expandedSteps.remove(turnId)
        } else {
            expandedSteps.insert(turnId)
        }
        cachedHeights.removeValue(forKey: "steps/\(turnId)")
        follower.refresh()
    }

    private func toggleChanges(_ turnId: EntryId) {
        if expandedChanges.contains(turnId) {
            expandedChanges.remove(turnId)
        } else {
            expandedChanges.insert(turnId)
        }
        cachedHeights.removeValue(forKey: "changes/\(turnId)")
        hostedHeights.removeValue(forKey: "changes/\(turnId)")
        follower.refresh()
    }

    // MARK: Scroll Tracking (Zero SwiftUI Geometry Proxies)

    private func updateScrollChrome() {
        let inset = table.adjustedContentInset
        let contentH = table.contentSize.height
        let containerH = table.bounds.height
        let offsetY = table.contentOffset.y
        let awayNow = contentH - offsetY - containerH > 240
        let end = contentH + inset.bottom - containerH
        let atEnd = offsetY >= end - 8
        if userScrolling || atEnd || offsetY < end - 120 { atLatest = atEnd }

        let pastEndNow = ChatScroll.pastEnd(
            offset: offsetY,
            contentHeight: contentH,
            containerHeight: containerH,
            insetTop: inset.top,
            insetBottom: inset.bottom
        )
        overshot = pastEndNow
        if pastEndNow, !userScrolling {
            scrollToBottom(animated: false)
        }

        var promptAboveNow = false
        if !config.filter.promptsOnly, let pid = latestPromptRowID, let ip = dataSource?.indexPath(for: pid) {
            let rect = table.rectForRow(at: ip)
            promptAboveNow = rect.maxY < offsetY + inset.top
        }
        topBars.update(
            offset: offsetY,
            contentHeight: contentH,
            containerHeight: containerH,
            insetTop: inset.top,
            insetBottom: inset.bottom,
            userScrolling: userScrolling
        )
        chrome?.update(away: awayNow, promptAbove: promptAboveNow, topBarsHidden: topBars.hidden)
    }

    func scrollViewWillBeginDragging(_ scrollView: UIScrollView) {
        userScrolling = true
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        follower.scrolled()
        updateScrollChrome()
    }

    func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate decelerate: Bool) {
        if !decelerate {
            userScrolling = false
            updateScrollChrome()
        }
    }

    func scrollViewDidEndDecelerating(_ scrollView: UIScrollView) {
        userScrolling = false
        updateScrollChrome()
    }
}
