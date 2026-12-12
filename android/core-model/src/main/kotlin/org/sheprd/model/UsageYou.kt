package org.sheprd.model

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.Transient
import java.time.DayOfWeek
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneOffset

/**
 * Your own prompting habits on one computer, decoded from
 * `GET /api/v2/usage/you?range=…&tz=…`. Times are Unix milliseconds;
 * durations are milliseconds.
 */
@Serializable
data class YouSummary(
    val range: String = YouRange.DEFAULT.wire,
    val since: Long = 0L,
    val until: Long = 0L,
    @SerialName("history_since") val historySince: Long? = null,
    /**
     * The query's fixed offset from UTC in milliseconds, east positive (the `tz` sent, times 60 000).
     * Every day's `at`, [since], [until], and [historySince] is local time under this offset;
     * older computers omit it (0, UTC).
     */
    val offset: Long = 0L,
    val totals: YouTotals = YouTotals(),
    val previous: YouTotals? = null,
    val days: List<YouDay> = emptyList(),
    val hours: List<Long> = emptyList(),
    @SerialName("median_words") val medianWords: Long = 0L,
    val streak: YouStreak = YouStreak(),
    /** Averages per day since your history began; older computers omit it (all zero). */
    val daily: YouDaily = YouDaily(),
    val devices: List<YouCount> = emptyList(),
    val agents: List<YouCount> = emptyList(),
    val models: List<YouCount> = emptyList(),
    val projects: List<YouCount> = emptyList(),
    val app: YouApp = YouApp(),
    /** The machine this summary was filtered to (`host=`), echoed; older computers ignore the filter and send none. */
    val host: String? = null,
    /**
     * Every machine with prompts in the span, most first, uncapped; null from a computer
     * older than the list, which can't say which machines its summary holds.
     */
    val hosts: List<YouHost>? = null,
    /**
     * Whether [medianWords] is estimated from several computers' medians, as a sum of computers
     * can't know the median of all their prompts. The phone's own; never sent or read.
     */
    @Transient val medianIsEstimate: Boolean = false,
) {
    /** The fixed offset every time in this summary is local to; never the phone's current zone. */
    val zone: ZoneOffset
        get() = ZoneOffset.ofTotalSeconds((offset / 1_000L).coerceIn(-MAX_OFFSET_SECONDS, MAX_OFFSET_SECONDS).toInt())

    /** The calendar date [atMs] falls on under [offset]. */
    fun dateOf(atMs: Long): LocalDate = Instant.ofEpochMilli(atMs).atOffset(zone).toLocalDate()

    val isEmpty: Boolean
        get() = totals.prompts <= 0L && totals.activeMs <= 0L && totals.agentMs <= 0L

    /** Agent hours per hour of yours, or null until both are measured. */
    val leverage: Double?
        get() = if (totals.activeMs > 0L && totals.agentMs > 0L) totals.agentMs.toDouble() / totals.activeMs else null

    /** The change in [field] against [previous], or null when the previous period has none. */
    fun change(field: (YouTotals) -> Long): UsageChange? {
        val then = previous?.let(field) ?: return null
        if (then <= 0L) return null
        return UsageChange((field(totals) - then) * 100.0 / then)
    }

    /** Prompts by local hour, always 24 entries (missing hours count zero). */
    val hourCounts: List<Long>
        get() = List(24) { hours.getOrNull(it) ?: 0L }

    /** The share (0–100) of prompts sent between 10 pm and 5 am, or null with no prompts. */
    val nightPercent: Double?
        get() {
            val counts = hourCounts
            val all = counts.sum()
            if (all <= 0L) return null
            return NIGHT_HOURS.sumOf { counts[it] } * 100.0 / all
        }

    /**
     * The days as calendar weeks starting Monday, each column seven slots
     * (Monday first); slots outside the range are null.
     */
    fun weeks(): List<List<YouDay?>> {
        if (days.isEmpty()) return emptyList()
        val byDate = days.associateBy { dateOf(it.at) }
        val first = byDate.keys.min()
        val last = byDate.keys.max()
        var monday: LocalDate = first.with(DayOfWeek.MONDAY)
        val columns = mutableListOf<List<YouDay?>>()
        while (!monday.isAfter(last)) {
            val start = monday
            columns += List(7) { byDate[start.plusDays(it.toLong())] }
            monday = monday.plusWeeks(1)
        }
        return columns
    }

    companion object {
        /** 10 pm through 4 am: the hours drawn in the agents' color. */
        val NIGHT_HOURS: Set<Int> = setOf(22, 23, 0, 1, 2, 3, 4)

        /** java.time's limit for a fixed offset: ±18 hours. */
        private const val MAX_OFFSET_SECONDS = 18L * 3_600L
    }
}

