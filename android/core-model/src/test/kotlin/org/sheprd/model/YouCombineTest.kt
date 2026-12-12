package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class YouCombineTest {
    private val day = 86_400_000L

    /** A 7-day summary listing [hosts] by prompts, with [perDay] prompts a day; null [hosts] is an older computer. */
    private fun you(
        hosts: List<Pair<String, Long>>?,
        perDay: List<Long> = List(7) { 1L },
        until: Long = 7 * day - 1,
        since: Long = 0L,
        host: String? = null,
        median: Long = 10L,
        streak: YouStreak = YouStreak(),
        app: YouApp = YouApp(),
        historySince: Long? = null,
    ): YouSummary {
        val prompts = perDay.sum()
        return YouSummary(
            range = "7d",
            since = since,
            until = until,
            historySince = historySince,
            totals = YouTotals(prompts = prompts, activeMs = prompts * 60_000L, agentMs = prompts * 120_000L, sessions = 1L, activeDays = perDay.count { it > 0L }.toLong()),
            previous = YouTotals(prompts = 3L, activeDays = 5L),
            days = perDay.mapIndexed { index, count -> YouDay(at = since + index * day, prompts = count, activeMs = count * 60_000L) },
            hours = List(24) { if (it == 9) prompts else 0L },
            medianWords = median,
            streak = streak,
            agents = listOf(YouCount("claude", prompts)),
            app = app,
            host = host,
            hosts = hosts?.map { YouHost(it.first, it.first.uppercase(), it.second) },
        )
    }

    @Test
    fun eachMachineIsOwnedByTheComputerWithTheMostPrompts() {
        val a = you(listOf("a" to 100L, "b" to 10L))
        val b = you(listOf("b" to 50L))
        val owners = YouCombine.owners(listOf("A" to a, "B" to b))
        assertEquals(mapOf("a" to "A", "b" to "B"), owners)
        assertEquals(YouCombine.Part.Hosts(listOf("a")), YouCombine.part("A", a, owners, alone = false))
        assertEquals(YouCombine.Part.Whole, YouCombine.part("B", b, owners, alone = false))
    }

    @Test
    fun aMedianOfSeveralComputersIsMarkedAnEstimate() {
        val both = YouCombine.merge(listOf(you(listOf("a" to 7L), median = 100L), you(listOf("b" to 7L), median = 3L)), emptyList())
        assertEquals(true, both?.medianIsEstimate)
        assertEquals(false, YouCombine.merge(listOf(you(listOf("a" to 7L))), emptyList())?.medianIsEstimate)
    }

    @Test
    fun aMachineUsedOnlyInThePreviousSpanKeepsAnOwner() {
        // "old" has no prompts now; A lists as many earlier prompts as B, so A
        // reads it whole and its previous prompts add to the change once.
        val a = you(listOf("a" to 100L)).let { it.copy(hosts = it.hosts.orEmpty() + YouHost("old", "OLD", 0L, 40L)) }
        val b = you(listOf("b" to 50L)).let {
            it.copy(hosts = it.hosts.orEmpty() + YouHost("old", "OLD", 0L, 40L) + YouHost("a", "A", 0L, 90L))
        }
        val owners = YouCombine.owners(listOf("A" to a, "B" to b))
        assertEquals(mapOf("a" to "A", "b" to "B", "old" to "A"), owners)
        assertEquals(YouCombine.Part.Whole, YouCombine.part("A", a, owners, alone = false))
        assertEquals(YouCombine.Part.Hosts(listOf("b")), YouCombine.part("B", b, owners, alone = false))
    }

    @Test
    fun theEarlierComputerOwnsOnATie() {
        val a = you(listOf("a" to 10L))
        val b = you(listOf("a" to 10L))
        assertEquals(mapOf("a" to "A"), YouCombine.owners(listOf("A" to a, "B" to b)))
        assertEquals(YouCombine.Part.Nothing, YouCombine.part("B", b, mapOf("a" to "A"), alone = false))
    }

    @Test
    fun aComputerWithNoPromptsCountsWhole() {
        val empty = you(emptyList(), perDay = List(7) { 0L })
        assertEquals(YouCombine.Part.Whole, YouCombine.part("A", empty, emptyMap(), alone = false))
    }

    @Test
    fun anOlderComputerCountsOnlyWhenAlone() {
        val old = you(hosts = null)
        assertEquals(YouCombine.Part.Whole, YouCombine.plan(listOf("A" to old)).parts.single().second)
        val now = you(listOf("b" to 5L))
        val plan = YouCombine.plan(listOf("A" to old, "B" to now))
        assertEquals(listOf("A" to YouCombine.Part.Unknown, "B" to YouCombine.Part.Whole), plan.parts)
        val combined = YouCombine.combine(plan, mapOf("A" to old, "B" to now)) { _, _ -> null }
        assertEquals(1, combined.counted)
        assertEquals(7L, combined.summary?.totals?.prompts)
    }

    @Test
    fun hostReadsMustEchoTheirHost() {
        val a = you(listOf("a" to 100L, "b" to 10L))
        val b = you(listOf("b" to 50L))
        val plan = YouCombine.plan(listOf("A" to a, "B" to b))
        val wholes = mapOf("A" to a, "B" to b)
        // Unread: A is not counted.
        assertEquals(1, YouCombine.combine(plan, wholes) { _, _ -> null }.counted)
        // An older computer ignored the filter and echoed nothing: not counted.
        val ignored = YouCombine.combine(plan, wholes) { _, _ -> a }
        assertEquals(1, ignored.counted)
        assertEquals(7L, ignored.summary?.totals?.prompts)
        // A read of another host does not count either.
        assertEquals(1, YouCombine.combine(plan, wholes) { _, _ -> you(listOf("a" to 3L), host = "b") }.counted)
        val hostA = you(listOf("a" to 3L), perDay = listOf(0, 0, 0, 0, 0, 1, 2), host = "a")
        val read = YouCombine.combine(plan, wholes) { device, id -> hostA.takeIf { device == "A" && id == "a" } }
        assertEquals(2, read.counted)
        assertEquals(10L, read.summary?.totals?.prompts)
        assertNull(read.summary?.host)
    }

    @Test
    fun summariesOfAnotherWindowAreSkipped() {
        val a = you(listOf("a" to 10L), since = day, until = 8 * day - 1)
        val old = you(listOf("b" to 10L))
        val plan = YouCombine.plan(listOf("A" to a, "B" to old))
        assertEquals(listOf("B"), plan.skipped)
        val combined = YouCombine.combine(plan, mapOf("A" to a, "B" to old)) { _, _ -> null }
        assertEquals(1, combined.counted)
        assertEquals(a.totals, combined.summary?.totals)
    }

    @Test
    fun readsLaterTheSameDayShareTheWindow() {
        val a = you(listOf("a" to 1L), until = 6 * day + 1_000L)
        val b = you(listOf("b" to 1L), until = 6 * day + 9_000L)
        assertEquals(emptyList<String>(), YouCombine.plan(listOf("A" to a, "B" to b)).skipped)
        val otherOffset = b.copy(offset = 3_600_000L, until = 6 * day)
        assertEquals(listOf("B"), YouCombine.plan(listOf("A" to a, "B" to otherOffset)).skipped)
    }

    @Test
    fun mergeSumsTotalsDaysHoursAndLists() {
        val a = you(listOf("a" to 7L), perDay = listOf(1, 0, 0, 1, 1, 1, 0))
        val b = you(listOf("b" to 4L), perDay = listOf(0, 1, 0, 1, 1, 1, 0), until = 7 * day - 1 + 5)
        val merged = YouCombine.merge(listOf(a, b))!!
        assertEquals(8L, merged.totals.prompts)
        assertEquals(2L, merged.totals.sessions)
        // Active days are the merged days with prompts, not the sum.
        assertEquals(5L, merged.totals.activeDays)
        // The previous span sums, its active days capped at the range.
        assertEquals(6L, merged.previous?.prompts)
        assertEquals(7L, merged.previous?.activeDays)
        assertEquals(listOf(1L, 1L, 0L, 2L, 2L, 2L, 0L), merged.days.map { it.prompts })
        assertEquals(8L, merged.hours[9])
        assertEquals(24, merged.hours.size)
        assertEquals(listOf(YouCount("claude", 8L)), merged.agents)
        assertEquals(listOf("a", "b"), merged.hosts?.map { it.id })
        assertEquals(b.until, merged.until)
    }

    @Test
    fun listsMergeByLabelSortedAndCapped() {
        val first = (0 until 20).map { YouCount("x$it", 1L) } + YouCount("shared", 2L)
        val second = (0 until 20).map { YouCount("y$it", 1L) } + YouCount("shared", 3L)
        val merged = YouCombine.mergedCounts(listOf(first, second))
        assertEquals(YouCombine.MAX_SHARES, merged.size)
        assertEquals(YouCount("shared", 5L), merged.first())
        assertEquals("x0", merged[1].label)
    }

    @Test
    fun streaksTakeTheMergedRunsAndTheParts() {
        // Merged: 1 1 1 1 1 1 0 → longest 6, current 6 (today empty, so it ends yesterday).
        val a = you(listOf("a" to 1L), perDay = listOf(1, 0, 1, 0, 1, 0, 0), streak = YouStreak(current = 0, longest = 9))
        val b = you(listOf("b" to 1L), perDay = listOf(0, 1, 0, 1, 0, 1, 0), streak = YouStreak(current = 1, longest = 1))
        val merged = YouCombine.merge(listOf(a, b))!!
        assertEquals(6L, merged.streak.current)
        // A part's longest run may predate the span's days.
        assertEquals(9L, merged.streak.longest)
        assertEquals(2L, YouCombine.currentRun(listOf(YouDay(prompts = 1), YouDay(prompts = 1))))
        assertEquals(0L, YouCombine.currentRun(listOf(YouDay(prompts = 1), YouDay(prompts = 0), YouDay(prompts = 0))))
        assertEquals(3L, YouCombine.longestRun(listOf(YouDay(prompts = 1), YouDay(prompts = 1), YouDay(prompts = 1), YouDay(prompts = 0))))
    }

    @Test
    fun medianIsWeightedByPrompts() {
        val few = you(listOf("a" to 1L), perDay = listOf(1, 0, 0, 0, 0, 0, 0), median = 100L)
        val many = you(listOf("b" to 1L), perDay = List(7) { 3L }, median = 12L)
        val none = you(listOf("c" to 0L), perDay = List(7) { 0L }, median = 999L)
        assertEquals(12L, YouCombine.weightedMedian(listOf(few, many, none)))
        // Even weights: the upper middle, as the computer picks it.
        val low = you(listOf("a" to 1L), perDay = listOf(1, 0, 0, 0, 0, 0, 0), median = 5L)
        val high = you(listOf("b" to 1L), perDay = listOf(1, 0, 0, 0, 0, 0, 0), median = 9L)
        assertEquals(9L, YouCombine.weightedMedian(listOf(low, high)))
        assertEquals(0L, YouCombine.weightedMedian(listOf(none)))
    }

    @Test
    fun dailyCountsFromTheEarliestHistory() {
        val a = you(listOf("a" to 1L), historySince = 4 * day + 5L)
        val b = you(listOf("b" to 1L), historySince = 2 * day)
        val merged = YouCombine.merge(listOf(a, b))!!
        assertEquals(2 * day, merged.historySince)
        // Days 2 through 6 count: five days.
        assertEquals(5L, merged.daily.days)
        assertEquals(merged.totals.activeMs / 5, merged.daily.activeMs)
        assertEquals(YouDaily(), YouCombine.daily(merged.days, merged.totals, null))
    }

    @Test
    fun appIsSummedOverEveryComputerWhateverItsPart() {
        val appA = YouApp(since = "2026-03-01", clicks = 10, keys = 100, shortcuts = 50, pointerMeters = 1.5, commands = listOf(YouCommand("Split", 3), YouCommand("New", 1)))
        val appB = YouApp(since = "2026-01-15", clicks = 5, keys = 20, shortcuts = 10, pointerMeters = 0.5, commands = listOf(YouCommand("New", 4)))
        // B's only machine is owned by A, so B adds no prompts, but its own app use still counts.
        val a = you(listOf("a" to 10L), app = appA)
        val b = you(listOf("a" to 2L), app = appB)
        val plan = YouCombine.plan(listOf("A" to a, "B" to b))
        assertEquals(YouCombine.Part.Nothing, plan.parts[1].second)
        val combined = YouCombine.combine(plan, mapOf("A" to a, "B" to b)) { _, _ -> null }
        assertEquals(2, combined.counted)
        val app = combined.summary!!.app
        assertEquals("2026-01-15", app.since)
        assertEquals(15L, app.clicks)
        assertEquals(120L, app.keys)
        assertEquals(60L, app.shortcuts)
        assertEquals(2.0, app.pointerMeters, 0.0)
        assertEquals(listOf(YouCommand("New", 5), YouCommand("Split", 3)), app.commands)
        assertEquals(7L, combined.summary!!.totals.prompts)
    }

    @Test
    fun noComputersCombineToNothing() {
        val plan = YouCombine.plan(emptyList())
        assertEquals(YouCombine.Combined(null, 0), YouCombine.combine(plan, emptyMap()) { _, _ -> null })
    }

    @Test
    fun demoComputersAddUp() {
        val now = 1_800_000_000_000L
        val studio = DemoYouSummary.forDevice(DemoData.studio.device, YouRange.MONTH, nowMs = now)!!
        val laptop = DemoYouSummary.forDevice(DemoData.laptop.device, YouRange.MONTH, nowMs = now)!!
        val wholes = listOf(DemoData.studio.device to studio, DemoData.laptop.device to laptop)
        val plan = YouCombine.plan(wholes)
        assertEquals(listOf(YouCombine.Part.Whole, YouCombine.Part.Whole), plan.parts.map { it.second })
        val combined = YouCombine.combine(plan, wholes.toMap()) { _, _ -> null }
        assertEquals(2, combined.counted)
        assertEquals(studio.totals.prompts + laptop.totals.prompts, combined.summary?.totals?.prompts)
    }
}
