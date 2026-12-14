import Testing
@testable import SheprdRemoteCore

struct ChatLinkNoticeTests {
    @Test func aLiveOrOutdatedComputerShowsNothing() {
        #expect(ChatLinkNotice(.online(origin: "lan"), computer: "Studio") == nil)
        #expect(ChatLinkNotice(.outdated, computer: "Studio") == nil)
        #expect(ChatLinkNotice(nil, computer: "Studio") == nil)
    }

    @Test func retryableFailuresShareOneGracePeriodAndNotice() throws {
        let connecting = try #require(ChatLinkNotice(.connecting, computer: "Studio"))
        #expect(connecting.kind == .reconnecting)
        #expect(connecting.title == "Reconnecting to Studio…")
        #expect(connecting.detail == nil)
        #expect(!connecting.visible(afterGrace: false))
        #expect(connecting.visible(afterGrace: true))
        for reason in ["The connection failed", "The connection closed", "No address answered (2 tried)", ""] {
            #expect(ChatLinkNotice(.offline(reason: reason), computer: "Studio") == connecting)
        }
    }

    @Test func aBlockOrUnpairingIsImmediateAndCannotRetry() throws {
        let relay = try #require(RelayEndpoint("relay.example.org"))
        let blocked = try #require(ChatLinkNotice(.relayBanned(relay), computer: "Studio"))
        #expect(blocked.kind == .blocked)
        #expect(blocked.visible(afterGrace: false))
        let revoked = try #require(ChatLinkNotice(.revoked, computer: "Studio"))
        #expect(revoked.kind == .unpaired)
        #expect(revoked.visible(afterGrace: false))
    }
}
