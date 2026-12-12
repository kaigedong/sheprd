package org.sheprd.github

import kotlinx.serialization.Serializable
import org.sheprd.model.Home
import org.sheprd.model.TextShortcut

/**
 * Untrusted remote GitHub text hygiene, matching `ios/SheprdRemoteCore/Sources/SheprdGitHub/`.
 * Strips ASCII control and Unicode bidirectional override characters and enforces bounds.
 */
object GitHubTextSanitizer {
    private const val MAX_NAME_LEN = 100
    const val MAX_TITLE_LEN = 512
    const val MAX_LABEL_LEN = 64
    const val MAX_BODY_LEN = 65_536
    const val MAX_COMMENT_LEN = 32_768
    const val MAX_CROSS_REF_TITLE_LEN = 256

    private fun isBidiControl(ch: Char): Boolean =
        ch in '\u202A'..'\u202E' ||
            ch in '\u2066'..'\u2069' ||
            ch == '\u200E' ||
            ch == '\u200F' ||
            ch == '\u061C'

    /** Single-line clean: removes control chars and bidi overrides, normalizes line breaks to spaces, trims. */
    fun cleanLine(raw: String, limit: Int = MAX_TITLE_LEN): String {
        val sb = StringBuilder(raw.length.coerceAtMost(limit))
        for (ch in raw) {
            if (sb.length >= limit) break
            if (isBidiControl(ch)) continue
            val code = ch.code
            when {
                ch == '\n' || ch == '\r' || ch == '\t' -> sb.append(' ')
                code < 0x20 || code == 0x7F -> continue
                else -> sb.append(ch)
            }
        }
        return sb.toString().trim()
    }

    /** Multi-line clean for Markdown bodies/comments: preserves newlines and tabs, removes other controls and bidi. */
    fun cleanBody(raw: String, limit: Int = MAX_BODY_LEN): String {
        val sb = StringBuilder(raw.length.coerceAtMost(limit))
        for (ch in raw) {
            if (sb.length >= limit) break
            if (isBidiControl(ch)) continue
            val code = ch.code
            if (code == 0x7F || (code < 0x20 && ch != '\n' && ch != '\r' && ch != '\t')) continue
            sb.append(ch)
        }
        return sb.toString().trim()
    }

    /** Validates a GitHub login, owner, or repository name segment. */
    fun validName(raw: String?): String? {
        if (raw.isNullOrBlank()) return null
        val trimmed = raw.trim()
        if (trimmed.length > MAX_NAME_LEN || trimmed == "." || trimmed == "..") return null
        if (!trimmed.all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it == '_' || it == '-' || it == '.' }) {
            return null
        }
        return trimmed
    }

    /** Accepts only `https://` URLs free of whitespace and control characters. */
    fun validHttpsUrl(raw: String?): String? {
        if (raw.isNullOrBlank()) return null
        val trimmed = raw.trim()
        if (!trimmed.startsWith("https://", ignoreCase = true)) return null
        if (trimmed.any { it.isWhitespace() || it.code < 0x20 || it.code == 0x7F || isBidiControl(it) }) return null
        return trimmed
    }

    /** Normalizes a 6-digit GitHub label hex color (without `#`), or null if invalid. */
    fun validHexColor(raw: String?): String? {
        if (raw.isNullOrBlank()) return null
        val trimmed = raw.removePrefix("#")
        if (trimmed.length != 6) return null
        if (!trimmed.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' }) return null
        return trimmed.lowercase()
    }

    /**
     * Lowercase ASCII letters and digits, every other run collapsed to a single dash,
     * up to [limit] characters, matching desktop & iOS `RepositoryItem.slug`.
     */
    fun slug(text: String, limit: Int = 60): String {
        val sb = StringBuilder(limit)
        var lastWasDash = false
        for (ch in text) {
            if (sb.length >= limit) break
            if (ch in 'a'..'z' || ch in 'A'..'Z' || ch in '0'..'9') {
                sb.append(ch.lowercaseChar())
                lastWasDash = false
            } else if (!lastWasDash && sb.isNotEmpty()) {
                sb.append('-')
                lastWasDash = true
            }
        }
        while (sb.isNotEmpty() && sb[sb.length - 1] == '-') {
            sb.deleteCharAt(sb.length - 1)
        }
        return sb.toString()
    }

    /** Validates a GraphQL opaque node ID (non-empty ASCII printable without whitespace). */
    fun validNodeId(raw: String?): String {
        if (raw.isNullOrBlank() || raw.length > 128) return ""
        if (!raw.all { it.code in 0x21..0x7E }) return ""
        return raw
    }
}

