package org.sheprd.github

import kotlinx.serialization.json.*
import org.sheprd.model.Home
import java.net.URI

/** Only accept the canonical pull URL for the advertised repository and number. */
fun Home.Workspace.hostedPull(): GitHubPullSummary? {
    val pr = pullRequest ?: return null
    val url = runCatching { URI(pr.url) }.getOrNull() ?: return null
    val host = url.rawAuthority?.lowercase() ?: return null
    if (url.scheme != "https" || !validHost(host) || url.rawQuery != null || url.rawFragment != null) return null
    val parts = url.rawPath.trimEnd('/').split('/')
    if (parts.size != 5 || parts[3] != "pull" || parts[4] != pr.number.toString() || pr.number <= 0) return null
    val owner = parts[1]
    val repo = parts[2]
    if (!validSegment(owner) || !validSegment(repo)) return null
    github?.let {
        if (!it.host.equals(host, true) || !it.fullName.equals("$owner/$repo", true)) return null
    }
    return GitHubPullSummary(host, owner, repo, pr.number, pr.title, pr.url, tone = pr.tone)
}

internal fun validHost(host: String) = host.matches(Regex("[a-zA-Z0-9.-]{1,253}(:[0-9]{1,5})?")) && ".." !in host
internal fun validSegment(path: String) = path.matches(Regex("[a-zA-Z0-9_.-]{1,128}")) && path !in listOf(".", "..")

internal fun JsonObject.str(key: String) = (get(key) as? JsonPrimitive)?.contentOrNull.orEmpty()
internal fun JsonObject.obj(key: String) = get(key) as? JsonObject ?: JsonObject(emptyMap())
private fun JsonObject.flag(key: String) = (get(key) as? JsonPrimitive)?.booleanOrNull == true
private fun JsonObject.nodes() = (get("nodes") as? JsonArray)?.filterIsInstance<JsonObject>().orEmpty()
private fun JsonObject.count() = str("totalCount").toIntOrNull() ?: 0

data class ReviewThread(
    val id: String, val path: String, val line: String, val resolved: Boolean, val outdated: Boolean,
    val canReply: Boolean, val canToggle: Boolean, val comments: List<PullRequestComment>, val total: Int,
)
data class ReviewCheck(val name: String, val result: String, val url: String?, val run: Long?, val job: Long?) {
    val failed get() = result in setOf("ERROR", "FAILURE", "TIMED_OUT", "CANCELLED", "STALE", "ACTION_REQUIRED", "STARTUP_FAILURE")
}

enum class MergeMethod(val label: String) {
    SQUASH("Squash and merge"), MERGE("Create a merge commit"), REBASE("Rebase and merge")
}
enum class Verdict(val label: String) { COMMENT("Comment"), APPROVE("Approve"), REQUEST_CHANGES("Request changes") }
@kotlinx.serialization.Serializable
data class InlineComment(val path: String, val side: String, val line: Int, val body: String)

sealed interface ReviewAction {
    data class Publish(val verdict: Verdict, val body: String, val notes: List<InlineComment>) : ReviewAction
    data class Reply(val id: String, val text: String) : ReviewAction
    data class Resolve(val id: String, val value: Boolean) : ReviewAction
    data class Viewed(val path: String, val value: Boolean) : ReviewAction
    data class Rerun(val run: Long) : ReviewAction
    data class Edit(val title: String, val body: String) : ReviewAction
    data class Reviewer(val name: String, val remove: Boolean) : ReviewAction
    data class Draft(val value: Boolean) : ReviewAction
    data class Close(val value: Boolean) : ReviewAction
    data class Merge(val method: MergeMethod) : ReviewAction
}

