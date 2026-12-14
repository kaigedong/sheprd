import SheprdRemoteCore
import SwiftUI

/// Session C: the chat's name, cards for the context, the mode, thinking,
/// the session's other settings, and auto-accept, then closing the chat.
struct SessionSheet: View {
    @Environment(AppModel.self) private var model
    let key: PaneKey
    let store: ChatStore
    /// The chat's name as the lists show it.
    let name: String
    /// The terminal backend the chat runs on, such as `Herdr 2`; `nil`
    /// from older computers. Shown with the service owning the
    /// conversation, such as T3 Code, when there is one.
    let backend: String?
    /// The chat's plan credit, for each other choice's factor.
    var credit: ChatCreditFeed?
    /// The chat's pane is gone; the chat screen leaves with the sheet.
    var history: (() -> Void)?
    let onClosed: () -> Void
    @State private var problem: String?
    @State private var confirmingClose = false
    @State private var closing = false
    /// The name being typed; `nil` until the field is edited.
    @State private var draft: String?
    @State private var renaming = false
    /// A separate agent session is reading the chat for a name.
    @State private var suggesting = false
    @FocusState private var naming: Bool
    /// Share This Session is open.
    @State private var sharing = false
    @Environment(\.dismiss) private var dismiss

    private var favoriteTarget: FavoriteTarget? {
        guard let item = model.fleet.chatItems.first(where: { $0.key == key }) else { return nil }
        return FavoriteTarget(key: item.key, favorite: item.chat.favorite == true)
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                // Picks show at once; the sync bar says when they are not in yet.
                if let transcript = store.transcript.map({ model.fleet.chat($0, for: key) }) {
                    VStack(spacing: 14) {
                        nameCard()
                        contextCard(transcript)
                        if let history, !transcript.readOnly {
                            Button("Agent history and related chats", systemImage: "clock.arrow.circlepath", action: history)
                        }
                        if key.pane.hasPrefix("core:") {
                            NavigationLink {
                                ContinueChat(key: key, store: store, closeSession: { dismiss() })
                            } label: {
                                Label(transcript.readOnly ? "View move" : "Continue on another computer", systemImage: "arrow.left.arrow.right")
                                    .frame(maxWidth: .infinity, alignment: .leading)
                            }
                            .card()
                        }
                        if !transcript.readOnly {
                            shareCard()
                            if let harnesses = transcript.harnesses, harnesses.available.count > 1 {
                                // A prompt this phone sent starts a turn before its echo arrives.
                                agentTiles(harnesses, in: transcript, idle: !transcript.answering && store.outgoing.isEmpty)
                            }
                            let settings = SessionSettings(transcript)
                            if let mode = settings.mode { choiceCard(mode) }
                            if let thinking = settings.thinking { choiceCard(thinking) }
                            if !settings.others.isEmpty { optionsCard(settings.others) }
                            autoAcceptCard(transcript)
                            closeButton(transcript)
                        }
                        if let problem { Text(problem).font(.footnote).foregroundStyle(.red) }
                    }
                    .padding(16)
                }
            }
            .navigationTitle("Session")
            .navigationDestination(isPresented: $sharing) {
                ShareSessionView(key: key).environment(model)
            }
            #if DEBUG
            // `-session YES -share YES` opens it on the sample chat.
            .onAppear { if UserDefaults.standard.bool(forKey: "share") { sharing = true } }
            #endif
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if let favorite = favoriteTarget {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button {
                            toggleFavorite(favorite)
                        } label: {
                            FavoriteStarIcon(favorite: favorite.favorite)
                        }
                        .haptic(.selection, trigger: favorite.favorite)
                        .accessibilityIdentifier("session-favorite-button")
                        .accessibilityLabel(favorite.favorite ? "Remove from Favorites" : "Add to Favorites")
                        .accessibilityAddTraits(favorite.favorite ? .isSelected : [])
                    }
                }
            }
            .overlay(alignment: .top) { SyncBar().ignoresSafeArea(edges: .top) }
        }
    }

    // MARK: Cards

    private func nameCard() -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Name").font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
            HStack {
                TextField("Name", text: Binding(get: { draft ?? name }, set: { draft = $0 }))
                    .font(.headline)
                    .submitLabel(.done)
                    .focused($naming)
                    .onSubmit { rename(draft ?? name) }
                    // The suggestion replaces the name when it comes, so
                    // nothing typed meanwhile is lost to it.
                    .disabled(suggesting)
                if renaming {
                    ProgressView()
                } else if naming {
                    Button("Save") { rename(draft ?? name) }.font(.subheadline.weight(.semibold))
                }
            }
            HStack(spacing: 16) {
                Button { suggest() } label: {
                    if suggesting {
                        Label("Naming…", systemImage: "sparkles")
                    } else {
                        Label("Name from Chat", systemImage: "sparkles")
                    }
                }
                Button("Use the Agent's Title") { rename("") }
            }
            .font(.caption)
            .disabled(renaming || suggesting)
        }
        .card()
    }

    private func contextCard(_ transcript: Transcript) -> some View {
        HStack(spacing: 18) {
            ZStack {
                ContextRing(percent: transcript.usage?.percent ?? 0, size: 76, lineWidth: 8)
                Text("\(transcript.usage?.percent ?? 0)%").font(.title3.weight(.semibold).monospacedDigit())
            }
            VStack(alignment: .leading, spacing: 4) {
                Text(currentName(transcript.options.first { $0.category == .model }) ?? transcript.agent)
                    .font(.headline)
                if let usage = transcript.usage {
                    Text("\(tokens(usage.used)) of \(tokens(usage.size)) tokens").font(.subheadline).foregroundStyle(.secondary)
                } else {
                    Text("No usage reported yet").font(.subheadline).foregroundStyle(.secondary)
                }
                if let host = model.shownComputers.displayName(forDevice: key.device) {
                    Label(host, systemImage: "desktopcomputer").font(.subheadline).foregroundStyle(.secondary)
                }
                if let runsOn = transcript.runsOn(backend: backend) {
                    Label(runsOn, systemImage: "terminal").font(.subheadline).foregroundStyle(.secondary)
                }
            }
            Spacer(minLength: 0)
        }
        .card()
    }

    /// Opens Share This Session: a read-only link to the chat, made by its
    /// computer, as the desktop's chat header offers it.
    private func shareCard() -> some View {
        Button { sharing = true } label: {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Label("Share This Session", systemImage: "square.and.arrow.up").font(.headline)
                    Text("A read-only link anyone can open in a browser.")
                        .font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .card()
    }

    /// The agents the chat may hand its conversation to, as the desktop's
    /// agent button offers them. While the agent answers, a pick waits for
    /// the turn to end and is marked for the next prompt.
    private func agentTiles(_ harnesses: Harnesses, in transcript: Transcript, idle: Bool) -> some View {
        let next = model.nextAgents[key]?.waiting(in: transcript)
        let chosen = next ?? harnesses.current
        return VStack(alignment: .leading, spacing: 10) {
            Text("Agent").font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 92), spacing: 10)], spacing: 10) {
                ForEach(harnesses.available, id: \.self) { agent in
                    let selected = agent == chosen
                    Button {
                        // Mid-turn every pick is sent: another client may have
                        // changed the scheduled switch since.
                        if !selected || !idle { pickAgent(agent, in: transcript, idle: idle) }
                    } label: {
                        VStack(spacing: 6) {
                            AgentIcon(agent: agent, size: 32)
                            Text(Self.agentName(agent)).font(.caption.weight(.medium)).lineLimit(1)
                            if agent == next {
                                Text("Next prompt").font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                            }
                        }
                        .frame(maxWidth: .infinity).padding(.vertical, 10)
                        .background(selected ? AnyShapeStyle(.tint.opacity(0.16)) : AnyShapeStyle(.fill.quinary), in: .rect(cornerRadius: 14))
                        .overlay {
                            RoundedRectangle(cornerRadius: 14)
                                .strokeBorder(selected ? AnyShapeStyle(.tint) : AnyShapeStyle(.clear),
                                              style: StrokeStyle(lineWidth: 1.5, dash: agent == next ? [4, 3] : []))
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Self.agentName(agent))
                    .accessibilityValue(agent == next ? "Next prompt" : "")
                    .accessibilityAddTraits(selected ? .isSelected : [])
                }
            }
            .animation(.snappy, value: chosen)
            .haptic(.selection, trigger: chosen)
            Text(agentCaption(next: next, idle: idle))
                .font(.caption).foregroundStyle(.secondary)
        }
        .card()
    }

    private func agentCaption(next: String?, idle: Bool) -> String {
        if let next { return "Switches to \(Self.agentName(next)) when this response finishes, for your next prompt." }
        if idle { return "The new agent picks up this conversation with your next message." }
        return "A new pick applies to your next prompt, once this response finishes."
    }

    /// Switches at once while the agent is idle, else once its turn ends;
    /// picking the running agent again cancels a scheduled switch.
    private func pickAgent(_ agent: String, in transcript: Transcript, idle: Bool) {
        let command: ChatCommand = idle ? .setAgent(agent) : .switchAgentWhenIdle(agent)
        let next = idle || agent == transcript.harnesses?.current
            ? nil : NextAgent(picking: agent, in: transcript)
        // Queued now, in the order of the taps.
        let sending = model.agentPicks.send(command, next: next, to: key, model: model)
        Task {
            problem = await sending.value
            if problem == nil { model.recentAgent = agent }
        }
    }

    /// An agent's name as Sheprd shows it (`sheprd_chat_protocol::Agent`).
    static func agentName(_ agent: String) -> String {
        switch agent {
        case "opencode": "OpenCode"
        case "kimi": "Kimi Code"
        case "muse": "Muse Code"
        default: agent.prefix(1).uppercased() + agent.dropFirst()
        }
    }

    private func choiceCard(_ setting: SessionSettings.Picker) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(setting.name).font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
            SessionChoicePicker(setting: setting, factors: setting.option.flatMap { credit?.credit?.factors[$0] } ?? [:]) {
                send(setting.command($0))
            }
        }
        .card()
    }

    private func optionsCard(_ options: [ConfigOption]) -> some View {
        VStack(spacing: 12) {
            ForEach(options) { option in
                switch option.kind {
                case let .select(choices, current):
                    HStack {
                        Text(option.name)
                        Spacer()
                        Menu {
                            ForEach(choices, id: \.id) { choice in
                                Button {
                                    send(.setOption(id: option.id, value: .choice(choice.id)))
                                } label: {
                                    // A menu row takes no pill: the factor follows the name.
                                    let name = credit?.credit?.label(choice.name, option: option.id, choice: choice.id) ?? choice.name
                                    if choice.id == current { Label(choice.name, systemImage: "checkmark") } else { Text(verbatim: name) }
                                }
                            }
                        } label: {
                            HStack(spacing: 4) {
                                Text(choices.first { $0.id == current }?.name ?? current).lineLimit(1)
                                Image(systemName: "chevron.up.chevron.down").font(.caption)
                            }
                        }
                    }
                case let .toggle(current):
                    Toggle(option.name, isOn: Binding(
                        get: { current },
                        set: { send(.setOption(id: option.id, value: .toggle($0))) }
                    ))
                }
            }
        }
        .card()
    }

    private func autoAcceptCard(_ transcript: Transcript) -> some View {
        Toggle(isOn: Binding(get: { transcript.autoAccept }, set: { send(.setAutoAccept($0)) })) {
            VStack(alignment: .leading, spacing: 2) {
                Label("Auto-accept", systemImage: "bolt.shield").font(.headline)
                Text("Allows every tool call without asking.")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .tint(.red)
        .card(tint: transcript.autoAccept ? .red : nil)
    }

    private func closeButton(_ transcript: Transcript) -> some View {
        Button(role: .destructive) { confirmingClose = true } label: {
            HStack {
                Label("Close Chat", systemImage: "xmark.circle")
                Spacer()
                if closing { ProgressView() }
            }
            .font(.headline)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(16)
            .background(.red.opacity(0.12), in: .rect(cornerRadius: 20))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .foregroundStyle(.red)
        .disabled(closing)
        .confirmationDialog("Close this chat?", isPresented: $confirmingClose, titleVisibility: .visible) {
            Button("Close Chat", role: .destructive) { close() }
        } message: {
            Text("Its pane closes in Sheprd and \(transcript.agent) stops.")
        }
    }

    // MARK: Actions

    private func toggleFavorite(_ target: FavoriteTarget) {
        Task {
            do {
                try await model.fleet.setFavorite(!target.favorite, for: target.key)
                problem = nil
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    private func close() {
        closing = true
        Task {
            do {
                try await model.fleet.closeChatPane(key)
                onClosed()
            } catch {
                problem = error.localizedDescription
            }
            closing = false
        }
    }

    /// The agent's name for the chat goes in the field and is kept at once;
    /// the field still edits it, and the agent's own title comes back
    /// with the button beside.
    private func suggest() {
        naming = false
        suggesting = true
        Task {
            do {
                let title = try await model.fleet.suggestTitle(key)
                draft = title
                suggesting = false
                rename(title)
            } catch {
                problem = error.localizedDescription
                suggesting = false
            }
        }
    }

    /// An empty name clears the chat's own, so its title is the agent's.
    private func rename(_ label: String) {
        naming = false
        renaming = true
        Task {
            do {
                try await model.fleet.rename(key, to: label)
                draft = nil
                problem = nil
            } catch {
                problem = error.localizedDescription
            }
            renaming = false
        }
    }

    /// A mode or auto-accept picked here is what new chats with this agent
    /// start with, once the chat took the command.
    private func send(_ command: ChatCommand) {
        let save = model.pickStart(command, agent: store.transcript?.agent ?? "")
        Task {
            problem = await model.fleet.send(command, to: key)
            if problem == nil {
                save?()
            }
        }
    }

    private func currentName(_ option: ConfigOption?) -> String? {
        guard let option, case let .select(choices, current) = option.kind else { return nil }
        return choices.first { $0.id == current }?.name ?? current
    }

    private func tokens(_ count: UInt64) -> String {
        count >= 1000 ? "\(count / 1000)k" : "\(count)"
    }
}

private extension View {
    func card(tint: Color? = nil) -> some View {
        padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(tint.map { AnyShapeStyle($0.opacity(0.12)) } ?? AnyShapeStyle(.background.secondary), in: .rect(cornerRadius: 20))
    }
}

struct ContextRing: View {
    /// How full the context is; nil, an empty ring, before the agent says.
    var percent: Int?
    var size: CGFloat = 20
    var lineWidth: CGFloat = 3

    var body: some View {
        ZStack {
            Circle().stroke(.quaternary, lineWidth: lineWidth)
            Circle().trim(from: 0, to: Double(percent ?? 0) / 100)
                .stroke((percent ?? 0) > 80 ? AnyShapeStyle(.orange) : AnyShapeStyle(.tint), style: StrokeStyle(lineWidth: lineWidth, lineCap: .round))
                .rotationEffect(.degrees(-90))
        }
        .frame(width: size, height: size)
        .accessibilityLabel(percent.map { "Context \($0) percent full" } ?? "Session")
    }
}
