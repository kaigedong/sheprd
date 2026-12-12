import SheprdRemoteCore
import SwiftUI

/// Every section of the You page for one summary, top to bottom.
struct YouSections: View {
    let summary: YouSummary

    var body: some View {
        if summary.totals.prompts == 0 {
            UsageCard {
                Label(
                    "No prompts in this span yet. Sheprd counts the prompts you send Claude Code, Codex, Pi and omp, from their session files on this computer and the machines it connects to.",
                    systemImage: "text.bubble"
                )
                .font(.footnote)
                .foregroundStyle(.secondary)
            }
        }
        YouHeadlineGrid(summary: summary)
        if !summary.days.isEmpty {
            YouHoursChart(summary: summary)
        }
        YouHoursOfDayChart(summary: summary)
        if summary.range.showsEveryDay, !summary.days.isEmpty {
            YouEveryDayCard(summary: summary)
        }
        YouPromptsCard(summary: summary)
        YouAppCard(app: summary.app)
        if !summary.devices.isEmpty {
            YouBarsCard(title: "Where you prompted from", rows: summary.devices.map { count in
                YouBarRow(id: count.label, name: YouFormat.device(count.label), value: count.count,
                          text: YouFormat.count(count.count), color: Self.deviceColor(count.label))
            })
        }
        if !summary.agents.isEmpty {
            YouBarsCard(title: "Agents", rows: summary.agents.map { count in
                let style = UsageAgentStyle(agent: count.label)
                return YouBarRow(id: count.label, name: style.name, value: count.count,
                                 text: YouFormat.count(count.count), color: style.color)
            })
        }
        if !summary.models.isEmpty {
            YouBarsCard(title: "Models", rows: summary.models.prefix(8).map { count in
                YouBarRow(id: count.label, name: count.label, value: count.count,
                          text: YouFormat.count(count.count), color: .secondary)
            })
        }
        if !summary.projects.isEmpty {
            YouBarsCard(title: "Projects by agent hours", rows: summary.projects.prefix(8).map { count in
                YouBarRow(id: count.label, name: count.label, value: count.count,
                          text: YouFormat.duration(count.count), color: YouColors.agents)
            })
        }
        YouBarsCard(
            title: "Commands you run most",
            rows: summary.app.commands.prefix(8).map { command in
                YouBarRow(id: command.name, name: YouFormat.commandName(command.name), value: command.count,
                          text: YouFormat.count(command.count), color: YouColors.you)
            },
            empty: "None counted yet"
        )
        Text(note)
            .font(.footnote)
            .foregroundStyle(.secondary)
            .padding(.horizontal, 4)
    }

    private var note: String {
        let base = "Hours are estimates: each prompt counts the time since your previous one, at most 10 minutes; agents count the pauses between their steps, at most 10 minutes each."
        guard let since = summary.historySince else { return base }
        let day = summary.dayLabel(since, year: true)
        return "\(base) History goes back to \(day)."
    }

    private static func deviceColor(_ label: String) -> Color {
        switch label {
        case "desktop": .blue
        case "phone_app": .green
        case "terminal": .yellow
        default: .secondary
        }
    }
}

/// Leverage, your hours, your time a day, agent hours, prompts, new
/// worktrees, and the streak, two to a row, each with its change from the
/// span before. The daily average counts only days since history began,
/// and is left out without any.
struct YouHeadlineGrid: View {
    let summary: YouSummary

    var body: some View {
        let now = summary.totals
        let before = summary.previous
        LazyVGrid(columns: [GridItem(.flexible(), spacing: 10), GridItem(.flexible(), spacing: 10)], spacing: 10) {
            tile("Leverage", YouFormat.leverage(now), "Agent hours per hour of yours")
            tile("Your hours", YouFormat.duration(now.activeMs),
                 change(now.activeMs, before.activeMs) ?? "Estimated from when you prompted")
            if summary.daily.days > 0 {
                tile("A day with Sheprd", YouFormat.perDay(summary.daily.activeMs), dailyDetail)
            }
            tile("Agent hours", YouFormat.duration(now.agentMs),
                 change(now.agentMs, before.agentMs) ?? "Summed across agents working at once")
            tile("Prompts sent", YouFormat.count(now.prompts),
                 change(now.prompts, before.prompts)
                    ?? (now.sessions == 1 ? "In one session" : "In \(YouFormat.count(now.sessions)) sessions"))
            tile("New worktrees", YouFormat.count(now.worktrees),
                 change(now.worktrees, before.worktrees) ?? "First used in this span")
            tile("Streak", YouFormat.streak(summary.streak.current),
                 "Longest \(summary.streak.longest) · \(now.activeDays) active days")
        }
    }

