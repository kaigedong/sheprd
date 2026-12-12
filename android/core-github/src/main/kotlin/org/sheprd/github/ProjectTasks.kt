package org.sheprd.github

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.*
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.sheprd.model.SheprdJson
import java.util.concurrent.TimeUnit

data class ProjectChoice(val id: String, val number: Int, val title: String) : java.io.Serializable
data class ProjectPage<T>(val login: String, val rows: List<T>, val after: String?, val organization: Boolean)
data class ProjectTask(
    val id: String,
    val status: String,
    val title: String,
    val metadata: String,
    val issue: GitHubIssueSummary? = null,
    val pull: GitHubPullSummary? = null,
)
data class StatusOption(val id: String, val name: String)
data class IssueProject(
    val id: String,
    val project: String,
    val field: String,
    val title: String,
    val options: List<StatusOption>,
    val status: StatusOption?,
    val fields: List<String>,
) {
    fun permits(option: StatusOption, old: IssueProject): Boolean =
        id == old.id && project == old.project && field.isNotEmpty() && field == old.field &&
            status == old.status && option in options && status != option
}

private fun JsonObject.obj(key: String) = this[key] as? JsonObject ?: JsonObject(emptyMap())
private fun JsonObject.text(key: String) = (this[key] as? JsonPrimitive)?.contentOrNull.orEmpty()
private fun JsonObject.clean(key: String) = GitHubTextSanitizer.cleanLine(text(key))
private fun JsonObject.array(key: String) = (this[key] as? JsonArray).orEmpty().filterIsInstance<JsonObject>()
private fun JsonObject.nodes(key: String) = obj(key).array("nodes")

internal fun projectTask(row: JsonObject, project: String): ProjectTask? {
    if (row.obj("project").text("id") != project || row.text("id").isBlank()) return null
    val content = row.obj("content")
    val title = content.clean("title").ifBlank { return null }
    val status = row.obj("status").clean("name")
    val type = content.text("__typename")
    if (type == "DraftIssue") return ProjectTask(row.text("id"), status, title, "Draft · No repository")
    val parts = content.obj("repository").text("nameWithOwner").split('/')
    if (parts.size != 2 || type !in setOf("Issue", "PullRequest")) return null
    val owner = GitHubTextSanitizer.validName(parts[0]) ?: return null
    val repo = GitHubTextSanitizer.validName(parts[1]) ?: return null
    val number = content.text("number").toLongOrNull()?.takeIf { it > 0 } ?: return null
    val ref = "$owner/$repo #$number"
    if (type == "PullRequest") {
        val pr = GitHubPullSummary(owner = owner, repo = repo, number = number, title = title,
            url = "https://github.com/$owner/$repo/pull/$number")
        return ProjectTask(row.text("id"), status, title, "$ref · PR", pull = pr)
    }
    val labels = content.nodes("labels").map { it.clean("name") }
    val people = content.nodes("assignees").map { "@" + it.clean("login") }
    val state = GitHubIssueState.fromWire(content.text("state"))
    val summary = GitHubIssueSummary(owner = owner, repo = repo, number = number, title = title, state = state)
    val metadata = (listOf(ref, state.name.lowercase()) + people + labels).joinToString(" · ")
    return ProjectTask(row.text("id"), status, title, metadata, issue = summary)
}

internal fun membership(row: JsonObject): IssueProject? {
    val project = row.obj("project")
    val field = project.obj("field")
    if (row.text("id").isEmpty() || project.text("id").isEmpty()) return null
    val options = if (project.text("viewerCanUpdate") == "true" && field.text("id").isNotEmpty()) {
        field.array("options").map { StatusOption(it.text("id"), it.clean("name")) }
            .filter { it.id.isNotEmpty() && it.name.isNotEmpty() }
    } else emptyList()
    val fields = row.nodes("fieldValues").mapNotNull { item ->
        val name = item.obj("field").clean("name")
        if (name.isEmpty() || name == "Status") return@mapNotNull null
        val value = listOf("value", "date", "title", "name", "number").map { item.clean(it) }
            .firstOrNull { it.isNotEmpty() } ?: return@mapNotNull null
        "$name · $value"
    }
    val status = row.obj("status")
    val selected = status.text("optionId").takeIf { it.isNotEmpty() }?.let { StatusOption(it, status.clean("name")) }
    val title = listOf(project.obj("owner").clean("login"), project.clean("title")).filter { it.isNotEmpty() }.joinToString(" / ")
    return IssueProject(row.text("id"), project.text("id"), field.text("id"), title, options, selected, fields)
}

/** Tasks use the direct client's connection pool. No redirects, replay or token-bearing Link URLs. */
class ProjectTasks internal constructor(http: OkHttpClient) {
    private val client = http.newBuilder().followRedirects(false).retryOnConnectionFailure(false)
        .callTimeout(30, TimeUnit.SECONDS).build()

    private suspend fun request(req: Request, token: String): Pair<JsonElement, String?> {
        currentCoroutineContext().ensureActive()
        check(token.isNotBlank()) { "Check your GitHub sign-in." }
        val request = req.newBuilder().header("Authorization", "Bearer $token")
            .header("Accept", "application/vnd.github+json").build()
        client.newCall(request).execute().use { res ->
            if (res.code == 401) throw Unauthorized()
            check(res.isSuccessful) { "GitHub (${res.code}). Check access or retry later." }
            val input = checkNotNull(res.body).source()
            check(!input.request(2_097_153)) { "GitHub response too large." }
            val json = SheprdJson.parseToJsonElement(input.readUtf8())
            return json to nextCursor(res.header("Link"))
        }
    }

