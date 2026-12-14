#if DEBUG
import SheprdGitHub
import SheprdRemoteCore
import SwiftUI

/// Buttons, search and filters, the composer's parts, and the next step.
struct CatalogControls: View {
    @State private var range: ClosedRange<Int>? = 7...10
    @State private var browsing = false
    @State private var tab = ComposerChoice.Tab.commands
    @State private var query = ""
    @State private var filters: Set<String> = ["Unread"]
    @State private var view = "Pull requests"
    @State private var hideTests = false
    @State private var draft = ""
    @State private var editing: QueueEdit?
    @State private var focused = false

    var body: some View {
        CatalogPageScroll {
            CatalogSection(title: "MorningBulb", note: "On return and after opening the recap.") {
                HStack {
                    MorningBulb(seen: false, count: 2, animate: true, markAnimated: {}, open: {})
                    MorningBulb(seen: true, count: 2, animate: false, markAnimated: {}, open: {})
                }
            }
            CatalogSection(title: "Context tray", note: "Inspect an excerpt or preview the whole message.") {
                ContextTray(items: [DraftContext(device: "sample", workspace: "demo", destinationEpoch: "example",
                                                kind: .file, label: "tides.ts", origin: "Studio", first: 7, last: 10)]) { _ in }
            }
            CatalogSection(title: "Files", note: "Worktree navigation, line selection and editing.") {
                FileBreadcrumb(path: "src/stations") { _ in }
                SourceSelection(count: 20, selection: $range)
                EditorKeys { _ in }
            }
            CatalogSection(title: "InboxSelectionBar", note: "Only eligible chats count toward an action.") {
                InboxSelectionBar(snooze: 3, settle: 2, read: 2, wake: 0, reopen: false) { _ in }
                InboxSelectionBar(snooze: 0, settle: 0, read: 0, wake: 2, reopen: true) { _ in }
            }
            CatalogSection(title: "Buttons", note: "One prominent action per view. Labels are verbs.") {
                PillFlow(spacing: Tokens.Space.m) {
                    Button("Pair") {}.buttonKind(.prominent)
                    Button("Explore the demo") {}.buttonKind(.secondary)
                    Button("Not now") {}.buttonKind(.quiet)
                    Button("Allow once") {}.buttonKind(.destructive)
                    Button("Disabled") {}.buttonKind(.prominent).disabled(true)
                }
                HStack(spacing: Tokens.Space.xs) {
                    IconCircleButton(systemImage: "plus", label: "Attach") {}
                    IconCircleButton(systemImage: "mic.fill", label: "Dictate") {}
                    IconCircleButton(systemImage: "waveform", label: "Talk", prominent: true) {}
                    IconCircleButton(systemImage: "arrow.up", label: "Send", prominent: true) {}
                    IconCircleButton(systemImage: "stop.fill", label: "Stop", prominent: true, tint: Home.AgentStatus.blocked.color) {}
                }
            }
            CatalogSection(title: "MergeMethodPicker", note: "Selection and confirmation are separate.") {
                MergeMethodPicker(methods: PullRequestMergeMethod.allCases, last: .squash, count: 4, base: "main") { _ in }
            }
            CatalogSection(title: "GitHub Projects", note: "An issue opens its conversation. Draft items have no repository.") {
                ProjectItemLabel(title: "Remember the offline map", metadata: "luma/atlas #42 · Open · @sky · mobile")
                ProjectItemLabel(title: "Explore route sharing", metadata: "Draft · No repository")
            }
            CatalogSection(title: "Browser control", note: "The active controller stays visible.") {
                BrowserControlBar(control: false, busy: false) {}
                BrowserControlBar(control: true, busy: false) {}
                BrowserControlBar(control: false, busy: true) {}
            }
            CatalogSection(title: "Device control", note: "A separate grant is required for input.") {
                DeviceCount(count: 2)
                BrowserControlBar(control: false, busy: false, device: true) {}
                BrowserControlBar(control: true, busy: false, device: true) {}
                BrowserControlBar(control: false, busy: true, device: true) {}
            }
            CatalogSection(title: "Filters", note: "Chips combine; a segmented control picks one of 2–4 views.") {
                PillFlow {
                    ForEach(["Unread", "studio", "air", "Favorites"], id: \.self) { name in
                        Button {
                            if filters.contains(name) { filters.remove(name) } else { filters.insert(name) }
                        } label: {
                            Pill(text: name, color: .accentColor, look: filters.contains(name) ? .filled : .neutral,
                                 symbol: filters.contains(name) ? "checkmark" : nil)
                                .frame(minHeight: Tokens.Size.tapTargetIOS)
                        }
                        .buttonStyle(.plain)
                    }
                }
                Picker("View", selection: $view) {
                    Text("Pull requests").tag("Pull requests")
                    Text("Issues").tag("Issues")
                }
                .pickerStyle(.segmented)
            }
            CatalogSection(title: "Turn completion", note: "Tap the duration for timing and steps.") {
                if let last = Transcript.sample.entries.last, case .turn(let summary) = last.kind {
                    TurnCompletion(summary: summary, tools: ChatTurns.steps(endingAt: last.id, in: Transcript.sample.entries))
                    ForEach([TurnEnd.cancelled, .failed], id: \.self) { end in
                        let example = { var copy = summary; copy.end = end; return copy }()
                        TurnCompletion(summary: example, tools: [])
                    }
                }
            }
            CatalogSection(title: "Review changes", note: "Opens the completed response’s changes.") {
                ReviewChangesCard(changes: ChangeList(files: [
                    ChangedFile(path: "upload.ts", status: .modified, added: 26, removed: 5, shown: .text)
                ], total: 1)) {}
                ReviewChangesCard(changes: nil) {}
                ReviewFilter(hideTests: $hideTests, changes: ChangeList(files: [
                    ChangedFile(path: "retry.ts", status: .modified, added: 10, removed: 3, shown: .text),
                    ChangedFile(path: "retry.test.ts", status: .added, added: 12, removed: 0, shown: .text)
                ], total: 2)) { _ in 1 }
            }
            Button("Browse composer actions") { browsing = true }
                .sheet(isPresented: $browsing) {
                    ComposerPalette(agent: "Codex", choices: ComposerChoice.choices(
                        commands: [SlashCommand(name: "skill:pdf", description: "Read PDFs")],
                        shortcuts: [.proceed], session: true, model: true),
                        full: false, paste: true, context: true, busy: false, tab: $tab) { _ in browsing = false }
                }
            CatalogSection(title: "Composer", note: "One capsule: attach, the field, then mic and talk, send, or stop as the draft and the agent allow.") {
                HStack(alignment: .bottom, spacing: 2) {
                    IconCircleButton(systemImage: "plus", label: "Attach", inline: true) {}
                    ComposerField(placeholder: "Message Claude", text: $draft, focused: $focused) { _ in }
                        .padding(.leading, 2).padding(.vertical, 11)
                    if draft.isEmpty {
                        IconCircleButton(systemImage: "mic", label: "Dictate", inline: true, muted: true) {}
                        Button {} label: { Image(systemName: "waveform") }.buttonStyle(ComposerCircleStyle()).accessibilityLabel("Talk")
                    } else {
                        Button { draft = "" } label: { Image(systemName: "arrow.up") }.buttonStyle(ComposerCircleStyle()).accessibilityLabel("Send")
                    }
                }
                .padding(2)
                .glassEffect(.regular, in: .rect(cornerRadius: Tokens.Radius.lg))
            }
            CatalogSection(title: "On this phone", note: "Saved here until the computer accepts it.") {
                OutboxRow(number: 1, text: "Label both trailheads.", pictures: 1, locked: false, edit: {}, remove: {})
                OutboxRow(number: 2, text: "Shorten the labels.", pictures: 0, locked: true, edit: {}, remove: {})
            }
            CatalogSection(title: "Queue edits and question files", note: "Only for supported chats.") {
                let row = Queued(text: "Label both trailheads.", editToken: UUID())
                QueuedRow(queued: row, sendNow: {}, remove: {}, edit: { editing = QueueEdit(queued: row) })
                    .sheet(item: $editing) { MessageEditor(sample: $0) }
                QuestionFileRow(name: "survey.csv", status: "Ready on computer") {}
                QuestionFileRow(name: "map.csv", status: "Uploading…") {}
                QuestionFileRow(name: "notes.txt", status: "Not uploaded") {}
            }
            CatalogSection(title: "Next step", note: "Tap to send, ✕ to dismiss, long press to edit. A suggested text shortcut shows its label and sends its text.") {
                NextStepPill(text: "Run the full test suite", send: {}, edit: {}, dismiss: {})
                NextStepPill(text: TextShortcut.proceed.label, shortcut: true, send: {}, edit: {}, dismiss: {})
                NextStepCard(
                    suggestions: ["Commit and open a PR", "shortcut:\(TextShortcut.proceed.id)", "Apply the fix to iOS too"]
                        .compactMap { NextStep.Suggestion(text: $0, shortcuts: [.proceed]) },
                    send: { _ in }, edit: { _ in }, dismiss: {}
                )
            }
            CatalogSection(title: "Plan credit", note: "A model suggested for the draft above the composer, which Use sends and nothing switches on its own; one prompt, the chat, and the last hour under it. The pickers show each other choice's factor: cheaper, dearer, about the same.") {
                let credit = DemoData.chatCredit(draft: "Rename the helper")
                if let suggestion = credit.suggestion {
                    CreditSuggestionLine(suggestion: suggestion) {}
                }
                CreditLine(credit: credit)
                HStack(spacing: Tokens.Space.m) {
                    CreditFactorPill(factor: "~0.4×")
                    CreditFactorPill(factor: "~1.7×")
                    CreditFactorPill(factor: "1.0×")
                }
            }
            CatalogAccount()
        }
        .searchable(text: $query, prompt: "Workspaces, chats, terminals")
    }
}