@Serializable
data class GitHubIssueLabel(
    val name: String,
    val color: String? = null,
) {
    val validColor: String? get() = GitHubTextSanitizer.validHexColor(color)
}

@Serializable
enum class GitHubIssueState {
    OPEN,
    CLOSED,
    UNKNOWN;

    companion object {
        fun fromWire(raw: String?): GitHubIssueState = when (raw?.uppercase()) {
            "OPEN" -> OPEN
            "CLOSED" -> CLOSED
            else -> UNKNOWN
        }
    }
}

@Serializable
enum class GitHubIssueStateReason {
    COMPLETED,
    NOT_PLANNED,
    REOPENED,
    DUPLICATE,
    NONE;

    companion object {
        fun fromWire(raw: String?): GitHubIssueStateReason = when (raw?.uppercase()) {
            "COMPLETED" -> COMPLETED
            "NOT_PLANNED" -> NOT_PLANNED
            "REOPENED" -> REOPENED
            "DUPLICATE" -> DUPLICATE
            else -> NONE
        }
    }
}

@Serializable
data class GitHubIssueSummary(
    val host: String = "github.com",
    val owner: String,
    val repo: String,
    val number: Long,
    val title: String,
    val url: String = "",
    val state: GitHubIssueState = GitHubIssueState.OPEN,
    val stateReason: GitHubIssueStateReason = GitHubIssueStateReason.NONE,
    val author: String? = null,
    val assignees: List<String> = emptyList(),
    val labels: List<GitHubIssueLabel> = emptyList(),
    val commentCount: Int = 0,
    val updatedAt: String = "",
    val isAssignedToMe: Boolean = false,
    val isCreatedByMe: Boolean = false,
) {
    val id: String get() = "$host/$owner/$repo#$number".lowercase()
    val fullRepo: String get() = "$owner/$repo"
    val webUrl: String get() = url.ifBlank { "https://$host/$owner/$repo/issues/$number" }

    /** GitHub's "create a branch" name for an issue, matching desktop & iOS. */
    val issueBranch: String
        get() {
            val slug = GitHubTextSanitizer.slug(title, limit = 60)
            return if (slug.isEmpty()) "$number" else "$number-$slug"
        }
}

@Serializable
data class IssueFilter(
    val states: Set<State> = openStates,
    val scope: Scope = Scope.ALL,
    val repository: String? = null,
    val contributedOnly: Boolean = true,
) {
    @Serializable
    enum class State(val label: String) {
        OPEN("Open"),
        CLOSED("Closed");

        companion object {
            fun of(issue: GitHubIssueSummary): State? = when (issue.state) {
                GitHubIssueState.OPEN -> OPEN
                GitHubIssueState.CLOSED -> CLOSED
                GitHubIssueState.UNKNOWN -> null
            }
        }
    }

    @Serializable
    enum class Scope(val label: String, val sectionTitle: String) {
        ALL("All Recent", "Recent"),
        ASSIGNED("Assigned to Me", "Assigned to me"),
        CREATED("Created by Me", "Created by me"),
    }

    val effectiveStates: Set<State> get() = states.ifEmpty { openStates }
    val normalizedRepository: String? get() = repository?.trim()?.lowercase()?.takeIf { it.isNotEmpty() }

    val isStandard: Boolean
        get() = effectiveStates == openStates &&
            scope == Scope.ALL &&
            normalizedRepository == null &&
            contributedOnly

    fun lists(issue: GitHubIssueSummary): Boolean {
        val state = State.of(issue) ?: return false
        if (state !in effectiveStates) return false
        when (scope) {
            Scope.ALL -> Unit
            Scope.ASSIGNED -> if (!issue.isAssignedToMe) return false
            Scope.CREATED -> if (!issue.isCreatedByMe) return false
        }
        val repoFilter = normalizedRepository ?: return true
        val name = issue.fullRepo.lowercase()
        return name == repoFilter || name.startsWith("$repoFilter/")
    }

    fun togglingState(state: State): IssueFilter {
        val current = effectiveStates
        val next = if (state in current) {
            if (current.size <= 1) current else current - state
        } else {
            current + state
        }
        return copy(states = next)
    }

    companion object {
        val openStates: Set<State> = setOf(State.OPEN)
    }
}

