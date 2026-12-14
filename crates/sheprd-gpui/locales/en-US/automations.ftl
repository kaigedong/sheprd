# The activity bar's Automations section: the scripts sheprd-automate runs on
# each host, their runs, and the dialogs that approve a script or install
# sheprd-automate. $host is a host's name; $name is a script's name, as its
# author wrote it.

automations-title = Automations
automations-mode-hosts = Hosts
automations-mode-timeline = Timeline
automations-mode-samples = Samples
automations-updating = Updating…
automations-refresh = Refresh
# The header's meter of tokens agents used today, against the hosts' caps.
# $used and $cap are short counts, such as 340k or 1.2M.
automations-meter = { $used } / { $cap } tokens today
# What this machine is called when nothing else names it: a host card's
# title, and inside sentences such as "this computer has not been read yet".
automations-this-computer = This computer
automations-this-computer-name = this computer

# A host's card.
automations-no-hosts = No host is connected.
automations-reading = Reading…
automations-missing-here = sheprd-automate is not installed here, and this app does not ship it.
automations-missing-host = sheprd-automate is not installed on this host.
automations-no-scripts = No scripts yet. Put one in .herdr/automations/ of a repository, check it with `sheprd-automate check`, then approve it here.
automations-browse-samples = Browse samples
automations-samples-intro = Ready-to-use scripts showing what Sheprd automations can do. Adding a sample makes it one of your personal scripts, which runs on every repository chosen under Runs on once you review and approve it.
automations-samples-no-repo = Automations run on no repository yet. Choose the repositories with Runs on, above, before adding a sample.
# The header button naming the repositories automations run on, and its list.
automations-repos-runs-on = Runs on
automations-repos-none = no repository
# $names are the first repositories' names, joined with ", "; $more is how many
# others there are.
automations-repos-more = { $names } +{ $more }
automations-repos-hint = Automations run only on the ticked repositories: their own scripts load, and your personal scripts and samples go through them.
automations-repos-empty = No Git repository is open or known on a connected host.
automations-sample-add = Add
automations-sample-added = Added
automations-sample-show-script = Show script
automations-sample-hide-script = Hide script
automations-doing-install-sample = Adding sample…
automations-sample-pr-gate-name = PR gate
automations-sample-pr-gate-category = Pull requests
automations-sample-pr-gate-schedule = every 30m, or from a chat
automations-sample-pr-gate-description = Goes through every open pull request that has an opened agent, or only the chat's own when started from Automations under + in a chat. Checks for merge conflicts, waits for CI to finish and for Greptile's review, and prompts that PR's agent with what failed. A green pull request costs no agent turn.
automations-sample-approve-and-merge-name = Approve & merge
automations-sample-approve-and-merge-category = Pull requests
automations-sample-approve-and-merge-schedule = from a chat
automations-sample-approve-and-merge-description = Run it from Automations under + in a chat to approve that chat's pull request as it is now. It watches CI, Greptile and merge conflicts itself, runs jobs that failed on their network again, asks Greptile for reviews, resolves settled conversations, and merges once everything passed on the same commit. The PR's agent is prompted only when there is something to fix, with the failing logs and findings already in the prompt. It stops and tells you when a person's review is open, someone else pushes, or the agent needs you.
automations-sample-review-spaces-name = Review selected spaces
automations-sample-review-spaces-category = Review
automations-sample-review-spaces-schedule = from the sidebar
automations-sample-review-spaces-description = Select spaces in Sheprd's sidebar (Shift for a range, Command to add or remove one), right-click them, and run it: each space gets a new tab with a Claude chat that reviews the work on its branch. Started without a selection, it reviews every open space of the repository.
automations-sample-pr-greptile-five-name = PR Greptile 5/5
automations-sample-pr-greptile-five-category = Pull requests
automations-sample-pr-greptile-five-schedule = every 15m
automations-sample-pr-greptile-five-description = Checks every open pull request that has an opened agent tab. When Greptile's review score is below 5/5, sends a prompt to that opened agent asking it to reach 5/5, resolve all conversations, re-trigger Greptile, and iterate until 5/5.
automations-sample-pr-fix-ci-name = Fix PR CI failures
automations-sample-pr-fix-ci-category = Pull requests
automations-sample-pr-fix-ci-schedule = when CI fails on a PR
automations-sample-pr-fix-ci-description = Prompts a pull request's opened agent as soon as GitHub reports that CI failed on it: once the checks of a commit have finished and at least one failed, it sends the failing check names to that agent so it can inspect the logs, fix the failure, and push. Each commit prompts once, and an agent that is busy gets the prompt after its current turn.
automations-sample-triage-issues-name = Triage issues to PRs
automations-sample-triage-issues-category = Issues
automations-sample-triage-issues-schedule = weekdays at 09:00
automations-sample-triage-issues-description = Pulls open repository issues, ranks them by importance (priority labels, reactions, and activity), skips issues already worked on, creates a new workspace and worktree with a native agent chat for each top issue, asks it to plan a fix, and then proceeds to implement, commit, push, and open a PR.
automations-sample-spare-quota-issues-name = Spend spare Claude quota on issues
automations-sample-spare-quota-issues-category = Issues
automations-sample-spare-quota-issues-schedule = every 2h
automations-sample-spare-quota-issues-description = Every two hours, reads this host's Claude plan usage. When the weekly window, at the rate used so far, would still have at least 20% left at its reset, and the 5-hour session window is not running out, takes the most important open issue nobody has started, and opens a new workspace with a native Claude chat to fix it and open a pull request.
automations-sample-nightly-ci-name = Nightly main CI fixer
automations-sample-nightly-ci-category = Validation
automations-sample-nightly-ci-schedule = mon-fri at 03:00
automations-sample-nightly-ci-description = Fast-forwards main on weekday nights, runs the repository's validation command, and starts an agent chat in a fresh worktree with the failure tail whenever validation fails.
automations-sample-security-check-name = Security check with worktree findings
automations-sample-security-check-category = Security
automations-sample-security-check-schedule = from a space or chat
automations-sample-security-check-description = Runs on a selected space (or from any chat in the worktree). Displays a progress bar in the worktree's ACP right pane while opening a Claude chat tab that audits the branch for security issues and publishes findings to the shared worktree rail panel.
automations-sample-local-review-name = Local review on every commit
automations-sample-local-review-category = Review
automations-sample-local-review-schedule = on every commit
automations-sample-local-review-description = Watches every open space of the repository. When a commit settles for 90 seconds, a read-only reviewer chat (one per space, reused for every commit, unable to run commands or edit files) reviews what changed since the last review, then publishes a Review panel to the worktree's right pane: findings by severity with a Fix button that drafts the fix into the chat you click from, or a Clean result. Change REVIEWER to pick the agent and WHEN to review on push instead.
automations-enable = Enable automations
# $version is sheprd-automate's version, such as 0.4.2.
automations-update-to = Update to { $version }
automations-daemon-up = Daemon up
automations-start-daemon = Start daemon
automations-resume-all = Resume all
automations-pause-all = Pause all
# Facts after a host's name, joined with " · ".
automations-daemon-version = daemon { $version }
# $duration is how long the daemon has run, such as 2h 04m.
automations-daemon-uptime = up { $duration }
automations-daemon-stopped = sheprd-automate { $version } · daemon not running
automations-all-paused = paused