/// The avatar's states and dots, quick tiles, and New Workspace.
private struct CatalogAccount: View {
    @State private var speaks = true

    var body: some View {
        CatalogSection(title: "Account", note: "New Workspace sits in the bar above a phone's tabs. The avatar ends each phone tab's bar: GitHub's mark while loading, the picture, the initial when it fails, a portrait with no GitHub. Its dot: connected, connecting, needs a look.") {
            HStack(spacing: Tokens.Space.xl) {
                AccountAvatar(face: .unnamed, link: .connected, size: 36)
                AccountAvatar(face: .of(own: .signedIn(login: "octocat", access: .unknown), leases: [], lendings: []), link: .connected, size: 36)
                AccountAvatar(face: .person(login: "octocat", picture: nil), link: .connecting, size: 36)
                AccountAvatar(face: .nobody, link: .attention, size: 36)
            }
            Grid(horizontalSpacing: Tokens.Space.m, verticalSpacing: Tokens.Space.m) {
                GridRow {
                    QuickTile(title: "Mark All Read", value: "3 unread", symbol: "envelope.open") {}
                    QuickTile(title: "Reconnect", value: "2 of 2 online", symbol: "arrow.clockwise") {}
                }
                GridRow {
                    QuickTile(title: "Speak Results", value: speaks ? "On" : "Off", symbol: "speaker.wave.2.fill", on: speaks) { speaks.toggle() }
                    QuickTile(title: "Reconnect", value: "2 of 2 online", symbol: "arrow.clockwise", busy: true) {}
                }
            }
            // The tab bar's accessory, as it draws over the tabs.
            AskAccessory(agent: "claude", ask: {}, create: {})
                .frame(height: Tokens.Size.tapTargetIOS)
                .glassEffect(.regular, in: .capsule)
            // The choices under the quick question's field.
            HStack(spacing: Tokens.Space.s) {
                ChoiceChip(title: "No project") { Image(systemName: "bubble.left").foregroundStyle(.secondary) }
                ChoiceChip(title: "Claude") { AgentIcon(agent: "claude", size: Tokens.Size.agentIconSmall) }
            }
        }
    }
}

