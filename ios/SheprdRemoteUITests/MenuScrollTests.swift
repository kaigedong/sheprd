import XCTest

/// iOS draws an open SwiftUI menu again whenever its window updates, which
/// scrolls it back to its top. `-demoChurn YES` changes the demo's fleet
/// and open chat every 0.3 s, as agents reporting and streaming do, so
/// these fail if a long menu is a SwiftUI `Menu` rather than a `StableMenu`.
final class MenuScrollTests: XCTestCase {
    @MainActor
    func testTheOpenIssueFilterKeepsItsPlaceWhileAgentsReport() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = [
            "-tab", "pullRequests", "-githubTabSection", "issues", "-gitHubDemo", "signedIn",
            "-gitHubDemoRefreshes", "YES", "-demo", "YES", "-demoChurn", "YES", "-AppleLanguages", "(en)",
            // Large text, so the menu is taller than the screen and scrolls.
            "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL",
        ]
        app.launch()
        let filter = app.buttons["Filter issues"]
        // A run before may have left it filtered.
        if !filter.waitForExistence(timeout: 10) {
            app.buttons["Filter issues, filtered"].tap()
            app.buttons["Show Open Issues"].tap()
        }
        XCTAssertTrue(filter.waitForExistence(timeout: 5))
        filter.tap()
        let closed = app.buttons["Closed"]
        XCTAssertTrue(closed.waitForExistence(timeout: 5))
        let top = closed.frame.minY

        let window = app.windows.firstMatch
        drag(window, from: 0.45, to: 0.05, velocity: .slow)
        let scrolled = closed.frame.minY
        XCTAssertLessThan(scrolled, top - 50, "The menu did not stay scrolled")
        // Ten times the fleet reports and the lists are set again.
        sleep(3)
        attachScreenshot(app, "Issue filter scrolled")
        XCTAssertTrue(closed.isHittable, "The menu closed")
        XCTAssertEqual(closed.frame.minY, scrolled, accuracy: 2, "The menu jumped back")
    }

    @MainActor
    func testTheOpenAttachMenuKeepsItsPlaceWhileTheChatStreams() throws {
        continueAfterFailure = false
        let shortcuts = (0..<25).map { ["id": "s\($0)", "title": "Shortcut \($0)", "text": "Shortcut text \($0)"] }
        let saved = try JSONSerialization.data(withJSONObject: ["shortcuts": shortcuts, "updated_ms": 1])
        let app = XCUIApplication()
        app.launchArguments = [
            "-demo", "YES", "-demoChurn", "YES", "-demoChat", "c1", "-hideDemoBar", "YES",
            "-provisionalAlerts", "YES", "-AppleLanguages", "(en)",
            "-sharedTextShortcuts", "<" + saved.map { String(format: "%02x", $0) }.joined() + ">",
        ]
        app.launch()
        let attach = app.buttons["Add photos, context, commands, shortcuts or skills"]
        XCTAssertTrue(attach.waitForExistence(timeout: 10))
        attach.tap()
        let shortcutsTab = app.segmentedControls.buttons["Shortcuts"]
        XCTAssertTrue(shortcutsTab.waitForExistence(timeout: 5))
        shortcutsTab.tap()
        let first = app.buttons["composerChoice.Shortcuts:s0"]
        XCTAssertTrue(first.waitForExistence(timeout: 5))
        XCTAssertTrue(first.isHittable)

        attachScreenshot(app, "Shortcut sheet")
        drag(app.windows.firstMatch, from: 0.85, to: 0.35, velocity: .slow)
        if first.isHittable {
            drag(app.windows.firstMatch, from: 0.85, to: 0.35, velocity: .slow)
        }
        XCTAssertFalse(first.exists && first.isHittable, "The menu did not stay scrolled")
        let shown = try XCTUnwrap(
            (1..<shortcuts.count).lazy.map { app.buttons["composerChoice.Shortcuts:s\($0)"] }.first { $0.exists && $0.isHittable },
            "The menu closed instead of scrolling"
        )
        let scrolled = shown.frame.minY
        sleep(3)
        attachScreenshot(app, "Attach menu scrolled")
        XCTAssertTrue(shown.isHittable, "The menu closed")
        XCTAssertEqual(shown.frame.minY, scrolled, accuracy: 2, "The menu moved")
        XCTAssertFalse(first.exists && first.isHittable, "The menu jumped back")
    }

    @MainActor
    func testSlashInsertsShortcut() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        let saved = Data(#"{"shortcuts":[{"id":"ship","title":"Ship","text":"Commit my changes"}],"updated_ms":1}"#.utf8)
        app.launchArguments = [
            "-demo", "YES", "-demoChat", "c1", "-hideDemoBar", "YES", "-draft", "",
            "-provisionalAlerts", "YES", "-sharedTextShortcuts",
            "<" + saved.map { String(format: "%02x", $0) }.joined() + ">",
        ]
        app.launch()
        let field = app.textViews.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.tap()
        field.typeText("/shi")
        let match = app.buttons["composerChoice.Shortcuts:ship"]
        XCTAssertTrue(match.waitForExistence(timeout: 5))
        attachScreenshot(app, "Slash results")
        match.tap()
        XCTAssertEqual(field.value as? String, "Commit my changes")
    }

    /// Scrolls the open menu by dragging from one height of the screen to
    /// another: slowly, to move it as far as the finger, or fast, as a
    /// thumb flicks.
    @MainActor
    private func drag(_ window: XCUIElement, from: CGFloat, to: CGFloat, velocity: XCUIGestureVelocity) {
        window.coordinate(withNormalizedOffset: CGVector(dx: 0.4, dy: from)).press(
            forDuration: 0.05,
            thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.4, dy: to)),
            withVelocity: velocity,
            thenHoldForDuration: velocity == .slow ? 0.1 : 0
        )
        sleep(1)
    }

    @MainActor
    private func attachScreenshot(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
