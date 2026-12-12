package org.sheprd.model

import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.JsonContentPolymorphicSerializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** A position in one chat run's change stream. */
@Serializable
data class Cursor(
    val epoch: String,
    val seq: Long,
) {
    fun isFollowedBy(next: Cursor): Boolean = next.epoch == epoch && next.seq == seq + 1
}

/**
 * The full conversation a chat program projects from ACP (`sheprd_chat_protocol::Transcript`).
 */
@Serializable
data class Transcript(
    val activities: List<AgentActivity> = emptyList(),
    val agent: String,
    val auth: AuthPrompt? = null,
    @SerialName("auto_accept") val autoAccept: Boolean = false,
    val briefs: List<Brief> = emptyList(),
    val clients: Int = 0,
    val commands: List<SlashCommand> = emptyList(),
    val entries: List<Entry> = emptyList(),
    val harnesses: Harnesses? = null,
    val modes: Modes? = null,
    val options: List<ConfigOption> = emptyList(),
    val permissions: List<Permission> = emptyList(),
    val plan: List<PlanEntry> = emptyList(),
    @SerialName("pull_requests") val pullRequests: List<ChatPullRequest> = emptyList(),
    val queued: List<Queued> = emptyList(),
    @SerialName("read_only") val readOnly: Boolean = false,
    /** The service that owns the conversation, such as `t3_code`, when it runs apart from the chat's agent. */
    val service: String? = null,
    val session: SessionInfo? = null,
    val status: TranscriptStatus = TranscriptStatus.Starting,
    val truncated: Boolean = false,
    val turn: Turn? = null,
    val usage: Usage? = null,
) {
    val answering: Boolean get() = status == TranscriptStatus.Working || turn != null
    val runningActivities: Int get() = activities.count { it.isRunning }

    /**
     * What the chat runs on, as its session sheet says it: the service owning
     * the conversation on the terminal [backend] its pane runs on, such as
     * `T3 Code on Herdr 2`, either alone, or null when neither is known.
     */
    fun runsOn(backend: String?): String? {
        val service = when (service) {
            "t3_code" -> "T3 Code"
            else -> null
        }
        return when {
            service != null && backend != null -> "$service on $backend"
            else -> service ?: backend
        }
    }

    val changedFiles: List<ChangedText>
        get() {
            val order = ArrayList<String>()
            val latest = LinkedHashMap<String, ChangedText>()
            for (entry in entries) {
                val tool = (entry.kind as? EntryKind.ToolEntry)?.toTool() ?: continue
                for (content in tool.content) {
                    if (content is ToolContent.Diff) {
                        if (content.path !in latest) order.add(content.path)
                        latest[content.path] = ChangedText(content.path, content.old, content.new)
                    }
                }
            }
            return order.mapNotNull { latest[it] }
        }

    val hasActivityPanel: Boolean
        get() = activities.isNotEmpty() || plan.isNotEmpty() || changedFiles.isNotEmpty() || pullRequests.isNotEmpty()

    /**
     * The pull requests as the desktop rail lists them: the one of the branch
     * the chat's workspace has out, whose page is [page], then every other,
     * newest first, which the chat only mentions.
     */
    fun pullRequests(page: String?): Pair<ChatPullRequest?, List<ChatPullRequest>> {
        val newest = pullRequests.asReversed()
        val own = page?.let(ChatPullRequest::ofPage) ?: return null to newest
        return (newest.firstOrNull { it.isSameAs(own) } ?: own) to newest.filterNot { it.isSameAs(own) }
    }

    /**
     * This transcript with the branch's own pull request, whose page is
     * [page], beside any it lists, for an open panel to show and count. What
     * opens the panel reads the transcript as it came, so the pull request
     * alone is no reason to.
     */
    fun withPullRequest(page: String?): Transcript {
        val own = pullRequests(page).first ?: return this
        return if (pullRequests.any { it.isSameAs(own) }) this else copy(pullRequests = pullRequests + own)
    }

    fun entry(id: Long): Entry? = positionOf(id)?.let { entries[it] }

    fun brief(id: Long): Brief? = briefs.firstOrNull { it.entry == id }

    fun activityGroup(section: AgentActivityKind): AgentActivityGroup {
        val target = section.section
        val mine = activities.filter { it.kind.section == target }
        return AgentActivityGroup(
            running = mine.filter { it.isRunning },
            ended = mine.filterNot { it.isRunning }.sortedByDescending { it.finishedMs ?: 0L },
        )
    }

    internal fun positionOf(id: Long): Int? {
        var low = 0
        var high = entries.size
        while (low < high) {
            val mid = (low + high) ushr 1
            if (entries[mid].id < id) low = mid + 1 else high = mid
        }
        return if (low < entries.size && entries[low].id == id) low else null
    }
}

