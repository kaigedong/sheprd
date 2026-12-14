package org.sheprd.model

import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder

/**
 * One chat's plan credit, as the desktop composer shows it, decoded from
 * `POST /api/v2/chat/{pane}/credit` (`sheprd_traces::credit::chat::ChatCredit`).
 * Amounts arrive formatted: a share of the plan's five-hour window such as
 * `1.1%`, or an API price such as `$0.42` until the plan is measured.
 */
@Serializable
data class ChatCredit(
    /** The model family the amounts are for, such as `claude-opus-5-5`. */
    val family: String = "",
    /** What one prompt costs at the chat's model and thinking level. */
    val prompt: String? = null,
    /** What this chat used so far. */
    val chat: Amount? = null,
    /** What the last hour used, across every chat. */
    val hour: String = "",
    val basis: CreditBasis = CreditBasis.ESTIMATED,
    /** How many stretches between two plan reads measured it. */
    val spans: Int = 0,
    /** Each other choice's credit against the current one, by setting id and then choice id: `~0.4×`. */
    val factors: Map<String, Map<String, String>> = emptyMap(),
    val suggestion: CreditSuggestion? = null,
    /** Pace against the plan's budget window (usually weekly), when known. */
    val pace: CreditPace? = null,
) {
    @Serializable
    data class Amount(val amount: String, val dollars: String = "")

    /** The line under the composer: `1.1%/prompt · 11% this chat · 4.5% last hour`. */
    val line: String
        get() = listOfNotNull(
            prompt?.let { "$it/prompt" },
            chat?.let { "${it.amount} this chat" },
            hour.takeIf { it.isNotBlank() }?.let { "$it last hour" },
        ).joinToString(" · ")

    /** The line's longer reading, one sentence each, as the desktop's tooltip. */
    val hint: String
        get() = listOfNotNull(
            prompt?.let { "About $it per prompt with $family." },
            chat?.let { c -> if (c.dollars.isBlank()) "This chat used ${c.amount}." else "This chat used ${c.amount} (${c.dollars} at API prices)." },
            hour.takeIf { it.isNotBlank() }?.let { "The last hour used $it." },
            pace?.hint,
            when (basis) {
                CreditBasis.MEASURED -> "Measured from your plan's 5-hour window over $spans stretches between reads."
                CreditBasis.PARTLY -> "Your plan's average is measured over $spans stretches; this model and thinking level are still estimated."
                CreditBasis.ESTIMATED -> "Estimated from API prices until Sheprd has read your plan's usage enough times."
            },
        ).joinToString(" ")

    /** [choice]'s factor in the setting [option], or null for the current choice or an unknown one. */
    fun factor(option: String, choice: String): String? = factors[option]?.get(choice)

    companion object {
        /** The longest draft the computer reads for a suggestion, in UTF-8 bytes. */
        const val MAX_DRAFT_BYTES = 16 * 1024

        /** [draft] cut to [MAX_DRAFT_BYTES] at a character boundary; longer is deep work anyway. */
        fun draftForRequest(draft: String): String {
            if (draft.length * 3 <= MAX_DRAFT_BYTES || draft.toByteArray(Charsets.UTF_8).size <= MAX_DRAFT_BYTES) return draft
            var bytes = 0
            var end = 0
            while (end < draft.length) {
                val code = draft.codePointAt(end)
                val size = when {
                    code < 0x80 -> 1
                    code < 0x800 -> 2
                    code < 0x10000 -> 3
                    else -> 4
                }
                if (bytes + size > MAX_DRAFT_BYTES) break
                bytes += size
                end += Character.charCount(code)
            }
            return draft.substring(0, end)
        }
    }
}

/** The body of a credit request: the composer's unsent words travel here, never in the URL. */
@Serializable
data class ChatCreditRequest(val draft: String)

/** How the amounts were learned. */
@Serializable(with = CreditBasis.Serializer::class)
enum class CreditBasis(val wire: String) {
    MEASURED("measured"),
    PARTLY("partly"),
    ESTIMATED("estimated");

    object Serializer : KSerializer<CreditBasis> {
        override val descriptor = PrimitiveSerialDescriptor("CreditBasis", PrimitiveKind.STRING)
        override fun serialize(encoder: Encoder, value: CreditBasis) = encoder.encodeString(value.wire)
        override fun deserialize(decoder: Decoder): CreditBasis {
            val raw = decoder.decodeString()
            return entries.firstOrNull { it.wire == raw } ?: ESTIMATED
        }
    }
}

/** What the draft reads as: light work a cheaper model would do, or deep work a stronger one may do better. */
@Serializable(with = CreditNeed.Serializer::class)
enum class CreditNeed(val wire: String) {
    LIGHT("light"),
    DEEP("deep");

    object Serializer : KSerializer<CreditNeed> {
        override val descriptor = PrimitiveSerialDescriptor("CreditNeed", PrimitiveKind.STRING)
        override fun serialize(encoder: Encoder, value: CreditNeed) = encoder.encodeString(value.wire)
        override fun deserialize(decoder: Decoder): CreditNeed {
            val raw = decoder.decodeString()
            return entries.firstOrNull { it.wire == raw } ?: LIGHT
        }
    }
}

/** Which budget window [CreditPace] measures. */
@Serializable(with = CreditPaceWindow.Serializer::class)
enum class CreditPaceWindow(
    val wire: String,
    val adjective: String,
    val spokenAdjective: String,
    val title: String,
) {
    WEEKLY("weekly", "weekly", "weekly", "Weekly"),
    MONTHLY("monthly", "monthly", "monthly", "Monthly"),
    DAILY("daily", "daily", "daily", "Daily"),
    SESSION("session", "5h", "5-hour", "5h");

    object Serializer : KSerializer<CreditPaceWindow> {
        override val descriptor = PrimitiveSerialDescriptor("CreditPaceWindow", PrimitiveKind.STRING)
        override fun serialize(encoder: Encoder, value: CreditPaceWindow) = encoder.encodeString(value.wire)
        override fun deserialize(decoder: Decoder): CreditPaceWindow {
            val raw = decoder.decodeString()
            return entries.firstOrNull { it.wire == raw } ?: SESSION
        }
    }
}

