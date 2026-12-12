import SheprdRemoteCore
import SwiftUI

/// Usage > You: the person's own prompts, hours, and habits on one
/// computer, or on all of them added up, each machine counted once. A
/// summary already read shows at once; while another range is read the
/// last one stays, dimmed, with a spinner over it.
struct UsageYouPage<Controls: View>: View {
    /// Whose summary shows; nil with no computer paired.
    let source: YouSource?
    let range: YouSummary.Range
    @ViewBuilder let controls: Controls

    @Environment(AppModel.self) private var model
    /// The last summary shown, kept while another is read.
    @State private var shown: (source: YouSource, summary: YouSummary)?

    private var store: YouSummaryStore { YouSummaryStore.shared }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                controls
                if let source {
                    content(source)
                } else {
                    ContentUnavailableView(
                        "No Computers Paired",
                        systemImage: "desktopcomputer",
                        description: Text("Pair a computer to see your own use of Sheprd.")
                    )
                }
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 24)
        }
        .background(Color(.systemGroupedBackground))
        .refreshable {
            if let source { await store.load(source, range: range, online: online, model: model, force: true) }
        }
        // Runs on every visit and when a computer comes online, so a read
        // that failed while it was connecting, or one gone stale, is redone;
        // then reads again each minute while the page is open. The task
        // ends when the page goes away or the range or computers change,
        // and the summary on screen stays while each read runs.
        .task(id: fetchTrigger) {
            guard let trigger = fetchTrigger, !trigger.online.isEmpty else { return }
            while !Task.isCancelled {
                await store.load(trigger.source, range: trigger.range, online: trigger.online, model: model, force: false)
                try? await Task.sleep(for: .seconds(YouSummaryStore.freshFor))
            }
        }
        .onChange(of: current, initial: true) { _, summary in
            if let source, let summary { shown = (source, summary) }
        }
    }

    @ViewBuilder
    private func content(_ source: YouSource) -> some View {
        let loading = store.loading(source, range: range)
        if case .one(let device) = source, store.tooOld.contains(device), current == nil {
            message("Update Sheprd on this computer to see this page.", symbol: "arrow.down.circle")
        } else if let summary = displayed {
            let stale = current == nil
            let failure = store.failure(source, range: range)
            if case .all(let devices) = source, !loading {
                let counted = store.combined(range, devices: devices).counted
                if counted < devices.count {
                    message(
                        "Counting \(counted) of \(devices.count) computers; the others are offline, out of date, or could not be read.",
                        symbol: "exclamationmark.triangle.fill"
                    )
                }
            }
            VStack(alignment: .leading, spacing: 14) {
                YouSections(summary: summary)
            }
            .opacity(stale ? 0.45 : 1)
            .animation(.easeOut(duration: 0.15), value: stale)
            .overlay(alignment: .top) {
                if stale, failure == nil { ProgressView("Updating…").font(.footnote).padding(.top, 40) }
            }
            if let failure {
                message("Refresh failed: \(failure)", symbol: "exclamationmark.triangle.fill")
            }
        } else if let failure = store.failure(source, range: range) {
            message("Could not read your history: \(failure)", symbol: "exclamationmark.triangle.fill")
        } else if online.isEmpty {
            message(offlineText(source), symbol: "wifi.slash")
        } else if case .all = source, store.settled(range, online: online), !loading {
            message("No computer could be read. Pull to refresh.", symbol: "exclamationmark.triangle.fill")
        } else {
            UsageCard {
                HStack {
                    Spacer()
                    ProgressView(readingText(source)).font(.footnote)
                    Spacer()
                }
                .frame(height: 160)
            }
        }
    }

    private func message(_ text: String, symbol: String) -> some View {
        UsageCard {
            Label(text, systemImage: symbol)
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
    }

    private func offlineText(_ source: YouSource) -> String {
        if case .one(let device) = source, let computer = model.shownComputers.first(where: { $0.device == device }) {
            return "Your history shows when \(model.displayName(computer)) is back online."
        }
        return "Your history shows when a computer is back online."
    }

    private func readingText(_ source: YouSource) -> String {
        if case .all(let devices) = source { return "Reading your history on \(devices.count) computers…" }
        return "Reading your history…"
    }

    // MARK: State

    /// The computers of `source` that can answer now.
    private var online: [String] {
        let devices = source?.devices ?? []
        return model.shownComputers
            .filter { devices.contains($0.device) && ProviderUsageCache.isOnline($0, in: model) }
            .map(\.device)
    }

    /// What reading the summary depends on: what to read, and which
    /// computers can answer.
    private struct FetchTrigger: Hashable {
        var source: YouSource
        var range: YouSummary.Range
        var online: [String]
    }

    private var fetchTrigger: FetchTrigger? {
        source.map { FetchTrigger(source: $0, range: range, online: online) }
    }

    /// The summary of the source and range picked, once read.
    private var current: YouSummary? {
        source.flatMap { store.summary($0, range: range) }
    }

    /// The summary to draw: the current one, else the last one of the same
    /// source while the current one is read.
    private var displayed: YouSummary? {
        if let current { return current }
        guard let shown, shown.source == source else { return nil }
        return shown.summary
    }
}