    private suspend fun query(token: String, name: String, variables: JsonObject, viewer: String? = null): JsonObject {
        val document = checkNotNull(javaClass.getResourceAsStream("/$name.graphql")).bufferedReader().use { it.readText() }
        val payload = buildJsonObject { put("query", document); put("variables", variables) }
        val req = Request.Builder().url("https://api.github.com/graphql")
            .post(payload.toString().toRequestBody("application/json".toMediaType())).build()
        val root = request(req, token).first.jsonObject
        check(root["errors"] == null && root["data"] is JsonObject) { "Check GitHub access and refresh." }
        val data = root.obj("data")
        if (viewer != null) check(viewer.isNotBlank() && viewer.equals(data.obj("viewer").text("login"), true)) {
            "GitHub account changed. Reopen this screen."
        }
        return data
    }

    suspend fun choices(token: String, owner: String, project: String?, after: String?, login: String?) = withContext(Dispatchers.IO) {
        val who = login ?: query(token, "TaskViewer", buildJsonObject {}).obj("viewer").text("login")
        val variables = buildJsonObject {
            if (project == null) put("owner", owner.ifBlank { who }) else put("id", project)
            after?.let { put("after", it) }
        }
        val data = query(token, if (project == null) "ProjectList" else "ProjectViews", variables, who)
        val parent = data.obj(if (project == null) "repositoryOwner" else "node")
        val key = if (project == null) "projectsV2" else "views"
        check(parent[key] is JsonObject) { "Projects unavailable. Check owner and access." }
        val rows = parent.nodes(key).mapNotNull {
            val number = it.text("number").toIntOrNull()?.takeIf { n -> n > 0 } ?: return@mapNotNull null
            ProjectChoice(it.text("id").ifBlank { return@mapNotNull null }, number, it.clean(if (project == null) "title" else "name"))
        }
        val info = parent.obj(key).obj("pageInfo")
        ProjectPage(who, rows, info.text("endCursor").takeIf { it.isNotBlank() && info.text("hasNextPage") == "true" },
            parent.text("__typename") == "Organization")
    }

    suspend fun items(token: String, owner: String, organization: Boolean, project: ProjectChoice,
                      view: ProjectChoice, after: String?, login: String) = withContext(Dispatchers.IO) {
        val slug = owner.ifBlank { login }
        require(slug.matches(Regex("[A-Za-z0-9_-]{1,100}")))
        val path = if (organization) "orgs" else "users"
        val url = "https://api.github.com/$path/$slug/projectsV2/${project.number}/views/${view.number}/items"
            .toHttpUrl().newBuilder().addQueryParameter("per_page", "25")
        after?.let { url.addQueryParameter("after", it) }
        val req = Request.Builder().url(url.build()).header("X-GitHub-Api-Version", "2026-03-10").build()
        val (items, cursor) = request(req, token)
        require(items.jsonArray.size <= 25)
        val ids = items.jsonArray.map { it.jsonObject.text("node_id").also { id -> require(id.isNotEmpty()) } }
        val data = query(token, "ProjectItems", buildJsonObject { put("ids", JsonArray(ids.map { JsonPrimitive(it) })) }, login)
        ProjectPage(login, data.array("nodes").mapNotNull { projectTask(it, project.id) }, cursor, organization)
    }

    suspend fun memberships(token: String, issue: String, login: String) = withContext(Dispatchers.IO) {
        val node = query(token, "IssueProjects", buildJsonObject { put("id", issue) }, login).obj("node")
        check(node["projectItems"] is JsonObject)
        node.nodes("projectItems").mapNotNull(::membership)
    }

    suspend fun setStatus(token: String, issue: String, login: String, item: IssueProject, option: StatusOption) =
        withContext(Dispatchers.IO) {
            if (memberships(token, issue, login).none { it.permits(option, item) }) throw Changed()
            val result = query(token, "SetProjectStatus", buildJsonObject {
                put("project", item.project)
                put("item", item.id)
                put("field", item.field)
                put("option", option.id)
            })
            check(result.obj("updateProjectV2ItemFieldValue").obj("projectV2Item").text("id") == item.id)
        }

    suspend fun comment(token: String, issue: String, login: String, body: String) = withContext(Dispatchers.IO) {
        require(issue.isNotEmpty() && body.isNotBlank() && body.toByteArray().size <= 65536)
        query(token, "TaskViewer", buildJsonObject {}, login)
        val result = query(token, "IssueComment", buildJsonObject { put("id", issue); put("body", body) })
        check(result.obj("addComment").obj("commentEdge").obj("node").text("id").isNotEmpty())
    }

    class Unauthorized : Exception("GitHub (401). Check your sign-in.")
    class Changed : Exception("Project changed. Refresh and review its current status.")

    companion object {
        internal fun nextCursor(header: String?) = header?.split(',')?.firstOrNull { "rel=\"next\"" in it }
            ?.substringBefore('>')?.substringAfter('<')?.toHttpUrlOrNull()?.queryParameter("after")
            ?.takeIf { it.length in 1..1024 }
    }
}