data class ChangedText(val path: String, val old: String?, val new: String) {
    /**
     * The removed and added lines, in the file's order: a longest common
     * subsequence, so repeated and reordered lines count. A change too large
     * to compare line by line is shown as all removed, then all added. A final
     * newline ends the last line rather than starting another; when it is all
     * that changed, the last line shows as replaced.
     */
    val changedLines: List<DiffLine>
        get() {
            val before = old?.let(::fileLines).orEmpty()
            val after = fileLines(new)
            if (before == after && old != null && old != new) return diff(before.takeLast(1), emptyList()) + diff(emptyList(), after.takeLast(1))
            val shorter = minOf(before.size, after.size)
            var head = 0
            while (head < shorter && before[head] == after[head]) head++
            var tail = 0
            while (tail < shorter - head && before[before.size - 1 - tail] == after[after.size - 1 - tail]) tail++
            return diff(before.subList(head, before.size - tail), after.subList(head, after.size - tail))
        }

    private fun fileLines(text: String): List<String> = if (text.isEmpty()) emptyList() else text.removeSuffix("\n").split("\n")

    private fun diff(before: List<String>, after: List<String>): List<DiffLine> {
        fun removed(line: String) = DiffLine(DiffLine.Kind.REMOVED, text = line)
        fun added(line: String) = DiffLine(DiffLine.Kind.ADDED, text = line)
        if (before.size.toLong() * after.size > MAX_COMPARED) return before.map(::removed) + after.map(::added)
        // common[i][j]: the most lines before[i..] and after[j..] can share in order.
        val common = Array(before.size + 1) { IntArray(after.size + 1) }
        for (i in before.indices.reversed()) {
            for (j in after.indices.reversed()) {
                common[i][j] = if (before[i] == after[j]) common[i + 1][j + 1] + 1 else maxOf(common[i + 1][j], common[i][j + 1])
            }
        }
        val lines = ArrayList<DiffLine>()
        var i = 0
        var j = 0
        while (i < before.size || j < after.size) {
            when {
                i < before.size && j < after.size && before[i] == after[j] -> { i++; j++ }
                j == after.size || (i < before.size && common[i + 1][j] >= common[i][j + 1]) -> lines.add(removed(before[i++]))
                else -> lines.add(added(after[j++]))
            }
        }
        return lines
    }

    private companion object {
        /** Line pairs compared at most, so a rewritten large file does not hold up the screen. */
        const val MAX_COMPARED = 250_000L
    }
}

data class AgentActivityGroup(
    val running: List<AgentActivity>,
    val ended: List<AgentActivity>,
) {
    val isEmpty: Boolean get() = running.isEmpty() && ended.isEmpty()
}

@Serializable(with = TranscriptStatus.Serializer::class)
sealed class TranscriptStatus {
    @Serializable
    data object Starting : TranscriptStatus()

    @Serializable
    data object Idle : TranscriptStatus()

    @Serializable
    data object Working : TranscriptStatus()

    @Serializable
    data class Failed(
        val message: String = "",
        /** Whether [ChatCommand.Restart] starts the agent again; false from older computers. */
        val restarts: Boolean = false,
    ) : TranscriptStatus()

    @Serializable
    data class Exited(val message: String) : TranscriptStatus()

    object Serializer : JsonContentPolymorphicSerializer<TranscriptStatus>(TranscriptStatus::class) {
        override fun selectDeserializer(element: JsonElement) =
            when (element.jsonObject["state"]?.jsonPrimitive?.content) {
                "idle" -> Idle.serializer()
                "working" -> Working.serializer()
                "failed" -> Failed.serializer()
                "exited" -> Exited.serializer()
                else -> Starting.serializer()
            }
    }
}

@Serializable
data class Turn(@SerialName("started_ms") val startedMs: Long)

