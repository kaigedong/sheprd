import Foundation
@testable import SheprdRemoteCore
import Testing

struct WorkspaceNamingTests {
    @Test func insufficientContextIsNotAName() {
        #expect(WorkspaceNaming.name(from: " NONE. ") == nil)
    }

    @Test func dropsWhatAgentsAddAnyway() {
        #expect(WorkspaceNaming.name(from: "\"Relay deploy button\".") == "Relay deploy button")
        #expect(WorkspaceNaming.name(from: "**Name:** Pane job rows\n\nThis names the work.") == "Pane job rows")
        #expect(WorkspaceNaming.name(from: "\n  `Rename by agent`  \n") == "Rename by agent")
        #expect(WorkspaceNaming.name(from: "  \n ") == nil)
    }

    @Test func cutsALongAnswerOnAWord() throws {
        let name = try #require(WorkspaceNaming.name(from: "Phone workspace rename through the agent chat"))
        #expect(name == "Phone workspace rename")
        #expect(name.count <= WorkspaceNaming.maxLength)
        let word = try #require(WorkspaceNaming.name(from: String(repeating: "a", count: 60)))
        #expect(word.count == WorkspaceNaming.maxLength)
    }
}
