# Automations

Automations are short Luau scripts that run steps on a host on a schedule or
when someone starts them: pull a branch, run validation, start an agent in a
new worktree with a prompt. They are meant to be written by an agent from a
sentence ("every day at 3am, pull main, run validation, then start an agent
with this prompt") and reviewed by a person before they run.

`sheprd-automate` runs them: a small daemon per host that keeps going when
Sheprd quits and when Herdr itself is killed, and a command line for
people, agents, and Sheprd's Automations section.

Sheprd's Automations section can be turned off in Settings, Sidebar, Show
automations (`[sidebar] automations = false`). Sheprd then leaves the
section off the activity bar and neither reads nor starts any host's daemon;
daemons already running keep running their approved scripts.

The same daemon also releases explicitly confirmed [one-time chat
recoveries](mobile-inbox.md#usage-limits) on its normal tick. Global pause
blocks new releases. The live chat owns cancellation and execution.

## On a paired phone

In **Workspaces**, open a computer’s menu and choose **Automations**.
The same row inside a workspace starts with its project selected when
the computer can match it to a registered checkout. Choose another project,
**Personal**, or **All projects** on that computer. The phone shows the
host’s next firing in your local time alongside the schedule and its zone.
The computer owns the clock, caps, approvals and run records.

| Workspace before | Workspace with Automations | Project and recent outcomes |
| --- | --- | --- |
| ![Existing workspace](images/mobile-automations/before.png) | ![Workspace entry](images/mobile-automations/after.png) | ![Automations on Studio](images/mobile-automations/list.png) |

These iPhone simulator examples use a synthetic workspace and script reports.
The Android app has the same actions in its workspace and computer menus.

- Open a script for its triggers, host plan and last 50 runs. Tap a run for
  step outcomes and the last 200 lines or 16 KiB per step, whichever fits.
  Output is filtered for known secrets and control characters. Treat scripts,
  plans and logs as sensitive. An agent link requires a matching live pane
  and workspace on that computer.
- **Run now** asks you to confirm the computer, script, trigger and plan.
  Select one open workspace for a space trigger. The host passes the selection
  through `run-now --confirmed-space`. Before running, the scheduler checks
  the script revision, repository, open workspace, checkout and branch again
  with the host. If the host is unavailable or the target changed, review the
  selection again. Update both host and scheduler for this check.
  A trigger without inputs
  runs its full action. Use desktop for other inputs, ambiguous checkouts,
  or scripts that depend on worktree setup commands. Pause and disable affect
  future firings. Stopping the current run does not undo completed steps.
- **New automation** builds a notification or agent task from the form.
  Choose manual, a time and days, an interval, five-field cron, commit or
  push. PR events in the form send notifications for PRs with agents.
  Leave the time zone blank for computer time or enter an IANA zone for
  clock and cron schedules. Review agent permissions, costs and the number
  of matching spaces, especially when reusing a chat.
- **Draft with an agent** starts a separate chat in the workspace you choose
  after you confirm sending your description. It can spend tokens. Copy the
  Luau reply into the editor. Review the full host-generated plan and source,
  then save to a registered repository. An unchanged phone template reopens
  in the form. Custom scripts open as Luau so you can edit their triggers
  without dropping other steps. Pending, invalid, personal and running scripts
  need desktop editing. Each save adds a unique revision comment and requires
  fresh approval on the computer. Saving alone cannot start the script.

### One workspace or conversation

In the iOS or Android editor choose a Claude or Codex chat, then **Run in**
for manual, interval, time or cron tasks. **Each open workspace** keeps the
existing space trigger. Selecting a checkout pins the repository, folder
and branch. Choose **New chat each run** or **Continue** with a particular
connected native chat. A scheduled prompt can queue behind an active turn.
A continued chat retains its permissions and context. Selecting a chat
doesn't grant any new permissions.

The host checks the selection when checking and saving the draft and again
on each firing. Herdr 1 identifies workspaces by ID and checkout. Herdr 2
and tmux identify them by open checkout directory. Only unique registered
checkouts are offered. The phone excludes additional named Herdr 1 sessions
and WSL sessions because the scheduler cannot route tasks into them.
A missing destination, changed branch, or changed
chat session or permission mode pauses scheduling. Restore the original
target and resume, or edit the destination and review the new revision.
The host never picks a replacement chat. The chat checks the approved
session, checkout, agent and permission settings again when accepting a
scheduled prompt. A watch that finds the chat busy at that point waits
for another idle opportunity. Older chat programs reject this guarded
command, so update the computer and restart the chat before resuming.
Older hosts without destination
metadata still support the earlier form.

### Watch for changes

In a native chat's activity panel, open Pull requests and choose **Watch
for changes** for its linked PR. Choose events, review the computer, chat,
checkout, exact prompt, costs and Luau plan, then save for desktop approval.
This requires a current same-repository GitHub.com PR, matching local HEAD,
and GitHub access on the computer. A PR mentioned in conversation alone
doesn't authorize a watch. The prompt asks the agent to summarize and wait.
This is an instruction to the agent, not a permissions sandbox.

The phone generates a one-minute interval with one `chat_task` step. This
uses the existing scheduler, budgets, history and GitHub check/conflict
predicates. `sheprd.on_pr` still handles open PR conditions. It cannot
distinguish individual new reviews or reliably report merger or closure.
The watch reads one PR by number, including its explicit terminal state.

- The first successful read establishes a baseline. A first failure, all
  checks passing, a new conflict, or new submitted reviews from other
  accounts can wake the chat. Only the latest 100 reviews for the PR are
  examined, filtered to the current commit. Review bodies and logs stay
  out of the prompt. Each update includes the PR number, SHA and status.
- Repeated snapshots are silent. A busy or queued chat waits with one
  combined update. A push discards obsolete pending results. The host
  rechecks GitHub and waits for the checkout to match before sending an
  open PR update. Closing ends the watch. Merging ends it after the
  optional final message. It never merges the PR itself.
- The phone can disconnect. The computer persists the last observations
  and pending update across daemon restarts. GitHub failures back off
  from one to fifteen minutes. Eight failed reads, ten consecutive
  review-only wakes, changed account or uncertain delivery pause the
  script. A delivery is claimed before sending. A crash can lose a wake
  to avoid automatically sending it twice. Inspect the chat before resuming.
- **Manage watch** opens the normal script history. **Stop watching**
  disables future checks and discards pending events. A message already
  sent continues. Restarting or resuming establishes a new baseline.
  **Stop run** only interrupts the current firing. Offline phone actions
  require reconnecting and confirming again.

Inspect the plan with `sheprd-automate check FILE`, list the step contract
with `sheprd-automate steps`, and inspect state with
`sheprd-automate status --json`. Use `sheprd-automate disable SCRIPT` to
stop a watch on its host. The paired API adds optional target branch and
conversation metadata and an optional draft binding. Conversation IDs
are opaque session fingerprints. Keep them and destination paths private.

### Phone API and recovery

The paired device reads `GET /api/v2/automations` (optionally with
`?script=<id>`) and `GET /api/v2/automations/runs/<id>`. These project
`sheprd-automate status`, `runs` and `runs show` JSON. The authenticated
`POST /api/v2/automations/actions` accepts an intent UUID and a typed request
for run-now, stop, pause, resume, enable, disable, check or save. Check uses
`sheprd-automate check-draft NAME --json` with the proposed Luau on standard
input. It returns the source hash, rendered plan and whether the plan uses
worktree commands. The host verifies the hash and refuses worktree commands.
Only the installed automation tool loads Luau, so static hosts need no C++
runtime. An older tool without this command must be updated before drafting.
The check does not save, approve or run any steps. Save rechecks the approved
base revision, destination, proposed bytes and plan. Mobile drafts are
limited to 64 KiB, plans to 128 KiB. There is no mobile approval, repository
registration, global pause or cap change.

Use an updated computer with the automation tools installed. Demo mode
and the sidebar opt-out block these calls. Offline summaries can be stale.
No writes are queued on the phone. If the connection drops while submitting,
refresh history or inspect the file on the computer before trying again.
After submission the detail screen checks history up to ten times for a newer
manual run. It never retries the submission automatically. If the outcome is
uncertain, check the host history before confirming another run. The computer keeps
up to 4,096 device-scoped receipts for seven days. Repeating the same intent
returns its recorded result or an uncertain outcome without resubmitting.
A new confirmation is a new intent.

## A script

Scripts live in `.herdr/automations/NAME.luau` in a repository, or in
`~/.config/herdr-automate/automations/` for personal ones.

Automations run only on the repositories registered on the host
(`sheprd-automate repo add|remove`, or **Runs on** in the header of Sheprd's
Automations section, which lists every repository open or known on each
connected host, worktrees folded into their repository). A registered
repository's own scripts load, and personal scripts go through registered
repositories only: a `for_each = "repo"`, `"pr"` or `"issue"` trigger goes
through each of them, and a `"space"` trigger or `on_commit` with no space
named sees only spaces of them. With none registered, personal scripts have
nothing to go through.

```lua
sheprd.caps { agents_per_run = 2, tokens_per_day = 2_000_000, wall_time = "3h" }

sheprd.at("03:00", { tz = "Europe/Paris" }, function(fire)
  pull("main")
  local v = sh("just ci", { check = false })
  if not v.ok then
    agent {
      harness = "claude",
      worktree = "fix-validation-" .. fire.date,
      prompt = "Nightly validation failed on main:\n" .. v.log_tail .. "\nFix it.",
    }
  end
  agent { harness = "claude", worktree = "nightly-" .. fire.date, prompt = "..." }
end)

sheprd.manual({ name = "deploy-preview" }, function(fire)
  sh("./scripts/deploy-preview.sh")
  notify("Preview deployed")
end)
```

`sheprd-automate check nightly.luau` prints:

```text
nightly
  caps: 2 agents per run · 2,000,000 tokens/day · 3h per run
  daily at 03:00 (Europe/Paris)
    1. pull main
    2. sh `just ci` (arbitrary command) · the script handles failure
       └ on failure, instead:
         1. agent claude in worktree fix-validation-{date}, prompt 55 chars
         2. agent claude in worktree nightly-{date}, prompt 3 chars
    3. agent claude in worktree nightly-{date}, prompt 3 chars
  deploy-preview: manual only
    1. sh `./scripts/deploy-preview.sh` (arbitrary command)
    2. notify "Preview deployed"

OK: 2 triggers. Every trigger can also be started by hand.
```

`--json` prints the same plan as JSON, or `{"ok": false, "error": ...}`.
The exit status is 0 for a valid script, 1 for an invalid or unreadable one,
and 2 for a usage error.

## Triggers and actions

| Declaration | Fires |
| --- | --- |
| `sheprd.action({ name?, title?, accepts?, batch? }, fn)` | Reusable on-demand action; returns a handle schedules can bind with `{ action = handle }` |
| `sheprd.at("03:00", { days = "mon-fri", tz = "Europe/Paris", action? }, fn?)` | At a time of day; `days` is `daily` (default), `weekdays`, `weekends`, a range or a list |
| `sheprd.every("6h", { action? }, fn?)` | Every interval, from 1m to 30d |
| `sheprd.cron("*/15 9-17 * * mon-fri", { tz?, action? }, fn?)` | On a five-field cron expression |
| `sheprd.on_commit({ on?, debounce?, name?, title?, action? }, fn?)` | Once per open space whose new commit settled (below) |
| `sheprd.on_pr({ on?, prs?, name?, title?, batch?, action? }, fn?)` | Once per commit of an open pull request that GitHub reports failed, passed, approved and so on (below) |
| `sheprd.manual(fn)` | Only when someone starts it |

Every trigger and action can also be started by hand. Each takes an optional
`{ name = "..." }` (unique within the script) and `{ title = "..." }`; a script
has at most 16 triggers. Times are read in the host's zone unless `tz` names one.
Binding a schedule with `{ action = handle }` (or `{ action = "name" }`) reuses
the action's handler without duplicating it in the plan.

The handler gets `fire`, whose `date` and `time` are tokens (see below).

## Reviewing every commit (`sheprd.on_commit`)

`sheprd.on_commit` fires for one space at a time: the open space of the
repository whose `HEAD` moved to a new commit (`on = "commit"`, the default)
or whose upstream moved (`on = "push"`), once it stayed put for `debounce`
(`90s` by default, `10s` to `1h`). Agents often commit in bursts, so a commit
during the wait restarts it and the trigger fires once, on the newest. It
never fires twice on the same commit in a space, and turning it on does not
fire on the commits spaces are already on. The daemon polls each open space
every 10 seconds with `git rev-parse`; it installs no Git hook. While the
script's previous run is still going, the newest commit waits for it.

The handler gets `fire.space` like a `space` trigger, with the commit:
`head`, `head_short`, `subject` (untrusted) and `since`, the last commit a
run of the trigger completed on in that space (else `head`'s parent), so
`git diff {space_since} {space_head}` covers everything since the last
review, including commits whose run failed; a run started by hand starts
there too. `head` is the commit that
settled, even when the checkout moved on while the run waited. A
`batch = true` action cannot be bound to it. It watches every open space,
past the 16 a `space` run goes through. Every `space` pass carries `head`, `head_short` and `subject`.

`agent { ..., space = fire.space.id, cwd = fire.space.path, reuse = true }`
prompts the agent the script started in that space before, while it is still
open, instead of opening another tab: one reviewer per space keeps its context
across commits, and a chat that is busy queues the prompt.

A reviewer reads what others wrote, so a commit can try to steer it. Start it
with `read_only = true` (a Claude `chat` in an existing `space` or `cwd`): the
restriction is on Claude's command line, not in its prompt. `--restricted`
ignores every settings file, so a hook a commit adds never runs, removes the
tools that run commands or code and the web, and refuses the bypass mode;
`--strict-mcp-config` keeps project MCP servers out; and only `Read`, `Grep`,
`Glob` and the `sheprd-rail` tools remain, confined to the checkout and its
`git rev-parse --git-path sheprd-review` folder. Have the script, not the
reviewer, run Git: write the diff into that folder with `sh`, as the sample
does, along with the changed files as they are in `{space_head}` (the sample
exports them through a private index), since the checkout may already hold
newer work. Other agents, Codex among them, read project configuration that can
add commands, so they refuse `read_only`. `reuse` hands a read-only step
only a chat that was started read-only.

The built-in `local-review` sample (`sheprd-automate install-sample
local-review`) writes each commit's diff with `sh`, reviews it
with a read-only chat agent, and has it
publish a **Review** panel to every chat of the worktree with `rail_upsert`
and `scope: "worktree"`: findings by severity with a **Fix** button that
drafts the fix into the chat you click from, **Fix all P0/P1**, or a green
**Clean** result. `REVIEWER` and `WHEN` at its top pick the agent and whether
it reviews each commit or each push.

```lua
local review = sheprd.action({ name = "local-review", accepts = "space" }, function(fire)
  sh([[cd {space_path} && d="$(git rev-parse --path-format=absolute --git-path sheprd-review)" && mkdir -p "$d" && git diff {space_since} {space_head} > "$d/changes.diff" && printf '%s' "$d"]])
  agent {
    harness = "claude", mode = "chat", space = fire.space.id, cwd = fire.space.path,
    reuse = true, read_only = true, wait = true,
    prompt = "Review {log_tail:1}/changes.diff and publish findings ...",
  }
end)

sheprd.on_commit { action = review, on = "commit", debounce = "2m" }
```

## When a pull request comes back failed (`sheprd.on_pr`)

`sheprd.on_pr` fires when GitHub reports that an open pull request of the
repository reached the state `on` names:

| `on` | The pull request |
| --- | --- |
| `ci_failed` (default) | has a failed check, and no check still running, so `{failed_checks}` names them all; checks that were only cancelled do not count |
| `check_failed` | has a failed check, even while others still run: sooner, but `{failed_checks}` may grow later |
| `ci_passed` | has checks, and every one passed |
| `changes_requested`, `approved` | has that review decision |
| `conflicts` | conflicts with its base |

```lua
sheprd.on_pr({ on = "ci_failed" }, function(fire)
  prompt_agent {
    target = fire.pr.agent, idle_only = false,
    prompt = "CI failed on PR #{pr_number}: {failed_checks}. Fix it and push.",
  }
end)

sheprd.on_pr({ on = "ci_failed", prs = "all", name = "tell-me" }, function(fire)
  notify("CI failed on #{pr_number} {pr_title}: {failed_checks}")
end)
```

It watches the pull requests that have an opened agent
(`prs = "with_agent"`, the default), or every open one with `prs = "all"`,
where `fire.pr.agent` is empty for those without an agent. Pull requests from
forks never fire it, as anyone can open one. One that failed while no agent
was opened on it fires once an agent is.

It fires once per commit: running the failed checks again on the same commit
does not fire it twice, a push does. Turning it on does not fire for the pull
requests already in that state, nor does resuming it for what happened while
the script was paused; what happened while only the daemon was down does fire.
Since it does not fire again, pass `idle_only = false` to `prompt_agent`, so a
busy agent is prompted too; the default fails the step instead.

The handler gets `fire.pr`, as a `pr` trigger does, and runs once for each
pull request that reached the state, or once for all with `batch = true`. One
run takes no more pull requests than `agents_per_run` and the room left of
the host's `max_agents` allow (16 for a batch, or a handler with no agent
step); the rest, and any a cap or a lost connection keeps the run from, fire
on a later poll. While the host has no room, or a daily token budget is
spent, they wait. Started by hand with none selected, it goes
through the watched ones that are in the state now.

The daemon asks GitHub about each watched repository once a minute with that
host's signed-in `gh`, whether or not Sheprd is open. After an error, such as
a rate limit, it waits longer each time, up to 15 minutes; the daemon's log
(`sheprd-automate log --daemon`) names the error.

The built-in `pr-fix-ci` sample is the first of the two above.

## Reusable inputs (`accepts` / `for_each`) and `batch = true`

An action or trigger declared with `accepts = "space" | "pane" | "pr" | "issue" | "repo" | "file"` (or the `for_each` alias) runs its handler once per item (up to 16), or once as a single batch when `batch = true`:

- **`pr`**: `fire.pr` (`number`, `title`, `url`, `branch`, `base`, `head_sha`, `repo`, `agent`, `failed_checks`, `greptile_score`). Started from a chat (`--pane PANE`), it runs for that chat's PR; with `--pr [REPO#]N`, it runs on those PRs with or without an open agent; unattended, it runs for open PRs with an opened agent. Fork pull requests are never matched to an agent.
- **`space`**: `fire.space` (`id`, `name`, `path`, `branch`, `repo`, `keeper`, `head`, `head_short`, `subject`, `since`). Works on both Herdr 1 workspaces (`--space ID`) and Herdr 2 checkouts (`--space /path/to/checkout`). Pass `space = fire.space.id, cwd = fire.space.path` to `agent` so it works on both backends.
- **`pane`**: `fire.pane` (`id`, `title`, `cwd`, `branch`, `agent`, `mode`, `space_id`, `repo`). Targets open agent/chat panes (`--pane ID`).
- **`issue`**: `fire.issue` (`number`, `title`, `body`, `url`, `labels`, `repo`). Targets selected issues (`--issue [REPO#]N`) or open issues ranked by importance.
- **`repo`**: `fire.repo` (`path`, `name`, `default_branch`, `slug`). Targets selected repos (`--repo PATH`) or registered repositories.
- **`file`**: `fire.file` (`path`, `rel_path`, `name`, `dir`, `repo`). Targets explicit or dropped files (`--file PATH`).
- **`batch = true`**: Folds 1..16 resolved items into a single pass with `fire.batch` (`count`, `kind`, `items`, `ids`, `paths`, `json` — tokens `{batch_count}`, `{batch_kind}`, `{batch_items}`, `{batch_ids}`, `{batch_paths}`, `{batch_json}`). All untrusted item and batch fields reach `sh` commands only through quoted `SHEPRD_*` environment variables.

```lua
sheprd.caps { agents_per_run = 4, tokens_per_day = 2_000_000, wall_time = "1h" }

local gate = sheprd.action({ name = "pr-gate", title = "PR Gate", accepts = "pr" }, function(fire)
  if not pr_check("no_conflicts", { check = false }).ok then
    prompt_agent { target = fire.pr.agent, prompt = "PR #{pr_number} conflicts. Rebase and push." }
    return
  end
  if not pr_check("ci_passed", { wait = "30m", check = false }).ok then
    prompt_agent { target = fire.pr.agent, prompt = "CI failed: {failed_checks}. Fix it." }
    return
  end
  if not pr_check("greptile_5", { wait = "15m", check = false }).ok then
    prompt_agent { target = fire.pr.agent, prompt = "Greptile gave {greptile_score}. Get it to 5/5." }
  end
end)

sheprd.every("30m", { action = gate })
```

A script cannot loop over items itself: their count is not known when the plan
is approved. Each item is a pass of its own instead (or one `batch = true` pass),
on the same approved plan. A pass loads the script afresh, keeps to 32 steps,
and numbers its `{log_tail:N}` from 1; `agents_per_run` and the wall time count
across every pass. A pass whose checked step fails stops; the other items still
get theirs. Personal scripts (`~/.config/herdr-automate/automations/`) inherit
each pass's repository from its input item (and across a batch when all items
share one repository), while `run(...)` remains disallowed in personal scripts
because `.herdr/worktree.toml` is not pinned into a personal script's approval hash.

## Caps

`sheprd.caps` is required, once, at the top level: `agents_per_run` (0 to
16), `tokens_per_day` (up to 1,000,000,000) and `wall_time` (1m to 1d). They
print in the plan, so they are approved with it. Existing scripts written with
the legacy `herdr.*` table continue to load as an alias for `sheprd.*`.

## Steps

| Step | Does |
| --- | --- |
| `agent { harness, mode?, prompt\|prompts, follow_ups?, worktree?, base?, space?, cwd?, reuse?, read_only?, wait? }` | Start a terminal agent (`mode = "terminal"`) or native chat (`mode = "chat"`) in a new worktree, or in an existing space/directory with `space`/`cwd`, and send its prompt(s); with `reuse = true`, prompt the agent the script started there before while it is still open; with `read_only = true`, start a Claude chat that cannot run commands, edit, reach the network, or load project settings |
| `issue_agents { harness, mode?, prompt\|prompts, follow_ups?, base?, sort?, labels?, exclude_labels?, limit?, once_per?, wait? }` | Pull open GitHub issues, sort them (default `importance`), skip already-handled issues, and start new workspaces/worktrees with native chats or terminal agents |
| `notify("text")` | Post a notification |
| `pr_agents { when, prompt, limit?, idle_only?, once_per?, wait? }` | Check open GitHub PRs that have an opened agent tab and prompt matching idle agents (`greptile_below_5`, `ci_failed`, `changes_requested`, `conflicts`, or `any`) |
| `pr_check("ci_passed", { wait?, check?, timeout? })` | In a `for_each = "pr"` trigger, check the pass's pull request: `no_conflicts`, `ci_passed`, `greptile_5` or `approved`. With `wait = "30m"` it asks GitHub again every 30 seconds while the answer is pending (checks running, mergeability unknown, no Greptile review of the commit yet); pending at the end counts as failed. It refreshes `{failed_checks}` and `{greptile_score}` for the steps after it |
| `pr_land { method?, bypass_queue?, rounds?, ci?, greptile? }` | In a `sheprd.manual` or `sheprd.action` trigger with `for_each = "pr"`, take the PR a person picked until it is merged, prompting its agent only with what there is to fix (below) |
| `chat_task { cwd, branch, workspace, harness, prompt, chat?, watch? }` | Pin one open checkout and optionally an exact native chat. The phone supplies the opaque chat fingerprint and the optional JSON PR watch selection. See [Watch for changes](#watch-for-changes). |
| `prompt_agent { target, prompt, idle_only?, wait? }` | Send a prompt to an already-opened agent pane, herdr-core terminal, or native chat |
| `pull("main")` | Fast-forward a branch in the main checkout; fails if it is dirty or has diverged |
| `rail_panel { id, title, cwd?, badge?, pinned?, below_header?, body }` | Add or update a structured panel (progress bar, findings list, checklist, callout, actions, etc.) in the worktree's ACP chat right sidebar; `cwd` defaults to the current pass's worktree or repository |
| `rail_remove(id, { cwd? })` | Remove a worktree-scoped right-sidebar panel by `id` |
| `run("setup")`, `run("run")` | Run the setup or run script from `.herdr/worktree.toml` |
| `sh("command")` | Run a shell command; the plan marks it as an arbitrary command |
| `usage_check("claude", { window?, spare?, max_used? })` | Check an AI provider's plan usage on this host (below) |
| `worktree { name, base? }` | Create a worktree |

`pr_agents` expands `{pr_number}`, `{pr_title}`, `{pr_url}`, `{pr_branch}`, `{pr_head_sha}`, `{failed_checks}`, and `{greptile_score}` per matched PR, and deduplicates across runs by `once_per = "commit" | "review" | "none"`. `issue_agents` expands `{issue_number}`, `{issue_title}`, `{issue_body}`, `{issue_url}`, and `{issue_labels}` per selected issue, ranks by `sort = "importance" | "newest" | "oldest" | "most_commented"`, and chains multiple turns when `prompts = { ... }` (or `follow_ups`) is given. Both enforce `agents_per_run`, host `max_agents`, and daily token caps.

### Approving a pull request (`pr_land`)

`pr_land` takes a pull request you approve until it is merged. Running it is
the approval. Pick a pull request from **+ → Automations → This chat's PR**
in its chat or with `run-now --pr N`. A
script that calls it on a schedule, from `sheprd.on_pr`, or without
`for_each = "pr"` does not load, and a run started for **All open PRs** merges
nothing. Install the built-in `approve-and-merge` sample to use it:

```lua
sheprd.manual({ name = "approve-and-merge", title = "Approve & merge", for_each = "pr" }, function()
  local landed = pr_land { method = "merge", bypass_queue = false, rounds = 6, check = false }
  notify("PR " .. landed.log_tail)
end)
```

| Option | Default | Does |
| --- | --- | --- |
| `method` | `"merge"` | `"merge"`, `"squash"` or `"rebase"` |
| `bypass_queue` | `false` | Merge as an admin, past the merge queue and branch rules (`gh pr merge --admin`). GitHub then refuses nothing, so the checks below are the only ones. `false` waits for the queue to merge it |
| `rounds` | `6` | The most times it prompts the PR's agent (0 to 16); `agents_per_run` caps it too |
| `ci` | `true` | Every check of the commit must have run and passed, not only the required ones |
| `greptile` | `true` | Greptile must give that commit 5/5, and its security review, where there is one, must not advise against merging |

It costs no tokens while it waits. Reading GitHub every 30 seconds, it:

- runs cancelled jobs, and jobs that failed on their network or runner, again,
  once per commit;
- asks Greptile for a review when none of the commit comes by itself within 10
  minutes (3 once CI is done), through `sheprd pr greptile` and your sign-in;
- resolves the bot conversations the agent pushed a fix for or replied to;
- merges once two reads in a row, with nothing pending between them, find
  everything passed, and only the commit it
  read (`--match-head-commit`).

The agent gets a turn only when there is something to fix. Except for
conflicts, which keep CI from starting, it waits until every check and review
is in, then sends one prompt with all of it: the part of each failed log that
says what went wrong, and the open findings. When the agent pushes nothing, the
failed jobs run again or Greptile is asked again, once.

It stops and leaves the pull request to you when a person's conversation is
open, a person replied on a bot's finding, or a reviewer requested changes; when
the pull request gets a commit other than the one the agent's own checkout made
in a turn it asked for; when it is a draft, when no check runs, when the agent pushed no
fix, or after `rounds` prompts. Its line (`log_tail`) says which. A panel in the
right sidebar of the pull request's chats shows what it waits for and how it
ended. Running it again is safe: it starts from where the pull request stands.

The agent's tokens, cached input included, count toward `tokens_per_day` and
the host's `max_tokens_per_day` (10,000,000 unless `config.toml` says more), so
a long fix may need a higher one.

### Plan usage

`usage_check` lets a script act on how much of an AI plan is left, such as
taking up an issue only while Claude is on pace to leave part of its weekly
limit unused:

```lua
sheprd.every("2h", function()
  if usage_check("claude", { window = "weekly", spare = 20, check = false }).ok
     and usage_check("claude", { window = "session", max_used = 80, check = false }).ok then
    issue_agents { harness = "claude", mode = "chat", limit = 1, prompt = "Fix #{issue_number}: {issue_title}\n\n{issue_body}" }
  end
end)
```

The provider is an id from [plan usage](usage-providers.md), such as
`claude` or `codex`. `window` is `all` (the default: every window the
provider reports must pass, including further limits its panel lists, such
as Codex's code review limit), `session`, `daily`, `weekly` or `monthly`. A
window passes when, if use keeps the rate it had since the window began, at
least `spare` percent of it (0 to 99, default 0, which means it lasts until
its reset) is left at its reset, and, with `max_used`, no more than that
percent is used already. Before a hundredth of a window has passed its rate
says too little, so what is used so far stands in for the projection. A
window whose service gives no length or reset has no pace to judge and
fails. The
step's log names each window's use, projection and reset.

The daemon reads the usage on its own host, as Sheprd's status bar does,
but only what needs no permission, so macOS never asks from the background:
Claude Code's and Codex's own sign-ins work; a provider whose sign-in sits
behind a Keychain prompt or browser cookies does not. A provider it cannot
read, or one reporting no current window, fails the check: unknown room is
never taken for spare room. An answer is reused for five minutes, and a
stop or the step's `timeout` ends a read in progress.

Built-in sample scripts can be browsed and installed from the **Samples** tab in Sheprd's Automations section, or via `sheprd-automate samples` and `sheprd-automate install-sample ID`. A sample installs as a personal script, so one copy runs on every registered repository (Sheprd adds it on every host with a chosen repository); `--repo PATH` copies it into `PATH/.herdr/automations` and registers `PATH` instead. Every installed sample still requires explicit approval before it runs.

Branch and worktree names (`pull`, `worktree`, `agent`'s `worktree` and
`base`) take letters, digits, `. _ / -` and the `{date}` token, with git's
rules (no leading `-`, no `..`); a harness is a lowercase name such as
`claude` or `codex`.

The plan shows a step's whole command, prompt or notification under its
summary, every line, with control and invisible characters escaped.

A step that fails stops the run. With `{ check = false }` it returns
`{ ok, log_tail }` instead (and `run_id` for `agent`) and the script decides.
Steps also take `{ timeout = "30m" }`. Unknown fields, control characters,
invisible formatting characters such as bidi overrides, and over-long text are
refused with the field named.

## Tokens

What a script cannot know reaches it as tokens it can pass along but not
read: `fire.date` is `"{date}"`, `fire.time` is `"{time}"`, and a result's
`log_tail` is `"{log_tail:N}"` for step N (`run_id` likewise). The runner fills
them in only when it runs a step. Step output is untrusted, so in a `sh`
command an output token becomes a reference to a `SHEPRD_LOG_TAIL_N` variable
and the value travels in the environment, never in the command text. The
reference is quoted for where the token sits (`"$SHEPRD_LOG_TAIL_1"` bare,
`${SHEPRD_LOG_TAIL_1}` inside double quotes, closing and reopening single
quotes), so it always arrives as one word, unglobbed. A command that uses
an output token must close its quotes and hold no comment, heredoc, `$'…'`,
`$"…"` or `${…}`, whose quoting the runner does not model; `check` refuses it
otherwise. On Windows, where `sh`
runs `cmd /C`, a command with an output token fails instead: `cmd` would
read the value as commands.

## What a script cannot do

Steps are a script's only effects. The sandbox has no `os`, `io`, `debug`,
`require`, `loadstring`, `print`, `pcall`, `math.random` or coroutines, the
libraries are read-only, and every run starts from a freshly loaded script,
so nothing carries over between runs. Because dates and step output are
tokens, the only thing a script's path can depend on is which unchecked steps
succeeded. The plan tries every combination (at most 256 paths per trigger),
so it shows every path, and the runner halts a run that ever calls a step
its approved plan does not have next. Steps are refused at the top level,
and triggers inside a handler.

A script's own computation is bounded: about 10 million interrupt checks per
load or run, 32 MiB of memory, 32 steps per run, and 256 KiB of source.
`pcall` is gone so a stopped step or a budget always ends the run.

Luau's `--!strict` comment is accepted, but `check` does not type-check yet:
the Luau type checker is not part of the embedded interpreter.

## Running scripts

On each host:

```sh
sheprd-automate repo add ~/code/app       # load ~/code/app/.herdr/automations
sheprd-automate install-service           # keep the daemon running (or: start)
sheprd-automate approve ~/code/app/.herdr/automations/nightly.luau
sheprd-automate status
```

The daemon starts by itself once there is something to run: `approve`,
`run-now` and `repo add` (for a repository with scripts) start it when none
is running, and Sheprd starts it on any host that lists scripts with no
daemon up, retrying at most every five minutes. It rescans scripts every 30
seconds. A script runs only once it is
approved on that host, and only in the exact text approved: any change,
including one a `git pull` brings in, waits for approval again. A person
approves either at a terminal, typing the script's name after reading its
plan, or in Sheprd's dialog. `approve` refuses when its input is not a
terminal or when the pane it runs in runs an agent, and `--hash` (Sheprd's
path) is refused inside any Herdr pane. A Herdr 2 terminal (`HC_TERMINAL_ID`
set) counts as a pane: `--hash` is refused there too, and approving there
needs its core to report no agent in it, so an agent, or a core that cannot
say, refuses the approval. Both panes are checked when both are set. This guards against mistakes, not a
hostile agent: an agent with a shell could run commands directly.

| Command | Does |
| --- | --- |
| `status`, `watch` | Scripts, their state and next firing, recent runs; `watch` redraws live |
| `run-now SCRIPT [--trigger NAME\|N] [--space ID\|PATH... \| --pane ID... \| --pr [REPO#]N... \| --issue [REPO#]N... \| --repo PATH... \| --file PATH...]` | Start any trigger or action by hand on 1..16 items; `--pane` works for both `pane` actions and a chat's `pr` trigger, `--space` accepts Herdr 1 workspace IDs or Herdr 2 checkout paths |
| `pause\|resume SCRIPT\|--all`, `disable\|enable SCRIPT` | Stop or restart scheduling |
| `runs [SCRIPT]`, `runs show RUN`, `log RUN [--step N]` | Runs, a run's steps, a step's full output |
| `stop RUN` | Stop a running run |
| `usage [SCRIPT] [--since 24h\|7d\|30d\|all] [--by script\|run\|step]` | Tokens, CPU and memory |
| `log --daemon [--lines N] [--follow]` | The daemon's own log |
| `start`, `shutdown`, `install-service`, `uninstall-service` | The daemon itself |

Every command takes `--json`; errors are then `{"ok": false, "message": ...}`.

### How a run goes

- A firing missed while the daemon was down runs once when it is back,
  marked late; one missed many times still runs once. Nothing fires for the
  time a script was paused, disabled or not yet approved, and a firing never
  runs twice. A script runs one run at a time; a firing during a run is
  skipped and logged.
- Each run loads the script afresh and is checked step by step against its
  approved plan; a step the plan does not have next halts the run.
- `pull` refuses a dirty checkout or one on another branch, and only
  fast-forwards. `run` and `sh` run as child processes with their output
  logged; a timeout or `stop` ends the whole process group. `worktree`,
  `agent` and `notify` drive the host's Herdr (below); when a step needs it
  and it is not running, the daemon starts it.
- While a run executes on a worktree (for example a `space`, `pane`, or
  repository pass), `sheprd-automate` publishes a live step progress bar to
  that worktree's ACP chat right sidebar and removes it once the run ends.
  Scripts can also call `rail_panel { ... }` and `rail_remove(id)` directly
  to publish custom progress bars or persistent panels (suppressing the
  automatic progress bar for that pass), and any agent tab running in the
  same worktree can add shared findings via `sheprd-rail` MCP (`scope =
  "worktree"`) or `sheprd chat rail add --worktree`.
- Each ACP chat right sidebar also includes an **Automations** section
  showing runs attached to that tab/agent (such as runs started from the
  composer’s **+** > **Automations** menu or targeted at that pane, with live step
  progress and Stop/Dismiss controls) alongside upcoming scheduled
  automations that apply to the worktree or agent (sorted soonest first with
  countdowns like `in 5 min` and a quick Run button).
- Personal scripts have no fixed repository, so they cannot call `run(...)`
  (which executes `.herdr/worktree.toml`). When declared with `accepts`, each
  pass inherits the repository of its input item; without `accepts`, they can
  use `sh`, `notify`, `usage_check`, and `agent` with `space`/`cwd`.
- Cross-host personal sync: local personal scripts can be synced to connected
  SSH hosts with **Sync to hosts** in the script page (or automatically on poll
  when `[automations] sync_personal = true` is set in `config-gpui.toml`).
  Synced copies are written via `sheprd-automate personal put NAME [--sha256 H]`
  into `~/.config/herdr-automate/automations/synced/` and always land awaiting
  explicit approval on each host; when multiple hosts hold the exact same
  unapproved SHA-256, Sheprd's approval dialog offers checkboxes to approve
  those peer hosts alongside the primary host.
- Running from anywhere: approved actions appear automatically wherever a
  compatible item is selected or dragged — single/multi-space context menus
  (Herdr 1 and Herdr 2), the Command Palette, the chat composer (`pane`, `pr`,
  `space`, and `repo` actions), pinned droplets in the sidebar (`[automations]
  pinned`), the pop-out Droplet Drawer when dragging files or Orchestrator
  PRs/issues over the Automations activity-bar icon, direct drop targets on
  automation rows, and `sheprd automation run`.
- Three failed runs in a row pause a script.

### Caps and usage

Besides each script's caps, the host has its own in
`~/.config/herdr-automate/config.toml`:

```toml
max_agents = 3                # agents automations may run at once
max_tokens_per_day = 10000000 # every script together
# terminals = "herdr-core"    # "herdr", "herdr-core" or "tmux" (below)
# herdr = "/path/to/herdr"    # when not on PATH
# sheprd = "/path/to/sheprd"  # asks for Greptile reviews in pr_land; when not on PATH
# herdr_session = "work"      # a Herdr session other than the default
# herdr_core = "/path/to/herdr-core" # started when no core runs, if not on PATH
# gh = "/path/to/gh"          # GitHub CLI for pr_agents/issue_agents, if not on PATH
```

`sheprd-automate caps tokens-per-day N` sets `max_tokens_per_day` and keeps
the rest of the file as written; the daemon applies it at its next scan,
within 30 seconds. In Sheprd, the token meter in the Automations header is a
slider for each host's daily cap: drag or scroll it, and the new cap shows at
once and is written once the slider rests.

### Herdr 1, Herdr 2 or tmux

`terminals` chooses what runs the agents: `"herdr"` (Herdr 1, through the
`herdr` command line), `"herdr-core"` (Herdr 2, through its socket) or
`"tmux"` (Sheprd's own tmux server). Without it, the daemon follows the
terminal backend Sheprd on the same host is set to (`terminal_backend`, or
the older `herdr_2_terminals`, in `config-gpui.local.toml`), so scheduled
agents land where your own do. With neither, it drives Herdr 1 when `herdr`
is installed and Herdr 2 otherwise. The daemon reads the choice again with
its settings, so a change applies from the next run, and its log says which
when it starts or changes. Each step and agent keeps the one it ran on, so a
run's page still opens an agent, and its use is still sampled, after the
setting changes.

On Herdr 2, which keeps no workspaces, `worktree` and `agent` make the
checkout where Herdr 1 would (`~/.herdr/worktrees/REPO/BRANCH`), and `agent`
starts the harness in a herdr-core terminal there, labelled
`sheprd.automation=SCRIPT-RUN`. The prompt goes in once the agent reports it
is ready; an agent that does not within 90 seconds, such as one asking
whether to trust its new folder, fails the step with nothing typed into it,
and stays open for you to answer. A run's page in Sheprd opens the agent's
terminal in a tab on this computer. `worktree` opens no shell, as Herdr 2 has
no workspace for one. `notify` shows a system notification (macOS and
Linux; Windows needs Herdr 1). The agent counts as done once its terminal
finishes or is removed; its tokens come from its recent session files, as
herdr-core reports no session.

On tmux, likewise without workspaces, checkouts are made the same way and
each agent starts in a tmux session of its own with the same label. tmux
reports nothing about a program but its name, so it cannot say when a
terminal agent is ready for its prompt; only Sheprd chats publish their
status there. Agent steps on tmux therefore need `mode = "chat"`: a terminal
agent step fails before making its checkout, naming that and `terminals =
"herdr-core"` as the ways forward, and only chats are listed and prompted by
`agent_prompt`, `pr_agents` and `issue_agents`. A chat counts as done once
its session ends.

A run halts before an agent step that would cross the script's
`agents_per_run`, the host's `max_agents`, or a daily token budget; a script
that spends its budget is also paused. Token counts come from the agents'
own session files (Claude and Codex today; other harnesses show as unknown,
never zero), sampled once a minute, so a budget can be overrun by what an
agent spends in that minute. CPU and peak memory come from the processes of
each step and agent pane.

### Keeping the daemon running

`install-service` writes and loads a launchd agent (macOS), a systemd user
unit (Linux) or a logon task (Windows), printing what it writes. No admin
rights are needed. The service runs the executable that installed it, with
that command's `PATH` and state and config directories, so a
`HERDR_AUTOMATE_HOME` or XDG directory set only in your shell still applies;
run `install-service` again after moving either. The daemon restarts after a crash; `shutdown` stops its
runs, then the daemon, and it stays stopped. On a headless Linux host, a user unit
only runs while the user is logged in unless lingering is on
(`loginctl enable-linger`); `install-service` does not change that for you.

Updating the app does not update a running daemon. When a daemon runs another
version than the app ships, its host's card under Automations offers
**Update to VERSION**, on this computer as on a remote host: it copies the
app's build into `~/.local/share/herdr-automate/bin/VERSION/`, relinks
`~/.local/bin`, stops the daemon, and starts the new one through a service that
names the copy. `shutdown` stops every run, so the update refuses while any is
going: try again once they finish. On Windows, this computer's card offers
no update, because the copy needs a shell.

State lives in `~/.local/state/herdr-automate` (`%LOCALAPPDATA%` on
Windows): the database, the daemon's log, and each run's step output.

## For agents

Sheprd installs a `herdr-automations` skill beside its browser skill (once
you agree), so agents in your panes know how to write a script, check its
plan, and ask you to approve it. Its source is
[`skills/herdr-automations/SKILL.md`](../skills/herdr-automations/SKILL.md).
