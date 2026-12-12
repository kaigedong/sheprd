import SheprdFleetLog
import XCTest
@testable import SheprdRemote

final class ChangelogTests: XCTestCase {
    let beta = #"{"builds":10,"changes":[{"kind":"Fixed","text":"Latest"},{"kind":"New","text":"Earlier"}]}"#
    let stable = #"{"version":"1.0","build":"42","date":"2026-11-25","changes":[]}"#

    func testMergedBetasAndReleaseOrder() throws {
        let releases = try MobileRelease.decode(Data("[\(beta),\(stable)]".utf8))
        XCTAssertEqual(releases.map(\.id), ["beta", "1.0"])
        XCTAssertEqual(releases.first?.builds, 10)
        XCTAssertEqual(releases.first?.changes.map(\.text), ["Latest", "Earlier"])
        XCTAssertEqual(releases.last?.build, "42")
        XCTAssertEqual(try MobileRelease.decode(Data("[\(stable)]".utf8)).first?.id, "1.0")
        XCTAssertEqual(try MobileRelease.decode(Data("[\(beta)]".utf8)).first?.id, "beta")
    }

    func testUnsignedOrForgedNotesAreRefused() {
        let json = Data("[\(stable)]".utf8)
        XCTAssertThrowsError(try SignedChangelog.verifiedJSON(json))
        XCTAssertThrowsError(try SignedChangelog.verifiedJSON(Data(repeating: 0, count: 64) + json))
    }

    func testInvalidHistoryCannotReplaceCachedNotes() {
        for body in ["[]", "[\(stable),\(beta)]", "[\(beta),\(beta)]", "[\(stable),\(stable)]",
                     #"[{"builds":0,"changes":[]}]"#, #"[{"changes":[]}]"#] {
            XCTAssertThrowsError(try MobileRelease.decode(Data(body.utf8)))
        }
        XCTAssertThrowsError(try MobileRelease.decode(Data(repeating: 32, count: 512 * 1024 + 1)))
    }

    func testInstalledBuildStaysLabelledAfterItsBetasArePromoted() throws {
        let both = try MobileRelease.decode(Data("[\(beta),\(stable)]".utf8))
        let promoted = try MobileRelease.decode(Data("[\(stable)]".utf8))
        XCTAssertEqual(MobileRelease.installedLabel(both, build: "41"), .beta)
        XCTAssertEqual(MobileRelease.installedLabel(promoted, build: "41"), .alone)
        XCTAssertEqual(MobileRelease.installedLabel(both, build: "42"), .none)
        XCTAssertEqual(MobileRelease.installedLabel(promoted, build: "42"), .none)
        XCTAssertEqual(MobileRelease.installedLabel([], build: "41"), .none)
    }
}
