import Foundation

/// Project, view and membership IDs have different lifetimes. A saved view
/// determines membership on the server, even when its filter is unfamiliar.
public struct ProjectChoice: Identifiable, Hashable, Sendable {
    public let id: String
    public let number: Int
    public let title: String
}

public struct ProjectTask: Identifiable, Hashable, Sendable {
    public let id: String
    public let status: String
    public let title: String
    public let issue: IssueTarget?
    public let isPull: Bool
    public let metadata: String
}

public struct ProjectPage<Row: Sendable>: Sendable {
    public let login: String
    public let rows: [Row]
    public let after: String?
    public let organization: Bool
}

/// A completed page stays displayed across reconnects and navigation. Only an
/// explicit request changes the cursor. Cancellation leaves the same page pending.
public struct ProjectPageRequest: Sendable {
    public private(set) var generation = 0
    public private(set) var pending = true
    public private(set) var after: String?

    public init() {}

    public mutating func request(after cursor: String?) {
        generation += 1
        after = cursor
        pending = true
    }

    public mutating func finish(_ ticket: Int) {
        if generation == ticket { pending = false }
    }
}

public struct IssueProject: Hashable, Identifiable, Sendable {
    public struct Option: Hashable, Identifiable, Sendable {
        public let id: String
        public let name: String
    }

    public let id: String
    let project: String
    let field: String
    public let title: String
    public let options: [Option]
    public let status: Option?
    public let fields: [String]

    func permits(_ option: Option, comparedTo old: Self) -> Bool {
        id == old.id && project == old.project && !field.isEmpty && field == old.field &&
            status == old.status && options.contains(option) && option != status
    }
}

public enum TaskAccessError: LocalizedError, Equatable {
    case changed, account, unavailable, uncertain

    public var errorDescription: String? {
        switch self {
        case .changed: "The project changed. Reload and review its current status."
        case .account: "Check your GitHub sign-in and reopen this screen."
        case .unavailable: "Couldn’t load GitHub data. Check your connection and Projects access."
        case .uncertain: "Update unconfirmed. Refresh and check GitHub before trying again."
        }
    }
}

private typealias Object = [String: Any]

private extension Dictionary where Key == String, Value == Any {
    func object(_ key: String) -> Object { self[key] as? Object ?? [:] }
    func text(_ key: String) -> String { self[key] as? String ?? "" }
    func clean(_ key: String) -> String { String(PullRequestAnswer.clean(text(key)).prefix(512)) }
    func nodes(_ key: String) -> [Object] {
        (object(key)["nodes"] as? [Any] ?? []).compactMap { $0 as? Object }
    }
}

extension IssueProject {
    fileprivate init?(_ row: Object) {
        let project = row.object("project")
        let field = project.object("field")
        id = row.text("id")
        self.project = project.text("id")
        self.field = field.text("id")
        guard !id.isEmpty, !self.project.isEmpty else { return nil }
        title = [project.object("owner").clean("login"), project.clean("title")].filter { !$0.isEmpty }.joined(separator: " / ")
        let status = row.object("status")
        self.status = status.text("optionId").isEmpty ? nil : Option(id: status.text("optionId"), name: status.clean("name"))
        options = project["viewerCanUpdate"] as? Bool == true && !self.field.isEmpty
            ? (field["options"] as? [Object] ?? []).compactMap {
                guard !$0.text("id").isEmpty, !$0.clean("name").isEmpty else { return nil }
                return Option(id: $0.text("id"), name: $0.clean("name"))
            } : []
        fields = row.nodes("fieldValues").compactMap { value in
            let name = value.object("field").clean("name")
            guard !name.isEmpty, name != "Status" else { return nil }
            let content = ["value", "date", "title", "name"].map { value.clean($0) }.first { !$0.isEmpty }
                ?? (value["number"] as? NSNumber)?.stringValue ?? ""
            return content.isEmpty ? nil : "\(name) · \(content)"
        }
    }
}

extension ProjectTask {
    fileprivate init?(_ row: Object, project: String) {
        guard row.object("project").text("id") == project, !row.text("id").isEmpty else { return nil }
        id = row.text("id")
        let content = row.object("content")
        title = content.clean("title")
        guard !title.isEmpty else { return nil }
        status = row.object("status").clean("name")
        let type = content.text("__typename")
        isPull = type == "PullRequest"
        if type == "DraftIssue" {
            issue = nil
            metadata = "Draft · No repository"
            return
        }
        let slug = content.object("repository").text("nameWithOwner")
        let parts = slug.components(separatedBy: "/")
        guard (type == "Issue" || isPull), parts.count == 2,
              !IssueSearchQuery.sanitizedRepositories([slug]).isEmpty,
              let number = content["number"] as? UInt64, number > 0 else { return nil }
        issue = IssueTarget(host: PullRequestReader.listHost, owner: parts[0], repo: parts[1], number: number)
        let labels = content.nodes("labels").map { $0.clean("name") }
        let people = content.nodes("assignees").map { "@" + $0.clean("login") }
        metadata = (["\(slug) #\(number)", isPull ? "PR" : content.clean("state").capitalized] + people + labels)
            .joined(separator: " · ")
    }
}

