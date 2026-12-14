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

/**
 * Snapshot of one paired computer: `GET /api/v2/home` and live socket `home` event.
 * Matches `crates/sheprd-remote-control/src/native/model.rs`.
 */
@Serializable
data class Home(
    val api: Int? = null,
    val computer: String,
    val fingerprint: String,
    val github: Boolean? = null,
    val connected: Boolean,
    val waiting: Int,
    val load: Load? = null,
    val working: Int? = null,
    val version: String? = null,
    val workspaces: List<Workspace> = emptyList(),
    val tags: Tags? = null,
    @SerialName("shortcuts_ms") val shortcutsMs: Long? = null,
    /** What the last workspace a phone made here was made with; null until one is, and from older computers. */
    @SerialName("recent_workspace") val recentWorkspace: RecentWorkspace? = null,
    @SerialName("github_hosts") val githubHosts: List<GitHubAccount>? = null,
    val machines: List<Machine> = emptyList(),
    val displays: List<Display> = emptyList(),
    /** Secrets that commands run in chats there ask for; older computers leave them out. */
    val secrets: List<Secret> = emptyList(),
    val simulators: List<Simulator> = emptyList(),
    @SerialName("recap_seen") val recapSeen: Long? = null,
) {
    val needsUpdate: Boolean get() = (api ?: 0) < REQUIRED_API

    fun machineFor(pane: String, workspaceId: String?): Machine? =
        machines.firstOrNull { pane in it.panes }
            ?: workspaceId?.let { ws -> machines.firstOrNull { ws in it.workspaces } }

    fun displayFor(pane: String): Display? =
        displays.firstOrNull { pane in it.panes }

    fun liveTargetFor(pane: String, workspaceId: String?): Machine? =
        machines.firstOrNull { pane in it.panes }
            ?: displayFor(pane)?.asLiveMachine()
            ?: workspaceId?.let { ws -> machines.firstOrNull { ws in it.workspaces } }

    @Serializable
    data class Machine(
        val name: String,
        val os: String,
        val state: String,
        val host: String? = null,
        @SerialName("host_id") val hostId: String? = null,
        val panes: List<String> = emptyList(),
        val workspaces: List<String> = emptyList(),
        @SerialName("action_seq") val actionSeq: Long = 0L,
        @SerialName("last_action") val lastAction: String? = null,
        val displayId: String? = null,
    ) {
        val isRunning: Boolean get() = state == "running" || state == "ready" || state == "device"
        val isAndroid: Boolean get() = os == "android"
    }

    @Serializable
    data class Display(
        val id: String,
        val target: String,
        val kind: String,
        val label: String,
        val state: String,
        val host: String? = null,
        @SerialName("host_id") val hostId: String? = null,
        val model: String? = null,
        val panes: List<String> = emptyList(),
        @SerialName("action_seq") val actionSeq: Long = 0L,
        @SerialName("last_action") val lastAction: String? = null,
    ) {
        val isAndroid: Boolean get() = kind == "android_device"
        val isOnline: Boolean get() = state == "device" || state == "ready"

        fun asLiveMachine(): Machine = Machine(
            name = label,
            os = if (isAndroid) "android" else "desktop",
            state = state,
            host = host,
            hostId = hostId,
            panes = panes,
            workspaces = emptyList(),
            actionSeq = actionSeq,
            lastAction = lastAction,
            displayId = id,
        )
    }

    /** A secret `sheprd modal secret` asks for in the chat in [pane], which no transcript shows. */
    @Serializable
    data class Secret(
        val id: String,
        val pane: String,
        val key: String,
        val dest: String,
        val title: String,
    )

    @Serializable
    data class Tags(
        val tags: List<String>,
        @SerialName("updated_ms") val updatedMs: Long,
    )

    @Serializable
    data class Load(
        val cores: Int? = null,
        val cpu: Int,
        @SerialName("load5_tenths") val load5Tenths: Int? = null,
        val memory: Int,
    )

    @Serializable
    data class GitHubAccount(
        val host: String,
        val login: String? = null,
    )

    @Serializable
    data class GitHubRepository(
        val host: String = "github.com",
        val owner: String,
        @SerialName("repo") val name: String,
        val branch: String? = null,
        val head: String? = null,
        @SerialName("head_owner") val headOwner: String? = null,
    ) {
        val fullName: String get() = "$owner/$name"
    }

    @Serializable
    data class Browser(val tab: String, val title: String, val kind: String, val url: String? = null, val live: Boolean = false)

    @Serializable
    data class Workspace(
        val id: String,
        val label: String,
        val labels: List<String>? = null,
        val branch: String? = null,
        val cwd: String,
        val worktree: Worktree? = null,
        val session: String? = null,
        @SerialName("pull_request") val pullRequest: PullRequest? = null,
        @SerialName("unopened_commits") val unopenedCommits: Int? = null,
        val uncommitted: Boolean? = null,
        val chats: List<ChatRow> = emptyList(),
        val terminals: List<TerminalRow> = emptyList(),
        val browsers: List<Browser> = emptyList(),
        val github: GitHubRepository? = null,
    ) {
        val merged: Boolean get() = pullRequest?.tone == PullRequest.Tone.MERGED

        val asking: Boolean
            get() = chats.any { it.summary?.question != null } ||
                chats.any { it.status == AgentStatus.BLOCKED } ||
                terminals.any { it.agent?.status == AgentStatus.BLOCKED }

        val status: AgentStatus?
            get() {
                val statuses = chats.map { it.status } + terminals.mapNotNull { it.agent?.status }
                return when {
                    asking || AgentStatus.BLOCKED in statuses -> AgentStatus.BLOCKED
                    AgentStatus.WORKING in statuses -> AgentStatus.WORKING
                    AgentStatus.DONE in statuses -> AgentStatus.DONE
                    AgentStatus.IDLE in statuses -> AgentStatus.IDLE
                    statuses.isNotEmpty() -> AgentStatus.UNKNOWN
                    else -> null
                }
            }

        /** Agent-specific labels first, followed by workspace labels, deduplicated case-insensitively. */
        fun rowLabels(agent: List<String>?): List<String> {
            val seen = HashSet<String>()
            return ((agent.orEmpty()) + (labels.orEmpty())).filter { seen.add(it.lowercase()) }
        }

        /**
         * Multi-token search matcher for choosing an existing worktree in the
         * Share Sheet. Searches worktree name, branch, repository name, path,
         * labels, and PR numbers (e.g. `2048`, `#2048`, `pr#2048`, `pr 2048`).
         */
        fun matchesShareQuery(query: String): Boolean {
            val tokens = query.trim().lowercase().split(Regex("\\s+")).filter { it.isNotEmpty() }
            if (tokens.isEmpty()) return true
            val haystack = buildList {
                add(label.lowercase())
                add(cwd.lowercase())
                branch?.takeIf { it.isNotEmpty() }?.let { add(it.lowercase()) }
                worktree?.label?.takeIf { it.isNotEmpty() }?.let { add(it.lowercase()) }
                labels.orEmpty().filter { it.isNotEmpty() }.forEach { add(it.lowercase()) }
                pullRequest?.number?.let { num ->
                    val digits = num.toString()
                    add(digits)
                    add("#$digits")
                    add("pr$digits")
                    add("pr#$digits")
                    add("pr")
                }
            }
            return tokens.all { token -> haystack.any { it.contains(token) } }
        }
    }

    @Serializable
    data class Worktree(
        val key: String,
        val label: String,
        @SerialName("is_linked_worktree") val linked: Boolean,
    )

    @Serializable
    data class PullRequest(
        val number: Long,
        val url: String,
        val tone: Tone,
        val title: String = "",
    ) {
        @Serializable(with = Tone.Serializer::class)
        enum class Tone(val wire: String, val label: String) {
            ATTENTION("attention", "needs attention"),
            HELD("held", "blocked or behind"),
            MERGED("merged", "merged"),
            QUEUED("queued", "queued to merge"),
            READY("ready", "ready to merge"),
            WAITING("waiting", "checks or review pending"),
            OTHER("other", "draft");

            object Serializer : KSerializer<Tone> {
                override val descriptor = PrimitiveSerialDescriptor("PullRequestTone", PrimitiveKind.STRING)
                override fun serialize(encoder: Encoder, value: Tone) = encoder.encodeString(value.wire)
                override fun deserialize(decoder: Decoder): Tone {
                    val raw = decoder.decodeString()
                    return entries.firstOrNull { it.wire == raw } ?: OTHER
                }
            }
        }
    }

    @Serializable
    data class ChatRow(
        val pane: String,
        val tab: String,
        val title: String,
        val labels: List<String>? = null,
        val agent: String? = null,
        val status: AgentStatus = AgentStatus.UNKNOWN,
        val favorite: Boolean? = null,
        val unread: Boolean? = null,
        /** The terminal backend its pane runs on (`herdr`, `herdr-core`, `tmux`); absent from older computers. */
        val backend: String? = null,
        val summary: Summary? = null,
        @SerialName("label_target") val labelTarget: String? = null,
    ) {
        /** The backend as the desktop names it, such as `Herdr 2`; one this app does not know shows as sent. */
        val backendName: String?
            get() = when (backend) {
                null -> null
                "herdr" -> "Herdr 1"
                "herdr-core" -> "Herdr 2"
                else -> backend
            }
    }

    @Serializable
    data class Summary(
        val inbox: ChatInbox? = null,
        val connected: Boolean = false,
        val status: TranscriptStatus = TranscriptStatus.Starting,
        /** Where the chat stands; absent from older computers, which only send [status] and [question]. */
        val standing: Standing? = null,
        val question: Permission? = null,
        val questions: Int = 0,
        @SerialName("last_text") val lastText: String? = null,
        @SerialName("first_prompt") val firstPrompt: String? = null,
        @SerialName("row_summary") val rowSummary: RowSummary? = null,
        @SerialName("turn_started_ms") val turnStartedMs: Long? = null,
        @SerialName("last_turn_ended_ms") val lastTurnEndedMs: Long? = null,
        @SerialName("usage_percent") val usagePercent: Int? = null,
        /** Work its agent started that runs on past its turn, such as a background shell. */
        val running: Int = 0,
        val epoch: String? = null,
    )

    /** What a chat is doing, or needs from the person, as the computer reads its transcript. */
    @Serializable(with = Standing.Serializer::class)
    enum class Standing(val wire: String) {
        STARTING("starting"),
        IDLE("idle"),
        WORKING("working"),
        ASKING("asking"),
        SIGN_IN("sign_in"),
        FAILED("failed"),
        EXITED("exited"),

        /** One a newer computer added; a row reads the status instead. */
        OTHER("");

        object Serializer : KSerializer<Standing> {
            override val descriptor = PrimitiveSerialDescriptor("Standing", PrimitiveKind.STRING)
            override fun serialize(encoder: Encoder, value: Standing) = encoder.encodeString(value.wire)
            override fun deserialize(decoder: Decoder): Standing {
                val raw = decoder.decodeString()
                return entries.firstOrNull { it.wire == raw } ?: OTHER
            }
        }
    }

    @Serializable(with = RowSummary.Serializer::class)
    sealed class RowSummary {
        @Serializable
        data class Ready(val text: String, @SerialName("at_ms") val atMs: Long? = null) : RowSummary()

        @Serializable
        data object Pending : RowSummary()

        @Serializable
        data class Failed(val reason: String, @SerialName("at_ms") val atMs: Long? = null) : RowSummary()

        @Serializable
        data object Other : RowSummary()

        object Serializer : JsonContentPolymorphicSerializer<RowSummary>(RowSummary::class) {
            override fun selectDeserializer(element: JsonElement) = when (element.jsonObject["state"]?.jsonPrimitive?.content) {
                "ready" -> Ready.serializer()
                "pending" -> Pending.serializer()
                "failed" -> Failed.serializer()
                else -> Other.serializer()
            }
        }
    }

    @Serializable
    data class TerminalRow(
        val tab: String,
        val label: String,
        val cwd: String? = null,
        val zoomed: Boolean = false,
        val actions: List<String>? = null,
        val panes: List<Pane> = emptyList(),
        val agent: DetectedAgent? = null,
        val convert: ConvertOffer? = null,
    ) {
        val firstPane: Pane? get() = panes.firstOrNull { it.focused } ?: panes.firstOrNull()
        val agentPane: Pane? get() = agent?.pane?.let { id -> panes.firstOrNull { it.pane == id } } ?: firstPane

        fun offers(action: String): Boolean = actions?.contains(action) ?: true

        @Serializable
        data class ConvertOffer(
            val agent: String,
            val pane: String,
        )

        @Serializable
        data class Pane(
            val pane: String,
            val label: String? = null,
            val cwd: String? = null,
            val focused: Boolean = false,
            val job: Job? = null,
        )

        @Serializable(with = Job.Serializer::class)
        sealed class Job {
            @Serializable
            data object Idle : Job()

            @Serializable
            data class Running(val command: String) : Job()

            @Serializable
            data object Other : Job()

            object Serializer : JsonContentPolymorphicSerializer<Job>(Job::class) {
                override fun selectDeserializer(element: JsonElement) =
                    when (element.jsonObject["state"]?.jsonPrimitive?.content) {
                        "idle" -> Idle.serializer()
                        "running" -> Running.serializer()
                        else -> Other.serializer()
                    }
            }
        }

        @Serializable
        data class DetectedAgent(
            val name: String? = null,
            val status: AgentStatus = AgentStatus.UNKNOWN,
            val labels: List<String>? = null,
            val pane: String? = null,
            val title: String? = null,
            @SerialName("changed_ms") val changedMs: Long? = null,
            val preview: String? = null,
            val transcript: Boolean? = null,
            val favorite: Boolean? = null,
            val unread: Boolean? = null,
            @SerialName("label_target") val labelTarget: String? = null,
        ) {
            val opensAsChat: Boolean get() = transcript == true && pane != null
        }
    }

    @Serializable(with = AgentStatus.Serializer::class)
    enum class AgentStatus(val wire: String, val label: String) {
        UNKNOWN("unknown", "Unknown"),
        IDLE("idle", "Idle"),
        WORKING("working", "Working"),
        BLOCKED("blocked", "Needs you"),
        DONE("done", "Done");

        object Serializer : KSerializer<AgentStatus> {
            override val descriptor = PrimitiveSerialDescriptor("AgentStatus", PrimitiveKind.STRING)
            override fun serialize(encoder: Encoder, value: AgentStatus) = encoder.encodeString(value.wire)
            override fun deserialize(decoder: Decoder): AgentStatus {
                val raw = decoder.decodeString()
                return entries.firstOrNull { it.wire == raw } ?: UNKNOWN
            }
        }
    }

    companion object {
        const val REQUIRED_API = 1
    }
}