@Serializable
data class Usage(
    val cost: Cost? = null,
    val size: Long,
    val used: Long,
) {
    val percent: Int
        get() = if (size <= 0L) 0 else ((used.coerceAtMost(size) * 100L) / size).toInt().coerceIn(0, 100)
}

@Serializable
data class Cost(val currency: String, val micros: Long)

@Serializable
data class SessionInfo(
    val cwd: String? = null,
    val id: String,
    val title: String? = null,
)

@Serializable
data class SlashCommand(
    val name: String,
    val description: String = "",
    val hint: String? = null,
)

@Serializable
data class Queued(
    val id: String,
    val text: String,
    val attachments: List<Attachment> = emptyList(),
    val held: Boolean = false,
    val steered: Boolean = false,
)

@Serializable
data class Attachment(val path: String)

@Serializable
data class PlanEntry(
    val content: String,
    val priority: PlanPriority = PlanPriority.MEDIUM,
    val status: PlanStatus = PlanStatus.PENDING,
)

@Serializable(with = PlanPriority.Serializer::class)
enum class PlanPriority(val wire: String) {
    HIGH("high"), MEDIUM("medium"), LOW("low");

    object Serializer : KSerializer<PlanPriority> {
        override val descriptor = PrimitiveSerialDescriptor("PlanPriority", PrimitiveKind.STRING)
        override fun serialize(encoder: Encoder, value: PlanPriority) = encoder.encodeString(value.wire)
        override fun deserialize(decoder: Decoder): PlanPriority {
            val raw = decoder.decodeString()
            return entries.firstOrNull { it.wire == raw } ?: MEDIUM
        }
    }
}

@Serializable(with = PlanStatus.Serializer::class)
enum class PlanStatus(val wire: String) {
    IN_PROGRESS("in_progress"), COMPLETED("completed"), PENDING("pending");

    object Serializer : KSerializer<PlanStatus> {
        override val descriptor = PrimitiveSerialDescriptor("PlanStatus", PrimitiveKind.STRING)
        override fun serialize(encoder: Encoder, value: PlanStatus) = encoder.encodeString(value.wire)
        override fun deserialize(decoder: Decoder): PlanStatus {
            val raw = decoder.decodeString()
            return entries.firstOrNull { it.wire == raw } ?: PENDING
        }
    }
}

@Serializable
data class Modes(val available: List<Mode>, val current: String)

@Serializable
data class Mode(val id: String, val name: String, val description: String? = null)

@Serializable
data class Entry(
    val id: Long,
    val kind: EntryKind,
)

@Serializable(with = EntryKind.Serializer::class)
sealed class EntryKind {
    @Serializable
    data class User(val text: String, val files: Int = 0) : EntryKind()

    @Serializable
    data class Agent(val text: String) : EntryKind()

    @Serializable
    data class Thought(val text: String) : EntryKind()

    @Serializable
    data class Image(
        val author: Author,
        val image: ChatImage,
        val caption: String? = null,
    ) : EntryKind()

    @Serializable
    data class ToolEntry(
        @SerialName("call_id") val callId: String,
        val content: List<ToolContent> = emptyList(),
        val kind: ToolKind = ToolKind.OTHER,
        val locations: List<String> = emptyList(),
        val status: ToolStatus = ToolStatus.PENDING,
        val title: String,
    ) : EntryKind() {
        fun toTool(): Tool = Tool(callId, content, kind, locations, status, title)
    }

    @Serializable
    data class TurnEntry(
        @SerialName("duration_ms") val durationMs: Long,
        val end: TurnEnd,
        val tokens: Tokens? = null,
        @SerialName("ended_ms") val endedMs: Long? = null,
    ) : EntryKind()

    @Serializable
    data class NoticeEntry(
        val answers: List<QuestionAnswer> = emptyList(),
        val details: String? = null,
        val level: NoticeLevel,
        val text: String,
    ) : EntryKind()

    val textValue: String?
        get() = when (this) {
            is User -> text
            is Agent -> text
            is Thought -> text
            is NoticeEntry -> text
            else -> null
        }

    fun appending(more: String): EntryKind? = when (this) {
        is User -> copy(text = text + more)
        is Agent -> copy(text = text + more)
        is Thought -> copy(text = text + more)
        is NoticeEntry -> copy(text = text + more)
        else -> null
    }

