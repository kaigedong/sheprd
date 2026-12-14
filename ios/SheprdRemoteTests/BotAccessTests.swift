import XCTest
@testable import SheprdRemote

final class BotAccessTests: XCTestCase {
    func testRecipientHasOnlyTheirOwnTextChat() throws {
        let data = Data(#"{"bots":[{"id":"g","profile":{"name":"Kite","model":"local","agent":"","folder":"","instructions":"Public","skill":"","memory":""}}],"chats":[{"id":"c","turns":[]}],"invitations":[],"revision":2,"address":"","remaining":4,"accepted":true,"expires":1900000000,"busy":false,"future":true}"#.utf8)
        let page = try JSONDecoder().decode(BotPage.self, from: data)
        XCTAssertEqual(page.chats.map(\.id), ["c"])
        XCTAssertEqual(page.remaining, 4)
        XCTAssertEqual(page.bots.first?.profile.memory, "")
        XCTAssertEqual(page.bots.first?.profile.backend, .ollama)
        XCTAssertTrue(page.invitations.isEmpty)
        XCTAssertTrue(page.providers.isEmpty)
        XCTAssertTrue(page.agents.isEmpty)
    }

    func testDecodesAcpAndProviderBackendsAndTokenizesCommands() throws {
        let data = Data(#"{"bots":[{"id":"b","profile":{"name":"Guide","backend":"acp","model":"","endpoint":"","agent":"claude","acp_command":[],"folder":"","instructions":"Help","skill":"","memory":""}}],"chats":[],"invitations":[],"providers":[{"backend":"anthropic","configured":true,"saved":true}],"agents":[{"id":"claude","name":"Claude","installed":true}],"revision":1,"address":"","remaining":12,"accepted":true,"expires":0,"busy":false}"#.utf8)
        let page = try JSONDecoder().decode(BotPage.self, from: data)
        let profile = try XCTUnwrap(page.bots.first?.profile)
        XCTAssertEqual(profile.backend, .acp)
        XCTAssertTrue(profile.hasTextBackend)
        XCTAssertEqual(page.providers.first?.backend, .anthropic)
        XCTAssertEqual(page.agents.first?.id, "claude")
        XCTAssertEqual(BotCommandTokens.parse(#"my-acp --mode "text only""#), ["my-acp", "--mode", "text only"])
        let original = ["my-acp", "don't", #"say "hi""#, #"a\b"#, "two words", "--flag"]
        XCTAssertEqual(BotCommandTokens.parse(BotCommandTokens.format(original)), original)
    }

    func testRecipientSignsOnlyTheInnerRequest() throws {
        let request = BotCommand.Chat(op: "send", revision: 2, chat: "c", id: "m", text: "Guide")
        let json = try JSONSerialization.jsonObject(with: JSONEncoder().encode(request))
        let fields = try XCTUnwrap(json as? [String: Any])
        XCTAssertEqual(Set(fields.keys), ["op", "revision", "chat", "id", "text"])
    }
}
