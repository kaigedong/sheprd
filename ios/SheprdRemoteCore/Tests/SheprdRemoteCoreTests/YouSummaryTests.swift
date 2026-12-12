import Foundation
import SheprdRemoteCore
import Testing

struct YouSummaryTests {
    /// A real 7-day answer, trimmed, with its projects renamed.
    private static let wire = """
    {"range":"7d","since":1796284800000,"until":1796870384660,"history_since":1784310367509,
     "totals":{"prompts":810,"phone_prompts":156,"image_prompts":0,"words":50650,"active_ms":155268126,"agent_ms":469262371,"sessions":185,"active_days":7,"worktrees":145},
     "previous":{"prompts":919,"phone_prompts":177,"image_prompts":0,"words":36616,"active_ms":158377447,"agent_ms":517646820,"sessions":248,"active_days":7,"worktrees":140},
     "days":[{"at":1796284800000,"prompts":133,"active_ms":25293229,"agent_ms":93827290},
             {"at":1796371200000,"prompts":245,"active_ms":37871541,"agent_ms":168284990},
             {"at":1796457600000,"prompts":169,"active_ms":35732085,"agent_ms":81216654}],
     "hours":[54,38,10,3,1,0,0,0,81,120,49,34,40,35,13,28,59,52,38,45,36,24,29,21],
     "median_words":18,"streak":{"current":7,"longest":7},
     "daily":{"days":7,"active_ms":22181160,"agent_ms":67037481},
     "devices":[{"label":"desktop","count":449},{"label":"phone_app","count":156},{"label":"other","count":105},{"label":"terminal","count":100}],
     "agents":[{"label":"claude","count":778},{"label":"codex","count":31},{"label":"pi","count":1}],
     "models":[{"label":"claude-opus-5-5","count":772},{"label":"gpt-6.2-astra","count":31},{"label":"claude-haiku-5-5","count":2},{"label":"gpt-6-astra","count":1}],
     "projects":[{"label":"web-app","count":350428847},{"label":"api","count":107549749}],
     "app":{"since":null,"clicks":0,"keys":0,"shortcuts":0,"pointer_meters":0.0,"commands":[]}}
    """

    @Test func decodesWirePayload() throws {
        let summary = try JSONDecoder().decode(YouSummary.self, from: Data(Self.wire.utf8))
        #expect(summary.range == .week)
        #expect(summary.historySince == 1_784_310_367_509)
        #expect(summary.totals.prompts == 810)
        #expect(summary.totals.phonePrompts == 156)
        #expect(summary.totals.activeMs == 155_268_126)
        #expect(summary.previous.worktrees == 140)
        #expect(summary.days.count == 3)
        #expect(summary.days[1].agentMs == 168_284_990)
        #expect(summary.hours.count == 24)
        #expect(summary.hours.reduce(0, +) == 810)
        #expect(summary.medianWords == 18)
        #expect(summary.streak == YouStreak(current: 7, longest: 7))
        #expect(summary.daily == YouDaily(days: 7, activeMs: 22_181_160, agentMs: 67_037_481))
        #expect(summary.devices.map(\.label) == ["desktop", "phone_app", "other", "terminal"])
        #expect(summary.agents.first == YouCount(label: "claude", count: 778))
        #expect(summary.projects.map(\.label) == ["web-app", "api"])
        #expect(summary.app.since == nil)
        #expect(summary.app.commands.isEmpty)
        #expect(summary.app.shortcutShare == nil)
        #expect(UsageFormat.percent(try #require(summary.nightShare)) == "19%")
        #expect(summary.peakDayPrompts == 245)
        #expect(!summary.range.showsEveryDay)
    }

