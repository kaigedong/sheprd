import Foundation

/// Adds up several computers' You summaries into one, counting each
/// machine once, as `UsageCombine` does for token usage. Computers sync
/// traces with each other, so one machine's prompts can appear in several
/// computers' summaries; each machine is taken from the computer that
/// lists the most prompts for it, and a computer that also lists machines
/// owned elsewhere is read again for only its own machines, one
/// host-filtered read each. What the desktop app counted itself is only
/// ever each computer's own, so it is added up from every computer.
/// Mirrored on Android by `org.sheprd.model.YouCombine`.
public enum YouCombine {
    /// What one computer adds to the combined summary.
    public enum Part: Equatable, Sendable {
        /// Its whole summary: every machine in it is its own to count.
        case whole
        /// Only these machines, each read on its own with a host filter.
        case hosts([String])
        /// No prompts: every machine in it is counted from another
        /// computer, or it has none. Its app counts still add up.
        case none
        /// Left out: it predates the machine list, so which of its prompts
        /// are its own is unknown, and other computers have prompts too.
        case uncounted
    }

    /// What to add up: each computer's part, and the computers left out
    /// because their summary covers another window.
    public struct Plan: Sendable {
        public var parts: [(device: String, part: Part)]
        public var skipped: [String]
    }

    /// The combined summary and how many computers it counts.
    public struct Combined: Equatable, Sendable {
        public var summary: YouSummary?
        /// Computers whose every needed read is in the sum.
        public var counted: Int
    }

    /// The most entries a merged list keeps.
    public static let maxShares = 24

    private static let day: Int64 = 86_400_000

    /// Each machine's host id and the device that counts it: the one
    /// listing the most prompts for it, then the most in the span before,
    /// the earlier one on a tie. One owner counts a machine for both spans,
    /// so one used only in the span before still adds to the change. A
    /// computer without the machine list owns nothing here.
    public static func owners(_ summaries: [(device: String, summary: YouSummary)]) -> [String: String] {
        var best: [String: (device: String, prompts: Int64, previous: Int64)] = [:]
        for (device, summary) in summaries {
            for host in summary.hosts ?? [] {
                if let current = best[host.id],
                   (current.prompts, current.previous) >= (host.prompts, host.previousPrompts) { continue }
                best[host.id] = (device, host.prompts, host.previousPrompts)
            }
        }
        return best.mapValues(\.device)
    }

    /// What `device`'s whole `summary` adds, given `owners` and every
    /// computer's whole summary in the plan.
    public static func part(
        of device: String,
        summary: YouSummary,
        owners: [String: String],
        all: [(device: String, summary: YouSummary)]
    ) -> Part {
        guard let hosts = summary.hosts else {
            // An older computer: whole only when nobody else has prompts.
            if !hasPrompts(summary) { return .none }
            let alone = all.allSatisfy { $0.device == device || !hasPrompts($0.summary) }
            return alone ? .whole : .uncounted
        }
        let ids = hosts.map(\.id)
        let owned = ids.filter { owners[$0] == device }
        if owned.count == ids.count { return .whole }
        return owned.isEmpty ? .none : .hosts(owned)
    }

    /// Whether `summary` has prompts in its span or the one before.
    private static func hasPrompts(_ summary: YouSummary) -> Bool {
        summary.totals.prompts > 0 || summary.previous.prompts > 0
    }

    /// What to add up from each computer's whole summary: those covering
    /// the latest window, each with its part.
    public static func plan(_ wholes: [(device: String, summary: YouSummary)]) -> Plan {
        guard let latest = wholes.max(by: { $0.summary.until < $1.summary.until })?.summary else {
            return Plan(parts: [], skipped: [])
        }
        let fits = wholes.filter { sameWindow($0.summary, latest) }
        let owners = owners(fits)
        return Plan(
            parts: fits.map { ($0.device, part(of: $0.device, summary: $0.summary, owners: owners, all: fits)) },
            skipped: wholes.filter { !sameWindow($0.summary, latest) }.map(\.device)
        )
    }