/**
 * How fast the plan's budget window (usually weekly) is being used compared to
 * an even pace across it.
 */
@Serializable
data class CreditPace(
    /** Pace multiplier against an even spend, such as `1.5×`. */
    val rate: String,
    /** Numeric pace multiplier (`1.5` for `1.5×`). */
    val ratio: Double = 0.0,
    val window: CreditPaceWindow = CreditPaceWindow.SESSION,
    /** Time until the window runs out at this pace (e.g. `1d 4h`), when ahead of pace. */
    @SerialName("runs_out") val runsOut: String? = null,
    /** Time until the window resets (e.g. `3d 12h`). */
    @SerialName("resets_in") val resetsIn: String = "",
    /** Whether the window is already at 100% used. */
    val exhausted: Boolean = false,
) {
    /** The pace line under the spend line, such as `Using 1.5× weekly credit · runs out in 1d 4h`. */
    val line: String
        get() = when {
            exhausted -> "${window.title} credit spent · resets in $resetsIn"
            runsOut != null -> "Using $rate ${window.adjective} credit · runs out in $runsOut"
            else -> "Using $rate ${window.adjective} credit · lasts until reset"
        }

    /** The pace sentence for TalkBack and tooltips. */
    val hint: String
        get() = when {
            exhausted -> "${window.title} credit is spent; resets in $resetsIn."
            runsOut != null -> "Using $rate your ${window.spokenAdjective} credit pace; runs out in $runsOut (resets in $resetsIn)."
            else -> "Using $rate your ${window.spokenAdjective} credit pace; lasts until reset in $resetsIn."
        }
}

/** A model suggested for the draft; it is only ever switched to when the person taps Use. */
@Serializable
data class CreditSuggestion(
    val need: CreditNeed,
    /** The setting (`ConfigOption.id`) to change. */
    val option: String,
    /** The choice (`Choice.id`) to pick in it. */
    val choice: String,
    /** The choice's name, such as `Sonnet`. */
    val name: String,
    val factor: String,
) {
    val text: String
        get() = when (need) {
            CreditNeed.LIGHT -> "Light task: $name would likely do, at $factor the credit."
            CreditNeed.DEEP -> "Deep work: $name may do better, at $factor the credit."
        }

    /** The button's verb. */
    val action: String get() = "Use $name"

    val command: ChatCommand get() = ChatCommand.SetOptionChoice(option, choice)
}

/** A choice's credit against the current one, read from its text such as `~0.4×`. */
object CreditFactor {
    enum class Tone { CHEAPER, SAME, DEARER }

    /** The number in [text], after an optional `~` and before `×`. */
    fun value(text: String): Double? = text.trim().removePrefix("~").trim().removeSuffix("×").trim().toDoubleOrNull()

    fun estimated(text: String): Boolean = text.trim().startsWith("~")

    fun tone(text: String): Tone? {
        val value = value(text) ?: return null
        return when {
            value < 1.0 -> Tone.CHEAPER
            value > 1.0 -> Tone.DEARER
            else -> Tone.SAME
        }
    }

    /** How a screen reader says [text]: "about 0.4 times the credit". */
    fun spoken(text: String): String {
        val value = value(text) ?: return text
        val number = text.trim().removePrefix("~").trim().removeSuffix("×").trim()
        val prefix = if (estimated(text)) "about " else ""
        return if (value == 1.0) "${prefix}the same credit" else "$prefix$number times the credit"
    }
}

/**
 * What makes a chat's credit worth asking again at once: its model and
 * thinking level, and whether it is answering. A turn ending changes it too.
 */
data class ChatCreditTrigger(
    val settings: Map<String, String>,
    val status: TranscriptStatus,
    val answering: Boolean,
) {
    companion object {
        fun of(transcript: Transcript): ChatCreditTrigger = ChatCreditTrigger(
            settings = transcript.options
                .filter { it.category == OptionCategory.MODEL || it.category == OptionCategory.THOUGHT_LEVEL }
                .mapNotNull { option -> (option.kind as? OptionKind.Select)?.let { option.id to it.current } }
                .toMap(),
            status = transcript.status,
            answering = transcript.answering,
        )
    }
}

/** The demo computers' credit, the same as the desktop's canonical fixture, so the line shows without a computer. */
object DemoChatCredit {
    val sample = ChatCredit(
        family = "claude-opus-5-5",
        prompt = "1.1%",
        chat = ChatCredit.Amount("11%", "$4.12"),
        hour = "4.5%",
        basis = CreditBasis.PARTLY,
        spans = 18,
        factors = mapOf(
            "effort" to mapOf("low" to "~0.6×", "max" to "~1.7×"),
            "model" to mapOf("haiku" to "~0.03×", "sonnet" to "~0.4×"),
        ),
        suggestion = CreditSuggestion(CreditNeed.LIGHT, option = "model", choice = "sonnet", name = "Sonnet", factor = "~0.4×"),
        pace = CreditPace(
            rate = "1.5×",
            ratio = 1.5,
            window = CreditPaceWindow.WEEKLY,
            runsOut = "1d 4h",
            resetsIn = "3d 12h",
            exhausted = false,
        ),
    )

    /** The sample for [draft]: a suggestion only while something is typed. */
    fun forDraft(draft: String): ChatCredit = if (draft.isBlank()) sample.copy(suggestion = null) else sample
}
