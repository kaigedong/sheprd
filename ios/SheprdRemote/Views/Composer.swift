import SheprdRemoteCore
import PhotosUI
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// The chat's composer: text with `/` completion, pictures from the
/// library, the camera, or the clipboard, text shortcuts, dictation on
/// the phone, and send or stop.
struct Composer: View {
    /// Where what is composed goes.
    enum Destination {
        /// The chat's program, as a prompt.
        case chat
        /// A terminal agent's own terminal, whose conversation is shown
        /// read only: pictures as dropped files, then the words, then
        /// Enter; stopping presses Esc.
        case terminal
    }

    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var scenePhase
    let key: PaneKey
    let store: ChatStore
    let transcript: Transcript
    @Bindable var reviewDraft: TurnReviewDraft
    var destination = Destination.chat
    /// The chat's plan credit: the line under the field and a model
    /// suggested for the draft.
    var credit: ChatCreditFeed?
    @Binding var problem: String?
    var history: (() -> Void)?
    var openSession: (() -> Void)?
    @AppStorage("composerPaletteTab") private var tab = ComposerChoice.Tab.commands
    @State private var browsing = false
    @State private var selected: ComposerPalette.Action?
    private var draft: String {
        get { reviewDraft.text }
        nonmutating set { reviewDraft.text = newValue }
    }
    @State private var cursor = -1
    @State private var insertion: Int?
    @State private var picker: ContextPicker?
    @State private var ignoredTrigger: ContextTrigger?
    @State private var checking: String?
    @State private var restoreFocus = false

    private var contexts: [DraftContext] {
        destination == .chat ? model.draftContext[key] ?? [] : []
    }

    private var contextScope: ContextScope? {
        guard destination == .chat, !readOnly, !model.fleet.demo,
              let machine = model.fleet.machines.first(where: { $0.id == key.device }),
              let workspace = machine.home?.workspaces.first(where: { $0.chats.contains { $0.pane == key.pane } }),
              let row = workspace.chats.first(where: { $0.pane == key.pane }) else { return nil }
        let owner = ChatItem(computer: machine.computer, workspace: workspace, chat: row)
        return ContextScope(fleet: model.fleet, owner: owner, epoch: store.cursor?.epoch.uuidString.lowercased() ?? "")
    }

    private var trigger: ContextTrigger? {
        guard focused, !composing, !dictation.active, picker == nil, checking == nil,
              let match = ContextTrigger.detect(draft, cursor: cursor), match != ignoredTrigger else { return nil }
        return match
    }

    private func show(_ page: ContextPicker.Page, match: ContextTrigger? = nil, replacing: String? = nil) {
        guard let scope = contextScope else { return }
        restoreFocus = focused
        picker = ContextPicker(page: page, workspace: scope.key, epoch: scope.epoch, trigger: match, replacing: replacing)
    }

    @ViewBuilder private var contextPanel: some View {
        if let checking { ProgressView(checking) }
        if let scope = contextScope {
            if let trigger {
                HStack(alignment: .top) {
                    ContextResults(scope: scope, kind: trigger.pull ? .pr : nil, query: trigger.query) { choice in
                        show(.choice(choice), match: trigger)
                    }.frame(height: 148)
                    Button("Dismiss results", systemImage: "xmark") { ignoredTrigger = trigger }.labelStyle(.iconOnly)
                }
            } else if !contexts.isEmpty {
                ContextTray(items: contexts) { item in
                    if let item { show(.inspect(item), replacing: item.id) }
                    else { show(.preview) }
                }.disabled(checking != nil)
            }
        } else if !contexts.isEmpty {
            Text("Context unavailable. Reconnect to this chat.")
        }
    }

    private func attach(_ item: DraftContext, from picker: ContextPicker) throws {
        guard contextScope?.key == picker.workspace, contextScope?.epoch == picker.epoch else {
            throw ContextIssue("Chat changed. Close and select again.")
        }
        var next = contexts
        if let id = picker.replacing {
            guard let index = next.firstIndex(where: { $0.id == id }) else { throw ContextIssue("Item removed.") }
            next[index] = item
        } else { next.append(item) }
        try DraftContext.check(next, device: key.device, epoch: store.cursor?.epoch.uuidString.lowercased() ?? "")
        if let match = picker.trigger {
            guard !composing, let updated = match.removing(from: draft) else {
                throw ContextIssue("Draft changed. Close and select again.")
            }
            insertion = match.start
            cursor = match.start
            draft = updated
        }
        model.draftContext[key] = next
    }