/** Options for starting a new workspace, project, or chat (`GET /api/v2/new`). */
@Serializable
data class OptionChoice(
    val id: String,
    val name: String,
    val description: String? = null,
)

@Serializable
data class AgentChoice(
    val id: String,
    val name: String,
    val models: List<OptionChoice> = emptyList(),
    @SerialName("model_option") val modelOption: String? = null,
    @SerialName("default_model") val defaultModel: String? = null,
    @SerialName("thought_levels") val thoughtLevels: List<OptionChoice> = emptyList(),
    @SerialName("thought_option") val thoughtOption: String? = null,
    @SerialName("default_thought") val defaultThought: String? = null,
    val modes: List<OptionChoice> = emptyList(),
    @SerialName("mode_option") val modeOption: String? = null,
    @SerialName("default_mode") val defaultMode: String? = null,
)

@Serializable
data class ChatStart(
    val mode: String? = null,
    val option: String? = null,
    @SerialName("auto_accept") val autoAccept: Boolean = false,
    val model: String? = null,
    @SerialName("model_option") val modelOption: String? = null,
    @SerialName("thought_level") val thoughtLevel: String? = null,
    @SerialName("thought_option") val thoughtOption: String? = null,
)

enum class WorktreeBackend(val wire: String, val label: String) {
    HERDR("herdr", "Herdr"), CORE("herdr-core", "Herdr"), T3("t3code", "T3 Code"), TMUX("tmux", "tmux"),
}

