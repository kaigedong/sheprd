import SheprdRemoteCore
import XCTest
@testable import SheprdRemote

@MainActor
final class PrivateRelaySharingTests: XCTestCase {
    func testWithdrawalDuringSendAndReplacementPairing() async throws {
        let relay = try XCTUnwrap(RelayEndpoint("https://private.example"))
        let token = "0123456789abcdef"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: UUID().uuidString))
        var disk = PrivateRelayTokens([relay.description: token])
        var computers = [DemoData.studio]
        var offers: [PrivateRelayTokens.Offer] = []
        var devices: [String] = []
        let (started, signal) = AsyncStream<CheckedContinuation<Void, Never>>.makeStream()
        let sharing = PrivateRelays(defaults: defaults, read: { disk }, write: { disk = $0 }) { computer, _, offer in
            offers.append(offer)
            devices.append(computer.device)
            if offers.count == 1 {
                await withCheckedContinuation { signal.yield($0) }
            }
        }
        sharing.computers = { computers }
        let first = Task { await sharing.shareAll() }
        var iterator = started.makeAsyncIterator()
        let finish = await iterator.next()
        try sharing.remove(relay)
        await sharing.shareAll()
        XCTAssertEqual(offers.count, 1)
        finish?.resume()
        await first.value
        XCTAssertEqual(offers.map(\.tokens), [[relay.description: token], [:]])
        try sharing.set(token, for: relay)
        await sharing.shareAll()
        computers[0].device = "replacement"
        await sharing.shareAll()
        await sharing.shareAll()
        XCTAssertEqual(devices, Array(repeating: DemoData.studio.device, count: 3) + ["replacement"])
        XCTAssertEqual(offers.last, disk.offer)
    }

    func testFailedKeychainWriteDoesNotPublishOrWithdraw() async throws {
        let relay = try XCTUnwrap(RelayEndpoint("https://private.example"))
        let disk = PrivateRelayTokens([relay.description: "0123456789abcdef"])
        var offers: [PrivateRelayTokens.Offer] = []
        let defaults = try XCTUnwrap(UserDefaults(suiteName: UUID().uuidString))
        let sharing = PrivateRelays(defaults: defaults, read: { disk }, write: { _ in throw CocoaError(.fileWriteUnknown) }) {
            _, _, offer in offers.append(offer)
        }
        sharing.computers = { [DemoData.studio] }
        await sharing.shareAll()
        XCTAssertThrowsError(try sharing.remove(relay))
        XCTAssertThrowsError(try sharing.set("0123456789abcdef-new", for: relay))
        await sharing.shareAll()
        XCTAssertEqual(sharing.stored, disk)
        XCTAssertEqual(offers, [disk.offer])
    }

    func testSessionRelayIsScopedToOnePairingAndWithdrawnOnRemoval() async throws {
        let relay = try XCTUnwrap(RelayEndpoint("https://open.example"))
        let defaults = try XCTUnwrap(UserDefaults(suiteName: UUID().uuidString))
        let host = DemoData.studio
        var other = host
        other.device = "different-pairing"
        let computers = [host, other]
        var deliveries: [String: [String]] = [:]
        let sharing = PrivateRelays(defaults: defaults, read: { PrivateRelayTokens() }, write: { _ in }) {
            computer, _, offer in deliveries[computer.device] = offer.relays
        }
        sharing.computers = { computers }
        try await sharing.addForSharing(relay, on: host)
        await sharing.shareAll()
        XCTAssertEqual(deliveries, [host.device: [relay.description]])
        try sharing.remove(relay)
        await sharing.shareAll()
        XCTAssertEqual(deliveries, [host.device: []])
    }

    func testAgentRequestLeavesRelaysUntouchedUntilApproved() throws {
        let model = AppModel()
        let computer = DemoData.studio
        let before = model.savedRelays
        let tokens = model.privateRelays.stored
        let endpoint = "https://requested.example"
        model.agents.perform(1, .addRelay(endpoint: endpoint, token: "0123456789abcdef"), from: computer, model: model)
        XCTAssertEqual(model.agents.relayRequest?.relay.description, endpoint)
        model.agents.perform(2, .addRelay(endpoint: "https://another.example", token: nil), from: computer, model: model)
        XCTAssertEqual(model.agents.relayRequest?.relay.description, endpoint)
        model.agents.relayRequest = nil
        XCTAssertEqual(model.savedRelays, before)
        XCTAssertEqual(model.privateRelays.stored, tokens)
    }
}
