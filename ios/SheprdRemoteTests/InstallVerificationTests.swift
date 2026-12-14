import Foundation
import XCTest
@testable import SheprdRemote

@MainActor
final class InstallVerificationTests: XCTestCase {
    private let target = InstallTarget(bundle: "org.example.Reader", version: "1.2", build: "42", optedIn: true)
    private let suite = UUID().uuidString
    private var defaults: UserDefaults { UserDefaults(suiteName: suite)! }

    override func tearDown() async throws {
        defaults.removePersistentDomain(forName: suite)
        try await super.tearDown()
    }

    func testVerifiesOnlyTheRequestedIdentityAndBuildAfterRelaunch() throws {
        let state = InstallVerification(defaults: defaults)
        XCTAssertEqual(state.status(for: target), .ready)
        state.handoff(target, opened: false)
        XCTAssertEqual(state.status(for: target), .failed)
        state.handoff(target, opened: true)
        XCTAssertEqual(state.status(for: target), .requested)
        let url = try XCTUnwrap(state.openApp(for: target))
        XCTAssertEqual(url.absoluteString, "org.example.Reader://verify-install/\(url.lastPathComponent)")
        let prefix = "sheprd://install-check/\(url.lastPathComponent)/"
        let reply = prefix + "org.example.Reader/1.2/42"
        let restored = InstallVerification(defaults: defaults)
        for raw in [reply + "?x", reply + "/", reply + "#x", prefix + "org.example.reader/1.2/42",
                    prefix + "org.example.Reader/1.2/%34%32", prefix + "org.example.Reader/1.2/4..2",
                    "sheprd://tempo-install/\(url.lastPathComponent)/1.2/42",
                    reply.replacingOccurrences(of: "sheprd:", with: "https:")] {
            restored.receive(try XCTUnwrap(URL(string: raw)))
            XCTAssertEqual(restored.status(for: target), .checking)
        }
        restored.receive(try XCTUnwrap(URL(string: reply)))
        restored.receive(try XCTUnwrap(URL(string: reply + "1")))
        XCTAssertEqual(restored.resumedCheck?.matches, true)
        restored.failedToOpen(url)
        XCTAssertEqual(InstallVerification(defaults: defaults).status(for: target), .verified)
        XCTAssertEqual(restored.status(for: target, now: Date().addingTimeInterval(3700)), .ready)
    }

    func testRetryExpiryAndMismatch() throws {
        let state = InstallVerification(defaults: defaults)
        let first = try XCTUnwrap(state.openApp(for: target))
        let now = Date()
        let second = try XCTUnwrap(state.openApp(for: target, now: now))
        func reply(_ url: URL, _ value: String) throws -> URL {
            try XCTUnwrap(URL(string: "sheprd://install-check/\(url.lastPathComponent)/org.example.Reader/" + value))
        }
        state.failedToOpen(first)
        state.receive(try reply(first, "1.2/42"))
        state.receive(try reply(second, "1.2/42"), now: now.addingTimeInterval(-1))
        XCTAssertEqual(state.status(for: target), .checking)
        let deadline = now.addingTimeInterval(300)
        state.receive(try reply(second, "1.2/42"), now: deadline)
        XCTAssertEqual(state.status(for: target, now: deadline), .expired)
        for (version, build) in [("1.2", "7"), ("1.1", "42"), ("1.2", "042")] {
            let url = try XCTUnwrap(state.openApp(for: target))
            state.receive(try reply(url, version + "/" + build))
            XCTAssertEqual(state.status(for: target), .different(version: version, build: build))
        }
        let failed = try XCTUnwrap(state.openApp(for: target))
        state.failedToOpen(failed)
        state.receive(try reply(failed, "1.2/42"))
        XCTAssertEqual(state.status(for: target), .openFailed)
        let stale = try XCTUnwrap(state.openApp(for: target))
        state.handoff(target, opened: true)
        state.receive(try reply(stale, "1.2/42"))
        XCTAssertEqual(state.status(for: target), .requested)
    }

    func testLegacyClient() throws {
        let app = InstallTarget(bundle: "so.pen.tempo", version: "0.2.0", build: "202612131941", optedIn: false)
        let state = InstallVerification(defaults: defaults)
        let url = try XCTUnwrap(state.openApp(for: app))
        XCTAssertEqual(url.scheme, "so.pen.tempo")
        XCTAssertEqual(url.host, "verify-install")
        state.receive(try XCTUnwrap(URL(string: "sheprd://tempo-install/\(url.lastPathComponent)/0.2.0/202612131941")))
        XCTAssertEqual(state.status(for: app), .verified)
        XCTAssertEqual(state.status(for: target), .ready)
    }

