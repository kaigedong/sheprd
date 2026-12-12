#if DEBUG
import SheprdRemoteCore
import SwiftUI

/// Home, built only from catalog parts: an offer, the needs-you cards,
/// then agents by status under folding headers.
struct SpecimenHome: View {
    @State private var query = ""
    @State private var folded: Set<Home.AgentStatus> = [.idle]

    private static let sections: [(Home.AgentStatus, String)] = [(.working, "Working"), (.done, "Done"), (.idle, "Idle")]

    var body: some View {
        List {
            Section {
                BannerCard(symbol: "point.3.connected.trianglepath.dotted", tint: .indigo, title: "Join the studio fleet",
                           message: "studio offers 2 more computers to this phone.",
                           primary: SurfaceAction(label: "Join") {}, dismiss: {})
                    .listRowInsets(EdgeInsets())
                    .listRowBackground(Color.clear)
            }
            if let asking = CatalogSamples.asking {
                Section {
                    AnswerCard(item: asking.item, question: asking.question, open: {})
                        .listRowInsets(EdgeInsets())
                        .listRowBackground(Color.clear)
                } header: {
                    SectionHeader(title: "Needs you", mark: .status(.blocked), count: 1)
                }
            }
            ForEach(Self.sections, id: \.0) { status, title in
                let rows = CatalogSamples.chats(status)
                if !rows.isEmpty {
                    Section {
                        if !folded.contains(status) {
                            ForEach(rows) { ChatRowLabel(item: $0) }
                        }
                    } header: {
                        SectionHeader(title: title, mark: .status(status), count: rows.count, folded: folded.contains(status)) {
                            if folded.contains(status) { folded.remove(status) } else { folded.insert(status) }
                        }
                    }
                }
            }
        }
        .listStyle(.insetGrouped)
        .searchable(text: $query)
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button("Talk to Sheprd", systemImage: "waveform") {}
                Button("New Workspace", systemImage: "plus") {}
            }
        }
        // Below the list, not over it: a toast never covers a row, so the
        // list ends above it and scrolls its last row clear.
        .safeAreaInset(edge: .bottom, spacing: 0) {
            ToastCapsule(lead: .symbol("wifi.slash", .orange), title: "MacBook Air is offline") { Text("Showing chats as of 9:41") }
                .padding(.horizontal, Tokens.Space.xl).padding(.vertical, Tokens.Space.m)
                .background(Color(.systemGroupedBackground))
        }
    }
}

/// Settings, built only from catalog parts.
struct SpecimenSettings: View {
    @State private var haptics = true
    @State private var appearance = "System"

    var body: some View {
        List {
            Section {
                link("Computers", "desktopcomputer", .blue, value: "2 online")
                link("Fleet", "point.3.connected.trianglepath.dotted", .indigo, value: "3 members")
                link("Relays", "antenna.radiowaves.left.and.right", .teal, value: "1")
            }
            Section {
                link("Notifications", "bell.badge.fill", .red)
                link("Chats", "bubble.left.and.bubble.right.fill", .green)
                Toggle(isOn: $haptics) {
                    Label { Text("Haptics") } icon: { SettingsIcon(symbol: "hand.tap.fill", color: .orange) }
                }
            }
            Section {
                Picker(selection: $appearance) {
                    ForEach(["System", "Light", "Dark"], id: \.self) { Text($0).tag($0) }
                } label: {
                    Label { Text("Appearance") } icon: { SettingsIcon(symbol: "circle.lefthalf.filled", color: .blue) }
                }
                .pickerStyle(.menu)
            } footer: {
                Text("Terminals stay dark in either appearance.")
            }
            Section {
                LabeledContent("Version", value: "1.0 (42)")
            }
        }
        .listStyle(.insetGrouped)
    }

    private func link(_ title: String, _ symbol: String, _ color: Color, value: String? = nil) -> some View {
        NavigationLink {} label: {
            LabeledContent {
                if let value { Text(value) }
            } label: {
                Label { Text(title) } icon: { SettingsIcon(symbol: symbol, color: color) }
            }
        }
    }
}

