import Foundation
import Testing
@testable import SheprdRemoteCore

struct ChatHistoryTests {
    private let epoch = UUID()

    private func transcript(_ ids: [EntryId]) -> Transcript {
        var live = Transcript(agent: "Agent")
        live.truncated = true
        live.entries = ids.map { Entry(id: $0, kind: .user(text: "hello", files: 0)) }
        return live
    }

    @Test func loadsBeforeOldestWithoutChangingLiveEntries() throws {
        var history = ChatHistory()
        let live = transcript([4, 5])
        let requestStart = history.begin(live, epoch: epoch)
        let request = try #require(requestStart)
        #expect(request.before == 4)
        #expect(history.state == .loading)
        #expect(history.begin(live, epoch: epoch) == nil)
        let json = """
        {"entries":[{"id":2,"kind":{"type":"user","text":"why?"}},
                    {"id":3,"kind":{"type":"agent","text":"because"}}],"has_more":true,"trimmed":false}
        """
        let page = try JSONDecoder().decode(ChatHistory.Page.self, from: Data(json.utf8))
        let accepted = history.receive(page, for: request)
        #expect(accepted)
        #expect(live.entries.map(\.id) == [4, 5])
        let earlierStart = history.begin(live, epoch: epoch)
        let earlier = try #require(earlierStart)
        #expect(earlier.before == 2)
        let duplicate = history.receive(page, for: request)
        #expect(!duplicate)
        history.receive(.init(entries: transcript([1]).entries, hasMore: false, trimmed: false), for: earlier)
        #expect(history.entries.map(\.id) == [1, 2, 3])
        #expect(history.state == .complete)
        #expect(history.begin(live, epoch: epoch) == nil)
        let prompts = TurnFilterState(promptsOnly: true)
        let turns = ChatTurns.split(history.entries + live.entries)
        #expect(prompts.visibleTurns(from: turns, shownTurns: 1).turns.count == 4)
    }

    @Test func failureAllowsRetryAndInvalidPagesAreAtomic() throws {
        var history = ChatHistory()
        let live = transcript([4])
        let requestStart = history.begin(live, epoch: epoch)
        let request = try #require(requestStart)
        history.fail(request, message: "offline")
        #expect(history.state == .failed("offline"))
        for ids: [EntryId] in [[3, 4], [3, 3], [3, 2], []] {
            let retryStart = history.begin(live, epoch: epoch)
            let retry = try #require(retryStart)
            history.fail(request, message: "late failure")
            #expect(history.state == .loading)
            history.receive(.init(entries: transcript(ids).entries, hasMore: true, trimmed: false), for: retry)
            #expect(history.entries.isEmpty)
            guard case .failed = history.state else { Issue.record("Expected a retry"); return }
        }
        let lastStart = history.begin(live, epoch: epoch)
        let last = try #require(lastStart)
        history.receive(.init(entries: [], hasMore: false, trimmed: true), for: last)
        #expect(history.state == .trimmed)
        #expect(history.begin(live, epoch: epoch) == nil)
    }

    @Test func slidingWindowReconnectAndSessionReplacement() throws {
        var history = ChatHistory()
        let live = transcript([3, 4])
        let requestStart = history.begin(live, epoch: epoch)
        let request = try #require(requestStart)
        let next = transcript([4, 5])
        history.update(from: live, epoch: epoch, to: next, epoch: epoch)
        history.receive(.init(entries: transcript([2]).entries, hasMore: true, trimmed: false), for: request)
        #expect(history.entries.map(\.id) == [2, 3])
        history.update(from: next, epoch: epoch, to: live, epoch: epoch)
        #expect(history.entries.map(\.id) == [2])
        let pendingStart = history.begin(live, epoch: epoch)
        let pending = try #require(pendingStart)
        history.update(from: live, epoch: epoch, to: live, epoch: UUID())
        history.receive(.init(entries: transcript([1]).entries, hasMore: false, trimmed: false), for: pending)
        #expect(history.state == .available)
        #expect(history.entries.isEmpty)
    }

    private func screenshotTool() throws -> Tool {
        let json = #"{"call_id":"screen","title":"Screenshots","status":"completed"}"#
        var tool = try JSONDecoder().decode(Tool.self, from: Data(json.utf8))
        let image = ChatImage(data: String(repeating: "A", count: 4 * 1024 * 1024), mimeType: "image/png")
        tool.content = [.image(image), .text("Result"), .image(image)]
        return tool
    }

    @Test func toolImagesAloneReachTheHistoryLimit() throws {
        var history = ChatHistory()
        let live = transcript([4])
        let tool = try screenshotTool()
        for id: EntryId in [3, 2, 1] {
            let start = history.begin(live, epoch: epoch)
            let request = try #require(start)
            let entry = Entry(id: id, kind: .tool(tool))
            history.receive(.init(entries: [entry], hasMore: true, trimmed: false), for: request)
        }
        #expect(history.entries.map(\.id) == [1, 2, 3])
        #expect(history.state == .limit)
        #expect(history.begin(live, epoch: epoch) == nil)
    }

    @Test func pageCrossingImageLimitKeepsOnlyTheContiguousSuffix() throws {
        var history = ChatHistory()
        let live = transcript([8])
        let tool = try screenshotTool()
        let image = ChatImage(data: "AAAA", mimeType: "image/png")
        let pages = [
            [Entry(id: 7, kind: .image(author: .agent, image: image))],
            [Entry(id: 6, kind: .tool(tool))],
            [Entry(id: 5, kind: .tool(tool))],
            [Entry(id: 2, kind: .agent(text: "Earlier")), Entry(id: 3, kind: .tool(tool)),
             Entry(id: 4, kind: .agent(text: "Later"))],
        ]
        for page in pages {
            let start = history.begin(live, epoch: epoch)
            let request = try #require(start)
            history.receive(.init(entries: page, hasMore: page.count == 1, trimmed: false), for: request)
        }
        #expect(history.entries.map(\.id) == [4, 5, 6, 7])
        #expect(history.state == .limit)
    }

    @Test func boundedHistoryAndDisjointSnapshots() throws {
        var history = ChatHistory()
        let live = transcript([100])
        for id in (68...99).reversed() {
            let start = history.begin(live, epoch: epoch)
            let request = try #require(start)
            let page = transcript([EntryId(UInt64(id))])
            history.receive(.init(entries: page.entries, hasMore: true, trimmed: false), for: request)
        }
        #expect(history.state == .limit)
        #expect(history.begin(live, epoch: epoch) == nil)
        history.update(from: live, epoch: epoch, to: transcript([123]), epoch: epoch)
        #expect(history.entries.isEmpty)
        #expect(history.state == .available)
    }
}