    /// Tells this composer from another window's on the same chat.
    @State private var id = UUID()
    @State private var pictures: [Picture] = []
    @State private var picks: [PhotosPickerItem] = []
    @State private var choosingPhotos = false
    @State private var takingPhoto = false
    @State private var clipboardHasImage = UIPasteboard.general.hasImages
    @State private var dictation = Dictation()
    /// Voice mode: talking with the agent, who answers aloud.
    @State private var talking = false
    /// The draft before dictation began, which dictated words follow.
    @State private var beforeDictation = ""
    @State private var focused = false
    /// Counts sends, for the haptic.
    @State private var sends = 0
    @State private var saving = false
    @State private var recent: UUID?
    private var online: Bool {
        if case .online = model.fleet.status(of: key.device) { return !store.stale && store.connected }
        return false
    }
    /// The last message on its way to a terminal: the next waits for it, so
    /// two messages never interleave their pictures, words, and Enter.
    @State private var terminalSend: Task<Void, Never>?
    /// This composer's side of the draft every client of the chat shares.
    @State private var shared = DraftSync()
    /// Whether the keyboard is composing marked text, which a draft from
    /// elsewhere waits for.
    @State private var composing = false
    /// The pause after typing before the draft is shared.
    @State private var sharing: Task<Void, Never>?
    /// The last draft on its way to the computer: the next waits for it, so
    /// an older one never lands last.
    @State private var draftSend: Task<Void, Never>?

    /// Whether nothing can be sent: a read-only transcript, unless what is
    /// typed goes to the agent's terminal.
    private var readOnly: Bool { transcript.readOnly && destination == .chat }

    /// The agent's suggested next messages, offered while the composer is
    /// empty and the person neither dictates nor put them away.
    private var nextStep: NextStep.Offer? {
        guard destination == .chat, draft.isEmpty, pictures.isEmpty, contexts.isEmpty, !dictation.active else { return nil }
        return NextStep.offer(in: transcript, dismissed: model.spentNextSteps[key])
    }

    /// The chat's credit, shown under the field of a chat's composer.
    private var shownCredit: ChatCredit? {
        destination == .chat ? credit?.credit : nil
    }

    /// A model suggested for the draft, while there is one and the chat
    /// is not already on it.
    private var suggestion: ChatCredit.Suggestion? {
        guard destination == .chat, !readOnly, !draft.isEmpty,
              let suggestion = credit?.suggestion, !suggestion.taken(in: transcript) else { return nil }
        return suggestion
    }

