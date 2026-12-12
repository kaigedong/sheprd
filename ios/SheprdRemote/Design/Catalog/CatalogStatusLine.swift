#if DEBUG
import SheprdRemoteCore
import SwiftUI

extension CatalogSamples {
    /// A demo chat in every standing its row can show, in the order the
    /// design lists them.
    static let standings: [ChatItem] = {
        guard let base = chats.first(where: { $0.question == nil }) else { return [] }
        func ago(_ minutes: Double) -> Date { .now.addingTimeInterval(-minutes * 60) }
        func item(_ pane: String, _ title: String, answered: Date? = nil, restarting: Bool = false, _ change: (inout Home.ChatRow) -> Void) -> ChatItem {
            var chat = base.chat
            chat.pane = pane
            chat.title = title
            chat.status = .idle
            chat.unread = nil
            chat.summary?.standing = .idle
            chat.summary?.status = .idle
            chat.summary?.turnStartedMs = nil
            chat.summary?.lastTurnEndedMs = nil
            chat.summary?.running = nil
            change(&chat)
            return ChatItem(computer: base.computer, workspace: base.workspace, chat: chat, restarting: restarting, lastAnswer: answered)
        }
        func failed(_ message: String, restarts: Bool) -> (inout Home.ChatRow) -> Void {
            return { chat in
                chat.summary?.standing = .failed
                chat.summary?.status = .failed(message: message, restarts: restarts)
            }
        }
        return [
            item("working", "Speed up remote chat attach") {
                $0.summary?.standing = .working
                $0.summary?.turnStartedMs = UInt64(ago(4.2).timeIntervalSince1970 * 1000)
            },
            item("asking", "Release checklist", answered: ago(2)) { $0.summary?.standing = .asking },
            item("sign-in", "Fix the Windows installer", answered: ago(6)) { $0.summary?.standing = .signIn },
            item("failed", "Android edge index", answered: ago(11), failed("agent stopped answering", restarts: true)),
            item("restarting", "Being restarted", answered: ago(11), restarting: true, failed("agent stopped answering", restarts: true)),
            item("stuck", "Cannot be restarted", answered: ago(11), failed("", restarts: false)),
            item("background", "Docs site preview", answered: ago(18)) { $0.summary?.running = 1 },
            item("finished-running", "Finished beside a shell", answered: ago(18)) {
                $0.unread = true
                $0.summary?.running = 2
            },
            item("finished", "Unread dots on iPad", answered: ago(3)) { $0.unread = true },
            item("starting", "Review a pull request") { $0.summary?.standing = .starting },
            item("idle", "Tidy crate map", answered: ago(120)) { _ in },
        ]
    }()
}

/// Every status glyph, the line each standing says, and the dashed rail.
struct CatalogStatusLine: View {
    var body: some View {
        CatalogSection(title: "Status glyph", note: "13 beside a row's status line. Differentiate Without Color gives the two dots symbols, as in the second row.") {
            ForEach([false, true], id: \.self) { symbols in
                HStack(spacing: Tokens.Space.xxl) {
                    ForEach(ChatStatusLine.Glyph.allCases, id: \.self) { glyph in
                        StatusGlyph(glyph: glyph, symbols: symbols).frame(width: Tokens.Icon.xs, height: Tokens.Icon.xs)
                    }
                }
            }
        }
        CatalogSection(title: "Status line", note: "At the trailing edge of a chat row’s footer. The rail is dashed while only background work goes on.") {
            ForEach(CatalogSamples.standings) { item in
                StatusLine(line: item.statusLine)
            }
        }
    }
}
#endif