/// A chat waiting on a question, built only from catalog parts: the
/// prompt, the agent's answer, the needs-you card, the next step, and the
/// composer.
struct SpecimenChat: View {
    @State private var draft = ""
    @State private var focused = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Tokens.Space.l) {
                Text("Push the widget refresh fix and open a pull request.")
                    .padding(.horizontal, Tokens.Space.l).padding(.vertical, Tokens.Space.m)
                    .background(Color.accentColor.opacity(0.18), in: .rect(cornerRadius: Tokens.Radius.md))
                    .frame(maxWidth: .infinity, alignment: .trailing)
                HStack(alignment: .top, spacing: Tokens.Space.m) {
                    AgentIcon(agent: "claude", size: Tokens.Size.agentIconSmall)
                    MarkdownView(text: """
                    Tests pass. The fix keeps the widget's timeline when the app is in the background.

                    ```sh
                    git push origin fix/widget-refresh
                    ```
                    """)
                }
                if let asking = CatalogSamples.asking {
                    AnswerCard(item: asking.item, question: asking.question, open: {})
                }
            }
            .padding(Tokens.Space.xl)
        }
        .safeAreaInset(edge: .bottom) {
            VStack(spacing: Tokens.Space.m) {
                NextStepPill(text: "Open the pull request", send: {}, edit: {}, dismiss: {})
                HStack(alignment: .bottom, spacing: 2) {
                    IconCircleButton(systemImage: "plus", label: "Attach", inline: true) {}
                    ComposerField(placeholder: "Message Claude", text: $draft, focused: $focused) { _ in }
                        .padding(.leading, 2).padding(.vertical, 11)
                    Button {} label: { Image(systemName: "stop.fill") }.buttonStyle(ComposerCircleStyle()).accessibilityLabel("Stop")
                }
                .padding(2)
                .glassEffect(.regular, in: .rect(cornerRadius: Tokens.Radius.lg))
                CreditLine(credit: DemoData.chatCredit(draft: ""))
            }
            .padding(.horizontal, Tokens.Space.l).padding(.bottom, Tokens.Space.m)
        }
        .toolbar {
            ToolbarItem(placement: .principal) {
                VStack(spacing: 0) {
                    Text("Push the widget fix").font(.subheadline.weight(.semibold))
                    Text("Studio · widget-refresh").font(.caption).foregroundStyle(.secondary)
                }
            }
        }
    }
}

/// The creation sheet over a plain page, open from the start so a
/// screenshot of the page shows it.
struct SpecimenSheetPage: View {
    @State private var shown = false

    var body: some View {
        Button("Show the sheet") { shown = true }.buttonKind(.secondary)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Color(.systemGroupedBackground))
            .onAppear { shown = true }
            .sheet(isPresented: $shown) { SpecimenSheet() }
    }
}

/// Making a workspace, built only from catalog parts: a form sheet whose
/// Create shows its progress at once in a toast.
struct SpecimenSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var repository = "sheprd"
    @State private var branch = "relay-fix"
    @State private var started: Date?

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Picker(selection: $repository) {
                        ForEach(["sheprd", "moonframe", "herdr"], id: \.self) { Text($0).tag($0) }
                    } label: {
                        Label { Text("Repository") } icon: { RepositoryAvatar(label: repository, size: Tokens.Size.agentIconMedium) }
                    }
                    LabeledContent("Branch") {
                        TextField("Branch", text: $branch).multilineTextAlignment(.trailing).font(.body.monospaced())
                    }
                } footer: {
                    Text("Sheprd makes a worktree on Studio and starts Claude in it.")
                }
                Section("Agent") {
                    HStack(spacing: Tokens.Space.l) {
                        AgentIcon(agent: "claude")
                        Text("Claude")
                        Spacer()
                        Image(systemName: "checkmark").foregroundStyle(.tint).fontWeight(.semibold)
                    }
                    HStack(spacing: Tokens.Space.l) {
                        AgentIcon(agent: "codex")
                        Text("Codex")
                    }
                }
            }
            .navigationTitle("New Workspace")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Create") { started = .now }.disabled(branch.isEmpty || started != nil)
                }
            }
            .safeAreaInset(edge: .bottom) {
                if let started {
                    ToastCapsule(lead: .progress, title: "Creating \(branch)") {
                        TimelineView(.periodic(from: started, by: 1)) { context in
                            Text("Git is checking out files · \(Int(context.date.timeIntervalSince(started))) s").monospacedDigit()
                        }
                    }
                    .padding(.horizontal, Tokens.Space.xl).padding(.bottom, Tokens.Space.m)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .animation(.spring(duration: Tokens.Motion.arrive), value: started)
        }
    }
}
#endif
