package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.ZoneOffset

class YouSummaryTest {
    /** A trimmed copy of a real 7-day `/api/v2/usage/you` answer, with generic project names. */
    private val wire = """
        {"range":"7d","since":1796284800000,"until":1796870384660,"history_since":1784310367509,
         "totals":{"prompts":810,"phone_prompts":156,"image_prompts":0,"words":50650,"active_ms":155268126,
           "agent_ms":469262371,"sessions":185,"active_days":7,"worktrees":145},
         "previous":{"prompts":919,"phone_prompts":177,"image_prompts":0,"words":36616,"active_ms":158377447,
           "agent_ms":517646820,"sessions":248,"active_days":7,"worktrees":140},
         "days":[{"at":1796284800000,"prompts":133,"active_ms":25293229,"agent_ms":93827290},
                 {"at":1796371200000,"prompts":245,"active_ms":37871541,"agent_ms":168284990},
                 {"at":1796457600000,"prompts":169,"active_ms":35732085,"agent_ms":81216654},
                 {"at":1796544000000,"prompts":75,"active_ms":16655741,"agent_ms":38375763},
                 {"at":1796630400000,"prompts":5,"active_ms":2833004,"agent_ms":174423},
                 {"at":1796716800000,"prompts":75,"active_ms":19496470,"agent_ms":46952557},
                 {"at":1796803200000,"prompts":108,"active_ms":17386056,"agent_ms":40430694}],
         "hours":[54,38,10,3,1,0,0,0,81,120,49,34,40,35,13,28,59,52,38,45,36,24,29,21],
         "median_words":18,"streak":{"current":7,"longest":7},
         "devices":[{"label":"desktop","count":449},{"label":"phone_app","count":156},{"label":"other","count":105},{"label":"terminal","count":100}],
         "agents":[{"label":"claude","count":778},{"label":"codex","count":31},{"label":"pi","count":1}],
         "models":[{"label":"claude-opus-5-5","count":772},{"label":"gpt-6.2-astra","count":31}],
         "projects":[{"label":"web-app","count":350428847},{"label":"api","count":107549749}],
         "app":{"since":null,"clicks":0,"keys":0,"shortcuts":0,"pointer_meters":0.0,"commands":[]},
         "future_field":{"nested":true}}
    """.trimIndent()

    @Test
    fun decodesSample() {
        val you = SheprdJson.decodeFromString<YouSummary>(wire)
        assertEquals("7d", you.range)
        assertEquals(1_784_310_367_509L, you.historySince)
        assertEquals(810L, you.totals.prompts)
        assertEquals(156L, you.totals.phonePrompts)
        assertEquals(145L, you.totals.worktrees)
        assertEquals(919L, you.previous!!.prompts)
        assertEquals(7, you.days.size)
        assertEquals(245L, you.days[1].prompts)
        assertEquals(24, you.hourCounts.size)
        assertEquals(18L, you.medianWords)
        assertEquals(7L, you.streak.longest)
        assertEquals("phone_app", you.devices[1].label)
        assertEquals("web-app", you.projects[0].label)
        assertNull(you.app.since)
        assertNull(you.app.shortcutPercent)
        assertTrue(you.app.commands.isEmpty())
        assertFalse(you.isEmpty)
        // Older computers send no `daily`.
        assertEquals(YouDaily(), you.daily)
    }

    @Test
    fun decodesDailyAverages() {
        val you = SheprdJson.decodeFromString<YouSummary>(
            """{"range":"365d","daily":{"days":212,"active_ms":6840000,"agent_ms":15048000}}""",
        )
        assertEquals(YouDaily(days = 212, activeMs = 6_840_000, agentMs = 15_048_000), you.daily)
        assertEquals("1.9 h", YouFormat.perDay(you.daily.activeMs))
    }

