import Foundation
import Testing
@testable import SheprdGitHub
@testable import SheprdRemoteCore

struct ProjectTaskTests {
    private let token = GitHubToken("fixture")

    private func response(_ body: String) -> GitHubResponse {
        GitHubResponse(status: 200, body: Data(body.utf8))
    }

    @Test func returningOrReconnectingDoesNotRequestPageOne() {
        var page = ProjectPageRequest()
        #expect(page.pending)
        page.finish(page.generation)
        #expect(!page.pending)
        let first = page.generation
        page.request(after: "more")
        page.finish(first)
        #expect(page.pending)
        #expect(page.after == "more")
        page.finish(page.generation)
        #expect(!page.pending)
        #expect(page.after == "more")
        page.request(after: nil)
        #expect(page.pending)
        #expect(page.after == nil)
    }

    @Test func pagesUseSavedViewAndNeverForwardAuthorizationToALinkHost() async throws {
        let page = GitHubResponse(status: 200, headers: ["Link": #"<https://other.invalid/path?after=abc%2F123>; rel="next""#],
                                  body: Data(#"[{"node_id":"row"}]"#.utf8))
        let fake = FakeTransport([
            response(#"{"data":{"viewer":{"login":"me"},"repositoryOwner":{"__typename":"Organization","projectsV2":{"nodes":[{"id":"p","number":7,"title":"Maps"}],"pageInfo":{"hasNextPage":false}}}}}"#),
            response(#"{"data":{"viewer":{"login":"me"},"node":{"views":{"nodes":[{"id":"v","number":8,"name":"Mine"}],"pageInfo":{"hasNextPage":false}}}}}"#),
            page,
            response(#"{"data":{"viewer":{"login":"me"},"nodes":[{"id":"row","project":{"id":"p"},"status":{"name":"Ready"},"content":{"__typename":"Issue","title":"Test","number":42,"repository":{"nameWithOwner":"luma/atlas"}}}]}}"#),
        ])
        let api = GitHubAPI(transport: fake.transport)
        let projects = try await api.projectChoices(owner: "luma", project: nil, after: nil, login: "me", token: token)
        let project = try #require(projects.rows.first)
        let views = try await api.projectChoices(owner: "luma", project: project.id, after: nil, login: "me", token: token)
        let view = try #require(views.rows.first)
        let tasks = try await api.projectTasks(owner: "luma", organization: projects.organization, project: project,
                                               view: view, after: nil, login: "me", token: token)
        #expect(tasks.rows.first?.issue?.number == 42)
        #expect(tasks.rows.first?.status == "Ready")
        #expect(tasks.after == "abc/123")
        #expect(fake.requests[2].url?.path == "/orgs/luma/projectsV2/7/views/8/items")
        #expect(fake.requests.allSatisfy { $0.url?.host == "api.github.com" })
    }

    @Test func projectWritesRecheckTheFieldAndItem() async throws {
        let json = #"{"data":{"viewer":{"login":"me"},"node":{"projectItems":{"nodes":[{"id":"row","project":{"id":"p","title":"Maps","viewerCanUpdate":true,"field":{"id":"f","options":[{"id":"started","name":"Started"}]}},"status":{"name":"Ready","optionId":"ready"}}]}}}}"#
        let fake = FakeTransport([response(json), response(json.replacingOccurrences(of: "ready", with: "done")), response(json),
            response(#"{"data":{"updateProjectV2ItemFieldValue":{"projectV2Item":{"id":"row"}}}}"#)])
        let api = GitHubAPI(transport: fake.transport)
        let items = try await api.memberships("I", login: "me", token: token)
        let item = try #require(items.first)
        let option = try #require(item.options.first)
        await #expect(throws: TaskAccessError.changed) {
            try await api.setStatus(option, item: item, issue: "I", login: "me", token: token)
        }
        #expect(fake.requests.count == 2)
        try await api.setStatus(option, item: item, issue: "I", login: "me", token: token)
        let data = try #require(fake.requests.last?.httpBody)
        let jsonObject = try JSONSerialization.jsonObject(with: data) as? [String: Any]
        #expect(jsonObject?["variables"] as? [String: String] == ["project": "p", "item": "row", "field": "f", "option": "started"])
    }

    @Test func commentRefusesDifferentViewerAndDoesNotRetryLostResponse() async throws {
        let fake = FakeTransport([response(#"{"data":{"viewer":{"login":"other"}}}"#),
                                  response(#"{"data":{"viewer":{"login":"me"}}}"#)])
        let api = GitHubAPI(transport: fake.transport)
        await #expect(throws: TaskAccessError.account) {
            try await api.comment("A draft", issue: "I", login: "me", token: token)
        }
        #expect(fake.requests.count == 1)
        await #expect(throws: URLError.self) {
            try await api.comment("A draft", issue: "I", login: "me", token: token)
        }
        #expect(fake.requests.count == 3)
    }

    @Test func projectPermissionBelongsToOneMembership() async throws {
        let fake = FakeTransport([try GitHubFixtures.response("issue_projects")])
        let api = GitHubAPI(transport: fake.transport)
        let items = try await api.memberships("I", login: "me", token: token)
        try #require(items.count == 2)
        #expect(items[0].fields == ["Size · 3"])
        #expect(items[1].options.isEmpty)
        let option = try #require(items[0].options.first)
        #expect(!items[0].permits(option, comparedTo: items[1]))
    }

    @Test func issueCreationCapabilityIsOptional() throws {
        let old = Data(#"{"agents":[],"recent":[],"roots":[]}"#.utf8)
        let current = Data(#"{"agents":[],"recent":[],"roots":[],"issue_tasks":true}"#.utf8)
        #expect(try JSONDecoder().decode(NewOptions.self, from: old).issueTasks == nil)
        #expect(try JSONDecoder().decode(NewOptions.self, from: current).issueTasks == true)
    }

    @Test func returnLinkRequiresTheRightRepository() throws {
        var workspace = GitHubFixtures.workspace()
        workspace.label = "#42 Offline maps"
        #expect(IssueWorktrees.linkedIssue(workspace, confirmed: nil)?.number == 42)
        let target = try #require(IssueWorktrees.linkedIssue(workspace, confirmed: nil))
        workspace.label = "renamed"
        #expect(IssueWorktrees.linkedIssue(workspace, confirmed: target) == target)
        workspace.github?.repo = "different"
        #expect(IssueWorktrees.linkedIssue(workspace, confirmed: target) == nil)
        let task = NewWorkspaceRequest.IssueTask(repository: "luma/atlas", number: 42)
        #expect(task.creationID.count == 33)
        #expect(task.creationID == "t" + task.request)
    }
}
