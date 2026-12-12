import Foundation
import SheprdRemoteCore
import XCTest
@testable import SheprdRemote

@MainActor
final class UsageSummaryStoreTests: XCTestCase {
    private let key = UsageSummaryStore.Key(device: "studio", range: .month, host: "local")
    private let summary = UsageSummary(range: .month, since: 1, until: 2, bucket: .day, totals: UsageTotals())

    func testReconnectReplacesPendingChallengeAndIgnoresItsLateTimeout() async {
        let store = UsageSummaryStore()
        let first = UUID()
        let (started, signal) = AsyncStream.makeStream(of: Void.self)
        var challenge: CheckedContinuation<Void, Never>?
        let old = Task {
            await store.load(key, connection: first, force: false) {
                await withCheckedContinuation { continuation in
                    challenge = continuation
                    signal.finish()
                }
                throw URLError(.timedOut)
            }
        }
        for await _ in started {}
        XCTAssertEqual(store.entries[key]?.loading, true)
        await store.load(key, connection: first, force: true) {
            XCTFail("Already reading on this connection")
            return nil
        }
        await store.load(key, connection: UUID(), force: false) { self.summary }
        XCTAssertEqual(store.entries[key]?.summary, summary)
        challenge?.resume()
        await old.value
        XCTAssertEqual(store.entries[key]?.summary, summary)
        XCTAssertNil(store.entries[key]?.error)
        XCTAssertEqual(store.entries[key]?.loading, false)
    }

    func testRetryClearsTimeoutBeforeAnswerAndKeepsCachedSummary() async {
        let store = UsageSummaryStore()
        let first = UUID()
        await store.load(key, connection: first, force: false) { self.summary }
        await store.load(key, connection: first, force: true) { throw URLError(.timedOut) }
        XCTAssertNotNil(store.entries[key]?.error)
        XCTAssertEqual(store.entries[key]?.loading, false)
        // A cancelled retry must not make the failed refresh look fresh.
        await store.load(key, connection: UUID(), force: false) { throw URLError(.cancelled) }
        XCTAssertNotNil(store.entries[key]?.error)
        await store.load(key, connection: UUID(), force: false) {
            XCTAssertEqual(store.entries[self.key]?.loading, true)
            XCTAssertNil(store.entries[self.key]?.error)
            XCTAssertEqual(store.entries[self.key]?.summary, self.summary)
            return self.summary
        }
        XCTAssertNil(store.entries[key]?.error)
        XCTAssertEqual(store.entries[key]?.loading, false)
        await store.load(key, connection: UUID(), force: false) {
            XCTFail("A fresh successful read survives a reconnect")
            return nil
        }
    }

    func testCancelledReadDoesNotMarkOldDataFresh() async {
        let store = UsageSummaryStore()
        await store.load(key, connection: UUID(), force: false) { throw URLError(.cancelled) }
        XCTAssertNil(store.entries[key]?.error)
        XCTAssertNil(store.entries[key]?.readAt)
        XCTAssertEqual(store.entries[key]?.loading, false)
    }
}