# A host in the list beside a page.
automations-host-missing = Not installed
automations-host-unreachable = Unreachable
automations-host-daemon-down = Daemon down
automations-host-update = Update
# $schedule is the script's schedule as the daemon words it; $tokens a
# short count.
automations-row-detail = { $schedule } · { $tokens } tokens today

# A script's state, beside its schedule. $reason and $why are the daemon's
# own words.
automations-no-trigger = No trigger
automations-running = Running
automations-awaiting = { $reason } · awaiting approval
automations-awaiting-new = New or changed · awaiting approval
automations-invalid = Does not load
automations-paused = Paused
automations-disabled = Disabled
automations-failed = Failed: { $why }
automations-failed-unfinished = Failed: the run did not finish
# $when is a time or a date, such as 03:00 or Wed 03:00.
automations-next = Next { $when }
automations-runs-when-started = Runs when started
# $elapsed is how long the run has run, such as 12m04s.
automations-progress-step = Step { $step }/{ $steps } · { $elapsed }
automations-progress-starting = Starting · { $elapsed }
# How a run went, short: "Wed 03:00 ✓ 41m". $when is a time or a date;
# $mark is ✓, ✕, –, or …; $took a duration.
automations-result = { $when } { $mark } { $took }
automations-result-running = { $when } { $mark }
# Facts of a finished run, joined with " · ".
automations-agents = { $count ->
    [one] 1 agent
   *[other] { $count } agents
}
# $tokens is a short count, such as 340k.
automations-tokens = { $tokens } tokens
automations-interrupted = interrupted
# A script's limits. $tokens is a short count; $time a duration, such as 1h 00m.
automations-caps = Caps: { $agents ->
    [one] 1 agent
   *[other] { $agents } agents
} per run · { $tokens } tokens a day · { $time } per run