/** The You page's ranges; 7d, 30d, 90d, and a year. */
enum class YouRange(val wire: String, val label: String) {
    WEEK("7d", "7d"),
    MONTH("30d", "30d"),
    QUARTER("90d", "90d"),
    YEAR("365d", "365d"),
    ;

    /** Long ranges show the day-by-day heatmap. */
    val showsHeatmap: Boolean
        get() = this == QUARTER || this == YEAR

    val days: Int
        get() = when (this) {
            WEEK -> 7
            MONTH -> 30
            QUARTER -> 90
            YEAR -> 365
        }

    companion object {
        val DEFAULT = MONTH

        fun of(wire: String): YouRange? = entries.firstOrNull { it.wire == wire }
    }
}

@Serializable
data class YouTotals(
    val prompts: Long = 0L,
    @SerialName("phone_prompts") val phonePrompts: Long = 0L,
    @SerialName("image_prompts") val imagePrompts: Long = 0L,
    val words: Long = 0L,
    @SerialName("active_ms") val activeMs: Long = 0L,
    @SerialName("agent_ms") val agentMs: Long = 0L,
    val sessions: Long = 0L,
    @SerialName("active_days") val activeDays: Long = 0L,
    val worktrees: Long = 0L,
)

@Serializable
data class YouDay(
    val at: Long = 0L,
    val prompts: Long = 0L,
    @SerialName("active_ms") val activeMs: Long = 0L,
    @SerialName("agent_ms") val agentMs: Long = 0L,
)

/**
 * Averages per day over [days], counted from the day your history began (today
 * included), so days before you started never pull them down. Zero without history.
 */
@Serializable
data class YouDaily(
    val days: Long = 0L,
    @SerialName("active_ms") val activeMs: Long = 0L,
    @SerialName("agent_ms") val agentMs: Long = 0L,
)

/**
 * The computer-drawn share card's looks (`GET /api/v2/usage/you/card?design=…`).
 * [width] and [height] are the PNG's pixels; older computers ignore the design and draw [CLASSIC].
 */
enum class YouCardDesign(val wire: String, val label: String, val blurb: String, val width: Int, val height: Int) {
    CLASSIC("classic", "Classic", "Leverage, tiles, a bar per day", 1200, 675),
    RECEIPT("receipt", "Receipt", "A till receipt of your span", 1080, 1350),
    STORY("story", "Story", "Portrait, for stories", 1080, 1920),
    GRID("grid", "Grid", "A square per day", 1200, 675),
    ;

    /** Width over height, for placeholders drawn at the card's shape. */
    val aspectRatio: Float
        get() = width.toFloat() / height

    companion object {
        val DEFAULT = CLASSIC

        fun of(wire: String?): YouCardDesign? = entries.firstOrNull { it.wire == wire }

        /** The response header naming the design the computer drew. */
        const val DRAWN_HEADER = "X-Sheprd-Card-Design"

        /**
         * The design a card was drawn in, from its [DRAWN_HEADER] value. A computer from before
         * the designs sends none and draws [CLASSIC] whatever was asked.
         */
        fun drawn(header: String?): YouCardDesign = of(header) ?: CLASSIC
    }
}

@Serializable
data class YouStreak(val current: Long = 0L, val longest: Long = 0L)

/**
 * One machine's prompts in a You summary and in the span before ([previousPrompts], so a machine
 * used only then is still counted once for the change), labelled as the Cost summary labels machines.
 */
@Serializable
data class YouHost(
    val id: String = "",
    val label: String = "",
    val prompts: Long = 0L,
    @SerialName("previous_prompts") val previousPrompts: Long = 0L,
)

/** One row of the devices, agents, models, or projects lists. */
@Serializable
data class YouCount(val label: String = "", val count: Long = 0L)

/** What the desktop app counted inside itself: clicks, keys, and commands. */
@Serializable
data class YouApp(
    val since: String? = null,
    val clicks: Long = 0L,
    val keys: Long = 0L,
    val shortcuts: Long = 0L,
    @SerialName("pointer_meters") val pointerMeters: Double = 0.0,
    val commands: List<YouCommand> = emptyList(),
) {
    /** Keystrokes that were shortcuts, 0–100, or null with no keystrokes. */
    val shortcutPercent: Double?
        get() = if (keys > 0L) shortcuts * 100.0 / keys else null
}

@Serializable
data class YouCommand(val name: String = "", val count: Long = 0L)