/// The ribbon of a chat named after its latest prompt, closed and open.
private struct CatalogPromptTitle: View {
    @State private var open = true
    @State private var favorite = false

    var body: some View {
        CatalogSection(title: "Prompt title", note: "For a chat named after its latest prompt. One line that stays put; a tap opens the whole prompt.") {
            ribbon(open: false, toggle: {})
            ribbon(open: open) { withAnimation(.timingCurve(Tokens.Easing.standard, duration: Tokens.Motion.quick)) { open.toggle() } }
        }
    }

    private func ribbon(open: Bool, toggle: @escaping () -> Void) -> some View {
        PromptTitleRibbon(
            title: "Fix the widget refresh and open a pull request once…",
            subtitle: "Claude · Opus 5.5 · Default",
            prompt: "Fix the widget refresh and open a pull request once the tests pass. Keep the timeline when the app is in the background.",
            open: open,
            favorite: favorite,
            toggle: toggle,
            reveal: {},
            openSession: {},
            toggleFavorite: { favorite.toggle() }
        )
    }
}

/// The needs-you card, banners, toasts, the empty state, and sheets.
struct CatalogSurfaces: View {
    @State private var fitted = false
    @State private var large = false
    @State private var forgetting = false
    @State private var design: YouCardDesign = .receipt
    @State private var readingDesign: YouCardDesign = .classic
    @State private var olderDesign: YouCardDesign = .receipt
    @State private var costDesign: CostCardDesign = .classic
    @State private var olderCostDesign: CostCardDesign = .classic

