---
name: herdr-automations
description: "Write Sheprd automations: small Luau scripts that run on a schedule or by hand to pull a branch, run validation or commands, start agents in new worktrees with a prompt, and notify. Use it inside Herdr (HERDR_ENV=1 or HC_TERMINAL_ID set) when the user asks for something to happen every day, every few hours, at a time, on a cron schedule, or on demand with one command: a nightly or recurring job, a scheduled agent, an automation, a routine, or 'every morning do X'. It covers writing the script, checking its plan with sheprd-automate check, and asking the user to approve it; never approve it yourself."
---
<!-- herdr-gpui-managed-skill v1: Sheprd keeps this file up to date. Edit a copy under another name to keep your changes. -->

# Sheprd automations

An automation is a Luau file that declares when it runs and calls steps from
a fixed list. `sheprd-automate`, a daemon on each host, runs it once the user
approves it, and Sheprd shows its runs in the Automations section. Scripts
are deterministic: steps are their only effects, and the plan
`sheprd-automate check` prints is everything the script can do.

The skill identifier and `.herdr` paths remain stable so existing scripts and
installed skills continue to work after the rename. Use `sheprd.*` in Luau
scripts (`herdr.*` remains accepted for compatibility with older scripts).

Everything here works the same from a Herdr pane (`HERDR_ENV=1`) or a
Herdr 2 terminal (`HC_TERMINAL_ID` is set). The daemon drives whichever
Herdr the host runs, and on Herdr 2 an `agent` step starts its agent in a
herdr-core terminal of its new worktree.

## How to make one

1. Ask only what you cannot infer: when it runs (time, zone, days, or by
   hand), what each step does, which agent (`claude`, `codex`, ...), and the
   prompt. Validation is usually the repository's own command (`just ci`,
   `npm test`, `cargo test`).
2. Write `.herdr/automations/NAME.luau` in the repository it works on (or
   `~/.config/herdr-automate/automations/NAME.luau` for a personal script,
   which can only use `sh` and `notify`).
3. Run `sheprd-automate check FILE` and fix every error it names; read the
   plan it prints and check every branch says what the user asked.
   For an unsaved draft, pipe its Luau to `sheprd-automate check-draft NAME --json`.
   It returns the exact source hash, plan text and `uses_run` flag without
   saving or approving anything.
4. Show the user the plan, then make sure the repository is registered:
   `sheprd-automate repo add PATH` (once per repository and host).
5. Ask the user to approve it. Run `sheprd automation approve FILE` to open
   Sheprd's approval dialog, or ask them to run `sheprd-automate approve FILE`
   in their own terminal. Never approve it yourself: approval is the user's
   review, and `sheprd-automate approve` refuses from an agent's pane or
   Herdr 2 terminal.
6. After approval, `sheprd-automate run-now FILE` runs it once by hand when the
   user wants to try it; it spends tokens if it starts agents, so ask first.
   `sheprd-automate status` and `sheprd-automate runs show RUN` show what
   happened.

Any change to an approved script, or to the `.herdr/worktree.toml` scripts it
runs, needs approval again.

## A script

```lua
sheprd.caps { agents_per_run = 2, tokens_per_day = 2_000_000, wall_time = "3h" }

sheprd.at("03:00", { tz = "Europe/Paris", days = "mon-fri" }, function(fire)
  pull("main")
  local v = sh("just ci", { check = false, timeout = "45m" })
  if not v.ok then
    agent {
      harness = "claude",
      worktree = "fix-validation-" .. fire.date,
      prompt = "Nightly validation failed on main:\n" .. v.log_tail .. "\nFind the cause and fix it.",
    }
  end
  agent { harness = "claude", worktree = "nightly-" .. fire.date, prompt = "Review what landed on main yesterday." }
end)

sheprd.manual({ name = "deploy-preview" }, function()
  sh("./scripts/deploy-preview.sh")
  notify("Preview deployed")
end)
```

## Reference

`sheprd.caps { agents_per_run, tokens_per_day, wall_time }` is required, once,
at the top level: 0 to 16 agents, up to 1,000,000,000 tokens a day, `1m` to
`1d`. Pick caps that fit the job; they are part of what the user approves.

