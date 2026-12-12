import Foundation

extension DemoData {
    /// A made-up You summary for a demo computer, the same from one call to
    /// the next for the same moment: Studio's owner prompts through the
    /// working week, now and then late at night, mostly at the desk and
    /// sometimes from the phone; the laptop sees a little of it. `host`
    /// keeps one of the computer's machines, as the computer filters it.
    /// Nil for any other computer.
    public static func youSummary(
        of device: String,
        range: YouSummary.Range,
        host: String? = nil,
        now: Date = .now,
        offsetMinutes: Int = 0
    ) -> YouSummary? {
        var scale: Double
        let machines: [(id: String, label: String, share: Double)]
        switch device {
        case studio.device:
            scale = 1
            machines = [("demo-host-studio", "studio", 0.72), ("demo-host-build", "build-box", 0.28)]
        case laptop.device:
            scale = 0.22
            machines = [("demo-host-laptop", "macbook-air", 1)]
        default: return nil
        }
        let shown = host.map { id in machines.filter { $0.id == id } } ?? machines
        if host != nil { scale *= shown.first?.share ?? 0 }
        let day: Int64 = 86_400_000
        let count: Int64 = switch range {
        case .week: 7
        case .month: 30
        case .quarter: 90
        case .year: 365
        }
        let nowMs = Int64(now.timeIntervalSince1970 * 1000)
        let offset = Int64(offsetMinutes) * 60_000
        let last = youFloorDiv(nowMs + offset, day) * day - offset
        let since = last - (count - 1) * day

        var days: [YouDay] = []
        for slot in 0..<count {
            let at = since + slot * day
            let index = youFloorDiv(at + offset, day)
            let weight = youDayWeight(index)
            let prompts = Int64((52 * weight * (0.5 + youNoise(index, salt: 1)) * scale).rounded())
            let active = prompts * Int64(110_000 + 80_000 * youNoise(index, salt: 2))
            let agent = Int64(Double(active) * (1.6 + 1.6 * youNoise(index, salt: 3)))
            days.append(YouDay(at: at, prompts: prompts, activeMs: active, agentMs: agent))
        }

        let prompts = days.reduce(Int64(0)) { $0 + $1.prompts }
        let activeMs = days.reduce(Int64(0)) { $0 + $1.activeMs }
        let agentMs = days.reduce(Int64(0)) { $0 + $1.agentMs }
        let activeDays = Int64(days.filter { $0.prompts > 0 }.count)
        let totals = YouTotals(
            prompts: prompts,
            phonePrompts: prompts * 14 / 100,
            imagePrompts: prompts * 3 / 100,
            words: prompts * 21,
            activeMs: activeMs,
            agentMs: agentMs,
            sessions: prompts / 6,
            activeDays: activeDays,
            worktrees: prompts / 34
        )
        let previous = YouTotals(
            prompts: prompts * 82 / 100,
            phonePrompts: prompts * 10 / 100,
            imagePrompts: prompts * 2 / 100,
            words: prompts * 18,
            activeMs: activeMs * 88 / 100,
            agentMs: agentMs * 70 / 100,
            sessions: prompts / 7,
            activeDays: max(activeDays - 2, 0),
            worktrees: prompts / 41
        )

        let profile: [Double] = [
            1.2, 0.8, 0.4, 0.1, 0, 0, 0, 0.3, 1.6, 2.4, 2.8, 2.6,
            1.4, 1.8, 2.7, 3.0, 2.9, 2.5, 1.6, 1.2, 1.4, 1.7, 1.9, 1.6,
        ]
        let profileTotal = profile.reduce(0, +)
        let hours = profile.map { Int64((Double(prompts) * $0 / profileTotal).rounded()) }

        func split(_ total: Int64, _ parts: [(String, Double)]) -> [YouCount] {
            parts.map { YouCount(label: $0.0, count: Int64((Double(total) * $0.1).rounded())) }
                .filter { $0.count > 0 }
        }
        let appSince = Date(timeIntervalSince1970: TimeInterval(nowMs - 40 * day) / 1000)
        let appScale = Double(count) / 30 * scale
        return YouSummary(
            range: range,
            since: since,
            until: nowMs,
            offset: offset,
            historySince: nowMs - 420 * day,
            totals: totals,
            previous: previous,
            days: days,
            hours: hours,
            medianWords: 18,
            streak: youStreak(days),
            // History began long before the range, so every day counts.
            daily: YouDaily(days: count, activeMs: activeMs / count, agentMs: agentMs / count),
            devices: split(prompts, [("desktop", 0.52), ("other", 0.22), ("phone_app", 0.14), ("terminal", 0.12)]),
            agents: split(prompts, [("claude", 0.81), ("codex", 0.15), ("pi", 0.04)]),
            models: split(prompts, [("claude-opus-4-5", 0.66), ("claude-sonnet-4-5", 0.15), ("gpt-5.1-codex", 0.15), ("kimi-k2", 0.04)]),
            projects: split(agentMs, [("web-app", 0.48), ("api", 0.24), ("mobile", 0.14), ("docs", 0.09), ("dotfiles", 0.05)]),
            app: YouApp(
                since: appSince.formatted(.iso8601.year().month().day()),
                clicks: Int64(4_100 * appScale),
                keys: Int64(18_000 * appScale),
                shortcuts: Int64(15_600 * appScale),
                pointerMeters: 270 * appScale,
                commands: [
                    YouCommand(name: "NewWorktree", count: Int64(96 * appScale)),
                    YouCommand(name: "ToggleSidebar", count: Int64(71 * appScale)),
                    YouCommand(name: "OpenCommandPalette", count: Int64(54 * appScale)),
                    YouCommand(name: "FocusNextPane", count: Int64(38 * appScale)),
                    YouCommand(name: "ShowChanges", count: Int64(21 * appScale)),
                ].filter { $0.count > 0 }
            ),
            host: host,
            // Filtered, the one machine has every prompt already scaled.
            hosts: shown.map { machine in
                let share = host == nil ? machine.share : 1
                return YouHost(id: machine.id, label: machine.label, prompts: Int64((Double(prompts) * share).rounded()))
            }
        )
    }

    /// The days in a row with a prompt ending today, and the most ever.
    private static func youStreak(_ days: [YouDay]) -> YouStreak {
        var run: Int64 = 0
        var longest: Int64 = 0
        for day in days {
            run = day.prompts > 0 ? run + 1 : 0
            longest = max(longest, run)
        }
        return YouStreak(current: run, longest: longest)
    }

    /// Weekdays full, weekends light, and a day off now and then.
    private static func youDayWeight(_ day: Int64) -> Double {
        // 1970-01-01 was a Thursday; 0 is Sunday.
        let weekday = ((day + 4) % 7 + 7) % 7
        if day % 13 == 5 { return 0 }
        return weekday == 0 || weekday == 6 ? 0.3 : 1
    }

    /// Steady noise in 0..<1 for a day.
    private static func youNoise(_ index: Int64, salt: Int) -> Double {
        let mixed = UInt64(bitPattern: index &* 7919 &+ Int64(salt) &* 104_729)
        return Double(mixed % 97) / 97
    }

    private static func youFloorDiv(_ value: Int64, _ divisor: Int64) -> Int64 {
        let quotient = value / divisor
        return value % divisor < 0 ? quotient - 1 : quotient
    }
}