    /// Adds up what `plan` asks for: whole summaries from `wholes`, and each
    /// machine read on its own from `host`, which answers nil while unread.
    /// A host read that does not echo the machine asked for came from a
    /// computer that ignores the filter, so it is not counted.
    public static func combine(
        _ plan: Plan,
        wholes: [String: YouSummary],
        host: (_ device: String, _ host: String) -> YouSummary?
    ) -> Combined {
        var parts: [YouSummary] = []
        var apps: [YouApp] = []
        var counted = 0
        for (device, part) in plan.parts {
            guard let whole = wholes[device] else { continue }
            apps.append(whole.app)
            switch part {
            case .whole:
                parts.append(whole)
                counted += 1
            case .hosts(let ids):
                let read = ids.compactMap { id in
                    host(device, id).flatMap { $0.host == id && sameWindow($0, whole) ? $0 : nil }
                }
                parts += read
                if read.count == ids.count { counted += 1 }
            case .none:
                counted += 1
            case .uncounted:
                break
            }
        }
        return Combined(summary: merge(parts, apps: apps), counted: counted)
    }

    /// The sum of `summaries`, which must cover the same window and not
    /// share machines, with `apps` as the app's counts; nil for none.
    public static func merge(_ summaries: [YouSummary], apps: [YouApp]) -> YouSummary? {
        guard let latest = summaries.max(by: { $0.until < $1.until }) else { return nil }
        var days = latest.days.map { YouDay(at: $0.at) }
        var hours = Array(repeating: Int64(0), count: 24)
        var totals = YouTotals()
        var previous = YouTotals()
        for summary in summaries {
            for (index, day) in summary.days.enumerated() where index < days.count {
                days[index].prompts += day.prompts
                days[index].activeMs += day.activeMs
                days[index].agentMs += day.agentMs
            }
            for (index, count) in summary.hours.enumerated() where index < 24 {
                hours[index] += count
            }
            totals.add(summary.totals)
            previous.add(summary.previous)
        }
        totals.activeDays = Int64(days.filter { $0.prompts > 0 }.count)
        previous.activeDays = min(previous.activeDays, rangeDays(latest.range))
        let historySince = summaries.compactMap(\.historySince).min()
        let run = streak(days)
        let hostLists = summaries.compactMap(\.hosts)
        var merged = YouSummary(
            range: latest.range,
            since: latest.since,
            until: latest.until,
            offset: latest.offset,
            historySince: historySince,
            totals: totals,
            previous: previous,
            days: days,
            hours: hours,
            medianWords: weightedMedian(summaries.map { ($0.medianWords, $0.totals.prompts) }),
            streak: YouStreak(
                current: max(run.current, summaries.map(\.streak.current).max() ?? 0),
                longest: max(run.longest, summaries.map(\.streak.longest).max() ?? 0)
            ),
            daily: daily(days: days, historySince: historySince, totals: totals),
            devices: mergedCounts(summaries.map(\.devices)),
            agents: mergedCounts(summaries.map(\.agents)),
            models: mergedCounts(summaries.map(\.models)),
            projects: mergedCounts(summaries.map(\.projects)),
            app: mergedApp(apps),
            hosts: hostLists.isEmpty ? nil : mergedHosts(hostLists)
        )
        merged.medianIsEstimate = summaries.filter { $0.totals.prompts > 0 }.count > 1
        return merged
    }

    /// Whether two summaries cover the same days: same range, first day,
    /// offset, and last day.
    static func sameWindow(_ a: YouSummary, _ b: YouSummary) -> Bool {
        a.range == b.range && a.since == b.since && a.offset == b.offset
            && floorDiv(a.until + a.offset, day) == floorDiv(b.until + b.offset, day)
    }

    static func rangeDays(_ range: YouSummary.Range) -> Int64 {
        switch range {
        case .week: 7
        case .month: 30
        case .quarter: 90
        case .year: 365
        }
    }

    /// The median of medians, each weighted by its prompts: the first, in
    /// order, at which half the prompts are reached. 0 with no prompts.
    static func weightedMedian(_ medians: [(median: Int64, prompts: Int64)]) -> Int64 {
        let weighted = medians.filter { $0.prompts > 0 }.sorted { $0.median < $1.median }
        let total = weighted.reduce(Int64(0)) { $0 + $1.prompts }
        var reached: Int64 = 0
        for entry in weighted {
            reached += entry.prompts
            // The upper middle, as the computer takes `words[len / 2]`.
            if reached > total / 2 { return entry.median }
        }
        return 0
    }