@Serializable
data class NewOptions(
    val agents: List<AgentChoice> = emptyList(),
    /** The computer's home folder, for a chat outside any project; null from one too old to tell. */
    val home: String? = null,
    val recent: List<String> = emptyList(),
    val roots: List<Root> = emptyList(),
    val backends: List<String> = emptyList(),
    val terminals: List<String> = emptyList(),
    @SerialName("issue_tasks") val issueTasks: Boolean = false,
) {
    // One Herdr segment, with the actual wire value the host should launch.
    val offeredBackends: List<WorktreeBackend>
        get() {
            val hasCore = WorktreeBackend.CORE.wire in backends
            return WorktreeBackend.entries.filter {
                it.wire in backends && !(it == WorktreeBackend.HERDR && hasCore)
            }
        }

    fun backend(preferred: String?): WorktreeBackend? {
        val offered = offeredBackends
        return offered.firstOrNull { it.wire == preferred } ?: offered.firstOrNull()
    }

    /** Only a Herdr 2 terminal can take shared text. Pictures always need a chat. */
    fun shareTerminals(backend: WorktreeBackend?, hasPictures: Boolean): List<String> =
        if (backend == WorktreeBackend.CORE && !hasPictures) terminals else emptyList()

    @Serializable
    data class Root(
        val path: String,
        val folders: List<String> = emptyList(),
    )

    /** Every folder offered, recent ones first, deduplicated (matches iOS `NewOptions.folders`). */
    val folders: List<String>
        get() {
            val seen = LinkedHashSet<String>()
            seen.addAll(recent)
            roots.forEach { seen.addAll(it.folders) }
            return seen.toList()
        }

    /** Project root directories offered for `POST /api/v2/projects`. */
    val rootPaths: List<String> get() = roots.map { it.path }

    fun agent(preferring: String): AgentChoice? = agent(listOf(preferring))

    /** Keeps the first offered agent named in [preferring], skipping blank/null entries, else the first available one. */
    fun agent(preferring: List<String?>): AgentChoice? {
        for (id in preferring) {
            if (!id.isNullOrBlank()) {
                agents.firstOrNull { it.id == id }?.let { return it }
            }
        }
        return agents.firstOrNull()
    }

    /** The agent a new workspace starts with: [chosen], else the last workspace's, else the last one started. */
    fun startingAgent(chosen: String?, recent: RecentWorkspace.Made?, recentAgent: String): AgentChoice? =
        agent(listOf(chosen, recent?.workspace?.agent, recentAgent, "claude"))
}

