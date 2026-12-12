package org.sheprd.model

import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset

/** Deterministic prompting habits for the demo computers' You page. */
object DemoYouSummary {
    private const val MINUTE_MS = 60_000L

    private data class Profile(
        val promptsPerDay: Double,
        val leverage: Double,
        val agents: List<Pair<String, Double>>,
        val models: List<Pair<String, Double>>,
        val projects: List<Pair<String, Double>>,
        val countsApp: Boolean,
        val machine: YouHost,
    )

    private val studio = Profile(
        promptsPerDay = 46.0,
        leverage = 2.4,
        agents = listOf("claude" to 0.78, "codex" to 0.18, "pi" to 0.04),
        models = listOf("claude-opus-5-5" to 0.7, "gpt-5.5-codex" to 0.18, "claude-sonnet-5" to 0.08, "gemini-3-pro" to 0.04),
        projects = listOf("web-app" to 0.52, "api" to 0.28, "mobile" to 0.14, "dotfiles" to 0.06),
        countsApp = true,
        machine = YouHost("demo-host-studio", "studio"),
    )

    private val laptop = Profile(
        promptsPerDay = 14.0,
        leverage = 1.6,
        agents = listOf("codex" to 0.6, "claude" to 0.4),
        models = listOf("gpt-5.5-codex" to 0.6, "claude-sonnet-5" to 0.4),
        projects = listOf("notes" to 0.7, "web-app" to 0.3),
        countsApp = false,
        machine = YouHost("demo-host-air", "macbook-air"),
    )

    /** Relative prompt volume by local hour, midnight first: busy evenings and some late nights. */
    private val hourShape = listOf(
        5.0, 3.5, 1.5, 0.6, 0.2, 0.0, 0.0, 0.3, 1.2, 2.5, 3.2, 3.6,
        2.8, 3.4, 4.0, 4.2, 4.4, 4.0, 3.8, 4.6, 5.8, 6.8, 7.6, 6.2,
    )

    private val devices = listOf("other" to 0.45, "desktop" to 0.32, "phone_app" to 0.15, "terminal" to 0.08)

    private val commands = listOf(
        "NewWorktree" to 318L,
        "FocusNextPane" to 244L,
        "OpenCommandPalette" to 197L,
        "ToggleSidebar" to 120L,
        "SplitRight" to 64L,
    )

    fun forDevice(
        device: String,
        range: YouRange,
        nowMs: Long = System.currentTimeMillis(),
        zone: ZoneId = ZoneId.systemDefault(),
        host: String? = null,
    ): YouSummary? {
        val profile = when (device) {
            DemoData.studio.device -> studio
            DemoData.laptop.device -> laptop
            else -> return null
        }
        // Each demo computer holds only its own machine: another one filtered for has no prompts.
        if (host != null && host != profile.machine.id) return YouSummary(range = range.wire, until = nowMs, host = host, hosts = emptyList())
        // Like the computer, place every day under one fixed offset: the phone's offset right now.
        val fixed = zone.rules.getOffset(Instant.ofEpochMilli(nowMs))
        val today = Instant.ofEpochMilli(nowMs).atOffset(fixed).toLocalDate()
        val first = today.minusDays(range.days - 1L)
        val random = Lcg(device.hashCode().toLong() * 17L + range.ordinal)
        val days = (0 until range.days).map { index ->
            val date = first.plusDays(index.toLong())
            // Rest days now and then, but none in the last week so the streak reads as one.
            val quiet = index % 9 == 4 && index < range.days - 7
            val prompts = if (quiet) 0L else (profile.promptsPerDay * (0.3 + random.next() * 1.4)).toLong()
            val activeMs = prompts * (2 + (random.next() * 3).toLong()) * MINUTE_MS
            val agentMs = (activeMs * profile.leverage * (0.6 + random.next() * 0.8)).toLong()
            YouDay(at = midnight(date, fixed), prompts = prompts, activeMs = activeMs, agentMs = agentMs)
        }
        val prompts = days.sumOf { it.prompts }
        val activeMs = days.sumOf { it.activeMs }
        val agentMs = days.sumOf { it.agentMs }
        val words = prompts * 21
        val totals = YouTotals(
            prompts = prompts,
            phonePrompts = (prompts * 0.15).toLong(),
            imagePrompts = (prompts * 0.04).toLong(),
            words = words,
            activeMs = activeMs,
            agentMs = agentMs,
            sessions = prompts / 6,
            activeDays = days.count { it.prompts > 0 }.toLong(),
            worktrees = prompts / 30,
        )
        val shapeSum = hourShape.sum()
        val hours = hourShape.map { (prompts * it / shapeSum).toLong() }
        val streak = days.takeLastWhile { it.prompts > 0 }.size.toLong()
        return YouSummary(
            range = range.wire,
            since = midnight(first, fixed),
            until = nowMs,
            historySince = midnight(today.minusDays(400), fixed),
            offset = fixed.totalSeconds * 1_000L,
            totals = totals,
            previous = totals.copy(
                prompts = prompts * 4 / 5,
                activeMs = activeMs * 9 / 10,
                agentMs = agentMs * 7 / 10,
                worktrees = totals.worktrees * 3 / 4,
            ),
            days = days,
            hours = hours,
            medianWords = 18,
            streak = YouStreak(current = streak, longest = maxOf(streak, 23L)),
            // History began 400 days ago; this range's days stand in for the rest.
            daily = YouDaily(days = 401L, activeMs = activeMs / range.days, agentMs = agentMs / range.days),
            devices = shares(devices, prompts),
            agents = shares(profile.agents, prompts),
            models = shares(profile.models, prompts),
            projects = shares(profile.projects, agentMs),
            app = if (profile.countsApp) {
                YouApp(
                    since = today.minusDays(120).toString(),
                    clicks = 48_920,
                    keys = 212_000,
                    shortcuts = 184_016,
                    pointerMeters = 3_240.0,
                    commands = commands.map { (name, count) -> YouCommand(name, count) },
                )
            } else {
                YouApp()
            },
            host = host,
            hosts = listOf(profile.machine.copy(prompts = prompts)),
        )
    }

    private fun shares(parts: List<Pair<String, Double>>, total: Long): List<YouCount> =
        parts.map { (label, part) -> YouCount(label, (total * part).toLong()) }
            .filter { it.count > 0 }
            .sortedByDescending { it.count }

    private fun midnight(date: LocalDate, offset: ZoneOffset): Long = date.atStartOfDay(offset).toInstant().toEpochMilli()

    /** A tiny deterministic generator so the demo page looks the same on every visit. */
    private class Lcg(seed: Long) {
        private var state = seed xor 0x5DEECE66DL

        fun next(): Double {
            state = (state * 0x5DEECE66DL + 0xBL) and ((1L shl 48) - 1)
            return (state ushr 17).toDouble() / (1L shl 31).toDouble()
        }
    }
}
