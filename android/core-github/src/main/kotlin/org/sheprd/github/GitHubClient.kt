package org.sheprd.github

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import okhttp3.FormBody
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.sheprd.model.Home
import org.sheprd.model.SheprdJson
import java.util.concurrent.TimeUnit

/**
 * Direct GitHub GraphQL/REST pull request client, Device Flow sign-in, leased tokens,
 * filtering, sorting, and search (`ios/SheprdRemoteCore/Sources/SheprdGitHub/`).
 */
@Serializable
data class GitHubPullSummary(
    val host: String = "github.com",
    val owner: String,
    val repo: String,
    val number: Long,
    val title: String,
    val url: String,
    val author: String = "",
    val branch: String = "",
    val draft: Boolean = false,
    val state: String = "OPEN",
    val tone: Home.PullRequest.Tone = Home.PullRequest.Tone.WAITING,
    val additions: Int = 0,
    val deletions: Int = 0,
    val commentsCount: Int = 0,
    val updatedAt: String = "",
    val createdAt: String = "",
) {
    val id: String get() = "$host/$owner/$repo#$number"
    val fullRepo: String get() = "$owner/$repo"
}

@Serializable
data class PullRequestLists(
    val mine: List<GitHubPullSummary> = emptyList(),
    val reviewRequested: List<GitHubPullSummary> = emptyList(),
    val mineTotal: Int = mine.size,
    val reviewRequestedTotal: Int = reviewRequested.size,
) {
    val owners: List<String>
        get() = (mine + reviewRequested).map { it.owner }.distinct().sortedBy { it.lowercase() }

    fun filtered(filter: PullRequestFilter): PullRequestLists {
        fun match(pr: GitHubPullSummary): Boolean {
            if (filter.owner != null && !pr.owner.equals(filter.owner, ignoreCase = true)) return false
            if (!filter.includeDrafts && pr.draft) return false
            if (filter.onlyFailing && pr.tone != Home.PullRequest.Tone.ATTENTION) return false
            return true
        }
        return copy(mine = mine.filter(::match), reviewRequested = reviewRequested.filter(::match))
    }

    fun matching(query: String): PullRequestLists {
        val q = query.trim().lowercase()
        if (q.isEmpty()) return this
        fun hit(pr: GitHubPullSummary): Boolean =
            q in pr.title.lowercase() ||
                q in pr.fullRepo.lowercase() ||
                q in pr.author.lowercase() ||
                q in pr.branch.lowercase() ||
                q == "#${pr.number}" ||
                q == pr.number.toString()
        return copy(mine = mine.filter(::hit), reviewRequested = reviewRequested.filter(::hit))
    }

    fun sorted(sort: PullRequestSort): PullRequestLists {
        val cmp: Comparator<GitHubPullSummary> = when (sort) {
            PullRequestSort.UPDATED -> compareByDescending { it.updatedAt }
            PullRequestSort.CREATED -> compareByDescending { it.createdAt }
            PullRequestSort.REPOSITORY -> compareBy<GitHubPullSummary> { it.fullRepo.lowercase() }.thenByDescending { it.number }
            PullRequestSort.ATTENTION -> compareBy<GitHubPullSummary> { toneRank(it.tone) }.thenByDescending { it.updatedAt }
        }
        return copy(mine = mine.sortedWith(cmp), reviewRequested = reviewRequested.sortedWith(cmp))
    }

    companion object {
        private fun toneRank(t: Home.PullRequest.Tone): Int = when (t) {
            Home.PullRequest.Tone.ATTENTION -> 0
            Home.PullRequest.Tone.HELD -> 1
            Home.PullRequest.Tone.WAITING -> 2
            Home.PullRequest.Tone.READY -> 3
            Home.PullRequest.Tone.QUEUED -> 4
            Home.PullRequest.Tone.OTHER -> 5
            Home.PullRequest.Tone.MERGED -> 6
        }
    }
}

@Serializable
data class PullRequestFilter(
    val owner: String? = null,
    val includeDrafts: Boolean = true,
    val onlyFailing: Boolean = false,
) {
    val active: Boolean get() = owner != null || !includeDrafts || onlyFailing
}

enum class PullRequestSort(val label: String) {
    UPDATED("Recently Updated"),
    ATTENTION("Needs Attention"),
    CREATED("Newest"),
    REPOSITORY("Repository"),
}

@Serializable
data class PullRequestComment(
    val id: String,
    val author: String,
    val body: String,
    val createdAt: String,
    val isReview: Boolean = false,
    val reviewState: String? = null,
)

@Serializable
data class PullRequestCheckItem(
    val name: String,
    val status: String,
    val conclusion: String? = null,
    val url: String? = null,
)

@Serializable
data class PullRequestDetail(
    val summary: GitHubPullSummary,
    val body: String = "",
    val baseBranch: String = "main",
    val headBranch: String = "",
    val mergeable: String = "UNKNOWN",
    val reviewDecision: String? = null,
    val comments: List<PullRequestComment> = emptyList(),
    val checks: List<PullRequestCheckItem> = emptyList(),
    val changedFiles: Int = 0,
)

@Serializable
data class DeviceFlowStart(
    @SerialName("device_code") val deviceCode: String,
    @SerialName("user_code") val userCode: String,
    @SerialName("verification_uri") val verificationUri: String,
    @SerialName("expires_in") val expiresIn: Int = 900,
    val interval: Int = 5,
)

