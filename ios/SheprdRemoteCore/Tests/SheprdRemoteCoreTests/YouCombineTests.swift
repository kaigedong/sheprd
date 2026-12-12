import Foundation
@testable import SheprdRemoteCore
import Testing

struct YouCombineTests {
    private static let day: Int64 = 86_400_000
    /// A week ending on day 7's afternoon.
    private static let since: Int64 = 0
    private static let until: Int64 = 6 * day + day / 2

    /// A week's summary listing `hosts` with their prompts (nil for a
    /// computer that predates the list), its prompts spread as `days`
    /// says, or all on the last day.
    private static func summary(
        hosts: [(String, Int64)]?,
        prompts: Int64? = nil,
        days: [Int64]? = nil,
        median: Int64 = 10,
        streak: YouStreak = YouStreak(),
        host: String? = nil,
        until: Int64 = until,
        historySince: Int64? = 0,
        previousPrompts: Int64 = 5,
        app: YouApp = YouApp()
    ) -> YouSummary {
        let total = prompts ?? hosts?.reduce(0) { $0 + $1.1 } ?? 0
        let perDay = days ?? Array(repeating: 0, count: 6) + [total]
        return YouSummary(
            range: .week,
            since: since,
            until: until,
            historySince: historySince,
            totals: YouTotals(prompts: total, words: total * 10, activeMs: total * 60_000, agentMs: total * 120_000,
                              sessions: 1, activeDays: Int64(perDay.filter { $0 > 0 }.count)),
            previous: YouTotals(prompts: previousPrompts, activeDays: previousPrompts > 0 ? 6 : 0),
            days: perDay.enumerated().map { YouDay(at: Int64($0.offset) * day, prompts: $0.element) },
            hours: [total] + Array(repeating: 0, count: 23),
            medianWords: median,
            streak: streak,
            devices: [YouCount(label: "desktop", count: total)],
            models: [YouCount(label: "opus", count: total)],
            app: app,
            host: host,
            hosts: hosts?.map { YouHost(id: $0.0, label: $0.0, prompts: $0.1) }
        )
    }

    // MARK: Owners and parts

    @Test func eachMachineIsOwnedByTheComputerWithTheMostPromptsForIt() {
        let a = Self.summary(hosts: [("a", 100), ("b", 10)])
        let b = Self.summary(hosts: [("b", 50)])
        #expect(YouCombine.owners([("A", a), ("B", b)]) == ["a": "A", "b": "B"])
    }

    @Test func aTieGoesToTheEarlierComputer() {
        let a = Self.summary(hosts: [("x", 10)])
        let b = Self.summary(hosts: [("x", 10)])
        #expect(YouCombine.owners([("A", a), ("B", b)]) == ["x": "A"])
        #expect(YouCombine.owners([("B", b), ("A", a)]) == ["x": "B"])
    }

    @Test func aMedianOfSeveralComputersIsMarkedAnEstimate() {
        let a = Self.summary(hosts: [("a", 3)], median: 100)
        let b = Self.summary(hosts: [("b", 3)], median: 3)
        let both = YouCombine.merge([a, b], apps: [])
        #expect(both?.medianWords == 100)
        #expect(both?.medianIsEstimate == true)
        #expect(YouCombine.merge([a], apps: [])?.medianIsEstimate == false)
    }

    @Test func aMachineUsedOnlyInThePreviousSpanKeepsAnOwner() {
        // "old" has no prompts now; A lists more of its earlier prompts, so
        // A reads it alone and its previous prompts add to the change.
        var a = Self.summary(hosts: [("a", 100)])
        a.hosts?.append(YouHost(id: "old", label: "old", prompts: 0, previousPrompts: 40))
        var b = Self.summary(hosts: [("b", 50)])
        b.hosts?.append(YouHost(id: "old", label: "old", prompts: 0, previousPrompts: 40))
        b.hosts?.append(YouHost(id: "a", label: "a", prompts: 0, previousPrompts: 90))
        #expect(YouCombine.owners([("A", a), ("B", b)]) == ["a": "A", "b": "B", "old": "A"])
        #expect(YouCombine.plan([("A", a), ("B", b)]).parts.map(\.part) == [.whole, .hosts(["b"])])
    }