    object Serializer : JsonContentPolymorphicSerializer<EntryKind>(EntryKind::class) {
        override fun selectDeserializer(element: JsonElement) =
            when (val t = element.jsonObject["type"]?.jsonPrimitive?.content) {
                "user" -> User.serializer()
                "agent" -> Agent.serializer()
                "thought" -> Thought.serializer()
                "image" -> Image.serializer()
                "tool" -> ToolEntry.serializer()
                "turn" -> TurnEntry.serializer()
                "notice" -> NoticeEntry.serializer()
                else -> throw IllegalArgumentException("Unknown entry type: $t")
            }
    }
}

@Serializable
enum class Author {
    @SerialName("user") USER,
    @SerialName("agent") AGENT,
}

@Serializable
data class ChatImage(
    val data: String,
    @SerialName("mime_type") val mimeType: String,
) {
    companion object {
        /** The most base64 text one image carries, as `MAX_IMAGE_DATA` in `sheprd-chat-protocol`. */
        const val MAX_DATA = 5 * 1024 * 1024
    }
}

@Serializable
data class QuestionAnswer(
    val question: String,
    val answer: String,
) {
    companion object {
        const val MAX_COUNT = 32
        const val MAX_TEXT = 128 * 1024

        fun valid(answers: List<QuestionAnswer>): Boolean {
            if (answers.size > MAX_COUNT) return false
            var bytes = 0
            for (qa in answers) {
                bytes += qa.question.toByteArray(Charsets.UTF_8).size + qa.answer.toByteArray(Charsets.UTF_8).size
                if (bytes > MAX_TEXT) return false
            }
            return true
        }
    }
}

@Serializable
enum class NoticeLevel {
    @SerialName("info") INFO,
    @SerialName("warning") WARNING,
    @SerialName("error") ERROR,
}

data class Tool(
    val callId: String,
    val content: List<ToolContent>,
    val kind: ToolKind,
    val locations: List<String>,
    val status: ToolStatus,
    val title: String,
)

@Serializable(with = ToolKind.Serializer::class)
enum class ToolKind(val wire: String) {
    READ("read"), EDIT("edit"), DELETE("delete"), MOVE("move"), SEARCH("search"),
    EXECUTE("execute"), THINK("think"), FETCH("fetch"), SWITCH_MODE("switch_mode"), OTHER("other");

    object Serializer : KSerializer<ToolKind> {
        override val descriptor = PrimitiveSerialDescriptor("ToolKind", PrimitiveKind.STRING)
        override fun serialize(encoder: Encoder, value: ToolKind) = encoder.encodeString(value.wire)
        override fun deserialize(decoder: Decoder): ToolKind {
            val raw = decoder.decodeString()
            return entries.firstOrNull { it.wire == raw } ?: OTHER
        }
    }
}

@Serializable
enum class ToolStatus {
    @SerialName("pending") PENDING,
    @SerialName("in_progress") IN_PROGRESS,
    @SerialName("completed") COMPLETED,
    @SerialName("failed") FAILED,
}

@Serializable(with = ToolContent.Serializer::class)
sealed class ToolContent {
    @Serializable
    data class Text(val text: String) : ToolContent()

    @Serializable
    data class Diff(val path: String, val old: String? = null, val new: String) : ToolContent()

    @Serializable
    data class Image(val image: ChatImage) : ToolContent()

    @Serializable
    data class Terminal(val id: String) : ToolContent()

    object Serializer : JsonContentPolymorphicSerializer<ToolContent>(ToolContent::class) {
        override fun selectDeserializer(element: JsonElement) =
            when (val t = element.jsonObject["type"]?.jsonPrimitive?.content) {
                "text" -> Text.serializer()
                "diff" -> Diff.serializer()
                "image" -> Image.serializer()
                "terminal" -> Terminal.serializer()
                else -> throw IllegalArgumentException("Unknown tool content type: $t")
            }
    }
}

@Serializable(with = TurnEnd.Serializer::class)
enum class TurnEnd(val wire: String) {
    DONE("done"), CANCELLED("cancelled"), LIMIT("limit"), REFUSED("refused"), FAILED("failed"), OTHER("other");

    object Serializer : KSerializer<TurnEnd> {
        override val descriptor = PrimitiveSerialDescriptor("TurnEnd", PrimitiveKind.STRING)
        override fun serialize(encoder: Encoder, value: TurnEnd) = encoder.encodeString(value.wire)
        override fun deserialize(decoder: Decoder): TurnEnd {
            val raw = decoder.decodeString()
            return entries.firstOrNull { it.wire == raw } ?: OTHER
        }
    }
}

