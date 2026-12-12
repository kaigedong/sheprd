package org.sheprd.model

/**
 * Adds up several computers' You summaries into one, counting each machine
 * once. Computers sync traces with each other, so one machine's prompts can
 * appear in several computers' summaries; each machine is taken from the
 * computer that lists the most prompts for it, and a computer that also lists
 * machines owned elsewhere is read again for only its own machines, one
 * host-filtered read each. Mirrors [UsageCombine] and iOS `YouCombine`.
 *
 * What the desktop app counted inside itself (clicks, keys, commands) is each
 * computer's own and never synced, so it is summed over every computer.
 */
object YouCombine {
    private const val DAY_MS = 86_400_000L

    /** The most rows a list keeps, as the computer caps them. */
    const val MAX_SHARES = 24

    /** The most commands the app list keeps, as the computer caps them. */
    const val TOP_COMMANDS = 10

    /** What one computer adds to the combined summary. */
    sealed interface Part {
        /** Its whole summary: every machine in it is its own to count. */
        data object Whole : Part

        /** Only these machines, each read on its own with a host filter. */
        data class Hosts(val hosts: List<String>) : Part

        /** Nothing: every machine in it is counted from another computer. */
        data object Nothing : Part

        /** A computer older than the machine list, beside others: it can't be counted once, so it is left out. */
        data object Unknown : Part
    }

    /** What to add up: each computer's part, and the computers left out because their summary covers another window. */
    data class Plan(val parts: List<Pair<String, Part>>, val skipped: List<String>)

    /** The combined summary and how many computers have every needed read in it. */
    data class Combined(val summary: YouSummary?, val counted: Int)

    /**
     * Each machine's host id and the computer that counts it: the one listing
     * the most prompts for it, then the most in the span before, the earlier
     * one on a tie. One owner counts a machine for both spans, so one used
     * only in the span before still adds to the change. Computers without a
     * machine list own nothing here.
     */
    fun owners(summaries: List<Pair<String, YouSummary>>): Map<String, String> {
        val best = HashMap<String, Triple<String, Long, Long>>()
        for ((device, summary) in summaries) {
            for (host in summary.hosts.orEmpty()) {
                val current = best[host.id]
                if (current != null &&
                    (current.second > host.prompts || (current.second == host.prompts && current.third >= host.previousPrompts))
                ) {
                    continue
                }
                best[host.id] = Triple(device, host.prompts, host.previousPrompts)
            }
        }
        return best.mapValues { it.value.first }
    }

    /**
     * What [device]'s whole [summary] adds, given [owners]. A computer without
     * a machine list counts whole only when it is [alone], owning everything.
     */
    fun part(device: String, summary: YouSummary, owners: Map<String, String>, alone: Boolean): Part {
        val hosts = summary.hosts ?: return if (alone) Part.Whole else Part.Unknown
        val ids = hosts.map { it.id }.distinct()
        val owned = ids.filter { owners[it] == device }
        return when {
            owned.size == ids.size -> Part.Whole
            owned.isEmpty() -> Part.Nothing
            else -> Part.Hosts(owned)
        }
    }

    /** What to add up from each computer's whole summary: those covering the latest window, each with its part. */
    fun plan(wholes: List<Pair<String, YouSummary>>): Plan {
        val latest = wholes.maxByOrNull { it.second.until }?.second ?: return Plan(emptyList(), emptyList())
        val (fits, skipped) = wholes.partition { sameWindow(it.second, latest) }
        val owners = owners(fits)
        val alone = fits.size == 1
        return Plan(fits.map { (device, summary) -> device to part(device, summary, owners, alone) }, skipped.map { it.first })
    }