    @Test func partsAreWholeHostsOrNone() {
        let a = Self.summary(hosts: [("a", 100), ("b", 10)])
        let b = Self.summary(hosts: [("b", 50), ("c", 5)])
        let c = Self.summary(hosts: [("a", 1)])
        let plan = YouCombine.plan([("A", a), ("B", b), ("C", c)])
        #expect(plan.parts.map(\.part) == [.hosts(["a"]), .whole, .none])
        #expect(plan.skipped.isEmpty)
    }

    @Test func aComputerWithAnotherWindowIsSkipped() {
        let a = Self.summary(hosts: [("a", 1)])
        let b = Self.summary(hosts: [("b", 1)], until: Self.until + Self.day)
        let plan = YouCombine.plan([("A", a), ("B", b)])
        #expect(plan.parts.map(\.device) == ["B"])
        #expect(plan.skipped == ["A"])
        // A later read on the same day is the same window.
        #expect(YouCombine.sameWindow(a, Self.summary(hosts: [], until: Self.until + 1000)))
    }

    @Test func anOlderComputerCountsWholeOnlyWhenItOwnsEverything() {
        let older = Self.summary(hosts: nil, prompts: 40)
        let idle = Self.summary(hosts: [], previousPrompts: 0)
        #expect(YouCombine.plan([("O", older), ("N", idle)]).parts.map(\.part) == [.whole, .whole])
        // Prompts only in the span before still are another computer's.
        let earlier = Self.summary(hosts: [])
        #expect(YouCombine.plan([("O", older), ("N", earlier)]).parts.map(\.part) == [.uncounted, .whole])

        let busy = Self.summary(hosts: [("n", 10)])
        #expect(YouCombine.plan([("O", older), ("N", busy)]).parts.map(\.part) == [.uncounted, .whole])

        // Without prompts in either span it adds nothing, so it counts.
        let quiet = Self.summary(hosts: nil, prompts: 0, previousPrompts: 0)
        #expect(YouCombine.plan([("O", quiet), ("N", busy)]).parts.map(\.part) == [.none, .whole])
        // With prompts only in the span before, they are its unknown share.
        let lapsed = Self.summary(hosts: nil, prompts: 0)
        #expect(YouCombine.plan([("O", lapsed), ("N", busy)]).parts.map(\.part) == [.uncounted, .whole])
    }

    // MARK: Combining

    @Test func hostReadsAddOnlyTheComputersOwnMachines() {
        let a = Self.summary(hosts: [("a", 100), ("b", 10)])
        let b = Self.summary(hosts: [("b", 50)])
        let plan = YouCombine.plan([("A", a), ("B", b)])
        let onlyA = Self.summary(hosts: [("a", 100)], host: "a")
        let combined = YouCombine.combine(plan, wholes: ["A": a, "B": b]) { device, host in
            device == "A" && host == "a" ? onlyA : nil
        }
        #expect(combined.counted == 2)
        #expect(combined.summary?.totals.prompts == 150)
        #expect(combined.summary?.hosts?.map(\.id) == ["a", "b"])
        #expect(combined.summary?.host == nil)
    }

    @Test func anUnreadHostLeavesItsComputerUncounted() {
        let a = Self.summary(hosts: [("a", 100), ("b", 10)])
        let b = Self.summary(hosts: [("b", 50)])
        let combined = YouCombine.combine(YouCombine.plan([("A", a), ("B", b)]), wholes: ["A": a, "B": b]) { _, _ in nil }
        #expect(combined.counted == 1)
        #expect(combined.summary?.totals.prompts == 50)
    }

    @Test func aHostReadThatIgnoredTheFilterIsNotCounted() {
        // An older computer answers its whole summary, naming no host.
        let a = Self.summary(hosts: [("a", 100), ("b", 10)])
        let b = Self.summary(hosts: [("b", 50)])
        let combined = YouCombine.combine(YouCombine.plan([("A", a), ("B", b)]), wholes: ["A": a, "B": b]) { _, _ in a }
        #expect(combined.counted == 1)
        #expect(combined.summary?.totals.prompts == 50)
    }