    var body: some View {
        VStack(spacing: 8) {
            if destination == .chat, !model.fleet.demo {
                OutboxPanel(store: store, online: online, recent: recent)
                if saving { ProgressView("Saving on this phone…") }
            }
            if let suggestion {
                CreditSuggestionLine(suggestion: suggestion) { use(suggestion) }
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            if let nextStep, case let suggestions = nextStep.suggestions(shortcuts: model.shortcuts.offered), !suggestions.isEmpty {
                NextStepCard(
                    suggestions: suggestions,
                    send: { sendNext($0) },
                    edit: { editNext($0, of: nextStep) },
                    dismiss: { model.spentNextSteps[key] = nextStep.entry }
                )
                .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            contextPanel
            if focused, !composing, !readOnly, !dictation.active, let query = ComposerChoice.slashQuery(draft) {
                SlashResults(choices: choices, query: query, busy: transcript.status == .working,
                             browse: { tab = $0; browse() }, pick: pick)
            }
            // The field itself takes a pasted picture, so the strip shows
            // only what is attached.
            if !pictures.isEmpty { pictureStrip }
            if case let .failed(reason) = dictation.phase {
                Text(reason).font(.footnote).foregroundStyle(.secondary)
            }
            // One capsule holds it all: + at its start, then the text, then
            // dictation and the voice, send, or stop circle at its end.
            HStack(alignment: .bottom, spacing: 2) {
                attachMenu
                ComposerField(placeholder: "Message \(transcript.agent)", text: $reviewDraft.text, focused: $focused, composing: $composing, cursor: $cursor, insertion: $insertion) { images in
                    for image in images.prefix(4 - pictures.count) { add(image) }
                }
                .disabled(readOnly)
                .padding(.leading, 2).padding(.vertical, 11)
                trailingButton
            }
            .padding(2)
            .glassEffect(.regular, in: .rect(cornerRadius: Tokens.Radius.lg))
            if let shownCredit { CreditLine(credit: shownCredit) }
        }
        .padding(.horizontal, 16).padding(.bottom, 6)
        .animation(.snappy, value: nextStep)
        .animation(.snappy, value: suggestion)
        .haptic(.selection, trigger: credit?.spent)
        .sheet(item: $picker, onDismiss: { if restoreFocus { focused = true } }) { selected in
            if let scope = contextScope, scope.epoch == selected.epoch, scope.key == selected.workspace {
                ContextSheet(scope: scope, picker: selected,
                             message: DraftContext.message(draft, contexts), images: pictures.map(\.thumbnail),
                             save: { try attach($0, from: selected) },
                             remove: { id in model.draftContext[key]?.removeAll { $0.id == id } })
            } else { Text("Chat unavailable. Reconnect and try again.") }
        }
        .photosPicker(isPresented: $choosingPhotos, selection: $picks, maxSelectionCount: 4, matching: .images)
        .fullScreenCover(isPresented: $takingPhoto) {
            CameraPicker { image in if let image { add(image) } }.ignoresSafeArea()
        }
        .fullScreenCover(isPresented: $talking) {
            TalkScreen(key: key, store: store,
                       title: model.fleet.chatItems.first { $0.key == key }?.chat.title ?? transcript.agent)
                .environment(model)
        }
        .onChange(of: picks) { _, chosen in
            picks = []
            for item in chosen {
                Task {
                    if let data = try? await item.loadTransferable(type: Data.self), let image = UIImage(data: data) {
                        add(image)
                    }
                }
            }
        }
        .onChange(of: dictation.text) { _, words in
            guard dictation.active || !words.isEmpty else { return }
            draft = beforeDictation.isEmpty ? words : beforeDictation + " " + words
        }
        .onReceive(NotificationCenter.default.publisher(for: UIPasteboard.changedNotification)) { _ in
            clipboardHasImage = UIPasteboard.general.hasImages
        }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)) { _ in
            clipboardHasImage = UIPasteboard.general.hasImages
        }
        .haptic(.start, trigger: dictation.phase == .listening) { _, now in now }
        .haptic(.impact(weight: .light), trigger: sends)
        .onAppear {
            model.fleet.composerOpened(id, in: key)
            // Memory first, which keeps uploads already under way; the
            // saved draft after a relaunch uploads its pictures again.
            if let saved = model.drafts.removeValue(forKey: key) {
                draft = saved.text
                pictures = saved.pictures
            } else if let saved = model.fleet.cache.draft(key.device, pane: key.pane) {
                draft = saved.text
                for jpeg in saved.pictures {
                    if let prepared = PreparedImage(jpeg: jpeg) { add(prepared) }
                }
            }
            #if DEBUG
            // The simulator loop's `-draft TEXT` types into the composer.
            if let text = UserDefaults.standard.string(forKey: "draft") { draft = text }
            #endif
            // Said here too: the camera hides this composer without ending
            // it, and coming back with the same words changes nothing.
            model.fleet.composer(id, in: key, drafted: !draft.isEmpty || !pictures.isEmpty || !contexts.isEmpty)
            // What it opened with may give way to a draft begun elsewhere;
            // words typed from now on may not.
            shared.restored(draft)
            if model.fleet.outbox.loaded || model.fleet.demo { observeSharedDraft() }
            credit?.draftChanged(draft)
        }
        .onDisappear {
            recent = nil
            shareDraft()
            if !draft.isEmpty || !pictures.isEmpty {
                model.drafts[key] = ComposerDraft(text: draft, pictures: pictures)
            }
            saveDraft()
            model.fleet.composerClosed(id, in: key)
        }
        .onChange(of: store.components.results, initial: true) { takeComponentResults() }
        .onChange(of: model.fleet.outbox.loaded) { _, loaded in if loaded { observeSharedDraft() } }
        .onChange(of: transcript.draft) { observeSharedDraft() }
        .onChange(of: composing) { _, now in if !now { observeSharedDraft() } }
        .onChange(of: draft) {
            ignoredTrigger = nil
            shareDraftSoon()
            credit?.draftChanged(draft)
        }
        .onChange(of: draft.isEmpty && pictures.isEmpty && contexts.isEmpty) { _, empty in
            model.fleet.composer(id, in: key, drafted: !empty)
        }
        .onChange(of: pictures.count, initial: true) { reviewDraft.photos = pictures.count }
        .onChange(of: composing || dictation.active || destination != .chat, initial: true) {
            reviewDraft.busy = composing || dictation.active || destination != .chat
        }
        .onChange(of: draft, initial: true) { _, value in
            store.draftPreview = String(value.prefix(120))
        }
        // The app may be ended while in the background, with no
        // disappearing first.
        .onChange(of: scenePhase) { _, phase in
            if phase != .active { recent = nil }
            guard phase == .background else { return }
            shareDraft()
            saveDraft()
        }
    }