    func testUnsupportedAndUnsafeAppsStayManual() {
        let state = InstallVerification(defaults: defaults)
        for id in ["https", "tel", "sheprd", "file", "itms-services", "org.a/b", "a.b:foo", "a..b", "1.x"] {
            XCTAssertNil(state.openApp(for: InstallTarget(bundle: id, version: "1", build: "42", optedIn: true)))
        }
        XCTAssertNil(state.openApp(for: InstallTarget(bundle: target.bundle, version: "1", build: "42", optedIn: false)))
        XCTAssertNil(state.openApp(for: InstallTarget(bundle: target.bundle, version: "1", build: nil, optedIn: true)))
    }

    func testRunningSheprd() throws {
        let bundle = Bundle.main
        let id = try XCTUnwrap(bundle.bundleIdentifier)
        let version = try XCTUnwrap(bundle.infoDictionary?["CFBundleShortVersionString"] as? String)
        let build = try XCTUnwrap(bundle.infoDictionary?["CFBundleVersion"] as? String)
        let app = InstallTarget(bundle: id, version: version, build: build, optedIn: true)
        let state = InstallVerification(defaults: defaults)
        XCTAssertNil(state.openApp(for: app))
        XCTAssertEqual(state.status(for: app), .verified)
        let other = InstallTarget(bundle: id, version: version, build: "999999", optedIn: false)
        state.handoff(other, opened: true)
        XCTAssertEqual(state.status(for: other), .requested)
        XCTAssertEqual(InstallVerification(defaults: defaults).status(for: other), .different(version: version, build: build))
    }

    func testRelayContractAndOlderDaemon() throws {
        let token = String(repeating: "A", count: 43)
        let base = "https://relay.example/install/\(token)/\(token)"
        let query = "?b=org.example.Reader&v=1.2&t=Test+Reader"
        func decode(page: String = "", manifest: String = "", ios: String = "") throws -> InstallLink {
            let nested = (manifest.isEmpty ? base + "/manifest.plist" + query : manifest)
                .addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
            let json = """
            {"title":"Test Reader","version":"1.2","page":"\(page.isEmpty ? base + query : page)",
             "install":"itms-services://?action=download-manifest&url=\(nested)"\(ios)}
            """
            return try JSONDecoder().decode(InstallLink.self, from: Data(json.utf8))
        }
        let old = try decode()
        XCTAssertEqual(old.target.bundle, target.bundle)
        XCTAssertNil(old.target.build)
        XCTAssertFalse(old.target.canOpen)
        let details = #","ios":{"bundle":"org.example.Reader","build":"42","verification":true,"icon":"!"}"#
        let fresh = try decode(ios: details)
        XCTAssertEqual(fresh.target, target)
        XCTAssertNil(fresh.icon)
        XCTAssertThrowsError(try decode(ios: details.replacingOccurrences(of: "Reader", with: "Other")))
        let duplicate = query + "&b=org.example.Reader"
        XCTAssertThrowsError(try decode(page: base + duplicate, manifest: base + "/manifest.plist" + duplicate))
        for prefix in ["/~team", "/.well-known/group+1", "/org%20name/%C3%A9", "/team;region=us"] {
            let url = base.replacingOccurrences(of: "/install/", with: prefix + "/install/")
            let link = try decode(page: url + query, manifest: url + "/manifest.plist" + query)
            XCTAssertEqual(link.page.absoluteString, url + query)
            XCTAssertThrowsError(try decode(page: url + query))
        }
        for invalid in ["http://relay.example", "https://a@relay.example", "https://relay.example/..",
                        "https://relay.example/%2e.", "https://relay.example/a%2Fb",
                        "https://relay.example/%5C", "https://relay.example/%00"] {
            let url = base.replacingOccurrences(of: "https://relay.example", with: invalid)
            XCTAssertThrowsError(try decode(page: url + query, manifest: url + "/manifest.plist" + query))
        }
        for invalid in [String(base.dropLast()), base + "X", base + "/extra",
                        base.replacingOccurrences(of: "/install/", with: "/other/")] {
            XCTAssertThrowsError(try decode(page: invalid + query, manifest: invalid + "/manifest.plist" + query))
        }
        XCTAssertThrowsError(try decode(page: "file:///tmp/test"))
        XCTAssertThrowsError(try decode(manifest: "https://other.example/manifest.plist"))
        XCTAssertThrowsError(try decode(manifest: "file:///tmp/test"))
    }
}
