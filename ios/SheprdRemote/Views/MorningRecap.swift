import SheprdRemoteCore
import SwiftUI

@MainActor @Observable
final class MorningReturn {
    private static let key = "morningReturn"
    var state: MorningRecap {
        didSet {
            guard oldValue != state else { return }
            #if DEBUG
            if Self.sample { return }
            #endif
            if let data = try? JSONEncoder().encode(state) { UserDefaults.standard.set(data, forKey: Self.key) }
        }
    }

    #if DEBUG
    static let sample = UserDefaults.standard.bool(forKey: "demo") && UserDefaults.standard.bool(forKey: "demoMorning")
    #endif

    init() {
        #if DEBUG
        if Self.sample {
            var demo = MorningRecap()
            demo.leave(at: Date.now.addingTimeInterval(-8 * 3600), items: [])
            demo.resume(at: .now)
            state = demo
            return
        }
        #endif
        state = UserDefaults.standard.data(forKey: Self.key)
            .flatMap { try? JSONDecoder().decode(MorningRecap.self, from: $0) } ?? MorningRecap()
    }

    func items(_ fleet: Fleet) -> [MorningRecap.Item] {
        #if DEBUG
        if Self.sample {
            let pull = Home.PullRequest(number: 412, url: "https://github.com/sheprd-demo/forecast/pull/412", tone: .ready)
            return state.changes(in: [MorningRecap.Item(pull, desktopSeen: nil)].compactMap { $0 })
        }
        #endif
        return fleet.demo ? [] : state.changes(in: fleet.signals.recapItems)
    }

    func collect(_ fleet: Fleet) {
        guard !fleet.demo else { return }
        var next = state
        next.collect(fleet.signals.recapItems, at: .now)
        if next != state { state = next }
    }

    func leave(_ fleet: Fleet) {
        guard !fleet.demo else { return }
        let items = fleet.machines.flatMap { machine in
            (machine.home?.workspaces ?? []).compactMap { workspace in
                workspace.pullRequest.flatMap { MorningRecap.Item($0, desktopSeen: machine.home?.recapSeen) }
            }
        }
        state.leave(at: .now, items: items)
    }
}

/// Mounted only on Home, inside the expanded Ask accessory. Keep the
/// one-shot flag outside the bar, which is recreated on scroll and tab changes.
struct MorningButton: View {
    @Environment(AppModel.self) private var model
    var ask: () -> Void
    @State private var presented = false
    @State private var afterDismiss: (() -> Void)?

    var body: some View {
        let morning = model.morning
        let state = morning.state
        let items = morning.items(model.fleet)
        ZStack {
            if !items.isEmpty {
                MorningBulb(seen: state.seen, count: items.count, animate: !state.animated) {
                    morning.state.present()
                } open: {
                    morning.state.present(opened: true)
                    presented = true
                }
            }
        }
        .sheet(isPresented: $presented, onDismiss: {
            afterDismiss?()
            afterDismiss = nil
        }) {
            NavigationStack {
                List {
                    Section {
                        ForEach(items) { item in
                            Button {
                                afterDismiss = { model.openPullRequest(item.pull) }
                                presented = false
                            } label: {
                                HStack(spacing: Tokens.Space.l) {
                                    Image(systemName: item.tone.symbol).foregroundStyle(item.tone.color)
                                    VStack(alignment: .leading, spacing: Tokens.Space.xs) {
                                        Text(item.tone.label.prefix(1).uppercased() + item.tone.label.dropFirst()).font(.headline)
                                        Text("\(item.pull.owner)/\(item.pull.repo) #\(String(item.pull.number))")
                                            .font(.subheadline).foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                    Image(systemName: "chevron.right").font(.footnote).foregroundStyle(.secondary)
                                }
                                .frame(minHeight: Tokens.Size.tapTargetIOS).contentShape(.rect)
                            }.buttonStyle(.plain)
                        }
                    } header: {
                        if let since = state.since {
                            Text("Since \(since.formatted(date: .abbreviated, time: .shortened))")
                        }
                    }
                    if items.isEmpty {
                        Text("Nothing needs your attention now.")
                    } else {
                        Section {
                            Button(model.quick.draft.isEmpty ? "Ask an agent what to tackle first" : "Add recap to Ask draft") {
                                let links = items.prefix(20).map(\.pull.url.absoluteString).joined(separator: "\n")
                                let prompt = "Review these pull requests. What’s blocked and what should I tackle first?\n" + links
                                afterDismiss = {
                                    model.quick.draft += (model.quick.draft.isEmpty ? "" : "\n\n") + prompt
                                    ask()
                                }
                                presented = false
                            }.disabled(model.quick.sending)
                            Button("Remind me in 4 hours") {
                                morning.state.later(at: .now)
                                presented = false
                            }
                        }
                    }
                }
                .navigationTitle("While you were away")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Close", systemImage: "xmark") { presented = false }
                    }
                }
            }
            .presentationDetents([.medium, .large])
            .presentationDragIndicator(.visible)
        }
        .task(id: state.snoozedUntil) {
            guard let until = state.snoozedUntil else { return }
            do { try await Task.sleep(for: .seconds(max(0, until.timeIntervalSinceNow))) }
            catch { return }
            morning.state.resume(at: .now)
        }
    }
}