| Trigger | Runs |
| --- | --- |
| `sheprd.at("HH:MM", { days = "mon-fri", tz = "Europe/Paris" }, fn)` | Daily (default), `weekdays`, `weekends`, ranges or lists |
| `sheprd.every("6h", fn)` | Every interval, `1m` to `30d` |
| `sheprd.cron("*/15 9-17 * * mon-fri", { tz = ... }, fn)` | Five-field cron |
| `sheprd.on_commit({ on = "commit", debounce = "90s" }, fn)` | Once per open space whose new commit (or push, `on = "push"`) stayed put for `debounce` (`10s` to `1h`) |
| `sheprd.on_pr({ on = "ci_failed", prs = "with_agent" }, fn)` | Once per commit of an open PR that GitHub reports `ci_failed` (every check done), `check_failed` (the first red check, sooner), `ci_passed`, `changes_requested`, `approved` or `conflicts`; `prs = "all"` also covers PRs with no opened agent |
| `sheprd.manual(fn)` | Only by hand |

Every trigger can also be run by hand. Each takes `{ name = "..." }`
(unique). Times use the host's zone unless `tz` names one.

For a single linked GitHub PR and a specific native chat, use the paired
phone’s **Watch for changes** flow. It generates an interval and a
`chat_task` with a host-issued session fingerprint. Preserve its literal
checkout, branch, workspace, chat and event choices when editing. Never guess
a fingerprint or replace a missing chat with another agent. The same step
without a watch pins a scheduled task to one open checkout and optionally a
conversation. The chat must support guarded scheduled prompts. If it refuses
one, check the destination and chat version before resuming. Never retry
with an unguarded prompt. Check the full plan again and leave approval to the person.

For work per pull request (keep a PR green, nudge its agent), declare the
trigger with `for_each = "pr"` instead of looping: the handler runs once
per open PR that has an opened agent, or only for a chat's own PR when the
user starts it from the chat’s **+** > **Automations** menu (`run-now --pane PANE`).
`fire.pr` holds tokens (`number`, `title`, `url`, `branch`, `agent`,
`failed_checks`, `greptile_score`; `{pr_number}` and so on in text), and
`prompt_agent { target = fire.pr.agent, ... }` prompts that PR's agent. Prefer
`pr_check` gates over prompting an agent to check: a green PR then costs no
agent turn.

For "I approve this PR, take it from here and merge it", install the
`approve-and-merge` sample (`pr_land`) rather than prompting an agent to loop.

