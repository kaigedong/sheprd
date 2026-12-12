import SheprdRemoteCore
import SwiftUI
import XCTest
@testable import SheprdRemote

/// The GitHub tab's path holds pull requests and issues beside routes, so
/// `stackPush` remembers where its routes went to go back to one.
@MainActor
final class PathRoutesTests: XCTestCase {
    private let workspace = Route.workspace(WorkspaceKey(device: DemoData.studio.device, workspace: "w1"))
    private let chat = Route.chat(PaneKey(device: DemoData.studio.device, pane: "p1"), title: "Claude")

    func testLateContinuationCannotNavigateAfterDismissalOrReplaceANewerSheet() {
        let old = ConversationDestination()
        var current: ConversationDestination?
        XCTAssertFalse(old.finish(ifPresented: &current))

        let next = ConversationDestination()
        current = next
        XCTAssertFalse(old.finish(ifPresented: &current))
        XCTAssertEqual(current?.id, next.id)
        XCTAssertTrue(next.finish(ifPresented: &current))
        XCTAssertNil(current)
        XCTAssertFalse(next.finish(ifPresented: &current))
    }

    func testWorkspacePillGoesBackToTheWorkspaceBelowTheChat() {
        var routes = PathRoutes()
        var path = NavigationPath()
        path.append(42) // A pull request opened before it.
        routes.push(workspace, onto: &path)
        routes.push(chat, onto: &path)
        XCTAssertEqual(path.count, 3)

        routes.push(workspace, onto: &path)
        XCTAssertEqual(path.count, 2, "pops the chat rather than pushing the workspace again")
    }

    func testRoutePoppedByBackIsPushedAgain() {
        var routes = PathRoutes()
        var path = NavigationPath()
        routes.push(workspace, onto: &path)
        path.removeLast()
        routes.trim(to: path.count)
        path.append(42) // Another pull request takes its place.

        routes.push(workspace, onto: &path)
        XCTAssertEqual(path.count, 2)
    }
}
