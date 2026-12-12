# GitHub Projects on iOS and Android

Open **GitHub → Issues → Projects**. The signed-in account appears above
the owner picker. Choose your own projects, pick a repository owner from the
paired computers or type a GitHub owner or organization. Select a project
and a saved view. Tap the project or view name to change it.

GitHub applies the saved filter. Both phones group the results by Status
and search the loaded pages for words in the title, repository, issue
number, state, visible assignees, labels and status. Pages contain up to
25 items. After 500 results, choose a narrower saved view. Draft issues
have no checkout. Pull requests open the existing pull request detail.

## Issue actions

- Open an issue to read the conversation and its project memberships.
  Each project shows its own Status and supported text, number, date,
  iteration and selection values. The detail query asks for up to 20
  memberships and 25 field values per item.
- Choose **Status** under the intended project, review the old and new
  value and the posting account, then confirm. Only editable single-select
  Status fields offer choices. Sheprd reads membership, permissions,
  current value and options again before submitting. This check cannot
  prevent a concurrent update between the read and write.
- **Add comment** publishes to the issue as the named viewer. A comment is
  visible to anyone who can see that issue. A failed or unconfirmed post
  keeps the draft in the open editor. Check GitHub before allowing a retry.
  Worktree creation and agent activity never post or change Status.

## Access and offline use

Both clients call GitHub.com directly with the existing phone sign-in or
a permitted computer lease. Switch accounts through GitHub Settings. The
owner picker changes the project namespace only. Each write checks the
viewer with the same credential it uses to submit. Project access can
differ from repository access. Confirm Projects read access for browsing,
Projects write access for changing Status and issue comment access for
posting. Check the GitHub App installation and organization approvals
when a repository is visible but its projects are missing.

A connected computer is needed to create a worktree. A valid phone sign-in
can still read GitHub without one. With no network, the open browser keeps
loaded results and their last refresh time in memory. Publishing and launch
are disabled. There is no persistent offline project cache or write queue.

The shared [GraphQL documents](../ios/SheprdRemoteCore/Sources/SheprdGitHub/Projects)
ship as SwiftPM and Android resources. The
[saved view item endpoint](https://docs.github.com/en/rest/projects/items)
provides item IDs and cursors. The clients rebuild each request against
GitHub and hydrate only items belonging to the selected project.

## Creation and recovery

From an issue, open a matching workspace or create a worktree. Choose a
computer with a checkout or explicitly clone the GitHub.com repository on
that computer. Cloning uses the computer’s credentials and returns its folder
to the issue form. Review the branch, agent or terminal and editable prompt.
The existing issue template uses the number, repository and link. GitHub
descriptions and comments stay out of the generated prompt.

**Create in background** leaves the issue open. Otherwise the chat or
terminal opens if you stayed where you started. The creation toast tracks
progress. Open the issue again from the workspace or chat. The phone keeps
up to 256 confirmed links per app session, keyed by computer and workspace.
A matching repository and a workspace label starting with an exact `#42`
token also give a return link. The issue list retains its existing branch
and label matching. A renamed workspace may lose its link after relaunch.

When `GET /api/v2/new` returns `"issue_tasks": true`, the phone can include
the following optional field in a new-branch `POST /api/v2/creations`.
The repository and number identify a GitHub.com issue. The request ID is a
fresh lowercase UUID without hyphens for each user-confirmed launch.

```json
{
  "task": {
    "request": "0123456789abcdef0123456789abcdef",
    "repository": "luma/atlas",
    "number": 42
  }
}
```

The title must begin with the same issue number. The host validates the
shape of this reference. Existing folder and branch checks still decide
what may be created. The host does not fetch the issue or authorize GitHub
operations. It keys progress by `t` followed by the request ID. After a
lost acknowledgement, the phone polls `GET /api/v2/creations/{id}` without
repeating the launch. Only the requesting device can read the result.
The in-memory tracker rejects duplicates while retained, removes completed
entries after ten minutes on subsequent launches and can evict older results
at capacity. Restarting the host loses that history.

Earlier hosts receive the existing request without `task`. A host without
background creation uses the waiting workspace endpoint. If the outcome
is unknown, look in Workspaces before trying again. If the worktree exists
and the agent failed, open or start a chat there and check the draft before
sending a prompt.
