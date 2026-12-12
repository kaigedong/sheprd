import Foundation
import SheprdRemoteCore
import Testing

struct UsageSummaryTests {
    private static let wire = """
    {"range":"30d","since":1762560000000,"until":1765180800000,"bucket":"day",
     "totals":{"tokens":{"input":1630000,"cache_write_5m":0,"cache_write_1h":4520000,"cache_read":357000000,"output":1010000,"reasoning":118000},
       "processed":364160000,"cost":{"input":7.86,"cache_write":33.71,"cache_read":77.93,"output":22.70},
       "fast_cost":3.05,"fast_premium":1.52,"cache_savings":1569.15,"unpriced":4000000,"sessions":133,"active":28},
     "previous":{"tokens":{"input":1,"cache_write_5m":0,"cache_write_1h":0,"cache_read":0,"output":0,"reasoning":0},
       "processed":1,"cost":{"input":126.0,"cache_write":0,"cache_read":0,"output":0},
       "fast_cost":0,"fast_premium":0,"cache_savings":0,"unpriced":0,"sessions":1,"active":1},
     "series":[
       {"start":1762560000000,"agents":[{"agent":"claude","tokens":12000000,"cost":4.1},{"agent":"codex","tokens":800000,"cost":0.9}]},
       {"start":1762646400000,"agents":[]},
       {"start":1762732800000,"agents":[{"agent":"newbot","tokens":5,"cost":0.0}]}
     ],
     "agents":[{"key":"claude","label":"claude","agent":null,"tokens":318000000,"cost":114.84,"priced":true},
               {"key":"codex","label":"codex","agent":null,"tokens":46000000,"cost":27.36,"priced":true}],
     "models":[{"key":"claude-opus-5-5","label":"claude-opus-5-5","agent":"claude","tokens":1,"cost":1.0,"priced":true},
               {"key":"kimi-k2","label":"kimi-k2","agent":"pi","tokens":4000000,"cost":0,"priced":false}],
     "hosts":[{"key":"h1","label":"m4-pro-1","agent":null,"tokens":1,"cost":1.0,"priced":true},
              {"key":"h2","label":"idle","agent":null,"tokens":0,"cost":0,"priced":true}],
     "projects":[{"key":"herdr-gpui","label":"herdr-gpui","agent":null,"tokens":1,"cost":1.0,"priced":true}],
     "sessions":[{"id":"s1","title":"Fix login","agent":"claude","host":"m4-pro-1","project":"herdr-gpui","started_at":1,"updated_at":2,"tokens":1,"cost":1.0},
                 {"id":"s2","title":null,"agent":"codex","host":"m4-pro-1","project":null,"started_at":null,"updated_at":null,"tokens":1,"cost":0.5}],
     "machines":[{"id":"h1","label":"m4-pro-1"},{"id":"h2","label":"idle"}]}
    """

    @Test func decodesWirePayload() throws {
        let summary = try JSONDecoder().decode(UsageSummary.self, from: Data(Self.wire.utf8))
        #expect(summary.range == .month)
        #expect(summary.bucket == .day)
        #expect(summary.totals.tokens.cacheWrite == 4_520_000)
        #expect(summary.totals.tokens.allInput == 1_630_000 + 4_520_000 + 357_000_000)
        #expect(abs(summary.totals.cost.total - 142.20) < 0.001)
        #expect(summary.totals.fastPremium == 1.52)
        #expect(summary.series.count == 3)
        #expect(summary.series[1].agents.isEmpty)
        #expect(abs(summary.series[0].cost - 5.0) < 0.001)
        #expect(summary.series[0].tokens == 12_800_000)
        #expect(summary.agents.first?.agent == nil)
        #expect(summary.models[1].priced == false)
        #expect(summary.sessions[1].shownTitle == "Untitled")
        #expect(summary.sessions[0].shownTitle == "Fix login")
        #expect(summary.machines.map(\.label) == ["m4-pro-1", "idle"])
        #expect(summary.machineCount == 1)
        #expect(summary.stackOrder == ["claude", "codex", "newbot"])
    }

    @Test func derivedTotals() throws {
        let totals = try JSONDecoder().decode(UsageSummary.self, from: Data(Self.wire.utf8)).totals
        #expect(totals.processedPerActive == Int64(13_005_714))
        #expect(UsageFormat.multiple(try #require(totals.savingsMultiple)) == "11×")
        #expect(UsageFormat.percent(try #require(totals.cachedInputShare)) == "98%")
        #expect(UsageFormat.percent(try #require(totals.unpricedShare)) == "1%")
        #expect(UsageTotals().processedPerActive == nil)
        #expect(UsageTotals().savingsMultiple == nil)
    }