# What a button says while the host works on it.
automations-doing-approve = Approving…
automations-doing-pause = Pausing…
automations-doing-resume = Resuming…
automations-doing-run = Starting…
automations-doing-start = Starting the daemon…
automations-doing-stop = Stopping…
# A command that failed on a host. $error says why.
automations-action-failed = { $host }: { $error }

# The timeline.
automations-group-needs-you = Needs you
automations-group-now = Now
automations-group-next = Next
automations-group-today = Today
automations-group-yesterday = Yesterday
automations-group-this-week = This week
automations-group-older = Older
automations-all-hosts = All hosts
automations-recent-count = { $count ->
    [one] 1 recent run
   *[other] { $count } recent runs
}
automations-timeline-empty = Nothing has run, and nothing is scheduled.
automations-older-runs = Each host keeps its last { $count } runs; older ones are in `sheprd-automate runs` on the host.
automations-review-reason = { $why } · review and approve
automations-review-new = New or changed · review and approve
automations-review = Review

# A script's and a run's pages.
automations-page-gone = This script is not on its host's last reading.
automations-run-number = Run #{ $run }
automations-earlier-lines = { $count ->
    [one] … 1 earlier line
   *[other] … { $count } earlier lines
}
automations-plan = Plan
automations-no-plan = The host could not plan this script.
automations-recent-runs = Recent runs
# $tokens is a short count, such as 1.2M.
automations-tokens-days = Tokens, last { $days } days · { $tokens }
automations-review-approve = Review and approve
automations-run-now = Run now
automations-stop-run = Stop run
automations-pause = Pause
automations-resume = Resume
automations-no-runs = No run among the host's recent runs.
automations-reading-run = Reading the run…
automations-hide-log = Hide log
automations-full-log = Full log
automations-no-step = No step has started.
automations-usage = Usage
automations-usage-tokens = Tokens
automations-usage-cpu = CPU
automations-usage-memory = Peak memory
automations-usage-agents = Agents
automations-unknown = unknown
# A step's line. $summary is the daemon's; $took a duration, such as 41s.
automations-step = { $summary } · { $took }
automations-step-exit = { $summary } · { $took } · exit { $code }
automations-open-pane = Open pane
# $worktree is a checkout's path on the host.
automations-worktree = Worktree { $worktree }
automations-reading-log = Reading the log…
automations-log-truncated = The end of a longer log; the host keeps the rest.
# Facts of a run, joined with " · ". $when is a time or a date.
automations-run-started = Started { $when } { $why ->
    [schedule] on schedule
    [late] late, after the daemon was down
    [commit] on a new commit
    [pull-request] when a pull request changed state
   *[manual] by hand
}
automations-run-trigger = trigger { $name }
automations-run-took = took { $duration }
automations-run-running = running for { $duration }