    @Test func decodesAppCounts() throws {
        let json = #"""
        {"range":"365d","since":0,"until":1,
         "app":{"since":"2026-12-09","clicks":48920,"keys":212000,"shortcuts":184016,"pointer_meters":3210.5,
                "commands":[{"name":"NewWorktree","count":96}]}}
        """#
        let summary = try JSONDecoder().decode(YouSummary.self, from: Data(json.utf8))
        #expect(summary.range == .year)
        #expect(summary.range.showsEveryDay)
        #expect(summary.app.since == "2026-12-09")
        #expect(summary.app.commands == [YouCommand(name: "NewWorktree", count: 96)])
        #expect(YouFormat.precisePercent(try #require(summary.app.shortcutShare)) == "86.8%")
        #expect(YouFormat.distance(meters: summary.app.pointerMeters) == "3.2 km")
        #expect(YouFormat.appNote(summary.app) == "Counted inside Sheprd since 2026-12-09, never which keys")
    }

    @Test func emptySummary() throws {
        let json = #"{"range":"30d","since":0,"until":1,"history_since":null}"#
        let summary = try JSONDecoder().decode(YouSummary.self, from: Data(json.utf8))
        #expect(summary.totals == YouTotals())
        #expect(summary.previous == YouTotals())
        #expect(summary.days.isEmpty)
        #expect(summary.hours == Array(repeating: 0, count: 24))
        #expect(summary.historySince == nil)
        #expect(summary.nightShare == nil)
        #expect(summary.peakDayPrompts == 1)
        #expect(summary.app == YouApp())
        // An older computer sends no daily averages.
        #expect(summary.daily == YouDaily())
        #expect(YouFormat.leverage(summary.totals) == "Not enough yet")
        #expect(YouFormat.change(now: 5, before: summary.previous.prompts, range: .month) == nil)
        #expect(YouFormat.appNote(summary.app).hasPrefix("Sheprd on the computer starts counting"))
    }

    @Test func formatsLeverageAndChanges() throws {
        let summary = try JSONDecoder().decode(YouSummary.self, from: Data(Self.wire.utf8))
        #expect(YouFormat.leverage(summary.totals) == "3.0×")
        #expect(YouFormat.leverage(YouTotals(activeMs: 3_600_000, agentMs: 8_640_000)) == "2.4×")
        #expect(YouFormat.leverage(YouTotals(activeMs: 0, agentMs: 10)) == "Not enough yet")
        #expect(YouFormat.leverage(YouTotals(activeMs: 10, agentMs: 0)) == "Not enough yet")
        #expect(YouFormat.change(now: summary.totals.prompts, before: summary.previous.prompts, range: .week)
            == "▼ 12% vs previous 7d")
        #expect(YouFormat.change(now: 125, before: 100, range: .year) == "▲ 25% vs previous 365d")
        #expect(YouFormat.change(now: 100, before: 100, range: .month) == "▲ 0% vs previous 30d")
    }

    @Test func formatsDurations() {
        #expect(YouFormat.duration(0) == "0 min")
        #expect(YouFormat.duration(42 * 60_000 + 30_000) == "42 min")
        #expect(YouFormat.duration(3_600_000) == "1.0 h")
        #expect(YouFormat.duration(12_240_000) == "3.4 h")
        #expect(YouFormat.duration(155_268_126) == "43 h")
        #expect(YouFormat.duration(163 * 3_600_000) == "163 h")
        #expect(YouFormat.duration(-5) == "0 min")
    }

    @Test func formatsDailyAverages() {
        #expect(YouFormat.perDay(0) == "0 min")
        #expect(YouFormat.perDay(-5) == "0 min")
        #expect(YouFormat.perDay(25 * 60_000 + 59_000) == "25 min")
        #expect(YouFormat.perDay(59 * 60_000 + 59_999) == "59 min")
        #expect(YouFormat.perDay(3_600_000) == "1.0 h")
        #expect(YouFormat.perDay(6_840_000) == "1.9 h")
        #expect(YouFormat.perDay(12 * 3_600_000) == "12.0 h")
    }

    @Test func namesCardDesigns() {
        #expect(YouCardDesign.allCases.map(\.rawValue) == ["classic", "receipt", "story", "grid"])
        #expect(YouCardDesign.stored(nil) == .classic)
        #expect(YouCardDesign.stored("receipt") == .receipt)
        #expect(YouCardDesign.stored("poster") == .classic)
        #expect(YouCardDesign.story.aspectRatio < YouCardDesign.receipt.aspectRatio)
        #expect(YouCardDesign.receipt.aspectRatio < 1)
        #expect(YouCardDesign.grid.aspectRatio == YouCardDesign.classic.aspectRatio)
        #expect(YouCardDesign.grid.demoResource == "you-card-demo-grid")
    }

    @Test func aCardWithoutItsDesignHeaderWasDrawnClassic() {
        // Computers from before the designs name none and draw Classic.
        #expect(YouCardDesign.drawn(nil) == .classic)
        #expect(YouCardDesign.drawn("receipt") == .receipt)
        #expect(YouCardDesign.drawn("story") == .story)
        #expect(YouCardDesign.drawn("poster") == .classic)
    }

    @Test func namesCommandsAndDevices() {
        #expect(YouFormat.commandName("NewWorktree") == "New Worktree")
        #expect(YouFormat.commandName("ToggleSidebar") == "Toggle Sidebar")
        #expect(YouFormat.commandName("OpenURL") == "Open URL")
        #expect(YouFormat.commandName("workspace::ShowChanges") == "Show Changes")
        #expect(YouFormat.commandName("Quit") == "Quit")
        #expect(YouFormat.device("desktop") == "Sheprd desktop")
        #expect(YouFormat.device("phone_app") == "Sheprd on a phone")
        #expect(YouFormat.device("terminal") == "Sheprd terminal")
        #expect(YouFormat.device("other") == "Straight in the agent")
        #expect(YouFormat.device("watch") == "watch")
        #expect(YouFormat.count(212_000) == "212,000")
        #expect(YouFormat.distance(meters: 640.4) == "640 m")
        #expect(YouFormat.streak(1) == "One day")
        #expect(YouFormat.streak(41) == "41 days")
    }

    @Test func placesDaysUnderTheSummaryOffset() throws {
        // New York in summer: 4 h behind UTC; its midnight is 04:00 UTC.
        let json = #"{"range":"7d","since":1768449600000,"until":1768536000000,"offset":-14400000,"days":[{"at":1768449600000}]}"#
        let summary = try JSONDecoder().decode(YouSummary.self, from: Data(json.utf8))
        #expect(summary.offset == -14_400_000)
        let at = try #require(summary.days.first?.at)
        #expect(at == 1_768_449_600_000) // 2026-01-15T04:00:00Z
        #expect(summary.dayLabel(at, locale: Locale(identifier: "en_US")) == "Jan 15")
        #expect(summary.dayLabel(at, year: true, locale: Locale(identifier: "en_US")) == "Jan 15, 2026")
        #expect(summary.weekdayRow(at) == 3) // Thursday, Monday first
        let parts = summary.calendar.dateComponents([.year, .month, .day], from: summary.date(at))
        #expect(parts.year == 2026 && parts.month == 1 && parts.day == 15)
        // An older computer sends no offset: UTC.
        let old = try JSONDecoder().decode(YouSummary.self, from: Data(#"{"range":"7d","since":0,"until":1}"#.utf8))
        #expect(old.offset == 0)
        #expect(old.dayLabel(0, locale: Locale(identifier: "en_US")) == "Jan 1")
    }

    @Test func writesShareText() {
        let hour: Int64 = 3_600_000
        var summary = YouSummary(
            range: .month, since: 0, until: 1,
            totals: YouTotals(prompts: 2876, activeMs: 164 * hour, agentMs: 387 * hour),
            streak: YouStreak(current: 30, longest: 30)
        )
        #expect(YouFormat.shareText(summary)
            == "My last 30 days with Sheprd: 2,876 prompts, 2.4× leverage (387 agent hours to my 164), a 30-day streak. https://sheprd.org")
        summary.range = .week
        summary.streak.current = 1
        summary.totals.activeMs = 0
        #expect(YouFormat.shareText(summary) == "My week with Sheprd: 2,876 prompts. https://sheprd.org")
        summary.range = .year
        summary.totals = YouTotals(prompts: 3, activeMs: 60_000, agentMs: 200_000)
        #expect(YouFormat.shareText(summary)
            == "My year with Sheprd: 3 prompts, 3.3× leverage (1 agent hours to my 1). https://sheprd.org")
        summary.range = .quarter
        #expect(YouFormat.shareText(summary).hasPrefix("My last 90 days with Sheprd: "))
        // The daily average goes between leverage and the streak.
        summary = YouSummary(
            range: .year, since: 0, until: 1,
            totals: YouTotals(prompts: 4827, activeMs: 276 * hour, agentMs: 595 * hour),
            streak: YouStreak(current: 43, longest: 43),
            daily: YouDaily(days: 146, activeMs: 6_840_000, agentMs: 14_700_000)
        )
        #expect(YouFormat.shareText(summary)
            == "My year with Sheprd: 4,827 prompts, 2.2× leverage (595 agent hours to my 276), 1.9 h a day, a 43-day streak. https://sheprd.org")
        summary.daily.activeMs = 25 * 60_000
        #expect(YouFormat.shareText(summary).contains(", 25 min a day, "))
        // Under a minute a day, or no history, says nothing.
        summary.daily.activeMs = 59_999
        #expect(!YouFormat.shareText(summary).contains("a day"))
        summary.daily = YouDaily(days: 0, activeMs: 6_840_000)
        #expect(!YouFormat.shareText(summary).contains("a day"))
    }

    @Test func demoSummaryIsSteadyAndConsistent() throws {
        let now = Date(timeIntervalSince1970: 1_765_180_800)
        #expect(DemoData.youSummary(of: "other", range: .month, now: now) == nil)
        for range in YouSummary.Range.allCases {
            let first = try #require(DemoData.youSummary(of: DemoData.studio.device, range: range, now: now, offsetMinutes: 60))
            #expect(first == DemoData.youSummary(of: DemoData.studio.device, range: range, now: now, offsetMinutes: 60))
            #expect(first.range == range)
            #expect(first.days.count == ["7d": 7, "30d": 30, "90d": 90, "365d": 365][range.rawValue])
            #expect(first.days.map(\.at) == first.days.map(\.at).sorted())
            #expect(first.days.reduce(Int64(0)) { $0 + $1.prompts } == first.totals.prompts)
            #expect(first.totals.leverage != nil)
            #expect(first.streak.current <= first.streak.longest)
            #expect(!first.app.commands.isEmpty)
            #expect(first.daily.days == Int64(first.days.count))
            #expect(first.daily.activeMs == first.totals.activeMs / first.daily.days)
        }
        let laptop = try #require(DemoData.youSummary(of: DemoData.laptop.device, range: .month, now: now))
        let studio = try #require(DemoData.youSummary(of: DemoData.studio.device, range: .month, now: now))
        #expect(laptop.totals.prompts < studio.totals.prompts)
    }
}