    @Test func toleratesMissingFields() throws {
        let json = #"{"range":"24h","since":0,"until":1}"#
        let summary = try JSONDecoder().decode(UsageSummary.self, from: Data(json.utf8))
        #expect(summary.bucket == .hour)
        #expect(summary.series.isEmpty)
        #expect(summary.totals == UsageTotals())
    }

    @Test func formatsTokens() {
        #expect(UsageFormat.tokens(364_000_000_000) == "364B")
        #expect(UsageFormat.tokens(4_050_000_000) == "4.05B")
        #expect(UsageFormat.tokens(118_000_000) == "118M")
        #expect(UsageFormat.tokens(12_000) == "12K")
        #expect(UsageFormat.tokens(12_340) == "12.3K")
        #expect(UsageFormat.tokens(1_234) == "1.23K")
        #expect(UsageFormat.tokens(999_999) == "1M")
        #expect(UsageFormat.tokens(950) == "950")
        #expect(UsageFormat.tokens(0) == "0")
    }

    @Test func formatsCosts() {
        #expect(UsageFormat.cost(114_841.73) == "$114,841.73")
        #expect(UsageFormat.cost(7.5) == "$7.50")
        #expect(UsageFormat.cost(0) == "$0.00")
        #expect(UsageFormat.cost(0.001) == "<$0.01")
        #expect(UsageFormat.cost(1_234_567.891) == "$1,234,567.89")
        #expect(UsageFormat.compactCost(114_841.73) == "$114.8k")
        #expect(UsageFormat.compactCost(4_000) == "$4k")
        #expect(UsageFormat.compactCost(1_250_000) == "$1.3M")
        #expect(UsageFormat.compactCost(999.6) == "$1k")
        #expect(UsageFormat.compactCost(950) == "$950")
        #expect(UsageFormat.compactCost(12.345) == "$12.35")
        #expect(UsageFormat.compactCost(0) == "$0")
    }

