import SheprdRemoteCore
import SwiftUI
import UIKit
import XCTest
@testable import SheprdRemote

@MainActor
final class ChatLinkBannerTests: XCTestCase {
    func testOfflineContinuesTheDelayAndRecoveryResetsIt() async throws {
        let model = AppModel()
        var machine = try XCTUnwrap(DemoFleet.machines().first)
        let online = machine.status
        machine.lastKnownStatus = online
        func setLink(_ status: LinkStatus) {
            machine.status = status
            model.fleet.signals.update(from: [machine])
        }

        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        let window = UIWindow(windowScene: scene)
        let host = UIHostingController(rootView: ChatLinkBanner(device: machine.id).environment(model))
        host.safeAreaRegions = []
        window.rootViewController = host
        window.isHidden = false
        defer { window.isHidden = true }

        func visible() -> Bool {
            host.sizeThatFits(in: CGSize(width: 360, height: 200)).height >= Tokens.Size.tapTargetIOS
        }

        let clock = ContinuousClock()
        let offline = LinkStatus.offline(reason: "The connection failed")
        for attempt in 1...2 {
            let start = clock.now
            setLink(attempt == 1 ? .connecting : offline)
            try await clock.sleep(until: start + .milliseconds(800))
            XCTAssertFalse(visible())
            if attempt == 1 { setLink(offline) }
            try await clock.sleep(until: start + .milliseconds(1400))
            XCTAssertFalse(visible())
            // Allow for rendering, but stay well short of a restarted timer at 2.3 s.
            try await clock.sleep(until: start + .milliseconds(1850))
            XCTAssertTrue(visible())
            setLink(online)
            try await Task.sleep(for: .milliseconds(350))
            XCTAssertFalse(visible())
        }
    }
}