class HostedReview internal constructor(val target: GitHubPullSummary, root: JsonObject) {
    internal val snapshot = root
    private val data = root.obj("data")
    private val repo = data.obj("repository")
    private val pr = repo.obj("pullRequest")
    val viewer = data.obj("viewer").str("id")
    val login = data.obj("viewer").str("login")
    val permission = repo.str("viewerPermission").ifEmpty { "Unknown" }
    val writer = permission in setOf("WRITE", "MAINTAIN", "ADMIN")
    val id = pr.str("id")
    val head = pr.str("headRefOid")
    val baseOid = pr.str("baseRefOid")
    val headRepository = pr.obj("headRepository").str("nameWithOwner")
    val revision get() = listOf(base, baseOid, headRepository, branch, head).joinToString("\u0000")
    fun matchesRevision(other: HostedReview) = samePull(other) && revision == other.revision
    val base = pr.str("baseRefName")
    val branch = pr.str("headRefName")
    val title = GitHubTextSanitizer.cleanLine(pr.str("title"))
    val body = pr.str("body").filterNot { it in '\u202a'..'\u202e' || it in '\u2066'..'\u2069' }
    val state = pr.str("state")
    val open = state == "OPEN"
    val draft = pr.flag("isDraft")
    val fork = pr.flag("isCrossRepository")
    val own = pr.flag("viewerDidAuthor")
    val canEdit = pr.flag("viewerCanUpdate") && title == pr.str("title") && body == pr.str("body")
    val canClose = pr.flag("viewerCanClose")
    val canReopen = pr.flag("viewerCanReopen")
    val pending = pr.obj("pending").str("totalCount") != "0"
    val canPublish = open && !pending && (!pr.flag("locked") || writer)
    init {
        require("errors" !in root && pr.str("number") == target.number.toString() &&
            repo.str("nameWithOwner").equals(target.fullRepo, true) &&
            listOf(viewer, login, id, head, base, baseOid, branch, state).none { it.isBlank() } &&
            "viewerDidAuthor" in pr && "isDraft" in pr) { "GitHub could not verify this pull request." }
    }
    val reviewers = pr.obj("reviewRequests").nodes().mapNotNull {
        val who = it.obj("requestedReviewer")
        who.str("login").ifBlank { who.str("slug").takeIf(String::isNotEmpty)?.let { slug -> "/$slug" } }
    }
    val files = pr.obj("files").nodes().filter { GitHubTextSanitizer.cleanLine(it.str("path"), 4096) == it.str("path") }.associate { it.str("path") to it.str("viewerViewedState") }
    val threads = pr.obj("reviewThreads").nodes().map { node ->
        val resolved = node.flag("isResolved")
        val comments = node.obj("comments")
        ReviewThread(
            node.str("id"), GitHubTextSanitizer.cleanLine(node.str("path"), 4096), node.str("line").ifEmpty { node.str("originalLine") },
            resolved, node.flag("isOutdated"), node.flag("viewerCanReply"),
            node.flag(if (resolved) "viewerCanUnresolve" else "viewerCanResolve") && comments.count() == comments.nodes().size,
            comments.nodes().map { PullRequestComment(it.str("id"), it.obj("author").str("login"), GitHubTextSanitizer.cleanBody(it.str("body")), "",
                    isReview = true, reviewState = it.str("state")) },
            comments.count(),
        )
    }
    val commitCount = pr.obj("commits").count().takeIf { it > 0 }
    private val contexts = pr.obj("commits").nodes().firstOrNull()?.obj("commit")?.obj("statusCheckRollup")?.obj("contexts")
    val checks = contexts?.nodes().orEmpty().map { check ->
        val url = GitHubTextSanitizer.validHttpsUrl(check.str("detailsUrl").ifEmpty { check.str("targetUrl") })
        val prefix = "https://${target.host}/${target.fullRepo}/actions/runs/"
        val parts = url?.takeIf { it.startsWith(prefix, true) && check.obj("checkSuite").obj("app").str("slug") == "github-actions" }
            ?.drop(prefix.length)?.substringBefore('?')?.substringBefore('#')?.split('/').orEmpty()
        ReviewCheck(
            GitHubTextSanitizer.cleanLine(check.str("name").ifEmpty { check.str("context") }),
            check.str("conclusion").ifEmpty { check.str("status").ifEmpty { check.str("state") } }, url,
            parts.firstOrNull()?.toLongOrNull(), if (parts.size == 3 && parts[1] == "job") parts[2].toLongOrNull() else null,
        )
    }.sortedByDescending { it.failed }
    val incomplete = pr.obj("files").count() > files.size || pr.obj("reviewThreads").count() > threads.size ||
        (contexts?.count() ?: 0) > checks.size || threads.any { it.comments.size < it.total }

