import XCTest

final class ShareSessionTests: XCTestCase {
    @MainActor
    func testLongRelayUsesTheSameRowHeightAsAShortRelay() {
        let app = XCUIApplication()
        app.launchArguments = ["-sampleChat", "YES", "-session", "YES", "-share", "YES",
                               "-provisionalAlerts", "YES", "-AppleLanguages", "(en)"]
        app.launch()

        let relay = app.descendants(matching: .any)["share-relay"]
        XCTAssertTrue(relay.waitForExistence(timeout: 10))
        XCTAssertTrue(relay.label.contains("/remote-session-sharing"))
        let longHeight = relay.frame.height
        XCTAssertGreaterThanOrEqual(longHeight, 44)
        relay.tap()

        let short = app.buttons["relay.sheprd.org"]
        XCTAssertTrue(short.waitForExistence(timeout: 5))
        short.tap()
        let changed = NSPredicate(format: "label CONTAINS %@", "relay.sheprd.org")
        let updated = XCTNSPredicateExpectation(predicate: changed, object: relay)
        XCTAssertEqual(XCTWaiter.wait(for: [updated], timeout: 5), .completed)
        XCTAssertEqual(relay.frame.height, longHeight, accuracy: 1)
    }
}