    @Test
    fun formatsPerDay() {
        assertEquals("0 min", YouFormat.perDay(-5))
        assertEquals("1 min", YouFormat.perDay(119_999))
        assertEquals("59 min", YouFormat.perDay(3_599_999))
        assertEquals("1.0 h", YouFormat.perDay(3_600_000))
        assertEquals("3.4 h", YouFormat.perDay(12_240_000))
        // Exact ties round to even, like the computer's `{:.1}`.
        assertEquals("1.2 h", YouFormat.perDay(4_500_000))
        assertEquals("1.4 h", YouFormat.perDay(5_220_000))
        assertEquals("12.0 h", YouFormat.perDay(43_200_000))
    }

    @Test
    fun namesCardDesigns() {
        assertEquals(listOf("classic", "receipt", "story", "grid"), YouCardDesign.entries.map { it.wire })
        assertEquals(YouCardDesign.CLASSIC, YouCardDesign.DEFAULT)
        assertEquals(YouCardDesign.STORY, YouCardDesign.of("story"))
        // Computers from before the designs name none and draw Classic.
        assertEquals(YouCardDesign.CLASSIC, YouCardDesign.drawn(null))
        assertEquals(YouCardDesign.RECEIPT, YouCardDesign.drawn("receipt"))
        assertEquals(YouCardDesign.CLASSIC, YouCardDesign.drawn("poster"))
        assertNull(YouCardDesign.of("poster"))
        assertNull(YouCardDesign.of(null))
        assertTrue(YouCardDesign.STORY.aspectRatio < 1f)
        assertTrue(YouCardDesign.GRID.aspectRatio > 1f)
    }

    @Test
    fun derivesLeverageChangesAndNightShare() {
        val you = SheprdJson.decodeFromString<YouSummary>(wire)
        assertEquals("3.0×", YouFormat.leverage(you.leverage))
        assertEquals("▼ 12% vs previous 7d", you.change { it.prompts }!!.describe(YouRange.WEEK.label))
        assertEquals("▲ 3.6% vs previous 7d", you.change { it.worktrees }!!.describe(YouRange.WEEK.label))
        assertNull(you.change { it.imagePrompts })
        assertNull(you.copy(previous = null).change { it.prompts })
        // 22–4 h: 29 + 21 + 54 + 38 + 10 + 3 + 1 = 156 of 810.
        assertEquals(156.0 * 100.0 / 810.0, you.nightPercent!!, 0.0001)
        assertNull(YouSummary().nightPercent)
    }

    @Test
    fun groupsDaysIntoMondayWeeks() {
        val you = SheprdJson.decodeFromString<YouSummary>(wire)
        val weeks = you.weeks()
        // 1796284800000 is Thursday 2026-12-03 UTC; seven days span two Monday-first weeks.
        assertEquals(2, weeks.size)
        assertTrue(weeks.all { it.size == 7 })
        assertNull(weeks[0][0])
        assertEquals(you.days[0], weeks[0][3])
        assertEquals(you.days[4], weeks[1][0])
        assertNull(weeks[1][3])
        assertTrue(YouSummary().weeks().isEmpty())
    }

    @Test
    fun placesDaysUnderTheQueryOffset() {
        val minus4h = -4L * 3_600_000L
        val jan15 = YouDay(at = java.time.Instant.parse("2026-01-15T04:00:00Z").toEpochMilli(), prompts = 3)
        val you = SheprdJson.decodeFromString<YouSummary>(
            """{"offset":$minus4h,"days":[{"at":${jan15.at},"prompts":3}]}""",
        )
        assertEquals(java.time.LocalDate.of(2026, 1, 15), you.dateOf(jan15.at))
        assertEquals("Jan 15", YouFormat.day(jan15.at, you.zone))
        val weeks = you.weeks()
        assertEquals(1, weeks.size)
        assertEquals(jan15, weeks[0][3]) // Monday first: Thursday is row 3.

        // US clocks spring forward on 2026-03-08. Days counted at -4 h still land on two dates,
        // where the phone's zone (still -5 h on Mar 7) would have pulled the first into Mar 6.
        val mar7 = YouDay(at = java.time.Instant.parse("2026-03-07T04:00:00Z").toEpochMilli(), prompts = 1)
        val mar8 = YouDay(at = java.time.Instant.parse("2026-03-08T04:00:00Z").toEpochMilli(), prompts = 2)
        val dst = YouSummary(offset = minus4h, days = listOf(mar7, mar8))
        assertEquals(java.time.LocalDate.of(2026, 3, 7), dst.dateOf(mar7.at))
        assertEquals(java.time.LocalDate.of(2026, 3, 8), dst.dateOf(mar8.at))
        val placed = dst.weeks().flatten().filterNotNull()
        assertEquals(listOf(mar7, mar8), placed)
        assertEquals(ZoneOffset.UTC, YouSummary().zone)
    }