    /// The longest run of days with a prompt, and the run ending today, or
    /// yesterday while today has none yet, as the computer counts them.
    static func streak(_ days: [YouDay]) -> YouStreak {
        var run: Int64 = 0
        var longest: Int64 = 0
        for day in days {
            run = day.prompts > 0 ? run + 1 : 0
            longest = max(longest, run)
        }
        var recent = days.reversed()[...]
        if recent.first?.prompts == 0 { recent = recent.dropFirst() }
        let current = Int64(recent.prefix { $0.prompts > 0 }.count)
        return YouStreak(current: current, longest: longest)
    }

    /// Averages per day since history began, as the computer's
    /// `Daily::of` takes them.
    static func daily(days: [YouDay], historySince: Int64?, totals: YouTotals) -> YouDaily {
        guard let first = historySince else { return YouDaily() }
        let start = days.firstIndex { $0.at + day > first } ?? days.count
        let count = Int64(days.count - start)
        guard count > 0 else { return YouDaily() }
        return YouDaily(days: count, activeMs: totals.activeMs / count, agentMs: totals.agentMs / count)
    }

    /// Counts summed by label, most first, then by label.
    static func mergedCounts(_ all: [[YouCount]]) -> [YouCount] {
        var sums: [String: Int64] = [:]
        for counts in all {
            for count in counts { sums[count.label, default: 0] += count.count }
        }
        let sorted = sums.map { YouCount(label: $0.key, count: $0.value) }.sorted { a, b in
            a.count != b.count ? a.count > b.count : a.label < b.label
        }
        return Array(sorted.prefix(maxShares))
    }

    /// Every machine once, most prompts first.
    static func mergedHosts(_ all: [[YouHost]]) -> [YouHost] {
        // Every computer, and every machine's own read, lists the same
        // machine with its full counts, so the largest is its count.
        var byID: [String: YouHost] = [:]
        for hosts in all {
            for host in hosts {
                guard var known = byID[host.id] else {
                    byID[host.id] = host
                    continue
                }
                known.prompts = max(known.prompts, host.prompts)
                known.previousPrompts = max(known.previousPrompts, host.previousPrompts)
                byID[host.id] = known
            }
        }
        return byID.values.sorted { a, b in
            if a.prompts != b.prompts { return a.prompts > b.prompts }
            return a.label != b.label ? a.label < b.label : a.id < b.id
        }
    }

    /// Every computer's own app counts added up, from the earliest day any
    /// started counting.
    static func mergedApp(_ apps: [YouApp]) -> YouApp {
        var merged = YouApp()
        var commands: [String: Int64] = [:]
        for app in apps {
            if let since = app.since, !since.isEmpty, merged.since.map({ since < $0 }) ?? true {
                merged.since = since
            }
            merged.clicks += app.clicks
            merged.keys += app.keys
            merged.shortcuts += app.shortcuts
            merged.pointerMeters += app.pointerMeters
            for command in app.commands { commands[command.name, default: 0] += command.count }
        }
        merged.commands = Array(commands.map { YouCommand(name: $0.key, count: $0.value) }.sorted { a, b in
            a.count != b.count ? a.count > b.count : a.name < b.name
        }.prefix(maxShares))
        return merged
    }

    private static func floorDiv(_ value: Int64, _ divisor: Int64) -> Int64 {
        let quotient = value / divisor
        return value % divisor < 0 ? quotient - 1 : quotient
    }
}

extension YouTotals {
    /// Adds every count of `other` to these totals.
    mutating func add(_ other: YouTotals) {
        prompts += other.prompts
        phonePrompts += other.phonePrompts
        imagePrompts += other.imagePrompts
        words += other.words
        activeMs += other.activeMs
        agentMs += other.agentMs
        sessions += other.sessions
        activeDays += other.activeDays
        worktrees += other.worktrees
    }
}
