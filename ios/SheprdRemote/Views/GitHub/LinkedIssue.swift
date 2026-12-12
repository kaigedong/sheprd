import SheprdGitHub
import SheprdRemoteCore
import SwiftUI

extension AppModel {
    func rememberIssue(_ issue: IssueRoute, created: Created, device: String) {
        guard let workspace = created.workspace else { return }
        if issueLinks.count >= 256, let old = issueLinks.keys.first { issueLinks.removeValue(forKey: old) }
        issueLinks[WorkspaceKey(device: device, workspace: workspace)] = issue
    }
}

/// Keep the chat's observation of its workspace separate from transcript updates.
struct LinkedIssue: View {
    @Environment(AppModel.self) private var model
    let key: WorkspaceKey

    var body: some View {
        if !LockState.shared.hidesNames, !model.fleet.demo,
           let workspace = model.fleet.machines.first(where: { $0.id == key.device })?.home?.workspaces.first(where: { $0.id == key.workspace }),
           let target = IssueWorktrees.linkedIssue(workspace, confirmed: model.issueLinks[key]?.target) {
            let url = URL(string: target.host.web + "/" + target.repository + "/issues/\(target.number)")
            let route = IssueRoute(host: target.host, owner: target.owner, repo: target.repo, number: target.number, url: url)
            NavigationLink {
                IssueDetailScreen(route: route, listed: GitHubDirect.shared.listedIssue(route)).makesRoomForConnectionToast()
            } label: {
                Label("Issue · \(target.repository) #\(String(target.number))", systemImage: "circle.circle")
                    .font(.subheadline).lineLimit(1).frame(minHeight: Tokens.Size.tapTargetIOS)
            }
        }
    }
}