    @Test
    fun formatsDurationsAndLeverage() {
        assertEquals("0 min", YouFormat.duration(0L))
        assertEquals("42 min", YouFormat.duration(42 * 60_000L))
        assertEquals("1.0 h", YouFormat.duration(3_599_000L))
        assertEquals("3.4 h", YouFormat.duration(12_240_000L))
        assertEquals("10 h", YouFormat.duration(35_990_000L))
        assertEquals("163 h", YouFormat.duration(163L * 3_600_000L))
        assertEquals("Not enough yet", YouFormat.leverage(null))
        assertEquals("2.4×", YouFormat.leverage(2.4))
        assertEquals("Not enough yet", YouSummary().let { YouFormat.leverage(it.leverage) })
        assertEquals("Not enough yet", YouFormat.leverage(YouSummary(totals = YouTotals(agentMs = 5)).leverage))
    }

    @Test
    fun formatsNamesAndCounts() {
        assertEquals("New Worktree", YouFormat.commandName("NewWorktree"))
        assertEquals("Open Command Palette", YouFormat.commandName("OpenCommandPalette"))
        assertEquals("Open URL", YouFormat.commandName("OpenURL"))
        assertEquals("Copy", YouFormat.commandName("Copy"))
        assertEquals("Sheprd desktop", YouFormat.deviceName("desktop"))
        assertEquals("Sheprd on a phone", YouFormat.deviceName("phone_app"))
        assertEquals("Sheprd terminal", YouFormat.deviceName("terminal"))
        assertEquals("Straight in the agent", YouFormat.deviceName("other"))
        assertEquals("watch", YouFormat.deviceName("watch"))
        assertEquals("840 m", YouFormat.distance(840.2))
        assertEquals("3.2 km", YouFormat.distance(3_240.0))
        assertEquals("86.8%", YouFormat.share(YouApp(keys = 212_000, shortcuts = 184_016).shortcutPercent))
        assertEquals("—", YouFormat.share(null))
        assertEquals("189,402", YouFormat.count(189_402))
        assertEquals("1 day", YouFormat.days(1))
        assertEquals("41 days", YouFormat.days(41))
        assertEquals(
            "Dec 4 · you 37 min · agents 2.6 h · 245 prompts",
            YouFormat.dayDetail(YouDay(1_796_371_200_000L, 245, 2_220_000L, 9_360_000L), ZoneOffset.UTC),
        )
        assertEquals("Dec 3, 2026", YouFormat.date(1_796_284_800_000L, ZoneOffset.UTC))
    }

