package org.sheprd.github

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.*
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import org.sheprd.github.ReviewAction.*
import org.sheprd.model.DiffLine
import org.sheprd.model.SheprdJson

enum class ReviewOutcome(val message: String) {
    ACCEPTED("GitHub accepted the change."),
    CHANGED("The account, permissions or revision changed. Refresh and review again."),
    REFUSED("GitHub refused the action. Check permissions, repository rules and rate limits."),
    UNCERTAIN("Response lost. Check GitHub before trying again. Nothing will be retried automatically."),
}

private fun payload(vararg values: Pair<String, Any>) = buildJsonObject {
    values.forEach { (key, value) ->
        when (value) {
            is JsonElement -> put(key, value)
            is Number -> put(key, value)
            is String -> put(key, value)
            else -> error("Invalid review input")
        }
    }
}

private class Endpoint(val target: GitHubPullSummary) {
    private val host = target.host.lowercase()
    init {
        require(validHost(host) && validSegment(target.owner) && validSegment(target.repo) && target.number > 0)
    }
    private val cloud = host == "github.com" || host.matches(Regex("[a-z0-9-]+[.]ghe[.]com"))
    private val base = if (cloud) "https://api.$host" else "https://$host/api"
    val graph = "$base/graphql"
    val repo = (if (cloud) base else "$base/v3") + "/repos/${target.fullRepo}"
    val pull = "$repo/pulls/${target.number}"
}

private fun request(url: String, token: String, method: String = "GET", body: JsonObject? = null): Request {
    require(token.isNotBlank())
    val bytes = body?.toString()?.encodeToByteArray()
    require((bytes?.size ?: 0) <= 512 * 1024)
    return Request.Builder().url(url).header("Authorization", "Bearer $token")
        .header("Accept", "application/vnd.github+json")
        .method(method, bytes?.toRequestBody("application/json".toMediaType())).build()
}

internal fun HostedReview.requestFor(action: ReviewAction, token: String): Request {
    val endpoint = Endpoint(target)
    val pull = endpoint.pull
    fun graph(field: String, input: JsonObject, result: String, fields: String = "id"): Request {
        val type = field.replaceFirstChar { it.uppercase() } + "Input!"
        val query = "mutation(\$input:$type){ result:$field(input:\$input){ value:$result{ $fields } } }"
        return request(endpoint.graph, token, "POST", payload("query" to query, "variables" to payload("input" to input)))
    }
    return when (action) {
        is Publish -> request(pull + "/reviews", token, "POST", payload(
            "commit_id" to head, "event" to action.verdict.name, "body" to action.body,
            "comments" to JsonArray(action.notes.map { payload("path" to it.path, "side" to it.side, "line" to it.line, "body" to it.body) }),
        ))
        is Reply -> graph("addPullRequestReviewThreadReply", payload("pullRequestReviewThreadId" to action.id, "body" to action.text), "comment")
        is Resolve -> graph(if (action.value) "resolveReviewThread" else "unresolveReviewThread", payload("threadId" to action.id), "thread")
        is Viewed -> graph(if (action.value) "markFileAsViewed" else "unmarkFileAsViewed",
            payload("pullRequestId" to id, "path" to action.path), "pullRequest")
        is Draft -> graph(if (action.value) "convertPullRequestToDraft" else "markPullRequestReadyForReview",
            payload("pullRequestId" to id), "pullRequest")
        is Close -> request(pull, token, "PATCH", payload("state" to if (action.value) "closed" else "open"))
        is Edit -> request(pull, token, "PATCH", payload("title" to action.title, "body" to action.body))
        is Reviewer -> {
            val key = if (action.name.startsWith('/')) "team_reviewers" else "reviewers"
            request("$pull/requested_reviewers", token, if (action.remove) "DELETE" else "POST",
                payload(key to JsonArray(listOf(JsonPrimitive(action.name.removePrefix("/"))))))
        }
        is Rerun -> request("${endpoint.repo}/actions/runs/${action.run}/rerun-failed-jobs", token, "POST", payload())
        is Merge -> graph("mergePullRequest", payload("pullRequestId" to id, "expectedHeadOid" to head,
            "mergeMethod" to action.method.name), "pullRequest", "id state")
    }
}

private fun Response.json(limit: Long = 2L * 1024 * 1024): JsonElement {
    check(isSuccessful) { "GitHub request failed ($code)" }
    val source = checkNotNull(body).source()
    check(!source.request(limit + 1)) { "Response too large. Open on GitHub." }
    return SheprdJson.parseToJsonElement(source.readUtf8())
}

/** Read and preflight with one credential. No write retries or authenticated redirects. */
class HostedReviewApi internal constructor(http: OkHttpClient) {
    private val client = http.newBuilder().followRedirects(false).followSslRedirects(false).retryOnConnectionFailure(false).build()

    suspend fun read(target: GitHubPullSummary, token: String): HostedReview = withContext(Dispatchers.IO) {
        val vars = payload("owner" to target.owner, "repo" to target.repo, "number" to target.number)
        val query = payload("query" to HostedReview.query, "variables" to vars)
        val call = request(Endpoint(target).graph, token, "POST", query)
        client.newCall(call).execute().use { HostedReview(target, it.json().jsonObject) }
    }

