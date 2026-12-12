package org.sheprd.github

import kotlinx.coroutines.runBlocking
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import org.junit.Assert.*
import org.junit.Test
import org.sheprd.model.Home
import org.sheprd.model.NewOptions
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.model.SheprdJson
import java.io.IOException

class ProjectTasksTests {
    private val replies = ArrayDeque<String>()
    private val paths = mutableListOf<String>()
    private val api = GitHubClient(OkHttpClient.Builder().addInterceptor { chain ->
        val request = chain.request()
        assertEquals("api.github.com", request.url.host)
        paths.add(request.url.encodedPath)
        if (replies.isEmpty()) throw IOException("Lost response")
        Response.Builder().request(request).code(200).protocol(Protocol.HTTP_1_1).message("OK")
            .body(replies.removeFirst().toResponseBody()).build()
    }.build()).projects

    @Test fun unauthorizedReadsAndWritesSignalLeaseEvictionWithoutReplay() = runBlocking {
        var requests = 0
        val rejected = GitHubClient(OkHttpClient.Builder().addInterceptor { chain ->
            val viewer = ++requests == 2
            Response.Builder().request(chain.request()).code(if (viewer) 200 else 401)
                .protocol(Protocol.HTTP_1_1).message("Fixture")
                .body("""{"data":{"viewer":{"login":"me"}}}""".toResponseBody()).build()
        }.build()).projects
        val read = runCatching { rejected.memberships("fixture", "I", "me") }
        assertTrue(read.exceptionOrNull() is ProjectTasks.Unauthorized)
        assertEquals(1, requests)
        val write = runCatching { rejected.comment("fixture", "I", "me", "Hello") }
        assertTrue(write.exceptionOrNull() is ProjectTasks.Unauthorized)
        assertEquals(3, requests)
    }

    @Test fun savedViewUsesOnlyItsProjectAndIgnoresLinkHost() = runBlocking {
        replies.add("""{"data":{"viewer":{"login":"me"},"repositoryOwner":{"__typename":"Organization","projectsV2":{"nodes":[{"id":"p","title":"Maps","number":7}]}}}}""")
        replies.add("""{"data":{"viewer":{"login":"me"},"node":{"views":{"nodes":[{"id":"v","name":"Mine","number":8}]}}}}""")
        replies.add("""[{"node_id":"row"},{"node_id":"other"}]""")
        replies.add("""{"data":{"viewer":{"login":"me"},"nodes":[
            {"id":"row","project":{"id":"p"},"content":{"__typename":"Issue","title":"Test","number":42,"repository":{"nameWithOwner":"luma/atlas"}}},
            {"id":"other","project":{"id":"different"},"content":{"__typename":"DraftIssue","title":"Wrong project"}}
        ]}}""")
        val projects = api.choices("fixture", "luma", null, null, "me")
        val views = api.choices("fixture", "luma", projects.rows.single().id, null, "me")
        val result = api.items("fixture", "luma", projects.organization, projects.rows.single(), views.rows.single(), null, "me")
        assertEquals("/orgs/luma/projectsV2/7/views/8/items", paths[2])
        assertEquals(42L, result.rows.single().issue?.number)
        assertEquals("abc/123", ProjectTasks.nextCursor("""<https://other.invalid/path?after=abc%2F123>; rel="next""" + '"'))
    }

    @Test fun staleStatusStopsBeforeMutation() = runBlocking {
        val json = """{"data":{"viewer":{"login":"me"},"node":{"projectItems":{"nodes":[
            {"id":"row","project":{"id":"p","title":"Maps","viewerCanUpdate":true,
            "field":{"id":"f","options":[{"id":"started","name":"Started"}]}},"status":{"name":"Ready","optionId":"ready"}}
        ]}}}}"""
        replies.add(json)
        replies.add(json.replace("ready", "done"))
        val item = api.memberships("fixture", "I", "me").single()
        val option = item.options.single()
        val failure = runCatching { api.setStatus("fixture", "I", "me", item, option) }.exceptionOrNull()
        assertTrue(failure is ProjectTasks.Changed)
        assertEquals(2, paths.size)
        replies.add(json)
        replies.add("""{"data":{"updateProjectV2ItemFieldValue":{"projectV2Item":{"id":"row"}}}}""")
        api.setStatus("fixture", "I", "me", item, option)
        assertEquals(4, paths.size)
    }

    @Test fun viewerChangeAndLostAnswerNeverReplayComment() = runBlocking {
        replies.add("""{"data":{"viewer":{"login":"other"}}}""")
        assertTrue(runCatching { api.comment("fixture", "I", "me", "Draft") }.isFailure)
        assertEquals(1, paths.size)
        replies.add("""{"data":{"viewer":{"login":"me"}}}""")
        assertTrue(runCatching { api.comment("fixture", "I", "me", "Draft") }.exceptionOrNull() is IOException)
        assertEquals(3, paths.size)
    }

    @Test fun projectPermissionBelongsToOneMembership() = runBlocking {
        replies.add(checkNotNull(javaClass.getResourceAsStream("/github/issue_projects.json")).bufferedReader().use { it.readText() })
        val items = api.memberships("fixture", "I", "me")
        assertEquals(2, items.size)
        assertEquals(listOf("Size · 3"), items[0].fields)
        assertTrue(items[1].options.isEmpty())
        assertFalse(items[0].permits(items[0].options.single(), items[1]))
    }

    @Test fun issueCreationCapabilityIsOptional() {
        assertFalse(SheprdJson.decodeFromString<NewOptions>("{}").issueTasks)
        assertTrue(SheprdJson.decodeFromString<NewOptions>("""{"issue_tasks":true}""").issueTasks)
    }

    @Test fun issueMatchStaysInRepository() {
        val ws = Home.Workspace(id = "w", label = "#42 Offline", cwd = "/atlas",
            github = Home.GitHubRepository(owner = "luma", name = "atlas"))
        val task = NewWorkspaceRequest.IssueTask("luma/atlas", 42, "0".repeat(32))
        assertEquals(42L, IssueWorktrees.linkedIssue(ws, null)?.number)
        assertEquals(42L, IssueWorktrees.linkedIssue(ws.copy(label = "renamed"), task)?.number)
        assertNull(IssueWorktrees.linkedIssue(ws.copy(label = "renamed"), task.copy(repository = "other/atlas")))
    }
}
