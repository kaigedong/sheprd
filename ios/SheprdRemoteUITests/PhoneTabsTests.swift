import UIKit
import XCTest

/// A phone's tabs: the avatar opens the account sheet, Ask and New
/// Workspace sit in the bar above the tabs and hide as the list scrolls down,
/// and the Search tab finds chats and GitHub items.
final class PhoneTabsTests: XCTestCase {
    @MainActor
    func testSearchAppearsOnlyWhileExploringDemoOnUnpairedPhone() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Exercises the iPhone tab bar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-provisionalAlerts", "YES", "-AppleLanguages", "(en)"]
        app.launch()

        let explore = app.buttons["Explore the Demo"]
        let search = app.tabBars.buttons["Search"].firstMatch
        XCTAssertTrue(explore.waitForExistence(timeout: 10))
        XCTAssertFalse(app.searchFields.firstMatch.exists)
        XCTAssertFalse(search.exists)

        explore.tap()
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        app.buttons["End"].tap()
        XCTAssertTrue(explore.waitForExistence(timeout: 5))
        XCTAssertFalse(app.searchFields.firstMatch.exists)
        XCTAssertFalse(search.exists)
    }

    @MainActor
    func testWorkspaceBackendIsSelectableInOneTap() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Opens New Workspace from the iPhone tab bar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-AppleLanguages", "(en)"]
        app.launch()
        let create = app.buttons["newWorkspace"].firstMatch
        XCTAssertTrue(create.waitForExistence(timeout: 10))
        create.tap()

        let segments = app.segmentedControls.buttons
        let herdr = segments["Herdr"]
        XCTAssertTrue(herdr.waitForExistence(timeout: 5))
        XCTAssertFalse(segments["Herdr 1"].exists)
        XCTAssertFalse(segments["Herdr 2"].exists)
        for label in ["tmux", "T3 Code"] {
            XCTAssertTrue(segments[label].isHittable, label)
        }
        segments["tmux"].tap()
        XCTAssertTrue(segments["tmux"].isSelected)
        herdr.tap()
        XCTAssertTrue(herdr.isSelected)
        XCTAssertFalse(segments["tmux"].isSelected)
    }

    @MainActor
    func testWorkspaceAgentDefaults() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Opens New Workspace from the iPhone tab bar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-AppleLanguages", "(en)"]
        app.launch()
        let create = app.buttons["newWorkspace"].firstMatch
        XCTAssertTrue(create.waitForExistence(timeout: 10))
        create.tap()
        XCTAssertTrue(app.segmentedControls.buttons["Herdr"].waitForExistence(timeout: 8))
        app.swipeUp()
        app.buttons["Claude"].firstMatch.tap()
        let toggle = app.switches["workspaceAutoAccept"].firstMatch
        XCTAssertTrue(toggle.waitForExistence(timeout: 5))
        let original = toggle.value as? String
        toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        XCTAssertNotEqual(toggle.value as? String, original)
        let summary = app.buttons["workspaceAgentDefaults"].firstMatch
        summary.tap()
        XCTAssertTrue(app.navigationBars["Claude defaults"].waitForExistence(timeout: 4))
        attach(app, "Agent defaults")
        let nextModel = summary.label.contains("Opus") ? "Sonnet" : "Opus"
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Model,")).firstMatch.tap()
        app.buttons[nextModel].firstMatch.tap()
        app.buttons["Done"].firstMatch.tap()
        XCTAssertTrue(summary.waitForExistence(timeout: 4))
        XCTAssertTrue(summary.label.contains(nextModel))
        attach(app, "New Workspace")
        app.buttons["Gemini"].firstMatch.tap()
        XCTAssertFalse(summary.exists)
        app.buttons["Claude"].firstMatch.tap()
        XCTAssertTrue(summary.label.contains(nextModel))
        XCTAssertNotEqual(toggle.value as? String, original)
    }

    @MainActor
    func testSearchReopensWithKeyboard() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Exercises the iPhone tab bar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-provisionalAlerts", "YES", "-AppleLanguages", "(en)"]
        app.launch()

        let search = app.tabBars.buttons["Search"].firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 10))
        search.tap()
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5))

        // Closing the tab and selecting it again should take just one tap.
        app.buttons["Close"].firstMatch.tap()
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 5))
        search.tap()
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5))

        // Scrolling leaves the field visible without the keyboard.
        let field = app.searchFields.firstMatch
        let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.52))
        start.press(forDuration: 0.05, thenDragTo: start.withOffset(CGVector(dx: 0, dy: 100)))
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 5))
        field.tap()
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5))

        // Library has its own search. Back must restore the tab bar field
        // so a tap edits it instead of moving it out of the navigation bar.
        app.buttons["Media"].firstMatch.tap()
        app.navigationBars["Library"].buttons.firstMatch.tap()
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        XCTAssertGreaterThan(field.frame.midY, app.frame.midY)
        field.tap()
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5))
        field.typeText("relay")
        XCTAssertEqual(field.value as? String, "relay")
    }

    @MainActor
    func testAccessoryFoldsOnScrollAndSearchFindsGitHub() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Exercises the iPhone tab bar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-gitHubDemo", "YES", "-AppleLanguages", "(en)"]
        app.launch()

        XCTAssertTrue(app.buttons["newWorkspace"].firstMatch.waitForExistence(timeout: 10))
        XCTAssertEqual(app.buttons["newWorkspace"].firstMatch.label, "New Workspace")
        let ask = app.buttons["ask"].firstMatch
        XCTAssertTrue(ask.exists)
        attach(app, "Home, Ask across the bar")

        // Search is a button of its own beside the tabs, not one of them.
        let search = app.buttons["Search"].firstMatch
        let gitHub = app.buttons["GitHub"].firstMatch
        XCTAssertGreaterThan(search.frame.minX - gitHub.frame.maxX, 8)

        // Scrolling down hides it, with nothing left between the minimized
        // tab and Search; a tap on that tab brings it back with the tabs.
        app.swipeUp(velocity: .fast)
        let hidden = expectation(for: NSPredicate { _, _ in !ask.exists || !ask.isHittable }, evaluatedWith: nil)
        wait(for: [hidden], timeout: 5)
        XCTAssertFalse(app.buttons["newWorkspace"].firstMatch.exists)
        attach(app, "Home scrolled, Ask hidden")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.13, dy: 0.94)).tap()
        let back = expectation(for: NSPredicate { _, _ in ask.exists && ask.isHittable }, evaluatedWith: nil)
        wait(for: [back], timeout: 5)
        attach(app, "Home scrolled, Ask back")
        app.swipeDown(velocity: .fast)

        // The avatar opens the account sheet.
        app.buttons["account"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Pair a Computer"].waitForExistence(timeout: 5))
        app.buttons["Close"].firstMatch.tap()

        // Search finds pull requests and issues too.
        app.tabBars.buttons["Search"].firstMatch.tap()
        let field = app.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText("relay")
        XCTAssertTrue(app.staticTexts["Pull Requests"].waitForExistence(timeout: 10))
        XCTAssertTrue(app.staticTexts["Issues"].exists)
        attach(app, "Search: relay")
    }

    @MainActor
    func testMorningRecapWaitsForATapAndPreparesADraft() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Exercises the iPhone Ask bar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-demoMorning", "YES", "-AppleLanguages", "(en)"]
        app.launch()
        let bulb = app.buttons["morningRecap"].firstMatch
        XCTAssertTrue(bulb.waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["ask"].firstMatch.isHittable)
        XCTAssertFalse(app.buttons["Remind me in 4 hours"].exists)
        attach(app, "Morning bulb")
        bulb.tap()
        let ask = app.buttons["Ask an agent what to tackle first"].firstMatch
        XCTAssertTrue(ask.waitForExistence(timeout: 5))
        attach(app, "Morning recap")
        ask.tap()
        let field = app.descendants(matching: .any)["askField"].firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        XCTAssertTrue((field.value as? String)?.contains("sheprd-demo/forecast/pull/412") == true)
    }

    /// What is typed in the quick question stays when it is closed, and a
    /// question the demo cannot ask says why and keeps its words.
    @MainActor
    func testAskKeepsItsWords() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Exercises the iPhone tab bar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-AppleLanguages", "(en)"]
        app.launch()
        let ask = app.buttons["ask"].firstMatch
        XCTAssertTrue(ask.waitForExistence(timeout: 10))
        ask.tap()
        let field = app.descendants(matching: .any)["askField"].firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        field.typeText("Which flags?")
        attach(app, "Ask, typed")
        app.buttons["Close"].firstMatch.tap()
        XCTAssertTrue(ask.waitForExistence(timeout: 5))
        ask.tap()
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        XCTAssertEqual(field.value as? String, "Which flags?")
    }

    @MainActor
    private func attach(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