    @Test func anUncountedOlderComputerStillAddsItsAppCounts() {
        let older = Self.summary(hosts: nil, prompts: 40, app: YouApp(clicks: 3))
        let busy = Self.summary(hosts: [("n", 10)], app: YouApp(clicks: 4))
        let combined = YouCombine.combine(YouCombine.plan([("O", older), ("N", busy)]), wholes: ["O": older, "N": busy]) { _, _ in nil }
        #expect(combined.counted == 1)
        #expect(combined.summary?.totals.prompts == 10)
        #expect(combined.summary?.app.clicks == 7)
    }

    // MARK: Merging

    @Test func totalsDaysAndHoursAddUp() throws {
        let a = Self.summary(hosts: [("a", 3)], days: [1, 0, 0, 0, 0, 0, 2])
        let b = Self.summary(hosts: [("b", 4)], days: [0, 4, 0, 0, 0, 0, 0])
        let merged = try #require(YouCombine.merge([a, b], apps: []))
        #expect(merged.totals.prompts == 7)
        #expect(merged.totals.words == 70)
        #expect(merged.totals.agentMs == 7 * 120_000)
        #expect(merged.totals.sessions == 2)
        #expect(merged.days.map(\.prompts) == [1, 4, 0, 0, 0, 0, 2])
        #expect(merged.totals.activeDays == 3)
        #expect(merged.hours[0] == 7)
        #expect(merged.hours.count == 24)
        // Six active days each, but a week has seven.
        #expect(merged.previous.prompts == 10)
        #expect(merged.previous.activeDays == 7)
    }

    @Test func historyStartsAtTheEarliestAndDailyIsRecomputed() throws {
        let a = Self.summary(hosts: [("a", 7)], historySince: 5 * Self.day)
        let b = Self.summary(hosts: [("b", 7)], historySince: 3 * Self.day + 1)
        let merged = try #require(YouCombine.merge([a, b], apps: []))
        #expect(merged.historySince == 3 * Self.day + 1)
        // Days 3 to 6 count: four days.
        #expect(merged.daily.days == 4)
        #expect(merged.daily.activeMs == 14 * 60_000 / 4)
        #expect(merged.daily.agentMs == 14 * 120_000 / 4)

        let none = try #require(YouCombine.merge([Self.summary(hosts: [], historySince: nil)], apps: []))
        #expect(none.daily == YouDaily())
    }

    @Test func streaksJoinAcrossComputers() throws {
        // A on days 0, 1, and 4; B on 2, 3, and 5: six days in a row, and
        // today (day 6) has none yet, so the run ending yesterday counts.
        let a = Self.summary(hosts: [("a", 3)], days: [1, 1, 0, 0, 1, 0, 0], streak: YouStreak(current: 0, longest: 2))
        let b = Self.summary(hosts: [("b", 3)], days: [0, 0, 1, 1, 0, 1, 0], streak: YouStreak(current: 1, longest: 2))
        let merged = try #require(YouCombine.merge([a, b], apps: []))
        #expect(merged.streak == YouStreak(current: 6, longest: 6))
    }

    @Test func aPartsLongerStreakFromBeforeTheSpanStands() throws {
        let a = Self.summary(hosts: [("a", 1)], days: [0, 0, 0, 0, 0, 0, 1], streak: YouStreak(current: 1, longest: 40))
        let b = Self.summary(hosts: [("b", 1)], days: [0, 0, 0, 0, 0, 0, 1], streak: YouStreak(current: 1, longest: 3))
        let merged = try #require(YouCombine.merge([a, b], apps: []))
        #expect(merged.streak == YouStreak(current: 1, longest: 40))
    }