    /**
     * Adds up what [plan] asks for: whole summaries from [wholes], and each
     * machine read on its own from [host], null while unread. A machine read
     * that does not echo its host came from a computer that ignored the filter
     * and is not counted.
     */
    fun combine(plan: Plan, wholes: Map<String, YouSummary>, host: (device: String, host: String) -> YouSummary?): Combined {
        val parts = mutableListOf<YouSummary>()
        var counted = 0
        for ((device, part) in plan.parts) {
            val whole = wholes[device] ?: continue
            when (part) {
                Part.Whole -> {
                    parts += whole
                    counted++
                }
                is Part.Hosts -> {
                    val fits = part.hosts.mapNotNull { id -> host(device, id)?.takeIf { it.host == id && sameWindow(it, whole) } }
                    parts += fits
                    if (fits.size == part.hosts.size) counted++
                }
                Part.Nothing -> counted++
                Part.Unknown -> Unit
            }
        }
        val apps = plan.parts.mapNotNull { wholes[it.first]?.app }
        return Combined(merge(parts, apps), counted)
    }

    /**
     * The sum of [summaries], which must cover the same window and not share
     * machines, with [apps] summed over every computer; null for none.
     */
    fun merge(summaries: List<YouSummary>, apps: List<YouApp> = summaries.map { it.app }): YouSummary? {
        val latest = summaries.maxByOrNull { it.until } ?: return null
        val app = mergedApp(apps)
        if (summaries.size == 1) return latest.copy(app = app)
        val days = summedDays(summaries.map { it.days })
        val rangeDays = YouRange.of(latest.range)?.days?.toLong() ?: days.size.toLong()
        val totals = summaries.map { it.totals }.reduce(::add).copy(activeDays = days.count { it.prompts > 0L }.toLong())
        val previous = summaries.mapNotNull { it.previous }.takeIf { it.isNotEmpty() }?.reduce(::add)
            ?.let { it.copy(activeDays = minOf(it.activeDays, rangeDays)) }
        val historySince = summaries.mapNotNull { it.historySince }.minOrNull()
        val longest = maxOf(longestRun(days), summaries.maxOf { it.streak.longest })
        val current = maxOf(currentRun(days), summaries.maxOf { it.streak.current })
        return YouSummary(
            range = latest.range,
            since = latest.since,
            until = latest.until,
            historySince = historySince,
            offset = latest.offset,
            totals = totals,
            previous = previous,
            days = days,
            hours = List(24) { hour -> summaries.sumOf { it.hours.getOrNull(hour) ?: 0L } },
            medianWords = weightedMedian(summaries),
            streak = YouStreak(current = current, longest = longest),
            daily = daily(days, totals, historySince),
            devices = mergedCounts(summaries.map { it.devices }),
            agents = mergedCounts(summaries.map { it.agents }),
            models = mergedCounts(summaries.map { it.models }),
            projects = mergedCounts(summaries.map { it.projects }),
            app = app,
            host = null,
            hosts = summaries.mapNotNull { it.hosts }.takeIf { it.isNotEmpty() }?.let(::mergedHosts),
            medianIsEstimate = summaries.count { it.totals.prompts > 0L } > 1,
        )
    }

    /** Whether two summaries cover the same span: range, first day, last day, and offset. */
    internal fun sameWindow(a: YouSummary, b: YouSummary): Boolean =
        a.range == b.range && a.since == b.since && a.offset == b.offset && untilDay(a) == untilDay(b)

    private fun untilDay(summary: YouSummary): Long = Math.floorDiv(summary.until + summary.offset, DAY_MS)

    private fun add(a: YouTotals, b: YouTotals) = YouTotals(
        prompts = a.prompts + b.prompts,
        phonePrompts = a.phonePrompts + b.phonePrompts,
        imagePrompts = a.imagePrompts + b.imagePrompts,
        words = a.words + b.words,
        activeMs = a.activeMs + b.activeMs,
        agentMs = a.agentMs + b.agentMs,
        sessions = a.sessions + b.sessions,
        activeDays = a.activeDays + b.activeDays,
        worktrees = a.worktrees + b.worktrees,
    )

    /** Days summed by index, each keeping the first part's midnight. */
    private fun summedDays(all: List<List<YouDay>>): List<YouDay> {
        val size = all.maxOfOrNull { it.size } ?: 0
        return List(size) { index ->
            val same = all.mapNotNull { it.getOrNull(index) }
            YouDay(
                at = same.first().at,
                prompts = same.sumOf { it.prompts },
                activeMs = same.sumOf { it.activeMs },
                agentMs = same.sumOf { it.agentMs },
            )
        }
    }