@Serializable
data class NewSources(
    val branches: List<String> = emptyList(),
    val checkouts: List<Checkout> = emptyList(),
    val repository: Repository? = null,
    val bases: List<Base> = emptyList(),
) {
    @Serializable
    data class Base(val name: String, val commit: String) {
        val label get() = "$name · ${commit.take(8)}"
    }

    @Serializable
    data class Checkout(
        val path: String,
        val branch: String? = null,
    )

    @Serializable
    data class Repository(
        val host: String,
        val owner: String,
        val repo: String,
    )
}

/** `POST /api/v2/projects`: initialize or clone a project under an offered [root]. */
@Serializable
data class NewProjectRequest(
    val root: String,
    val name: String,
    val clone: String? = null,
)

/** `POST /api/v2/workspaces`: open a workspace in [cwd], on a worktree when [branch] is non-empty or [source] is set. */
@Serializable
data class NewWorkspaceRequest(
    val cwd: String,
    val branch: String = "",
    val agent: String,
    val prompt: String = "",
    val attachments: List<String> = emptyList(),
    val start: ChatStart? = null,
    val session: String? = null,
    val title: String? = null,
    val source: Source? = null,
    val opens: String? = null,
    /** A workspace of its own even when one is already in [cwd], for a chat outside any project. */
    val separate: Boolean = false,
    /** What a finder chat looks through ([AskAgent]); an older computer ignores it. */
    val find: Find? = null,
    val backend: String? = null,
    val base: String? = null,
    val terminal: String? = null,
    val task: IssueTask? = null,
) {
    /** Keep the checkout budget, then allow 90s for agent readiness and 30s for delivery and polling. */
    val shareCreationTimeoutMs: Long
        get() = if (terminal != null && prompt.isNotBlank()) 210_000L else 90_000L

    @Serializable
    data class IssueTask(val repository: String, val number: Long, val request: String) {
        val creationId: String get() = "t$request"
    }

    @Serializable
    data class Source(
        val kind: String,
        val number: Int? = null,
        val head: String? = null,
        @SerialName("head_owner") val headOwner: String? = null,
        val path: String? = null,
    ) {
        companion object {
            fun pull(number: Int, head: String, headOwner: String? = null) =
                Source(kind = "pull", number = number, head = head, headOwner = headOwner)

            fun checkout(path: String) = Source(kind = "checkout", path = path)
        }
    }

    companion object {
        /** Keep namespaces and case, replacing characters the computer refuses. */
        fun branchText(text: String): String = buildString {
            for (ch in text.take(200)) {
                val next = if (ch in 'a'..'z' || ch in 'A'..'Z' || ch in '0'..'9' || ch in "_./-") ch else '-'
                if (isEmpty() && next in "-./") continue
                if (next == '/' && lastOrNull() == '/') continue
                if (next == '.' && (lastOrNull() == '.' || lastOrNull() == '/')) continue
                append(next)
            }
        }

        fun plausibleBranch(branch: String): Boolean =
            branch.isNotBlank() && !branch.endsWith("/") && !branch.endsWith(".") && !branch.endsWith(".lock")

        fun proposedBranch(seed: Long = kotlin.random.Random.nextLong()): String =
            BranchProposal.generate(seed)
    }
}