    // MARK: Parts

    private var choices: [ComposerChoice] {
        ComposerChoice.choices(commands: transcript.commands, shortcuts: model.shortcuts.offered,
                               session: destination == .chat && openSession != nil,
                               model: transcript.options.contains { $0.category == .model })
    }

    private func browse() {
        focused = false
        browsing = true
    }

    private var attachMenu: some View {
        Button(action: browse) {
            Image(systemName: "plus").font(.title2)
                .frame(width: Tokens.Size.tapTargetIOS, height: Tokens.Size.tapTargetIOS)
        }
        .buttonStyle(.plain).disabled(readOnly)
        .accessibilityLabel("Add photos, context, commands, shortcuts or skills")
        .sheet(isPresented: $browsing, onDismiss: applySelection) {
            ComposerPalette(agent: transcript.agent, choices: choices, full: pictures.count >= 4,
                            paste: clipboardHasImage, context: contextScope != nil,
                            busy: transcript.status == .working, tab: $tab) {
                selected = $0
                browsing = false
            }
        }
    }

    // Present a picker only after UIKit has dismissed the sheet.
    private func applySelection() {
        defer { selected = nil }
        guard let selected, !readOnly else { return }
        switch selected {
        case .photos: choosingPhotos = true
        case .camera: takingPhoto = true
        case .paste: pastePhotos()
        case .context(let kind): show(.list(kind))
        case .pick(let row): pick(row)
        }
    }

    private func pick(_ row: ComposerChoice) {
        guard choices.contains(row) else { return }
        guard let text = row.applying(to: draft, agent: transcript.agent,
                                      hasAttachments: !pictures.isEmpty || !contexts.isEmpty) else {
            problem = "Send or clear your draft and attachments before using \(row.title)."
            return
        }
        if let shortcut = row.shortcut { model.shortcuts.recordUse(shortcut.id) }
        draft = text
        if row.opensSession {
            focused = false
            openSession?()
        } else {
            insertion = draft.utf16.count
            focused = true
        }
    }

    @ViewBuilder
    private var trailingButton: some View {
        let stopping = draft.isEmpty && pictures.isEmpty && contexts.isEmpty && transcript.status == .working
        if dictation.active {
            Button {
                Task { await dictation.stop() }
            } label: {
                Image(systemName: dictation.phase == .preparing ? "ellipsis" : "stop.fill")
                    .symbolEffect(.pulse, isActive: dictation.phase == .listening)
            }
            .buttonStyle(ComposerCircleStyle(fill: .red, ink: .white))
            .accessibilityLabel("Stop dictating")
        } else if draft.isEmpty && pictures.isEmpty && contexts.isEmpty && !stopping {
            Button {
                beforeDictation = draft
                Task { await dictation.start() }
            } label: {
                Image(systemName: "mic").font(.title3).foregroundStyle(.secondary)
                    .frame(width: Tokens.Size.tapTargetIOS, height: Tokens.Size.tapTargetIOS).contentShape(.rect)
            }
            .buttonStyle(.plain)
            .disabled(readOnly)
            .accessibilityLabel("Dictate")
            if destination == .chat {
                Button {
                    talking = true
                } label: {
                    Image(systemName: "waveform")
                }
                .buttonStyle(ComposerCircleStyle())
                .disabled(readOnly)
                .accessibilityLabel("Talk with \(transcript.agent)")
            }
        } else {
            Button {
                if !stopping {
                    sendPrompt(typed: true)
                    return
                }
                Feedback.shared.touch(.stop)
                if destination == .terminal {
                    toTerminal(keys: ["esc"])
                } else {
                    send(.cancel)
                }
            } label: {
                Image(systemName: stopping ? "stop.fill" : "arrow.up")
            }
            .buttonStyle(ComposerCircleStyle())
            .disabled(readOnly || checking != nil)
            .accessibilityLabel(stopping ? "Stop" : "Send")
        }
    }