@Serializable
data class Tokens(
    val cached: Long = 0L,
    val input: Long,
    val output: Long,
    val thought: Long = 0L,
    val total: Long,
)

@Serializable
data class Permission(
    @SerialName("call_id") val callId: String? = null,
    val id: Long,
    val options: List<PermissionOption> = emptyList(),
    val question: AskedQuestion? = null,
    val title: String,
) {
    val allowOption: PermissionOption?
        get() = options.firstOrNull { it.kind == PermissionKind.ALLOW_ONCE }
            ?: options.firstOrNull { it.kind == PermissionKind.ALLOW_ALWAYS }
}

@Serializable
data class AskedQuestion(
    val header: String? = null,
    val multiple: Boolean = false,
    val options: List<Option> = emptyList(),
    val text: String,
) {
    @Serializable
    data class Option(
        val label: String,
        val description: String? = null,
    )

    fun answers(chosen: Set<String>, own: String): List<String> {
        val clean = own.trim()
        val labels = options.map { it.label }.filter { it in chosen }
        return if (!multiple) {
            if (clean.isEmpty()) labels.take(1) else listOf(clean)
        } else {
            if (clean.isEmpty()) labels else labels + clean
        }
    }
}

@Serializable
data class PermissionOption(
    val id: String,
    val kind: PermissionKind = PermissionKind.OTHER,
    val name: String,
)

@Serializable(with = PermissionKind.Serializer::class)
enum class PermissionKind(val wire: String) {
    ALLOW_ONCE("allow_once"),
    ALLOW_ALWAYS("allow_always"),
    REJECT_ONCE("reject_once"),
    REJECT_ALWAYS("reject_always"),
    OTHER("other");

    val allows: Boolean get() = this == ALLOW_ONCE || this == ALLOW_ALWAYS

    object Serializer : KSerializer<PermissionKind> {
        override val descriptor = PrimitiveSerialDescriptor("PermissionKind", PrimitiveKind.STRING)
        override fun serialize(encoder: Encoder, value: PermissionKind) = encoder.encodeString(value.wire)
        override fun deserialize(decoder: Decoder): PermissionKind {
            val raw = decoder.decodeString()
            return entries.firstOrNull { it.wire == raw } ?: OTHER
        }
    }
}

@Serializable
data class ConfigOption(
    val id: String,
    val name: String,
    val category: OptionCategory = OptionCategory.OTHER,
    val description: String? = null,
    val kind: OptionKind,
)

@Serializable(with = OptionCategory.Serializer::class)
enum class OptionCategory(val wire: String) {
    MODE("mode"),
    MODEL("model"),
    MODEL_CONFIG("model_config"),
    THOUGHT_LEVEL("thought_level"),
    OTHER("other");

    object Serializer : KSerializer<OptionCategory> {
        override val descriptor = PrimitiveSerialDescriptor("OptionCategory", PrimitiveKind.STRING)
        override fun serialize(encoder: Encoder, value: OptionCategory) = encoder.encodeString(value.wire)
        override fun deserialize(decoder: Decoder): OptionCategory {
            val raw = decoder.decodeString()
            return entries.firstOrNull { it.wire == raw } ?: OTHER
        }
    }
}

@Serializable(with = OptionKind.Serializer::class)
sealed class OptionKind {
    @Serializable
    data class Select(val choices: List<Choice>, val current: String) : OptionKind()

    @Serializable
    data class Toggle(val current: Boolean) : OptionKind()

    object Serializer : JsonContentPolymorphicSerializer<OptionKind>(OptionKind::class) {
        override fun selectDeserializer(element: JsonElement) =
            when (element.jsonObject["type"]?.jsonPrimitive?.content) {
                "toggle" -> Toggle.serializer()
                else -> Select.serializer()
            }
    }
}

@Serializable
data class Choice(
    val id: String,
    val name: String,
    val description: String? = null,
    val group: String? = null,
)