@Serializable
data class NewChatRequest(
    val agent: String,
    val prompt: String = "",
    val attachments: List<String> = emptyList(),
    val start: ChatStart? = null,
)

@Serializable
data class CreationAccepted(
    val id: String,
    val step: String,
)

@Serializable
data class CreationStatus(
    val step: String,
    @SerialName("elapsed_ms") val elapsedMs: Long = 0,
    val created: Created? = null,
    val error: String? = null,
)

@Serializable
data class Created(
    val workspace: String? = null,
    val pane: String? = null,
    val prompted: Boolean = false,
    val started: Boolean? = null,
)

/** Git changes & diff models (`GET /api/v2/workspaces/{id}/changes`). */
enum class ChangeScope(val wire: String, val label: String) {
    UNCOMMITTED("uncommitted", "Uncommitted"),
    BRANCH("branch", "Branch"),
}

@Serializable(with = DiffShown.Serializer::class)
enum class DiffShown(val wire: String) {
    TEXT("text"),
    BINARY("binary"),
    TOO_LARGE("too_large"),
    UNREADABLE("unreadable");

    val note: String?
        get() = when (this) {
            TEXT -> null
            BINARY -> "This is a binary file, so there are no lines to show."
            TOO_LARGE -> "This file's change is too large to show on a phone."
            UNREADABLE -> "Sheprd could not read this file's change."
        }