    private var pictureStrip: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(pictures) { picture in
                    Image(uiImage: picture.thumbnail).resizable().scaledToFill()
                        .frame(width: 56, height: 56).clipShape(.rect(cornerRadius: 10))
                        .overlay {
                            if picture.upload == .failed {
                                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.yellow)
                            }
                        }
                        .overlay(alignment: .bottom) {
                            if picture.upload == .sending {
                                ThinProgress(value: picture.progress.fraction).padding(5)
                            }
                        }
                        .overlay(alignment: .topTrailing) {
                            Button {
                                pictures.removeAll { $0.id == picture.id }
                            } label: {
                                Image(systemName: "xmark.circle.fill").symbolRenderingMode(.palette)
                                    .foregroundStyle(.white, .black.opacity(0.6))
                            }
                            .offset(x: 6, y: -6)
                            .accessibilityLabel("Remove picture")
                        }
                }
            }
            .padding(.top, 6).padding(.horizontal, 2)
        }
    }

    // MARK: Actions

    /// Shrinks a picture to what the daemon takes and uploads it at once,
    /// so sending does not wait on it.
    private func add(_ image: UIImage) {
        guard let prepared = PreparedImage(image) else { return }
        add(prepared)
    }

    private func add(_ prepared: PreparedImage) {
        guard pictures.count < 4 else { return }
        // A terminal takes a picture only with the words it goes with: its
        // path is typed into the prompt then, not as soon as it is chosen.
        if destination == .terminal || !online || transcript.promptDelivery {
            pictures.append(.local(thumbnail: prepared.thumbnail, jpeg: prepared.jpeg))
            return
        }
        let progress = UploadProgress()
        let picture = Picture(
            thumbnail: prepared.thumbnail,
            jpeg: prepared.jpeg,
            progress: progress,
            task: upload(prepared.jpeg, progress: progress)
        )
        pictures.append(picture)
        let id = picture.id
        Task {
            let result: Picture.Upload
            do {
                result = .sent(try await picture.task.value)
            } catch {
                problem = error.localizedDescription
                result = .failed
            }
            if let index = pictures.firstIndex(where: { $0.id == id }) { pictures[index].upload = result }
        }
    }

    private func upload(_ jpeg: Data, progress: UploadProgress) -> Task<String, Error> {
        let pane = key.pane
        let device = key.device
        let fleet = model.fleet
        progress.fraction = 0
        return Task {
            try await fleet.call(device) { client, token in
                try await client.upload(jpeg, pane: pane, bearer: token) { fraction in
                    Task { @MainActor in progress.fraction = fraction }
                }
            }
        }
    }

    /// The picture's upload id, trying a failed upload once more rather
    /// than sending the prompt without it. A picture added while the pane
    /// showed its terminal (a new chat does until its agent is up) or put
    /// back after a refused send has no upload yet, and is uploaded now.
    private func uploaded(_ picture: Picture) async throws -> String {
        if let id = try? await picture.task.value, !id.isEmpty { return id }
        return try await upload(picture.jpeg, progress: picture.progress).value
    }

    /// Keeps the draft on disk for after a relaunch, or removes it once empty.
    private func saveDraft() {
        let saved = draft.isEmpty && pictures.isEmpty ? nil : Cache.Draft(text: draft, pictures: pictures.map(\.jpeg))
        model.fleet.save(draft: saved, for: key, by: id)
    }

    /// Puts what a component in the chat sent after what is typed, for the
    /// person to read, change, and send.
    private func takeComponentResults() {
        guard destination == .chat, !store.components.results.isEmpty else { return }
        let results = store.components.takeResults()
        guard !readOnly else { return }
        draft = ([draft].filter { !$0.isEmpty } + results).joined(separator: "\n\n")
    }

    // MARK: Shared draft

    /// Takes the chat's shared draft into the composer when another client
    /// changed it and nothing typed here waits to be shared. Only the words
    /// are shared, never the pictures.
    private func observeSharedDraft() {
        guard destination == .chat, !composing, !saving else { return }
        if let remote = store.transcript?.draft, !remote.text.isEmpty,
           let machine = model.fleet.machines.first(where: { $0.id == key.device }),
           model.fleet.outbox.items(key, machine.computer.fingerprint).contains(where: {
               $0.draftEditor == remote.editor && $0.text == remote.text
           }) { return }
        // From the store, which is current even in a task that outlived the
        // view it began in; `transcript` is the value it was drawn with.
        if let text = shared.observe(store.transcript?.draft ?? transcript.draft, typed: draft) {
            draft = text
        } else {
            // A draft restored here goes out once the program's is known.
            shareDraftSoon()
        }
    }

    /// Shares what is typed once typing pauses.
    private func shareDraftSoon() {
        guard destination == .chat else { return }
        sharing?.cancel()
        sharing = Task {
            try? await Task.sleep(for: .milliseconds(400))
            guard !Task.isCancelled, !composing else { return }
            shareDraft()
        }
    }

    /// Tells the chat what the composer holds now, when it does not know
    /// yet. A draft that fails to go out is not shown as a problem: the
    /// next edit or draft seen tries again.
    private func shareDraft() {
        sharing?.cancel()
        sharing = nil
        guard destination == .chat, !readOnly, online, !saving, let command = shared.edited(draft) else { return }
        let text = draft
        let fleet = model.fleet
        let key = key
        let before = draftSend
        draftSend = Task {
            await before?.value
            guard !Task.isCancelled else { return }
            let failure = await fleet.send(command, to: key)
            // Until it arrives, a draft from elsewhere waits; once it has,
            // that draft is weighed. One that failed goes again with the
            // next edit or draft seen, never in a loop while offline.
            guard !Task.isCancelled else { return }
            shared.delivered(text, reached: failure == nil)
            if failure == nil { observeSharedDraft() }
        }
    }

    /// The clipboard's pictures, read from the attach menu. Unlike a paste
    /// in the field, iOS may ask before letting the app read them.
    private func pastePhotos() {
        for image in (UIPasteboard.general.images ?? []).prefix(4 - pictures.count) { add(image) }
    }

    /// Sends one of the agent's suggested next messages as the send button
    /// would; one naming a shortcut counts as a use of it, as picking it
    /// from the menu does.
    private func sendNext(_ suggestion: NextStep.Suggestion) {
        if let shortcut = suggestion.shortcut { model.shortcuts.recordUse(shortcut) }
        draft = suggestion.text
        sendPrompt()
    }

    /// Puts one of `offer`'s suggested next messages in the field to change first.
    private func editNext(_ suggestion: NextStep.Suggestion, of offer: NextStep.Offer) {
        model.spentNextSteps[key] = offer.entry
        draft = suggestion.text
        focused = true
    }

    /// Validate after pictures finish. A refused or stale send leaves every input intact.
    private func sendContext() {
        guard checking == nil else { return }
        guard let scope = contextScope else { problem = "Reconnect to this chat before sending."; return }
        func checkQueue() throws {
            guard online, model.fleet.outbox.canSendContext(key, scope.owner.computer.fingerprint) else {
                throw ContextIssue("Reconnect and clear this chat’s outbox before sending context.")
            }
        }
        let sent = contexts
        let words = draft
        let photos = pictures
        let message = DraftContext.message(words, sent)
        checking = "Checking draft"
        problem = nil
        Task {
            defer { checking = nil }
            do {
                try checkQueue()
                try DraftContext.check(sent, device: key.device, epoch: scope.epoch)
                guard message.utf8.count <= 256 * 1024 else { throw ContextIssue("Message exceeds 256 KiB.") }
                var ids: [String] = []
                for photo in photos {
                    checking = "Uploading picture"
                    ids.append(try await uploaded(photo))
                }
                for item in sent {
                    checking = "Checking \(item.title)"
                    try await model.fleet.checkContext(item)
                }
                checking = "Checking destination"
                try await model.fleet.checkDestination(key, workspace: scope.key.workspace, epoch: scope.epoch)
                guard contexts == sent, contextScope?.key == scope.key, store.cursor?.epoch.uuidString.lowercased() == scope.epoch,
                      draft == words, pictures.map(\.id) == photos.map(\.id), store.transcript?.readOnly == false else {
                    throw ContextIssue("Draft or chat changed. Review before sending.")
                }
                try checkQueue()
                checking = "Sending message"
                let outgoing = store.sending(message, uploads: [])
                let failure = await model.fleet.send(.prompt(text: message, attachments: ids, shortcuts: model.shortcuts.hints), to: key, contextEpoch: scope.epoch)
                store.sent(outgoing, failed: failure != nil)
                if let failure { problem = failure; return }
                sends += 1
                if draft.hasPrefix(words) { draft.removeFirst(words.count) }
                pictures.removeAll { picture in photos.contains { $0.id == picture.id } }
                model.draftContext[key]?.removeAll { sent.contains($0) }
                if let saved = model.drafts[key], saved.text == words, saved.pictures.map(\.id) == photos.map(\.id) {
                    model.drafts.removeValue(forKey: key)
                }
                shareDraft()
                saveDraft()
            } catch { problem = error.localizedDescription }
        }
    }

    private func sendPrompt(typed: Bool = false) {
        guard !saving else { return }
        if !contexts.isEmpty { sendContext(); return }
        if let history, destination == .chat, pictures.isEmpty, draft.trimmingCharacters(in: .whitespacesAndNewlines) == "/resume" {
            draft = ""
            shareDraft()
            saveDraft()
            history()
            return
        }
        let text = draft
        let sentPictures = pictures
        sends += 1
        if destination == .terminal {
            sendToTerminal(text, pictures: sentPictures)
            return
        }
        // Answered: the suggestion does not come back while the chat has
        // yet to show the prompt.
        if let offer = NextStep.offer(in: transcript) { model.spentNextSteps[key] = offer.entry }
        if !model.fleet.demo, let machine = model.fleet.machines.first(where: { $0.id == key.device }) {
            let outbox = model.fleet.outbox
            let pin = machine.computer.fingerprint
            let waiting = !outbox.items(key, pin).isEmpty
            let current = store.transcript ?? transcript
            let ordinary = !text.trimmingCharacters(in: .whitespacesAndNewlines).hasPrefix("/")
            if !online || waiting || (ordinary && current.promptDelivery && current.auth == nil && current.permissions.isEmpty) {
                guard ordinary, current.auth == nil, current.permissions.isEmpty, !readOnly,
                      machine.status != .revoked, let cursor = store.cursor else {
                    problem = "Wait for the live chat before sending commands or answering questions."
                    return
                }
                let target = PhonePrompt.Target(current, cursor)
                var item = PhonePrompt(key: key, fingerprint: pin, cursor: cursor, target: target,
                                       text: text, pictures: sentPictures.map(\.jpeg))
                item.draftEditor = current.draft?.text == text ? current.draft?.editor : shared.editor
                let direct = online && !waiting && current.promptDelivery
                saving = true
                sharing?.cancel()
                draftSend?.cancel()
                let previousDraft = draftSend
                Task {
                    guard await outbox.enqueue(item) else { saving = false; return }
                    recent = typed && !direct && !waiting ? item.id : nil
                    if draft.hasPrefix(text) { draft.removeFirst(text.count) }
                    pictures.removeAll { picture in sentPictures.contains { $0.id == picture.id } }
                    dictation.reset()
                    saving = false
                    saveDraft()
                    shared = DraftSync(afterSubmitting: current.draft)
                    observeSharedDraft()
                    if direct {
                        await previousDraft?.value
                        await outbox.deliver([item], store: store, fleet: model.fleet, target: target, shortcuts: model.shortcuts.hints)
                    }
                }
                return
            }
        }
        draft = ""
        pictures = []
        dictation.reset()
        // At once, so the other composers empty with this one.
        shareDraft()
        saveDraft()
        let outgoing = store.sending(text, uploads: sentPictures.map(\.progress))
        Task {
            do {
                var ids: [String] = []
                for picture in sentPictures { ids.append(try await uploaded(picture)) }
                if !sentPictures.isEmpty { store.uploaded(outgoing) }
                problem = await model.fleet.send(.prompt(text: text, attachments: ids, shortcuts: model.shortcuts.hints), to: key)
            } catch {
                problem = error.localizedDescription
            }
            store.sent(outgoing, failed: problem != nil)
            if problem != nil {
                // The person may have started another message meanwhile:
                // the failed one goes back in front of it, not over it.
                if draft.isEmpty {
                    draft = text
                } else if !text.isEmpty {
                    draft = text + "\n\n" + draft
                }
                // Uploaded again when sent again: the computer may have
                // forgotten an id it refused, such as after it restarted.
                pictures = Array((sentPictures.map { $0.local } + pictures).prefix(4))
                // Kept on disk too, in case the person left the chat meanwhile.
                saveDraft()
            }
        }
    }

    private func send(_ command: ChatCommand) {
        Task { problem = await model.fleet.send(command, to: key) }
    }

    /// Switches to the suggested choice: the line goes at once, and the
    /// chat's header shows the new model as the command goes out.
    private func use(_ suggestion: ChatCredit.Suggestion) {
        credit?.used(suggestion)
        send(suggestion.command)
    }

    /// Types the message into the agent's terminal: each picture's path as
    /// a dropped file, the words as one paste, then Enter, in that order.
    /// What fails goes back into the composer.
    private func sendToTerminal(_ text: String, pictures sent: [Picture]) {
        draft = ""
        pictures = []
        dictation.reset()
        saveDraft()
        let pane = key.pane
        let before = terminalSend
        terminalSend = Task {
            await before?.value
            do {
                try await model.fleet.call(key.device) { client, token in
                    for picture in sent { try await client.termUpload(picture.jpeg, pane: pane, bearer: token) }
                    if !text.isEmpty { try await client.termPaste(text, pane: pane, bearer: token) }
                    try await client.termKeys(["enter"], pane: pane, bearer: token)
                }
                problem = nil
            } catch {
                problem = error.localizedDescription
                draft = draft.isEmpty ? text : text + "\n\n" + draft
                pictures = Array((sent + pictures).prefix(4))
                saveDraft()
            }
        }
    }

    private func toTerminal(keys: [String]) {
        let pane = key.pane
        Task {
            do {
                try await model.fleet.call(key.device) { client, token in
                    try await client.termKeys(keys, pane: pane, bearer: token)
                }
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}

/// A chat's unsent words and pictures, kept while the person is away
/// from it (`AppModel.drafts`).
struct ComposerDraft {
    let text: String
    fileprivate let pictures: [Picture]
}

/// A picture waiting in the composer.
private struct Picture: Identifiable {
    enum Upload: Equatable {
        case sending
        case sent(String)
        case failed
    }

    let id = UUID()
    let thumbnail: UIImage
    let jpeg: Data
    let progress: UploadProgress
    let task: Task<String, Error>
    var upload = Upload.sending

    /// A picture not uploaded to the chat: a terminal's, whose file goes
    /// with the words, or one a chat uploads when it is sent.
    @MainActor static func local(thumbnail: UIImage, jpeg: Data) -> Picture {
        Picture(thumbnail: thumbnail, jpeg: jpeg, progress: UploadProgress(), task: Task { "" }, upload: .sent(""))
    }

    /// This picture, to upload again when it is next sent.
    @MainActor var local: Picture { .local(thumbnail: thumbnail, jpeg: jpeg) }
}

/// A thin bar for how far an upload or a send has come.
struct ThinProgress: View {
    let value: Double

    var body: some View {
        ProgressView(value: min(max(value, 0), 1))
            .progressViewStyle(.linear)
            .scaleEffect(y: 0.6, anchor: .center)
            .animation(.easeOut(duration: 0.25), value: value)
    }
}

/// The camera, for a photo to send.
struct CameraPicker: UIViewControllerRepresentable {
    let done: (UIImage?) -> Void

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let picker = UIImagePickerController()
        picker.sourceType = .camera
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ picker: UIImagePickerController, context: Context) {}

    func makeCoordinator() -> Coordinator { Coordinator(done: done) }

    @MainActor
    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let done: (UIImage?) -> Void

        init(done: @escaping (UIImage?) -> Void) { self.done = done }

        func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            done(info[.originalImage] as? UIImage)
            picker.dismiss(animated: true)
        }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) {
            done(nil)
            picker.dismiss(animated: true)
        }
    }
}