extension GitHubAPI {
    private func taskQuery(_ name: String, _ variables: Object, token: GitHubToken, viewer: String? = nil) async throws -> Object {
        let host = PullRequestReader.listHost
        guard let url = Bundle.module.url(forResource: name, withExtension: "graphql", subdirectory: "Projects")
        else { throw GitHubError.malformed }
        let query = try String(contentsOf: url, encoding: .utf8)
        var request = GitHubHTTP.request(host.graphQL, token: token, method: "POST")
        request.httpBody = try JSONSerialization.data(withJSONObject: ["query": query, "variables": variables])
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        try Task.checkCancellation()
        let response = try await send(request, host: host, limit: .whole(max: Self.graphQLLimit))
        guard response.status == 200 else { throw GitHubHTTP.failure(response, now: now()) }
        guard let root = try JSONSerialization.jsonObject(with: response.body) as? Object,
              root["errors"] == nil, let data = root["data"] as? Object else { throw GitHubError.malformed }
        if let viewer, data.object("viewer").text("login").lowercased() != viewer.lowercased() || viewer.isEmpty {
            throw TaskAccessError.account
        }
        return data
    }

    func projectChoices(owner: String, project: String?, after: String?, login: String, token: GitHubToken) async throws -> ProjectPage<ProjectChoice> {
        var variables = project.map { ["id": $0] } ?? ["owner": owner]
        variables["after"] = after
        let data = try await taskQuery(project == nil ? "ProjectList" : "ProjectViews", variables, token: token, viewer: login)
        let parent = data.object(project == nil ? "repositoryOwner" : "node")
        let key = project == nil ? "projectsV2" : "views"
        guard parent[key] is Object else { throw GitHubError.notFound }
        let rows = parent.nodes(key).compactMap { item -> ProjectChoice? in
            guard let number = item["number"] as? Int, number > 0, !item.text("id").isEmpty else { return nil }
            return ProjectChoice(id: item.text("id"), number: number, title: item.clean(project == nil ? "title" : "name"))
        }
        let page = parent.object(key).object("pageInfo")
        return ProjectPage(login: login, rows: rows, after: page["hasNextPage"] as? Bool == true ? page["endCursor"] as? String : nil,
                           organization: parent.text("__typename") == "Organization")
    }

    func projectTasks(owner: String, organization: Bool, project: ProjectChoice, view: ProjectChoice,
                      after: String?, login: String, token: GitHubToken) async throws -> ProjectPage<ProjectTask> {
        guard owner.range(of: "^[A-Za-z0-9_-]{1,100}$", options: .regularExpression) != nil else { throw GitHubError.malformed }
        let host = PullRequestReader.listHost
        var url = host.restBase.appending(path: "\(organization ? "orgs" : "users")/\(owner)/projectsV2/\(project.number)/views/\(view.number)/items")
        url.append(queryItems: [URLQueryItem(name: "per_page", value: "25")])
        if let after { url.append(queryItems: [URLQueryItem(name: "after", value: after)]) }
        var request = GitHubHTTP.request(url, token: token)
        request.setValue("2026-03-10", forHTTPHeaderField: "X-GitHub-Api-Version")
        let response = try await send(request, host: host, limit: .whole(max: Self.graphQLLimit))
        guard response.status == 200 else { throw GitHubHTTP.failure(response, now: now()) }
        guard let items = try JSONSerialization.jsonObject(with: response.body) as? [Object], items.count <= 25 else { throw GitHubError.malformed }
        let ids = items.compactMap { $0["node_id"] as? String }
        guard ids.count == items.count else { throw GitHubError.malformed }
        let data = try await taskQuery("ProjectItems", ["ids": ids], token: token, viewer: login)
        let rows = (data["nodes"] as? [Any] ?? []).compactMap { ($0 as? Object).flatMap { ProjectTask($0, project: project.id) } }
        return ProjectPage(login: login, rows: rows, after: Self.nextProjectCursor(response.header("link")), organization: organization)
    }