    object Serializer : KSerializer<DiffShown> {
        override val descriptor = PrimitiveSerialDescriptor("DiffShown", PrimitiveKind.STRING)
        override fun serialize(encoder: Encoder, value: DiffShown) = encoder.encodeString(value.wire)
        override fun deserialize(decoder: Decoder): DiffShown {
            val raw = decoder.decodeString()
            return entries.firstOrNull { it.wire == raw } ?: UNREADABLE
        }
    }
}

@Serializable
data class ChangedFile(
    val path: String,
    @SerialName("old_path") val oldPath: String? = null,
    val status: String = "modified",
    val added: Int? = null,
    val removed: Int? = null,
    val shown: DiffShown = DiffShown.TEXT,
)

@Serializable
data class ChangeList(
    val total: Int = 0,
    val base: String? = null,
    val files: List<ChangedFile> = emptyList(),
)

@Serializable
data class DiffLine(
    val kind: Kind = Kind.CONTEXT,
    val old: Int? = null,
    val new: Int? = null,
    val text: String = "",
) {
    @Serializable(with = Kind.Serializer::class)
    enum class Kind(val wire: String) {
        HUNK("hunk"),
        CONTEXT("context"),
        ADDED("added"),
        REMOVED("removed"),
        META("meta");

        object Serializer : KSerializer<Kind> {
            override val descriptor = PrimitiveSerialDescriptor("DiffLineKind", PrimitiveKind.STRING)
            override fun serialize(encoder: Encoder, value: Kind) = encoder.encodeString(value.wire)
            override fun deserialize(decoder: Decoder): Kind {
                val raw = decoder.decodeString()
                return entries.firstOrNull { it.wire == raw } ?: META
            }
        }
    }

    val mark: String
        get() = when (kind) {
            Kind.ADDED -> "+"
            Kind.REMOVED -> "-"
            Kind.CONTEXT -> " "
            Kind.HUNK, Kind.META -> ""
        }
}