@Serializable
data class LeaseAnswer(
    val host: String? = null,
    val token: String,
    val login: String? = null,
    @SerialName("expires_at") val expiresAtSec: Long? = null,
    @SerialName("expires_ms") val expiresMs: Long? = null,
    val source: String? = null,
) {
    /** Expiry timestamp in Unix milliseconds, or null when the token does not expire (`gh`). */
    val expiresAtMs: Long?
        get() = expiresMs ?: expiresAtSec?.let { it * 1000L }
}

/** Direct GitHub GraphQL & REST client matching `SheprdGitHub`. */
class GitHubClient(
    private val http: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(20, TimeUnit.SECONDS)
        .build(),
) {
    val projects = ProjectTasks(http)

    suspend fun fetchPullLists(token: String, host: String = "github.com"): PullRequestLists =
        withContext(Dispatchers.IO) {
            val query = """
                query {
                  mine: search(query: "is:pr is:open author:@me sort:updated-desc", type: ISSUE, first: 40) {
                    issueCount
                    nodes { ...PrFields }
                  }
                  requested: search(query: "is:pr is:open review-requested:@me sort:updated-desc", type: ISSUE, first: 40) {
                    issueCount
                    nodes { ...PrFields }
                  }
                }
                fragment PrFields on PullRequest {
                  number title url isDraft state additions deletions updatedAt createdAt headRefName
                  author { login }
                  repository { name owner { login } }
                  comments { totalCount }
                  reviewDecision
                  mergeStateStatus
                  commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }
                }
            """.trimIndent()

            val root = graphql(host, token, query)
            parsePullListsResponse(root, host)
        }

    internal fun parsePullListsResponse(root: JsonObject, host: String): PullRequestLists {
        val data = root["data"].asObj() ?: return PullRequestLists()
        val mineObj = data["mine"].asObj()
        val reqObj = data["requested"].asObj()
        return PullRequestLists(
            mine = parseNodes(mineObj?.get("nodes").asArr(), host),
            reviewRequested = parseNodes(reqObj?.get("nodes").asArr(), host),
            mineTotal = mineObj?.get("issueCount").asPrim()?.intOrNull ?: 0,
            reviewRequestedTotal = reqObj?.get("issueCount").asPrim()?.intOrNull ?: 0,
        )
    }

    suspend fun fetchPullDetail(
        token: String,
        host: String,
        owner: String,
        repo: String,
        number: Long,
    ): PullRequestDetail = withContext(Dispatchers.IO) {
        val query = """
            query(${"$"}owner: String!, ${"$"}repo: String!, ${"$"}number: Int!) {
              repository(owner: ${"$"}owner, name: ${"$"}repo) {
                pullRequest(number: ${"$"}number) {
                  number title url body isDraft state additions deletions changedFiles updatedAt createdAt
                  baseRefName headRefName mergeable reviewDecision mergeStateStatus
                  author { login }
                  comments(last: 30) {
                    totalCount
                    nodes { id body createdAt author { login } }
                  }
                  reviews(last: 20) {
                    nodes { id body state createdAt author { login } }
                  }
                  commits(last: 1) {
                    nodes {
                      commit {
                        statusCheckRollup {
                          state
                          contexts(first: 40) {
                            nodes {
                              ... on CheckRun { name status conclusion detailsUrl }
                              ... on StatusContext { context state targetUrl }
                            }
                          }
                        }
                      }
                    }
                  }
                }
              }
            }
        """.trimIndent()
        val vars = buildJsonObject {
            put("owner", owner)
            put("repo", repo)
            put("number", number)
        }
        val root = graphql(host, token, query, vars)
        val pr = root["data"].asObj()?.get("repository").asObj()?.get("pullRequest").asObj()
            ?: error("Pull request not found")
        val summary = parsePrNode(pr, host, owner, repo)
        val comments = mutableListOf<PullRequestComment>()
        pr["comments"].asObj()?.get("nodes").asArr()?.forEach { node ->
            val obj = node.asObj() ?: return@forEach
            comments.add(
                PullRequestComment(
                    id = obj["id"].asPrim()?.contentOrNull.orEmpty(),
                    author = obj["author"].asObj()?.get("login").asPrim()?.contentOrNull ?: "ghost",
                    body = obj["body"].asPrim()?.contentOrNull.orEmpty(),
                    createdAt = obj["createdAt"].asPrim()?.contentOrNull.orEmpty(),
                ),
            )
        }
        pr["reviews"].asObj()?.get("nodes").asArr()?.forEach { node ->
            val obj = node.asObj() ?: return@forEach
            val body = obj["body"].asPrim()?.contentOrNull.orEmpty()
            val state = obj["state"].asPrim()?.contentOrNull
            if (body.isNotBlank() || state in setOf("APPROVED", "CHANGES_REQUESTED")) {
                comments.add(
                    PullRequestComment(
                        id = obj["id"].asPrim()?.contentOrNull.orEmpty(),
                        author = obj["author"].asObj()?.get("login").asPrim()?.contentOrNull ?: "ghost",
                        body = body.ifBlank { state.orEmpty() },
                        createdAt = obj["createdAt"].asPrim()?.contentOrNull.orEmpty(),
                        isReview = true,
                        reviewState = state,
                    ),
                )
            }
        }
        val checks = mutableListOf<PullRequestCheckItem>()
        val rollup = pr["commits"].asObj()?.get("nodes").asArr()?.firstOrNull()
            .asObj()?.get("commit").asObj()?.get("statusCheckRollup").asObj()
        rollup?.get("contexts").asObj()?.get("nodes").asArr()?.forEach { node ->
            val obj = node.asObj() ?: return@forEach
            val name = obj["name"].asPrim()?.contentOrNull
                ?: obj["context"].asPrim()?.contentOrNull
                ?: return@forEach
            val status = obj["status"].asPrim()?.contentOrNull
                ?: obj["state"].asPrim()?.contentOrNull
                ?: "PENDING"
            val conclusion = obj["conclusion"].asPrim()?.contentOrNull
                ?: obj["state"].asPrim()?.contentOrNull
            val url = obj["detailsUrl"].asPrim()?.contentOrNull
                ?: obj["targetUrl"].asPrim()?.contentOrNull
            checks.add(PullRequestCheckItem(name, status, conclusion, url))
        }
        PullRequestDetail(
            summary = summary,
            body = pr["body"].asPrim()?.contentOrNull.orEmpty(),
            baseBranch = pr["baseRefName"].asPrim()?.contentOrNull ?: "main",
            headBranch = pr["headRefName"].asPrim()?.contentOrNull.orEmpty(),
            mergeable = pr["mergeable"].asPrim()?.contentOrNull ?: "UNKNOWN",
            reviewDecision = pr["reviewDecision"].asPrim()?.contentOrNull,
            comments = comments.sortedBy { it.createdAt },
            checks = checks,
            changedFiles = pr["changedFiles"].asPrim()?.intOrNull ?: 0,
        )
    }

    /** Returns the subset of [among] (`owner/repo`) that the authenticated viewer contributes to. */
    suspend fun fetchContributedRepositories(
        token: String,
        host: String = "github.com",
        among: List<String>,
    ): List<String> = withContext(Dispatchers.IO) {
        val sanitized = sanitizeRepositories(among)
        if (sanitized.isEmpty()) return@withContext emptyList()
        val varsDecl = sanitized.indices.joinToString(", ") { "\$o$it: String!, \$n$it: String!" }
        val lookups = sanitized.indices.joinToString("\n") {
            "  r$it: repository(owner: \$o$it, name: \$n$it) { nameWithOwner viewerPermission }"
        }
        val query = """
            query($varsDecl) {
              viewer {
                repositoriesContributedTo(first: $CONTRIBUTED_LIMIT, includeUserRepositories: true, contributionTypes: [COMMIT, PULL_REQUEST, PULL_REQUEST_REVIEW, REPOSITORY]) {
                  nodes { nameWithOwner }
                }
              }
            $lookups
            }
        """.trimIndent()
        val vars = buildJsonObject {
            sanitized.forEachIndexed { idx, full ->
                val slash = full.indexOf('/')
                put("o$idx", full.substring(0, slash))
                put("n$idx", full.substring(slash + 1))
            }
        }
        val root = graphql(host, token, query, vars)
        parseContributedResponse(root, sanitized)
    }

    /**
     * Fetches recent issues across checked-out [repositories] (or `involves:@me` when empty),
     * plus issues assigned to and created by `@me`, in one GraphQL request.
     * Every search query is passed as a GraphQL variable, never interpolated.
     */
    suspend fun fetchIssueLists(
        token: String,
        host: String = "github.com",
        states: Set<IssueFilter.State> = IssueFilter.openStates,
        repositories: List<String> = emptyList(),
        searchesRecent: Boolean = true,
    ): IssueLists = withContext(Dispatchers.IO) {
        val effectiveStates = states.ifEmpty { IssueFilter.openStates }
        val spec = buildIssueSearchSpec(effectiveStates, repositories, searchesRecent)
        val vars = buildJsonObject {
            spec.variables.forEach { (k, v) -> put(k, v) }
        }
        val root = graphql(host, token, spec.query, vars)
        parseIssueSearchResponse(root, host, spec, effectiveStates)
    }

    /** Fetches an issue's description, reactions, labels, assignees, and conversation timeline. */
    suspend fun fetchIssueDetail(
        token: String,
        host: String,
        owner: String,
        repo: String,
        number: Long,
    ): IssueDetail = withContext(Dispatchers.IO) {
        val query = """
            query(${"$"}owner: String!, ${"$"}repo: String!, ${"$"}number: Int!) {
              viewer { login }
              repository(owner: ${"$"}owner, name: ${"$"}repo) {
                nameWithOwner
                issue(number: ${"$"}number) {
                  id number title url state stateReason body createdAt
                  viewerCanReact
                  reactionGroups { content viewerHasReacted reactors { totalCount } }
                  author { login }
                  labels(first: $DETAIL_LABEL_LIMIT) { nodes { name color } }
                  assignees(first: $DETAIL_ASSIGNEE_LIMIT) { nodes { login } }
                  timelineItems(last: $TIMELINE_LIMIT, itemTypes: [ISSUE_COMMENT, LABELED_EVENT, ASSIGNED_EVENT, CROSS_REFERENCED_EVENT, CLOSED_EVENT, REOPENED_EVENT]) {
                    totalCount
                    pageInfo { hasPreviousPage }
                    nodes {
                      __typename
                      ... on IssueComment { id author { login } createdAt body }
                      ... on LabeledEvent { id actor { login } createdAt label { name color } }
                      ... on AssignedEvent { id actor { login } createdAt assignee { ... on User { login } ... on Bot { login } ... on Mannequin { login } } }
                      ... on CrossReferencedEvent {
                        id actor { login } createdAt
                        source {
                          __typename
                          ... on PullRequest { number title }
                          ... on Issue { number title }
                        }
                      }
                      ... on ClosedEvent { id actor { login } createdAt stateReason }
                      ... on ReopenedEvent { id actor { login } createdAt }
                    }
                  }
                }
              }
            }
        """.trimIndent()
        val vars = buildJsonObject {
            put("owner", owner)
            put("repo", repo)
            put("number", number)
        }
        val root = graphql(host, token, query, vars)
        parseIssueDetailResponse(root, host, owner, repo)
    }

    /** Adds or removes an emoji reaction on a GitHub GraphQL subject and returns updated reaction groups. */
    suspend fun setReaction(
        token: String,
        host: String,
        subjectId: String,
        content: ReactionContent,
        add: Boolean,
    ): List<ReactionGroup> = withContext(Dispatchers.IO) {
        val op = if (add) "addReaction" else "removeReaction"
        val query = """
            mutation(${"$"}subjectId: ID!, ${"$"}content: ReactionContent!) {
              $op(input: { subjectId: ${"$"}subjectId, content: ${"$"}content }) {
                subject { reactionGroups { content viewerHasReacted reactors { totalCount } } }
              }
            }
        """.trimIndent()
        val vars = buildJsonObject {
            put("subjectId", subjectId)
            put("content", content.wire)
        }
        val root = graphql(host, token, query, vars)
        parseReactionResponse(root, add)
    }

    suspend fun startDeviceFlow(clientId: String, host: String = "github.com"): DeviceFlowStart =
        withContext(Dispatchers.IO) {
            val form = FormBody.Builder()
                .add("client_id", clientId)
                .add("scope", "repo read:org read:user")
                .build()
            val req = Request.Builder()
                .url("https://$host/login/device/code")
                .header("Accept", "application/json")
                .post(form)
                .build()
            http.newCall(req).execute().use { res ->
                val body = res.body?.string().orEmpty()
                if (!res.isSuccessful) error("GitHub device flow failed (${res.code}): $body")
                SheprdJson.decodeFromString(body)
            }
        }

    private fun graphql(host: String, token: String, query: String, variables: JsonObject? = null): JsonObject {
        val url = if (host.equals("github.com", ignoreCase = true)) {
            "https://api.github.com/graphql"
        } else {
            "https://$host/api/graphql"
        }
        val payload = buildJsonObject {
            put("query", query)
            if (variables != null) put("variables", variables)
        }
        val req = Request.Builder()
            .url(url)
            .header("Authorization", "Bearer $token")
            .header("Accept", "application/json")
            .post(payload.toString().toRequestBody("application/json".toMediaType()))
            .build()
        http.newCall(req).execute().use { res ->
            val text = res.body?.string().orEmpty()
            if (!res.isSuccessful) error("GitHub GraphQL error (${res.code}): $text")
            return SheprdJson.parseToJsonElement(text).jsonObject
        }
    }

    private fun parseNodes(nodes: JsonArray?, host: String): List<GitHubPullSummary> {
        if (nodes == null) return emptyList()
        return nodes.mapNotNull { el ->
            val obj = el.asObj() ?: return@mapNotNull null
            val repoObj = obj["repository"].asObj() ?: return@mapNotNull null
            val owner = repoObj["owner"].asObj()?.get("login").asPrim()?.contentOrNull ?: return@mapNotNull null
            val repo = repoObj["name"].asPrim()?.contentOrNull ?: return@mapNotNull null
            parsePrNode(obj, host, owner, repo)
        }
    }

    private fun parsePrNode(obj: JsonObject, host: String, owner: String, repo: String): GitHubPullSummary {
        val isDraft = obj["isDraft"].asPrim()?.booleanOrNull == true
        val state = obj["state"].asPrim()?.contentOrNull ?: "OPEN"
        val rollupState = obj["commits"].asObj()?.get("nodes").asArr()?.firstOrNull()
            .asObj()?.get("commit").asObj()?.get("statusCheckRollup").asObj()
            ?.get("state").asPrim()?.contentOrNull
        val review = obj["reviewDecision"].asPrim()?.contentOrNull
        val tone = when {
            state == "MERGED" -> Home.PullRequest.Tone.MERGED
            isDraft -> Home.PullRequest.Tone.OTHER
            rollupState in setOf("FAILURE", "ERROR") || review == "CHANGES_REQUESTED" -> Home.PullRequest.Tone.ATTENTION
            rollupState in setOf("PENDING", "EXPECTED") -> Home.PullRequest.Tone.WAITING
            review == "APPROVED" && rollupState == "SUCCESS" -> Home.PullRequest.Tone.READY
            else -> Home.PullRequest.Tone.WAITING
        }
        return GitHubPullSummary(
            host = host,
            owner = owner,
            repo = repo,
            number = obj["number"].asPrim()?.longOrNull ?: 0L,
            title = obj["title"].asPrim()?.contentOrNull.orEmpty(),
            url = obj["url"].asPrim()?.contentOrNull.orEmpty(),
            author = obj["author"].asObj()?.get("login").asPrim()?.contentOrNull.orEmpty(),
            branch = obj["headRefName"].asPrim()?.contentOrNull.orEmpty(),
            draft = isDraft,
            state = state,
            tone = tone,
            additions = obj["additions"].asPrim()?.intOrNull ?: 0,
            deletions = obj["deletions"].asPrim()?.intOrNull ?: 0,
            commentsCount = obj["comments"].asObj()?.get("totalCount").asPrim()?.intOrNull ?: 0,
            updatedAt = obj["updatedAt"].asPrim()?.contentOrNull.orEmpty(),
            createdAt = obj["createdAt"].asPrim()?.contentOrNull.orEmpty(),
        )
    }

    internal data class IssueSearchGroup(
        val suffix: String,
        val recentNames: List<String>,
    )

    internal data class IssueSearchSpec(
        val query: String,
        val variables: Map<String, String>,
        val groups: List<IssueSearchGroup>,
        val searchesRecent: Boolean,
    )

    companion object {
        private const val ISSUE_LIMIT = 50
        private const val ISSUE_LABEL_LIMIT = 6
        private const val ISSUE_ASSIGNEE_LIMIT = 5
        private const val REPOSITORY_CHUNK_LIMIT = 12
        private const val REPOSITORIES_KEPT = 50
        private const val CONTRIBUTED_LIMIT = 100
        private const val TIMELINE_LIMIT = 50
        private const val DETAIL_LABEL_LIMIT = 12
        private const val DETAIL_ASSIGNEE_LIMIT = 10
        private val TEAM_PERMISSIONS = setOf("TRIAGE", "WRITE", "MAINTAIN", "ADMIN")

        fun sanitizeRepositories(raw: List<String>): List<String> {
            val seen = HashSet<String>()
            val kept = ArrayList<String>()
            for (entry in raw) {
                val parts = entry.split('/')
                if (parts.size != 2) continue
                val owner = GitHubTextSanitizer.validName(parts[0]) ?: continue
                val repo = GitHubTextSanitizer.validName(parts[1]) ?: continue
                val full = "$owner/$repo".lowercase()
                if (seen.add(full)) {
                    kept.add(full)
                    if (kept.size >= REPOSITORIES_KEPT) break
                }
            }
            return kept
        }

        internal fun buildIssueSearchSpec(
            states: Set<IssueFilter.State>,
            repositories: List<String>,
            searchesRecent: Boolean,
        ): IssueSearchSpec {
            val validRepos = sanitizeRepositories(repositories)
            val repoChunks = validRepos.chunked(REPOSITORY_CHUNK_LIMIT) { chunk ->
                chunk.joinToString(" ") { "repo:$it" }
            }
            val effectiveStates = states.ifEmpty { IssueFilter.openStates }
            val stateDefs = buildList {
                if (IssueFilter.State.OPEN in effectiveStates) add("" to "is:open")
                if (IssueFilter.State.CLOSED in effectiveStates) add("Closed" to "is:closed")
            }.ifEmpty { listOf("" to "is:open") }

            val variables = LinkedHashMap<String, String>()
            val groups = ArrayList<IssueSearchGroup>()
            for ((suffix, qualifier) in stateDefs) {
                val recentNames = ArrayList<String>()
                if (searchesRecent) {
                    if (repoChunks.isEmpty()) {
                        val name = "recent$suffix"
                        recentNames.add(name)
                        variables[name] = "is:issue $qualifier involves:@me archived:false sort:updated-desc"
                    } else {
                        repoChunks.forEachIndexed { idx, chunk ->
                            val name = if (idx == 0) "recent$suffix" else "recent$suffix${idx + 1}"
                            recentNames.add(name)
                            variables[name] = "is:issue $qualifier $chunk archived:false sort:updated-desc"
                        }
                    }
                }
                variables["assigned$suffix"] = "is:issue $qualifier assignee:@me archived:false sort:updated-desc"
                variables["created$suffix"] = "is:issue $qualifier author:@me archived:false sort:updated-desc"
                groups.add(IssueSearchGroup(suffix = suffix, recentNames = recentNames))
            }

            val varDecls = variables.keys.joinToString(", ") { "\$$it: String!" }
            val searches = variables.keys.joinToString("\n") {
                "  $it: search(type: ISSUE, query: \$$it, first: $ISSUE_LIMIT) { issueCount nodes { ...SearchedIssue } }"
            }
            val query = """
                query($varDecls) {
                  viewer { login }
                $searches
                }
                fragment SearchedIssue on Issue {
                  number title state stateReason updatedAt
                  author { login }
                  repository { name owner { login } }
                  labels(first: $ISSUE_LABEL_LIMIT) { nodes { name color } }
                  assignees(first: $ISSUE_ASSIGNEE_LIMIT) { nodes { login } }
                  comments { totalCount }
                }
            """.trimIndent()
            return IssueSearchSpec(query = query, variables = variables, groups = groups, searchesRecent = searchesRecent)
        }

        internal fun parseContributedResponse(root: JsonObject, sanitizedRepos: List<String>): List<String> {
            val data = root["data"].asObj() ?: error(graphqlErrorMessage(root) ?: "Missing GraphQL data")
            val contributed = HashSet<String>()
            val nodes = data["viewer"].asObj()
                ?.get("repositoriesContributedTo").asObj()
                ?.get("nodes").asArr()
            nodes?.take(CONTRIBUTED_LIMIT)?.forEach { el ->
                val name = el.asObj()?.get("nameWithOwner").asPrim()?.contentOrNull
                if (!name.isNullOrBlank()) contributed.add(name.lowercase())
            }
            sanitizedRepos.forEachIndexed { idx, full ->
                val perm = data["r$idx"].asObj()?.get("viewerPermission").asPrim()?.contentOrNull
                if (perm != null && perm in TEAM_PERMISSIONS) {
                    contributed.add(full)
                }
            }
            return sanitizedRepos.filter { it in contributed }
        }

        internal fun parseIssueSearchResponse(
            root: JsonObject,
            host: String,
            spec: IssueSearchSpec,
            states: Set<IssueFilter.State>,
        ): IssueLists {
            val data = root["data"].asObj() ?: error(graphqlErrorMessage(root) ?: "Missing GraphQL data")
            val viewer = GitHubTextSanitizer.validName(
                data["viewer"].asObj()?.get("login").asPrim()?.contentOrNull
            )?.lowercase()

            val merged = LinkedHashMap<String, GitHubIssueSummary>()
            var recentTotal = 0

            fun ingest(searchObj: JsonObject, markAssigned: Boolean, markCreated: Boolean) {
                val nodes = searchObj["nodes"].asArr() ?: return
                for (el in nodes.take(ISSUE_LIMIT)) {
                    val obj = el.asObj() ?: continue
                    val parsed = parseIssueNode(obj, host, viewer) ?: continue
                    val issue = parsed.copy(
                        isAssignedToMe = parsed.isAssignedToMe || markAssigned,
                        isCreatedByMe = parsed.isCreatedByMe || markCreated,
                    )
                    val existing = merged[issue.id]
                    if (existing != null) {
                        merged[issue.id] = existing.copy(
                            isAssignedToMe = existing.isAssignedToMe || issue.isAssignedToMe,
                            isCreatedByMe = existing.isCreatedByMe || issue.isCreatedByMe,
                        )
                    } else {
                        merged[issue.id] = issue
                    }
                }
            }

            for (group in spec.groups) {
                val assigned = data["assigned${group.suffix}"].asObj()
                val created = data["created${group.suffix}"].asObj()
                val recents = if (spec.searchesRecent) group.recentNames.map { data[it].asObj() } else emptyList()
                if (assigned == null || created == null || recents.any { it == null }) {
                    error(graphqlErrorMessage(root) ?: "Incomplete issue search response")
                }
                for (recent in recents.filterNotNull()) {
                    val count = (recent["issueCount"].asPrim()?.intOrNull ?: 0).coerceIn(0, 1_000_000)
                    recentTotal += count
                    ingest(recent, markAssigned = false, markCreated = false)
                }
                ingest(assigned, markAssigned = true, markCreated = false)
                ingest(created, markAssigned = false, markCreated = true)
            }

            val items = merged.values.toList()
            return IssueLists(
                items = items,
                total = maxOf(recentTotal, items.size),
                states = states.ifEmpty { IssueFilter.openStates },
            ).sorted(IssueSort.UPDATED)
        }

        internal fun parseIssueDetailResponse(
            root: JsonObject,
            host: String,
            owner: String,
            repo: String,
        ): IssueDetail {
            val repoObj = root["data"].asObj()?.get("repository").asObj()
                ?: error(graphqlErrorMessage(root) ?: "Repository not found")
            val issueObj = repoObj["issue"].asObj()
                ?: error(graphqlErrorMessage(root) ?: "Issue not found")
            val number = issueObj["number"].asPrim()?.longOrNull ?: error("Malformed issue number")
            if (number <= 0L) error("Malformed issue number")

            val timelineObj = issueObj["timelineItems"].asObj()
            val rawNodes = timelineObj?.get("nodes").asArr().orEmpty()
            val items = rawNodes.mapNotNull { el ->
                val obj = el.asObj() ?: return@mapNotNull null
                parseTimelineItem(obj)
            }
            val hasPrev = timelineObj?.get("pageInfo").asObj()?.get("hasPreviousPage").asPrim()?.booleanOrNull == true
            val totalCount = timelineObj?.get("totalCount").asPrim()?.intOrNull ?: 0
            val earlier = if (hasPrev) (totalCount - rawNodes.size).coerceAtLeast(0) else 0

            val rawUrl = issueObj["url"].asPrim()?.contentOrNull
            val safeUrl = GitHubTextSanitizer.validHttpsUrl(rawUrl) ?: "https://$host/$owner/$repo/issues/$number"

            return IssueDetail(
                viewerLogin = GitHubTextSanitizer.validName(root["data"].asObj()?.get("viewer").asObj()?.get("login").asPrim()?.contentOrNull),
                id = GitHubTextSanitizer.validNodeId(issueObj["id"].asPrim()?.contentOrNull),
                host = host,
                owner = owner,
                repo = repo,
                number = number,
                title = GitHubTextSanitizer.cleanLine(issueObj["title"].asPrim()?.contentOrNull.orEmpty()),
                url = safeUrl,
                state = GitHubIssueState.fromWire(issueObj["state"].asPrim()?.contentOrNull),
                stateReason = GitHubIssueStateReason.fromWire(issueObj["stateReason"].asPrim()?.contentOrNull),
                author = GitHubTextSanitizer.validName(
                    issueObj["author"].asObj()?.get("login").asPrim()?.contentOrNull
                ),
                body = GitHubTextSanitizer.cleanBody(
                    issueObj["body"].asPrim()?.contentOrNull.orEmpty(),
                    limit = GitHubTextSanitizer.MAX_BODY_LEN,
                ),
                viewerCanReact = issueObj["viewerCanReact"].asPrim()?.booleanOrNull == true,
                reactions = parseReactionGroups(issueObj["reactionGroups"].asArr()),
                createdAt = issueObj["createdAt"].asPrim()?.contentOrNull.orEmpty(),
                labels = parseIssueLabels(issueObj["labels"].asObj()?.get("nodes").asArr(), DETAIL_LABEL_LIMIT),
                assignees = parseLogins(issueObj["assignees"].asObj()?.get("nodes").asArr(), DETAIL_ASSIGNEE_LIMIT),
                timeline = items,
                earlierItems = earlier,
            )
        }

        internal fun parseReactionResponse(root: JsonObject, add: Boolean): List<ReactionGroup> {
            val op = if (add) "addReaction" else "removeReaction"
            val groups = root["data"].asObj()
                ?.get(op).asObj()
                ?.get("subject").asObj()
                ?.get("reactionGroups").asArr()
                ?: error(graphqlErrorMessage(root) ?: "Reaction update failed")
            return parseReactionGroups(groups)
        }

        private fun parseIssueNode(obj: JsonObject, host: String, viewer: String?): GitHubIssueSummary? {
            val number = obj["number"].asPrim()?.longOrNull ?: return null
            if (number <= 0L) return null
            val rawTitle = obj["title"].asPrim()?.contentOrNull ?: return null
            val repoObj = obj["repository"].asObj() ?: return null
            val owner = GitHubTextSanitizer.validName(
                repoObj["owner"].asObj()?.get("login").asPrim()?.contentOrNull
            ) ?: return null
            val repo = GitHubTextSanitizer.validName(repoObj["name"].asPrim()?.contentOrNull) ?: return null
            val author = GitHubTextSanitizer.validName(
                obj["author"].asObj()?.get("login").asPrim()?.contentOrNull
            )
            val assignees = parseLogins(obj["assignees"].asObj()?.get("nodes").asArr(), ISSUE_ASSIGNEE_LIMIT)
            val createdByMe = viewer != null && author?.equals(viewer, ignoreCase = true) == true
            val assignedToMe = viewer != null && assignees.any { it.equals(viewer, ignoreCase = true) }

            return GitHubIssueSummary(
                host = host,
                owner = owner,
                repo = repo,
                number = number,
                title = GitHubTextSanitizer.cleanLine(rawTitle, GitHubTextSanitizer.MAX_TITLE_LEN),
                url = "https://$host/$owner/$repo/issues/$number",
                state = GitHubIssueState.fromWire(obj["state"].asPrim()?.contentOrNull),
                stateReason = GitHubIssueStateReason.fromWire(obj["stateReason"].asPrim()?.contentOrNull),
                author = author,
                assignees = assignees,
                labels = parseIssueLabels(obj["labels"].asObj()?.get("nodes").asArr(), ISSUE_LABEL_LIMIT),
                commentCount = (obj["comments"].asObj()?.get("totalCount").asPrim()?.intOrNull ?: 0)
                    .coerceIn(0, 1_000_000),
                updatedAt = obj["updatedAt"].asPrim()?.contentOrNull.orEmpty(),
                isAssignedToMe = assignedToMe,
                isCreatedByMe = createdByMe,
            )
        }

        private fun parseIssueLabels(nodes: JsonArray?, limit: Int): List<GitHubIssueLabel> {
            if (nodes == null) return emptyList()
            val seen = HashSet<String>()
            val out = ArrayList<GitHubIssueLabel>()
            for (el in nodes.take(limit)) {
                val obj = el.asObj() ?: continue
                val rawName = obj["name"].asPrim()?.contentOrNull ?: continue
                val name = GitHubTextSanitizer.cleanLine(rawName, GitHubTextSanitizer.MAX_LABEL_LEN)
                if (name.isEmpty() || !seen.add(name.lowercase())) continue
                val color = GitHubTextSanitizer.validHexColor(obj["color"].asPrim()?.contentOrNull)
                out.add(GitHubIssueLabel(name = name, color = color))
            }
            return out
        }

        private fun parseLogins(nodes: JsonArray?, limit: Int): List<String> {
            if (nodes == null) return emptyList()
            val seen = HashSet<String>()
            val out = ArrayList<String>()
            for (el in nodes.take(limit)) {
                val obj = el.asObj() ?: continue
                val login = GitHubTextSanitizer.validName(obj["login"].asPrim()?.contentOrNull) ?: continue
                if (seen.add(login.lowercase())) out.add(login)
            }
            return out
        }

        private fun parseReactionGroups(nodes: JsonArray?): List<ReactionGroup> {
            if (nodes == null) return emptyList()
            return nodes.mapNotNull { el ->
                val obj = el.asObj() ?: return@mapNotNull null
                val content = ReactionContent.fromWire(obj["content"].asPrim()?.contentOrNull)
                    ?: return@mapNotNull null
                val count = obj["reactors"].asObj()?.get("totalCount").asPrim()?.intOrNull ?: 0
                if (count <= 0) return@mapNotNull null
                val reacted = obj["viewerHasReacted"].asPrim()?.booleanOrNull == true
                ReactionGroup(content = content, count = count, viewerHasReacted = reacted)
            }
        }

        private fun parseTimelineItem(obj: JsonObject): IssueTimelineItem? {
            val type = obj["__typename"].asPrim()?.contentOrNull ?: return null
            val actor = GitHubTextSanitizer.validName(
                (obj["author"].asObj() ?: obj["actor"].asObj())?.get("login").asPrim()?.contentOrNull
            )
            val date = obj["createdAt"].asPrim()?.contentOrNull.orEmpty()
            val id = obj["id"].asPrim()?.contentOrNull?.takeIf { it.isNotBlank() } ?: "$type:$date:${actor.orEmpty()}"
            val kind: IssueTimelineItem.Kind = when (type) {
                "IssueComment" -> IssueTimelineItem.Kind.Comment(
                    body = GitHubTextSanitizer.cleanBody(
                        obj["body"].asPrim()?.contentOrNull.orEmpty(),
                        limit = GitHubTextSanitizer.MAX_COMMENT_LEN,
                    ),
                )

                "LabeledEvent" -> {
                    val labelObj = obj["label"].asObj() ?: return null
                    val name = GitHubTextSanitizer.cleanLine(
                        labelObj["name"].asPrim()?.contentOrNull.orEmpty(),
                        GitHubTextSanitizer.MAX_LABEL_LEN,
                    )
                    if (name.isEmpty()) return null
                    val color = GitHubTextSanitizer.validHexColor(labelObj["color"].asPrim()?.contentOrNull)
                    IssueTimelineItem.Kind.Labeled(GitHubIssueLabel(name, color))
                }

                "AssignedEvent" -> {
                    val login = GitHubTextSanitizer.validName(
                        obj["assignee"].asObj()?.get("login").asPrim()?.contentOrNull
                    ) ?: return null
                    IssueTimelineItem.Kind.Assigned(login)
                }

                "CrossReferencedEvent" -> {
                    val source = obj["source"].asObj() ?: return null
                    val number = source["number"].asPrim()?.longOrNull ?: return null
                    if (number <= 0L) return null
                    val title = GitHubTextSanitizer.cleanLine(
                        source["title"].asPrim()?.contentOrNull.orEmpty(),
                        GitHubTextSanitizer.MAX_CROSS_REF_TITLE_LEN,
                    )
                    IssueTimelineItem.Kind.CrossReferenced(
                        number = number,
                        title = title,
                        isPullRequest = source["__typename"].asPrim()?.contentOrNull == "PullRequest",
                    )
                }

                "ClosedEvent" -> IssueTimelineItem.Kind.Closed(
                    reason = GitHubIssueStateReason.fromWire(obj["stateReason"].asPrim()?.contentOrNull),
                )

                "ReopenedEvent" -> IssueTimelineItem.Kind.Reopened
                else -> return null
            }
            return IssueTimelineItem(id = id, actor = actor, date = date, kind = kind)
        }

        private fun graphqlErrorMessage(root: JsonObject): String? =
            root["errors"].asArr()?.firstOrNull().asObj()?.get("message").asPrim()?.contentOrNull

        private fun JsonElement?.asObj(): JsonObject? = this as? JsonObject
        private fun JsonElement?.asArr(): JsonArray? = this as? JsonArray
        private fun JsonElement?.asPrim(): JsonPrimitive? = this as? JsonPrimitive

        /** Sample PRs for Demo Mode so users can inspect PRs before signing in. */
        val demoLists: PullRequestLists = PullRequestLists(
            reviewRequested = listOf(
                GitHubPullSummary(
                    owner = "sheprd-labs",
                    repo = "forecast",
                    number = 415,
                    title = "Add Material You dynamic widget colors",
                    url = "https://github.com/sheprd-labs/forecast/pull/415",
                    author = "maya",
                    branch = "feat/material-you-widget",
                    tone = Home.PullRequest.Tone.READY,
                    additions = 184,
                    deletions = 29,
                    commentsCount = 4,
                    updatedAt = "2026-11-29T13:20:00Z",
                ),
            ),
            mine = listOf(
                GitHubPullSummary(
                    owner = "sheprd-labs",
                    repo = "forecast",
                    number = 412,
                    title = "Fix Glance widget background refresh",
                    url = "https://github.com/sheprd-labs/forecast/pull/412",
                    author = "you",
                    branch = "fix/widget-refresh",
                    tone = Home.PullRequest.Tone.WAITING,
                    additions = 92,
                    deletions = 14,
                    commentsCount = 2,
                    updatedAt = "2026-11-29T14:15:00Z",
                ),
                GitHubPullSummary(
                    owner = "sheprd-labs",
                    repo = "website",
                    number = 88,
                    title = "Tighten hero copy for Android launch",
                    url = "https://github.com/sheprd-labs/website/pull/88",
                    author = "you",
                    branch = "copy/android-launch",
                    draft = true,
                    tone = Home.PullRequest.Tone.OTHER,
                    additions = 31,
                    deletions = 47,
                    commentsCount = 0,
                    updatedAt = "2026-11-28T19:00:00Z",
                ),
            ),
        )
    }
}