enum class IssueSort(val label: String) {
    UPDATED("Recently Updated"),
    COMMENTS("Most Discussed"),
}

data class OwnerRepositories(
    val owner: String,
    val repositories: List<String>,
)

@Serializable
data class IssueLists(
    val items: List<GitHubIssueSummary> = emptyList(),
    val total: Int = items.size,
    val states: Set<IssueFilter.State> = IssueFilter.openStates,
) {
    val isEmpty: Boolean get() = items.isEmpty()

    val owners: List<OwnerRepositories>
        get() {
            val names = items.map { it.fullRepo.lowercase() }.distinct()
            return names.groupBy { it.substringBefore('/') }
                .entries
                .sortedBy { it.key }
                .map { (owner, repos) -> OwnerRepositories(owner, repos.sorted()) }
        }

    fun filtered(filter: IssueFilter): IssueLists {
        val kept = items.filter(filter::lists)
        return IssueLists(
            items = kept,
            total = if (kept.size == items.size) maxOf(total, kept.size) else kept.size,
            states = states,
        )
    }

    /** Issues whose title, repository, number, author, labels, or assignees hold every word of [query]. */
    fun matching(query: String): IssueLists {
        val words = query.trim()
            .split(Regex("\\s+"))
            .map { it.trim('#').lowercase() }
            .filter { it.isNotEmpty() }
        if (words.isEmpty()) return this
        val kept = items.filter { issue ->
            val fields = buildList {
                add(issue.title.lowercase())
                add(issue.fullRepo.lowercase())
                add(issue.number.toString())
                issue.author?.let { add(it.lowercase()) }
                issue.labels.forEach { add(it.name.lowercase()) }
                issue.assignees.forEach { add(it.lowercase()) }
            }
            words.all { word -> fields.any { word in it } }
        }
        return IssueLists(items = kept, total = kept.size, states = states)
    }

    fun sorted(sort: IssueSort): IssueLists {
        val comparator = when (sort) {
            IssueSort.UPDATED -> compareByDescending<GitHubIssueSummary> { it.updatedAt }
            IssueSort.COMMENTS -> compareByDescending<GitHubIssueSummary> { it.commentCount }
                .thenByDescending { it.updatedAt }
        }
        return copy(items = items.sortedWith(comparator))
    }
}

@Serializable
enum class ReactionContent(val wire: String, val emoji: String) {
    THUMBS_UP("THUMBS_UP", "👍"),
    THUMBS_DOWN("THUMBS_DOWN", "👎"),
    LAUGH("LAUGH", "😄"),
    HOORAY("HOORAY", "🎉"),
    CONFUSED("CONFUSED", "😕"),
    HEART("HEART", "❤️"),
    ROCKET("ROCKET", "🚀"),
    EYES("EYES", "👀");

    companion object {
        fun fromWire(raw: String?): ReactionContent? = entries.firstOrNull { it.wire.equals(raw, ignoreCase = true) }
    }
}

@Serializable
data class ReactionGroup(
    val content: ReactionContent,
    val count: Int,
    val viewerHasReacted: Boolean,
)

@Serializable
data class IssueTimelineItem(
    val id: String,
    val actor: String? = null,
    val date: String = "",
    val kind: Kind,
) {
    @Serializable
    sealed class Kind {
        @Serializable
        data class Comment(val body: String) : Kind()

        @Serializable
        data class Labeled(val label: GitHubIssueLabel) : Kind()

        @Serializable
        data class Assigned(val login: String) : Kind()

        @Serializable
        data class CrossReferenced(val number: Long, val title: String, val isPullRequest: Boolean) : Kind()

        @Serializable
        data class Closed(val reason: GitHubIssueStateReason) : Kind()

        @Serializable
        data object Reopened : Kind()
    }
}