@Serializable
data class FileDiff(
    val path: String,
    val shown: DiffShown = DiffShown.TEXT,
    val lines: List<DiffLine> = emptyList(),
    val truncated: Boolean = false,
) {
    val note: String?
        get() = shown.note ?: when {
            truncated -> "This change is too large to show in full. The rest is on the computer."
            lines.isEmpty() -> "No text changes to show. The file may be empty, renamed, or have different permissions."
            else -> null
        }
}

@Serializable
data class PullRequestCheck(
    val name: String,
    val state: State = State.PENDING,
    val job: Long? = null,
    val url: String? = null,
) {
    @Serializable(with = State.Serializer::class)
    enum class State(val wire: String) {
        PASSED("passed"),
        FAILED("failed"),
        PENDING("pending"),
        SKIPPED("skipped");

        object Serializer : KSerializer<State> {
            override val descriptor = PrimitiveSerialDescriptor("PullRequestCheckState", PrimitiveKind.STRING)
            override fun serialize(encoder: Encoder, value: State) = encoder.encodeString(value.wire)
            override fun deserialize(decoder: Decoder): State {
                val raw = decoder.decodeString()
                return entries.firstOrNull { it.wire == raw } ?: PENDING
            }
        }
    }

    val failed: Boolean get() = state == State.FAILED
    val passed: Boolean get() = state == State.PASSED || state == State.SKIPPED
    val running: Boolean get() = state == State.PENDING
}

@Serializable
data class PullRequestChecks(
    val number: Long? = null,
    val checks: List<PullRequestCheck> = emptyList(),
) {
    val failing: List<PullRequestCheck> get() = checks.filter { it.failed }
}

@Serializable
data class CheckLogExcerpt(
    val job: Long? = null,
    val name: String? = null,
    val excerpt: String = "",
)

@Serializable
data class ComputerUpdate(
    val state: String = "current",
    val current: String? = null,
    val available: String? = null,
    val message: String? = null,
)

@Serializable
data class SearchAnswer(
    val hits: List<SearchHit> = emptyList(),
) {
    @Serializable
    data class SearchHit(
        val pane: String,
        val workspace: String,
        val title: String,
        val snippet: String,
        @SerialName("entry_id") val entryId: Long? = null,
    )
}