    suspend fun submit(confirmed: HostedReview, action: ReviewAction, token: String): ReviewOutcome = withContext(Dispatchers.IO) {
        val fresh = read(confirmed.target, token)
        if (!fresh.permits(action, confirmed)) return@withContext ReviewOutcome.CHANGED
        val call = fresh.requestFor(action, token)
        ensureActive()
        try {
            client.newCall(call).execute().use { response ->
                when {
                    response.code in 400..499 -> ReviewOutcome.REFUSED
                    !response.isSuccessful -> ReviewOutcome.UNCERTAIN
                    call.url.encodedPath.endsWith("/graphql") -> {
                        val root = response.json().jsonObject
                        val result = root.obj("data").obj("result").obj("value")
                        when {
                            "errors" in root || result.str("id").isEmpty() -> ReviewOutcome.UNCERTAIN
                            action is Merge && (result.str("id") != confirmed.id || result.str("state") != "MERGED") -> ReviewOutcome.UNCERTAIN
                            else -> ReviewOutcome.ACCEPTED
                        }
                    }
                    else -> ReviewOutcome.ACCEPTED
                }
            }
        } catch (_: Exception) { ReviewOutcome.UNCERTAIN }
    }

    suspend fun files(review: HostedReview, token: String): Map<String, List<DiffLine>> = withContext(Dispatchers.IO) {
        val call = request(Endpoint(review.target).pull + "/files?per_page=100", token)
        val patches = client.newCall(call).execute().use { it.json(4L * 1024 * 1024).jsonArray }
        val fresh = read(review.target, token)
        check(fresh.matchesRevision(review))
        var budget = 2 * 1024 * 1024
        buildMap {
            for (entry in patches) {
                val path = entry.jsonObject.str("filename")
                val patch = entry.jsonObject.str("patch")
                val bytes = patch.toByteArray().size
                if (path in review.files && bytes in 1..minOf(budget, 128 * 1024)) {
                    put(path, parsePatch(patch))
                    budget -= bytes
                }
            }
        }
    }

    suspend fun log(review: HostedReview, job: Long, token: String): String = withContext(Dispatchers.IO) {
        require(review.checks.any { it.failed && it.job == job })
        val call = request(Endpoint(review.target).repo + "/actions/jobs/$job/logs", token)
        client.newCall(call).execute().use { response ->
            if (!response.isRedirect) return@use excerpt(response)
            val url = checkNotNull(response.header("Location"))
            require(url.startsWith("https://"))
            // A signed storage URL gets a fresh request without GitHub credentials.
            client.newCall(Request.Builder().url(url).build()).execute().use { excerpt(it) }
        }
    }

    private fun excerpt(response: Response): String {
        check(response.isSuccessful)
        val input = checkNotNull(response.body).byteStream()
        val tail = okio.Buffer()
        val chunk = ByteArray(16384)
        var total = 0
        while (true) {
            val n = input.read(chunk)
            if (n < 0) break
            total += n
            check(total <= 64 * 1024 * 1024)
            tail.write(chunk, 0, n)
            if (tail.size > 262144) tail.skip(tail.size - 262144)
        }
        val lines = tail.readUtf8().lineSequence().map {
            it.replace(Regex("\u001B\\[[0-9;]*m"), "").filterNot { ch -> ch.isISOControl() || ch in '\u202a'..'\u202e' || ch in '\u2066'..'\u2069' }
        }.toList()
        val end = lines.indexOfLast { "##[error]" in it }.takeIf { it >= 0 } ?: lines.lastIndex
        val text = lines.subList(maxOf(0, end - 80), end + 1).joinToString("\n").trim()
        return text.encodeToByteArray().takeLast(8192).toByteArray().decodeToString()
    }
}

internal fun parsePatch(patch: String): List<DiffLine> {
    val hunk = Regex("^@@ -(\\d+)(?:,\\d+)? [+](\\d+)(?:,\\d+)? @@")
    var old = 0
    var new = 0
    var inside = false
    return patch.lineSequence().map { row ->
        val header = hunk.find(row)
        when {
            header != null -> {
                old = header.groupValues[1].toIntOrNull() ?: 0
                new = header.groupValues[2].toIntOrNull() ?: 0
                inside = true
                DiffLine(DiffLine.Kind.HUNK, text = row)
            }
            !inside -> DiffLine(DiffLine.Kind.META, text = row)
            row.startsWith("+") -> DiffLine(DiffLine.Kind.ADDED, new = new++, text = row.drop(1))
            row.startsWith("-") -> DiffLine(DiffLine.Kind.REMOVED, old = old++, text = row.drop(1))
            row.startsWith(" ") -> DiffLine(DiffLine.Kind.CONTEXT, old++, new++, row.drop(1))
            else -> DiffLine(DiffLine.Kind.META, text = row)
        }
    }.toList()
}