    val methods = buildList {
        if (repo.flag("mergeCommitAllowed")) add(MergeMethod.MERGE)
        if (repo.flag("squashMergeAllowed")) add(MergeMethod.SQUASH)
        if (repo.flag("rebaseMergeAllowed")) add(MergeMethod.REBASE)
    }.sortedByDescending { it.name == repo.str("viewerDefaultMergeMethod") }
    val unstable = pr.str("mergeStateStatus") == "UNSTABLE"
    val blocker = when {
        !open -> "Pull request is $state"
        !writer -> "Write access to the base repository is required"
        draft -> "Still a draft"
        pending -> "Finish your pending GitHub review first"
        pr.flag("isInMergeQueue") -> "Already queued"
        pr.str("mergeable") == "CONFLICTING" || pr.str("mergeStateStatus") == "DIRTY" -> "Resolve conflicts first"
        pr.str("mergeStateStatus") == "BEHIND" -> "Update the branch first"
        pr.str("mergeStateStatus") == "BLOCKED" -> "Required reviews or checks are missing"
        pr.str("mergeable") != "MERGEABLE" || pr.str("mergeStateStatus") !in setOf("CLEAN", "UNSTABLE", "HAS_HOOKS") ->
            "GitHub is checking mergeability"
        methods.isEmpty() -> "No allowed merge method"
        else -> null
    }

    fun samePull(other: HostedReview) = target.id == other.target.id && id == other.id && viewer == other.viewer && login == other.login

    fun permits(action: ReviewAction, confirmed: HostedReview): Boolean {
        if (!matchesRevision(confirmed) || state != confirmed.state ||
            draft != confirmed.draft || state == "MERGED" || permission != confirmed.permission) return false
        return when (action) {
            is ReviewAction.Merge -> blocker == null && action.method in methods && unstable == confirmed.unstable
            is ReviewAction.Publish -> canPublish && (!own || action.verdict == Verdict.COMMENT) &&
                (action.body.isNotBlank() || action.verdict == Verdict.APPROVE) &&
                action.notes.size <= 50 && action.notes.all { it.line > 0 && it.side in setOf("LEFT", "RIGHT") &&
                    it.path in files && it.body.isNotBlank() }
            is ReviewAction.Reply -> !pending && action.text.isNotBlank() && threads.any { it.id == action.id && it.canReply }
            is ReviewAction.Resolve -> threads.any { it.id == action.id && it.canToggle && it.resolved != action.value && it in confirmed.threads }
            is ReviewAction.Viewed -> action.path in files && (files[action.path] == "VIEWED") != action.value
            is ReviewAction.Edit -> canEdit && title == confirmed.title && body == confirmed.body && action.title.isNotBlank()
            is ReviewAction.Reviewer -> open && (own || writer) && (action.name in reviewers) == action.remove &&
                action.name.matches(Regex("/?[a-zA-Z0-9][a-zA-Z0-9_-]{0,99}"))
            is ReviewAction.Rerun -> open && writer && checks.any { it.failed && it.run == action.run }
            is ReviewAction.Draft -> open && (own || writer) && draft != action.value
            is ReviewAction.Close -> if (action.value) open && canClose else state == "CLOSED" && canReopen
        }
    }

    internal companion object {
        val query = """
            query Review(${"$"}owner:String!, ${"$"}repo:String!, ${"$"}number:Int!) {
              viewer { id login }
              repository(owner:${"$"}owner, name:${"$"}repo) {
                nameWithOwner viewerPermission mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed viewerDefaultMergeMethod
                pullRequest(number:${"$"}number) {
                  id number title body state headRefOid baseRefOid headRepository { nameWithOwner } baseRefName headRefName isCrossRepository isDraft
                  viewerDidAuthor viewerCanUpdate viewerCanClose viewerCanReopen locked
                  mergeable mergeStateStatus isInMergeQueue
                  pending: reviews(first:1, states:[PENDING]) { totalCount }
                  reviewRequests(first:50) {
                    nodes { requestedReviewer { ... on User { login } ... on Team { slug } } }
                  }
                  files(first:100) { totalCount nodes { path viewerViewedState } }
                  reviewThreads(first:40) {
                    totalCount nodes {
                      id path line originalLine isResolved isOutdated viewerCanReply viewerCanResolve viewerCanUnresolve
                      comments(first:20) {
                        totalCount nodes { id body state author { login } }
                      }
                    }
                  }
                  commits(last:1) { totalCount nodes { commit { statusCheckRollup {
                    contexts(first:80) { totalCount nodes {
                      ... on CheckRun { name status conclusion detailsUrl checkSuite { app { slug } } }
                      ... on StatusContext { context state targetUrl }
                    } }
                  } } } }
                }
              }
            }
        """.trimIndent()
    }
}
