import Foundation
import Testing
@testable import SheprdRemoteCore

/// The share screen reads the daemon's `web::share` answers as it writes them.
@Suite struct SessionShareTests {
    @Test func aChoiceIsSentInTheDaemonsNames() throws {
        let choice = SessionShare.Choice(mode: .static, history: .all, includeTools: true,
                                         card: .activity, lifetimeSecs: 900, cardToken: "t")
        let json = try JSONSerialization.jsonObject(with: JSONEncoder().encode(choice)) as? [String: Any]
        #expect(json?["mode"] as? String == "static")
        #expect(json?["history"] as? String == "all")
        #expect(json?["include_tools"] as? Bool == true)
        #expect(json?["card"] as? String == "activity")
        #expect(json?["lifetime_secs"] as? Int == 900)
        #expect(json?["card_token"] as? String == "t")
    }

    @Test func aNewChoiceAsksForTheTranscriptCard() {
        #expect(SessionShare.Choice().card == .transcript)
    }

    @Test func anOverviewReadsWithAndWithoutNewerFields() throws {
        let body = """
        {"relay": null, "static_share_max_secs": 3600, "active": [
          {"share": "6f1c1c55-8f6e-4a43-9a52-0d1a3e8b2f10", "pane": "p1", "mode": "static",
           "history": "all", "include_tools": false, "created_ms": 1000, "expires_ms": 3601000,
           "grants": 0, "relay": "https://relay.example", "card": "transcript", "viewers": 0},
          {"share": "1b7a0b5e-0c35-4c7e-8a2a-3c4b5d6e7f80", "pane": "p1", "history": "all",
           "include_tools": true, "created_ms": 1, "expires_ms": 2, "grants": 1,
           "relay": "https://relay.example"}
        ]}
        """
        let overview = try JSONDecoder().decode(SessionShare.Overview.self, from: Data(body.utf8))
        #expect(overview.relay == nil)
        #expect(overview.staticShareMaxSecs == 3600)
        #expect(overview.active.map(\.mode) == [.static, .live])
        #expect(overview.active.map(\.viewers) == [0, 0])
        #expect(overview.active.map(\.card) == [.transcript, .none])
        #expect(overview.active[0].expires == Date(timeIntervalSince1970: 3601))
    }

