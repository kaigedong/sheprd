import Foundation
import SheprdRemoteCore

/// Where an issue already has a worktree across paired computers, and which
/// computers hold a checkout of its repository to create a new worktree from.
public struct IssueWorktrees: Hashable, Sendable {
    public var target: IssueTarget
    public var title: String?

    public init(target: IssueTarget, title: String? = nil) {
        self.target = target
        self.title = title
    }

    public init(_ issue: GitHubSearchIssue) {
        self.init(
            target: IssueTarget(host: issue.host, owner: issue.owner, repo: issue.repo, number: issue.number),
            title: issue.title
        )
    }

    /// GitHub's default branch name for this issue, matching `RepositoryItem.issueBranch`.
    public var defaultBranch: String {
        let slug = RepositoryItem.slug(title ?? "", limit: 60)
        return slug.isEmpty ? "\(target.number)" : "\(target.number)-\(slug)"
    }

    /// The workspaces across `computers` that appear to be working on this
    /// issue, grouped per computer in `computers`' order.
    public func places(in computers: [ComputerWorkspaces]) -> [ComputerCheckouts] {
        computers.compactMap { computer in
            let found = computer.workspaces.filter(carries)
            return found.isEmpty ? nil : ComputerCheckouts(device: computer.device, workspaces: found)
        }
    }

    /// Flat workspace places for list rows and context menus.
    public func workspacePlaces(in computers: [ComputerWorkspaces]) -> [WorkspacePlace] {
        computers.flatMap { computer in
            computer.workspaces.compactMap { workspace in
                guard carries(workspace) else { return nil }
                return WorkspacePlace(device: computer.device, computer: computer.computer, workspace: workspace.id)
            }
        }
    }

    /// Names of computers that hold a checkout of this issue's repository.
    public func repoComputers(in computers: [ComputerWorkspaces]) -> [String] {
        computers.compactMap { computer in
            checkout(on: computer) != nil ? computer.computer : nil
        }
    }

    /// The checkout on `computer` a new worktree for this issue should branch
    /// from: the repository's primary checkout, else any of its worktrees.
    public func checkout(on computer: ComputerWorkspaces) -> Home.Workspace? {
        let same = computer.workspaces.filter(inRepository)
        return same.first { $0.worktree?.linked == false } ?? same.first
    }

    /// Whether `workspace` appears to carry work for this issue: in the same
    /// repository and either its branch or its workspace label references `#number`.
    public func carries(_ workspace: Home.Workspace) -> Bool {
        guard inRepository(workspace) else { return false }
        let number = String(target.number)
        if let branch = workspace.github?.headRef?.branch, Self.branchMatches(branch, number: number) {
            return true
        }
        let label = workspace.label.trimmingCharacters(in: .whitespaces)
        return label == "#\(number)" || label.hasPrefix("#\(number) ")
    }

    /// Matches common issue branch names: `1408-slug`, `1408`, `feat/1408-slug`,
    /// `agent/gh-1408-slug`, or `issue-1408-slug`.
    static func branchMatches(_ branch: String, number: String) -> Bool {
        let lastSegment = branch.split(separator: "/").last.map(String.init) ?? branch
        let lower = lastSegment.lowercased()
        if lower == number || lower.hasPrefix("\(number)-") { return true }
        if lower == "gh-\(number)" || lower.hasPrefix("gh-\(number)-") { return true }
        if lower == "issue-\(number)" || lower.hasPrefix("issue-\(number)-") { return true }
        return false
    }

    private func inRepository(_ workspace: Home.Workspace) -> Bool {
        guard let github = workspace.github, GitHubHost(github.host) == target.host else { return false }
        return github.owner.lowercased() == target.owner.lowercased()
            && github.repo.lowercased() == target.repo.lowercased()
    }

    /// The first prompt for a worktree made for this issue: `template`
    /// (`IssuePrompt`, which the person can edit in Settings) rendered with
    /// only the validated issue number, repository, and `https` URL, never
    /// remote title or body text, so untrusted issue prose cannot enter the
    /// agent's prompt.
    public func firstPrompt(template: String = IssuePrompt.defaultTemplate, url: URL? = nil) -> String {
        IssuePrompt.render(template, number: target.number, repository: target.repository, url: url)
    }
}

extension IssueWorktrees {
    /// A label is the cross-device fallback when the creator's exact link
    /// isn't present. Never infer a write from a branch or a title.
    public static func linkedIssue(_ workspace: Home.Workspace, confirmed: IssueTarget?) -> IssueTarget? {
        guard let github = workspace.github, let host = GitHubHost(github.host),
              let owner = PullRequestSearchAnswer.name(github.owner),
              let repo = PullRequestSearchAnswer.name(github.repo) else { return nil }
        if let confirmed, Self(target: confirmed).inRepository(workspace) { return confirmed }
        guard let token = workspace.label.split(separator: " ").first, token.first == "#",
              let number = UInt64(token.dropFirst()), number > 0, token == "#\(number)" else { return nil }
        return IssueTarget(host: host, owner: owner, repo: repo, number: number)
    }
}