@Serializable
data class AgentActivity(
    @SerialName("call_id") val callId: String,
    val detail: String? = null,
    @SerialName("finished_ms") val finishedMs: Long? = null,
    val kind: AgentActivityKind = AgentActivityKind.OTHER,
    val label: String,
    @SerialName("started_ms") val startedMs: Long,
    val state: AgentActivityState = AgentActivityState.RUNNING,
    val stoppable: Boolean = false,
) {
    val isRunning: Boolean get() = state == AgentActivityState.RUNNING

    val fits: Boolean
        get() = listOfNotNull(callId, label, detail).all { it.toByteArray(Charsets.UTF_8).size <= TEXT_LIMIT }

    companion object {
        const val LIMIT = 32
        const val TEXT_LIMIT = 1024
    }
}

@Serializable(with = AgentActivityKind.Serializer::class)
enum class AgentActivityKind(val wire: String) {
    SUBAGENT("subagent"),
    SHELL("shell"),
    MONITOR("monitor"),
    OTHER("other");

    val section: AgentActivityKind get() = if (this == OTHER) SHELL else this

    object Serializer : KSerializer<AgentActivityKind> {
        override val descriptor = PrimitiveSerialDescriptor("AgentActivityKind", PrimitiveKind.STRING)
        override fun serialize(encoder: Encoder, value: AgentActivityKind) = encoder.encodeString(value.wire)
        override fun deserialize(decoder: Decoder): AgentActivityKind {
            val raw = decoder.decodeString()
            return entries.firstOrNull { it.wire == raw } ?: OTHER
        }
    }
}

@Serializable(with = AgentActivityState.Serializer::class)
enum class AgentActivityState(val wire: String) {
    RUNNING("running"),
    FAILED("failed"),
    KILLED("killed"),
    FINISHED("finished");

    object Serializer : KSerializer<AgentActivityState> {
        override val descriptor = PrimitiveSerialDescriptor("AgentActivityState", PrimitiveKind.STRING)
        override fun serialize(encoder: Encoder, value: AgentActivityState) = encoder.encodeString(value.wire)
        override fun deserialize(decoder: Decoder): AgentActivityState {
            val raw = decoder.decodeString()
            return entries.firstOrNull { it.wire == raw } ?: FINISHED
        }
    }
}

@Serializable
data class Harnesses(
    val available: List<String> = emptyList(),
    val current: String? = null,
)

@Serializable
data class Brief(
    val entry: Long,
    val from: String? = null,
) {
    val fromName: String? get() = from?.takeIf { it.isNotEmpty() }?.let { AgentMark.displayName(it) }

    companion object {
        const val LIMIT = 16
    }
}

@Serializable
data class ChatPullRequest(
    val actions: List<Action> = emptyList(),
    val number: Long,
    val repo: String,
    val url: String = "https://github.com/$repo/pull/$number",
) {
    val ownerAndName: Pair<String, String>?
        get() {
            val parts = repo.split("/")
            return if (parts.size == 2 && parts[0].isNotEmpty() && parts[1].isNotEmpty()) parts[0] to parts[1] else null
        }

    fun isSameAs(other: ChatPullRequest): Boolean =
        number == other.number && repo.equals(other.repo, ignoreCase = true)

    @Serializable(with = Action.Serializer::class)
    enum class Action(val wire: String) {
        CREATED("created"), PUSHED("pushed"), EDITED("edited"), COMMENTED("commented"),
        REVIEWED("reviewed"), READY("ready"), MERGED("merged"), CLOSED("closed"),
        REOPENED("reopened"), VIEWED("viewed"), OTHER("other");

        object Serializer : KSerializer<Action> {
            override val descriptor = PrimitiveSerialDescriptor("ChatPullRequestAction", PrimitiveKind.STRING)
            override fun serialize(encoder: Encoder, value: Action) = encoder.encodeString(value.wire)
            override fun deserialize(decoder: Decoder): Action {
                val raw = decoder.decodeString()
                return entries.firstOrNull { it.wire == raw } ?: OTHER
            }
        }
    }

    companion object {
        const val LIMIT = 64
        private val PAGE = Regex("https://github\\.com/([^/]+/[^/]+)/pull/([1-9][0-9]*)")

        /** The pull request a page on github.com shows; null for any other address. */
        fun ofPage(page: String): ChatPullRequest? {
            val (repo, number) = PAGE.matchEntire(page)?.destructured ?: return null
            return ChatPullRequest(number = number.toLongOrNull() ?: return null, repo = repo)
        }
    }
}
