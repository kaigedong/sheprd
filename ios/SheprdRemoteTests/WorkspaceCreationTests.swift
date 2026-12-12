import SheprdGitHub
import SheprdRemoteCore
import SwiftUI
import XCTest
@testable import SheprdRemote

@MainActor
final class WorkspaceCreationTests: XCTestCase {
    private func creation(shell: Bool = false, automatic: Bool = false, prompt: String = "") -> PendingCreation {
        let request = NewWorkspaceRequest(cwd: "/repo", agent: "codex", prompt: prompt, opens: shell ? .shell : nil)
        return PendingCreation(
            device: "mac", remote: "job", request: request, tabTitle: shell ? "Terminal" : "Codex",
            started: .now, navigations: 0, openAutomatically: automatic, choices: nil, step: .startingChat
        )
    }

    private func result(_ json: String = #"{"workspace":"w","pane":"p","prompted":true}"#) throws -> Created {
        try JSONDecoder().decode(Created.self, from: Data(json.utf8))
    }

    func testIssueWithoutPaneKeepsEditedPromptAfterOpeningWorkspace() throws {
        let model = AppModel()
        let previousAgent = model.recentAgent
        defer { model.recentAgent = previousAgent }
        let issue = IssueRoute(host: try XCTUnwrap(GitHubHost("github.com")), owner: "luma", repo: "atlas", number: 42, url: nil)
        for automatic in [true, false] {
            var item = creation(automatic: automatic, prompt: "Edited\nprompt")
            item.issue = issue
            model.creations = [item]
            model.finishCreation(item.id, try result(#"{"workspace":"w","prompted":false}"#))
            if !automatic { model.act(on: item.id) }
            XCTAssertEqual(model.pendingWorkspace, WorkspaceKey(device: "mac", workspace: "w"))
            XCTAssertEqual(model.unsentIssuePrompts.last?.id, item.id)
            XCTAssertEqual(model.unsentIssuePrompts.last?.text, item.request.prompt)
            XCTAssertTrue(model.creations.isEmpty)
        }
        XCTAssertEqual(model.unsentIssuePrompts.count, 2)
    }

    func testBackgroundWaitsForOpenEvenWhenStillOnSameScreen() throws {
        let model = AppModel()
        let previousAgent = model.recentAgent
        defer { model.recentAgent = previousAgent }
        let pane = PaneKey(device: "mac", pane: "p")
        for shell in [false, true] {
            let item = creation(shell: shell)
            let created = try result()
            model.creations = [item]
            model.pendingRoute = nil
            model.finishCreation(item.id, created)
            XCTAssertNil(model.pendingRoute)
            XCTAssertNil(model.pendingWorkspace)
            XCTAssertEqual(model.creations.first?.outcome, .ready(created))
            model.act(on: item.id)
            XCTAssertEqual(model.pendingRoute, shell ? .term(pane, title: "Terminal") : .chat(pane, title: "Codex"))
            XCTAssertTrue(model.creations.isEmpty)
        }
    }

    func testOpenCanUseWorkspaceWhileWaitingForPane() throws {
        let model = AppModel()
        let item = creation(shell: true)
        model.creations = [item]
        model.finishCreation(item.id, try result(#"{"workspace":"w"}"#))
        XCTAssertNil(model.pendingWorkspace)
        model.act(on: item.id)
        XCTAssertEqual(model.pendingWorkspace, WorkspaceKey(device: "mac", workspace: "w"))
    }

    func testSelectedChatDoesNotHideBackgroundCompletion() async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        let window = UIWindow(windowScene: scene)
        let state = WindowState()
        state.typing = 1 // A chat or terminal is open beside the sidebar.
        let model = AppModel()
        let item = creation(shell: true)
        model.creations = [item]
        model.finishCreation(item.id, try result())

        // The host reserves room above the content instead of covering the composer.
        let visible = expectation(description: "Background completion is on screen")
        let host = UIHostingController(rootView: Color.clear
            .onGeometryChange(for: CGFloat.self, of: { $0.frame(in: .global).minY }) { top in
                if top >= window.safeAreaInsets.top + Tokens.Size.tapTargetIOS { visible.fulfill() }
            }
            .connectionToast(pairing: .constant(false))
            .environment(state)
            .environment(model))
        window.rootViewController = host
        window.isHidden = false
        defer { window.isHidden = true; window.rootViewController = nil }
        await fulfillment(of: [visible], timeout: 3)
        XCTAssertNil(model.pendingRoute)
    }

    func testAutomaticCreationStillOpensOnlyIfPersonStayed() throws {
        let model = AppModel()
        for moved in [false, true] {
            let item = creation(shell: true, automatic: true)
            model.creations = [item]
            model.pendingRoute = nil
            model.navigations = moved ? 1 : 0
            model.finishCreation(item.id, try result())
            XCTAssertEqual(model.pendingRoute == nil, moved)
            XCTAssertEqual(model.creations.isEmpty, !moved)
        }
    }
}