# How long until something fires, in the timeline's Next group.
automations-in-now = now
automations-in-minutes = in { $minutes } min
automations-in-hours = { $minutes ->
    [0] in { $hours } h
   *[other] in { $hours } h { $minutes } min
}
# A duration in its two largest units: 3s, 12m04s, 2h 04m, 4 d. $seconds
# and $minutes after a larger unit are two digits.
automations-span-seconds = { $seconds }s
automations-span-minutes = { $minutes }m{ $seconds }s
automations-span-hours = { $hours }h { $minutes }m
automations-span-days = { $days } d

# A size in bytes. $value is a number, such as 3.1.
automations-size = { $unit ->
    [b] { $value } B
    [kb] { $value } KB
    [mb] { $value } MB
    [gb] { $value } GB
   *[tb] { $value } TB
}

# Notifications.
automations-notify-failed = { $name } failed on { $host }
automations-notify-unfinished = the run did not finish
automations-notify-approval = { $name } waits for approval on { $host }
automations-notify-approval-body = Review its plan in Automations before it runs.

# Approving a script.
automations-approve-title = Approve { $name } on { $host }?
automations-approve-note = Approving lets it run on its schedule with exactly this content. Any change to the file needs approval again.
automations-approve-host = Host: { $host }
# $path is the script's path on the host.
automations-approve-file = File: { $path }
# $hash is the script's SHA-256.
automations-approve-content = Content: sha256 { $hash }
automations-approve-no-plan = The host reported no plan for this script, so there is nothing to review and it cannot be approved here. Check it with `sheprd-automate check` on the host.
automations-approve-confirm = Approve on { $host }
automations-cancel = Cancel
automations-close = Close

# Installing or updating sheprd-automate on a host.
automations-enable-title = Enable automations on { $host }?
automations-update-title = Update automations on { $host }?
automations-enable-note = Nothing is written outside your home directory on the host, and nothing runs as root.
automations-enable-checking = Checking the host's platform…
automations-enable-installing = Copying and starting sheprd-automate…
# $platform is a system and processor, such as linux-x86_64; $size a size,
# such as 3.1 MB; $hash the start of the build's SHA-256.
automations-enable-copies = Copies sheprd-automate { $version } for { $platform } ({ $size }, sha256 { $hash }…) from this app.
# $program is the command's name, sheprd-automate.
automations-enable-into = Into ~/.local/share/herdr-automate/bin/{ $version }/herdr-automate, linked from ~/.local/bin/{ $program }.
automations-enable-then-update = Then, unless automations are running, stops the daemon (`sheprd-automate shutdown`) and starts the new one (`sheprd-automate start`). If any are running, the update stops there: try again once they finish.
automations-enable-then-install = Then installs a user service with `sheprd-automate install-service` (a systemd user unit on Linux, a launchd agent on macOS) and starts the daemon.
automations-enable-confirm = Enable on { $host }
automations-update-confirm = Update on { $host }
# After installing. $message is what sheprd-automate said, kept as it is.
automations-enabled = Automations are on for { $host }.
automations-enabled-said = { $host }: { $message }

# Cross-host personal sync, multi-host approval, and droplets.
automations-sync-to-hosts = Sync to hosts
automations-sync-done = Synced { $name } to { $count ->
    [one] 1 remote host
   *[other] { $count } remote hosts
}.
automations-sync-partial = Synced { $name } to { $ok } host(s); { $failed } failed.
automations-sync-none = No connected remote host has sheprd-automate ready.
automations-approve-also-on = Also approve identical script on:
automations-pin-droplet = Pin droplet
automations-unpin-droplet = Pinned
automations-droplets-heading = Droplets
automations-droplets-drop-hint = Drop to run
automations-droplets-click-hint = Click or drop
automations-droplets-none-compatible = No approved automation accepts these items.
automations-droplets-release-to-run = Release to run
automations-droplets-drop-to-run = Drop to run on { $target }
automations-droplets-pick-one = Drop onto one of the automations listed.
automations-droplets-files = { $count ->
    [one] 1 file
   *[other] { $count } files
}
automations-palette-prefix = Automation: { $name }
automations-menu-section = Automations