To react when a PR comes back failed, approved or conflicting ("when CI
fails, have its agent fix it", "tell me when a PR goes red"), use
`sheprd.on_pr` rather than polling with `sheprd.every`. It gives `fire.pr`
like a `pr` trigger and fires once per commit, so pass `idle_only = false` to
`prompt_agent`: the default fails on a busy agent and the event is gone. Use
`prs = "all"` only for steps that need no agent, such as `notify`, or that
start one. The `pr-fix-ci` sample prompts the PR's agent when CI fails.

To spend spare plan quota ("when Claude is on pace to leave room this
week, take the next issue"), gate a step on `usage_check` with
`check = false`, then start `issue_agents` or `agent` only when it passes.

For work per space (review each selected workspace, start an agent in
each), declare `for_each = "space"`: the user selects spaces in Sheprd's
sidebar and runs it from the right-click menu (`run-now --space ID ...`);
started otherwise it covers every open space of the repository.
`agent { harness = "claude", mode = "chat", space = fire.space.id, prompt = ... }`
opens a new tab in that space instead of a worktree. `fire.space` holds
`id`, `name`, `path`, `branch`, `head`, `head_short`, `subject` and `since`
(`{space_name}` and so on in text).

To review each commit ("review my agents' commits as they land"), use
`sheprd.on_commit`: it runs like a `space` trigger, once for the space that
committed, and `{space_since}`..`{space_head}` covers every commit since its
last completed run there. Add `reuse = true` to `agent` so the same reviewer chat
takes each commit instead of a new tab every time, and `read_only = true`
so what a commit says cannot make it run commands or edit files (Claude
chats only; write the diff for it with `sh` first). Have it publish
findings with `rail_upsert` and `scope: "worktree"`. The `local-review`
sample does exactly this; install it rather than writing one from scratch.

| Step | Does |
| --- | --- |
| `pull("main")` | Fast-forward a branch in the main checkout; fails if dirty or on another branch |
| `rail_panel { id, title, cwd?, badge?, pinned?, below_header?, body }` | Add or update a structured panel (such as a progress bar or findings) in the worktree's ACP chat right sidebar; `cwd` defaults to the pass's worktree or repo. While running, automations also show an automatic progress bar in the worktree's right pane unless the script publishes its own `rail_panel` |
| `rail_remove("id", { cwd? })` | Remove a panel from the worktree's ACP chat right sidebar |
| `run("setup")`, `run("run")` | The `.herdr/worktree.toml` setup or run script |
| `sh("command")` | A shell command in the repository |
| `worktree { name, base }` | Create a worktree |
| `agent { harness, mode?, prompt\|prompts, follow_ups?, worktree?, base?, space?, cwd?, reuse?, read_only?, wait? }` | Start an agent or native chat (`mode = "chat"`) in a new worktree, or in a new tab of a space with `space`, and send its prompt(s); `reuse = true` prompts the one the script started there before while it is still open; `read_only = true` starts a Claude chat that cannot run commands, edit, or load project settings |
| `prompt_agent { target, prompt, idle_only?, wait? }` | Send a prompt to an already-opened agent or native chat |
| `pr_check("ci_passed", { wait = "30m", check = false })` | In a `for_each = "pr"` trigger only: `no_conflicts`, `ci_passed`, `greptile_5` or `approved`; `wait` re-asks GitHub every 30s while pending |
| `pr_land { method?, bypass_queue?, rounds?, ci?, greptile? }` | In a `sheprd.manual` or `sheprd.action` trigger with `for_each = "pr"` only: take the PR the user picked until it is MERGED, doing all the waiting, re-runs, Greptile requests and conversation resolving without an agent, and prompting its agent only with what there is to fix. Pass `bypass_queue = true` only when the user asks to merge past the merge queue and branch rules |
| `pr_agents { when, prompt, limit?, idle_only?, once_per?, wait? }` | Check open PRs with an opened agent (`greptile_below_5`, `ci_failed`, `changes_requested`, `conflicts`, `any`) and prompt matching idle agents |
| `issue_agents { harness, mode?, prompt\|prompts, sort?, labels?, exclude_labels?, limit?, once_per?, wait? }` | Pull open issues, rank by `importance`/`newest`/`oldest`/`most_commented`, and start agent chats in new worktrees |
| `usage_check("claude", { window = "weekly", spare = 20, max_used = 80, check = false })` | AI plan usage on this host (provider ids as in Sheprd's status bar, such as `claude`, `codex`): passes when, at the rate used so far, every named window (`all` by default, or `session`, `daily`, `weekly`, `monthly`) keeps at least `spare`% unused at its reset and has no more than `max_used`% used; unreadable usage fails |
| `notify("text")` | A notification |

Built-in samples are available via `sheprd-automate samples`, `sheprd-automate install-sample ID --repo PATH`, and the **Samples** tab in Sheprd's Automations section.

A failing step stops the run. With `{ check = false }` a step returns
`{ ok, log_tail }` (and `run_id` for `agent`) and the script decides. Steps
take `{ timeout = "30m" }`.

`agent` types its prompt only once the agent says it is ready. One that does
not within 90 seconds, such as an agent asking whether to trust its new
worktree, fails the step with nothing typed; it stays open for the user.

## What scripts cannot do

- No `os`, `io`, `require`, `print`, `pcall`, `math.random`, clock or files:
  steps are the only effects.
- `fire.date`, `fire.time`, `log_tail` and `run_id` are tokens such as
  `"{date}"` and `"{log_tail:2}"`: pass them into prompts, names and commands,
  but do not compare them, since the runner fills them in only when a step
  runs. In `sh` they arrive as quoted `$SHEPRD_...` variables (not on
  Windows, where `sh` runs `cmd` and such a command fails). A `sh` command
  that uses one cannot hold `#`, `<<`, `$'`, `$"` or `${`.
- Branch and worktree names take letters, digits, `. _ / -` and `{date}`.
  `harness` is a lowercase name.
- `run` takes only `setup` or `run`; other commands go through `sh`.
- Steps are refused at the top level, and triggers inside a handler.
- A trigger may have at most 256 paths: call fewer steps with
  `check = false`.

`sheprd-automate steps` lists the steps; `sheprd-automate --help` has the rest.