    @Test func formatsSharesAndChanges() {
        #expect(UsageFormat.percent(0.874) == "87%")
        #expect(UsageFormat.percent(0.001) == "<1%")
        #expect(UsageFormat.percent(0) == "0%")
        #expect(UsageFormat.multiple(2.44) == "2.4×")
        #expect(UsageFormat.change(current: 112, previous: 100, range: .month)
            == UsageChange(direction: .up, text: "▲ 12% vs previous 30d"))
        #expect(UsageFormat.change(current: 80, previous: 100, range: .day)
            == UsageChange(direction: .down, text: "▼ 20% vs previous 24h"))
        #expect(UsageFormat.change(current: 100.2, previous: 100, range: .week)?.direction == .flat)
        #expect(UsageFormat.change(current: 5, previous: 0, range: .week) == nil)
        #expect(UsageFormat.across(sessions: 133, machines: 2) == "Across 133 sessions · 2 machines")
        #expect(UsageFormat.across(sessions: 1, machines: 1) == "Across 1 session · 1 machine")
        #expect(UsageMetric.cost.text(114_841.73, compact: false) == "$114,841.73")
        #expect(UsageMetric.tokens.text(364_000_000) == "364M")
    }

    @Test func namesAndColorsAgents() {
        #expect(UsageAgentStyle(agent: "claude").name == "Claude Code")
        #expect(UsageAgentStyle(agent: "claude").light == 0xD9825B)
        #expect(UsageAgentStyle(agent: "codex").dark == 0xE4E2DC)
        #expect(UsageAgentStyle(agent: "pi").light == 0x5B8DEF)
        #expect(UsageAgentStyle(agent: "omp").name == "omp")
        #expect(UsageAgentStyle(agent: "opencode").name == "OpenCode")
        #expect(UsageAgentStyle(agent: "gemini").name == "Gemini")
        #expect(UsageAgentStyle(agent: "agy").name == "Antigravity")
        #expect(UsageAgentStyle(agent: "agy").light == 0x9A8EE0)
        let unknown = UsageAgentStyle(agent: "newbot")
        #expect(unknown.name == "Newbot")
        #expect(unknown.light == UsageAgentStyle.neutral)
    }

    @Test func demoSummaryIsSteadyAndConsistent() throws {
        let now = Date(timeIntervalSince1970: 1_765_180_800)
        #expect(DemoData.usageSummary(of: "other", range: .month, now: now) == nil)
        for range in UsageSummary.Range.allCases {
            let first = try #require(DemoData.usageSummary(of: DemoData.studio.device, range: range, now: now, offsetMinutes: 60))
            // Many times, with other dictionaries kept between them: one's
            // order follows its address, which a bare loop would reuse.
            var kept: [[String: (tokens: Int64, cost: Double)]] = []
            for turn in 0..<50 {
                kept.append(["claude": (Int64(turn), 0), "codex": (0, 0), "pi": (0, 0)])
                let again = DemoData.usageSummary(of: DemoData.studio.device, range: range, now: now, offsetMinutes: 60)
                try #require(first == again)
            }
            #expect(kept.count == 50)
            #expect(first.range == range)
            #expect(first.bucket == (range == .day ? .hour : .day))
            #expect(first.series.count == ["24h": 24, "7d": 7, "30d": 30, "90d": 90][range.rawValue])
            #expect(first.series.map(\.start) == first.series.map(\.start).sorted())
            let seriesTokens = first.series.reduce(Int64(0)) { $0 + $1.tokens }
            #expect(seriesTokens == first.totals.processed)
            #expect(first.totals.tokens.input + first.totals.tokens.cacheWrite
                + first.totals.tokens.cacheRead + first.totals.tokens.output == first.totals.processed)
            #expect(first.machines.count == 2)
        }
        let month = try #require(DemoData.usageSummary(of: DemoData.studio.device, range: .month, now: now))
        #expect(month.agents.first?.key == "claude")
        #expect(month.models.contains { !$0.priced })
        #expect(month.totals.processed > 0)
        #expect(UsageFormat.change(current: month.totals.cost.total, previous: month.previous.cost.total, range: .month)?.direction == .up)

        let build = try #require(DemoData.usageSummary(of: DemoData.studio.device, range: .month, host: "demo-host-build", now: now))
        #expect(build.hosts.map(\.key) == ["demo-host-build"])
        #expect(build.machines.count == 2)
        #expect(build.totals.processed < month.totals.processed)
    }

    // MARK: Cost card

    @Test func costCardDesignsAndTheirDemoCards() {
        #expect(CostCardDesign.allCases.map(\.rawValue) == ["classic", "receipt"])
        #expect(CostCardDesign.classic.pixelSize == (1200, 675))
        #expect(CostCardDesign.receipt.pixelSize == (1080, 1350))
        #expect(CostCardDesign.receipt.demoResource == "cost-card-demo-receipt")
        #expect(CostCardDesign.stored("story") == .classic)
        #expect(CostCardDesign.drawn(nil) == .classic)
        #expect(CostCardDesign.drawn("receipt") == .receipt)
    }

    @Test func theCostPostSaysWhatWasSpent() {
        var summary = UsageSummary(
            range: .month, since: 0, until: 1, bucket: .day,
            totals: UsageTotals(processed: 182_000_000, cost: UsageCost(input: 1000, output: 234.4), sessions: 412),
            models: [UsageShare(key: "claude-opus-4-5", label: "Claude Opus 4.5", tokens: 1, cost: 1)]
        )
        #expect(UsageFormat.shareText(summary)
            == "My last 30 days with Sheprd: $1,234 of tokens (182M) across 412 sessions, mostly Claude Opus 4.5. https://sheprd.org")
        summary.range = .day
        summary.totals = UsageTotals(processed: 950, cost: UsageCost(output: 4.5), sessions: 1)
        summary.models = []
        #expect(UsageFormat.shareText(summary) == "My last 24 hours with Sheprd: $4.50 of tokens (950) across 1 session. https://sheprd.org")
    }

    @Test func aUsageSummaryRoundTripsThroughItsJSON() throws {
        let summary = UsageSummary(
            range: .week, since: 0, until: 1, bucket: .day,
            totals: UsageTotals(tokens: UsageTokens(input: 1, cacheWrite5m: 2, cacheRead: 3), processed: 6,
                                cost: UsageCost(cacheWrite: 0.5), fastCost: 0.25, sessions: 1, active: 1),
            series: [UsagePoint(start: 0, agents: [UsageAgentPoint(agent: "claude", tokens: 6, cost: 0.5)])],
            models: [UsageShare(key: "m", label: "M", agent: "claude", tokens: 6, cost: 0.5, priced: false)],
            sessions: [UsageSession(id: "s", agent: "claude", host: "h", startedAt: 5, tokens: 6, cost: 0.5)],
            machines: [UsageMachine(id: "h", label: "studio")]
        )
        let data = try JSONEncoder().encode(summary)
        let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        let totals = try #require(json["totals"] as? [String: Any])
        #expect(totals["fast_cost"] as? Double == 0.25)
        #expect((totals["tokens"] as? [String: Any])?["cache_write_5m"] as? Int == 2)
        #expect((json["sessions"] as? [[String: Any]])?.first?["started_at"] as? Int == 5)
        #expect(try JSONDecoder().decode(UsageSummary.self, from: data) == summary)
    }
}
