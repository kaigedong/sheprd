import SheprdRemoteCore
import XCTest
@testable import SheprdRemote

/// The Library's list and its way back to chats, over the demo's computers.
@MainActor
final class LibraryFeedTests: XCTestCase {
    private func demo() -> AppModel {
        let model = AppModel()
        model.startDemo()
        return model
    }

    func testAFeedMergesWhatTheComputersList() async {
        let model = demo()
        let feed = LibraryFeed()
        await feed.load(LibraryQuery(), fleet: model.fleet)
        XCTAssertEqual(feed.entries.map(\.id).count, Set(feed.entries.map(\.id)).count)
        XCTAssertEqual(feed.entries.first?.sources.count, 2)
        let devices = Dictionary(uniqueKeysWithValues: DemoData.computers.map { ($0.name, $0.device) })
        for entry in feed.entries { XCTAssertEqual(entry.owner, devices[entry.item.host.label]) }
        XCTAssertFalse(feed.reading)
        XCTAssertTrue(feed.answered)
        XCTAssertFalse(feed.outdated)
        XCTAssertEqual(feed.counts?.link, feed.entries.filter { $0.item.kind == .link }.count)
        XCTAssertNil(feed.nextPage)
    }

    func testAFeedSaysItReadsBeforeAnythingAnswers() async {
        let model = demo()
        let feed = LibraryFeed()
        XCTAssertFalse(feed.shows(LibraryQuery()))
        let load = Task { await feed.load(LibraryQuery(kind: .link), fleet: model.fleet) }
        await Task.yield()
        XCTAssertTrue(feed.shows(LibraryQuery(kind: .link)))
        await load.value
        XCTAssertFalse(feed.shows(LibraryQuery(kind: .media)), "another kind's items never pass for it")
    }

    func testOnlyTheRequestingWindowCanConsumeItsCurrentJump() throws {
        let library = ChatJumps()
        let other = ChatJumps()
        let pane = PaneKey(device: "studio", pane: "c1")
        library.request(.saved(31), in: pane)
        let first = try XCTUnwrap(library.request(for: pane))
        XCTAssertNil(other.request(for: pane))
        XCTAssertFalse(other.finish(first))
        library.request(.saved(31), in: pane)
        XCTAssertFalse(library.finish(first))
        let current = try XCTUnwrap(library.request(for: pane))
        XCTAssertTrue(library.finish(current))
        XCTAssertNil(library.request(for: pane))
    }

    func testShowInChatOpensTheChatWhileItIsListed() throws {
        let model = demo()
        let items = DemoData.library(LibraryQuery()).items
        var open = try XCTUnwrap(items.first { $0.pane == "c1" })
        open.entry = 1521
        let route = model.fleet.libraryRoute(LibraryEntry(item: open, sources: [DemoData.laptop.device]))
        XCTAssertEqual(route?.entry, 1521)
        XCTAssertEqual(route?.route, .chat(PaneKey(device: DemoData.studio.device, pane: "c1"), title: "Weather widget"))

        let closed = try XCTUnwrap(items.first { $0.pane == nil })
        XCTAssertNil(model.fleet.libraryRoute(LibraryEntry(item: closed, sources: [DemoData.studio.device])))
    }

    func testAnUnknownComputersPaneOpensNoOtherChat() {
        let model = demo()
        let item = LibrarySentItem(id: "x", kind: .media, at: 1, host: LibraryHost(id: "elsewhere", label: "elsewhere"), chat: "Another chat", pane: "c1")
        XCTAssertNil(model.fleet.libraryRoute(LibraryEntry(item: item, sources: [DemoData.studio.device])))
    }

    func testSwipingPastAPictureReleasesItsDownloadedCopy() async throws {
        let model = demo()
        let picture = try XCTUnwrap(DemoData.library(LibraryQuery(kind: .media)).items.first { $0.kept })
        let entry = LibraryEntry(item: picture, sources: [DemoData.studio.device])
        let downloads = LibraryDownloads()
        await downloads.load(entry, fleet: model.fleet)
        let url = try XCTUnwrap(downloads.file(entry.id)?.url)
        downloads.keepPictures([entry.id])
        XCTAssertTrue(FileManager.default.fileExists(atPath: url.path))
        downloads.keepPictures([])
        XCTAssertFalse(FileManager.default.fileExists(atPath: url.path))
    }

    func testAPurgedFileIsNotAskedFor() async throws {
        let model = demo()
        let purged = try XCTUnwrap(DemoData.library(LibraryQuery()).items.first { !$0.kept })
        let entry = LibraryEntry(item: purged, sources: [DemoData.studio.device])
        let downloads = LibraryDownloads()
        await downloads.load(entry, fleet: model.fleet)
        XCTAssertTrue(downloads.isPurged(entry))
        XCTAssertNil(downloads.file(entry.id))
    }
}
