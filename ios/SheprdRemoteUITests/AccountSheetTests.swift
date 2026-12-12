import UIKit
import XCTest

/// A phone's tabs: the avatar opens the account sheet, and the floating New
/// Workspace shows only on a tab's first screen, also when a page opens
/// over it outside the tab's path (a pull request from the GitHub tab).
final class AccountSheetTests: XCTestCase {
    @MainActor
    func testAvatarOpensSheetAndNewWorkspaceLeavesPushedPages() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Exercises the iPhone tab bar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-gitHubDemo", "YES", "-AppleLanguages", "(en)"]
        app.launch()

        let newWorkspace = app.buttons["New Workspace"].firstMatch
        XCTAssertTrue(newWorkspace.waitForExistence(timeout: 10))

        app.buttons["account"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Pair a Computer"].waitForExistence(timeout: 5))
        app.buttons["Close"].firstMatch.tap()
        XCTAssertTrue(app.buttons["account"].firstMatch.waitForExistence(timeout: 5))

        app.tabBars.buttons["GitHub"].tap()
        let teleport = app.staticTexts["Teleport: carry checkpoints across hosts"]
        XCTAssertTrue(teleport.waitForExistence(timeout: 10))
        XCTAssertTrue(newWorkspace.waitForExistence(timeout: 5))
        teleport.tap()
        XCTAssertTrue(app.navigationBars["#1345"].waitForExistence(timeout: 5))
        XCTAssertFalse(newWorkspace.waitForExistence(timeout: 2), "New Workspace stays on the GitHub tab's first screen")
        app.navigationBars["#1345"].buttons.firstMatch.tap()
        XCTAssertTrue(newWorkspace.waitForExistence(timeout: 5))
    }

    @MainActor
    func testReportAProblemOpensBrowserOverSettings() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Exercises the iPhone account sheet.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = [
            "-demo", "YES", "-hideDemoBar", "YES", "-tab", "settings",
            "-accountDetent", "large", "-linkOpening", "sheprd", "-AppleLanguages", "(en)",
        ]
        app.launch()

        XCTAssertTrue(app.buttons["accountHeader"].firstMatch.waitForExistence(timeout: 10))
        let report = app.buttons["Report a Problem"].firstMatch
        for _ in 0..<6 where !(report.exists && report.isHittable) { app.swipeUp() }
        XCTAssertTrue(report.isHittable)
        report.tap()

        // Browser controls appear even if GitHub is unreachable.
        XCTAssertTrue(app.navigationBars.buttons["Open in Safari"].waitForExistence(timeout: 5))
        app.navigationBars.buttons["Done"].tap()
        XCTAssertTrue(report.wait(for: \.isHittable, toEqual: true, timeout: 5))
    }

    /// The avatar's exclamation mark is explained under the name, and a tap
    /// on the header opens Computers.
    @MainActor
    func testHeaderSaysWhyAComputerNeedsALookAndOpensComputers() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Exercises the iPhone tab bar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-demoUnpaired", "YES", "-hideDemoBar", "YES", "-AppleLanguages", "(en)"]
        app.launch()

        let account = app.buttons["account"].firstMatch
        XCTAssertTrue(account.waitForExistence(timeout: 10))
        account.tap()
        let header = app.buttons["accountHeader"].firstMatch
        XCTAssertTrue(header.waitForExistence(timeout: 5))
        XCTAssertTrue(header.label.contains("1 unpaired"), header.label)
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "account-header-unpaired"
        shot.lifetime = .keepAlways
        add(shot)
        header.tap()
        XCTAssertTrue(app.navigationBars["Computers"].waitForExistence(timeout: 5))
    }
}
