import Foundation
import SheprdRemoteCore
import XCTest
@testable import SheprdRemote

@MainActor
final class ChatRefreshTests: XCTestCase {
    private let key = PaneKey(device: "computer", pane: "chat")
    private let cursor = Cursor(epoch: UUID(), seq: 10)

    func testPromptButtonReportsRefreshAlongsideExpansionToVoiceOver() {
        XCTAssertEqual(PromptTitleRibbon.headerValue(open: false, refreshing: true), "Collapsed, updating chat")
        XCTAssertEqual(PromptTitleRibbon.headerValue(open: true, refreshing: true), "Expanded, updating chat")
        XCTAssertEqual(PromptTitleRibbon.headerValue(open: false, refreshing: false), "Collapsed")
        XCTAssertEqual(PromptTitleRibbon.headerValue(open: true, refreshing: false), "Expanded")
    }

    func testReopenBeforeDiskWriteFinishesAndAfterRelaunch() async throws {
        let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let cache = Cache(folder: root)
        let transcript = Transcript.sample
        cache.save(chat: Transcript(agent: "old"), cursor: nil, effects: nil, device: key.device, pane: key.pane, index: false)
        cache.save(chat: transcript, cursor: cursor, effects: nil, device: key.device, pane: key.pane, index: false)
        let store = ChatStore(key: key, cached: cache.chat(key.device, pane: key.pane))
        XCTAssertEqual(store.transcript, transcript)
        XCTAssertEqual(store.cursor, cursor)
        XCTAssertTrue(store.stale)
        XCTAssertFalse(store.connected)
        store.apply(.chatResumed(pane: key.pane, cursor: cursor, connected: true))
        XCTAssertFalse(store.stale)
        XCTAssertTrue(store.connected)
        let disk = Cache(folder: root)
        let deadline = ContinuousClock.now + .seconds(3)
        while disk.chat(key.device, pane: key.pane)?.cursor != cursor, ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTAssertEqual(disk.chat(key.device, pane: key.pane)?.transcript, transcript)
    }

    func testLateResumeCannotAuthorizeAnotherTranscriptOrEmptyChat() {
        for cached: Cache.CachedChat? in [nil, .init(cursor: cursor, transcript: .sample)] {
            let store = ChatStore(key: key, cached: cached)
            store.apply(.chatResumed(pane: key.pane, cursor: Cursor(epoch: UUID(), seq: 10), connected: true))
            XCTAssertEqual(store.cursor, cached?.cursor)
            XCTAssertEqual(store.transcript, cached?.transcript)
            XCTAssertTrue(store.stale)
            XCTAssertTrue(store.diverged)
            XCTAssertNil(store.resumeCursor)
            XCTAssertFalse(store.connected)
        }
    }

    func testCachedDetailsAreReadyBeforeLiveSubscription() {
        let model = AppModel()
        let transcript = Transcript.sample
        let store = ChatStore(key: key, cached: .init(cursor: cursor, transcript: transcript))
        let observer = ChatScreenObserver(key: key, fallbackTitle: "Weather widget")
        observer.attach(store: store, model: model)
        defer { observer.detach() }
        XCTAssertTrue(observer.hasTranscript)
        XCTAssertTrue(observer.stale)
        XCTAssertEqual(observer.composerTranscript, transcript)
        XCTAssertEqual(observer.promptCount, 2)
        XCTAssertFalse(observer.subtitle.isEmpty)
        XCTAssertEqual(store.resumeCursor, cursor)
    }

    func testClearWhileSnapshotWaitsForDisk() async throws {
        let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let file = root.appending(path: "computer/chats/chat.json")
        let storage = CacheStorage(folder: root)
        let blocked = DispatchSemaphore(value: 0)
        storage.write { _ = blocked.wait(timeout: .now() + 3) }
        storage.writeChat(.init(cursor: cursor, transcript: .sample), to: file)
        XCTAssertEqual(storage.pendingChat(at: file)?.cursor, cursor)
        storage.forgetChats(in: root.appending(path: "computer", directoryHint: .isDirectory))
        XCTAssertNil(storage.pendingChat(at: file))
        blocked.signal()
        await withCheckedContinuation { done in storage.write { done.resume() } }
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
    }

    func testRejectedBatchDoesNotAdvanceCachedCursor() throws {
        let transcript = Transcript.sample
        let store = ChatStore(key: key, cached: .init(cursor: cursor, transcript: transcript))
        store.apply(.chatResumed(pane: key.pane, cursor: cursor, connected: true))
        let json = """
        [{"cursor":{"epoch":"\(cursor.epoch)","seq":11},"change":{"change":"clients","count":9}},
         {"cursor":{"epoch":"\(cursor.epoch)","seq":12},"change":{"change":"append","id":9000,"text":"bad"}}]
        """
        let changes = try JSONDecoder().decode([CursorChange].self, from: Data(json.utf8))
        store.apply(.chatChanges(pane: key.pane, changes: changes))
        XCTAssertTrue(store.diverged)
        XCTAssertTrue(store.stale)
        XCTAssertEqual(store.cursor, cursor)
        XCTAssertEqual(store.transcript, transcript)
    }
}