    private var dailyDetail: String {
        let daily = summary.daily
        let days = daily.days == 1 ? "1 day" : "\(YouFormat.count(daily.days)) days"
        return "Agents \(YouFormat.perDay(daily.agentMs)) a day · over \(days)"
    }

    private func change(_ now: Int64, _ before: Int64) -> String? {
        YouFormat.change(now: now, before: before, range: summary.range)
    }

    private func tile(_ title: String, _ value: String, _ detail: String) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(title).font(.caption).foregroundStyle(.secondary)
            Text(value).font(.title3.weight(.semibold).monospacedDigit()).lineLimit(1).minimumScaleFactor(0.6)
            Text(detail).font(.caption2.monospacedDigit()).foregroundStyle(.secondary).lineLimit(2, reservesSpace: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .accessibilityElement(children: .combine)
    }
}

/// Two-by-two figures in a titled card.
private struct YouFiguresCard: View {
    let title: String
    let figures: [(title: String, value: String)]
    var footnote: String?

    var body: some View {
        UsageCard(title: title) {
            LazyVGrid(columns: [GridItem(.flexible(), alignment: .leading), GridItem(.flexible(), alignment: .leading)],
                      alignment: .leading, spacing: 12) {
                ForEach(figures, id: \.title) { figure in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(figure.title).font(.caption).foregroundStyle(.secondary)
                        Text(figure.value).font(.title3.weight(.semibold).monospacedDigit()).lineLimit(1)
                            .minimumScaleFactor(0.7)
                    }
                    .accessibilityElement(children: .combine)
                }
            }
            if let footnote {
                Text(footnote).font(.caption).foregroundStyle(.secondary)
            }
        }
    }
}

/// How the person writes prompts.
struct YouPromptsCard: View {
    let summary: YouSummary

    var body: some View {
        let totals = summary.totals
        YouFiguresCard(title: "Your prompts", figures: [
            // A sum of computers only estimates it from each one's median.
            ("Words per prompt", (summary.medianIsEstimate ? "~" : "") + YouFormat.count(summary.medianWords)),
            ("Words written", YouFormat.count(totals.words)),
            ("From the phone", YouFormat.count(totals.phonePrompts)),
            ("With an image", YouFormat.count(totals.imagePrompts)),
        ])
    }
}

/// What the desktop app counted: clicks, keys, pointer travel, shortcuts.
struct YouAppCard: View {
    let app: YouApp

    var body: some View {
        YouFiguresCard(title: "In the app", figures: [
            ("Clicks", YouFormat.count(app.clicks)),
            ("Keystrokes", YouFormat.count(app.keys)),
            ("Pointer travel", YouFormat.distance(meters: app.pointerMeters)),
            ("By shortcut", YouFormat.precisePercent(app.shortcutShare ?? 0)),
        ], footnote: YouFormat.appNote(app))
    }
}

/// One labelled bar.
struct YouBarRow: Identifiable {
    let id: String
    let name: String
    let value: Int64
    let text: String
    let color: Color
}

/// Labelled bars, longest for the most, with each one's figure.
struct YouBarsCard: View {
    let title: String
    let rows: [YouBarRow]
    var empty: String?

    var body: some View {
        let peak = rows.map(\.value).max() ?? 0
        UsageCard(title: title) {
            if rows.isEmpty, let empty {
                Text(empty).font(.footnote).foregroundStyle(.secondary)
            }
            ForEach(rows) { row in
                VStack(alignment: .leading, spacing: 5) {
                    HStack(spacing: 6) {
                        Text(row.name).font(.subheadline).lineLimit(1).truncationMode(.middle)
                        Spacer(minLength: 6)
                        Text(row.text).font(.subheadline.monospacedDigit()).foregroundStyle(.secondary)
                    }
                    GeometryReader { geometry in
                        ZStack(alignment: .leading) {
                            Capsule().fill(Color(.tertiarySystemFill))
                            Capsule()
                                .fill(row.color)
                                .frame(width: max(3, geometry.size.width * (peak > 0 ? Double(row.value) / Double(peak) : 0)))
                        }
                    }
                    .frame(height: 3)
                    .accessibilityHidden(true)
                }
                .accessibilityElement(children: .combine)
            }
        }
    }
}