@Serializable
data class IssueDetail(
    val id: String = "",
    val host: String = "github.com",
    val owner: String,
    val repo: String,
    val number: Long,
    val title: String,
    val url: String = "",
    val state: GitHubIssueState = GitHubIssueState.OPEN,
    val stateReason: GitHubIssueStateReason = GitHubIssueStateReason.NONE,
    val author: String? = null,
    val body: String = "",
    val viewerCanReact: Boolean = false,
    val reactions: List<ReactionGroup> = emptyList(),
    val createdAt: String = "",
    val labels: List<GitHubIssueLabel> = emptyList(),
    val assignees: List<String> = emptyList(),
    val timeline: List<IssueTimelineItem> = emptyList(),
    val earlierItems: Int = 0,
    val viewerLogin: String? = null,
) {
    val repository: String get() = "$owner/$repo"
    val canReact: Boolean get() = viewerCanReact && id.isNotEmpty()

    /** Returns a copy with [content] optimistically toggled. */
    fun togglingReaction(content: ReactionContent): IssueDetail {
        val next = reactions.toMutableList()
        val idx = next.indexOfFirst { it.content == content }
        if (idx >= 0) {
            val group = next[idx]
            if (group.viewerHasReacted) {
                val updatedCount = group.count - 1
                if (updatedCount > 0) {
                    next[idx] = group.copy(count = updatedCount, viewerHasReacted = false)
                } else {
                    next.removeAt(idx)
                }
            } else {
                next[idx] = group.copy(count = group.count + 1, viewerHasReacted = true)
            }
        } else {
            next.add(ReactionGroup(content = content, count = 1, viewerHasReacted = true))
        }
        return copy(reactions = next)
    }
}

/** A computer and its workspaces, used to match checkouts and worktrees to issues/PRs. */
data class ComputerWorkspaces(
    val device: String,
    val computer: String,
    val workspaces: List<Home.Workspace>,
)

data class WorkspacePlace(
    val device: String,
    val computer: String,
    val workspace: String,
)

data class ComputerCheckouts(
    val device: String,
    val computer: String,
    val workspaces: List<Home.Workspace>,
)

/**
 * Matches paired-computer checkouts and active worktrees for a GitHub issue,
 * mirroring `ios/SheprdRemoteCore/Sources/SheprdGitHub/IssueWorktrees.swift`.
 */