    /// Never follow an authenticated URL supplied by a response.
    static func nextProjectCursor(_ header: String?) -> String? {
        guard let link = header?.components(separatedBy: ",").first(where: { $0.contains("rel=\"next\"") }),
              let url = link.split(separator: ">").first?.split(separator: "<").last,
              let cursor = URLComponents(string: String(url))?.queryItems?.first(where: { $0.name == "after" })?.value,
              !cursor.isEmpty, cursor.count <= 1024 else { return nil }
        return cursor
    }

    func memberships(_ issue: String, login: String, token: GitHubToken) async throws -> [IssueProject] {
        let data = try await taskQuery("IssueProjects", ["id": issue], token: token, viewer: login)
        guard data.object("node")["projectItems"] is Object else { throw GitHubError.notFound }
        return data.object("node").nodes("projectItems").compactMap(IssueProject.init)
    }

    func setStatus(_ option: IssueProject.Option, item: IssueProject, issue: String, login: String, token: GitHubToken) async throws {
        let current = try await memberships(issue, login: login, token: token)
        guard current.contains(where: { $0.permits(option, comparedTo: item) }) else { throw TaskAccessError.changed }
        let variables = ["item": item.id, "project": item.project, "field": item.field, "option": option.id]
        let result = try await taskQuery("SetProjectStatus", variables, token: token)
        guard result.object("updateProjectV2ItemFieldValue").object("projectV2Item").text("id") == item.id else { throw TaskAccessError.uncertain }
    }

    func comment(_ body: String, issue: String, login: String, token: GitHubToken) async throws {
        guard !issue.isEmpty, !body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              body.utf8.count <= 65536 else { throw GitHubError.malformed }
        _ = try await taskQuery("TaskViewer", [:], token: token, viewer: login)
        let result = try await taskQuery("IssueComment", ["body": body, "id": issue], token: token)
        guard !result.object("addComment").object("commentEdge").object("node").text("id").isEmpty else { throw TaskAccessError.uncertain }
    }
}

extension PullRequestReader {
    /// Pin every page and write to the same viewer. Never retry a write with
    /// another token after an ambiguous response.
    private func withTaskViewer<T: Sendable>(
        _ expected: String?, source: Lenders, writing: Bool = false,
        run: @Sendable (GitHubAPI, String, GitHubToken) async throws -> T
    ) async throws -> T {
        let token: GitHubToken
        let login: String
        var borrowed: GitHubLease?
        if let own = try? await signIn?.tokenWithLogin(), expected == nil || expected?.lowercased() == own.login.lowercased() {
            (token, login) = own
        } else {
            guard let lease = try? await tokens.lease(for: Self.listHost, lenders: source.lenders, fetch: source.fetch)
            else { throw TaskAccessError.account }
            borrowed = lease
            (token, login) = (lease.token, lease.login)
        }
        guard !login.isEmpty, expected == nil || login.lowercased() == expected?.lowercased() else { throw TaskAccessError.account }
        do {
            try Task.checkCancellation()
            return try await run(api, login, token)
        } catch GitHubError.unauthorized {
            if let borrowed { await tokens.rejected(borrowed) }
            throw TaskAccessError.account
        } catch let error as TaskAccessError {
            throw error
        } catch {
            throw writing ? TaskAccessError.uncertain : TaskAccessError.unavailable
        }
    }

    public func projectChoices(owner: String, project: String?, after: String?, login: String?, source: Lenders) async throws -> ProjectPage<ProjectChoice> {
        try await withTaskViewer(login, source: source) { api, viewer, token in
            try await api.projectChoices(owner: owner.isEmpty ? viewer : owner, project: project, after: after, login: viewer, token: token)
        }
    }

    public func projectTasks(owner: String, organization: Bool, project: ProjectChoice, view: ProjectChoice,
                             after: String?, login: String, source: Lenders) async throws -> ProjectPage<ProjectTask> {
        try await withTaskViewer(login, source: source) { api, viewer, token in
            try await api.projectTasks(owner: owner.isEmpty ? viewer : owner, organization: organization,
                                       project: project, view: view, after: after, login: viewer, token: token)
        }
    }

    public func memberships(_ issue: String, login: String, source: Lenders) async throws -> [IssueProject] {
        try await withTaskViewer(login, source: source) { api, viewer, token in
            try await api.memberships(issue, login: viewer, token: token)
        }
    }

    public func setStatus(_ option: IssueProject.Option, item: IssueProject, issue: String, login: String, source: Lenders) async throws {
        try await withTaskViewer(login, source: source, writing: true) { api, viewer, token in
            try await api.setStatus(option, item: item, issue: issue, login: viewer, token: token)
        }
    }

    public func comment(_ body: String, issue: String, login: String, source: Lenders) async throws {
        try await withTaskViewer(login, source: source, writing: true) { api, viewer, token in
            try await api.comment(body, issue: issue, login: viewer, token: token)
        }
    }
}