    @Test func theMedianIsWeightedByPrompts() {
        #expect(YouCombine.weightedMedian([(10, 90), (50, 10)]) == 10)
        #expect(YouCombine.weightedMedian([(10, 10), (50, 90)]) == 50)
        // An even split takes the upper middle, as the computer and Android do.
        #expect(YouCombine.weightedMedian([(30, 5), (10, 5)]) == 30)
        #expect(YouCombine.weightedMedian([(100, 3), (3, 3)]) == 100)
        #expect(YouCombine.weightedMedian([(99, 0), (20, 4)]) == 20)
        #expect(YouCombine.weightedMedian([]) == 0)
    }

    @Test func listsMergeByLabelMostFirstAndCapped() {
        let merged = YouCombine.mergedCounts([
            [YouCount(label: "opus", count: 5), YouCount(label: "codex", count: 4)],
            [YouCount(label: "codex", count: 3)],
        ])
        #expect(merged == [YouCount(label: "codex", count: 7), YouCount(label: "opus", count: 5)])
        let many = (0..<30).map { YouCount(label: "p\($0)", count: Int64($0)) }
        #expect(YouCombine.mergedCounts([many]).count == YouCombine.maxShares)
    }

    @Test func appCountsAddUpFromTheEarliestDay() {
        let app = YouCombine.mergedApp([
            YouApp(since: "2026-03-01", clicks: 1, keys: 10, shortcuts: 2, pointerMeters: 1.5,
                   commands: [YouCommand(name: "NewWorktree", count: 2)]),
            YouApp(since: "2026-01-15", clicks: 2, keys: 5, shortcuts: 1, pointerMeters: 2,
                   commands: [YouCommand(name: "NewWorktree", count: 1), YouCommand(name: "ShowChanges", count: 5)]),
            YouApp(),
        ])
        #expect(app.since == "2026-01-15")
        #expect(app.clicks == 3)
        #expect(app.keys == 15)
        #expect(app.shortcuts == 3)
        #expect(app.pointerMeters == 3.5)
        #expect(app.commands == [YouCommand(name: "ShowChanges", count: 5), YouCommand(name: "NewWorktree", count: 3)])
    }

    @Test func theDemoComputersCombineWithEveryMachineOnce() throws {
        let now = Date(timeIntervalSince1970: 1_780_000_000)
        let studio = try #require(DemoData.youSummary(of: DemoData.studio.device, range: .month, now: now))
        let laptop = try #require(DemoData.youSummary(of: DemoData.laptop.device, range: .month, now: now))
        let plan = YouCombine.plan([(DemoData.studio.device, studio), (DemoData.laptop.device, laptop)])
        #expect(plan.parts.map(\.part) == [.whole, .whole])
        let combined = YouCombine.combine(
            plan, wholes: [DemoData.studio.device: studio, DemoData.laptop.device: laptop]
        ) { _, _ in nil }
        #expect(combined.counted == 2)
        #expect(combined.summary?.totals.prompts == studio.totals.prompts + laptop.totals.prompts)
        let build = DemoData.youSummary(of: DemoData.studio.device, range: .month, host: "demo-host-build", now: now)
        #expect(build?.host == "demo-host-build")
        #expect(build?.hosts?.map(\.id) == ["demo-host-build"])
    }

    // MARK: Posting

    @Test func aSummaryRoundTripsThroughItsJSON() throws {
        let summary = Self.summary(hosts: [("a", 3)], host: "a", app: YouApp(since: "2026-01-01", clicks: 2))
        let data = try JSONEncoder().encode(summary)
        let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(json["median_words"] as? Int == 10)
        #expect(json["history_since"] as? Int == 0)
        #expect((json["hosts"] as? [[String: Any]])?.first?["prompts"] as? Int == 3)
        #expect(((json["totals"] as? [String: Any])?["active_ms"]) as? Int == 180_000)
        #expect(try JSONDecoder().decode(YouSummary.self, from: data) == summary)
    }

    @Test func anOlderComputersSummaryHasNoHostList() throws {
        let json = #"{"range":"7d","since":0,"until":1}"#
        let summary = try JSONDecoder().decode(YouSummary.self, from: Data(json.utf8))
        #expect(summary.hosts == nil)
        #expect(summary.host == nil)
    }
}