data class IssueWorktrees(
    val host: String,
    val owner: String,
    val repo: String,
    val number: Long,
    val title: String? = null,
) {
    constructor(issue: GitHubIssueSummary) : this(
        host = issue.host,
        owner = issue.owner,
        repo = issue.repo,
        number = issue.number,
        title = issue.title,
    )

    val repository: String get() = "$owner/$repo"

    val defaultBranch: String
        get() {
            val slug = GitHubTextSanitizer.slug(title.orEmpty(), limit = 60)
            return if (slug.isEmpty()) "$number" else "$number-$slug"
        }

    fun places(computers: List<ComputerWorkspaces>): List<ComputerCheckouts> =
        computers.mapNotNull { computer ->
            val found = computer.workspaces.filter(::carries)
            if (found.isEmpty()) null else ComputerCheckouts(computer.device, computer.computer, found)
        }

    fun workspacePlaces(computers: List<ComputerWorkspaces>): List<WorkspacePlace> =
        computers.flatMap { computer ->
            computer.workspaces.filter(::carries).map { ws ->
                WorkspacePlace(computer.device, computer.computer, ws.id)
            }
        }

    fun repoComputers(computers: List<ComputerWorkspaces>): List<String> =
        computers.mapNotNull { computer ->
            if (checkout(computer) != null) computer.computer else null
        }

    /** Primary checkout on [computer] to branch a new worktree from, else any worktree of that repo. */
    fun checkout(computer: ComputerWorkspaces): Home.Workspace? {
        val same = computer.workspaces.filter(::inRepository)
        return same.firstOrNull { it.worktree?.linked == false } ?: same.firstOrNull()
    }

    /** Whether [workspace] appears to carry work for this issue. */
    fun carries(workspace: Home.Workspace): Boolean {
        if (!inRepository(workspace)) return false
        val num = number.toString()
        val branch = workspace.github?.branch ?: workspace.branch
        if (!branch.isNullOrBlank() && branchMatches(branch, num)) return true
        val label = workspace.label.trim()
        return label == "#$num" || label.startsWith("#$num ")
    }

    private fun inRepository(workspace: Home.Workspace): Boolean {
        val gh = workspace.github ?: return false
        return gh.host.equals(host, ignoreCase = true) &&
            gh.owner.equals(owner, ignoreCase = true) &&
            gh.name.equals(repo, ignoreCase = true)
    }

    companion object {
        /** An exact device/workspace link takes priority over the cross-device title. */
        fun linkedIssue(ws: Home.Workspace, task: org.sheprd.model.NewWorkspaceRequest.IssueTask?): GitHubIssueSummary? {
            val gh = ws.github ?: return null
            if (!gh.host.equals("github.com", true)) return null
            val owner = GitHubTextSanitizer.validName(gh.owner) ?: return null
            val repo = GitHubTextSanitizer.validName(gh.name) ?: return null
            val label = ws.label.trim().substringBefore(" ")
            val number = task?.takeIf { it.repository.equals(gh.fullName, true) }?.number
                ?: label.removePrefix("#").toLongOrNull()?.takeIf { label == "#$it" } ?: return null
            if (number <= 0) return null
            return GitHubIssueSummary(owner = owner, repo = repo, number = number, title = "#$number")
        }

        /** Matches `1408-slug`, `1408`, `feat/1408-slug`, `agent/gh-1408-slug`, or `issue-1408-slug`. */
        fun branchMatches(branch: String, number: String): Boolean {
            val last = branch.substringAfterLast('/').lowercase()
            return last == number ||
                last.startsWith("$number-") ||
                last == "gh-$number" ||
                last.startsWith("gh-$number-") ||
                last == "issue-$number" ||
                last.startsWith("issue-$number-")
        }

        /**
         * The person's issue worktree [template] (`TextShortcuts.issuePromptTemplate`) filled in with
         * `{number}`, `{repository}`, and `{url}` — the validated https URL, else nothing. It offers no
         * placeholder for the issue's title or body, so untrusted issue prose never reaches the agent.
         */
        fun issuePrompt(
            number: Long,
            repository: String,
            url: String? = null,
            template: String = TextShortcut.DEFAULT_ISSUE_PROMPT,
        ): String {
            val safeUrl = GitHubTextSanitizer.validHttpsUrl(url).orEmpty()
            return Regex("\\{(number|repository|url)\\}").replace(template) { match ->
                when (match.groupValues[1]) {
                    "number" -> number.toString()
                    "repository" -> repository
                    else -> safeUrl
                }
            }.trim()
        }
    }
}