    /// The demo's bundled card of each design, read once.
    @MainActor private static let samples: [String: UIImage] = Dictionary(
        uniqueKeysWithValues: (YouCardDesign.allCases.map(\.demoResource) + CostCardDesign.allCases.map(\.demoResource))
            .compactMap { name in
                Bundle.main.url(forResource: name, withExtension: "png")
                    .flatMap { UIImage(contentsOfFile: $0.path) }
                    .map { (name, $0) }
            }
    )

    private static func sampleCard(_ design: some ShareCardDesign) -> CardPreviewPhase {
        samples[design.demoResource].map { .ready($0, png: Data()) } ?? .failed("No sample card")
    }

    var body: some View {
        CatalogPageScroll {
            CatalogSection(title: "Pull request review", note: "GitHub confirmation and thread states") {
                ReviewDestination(account: "nia", target: "lumen/hourglass #84", head: "b713e8a")
                ReviewThreadLabel(location: "clock.ts · L42", resolved: false, outdated: false)
                ReviewThreadLabel(location: "clock.ts · L19", resolved: true, outdated: true)
            }
            CatalogSection(title: "Needs you", note: "Answered in place. Allow once is red; Always asks for Face ID first.") {
                if let asking = CatalogSamples.asking {
                    AnswerCard(item: asking.item, question: asking.question, open: {})
                } else {
                    Text("The demo has no question.").foregroundStyle(.secondary)
                }
            }
            CatalogSection(
                title: "Banners",
                note: "Announcements: info in the tint, warning orange, critical red, each with its own glyph. An empty body is left out."
            ) {
                BannerCard(symbol: "point.3.connected.trianglepath.dotted", tint: .indigo, title: "Join the studio fleet",
                           message: "studio offers 2 more computers to this phone.",
                           primary: SurfaceAction(label: "Join") {}, secondary: SurfaceAction(label: "Later") {}, dismiss: {})
                BannerCard(symbol: "exclamationmark.triangle.fill", tint: .orange, title: "Relay token expires soon",
                           message: "Renew it before Friday so this phone keeps its notifications.",
                           primary: SurfaceAction(label: "Renew") {})
                BannerCard(symbol: "checkmark.seal.fill", tint: Home.AgentStatus.idle.color, title: "You're on the latest Sheprd",
                           message: "Every computer runs 1.4.2.", dismiss: {})
                BannerCard(symbol: "exclamationmark.octagon.fill", tint: .red, title: "Update Sheprd before Friday",
                           message: "", primary: SurfaceAction(label: "Read More") {}, dismiss: {})
            }
            CatalogPromptTitle()
            CatalogSection(title: "Toasts", note: "Shown at once; anything over a second says its step and how long it has run.") {
                ToastCapsule(lead: .symbol("wifi.slash", .orange), title: "studio is offline") { Text("Showing chats as of 9:41") }
                ToastCapsule(lead: .progress, title: "Creating relay-fix") { Text("Git is checking out files · 3 s").monospacedDigit() }
                ToastCapsule(lead: .symbol("checkmark.circle.fill", Home.AgentStatus.idle.color), title: "relay-fix",
                             action: SurfaceAction(label: "Open") {}) { Text("Ready") }
                ToastCapsule(lead: .symbol("exclamationmark.triangle.fill", Home.PullRequest.Tone.held.color), title: "relay-fix",
                             action: SurfaceAction(label: "Retry") {}) { Text("Not created: the branch exists") }
                ToastCapsule(lead: .progress, title: "Connecting to studio")
            }
            CatalogSection(title: "Empty state") {
                EmptyState(symbol: "bubble.left.and.text.bubble.right", title: "No chats yet",
                           message: "Start an agent on a paired computer and it shows up here.",
                           primary: SurfaceAction(label: "New chat") {}, secondary: SurfaceAction(label: "Explore the demo") {})
                    .frame(minHeight: 280)
                    .background(.background, in: .rect(cornerRadius: Tokens.Radius.sm))
            }
            CatalogSection(
                title: "Card design picker",
                note: "Tap a thumbnail to choose a design. The last one shared is selected when you open the picker."
            ) {
                CardDesignPicker(selection: $design, phase: { Self.sampleCard($0) }, share: {})
                    .padding(.vertical, Tokens.Space.l)
                    .background(.background, in: .rect(cornerRadius: Tokens.Radius.sm))
            }
            CatalogSection(title: "Card design picker, reading", note: "Placeholders keep each design's shape; Share shows its progress.") {
                CardDesignPicker(selection: $readingDesign, phase: { _ in .loading },
                                 preparing: true, note: "Reading your history…", share: {})
                    .padding(.vertical, Tokens.Space.l)
                    .background(.background, in: .rect(cornerRadius: Tokens.Radius.sm))
            }
            CatalogSection(title: "Card design picker, older computer", note: "A design the computer cannot draw says how to get it; Share waits for it.") {
                CardDesignPicker(selection: $olderDesign, phase: { design in
                    design == .classic ? Self.sampleCard(design)
                        : .unavailable("Update Sheprd on this computer to share the \(design.title) card.")
                }, share: {})
                    .padding(.vertical, Tokens.Space.l)
                    .background(.background, in: .rect(cornerRadius: Tokens.Radius.sm))
            }
            CatalogSection(
                title: "Cost card design picker",
                note: "Cost and Tokens show estimated cost and token activity in Classic, Receipt, Story and Grid."
            ) {
                CardDesignPicker(selection: $costDesign, phase: { Self.sampleCard($0) }, share: {})
                    .padding(.vertical, Tokens.Space.l)
                    .background(.background, in: .rect(cornerRadius: Tokens.Radius.sm))
            }
            CatalogSection(title: "Cost card, older computer", note: "A computer that draws no cost card says which one to update.") {
                CardDesignPicker(selection: $olderCostDesign, phase: { _ in .unavailable("Update Sheprd on studio to share this card.") },
                                 share: {})
                    .padding(.vertical, Tokens.Space.l)
                    .background(.background, in: .rect(cornerRadius: Tokens.Radius.sm))
            }
            CatalogSection(title: "Sheets and alerts", note: "Short choices fit their content; forms open large. A destructive alert's button names what it does.") {
                PillFlow(spacing: Tokens.Space.m) {
                    Button("Fitted sheet") { fitted = true }.buttonKind(.secondary)
                    Button("Form sheet") { large = true }.buttonKind(.secondary)
                    Button("Destructive alert") { forgetting = true }.buttonKind(.secondary)
                }
            }
        }
        .sheet(isPresented: $fitted) {
            VStack(alignment: .leading, spacing: Tokens.Space.l) {
                Text("Open in").font(.headline)
                ForEach(["This phone", "studio", "MacBook Air"], id: \.self) { place in
                    Button(place) { fitted = false }.buttonKind(.secondary).frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .padding(Tokens.Space.xxl)
            .presentationDetents([.height(260), .large])
            .presentationDragIndicator(.visible)
        }
        .sheet(isPresented: $large) { SpecimenSheet() }
        .alert("Forget studio?", isPresented: $forgetting) {
            Button("Forget studio", role: .destructive) {}
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Its chats leave this phone. Pair again to see them.")
        }
    }
}
#endif