    /** The longest run of days with a prompt. */
    internal fun longestRun(days: List<YouDay>): Long {
        var longest = 0L
        var run = 0L
        for (day in days) {
            run = if (day.prompts > 0L) run + 1 else 0L
            longest = maxOf(longest, run)
        }
        return longest
    }

    /** Days in a row with a prompt ending today, or yesterday while today has none yet. */
    internal fun currentRun(days: List<YouDay>): Long {
        val recent = if (days.lastOrNull()?.prompts == 0L) days.dropLast(1) else days
        return recent.takeLastWhile { it.prompts > 0L }.size.toLong()
    }

    /** The parts' medians weighted by their prompts: the median a prompt falls on. */
    internal fun weightedMedian(summaries: List<YouSummary>): Long {
        val weighted = summaries.filter { it.totals.prompts > 0L }.sortedBy { it.medianWords }
        val total = weighted.sumOf { it.totals.prompts }
        if (total <= 0L) return 0L
        var seen = 0L
        for (part in weighted) {
            seen += part.totals.prompts
            // The upper middle, as the computer takes `words[len / 2]`.
            if (seen > total / 2) return part.medianWords
        }
        return weighted.last().medianWords
    }

    /** Averages per day since history began, as the computer's `Daily::of` takes them. */
    internal fun daily(days: List<YouDay>, totals: YouTotals, historySince: Long?): YouDaily {
        val first = historySince ?: return YouDaily()
        val start = days.indexOfFirst { it.at + DAY_MS > first }.let { if (it < 0) days.size else it }
        val count = (days.size - start).toLong()
        if (count <= 0L) return YouDaily()
        return YouDaily(days = count, activeMs = totals.activeMs / count, agentMs = totals.agentMs / count)
    }

    /** Rows summed by label, most first, then by label; capped as the computer caps them. */
    internal fun mergedCounts(all: List<List<YouCount>>): List<YouCount> {
        val merged = LinkedHashMap<String, Long>()
        for (row in all.flatten()) merged[row.label] = (merged[row.label] ?: 0L) + row.count
        return merged.map { (label, count) -> YouCount(label, count) }
            .sortedWith(compareByDescending<YouCount> { it.count }.thenBy { it.label })
            .take(MAX_SHARES)
    }

    /** Every machine once, its prompts summed, most first. */
    private fun mergedHosts(all: List<List<YouHost>>): List<YouHost> {
        val merged = LinkedHashMap<String, YouHost>()
        for (host in all.flatten()) {
            val existing = merged[host.id]
            // Every computer, and every machine's own read, lists the same machine with its full
            // counts, so the largest is its count, not the sum.
            merged[host.id] = existing?.copy(
                prompts = maxOf(existing.prompts, host.prompts),
                previousPrompts = maxOf(existing.previousPrompts, host.previousPrompts),
                label = existing.label.ifEmpty { host.label },
            ) ?: host
        }
        return merged.values.sortedWith(compareByDescending<YouHost> { it.prompts }.thenBy { it.id })
    }

    /** Every computer's own app counts: the earliest start, counts summed, commands merged by name. */
    internal fun mergedApp(apps: List<YouApp>): YouApp {
        if (apps.size == 1) return apps.first()
        val commands = LinkedHashMap<String, Long>()
        for (command in apps.flatMap { it.commands }) commands[command.name] = (commands[command.name] ?: 0L) + command.count
        return YouApp(
            since = apps.mapNotNull { it.since }.minOrNull(),
            clicks = apps.sumOf { it.clicks },
            keys = apps.sumOf { it.keys },
            shortcuts = apps.sumOf { it.shortcuts },
            pointerMeters = apps.sumOf { it.pointerMeters },
            commands = commands.map { (name, count) -> YouCommand(name, count) }
                .sortedWith(compareByDescending<YouCommand> { it.count }.thenBy { it.name })
                .take(TOP_COMMANDS),
        )
    }
}
