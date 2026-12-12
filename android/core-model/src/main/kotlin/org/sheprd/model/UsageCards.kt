package org.sheprd.model

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import java.util.Locale

/**
 * The computer-drawn cost card's looks (`POST /api/v2/usage/activity/card`).
 * [width] and [height] are the PNG's pixels.
 */
enum class CostCardDesign(val wire: String, val label: String, val blurb: String, val width: Int, val height: Int) {
    CLASSIC("classic", "Classic", "The cost, tiles, a bar per day", 1200, 675),
    RECEIPT("receipt", "Receipt", "A token receipt, line by model", 1080, 1350),
    ;

    /** Width over height, for placeholders drawn at the card's shape. */
    val aspectRatio: Float
        get() = width.toFloat() / height

    companion object {
        val DEFAULT = CLASSIC

        fun of(wire: String?): CostCardDesign? = entries.firstOrNull { it.wire == wire }
    }
}

/** `POST /api/v2/usage/you/card`: draw [summary], as the phone shows it, in [design]. */
@Serializable
data class YouCardRequest(val design: String, val summary: YouSummary)

/** `POST /api/v2/usage/activity/card`: draw [summary], as the phone shows it, in [design]. */
@Serializable
data class CostCardRequest(val design: String, val summary: UsageSummary)

/**
 * The card request bodies. Unlike [SheprdJson] it writes every field, defaults included,
 * so the computer draws exactly the summary sent rather than its own defaults; nulls stay
 * out, as the computer reads a missing field as none.
 */
object UsageCardJson {
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
        explicitNulls = false
    }

    fun you(design: YouCardDesign, summary: YouSummary): String =
        json.encodeToString(YouCardRequest.serializer(), YouCardRequest(design.wire, summary))

    fun cost(design: CostCardDesign, summary: UsageSummary): String =
        json.encodeToString(CostCardRequest.serializer(), CostCardRequest(design.wire, summary))
}

/** Text shared with the cost card. */
object CostFormat {
    /**
     * The post text, e.g. `My last 30 days with Sheprd: $1,234 of tokens (182M) across 412
     * sessions, mostly Claude Opus 5.5. https://sheprd.org`. The sessions clause is left out
     * without sessions and the model clause without models.
     */
    fun shareText(summary: UsageSummary, range: UsageRange): String {
        val period = when (range) {
            UsageRange.DAY -> "last 24 hours"
            UsageRange.WEEK -> "week"
            UsageRange.MONTH -> "last 30 days"
            UsageRange.QUARTER -> "last 90 days"
        }
        val totals = summary.totals
        val dollars = UsageFormat.cost(totals.cost.total).removeSuffix(".00").let { whole ->
            // Whole dollars read better in a post once past a few: `$1,234`.
            if (totals.cost.total >= 10.0) "\$" + YouFormat.count(Math.round(totals.cost.total)) else whole
        }
        val text = StringBuilder("My $period with Sheprd: $dollars of tokens (${UsageFormat.tokens(totals.processed)})")
        if (totals.sessions > 0L) {
            text.append(" across ${YouFormat.count(totals.sessions)} ${if (totals.sessions == 1L) "session" else "sessions"}")
        }
        topModel(summary)?.let { text.append(", mostly $it") }
        return text.append(". https://sheprd.org").toString()
    }

    /** The model that cost the most, as people name it: `claude-opus-5-5` → `Claude Opus 5.5`. */
    fun topModel(summary: UsageSummary): String? =
        summary.models.filter { it.tokens > 0L }
            .maxWithOrNull(compareBy<UsageShare> { it.cost }.thenBy { it.tokens })
            ?.let { modelName(it.label) }

    /** `claude-opus-5-5` → `Claude Opus 5.5`, `gpt-5.5-codex` → `GPT 5.5 Codex`. */
    fun modelName(label: String): String {
        val words = label.split('-', '_', ' ').filter { it.isNotEmpty() }
        val out = mutableListOf<String>()
        for (word in words) {
            val previous = out.lastOrNull()
            // Version parts split by dashes join back with a dot: `5-5` → `5.5`.
            if (word.all(Char::isDigit) && previous != null && previous.last().isDigit() && !previous.contains('.')) {
                out[out.lastIndex] = "$previous.$word"
                continue
            }
            out += when {
                word.lowercase(Locale.ROOT) == "gpt" -> "GPT"
                word.first().isLetter() -> word.replaceFirstChar { it.titlecase(Locale.ROOT) }
                else -> word
            }
        }
        return out.joinToString(" ").ifEmpty { label }
    }
}
