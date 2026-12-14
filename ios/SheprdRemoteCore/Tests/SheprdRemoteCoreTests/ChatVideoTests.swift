import Foundation
@testable import SheprdRemoteCore
import Testing

struct ChatVideoTests {
    @Test func desktopCardReachesThePlayerInAnExistingReply() throws {
        let text = "[Sheprd-Wiggle.mp4](</Users/me/Movies/Sheprd-Wiggle.mp4>)\n\nA silent loop."
        let entries = [Entry(id: 139, kind: .agent(text: text))]
        let rows = ChatTurns.rows(from: [entries[...]], latestTurnId: 139, filter: .init())
        guard case let .agentMessage(id, _, message) = rows.first?.kind,
              case let .markdown(blocks) = message.parts.first else {
            Issue.record("Video was flattened to a plain text cell")
            return
        }
        #expect(id == 139)
        #expect(blocks.compactMap(ChatVideo.init).map(\.name) == ["Sheprd-Wiggle.mp4"])
        guard case .markdownBlock(.paragraph("A silent loop.")) = rows.last?.kind else {
            Issue.record("The following paragraph lost its text cell")
            return
        }
    }

    @Test func filesAndSignedWebVideos() throws {
        #expect(VideoSource.isFile("folder/screen capture.M4V"))
        #expect(!VideoSource.isFile("folder.mp4/notes.txt"))
        for link in ["https://example.org/clip.MP4?token=value#t=4", "https://example.org/live.m3u8"] {
            let url = try #require(URL(string: link))
            #expect(VideoSource.isStream(url))
            #expect(InlineMarkdown.attributed(link).runs.first?.link == url)
        }
        let shared = "sheprd://file/07e1c5d1-fbf4-5408-a41e-c08ed978d184-demo.mp4"
        #expect(InlineMarkdown.attributed(shared).runs.first?.link?.absoluteString == shared)
        for link in ["file:///clip.mov", "https://user@host/a.mp4", "https://host/watch?file=a.mp4", "https://host/video"] {
            let url = try #require(URL(string: link))
            #expect(!VideoSource.isStream(url))
        }
    }

    @Test func onlyStandaloneLocalMoviesQualify() {
        for text in ["[web](https://example.org/a.mp4)", "[share](//host/a.mov)", "[doc](/a.pdf)",
                     "[a](/a.mp4) and [b](/b.mp4)", "![image](/a.mp4)", "~~~\n[a](/a.mp4)\n~~~"] {
            #expect(MarkdownBlock.parse(text).compactMap(ChatVideo.init).isEmpty)
        }
        #expect(ChatVideo(.paragraph("[watch](/tmp/movie.MOV)"))?.name == "movie.MOV")
    }

    @Test func lookupIdentifiesTheChatAndReply() throws {
        let video = try #require(ChatVideo(.paragraph("[demo](</tmp/a clip.mp4>)")))
        let epoch = UUID()
        let request = video.request(pane: "core:a", epoch: epoch, entry: 139)
        let data = try JSONEncoder().encode(request)
        let json = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(json["pane"] as? String == "core:a")
        #expect(json["epoch"] as? String == epoch.uuidString)
        #expect(json["entry"] as? Int == 139)
        #expect(json["path"] as? String == "/tmp/a clip.mp4")
    }
}