    @Test
    fun writesShareText() {
        val hour = 3_600_000L
        val you = YouSummary(
            range = "30d",
            totals = YouTotals(prompts = 2876, activeMs = 164 * hour, agentMs = 387 * hour),
            streak = YouStreak(current = 30, longest = 30),
        )
        assertEquals(
            "My last 30 days with Sheprd: 2,876 prompts, 2.4× leverage (387 agent hours to my 164), a 30-day streak. https://sheprd.org",
            YouFormat.shareText(you, YouRange.MONTH),
        )
        val quiet = YouSummary(totals = YouTotals(prompts = 3, activeMs = 20 * 60_000L), streak = YouStreak(current = 1))
        assertEquals("My week with Sheprd: 3 prompts. https://sheprd.org", YouFormat.shareText(quiet, YouRange.WEEK))
        assertEquals(
            "My year with Sheprd: 1,200 prompts, 0.5× leverage (1 agent hours to my 2), a 2-day streak. https://sheprd.org",
            YouFormat.shareText(
                YouSummary(totals = YouTotals(prompts = 1200, activeMs = 2 * hour, agentMs = hour), streak = YouStreak(current = 2)),
                YouRange.YEAR,
            ),
        )
        val year = YouSummary(
            range = "365d",
            totals = YouTotals(prompts = 4827, activeMs = 276 * hour + hour / 2, agentMs = 595 * hour + hour / 3),
            streak = YouStreak(current = 43, longest = 43),
            daily = YouDaily(days = 140, activeMs = 6_840_000, agentMs = 15_300_000),
        )
        assertEquals(
            "My year with Sheprd: 4,827 prompts, 2.2× leverage (595 agent hours to my 276), 1.9 h a day, a 43-day streak. https://sheprd.org",
            YouFormat.shareText(year, YouRange.YEAR),
        )
        // Under a minute a day, or without history, the average is left out.
        assertEquals(
            "My week with Sheprd: 3 prompts, 1 min a day. https://sheprd.org",
            YouFormat.shareText(quiet.copy(daily = YouDaily(days = 20, activeMs = 60_000)), YouRange.WEEK),
        )
        assertEquals(
            "My week with Sheprd: 3 prompts. https://sheprd.org",
            YouFormat.shareText(quiet.copy(daily = YouDaily(days = 20, activeMs = 59_999)), YouRange.WEEK),
        )
        assertEquals(
            "My week with Sheprd: 3 prompts. https://sheprd.org",
            YouFormat.shareText(quiet.copy(daily = YouDaily(days = 0, activeMs = 600_000)), YouRange.WEEK),
        )
        assertEquals(1L, YouFormat.wholeHours(1L))
        assertEquals(0L, YouFormat.wholeHours(0L))
        assertEquals(2L, YouFormat.wholeHours(2 * hour + hour / 2))
    }

    @Test
    fun decodesEmptySummary() {
        val you = SheprdJson.decodeFromString<YouSummary>("{}")
        assertTrue(you.isEmpty)
        assertEquals(YouRange.DEFAULT.wire, you.range)
        assertNull(you.previous)
        assertNull(you.historySince)
        assertEquals(List(24) { 0L }, you.hourCounts)
        assertNull(you.leverage)
        assertTrue(you.weeks().isEmpty())
        assertEquals(YouRange.YEAR, YouRange.of("365d"))
        assertTrue(YouRange.QUARTER.showsHeatmap)
        assertFalse(YouRange.MONTH.showsHeatmap)
    }

    @Test
    fun demoDataIsDeterministicAndConsistent() {
        val nowMs = 1_796_870_384_660L
        val first = DemoYouSummary.forDevice(DemoData.studio.device, YouRange.YEAR, nowMs, ZoneOffset.UTC)!!
        assertEquals(first, DemoYouSummary.forDevice(DemoData.studio.device, YouRange.YEAR, nowMs, ZoneOffset.UTC))
        assertEquals(365, first.days.size)
        assertFalse(first.isEmpty)
        assertEquals(first.days.sumOf { it.prompts }, first.totals.prompts)
        assertNotNull(first.leverage)
        assertNotNull(first.change { it.prompts })
        assertNotNull(first.app.since)
        assertEquals(24, first.hours.size)
        assertTrue(first.streak.current >= 7)
        assertTrue(first.daily.days > 0L && first.daily.activeMs >= 60_000L)
        val laptop = DemoYouSummary.forDevice(DemoData.laptop.device, YouRange.WEEK, nowMs, ZoneOffset.UTC)!!
        assertEquals(7, laptop.days.size)
        assertNull(laptop.app.since)
        assertNull(DemoYouSummary.forDevice("elsewhere", YouRange.MONTH, nowMs))
    }
}
