import Foundation
import Testing
@testable import SheprdRemoteCore

@Suite struct ComposerChoiceTests {
    @Test func standaloneCommandsKeepDraftsAndAttachments() throws {
        let commands = try JSONDecoder().decode([SlashCommand].self,
            from: Data(#"[{"name":"review"},{"name":"compact"}]"#.utf8))
        let rows = ComposerChoice.choices(commands: commands, shortcuts: [], session: false, model: false)
        #expect(rows.count == 2)
        for row in rows {
            #expect(row.applying(to: "Explain this", agent: "Codex") == nil)
            #expect(row.applying(to: "/tmp", agent: "codex") == nil)
            #expect(row.applying(to: "/", agent: "Codex", hasAttachments: true) == nil)
            #expect(row.applying(to: "", agent: "Codex") == row.insertion)
            #expect(row.applying(to: String(row.title.prefix(3)), agent: "codex") == row.insertion)
            #expect(row.applying(to: "Explain this", agent: "Claude") == row.insertion + "Explain this")
        }
    }

    @Test func choicesRespectAgentAndDraft() throws {
        let commands = try JSONDecoder().decode([SlashCommand].self,
            from: Data(#"[{"name":"review","hint":"target"},{"name":"skill:pdf","description":"Documents"},{"name":"review"},{"name":"model"}]"#.utf8))
        let rows = ComposerChoice.choices(commands: commands, shortcuts: [.proceed], session: true, model: true)
        #expect(rows.map(\.title) == ["/review", "pdf", "/model", "/status", TextShortcut.proceed.label])
        #expect(rows[0].applying(to: "/re", agent: "Claude") == "/review ")
        #expect(rows[1].matches("PDF", inline: true))
        #expect(rows[1].matches("skill:pd", inline: true))
        #expect(!rows[1].matches("s", inline: true))
        #expect(rows[3].applying(to: "/tmp/notes", agent: "Claude") == "/tmp/notes")
        #expect(rows[1].matches("document", inline: false))
        #expect(rows[1].applying(to: "Read this", agent: "Claude") == "/skill:pdf Read this")
        #expect(!rows[2].opensSession)
        #expect(rows[3].applying(to: "Keep", agent: "Claude") == "Keep")
        #expect(rows[4].applying(to: "/pro", agent: "Claude") == TextShortcut.proceed.text)
        #expect(rows[4].applying(to: "Keep", agent: "Claude") == "Keep " + TextShortcut.proceed.text)
        #expect(ComposerChoice.slashQuery("/") == "")
        #expect(ComposerChoice.slashQuery("/review file") == nil)
        #expect(ComposerChoice.slashQuery("path/to") == nil)
        #expect(ComposerChoice.choices(commands: [], shortcuts: [], session: false, model: false).isEmpty)
    }
}
