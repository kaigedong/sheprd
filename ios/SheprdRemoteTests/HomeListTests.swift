import SheprdRemoteCore
import UIKit
import XCTest
@testable import SheprdRemote

/// Home's UIKit list: rows keep their content until their agent changes,
/// a row's height is worked out once and holds, and an update that moves
/// rows waits for the list to come to rest.
@MainActor
final class HomeListTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    private func rows(now: Date? = nil) -> [HomeRow] {
        let now = now ?? self.now
        return DemoData.computers.flatMap { computer -> [HomeRow] in
            let workspaces = DemoData.home(of: computer.device, now: now)?.workspaces ?? []
            return workspaces.flatMap { workspace in
                workspace.chats.map { HomeRow.chat(ChatItem(computer: computer, workspace: workspace, chat: $0)) }
                    + workspace.terminals.filter { $0.agent != nil }
                    .map { HomeRow.agent(TerminalItem(computer: computer, workspace: workspace, terminal: $0)) }
            }
        }
    }

    private func sections(_ rows: [HomeRow]) -> [AgentSort.Section<HomeRow>] {
        var chats: [ChatItem] = [], agents: [TerminalItem] = []
        for row in rows {
            switch row {
            case let .chat(item): chats.append(item)
            case let .agent(item): agents.append(item)
            }
        }
        return HomeRow.sections(.recent, chats: chats, agents: agents)
    }

    private func state(_ builder: HomeListBuilder, _ rows: [HomeRow], folded: Set<String> = [], at now: Date? = nil) -> HomeListState {
        builder.state(
            sections(rows), sort: .recent, folded: { folded.contains($0) }, showsComputer: true, unpaired: [], now: now ?? self.now,
            pullRequest: { _ in nil }
        )
    }

    func testUnchangedRowsKeepTheirContent() throws {
        let builder = HomeListBuilder()
        let rows = rows()
        XCTAssertGreaterThan(rows.count, 2, "the demo lists several agents")
        let first = state(builder, rows)
        let again = state(builder, rows)
        for (id, content) in first.contents {
            XCTAssertTrue(again.contents[id] === content, "\(id) was built again though nothing changed")
        }

        // One chat goes unread: only its row is built again.
        var changed = rows
        guard let index = changed.firstIndex(where: { if case .chat = $0 { true } else { false } }),
              case var .chat(item) = changed[index] else { return XCTFail("the demo has a chat") }
        var chat = item.chat
        chat.unread = !(chat.unread ?? false)
        item = ChatItem(computer: item.computer, workspace: item.workspace, chat: chat)
        changed[index] = .chat(item)
        let after = state(builder, changed)
        for (id, content) in after.contents where id != changed[index].id {
            XCTAssertTrue(first.contents[id] === content, "\(id) was built again though it did not change")
        }
        let old = try XCTUnwrap(first.contents[changed[index].id])
        let new = try XCTUnwrap(after.contents[changed[index].id])
        XCTAssertFalse(old.looks(like: new), "the unread row draws differently")
        XCTAssertEqual(after.arrangement, first.arrangement, "no row moved")
    }

    func testAMinuteLaterRowsAreBuiltAgain() {
        let builder = HomeListBuilder()
        let rows = rows()
        let first = state(builder, rows)
        let later = state(builder, rows, at: now.addingTimeInterval(61))
        XCTAssertTrue(first.contents.contains { later.contents[$0.key] !== $0.value }, "times such as 5m age")
    }

    func testAFoldedSectionKeepsItsCountButNoRows() {
        let builder = HomeListBuilder()
        let rows = rows()
        let keys = Set(sections(rows).map { ChatList.key($0, sort: .recent) })
        let folded = state(builder, rows, folded: keys)
        XCTAssertTrue(folded.sections.allSatisfy(\.rows.isEmpty))
        XCTAssertEqual(folded.sections.reduce(0) { $0 + $1.count }, rows.count)
        XCTAssertTrue(folded.contents.isEmpty)
    }

    func testTheLastRowAndOnesBeforeACardHaveNoSeparator() {
        let builder = HomeListBuilder()
        let state = state(builder, rows())
        for ids in state.sections.map(\.rows) where !ids.isEmpty {
            XCTAssertTrue(state.unseparated.contains(ids[ids.count - 1]))
            for (index, id) in ids.dropLast().enumerated() {
                let beforeCard = state.contents[ids[index + 1]]?.card != nil
                XCTAssertEqual(state.unseparated.contains(id), beforeCard, id)
            }
        }
    }

    func testAQuestionIsACardAndAWorkingTurnCountsInItsLine() throws {
        let contents = state(HomeListBuilder(), rows()).contents.values
        for content in contents {
            guard content.id.hasPrefix("chat/"), case let .chat(item)? = rows().first(where: { $0.id == content.id }) else { continue }
            XCTAssertEqual(content.card != nil, item.question != nil, content.id)
            if item.working, item.chat.summary?.turnStartedMs != nil {
                guard case .running? = content.face.line?.clock else { return XCTFail("\(content.id) works without its time") }
                XCTAssertEqual(content.face.trailing, .none, "\(content.id) says its time twice")
            }
        }
    }

    /// A demo chat's row with its summary as `change` leaves it.
    private func content(lastAnswer: Date? = nil, _ change: (inout Home.ChatRow) -> Void) throws -> HomeRowContent {
        let item = try XCTUnwrap(rows().compactMap { row -> ChatItem? in
            if case let .chat(item) = row, item.question == nil { item } else { nil }
        }.first)
        var chat = item.chat
        chat.status = .idle
        chat.unread = nil
        change(&chat)
        let row = HomeRow.chat(ChatItem(computer: item.computer, workspace: item.workspace, chat: chat, lastAnswer: lastAnswer))
        return HomeRowContent.make(row, grouped: false, showsComputer: true, pullRequest: nil, now: now)
    }

    func testFooterProtectsHostWhenSecondComputerAppears() throws {
        let sample = try XCTUnwrap(rows().compactMap { row -> ChatItem? in
            if case let .chat(item) = row, item.question == nil { item } else { nil }
        }.first)
        var computer = sample.computer
        computer.name = "framework"
        var workspace = sample.workspace
        workspace.label = String(repeating: "long workspace ", count: 12)
        workspace.unopenedCommits = nil
        var chat = sample.chat
        chat.summary = nil
        chat.status = .idle
        chat.unread = false
        let row = HomeRow.chat(ChatItem(computer: computer, workspace: workspace, chat: chat, lastAnswer: .now))
        let builder = HomeListBuilder()
        func build(_ showsComputer: Bool) throws -> HomeRowContent {
            let state = builder.state(
                sections([row]), sort: .recent, folded: { _ in false }, showsComputer: showsComputer,
                unpaired: [], now: now, pullRequest: { _ in nil }
            )
            return try XCTUnwrap(state.contents[row.id])
        }
        let single = try build(false)
        let multi = try build(true)
        XCTAssertNil(single.face.host)
        XCTAssertEqual(multi.face.host, " · framework")
        XCTAssertTrue(multi.face.accessibility.contains(computer.name))
        XCTAssertNil(try build(false).face.host)
        let style = HomeRowStyle(traits: UITraitCollection(preferredContentSizeCategory: .large), titleLines: 1, detailLines: 1)
        let layout = multi.layout(style, width: 360, leading: 20, trailing: 20)
        XCTAssertEqual(layout.status.maxX, layout.detail.maxX, accuracy: 0.5)
        XCTAssertEqual(layout.status.midY, layout.place.midY, accuracy: 1)
        XCTAssertGreaterThan(layout.place.minY, layout.detail.maxY)
        XCTAssertGreaterThan(layout.place.width, 0)
        XCTAssertLessThanOrEqual(layout.place.maxX, layout.host.minX)
        XCTAssertEqual(layout.host.width, TextMeasure.width(" · framework", font: style.caption))
        XCTAssertLessThan(layout.host.maxX, layout.glyph.minX)
        XCTAssertGreaterThan(single.layout(style, width: 360, leading: 20, trailing: 20).place.width, layout.place.width)

        let narrow = multi.layout(style, width: 210, leading: 20, trailing: 20)
        XCTAssertGreaterThan(narrow.status.minY, narrow.host.maxY)
        XCTAssertEqual(narrow.host.width, layout.host.width)
        XCTAssertLessThanOrEqual(narrow.status.maxY, narrow.height)
        let grouped = HomeRowContent.make(row, grouped: true, showsComputer: true, pullRequest: nil, now: now)
        let statusOnly = grouped.layout(style, width: 360, leading: 20, trailing: 20)
        XCTAssertEqual(statusOnly.host, .zero)
        XCTAssertEqual(statusOnly.place, .zero)
        XCTAssertEqual(statusOnly.status.maxX, layout.status.maxX)
    }

    func testAStoppedAgentsRowHasItsLineRailAndButton() throws {
        let traits = UITraitCollection(preferredContentSizeCategory: .large)
        let style = HomeRowStyle(traits: traits, titleLines: 1, detailLines: 1)
        let layout = { (content: HomeRowContent) in content.layout(style, width: 360, leading: 20, trailing: 20) }
        let answered = now.addingTimeInterval(-660)
        let failed = try content(lastAnswer: answered) {
            $0.summary?.standing = .failed
            $0.summary?.status = .failed(message: "agent stopped answering", restarts: true)
        }
        XCTAssertEqual(failed.face.line?.words, "Failed · agent stopped answering")
        XCTAssertEqual(failed.face.rail, .blocked)
        XCTAssertEqual(failed.face.trailing, .time("11m", unread: false))
        let shown = layout(failed)
        XCTAssertGreaterThanOrEqual(shown.status.minY, shown.detail.maxY)
        XCTAssertGreaterThanOrEqual(shown.button.minY, max(shown.status.maxY, shown.place.maxY))
        XCTAssertLessThanOrEqual(shown.button.maxY, shown.height)

        let older = try content { $0.summary?.status = .failed(message: "", restarts: false) }
        XCTAssertNil(older.face.line?.action, "only a computer that can restart it is asked to")
        XCTAssertEqual(layout(older).button, .zero)
        XCTAssertLessThan(layout(older).height, shown.height)
    }

    func testTheLineCarriesTheTimeAndBackgroundWorkDashesTheRail() throws {
        let answered = now.addingTimeInterval(-180)
        let finished = try content(lastAnswer: answered) { $0.unread = true }
        XCTAssertEqual(finished.face.line?.text(at: now), "Finished 3m ago")
        XCTAssertEqual(finished.face.trailing, .none)
        XCTAssertTrue(finished.face.unread)
        let background = try content(lastAnswer: answered) { $0.summary?.running = 1 }
        XCTAssertEqual(background.face.rail, .working)
        XCTAssertTrue(background.face.dashedRail)
        XCTAssertEqual(background.face.trailing, .time("3m", unread: false))
    }

    func testARowsLayoutIsWorkedOutOnceAndFitsItsText() throws {
        let traits = UITraitCollection(preferredContentSizeCategory: .large)
        let one = HomeRowStyle(traits: traits, titleLines: 1, detailLines: 1)
        let five = HomeRowStyle(traits: traits, titleLines: 5, detailLines: 5)
        let contents = state(HomeListBuilder(), rows()).contents.values.filter { $0.card == nil }
        XCTAssertFalse(contents.isEmpty)
        for content in contents {
            let short = content.layout(one, width: 360, leading: 20, trailing: 20)
            XCTAssertGreaterThanOrEqual(short.height, HomeRowStyle.minimumHeight)
            XCTAssertEqual(content.layout(one, width: 360, leading: 20, trailing: 20).height, short.height)
            let tall = content.layout(five, width: 360, leading: 20, trailing: 20)
            XCTAssertGreaterThanOrEqual(tall.height, short.height, "more lines never shorten a row")
            // Everything sits inside the row, the text right of the leading rail.
            for frame in [short.title, short.detail, short.rail] {
                XCTAssertGreaterThanOrEqual(frame.minY, 0, content.id)
                XCTAssertLessThanOrEqual(frame.maxY, short.height, content.id)
            }
            XCTAssertGreaterThan(short.title.minX, short.rail.maxX)
            XCTAssertLessThanOrEqual(short.title.maxX, short.chevron.minX)
            if !content.face.place.isEmpty {
                XCTAssertGreaterThanOrEqual(short.place.minY, short.detail.maxY, content.id)
                XCTAssertLessThanOrEqual(short.place.maxY, short.height, content.id)
            }
            if content.face.unread {
                XCTAssertGreaterThan(short.dot.width, 0, content.id)
                XCTAssertGreaterThanOrEqual(short.dot.minX, short.title.maxX, content.id)
                if short.time.width > 0 {
                    XCTAssertLessThan(short.dot.maxX, short.time.minX, content.id)
                }
            }
        }
    }

    func testTheListReadsTheModelButNotWhileScrolling() throws {
        final class Rows { var rows: [HomeRow] = [] }
        let source = Rows()
        source.rows = rows()
        let controller = HomeListController(model: AppModel(), window: nil)
        controller.loadViewIfNeeded()
        let sections = sections
        controller.show(
            HomeListFeed(sort: .recent) { (sections(source.rows), []) },
            titleLines: RowLines.titleDefault, detailLines: RowLines.detailDefault
        )
        controller.refresh()
        let listed = { controller.state.sections.reduce(0) { $0 + $1.rows.count } }
        XCTAssertEqual(listed(), source.rows.count)

        // A row goes while the person scrolls: nothing moves until the
        // list comes to rest.
        source.rows.removeLast()
        controller.isScrolling = { true }
        controller.modelChanged()
        XCTAssertTrue(controller.stale)
        XCTAssertEqual(listed(), source.rows.count + 1)

        controller.isScrolling = { false }
        controller.refresh()
        XCTAssertFalse(controller.stale)
        XCTAssertEqual(listed(), source.rows.count)
    }

    func testTerminalPreviewKeepsCustomTabNameWhenWorkspaceHidden() throws {
        guard let base = rows().compactMap({ row -> TerminalItem? in
            if case let .agent(item) = row { return item }
            return nil
        }).first else {
            return XCTFail("the demo lists a terminal agent")
        }

        // Custom tab name stays visible alongside screen preview when grouped under workspace.
        var named = base.terminal
        named.label = "tests"
        named.agent?.title = "Run suite"
        named.agent?.preview = "14 passed"
        let namedItem = TerminalItem(computer: base.computer, workspace: base.workspace, terminal: named)
        XCTAssertEqual(RowText.terminalPreview(of: namedItem, showsWorkspace: false), "tests · 14 passed")
        XCTAssertEqual(RowText.terminalPreview(of: namedItem, showsWorkspace: true), "14 passed")

        // Numbered or duplicate tab labels are omitted rather than repeated.
        var numbered = named
        numbered.label = "2"
        let numberedItem = TerminalItem(computer: base.computer, workspace: base.workspace, terminal: numbered)
        XCTAssertEqual(RowText.terminalPreview(of: numberedItem, showsWorkspace: false), "14 passed")

        var duplicate = named
        duplicate.label = "Run suite"
        let duplicateItem = TerminalItem(computer: base.computer, workspace: base.workspace, terminal: duplicate)
        XCTAssertEqual(RowText.terminalPreview(of: duplicateItem, showsWorkspace: false), "14 passed")

        // Without a screen preview, the custom tab label stands on its own.
        var noPreview = named
        noPreview.agent?.preview = nil
        let noPreviewItem = TerminalItem(computer: base.computer, workspace: base.workspace, terminal: noPreview)
        XCTAssertEqual(RowText.terminalPreview(of: noPreviewItem, showsWorkspace: false), "tests")
    }

    func testDifferentiateWithoutColorUsesDistinctStatusSymbolsAndFits() throws {
        let symbols = [
            Home.AgentStatus.blocked.railSymbol,
            Home.AgentStatus.working.railSymbol,
            Home.AgentStatus.done.railSymbol,
        ].compactMap { $0 }
        XCTAssertEqual(Set(symbols).count, 3, "blocked, working, and done must use distinct shapes")
        XCTAssertNil(Home.AgentStatus.idle.railSymbol)
        XCTAssertNil(Home.AgentStatus.unknown.railSymbol)

        let traits = UITraitCollection(preferredContentSizeCategory: .large)
        let style = HomeRowStyle(traits: traits, titleLines: 1, detailLines: 1, differentiateWithoutColor: true)
        let contents = state(HomeListBuilder(), rows()).contents.values.filter { $0.card == nil }
        XCTAssertFalse(contents.isEmpty)
        for content in contents {
            let layout = content.layout(style, width: 360, leading: 20, trailing: 20)
            XCTAssertEqual(layout.rail.width, HomeRowStyle.railSymbolSide)
            XCTAssertEqual(layout.rail.height, HomeRowStyle.railSymbolSide)
            XCTAssertGreaterThanOrEqual(layout.rail.minX, 0, content.id)
            XCTAssertLessThan(layout.rail.maxX, layout.title.minX, content.id)
            XCTAssertGreaterThanOrEqual(layout.rail.minY, 0, content.id)
            XCTAssertLessThanOrEqual(layout.rail.maxY, layout.height, content.id)
        }
    }
}