/** Sample issues and details for Demo Mode so users can explore Issues before signing in. */
object IssueDemoData {
    val demoLists: IssueLists = IssueLists(
        items = listOf(
            GitHubIssueSummary(
                owner = "sheprd-labs",
                repo = "forecast",
                number = 419,
                title = "Add GitHub issues tab and worktree creation on Android",
                url = "https://github.com/sheprd-labs/forecast/issues/419",
                state = GitHubIssueState.OPEN,
                author = "you",
                assignees = listOf("you"),
                labels = listOf(
                    GitHubIssueLabel("android", "3ddc84"),
                    GitHubIssueLabel("enhancement", "a371f7"),
                ),
                commentCount = 4,
                updatedAt = "2026-11-29T14:25:00Z",
                isAssignedToMe = true,
                isCreatedByMe = true,
            ),
            GitHubIssueSummary(
                owner = "sheprd-labs",
                repo = "forecast",
                number = 414,
                title = "Search field loses focus when computer reconnects",
                url = "https://github.com/sheprd-labs/forecast/issues/414",
                state = GitHubIssueState.OPEN,
                author = "maya",
                labels = listOf(
                    GitHubIssueLabel("bug", "d73a4a"),
                    GitHubIssueLabel("android", "3ddc84"),
                ),
                commentCount = 2,
                updatedAt = "2026-11-29T13:10:00Z",
            ),
            GitHubIssueSummary(
                owner = "sheprd-labs",
                repo = "forecast",
                number = 409,
                title = "Relay reconnect drops queued terminal resize on wake",
                url = "https://github.com/sheprd-labs/forecast/issues/409",
                state = GitHubIssueState.OPEN,
                author = "maya",
                assignees = listOf("you"),
                labels = listOf(
                    GitHubIssueLabel("bug", "d73a4a"),
                    GitHubIssueLabel("relay", "fbca04"),
                ),
                commentCount = 7,
                updatedAt = "2026-11-29T11:30:00Z",
                isAssignedToMe = true,
            ),
            GitHubIssueSummary(
                owner = "sheprd-labs",
                repo = "website",
                number = 91,
                title = "Document private relay token rotation",
                url = "https://github.com/sheprd-labs/website/issues/91",
                state = GitHubIssueState.OPEN,
                author = "alex",
                assignees = listOf("you"),
                labels = listOf(GitHubIssueLabel("docs", "0075ca")),
                commentCount = 1,
                updatedAt = "2026-11-28T16:40:00Z",
                isAssignedToMe = true,
            ),
            GitHubIssueSummary(
                owner = "sheprd-labs",
                repo = "forecast",
                number = 398,
                title = "Keep pull request filter selection across restarts",
                url = "https://github.com/sheprd-labs/forecast/issues/398",
                state = GitHubIssueState.CLOSED,
                stateReason = GitHubIssueStateReason.COMPLETED,
                author = "you",
                labels = listOf(GitHubIssueLabel("android", "3ddc84")),
                commentCount = 5,
                updatedAt = "2026-11-26T09:15:00Z",
                isCreatedByMe = true,
            ),
        ),
        states = setOf(IssueFilter.State.OPEN, IssueFilter.State.CLOSED),
    )

    fun demoDetail(host: String, owner: String, repo: String, number: Long): IssueDetail {
        val matched = demoLists.items.firstOrNull {
            it.number == number && it.owner.equals(owner, ignoreCase = true) && it.repo.equals(repo, ignoreCase = true)
        }
        return IssueDetail(
            id = "I_demo_$number",
            host = host,
            owner = owner,
            repo = repo,
            number = number,
            title = matched?.title ?: "Add GitHub issues tab and worktree creation on Android",
            url = matched?.webUrl ?: "https://$host/$owner/$repo/issues/$number",
            state = matched?.state ?: GitHubIssueState.OPEN,
            stateReason = matched?.stateReason ?: GitHubIssueStateReason.NONE,
            author = matched?.author ?: "you",
            body = """
                Rename the Android PRs tab to GitHub with a PRs | Issues switcher in the top bar.

                - List issues most recent first across checked-out repositories and the signed-in account.
                - Add filters for Assigned to Me, Created by Me, open/closed state, and repository.
                - Support creating a new worktree directly from an issue.
            """.trimIndent(),
            viewerCanReact = true,
            reactions = listOf(
                ReactionGroup(ReactionContent.THUMBS_UP, count = 2, viewerHasReacted = true),
                ReactionGroup(ReactionContent.ROCKET, count = 1, viewerHasReacted = false),
            ),
            createdAt = "2026-11-29T12:00:00Z",
            labels = matched?.labels.orEmpty(),
            assignees = matched?.assignees.orEmpty(),
            timeline = listOf(
                IssueTimelineItem(
                    id = "demo-c1",
                    actor = "maya",
                    date = "2026-11-29T13:15:00Z",
                    kind = IssueTimelineItem.Kind.Comment(
                        "We already match repository checkouts per computer and compute default issue branch names."
                    ),
                ),
                IssueTimelineItem(
                    id = "demo-l1",
                    actor = "you",
                    date = "2026-11-29T13:30:00Z",
                    kind = IssueTimelineItem.Kind.Labeled(GitHubIssueLabel("android", "3ddc84")),
                ),
                IssueTimelineItem(
                    id = "demo-x1",
                    actor = "alex",
                    date = "2026-11-29T14:05:00Z",
                    kind = IssueTimelineItem.Kind.CrossReferenced(
                        number = 415,
                        title = "Add Material You dynamic widget colors",
                        isPullRequest = true,
                    ),
                ),
            ),
        )
    }
}
