import XCTest
@testable import SheprdRemote

final class BotAccessTests: XCTestCase {
    func testRecipientHasOnlyTheirOwnTextChat() throws {
        let data = Data(#"{"bots":[{"id":"g","profile":{"name":"Kite","model":"local","agent":"","folder":"","instructions":"Public","skill":"","memory":""}}],"chats":[{"id":"c","turns":[]}],"invitations":[],"revision":2,"address":"","remaining":4,"accepted":true,"expires":1900000000,"busy":false,"future":true}"#.utf8)
        let page = try JSONDecoder().decode(BotPage.self, from: data)
        XCTAssertEqual(page.chats.map(\.id), ["c"])
        XCTAssertEqual(page.remaining, 4)
        XCTAssertEqual(page.bots.first?.profile.memory, "")
        XCTAssertTrue(page.invitations.isEmpty)
    }

    func testRecipientSignsOnlyTheInnerRequest() throws {
        let request = BotCommand.Chat(op: "send", revision: 2, chat: "c", id: "m", text: "Guide")
        let json = try JSONSerialization.jsonObject(with: JSONEncoder().encode(request))
        let fields = try XCTUnwrap(json as? [String: Any])
        XCTAssertEqual(Set(fields.keys), ["op", "revision", "chat", "id", "text"])
    }
}
