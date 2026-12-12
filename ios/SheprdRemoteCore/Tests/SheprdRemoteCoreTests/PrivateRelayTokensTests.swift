import Foundation
import Testing
@testable import SheprdRemoteCore

/// The private relays the person adds on the phone with a listen token,
/// and what each computer is sent (`PUT /api/relay/shared`).
@Suite struct PrivateRelayTokensTests {
    static let relay = RelayEndpoint("relay.example.org")!
    static let token = "0123456789abcdef-private"

    @Test func takesATokenAsTheComputerWouldAndSendsItBesideItsRelay() throws {
        var relays = PrivateRelayTokens()
        try relays.set("  \(Self.token)\n", for: Self.relay)
        #expect(relays.token(for: Self.relay) == Self.token)
        #expect(relays.offer == .init(relays: ["https://relay.example.org"], tokens: ["https://relay.example.org": Self.token]))
        let data = try JSONEncoder().encode(relays.offer)
        let object = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(object["relays"] as? [String] == ["https://relay.example.org"])
        let removed = relays.remove(Self.relay)
        #expect(removed)
        #expect(relays.offer == .init(relays: [], tokens: [:]))
    }

    @Test func refusesABadTokenAPlainRelayAndOneTooMany() throws {
        var relays = PrivateRelayTokens()
        #expect(throws: PrivateRelayTokens.Refusal.token) { try relays.set("short", for: Self.relay) }
        #expect(throws: PrivateRelayTokens.Refusal.token) { try relays.set("has a space in it, too long", for: Self.relay) }
        #expect(throws: PrivateRelayTokens.Refusal.token) { try relays.set(String(repeating: "x", count: 256), for: Self.relay) }
        let plain = try #require(RelayEndpoint("http://127.0.0.1:8080"))
        #expect(throws: PrivateRelayTokens.Refusal.insecure) { try relays.set(Self.token, for: plain) }
        for index in 0 ..< PrivateRelayTokens.limit {
            try relays.set(Self.token, for: #require(RelayEndpoint("r\(index).example.org")))
        }
        #expect(throws: PrivateRelayTokens.Refusal.full) { try relays.set(Self.token, for: Self.relay) }
        // Replacing one kept is not one more.
        try relays.set(Self.token + "2", for: #require(RelayEndpoint("r0.example.org")))
    }

    @Test func aPairingCanAlsoReceiveSelectedSavedRelaysWithoutLosingPrivateTokens() throws {
        let privateOnly = PrivateRelayTokens([Self.relay.description: Self.token])
        let added = try #require(RelayEndpoint("open.example"))
        let plain = try #require(RelayEndpoint("http://localhost"))
        let offer = privateOnly.offer(including: [added, Self.relay, added, plain])
        #expect(offer.relays == [Self.relay.description, added.description])
        #expect(offer.tokens == privateOnly.tokens)
        #expect(privateOnly.offer.relays == [Self.relay.description])
    }

    @Test func keepsItsShapeInTheKeychain() throws {
        var relays = PrivateRelayTokens()
        try relays.set(Self.token, for: Self.relay)
        let data = try JSONEncoder().encode(relays)
        #expect(try JSONDecoder().decode(PrivateRelayTokens.self, from: data) == relays)
        #expect(String(decoding: data, as: UTF8.self).contains("\"https:\\/\\/relay.example.org\""))
    }
}
