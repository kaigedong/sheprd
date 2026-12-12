package org.sheprd.remote.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.UsageAgents
import org.sheprd.model.YouApp
import org.sheprd.model.YouFormat
import org.sheprd.model.YouRange
import org.sheprd.model.YouSummary
import org.sheprd.model.YouTotals

@Composable
private fun isDark(): Boolean = MaterialTheme.colorScheme.surface.luminance() < 0.5f

/** Your share of the hours charts. */
@Composable
internal fun youColor(): Color = if (isDark()) Color(0xFF8EE3CF) else Color(0xFF2E9E86)

/** The agents' share of the hours charts, and late-night prompting. */
@Composable
internal fun agentsColor(): Color = if (isDark()) Color(0xFFF2BEDF) else Color(0xFFC2569A)

@Composable
private fun deviceColor(kind: String): Color {
    val dark = isDark()
    return when (kind) {
        "desktop" -> Color(0xFF5B8DEF)
        "phone_app" -> if (dark) Color(0xFF8BD47A) else Color(0xFF3E9A3A)
        "terminal" -> if (dark) Color(0xFFE8CC6A) else Color(0xFFB08A1B)
        else -> MaterialTheme.colorScheme.outline
    }
}

private data class YouTile(val title: String, val value: String, val detail: String)

@Composable
private fun TileGrid(tiles: List<YouTile>) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        tiles.chunked(2).forEach { row ->
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                row.forEach { tile ->
                    Card(
                        modifier = Modifier.weight(1f),
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                    ) {
                        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(tile.title, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text(tile.value, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, maxLines = 1)
                            if (tile.detail.isNotEmpty()) {
                                Text(tile.detail, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, minLines = 2, maxLines = 2, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
                if (row.size == 1) Spacer(Modifier.weight(1f))
            }
        }
    }
}

/** Leverage, hours, prompts, worktrees, streak, and your average day. */
@Composable
internal fun YouHeadlineTiles(summary: YouSummary, range: YouRange) {
    val totals = summary.totals
    fun detail(field: (YouTotals) -> Long, meaning: String) = summary.change(field)?.describe(range.label) ?: meaning
    TileGrid(
        listOf(
            YouTile("Leverage", YouFormat.leverage(summary.leverage), "Agent hours per hour of yours"),
            YouTile("Your hours", YouFormat.duration(totals.activeMs), detail({ it.activeMs }, "Time spent prompting")),
            YouTile("Agent hours", YouFormat.duration(totals.agentMs), detail({ it.agentMs }, "Time agents spent working")),
            YouTile("Prompts sent", YouFormat.count(totals.prompts), detail({ it.prompts }, "Messages you sent to agents")),
            YouTile("New worktrees", YouFormat.count(totals.worktrees), detail({ it.worktrees }, "Worktrees started")),
            YouTile(
                "Streak",
                YouFormat.days(summary.streak.current),
                "Longest ${YouFormat.count(summary.streak.longest)} · ${YouFormat.count(totals.activeDays)} active days",
            ),
        ) + listOfNotNull(dailyTile(summary)),
    )
}

/** Your average day since your history began, or null without history. */
private fun dailyTile(summary: YouSummary): YouTile? {
    val daily = summary.daily
    if (daily.days <= 0L) return null
    return YouTile(
        "A day with Sheprd",
        YouFormat.perDay(daily.activeMs),
        "Agents ${YouFormat.perDay(daily.agentMs)} · over ${YouFormat.days(daily.days)}",
    )
}

/** Words per prompt, words written, phone and image prompts. */
@Composable
internal fun YouPromptsCard(summary: YouSummary) {
    val totals = summary.totals
    UsageCard("Your prompts") {
        StatPairs(
            listOf(
                // A sum of computers only estimates it from each one's median.
                "Words per prompt" to (if (summary.medianIsEstimate) "~" else "") + YouFormat.count(summary.medianWords),
                "Words written" to YouFormat.count(totals.words),
                "From the phone" to YouFormat.count(totals.phonePrompts),
                "With an image" to YouFormat.count(totals.imagePrompts),
            ),
        )
    }
}

/** Clicks, keystrokes, pointer travel, and the share typed as shortcuts. */
@Composable
internal fun YouAppCard(app: YouApp) {
    UsageCard("In the app") {
        StatPairs(
            listOf(
                "Clicks" to YouFormat.count(app.clicks),
                "Keystrokes" to YouFormat.count(app.keys),
                "Pointer travel" to YouFormat.distance(app.pointerMeters),
                "By shortcut" to YouFormat.share(app.shortcutPercent),
            ),
        )
        Text(
            app.since?.let { "Counted inside Sheprd since $it, never which keys" }
                ?: "Sheprd on the computer starts counting clicks and keys when it runs; only counts, never which keys",
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun StatPairs(stats: List<Pair<String, String>>) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        stats.chunked(2).forEach { row ->
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                row.forEach { (title, value) ->
                    Column(Modifier.weight(1f)) {
                        Text(title, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text(value, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, maxLines = 1)
                    }
                }
            }
        }
    }
}

/** One row of a You bar list; [deviceKind] or [agent] picks its color. */
internal data class YouBarRow(
    val label: String,
    val count: Long,
    val valueText: String = YouFormat.count(count),
    val deviceKind: String? = null,
    val agent: String? = null,
)

/** A titled list of labels with thin bars scaled to the largest count. */
@Composable
internal fun YouBarList(title: String, rows: List<YouBarRow>, agentsColored: Boolean = false) {
    if (rows.isEmpty()) return
    val max = rows.maxOf { it.count }.coerceAtLeast(1L)
    val neutral = MaterialTheme.colorScheme.outline
    val agents = agentsColor()
    UsageCard(title) {
        rows.forEach { row ->
            val color = when {
                row.deviceKind != null -> deviceColor(row.deviceKind)
                row.agent != null -> UsageAgents.colorArgb(row.agent, isDark())?.let { Color(it) } ?: neutral
                agentsColored -> agents
                else -> neutral
            }
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(row.label, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    Text(row.valueText, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold)
                }
                ThinShareBar(row.count.toDouble() / max, color)
            }
        }
    }
}

@Composable
internal fun YouFootnote(summary: YouSummary) {
    val history = summary.historySince?.let { " History goes back to ${YouFormat.date(it, summary.zone)}." }.orEmpty()
    Text(
        "Hours are estimates: each prompt counts the time since your previous one, at most 10 minutes; " +
            "agents count the pauses between their steps, at most 10 minutes each.$history",
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = 4.dp),
    )
}
