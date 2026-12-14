import Foundation
import XCTest
@testable import SheprdRemote

@MainActor
final class InstallVerificationTests: XCTestCase {
    private let target = InstallTarget(page: "https://example.org/install/file?b=so.pen.tempo&v=0.2.0",
                                       version: "0.2.0", filename: "Tempo-202612131941.ipa")

    func testVerifiesOnlyTheRequestedVersionAndBuildAfterRelaunch() throws {
        let suite = UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let state = InstallVerification(defaults: defaults)
        XCTAssertEqual(state.status(for: target), .ready)
        state.requested(target)
        XCTAssertEqual(state.status(for: target), .requested)
        let url = try XCTUnwrap(state.openTempo(for: target))
        XCTAssertEqual(url.scheme, "so.pen.tempo")
        XCTAssertEqual(url.host, "verify-install")
        let reply = "sheprd://tempo-install/\(url.lastPathComponent)/"
        let restored = InstallVerification(defaults: defaults)
        XCTAssertEqual(restored.status(for: target), .checking)
        for raw in [reply + "0.2.0/202612131941?x", reply + "0.2.0/202612131941/",
                    "sheprd://tempo-install/\(UUID())/0.2.0/202612131941", reply + "invalid/23"] {
            restored.receive(try XCTUnwrap(URL(string: raw)))
            XCTAssertEqual(restored.status(for: target), .checking)
        }
        restored.receive(try XCTUnwrap(URL(string: reply + "0.2.0/202612131941")))
        restored.receive(try XCTUnwrap(URL(string: reply + "0.2.0/7")))
        XCTAssertEqual(restored.status(for: target), .verified)
        XCTAssertEqual(restored.status(for: target, now: Date().addingTimeInterval(3700)), .ready)
    }

    func testMismatchExpiryAndSupersededRequests() throws {
        let suite = UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let state = InstallVerification(defaults: defaults)
        let first = try XCTUnwrap(state.openTempo(for: target))
        let second = try XCTUnwrap(state.openTempo(for: target))
        let stale = try XCTUnwrap(URL(string: "sheprd://tempo-install/\(first.lastPathComponent)/0.2.0/202612131941"))
        state.receive(stale)
        XCTAssertEqual(state.status(for: target), .checking)
        let reply = "sheprd://tempo-install/\(second.lastPathComponent)/"
        state.receive(try XCTUnwrap(URL(string: reply + "0.2.0/202612131941")), now: Date().addingTimeInterval(301))
        XCTAssertEqual(state.status(for: target), .checking)
        state.receive(try XCTUnwrap(URL(string: reply + "0.2.0/7")))
        XCTAssertEqual(state.status(for: target), .different(version: "0.2.0", build: "7"))
        XCTAssertEqual(target.compare(version: "0.1.0", build: "202612131941"),
                       .different(version: "0.1.0", build: "202612131941"))
    }

    func testOpeningFailureAndExpirationDoNotImplyAnInstall() throws {
        let suite = UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let state = InstallVerification(defaults: defaults)
        let first = try XCTUnwrap(state.openTempo(for: target))
        state.failedToOpen(first)
        XCTAssertEqual(state.status(for: target), .ready)
        state.requested(target)
        let second = try XCTUnwrap(state.openTempo(for: target))
        state.failedToOpen(first)
        XCTAssertEqual(state.status(for: target), .checking)
        XCTAssertEqual(state.status(for: target, now: Date().addingTimeInterval(301)), .requested)
        state.failedToOpen(second)
        XCTAssertEqual(state.status(for: target), .requested)
    }

    func testUnknownPackagesCannotStartTempoVerification() {
        for (query, name) in [("b=other", "Tempo-42.ipa"), ("b=so.pen.tempo&b=other", "Tempo-42.ipa"),
                              ("b=so.pen.tempo", "Tempo-x.ipa"), ("b=so.pen.tempo", "Other-42.ipa")] {
            let app = InstallTarget(page: "https://example.org/?\(query)", version: "1", filename: name)
            XCTAssertNil(app.build)
            XCTAssertNil(InstallVerification().openTempo(for: app))
        }
    }
}