    @Test func destinationsUseSavedOrderAndIncludePhoneOnlyAndComputerOnlyRelays() throws {
        let saved = try ["sfo.example", "ams.example", "private.example", "phone.example", "http://localhost"]
            .map { try #require(RelayEndpoint($0)) }
        let removed = try #require(RelayEndpoint("removed.example"))
        let overview = SessionShare.Overview(relay: "https://ams.example", relays: [
            "https://ams.example", "https://sfo.example/", "https://private.example", "https://computer.example",
            removed.description,
        ], active: [])
        #expect(overview.destinations(saved: saved, removed: [removed]) == [
            "https://sfo.example", "https://ams.example", "https://private.example",
            "https://phone.example", "https://computer.example",
        ])
        let empty = SessionShare.Overview(relay: nil, relays: [], active: [])
        #expect(empty.destinations(saved: saved, removed: []).count == 4)
        var choice = SessionShare.Choice()
        choice.relay = "https://phone.example"
        #expect(!choice.relayReady(in: overview))
        let enrolled = SessionShare.Overview(relay: choice.relay, relays: ["https://phone.example"], active: [])
        #expect(choice.relayReady(in: enrolled))
    }

    @Test func switchingRelaysWaitsForTheMatchingLimitAndPinsTheChoice() throws {
        let live = "https://live.example"
        let snapshots = "https://relay.example:8443/team"
        let body = """
        {"relay":"\(live)", "relays":["\(live)", "\(snapshots)"], "active":[]}
        """
        let initial = try JSONDecoder().decode(SessionShare.Overview.self, from: Data(body.utf8))
        #expect(initial.availableRelays == [live, snapshots])
        var choice = SessionShare.Choice(mode: .static)
        choice.updateRelay(from: initial)
        #expect(choice.relay == live)
        #expect(choice.relayReady(in: initial))
        #expect(choice.lifetimes(in: initial).isEmpty)

        choice.relay = snapshots
        choice.updateRelay(from: initial)
        #expect(!choice.relayReady(in: initial))
        let checked = SessionShare.Overview(relay: snapshots, relays: [snapshots, live],
                                            staticShareMaxSecs: 900, active: [])
        choice.updateRelay(from: checked)
        #expect(choice.relayReady(in: checked))
        choice.clampLifetime(in: checked)
        #expect(choice.lifetimes(in: checked) == [300, 900])
        #expect(choice.lifetimeSecs == 900)
        let json = try JSONSerialization.jsonObject(with: JSONEncoder().encode(choice)) as? [String: Any]
        #expect(json?["relay"] as? String == snapshots)

        let removed = SessionShare.Overview(relay: nil, relays: [live], active: [])
        choice.updateRelay(from: removed)
        #expect(choice.relay == snapshots)
        #expect(!choice.relayReady(in: removed))
        #expect(choice.lifetimes(in: removed).isEmpty)
        choice.lifetimeSecs = 300
        choice.mode = .live
        choice.clampLifetime(in: checked)
        #expect(choice.lifetimes(in: checked) == SessionShare.lifetimes)
        #expect(choice.lifetimeSecs == 900)
    }

    @Test func anOlderComputerKeepsItsSingleDefaultRelay() throws {
        let legacy = SessionShare.Overview(relay: "https://old.example", active: [])
        var choice = SessionShare.Choice()
        choice.updateRelay(from: legacy)
        #expect(legacy.availableRelays == ["https://old.example"])
        #expect(choice.relayReady(in: legacy))
        let json = try JSONSerialization.jsonObject(with: JSONEncoder().encode(choice)) as? [String: Any]
        #expect(json?["relay"] == nil)
        #expect(!choice.relayReady(in: .init(relay: nil, active: [])))
    }

    @Test func staticLifetimesRespectRelayMaximum() {
        #expect(SessionShare.staticLifetimes(maxSecs: 3600) == [300, 900, 1800, 3600])
        #expect(SessionShare.staticLifetimes(maxSecs: 86_400) == [900, 3600, 21_600, 86_400])
        #expect(SessionShare.staticLifetimes(maxSecs: 1200) == [300, 900, 1200])
        #expect(SessionShare.staticLifetimes(maxSecs: 0) == [])
    }

    @Test func aPreviewAndALinkRead() throws {
        let preview = """
        {"entries": [{"role": "user", "text": "hi"}, {"role": "agent", "text": "hello"}],
         "truncated": false, "total_entries": 2,
         "card": {"png": "AAEC", "width": 1200, "height": 630, "token": "abc"}}
        """
        let decoded = try JSONDecoder().decode(SessionShare.Preview.self, from: Data(preview.utf8))
        #expect(decoded.entries.map(\.role) == [.user, .agent])
        #expect(decoded.card?.token == "abc")
        #expect(decoded.card?.data == Data([0, 1, 2]))

        let created = """
        {"share": {"share": "6f1c1c55-8f6e-4a43-9a52-0d1a3e8b2f10", "pane": "p1", "history": "from_now",
           "include_tools": false, "created_ms": 1, "expires_ms": 2, "grants": 1,
           "relay": "https://relay.example", "card": "none", "viewers": 0},
         "grant": "1b7a0b5e-0c35-4c7e-8a2a-3c4b5d6e7f80", "link": "https://relay.example/share/x#s"}
        """
        let link = try JSONDecoder().decode(SessionShare.Created.self, from: Data(created.utf8))
        #expect(link.link == "https://relay.example/share/x#s")
    }

    @Test func aCardTokenIsUsableOnceAndExpiresBeforeDaemonTtl() {
        let fetched = Date(timeIntervalSince1970: 1_000)
        var approval = SessionShare.CardApproval(token: "tok-1", fetchedAt: fetched)
        #expect(approval.usableToken(at: fetched) == "tok-1")
        #expect(approval.usableToken(at: fetched.addingTimeInterval(SessionShare.cardTokenLifetime - 1)) == "tok-1")
        #expect(approval.usableToken(at: fetched.addingTimeInterval(SessionShare.cardTokenLifetime)) == nil)

        approval.consumed = true
        #expect(approval.usableToken(at: fetched) == nil)

        let empty = SessionShare.CardApproval(token: "", fetchedAt: fetched)
        #expect(empty.usableToken(at: fetched) == nil)
    }
}
