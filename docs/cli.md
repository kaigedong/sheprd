# Command line

`sheprd` is also a command line for the running Sheprd app. Herdr's own
`herdr` CLI drives the daemon: workspaces, terminal tabs, panes, agents,
worktrees, and notifications. `sheprd COMMAND` covers what only this
client knows or draws: its windows, its own tabs (pages, code, reviews,
Devices), the activity bar's sections, worktree notes, checkpoints, forwarded
ports, and its settings.

Commands reach the app over a socket of its own,
`$XDG_STATE_HOME/herdr/gpui/control.sock` (default `~/.local/state/`), which
only your user can open; on Windows, over a named pipe (see
[Windows](#windows)). An agent on an SSH host has no path to it; there,
the app's managed shim at `~/.local/state/herdr/gpui/bin/herdr-gpui` offers
`browser open` (web addresses and the host's files) and `browser reload`
through Herdr workspace metadata (see
[remote agents](../crates/sheprd-gpui/README.md#letting-agents-open-pages)),
and every other command exits 8 for Herdr 1 callers. Remote Herdr 2 callers
use terminal labels over the existing core bridge for `browser open`,
`browser reload`, and `browser feedback [--wait SECONDS]` (also `feedback`).
Feedback requires Python 3 on the remote host, waits up to 600 seconds, and
returns exit 4 when there are no notes. The window must remain connected and
hold a driving tab for the caller. Host-qualified terminal identity isolates
same-named terminals on different machines; requests cannot select another
pane. At most eight feedback calls are pending. Replies are bounded by the
normal notes budget and acknowledged after printing; cancellation, timeout,
or disconnect returns unacknowledged notes to the queue. A lost acknowledgement
can cause a duplicate on retry. Existing labels at first connection and requests
on unshown terminals remain intentionally non-replayable. No browser server is
started remotely. Cloud and WSL use the same core reply route; cloud loopback
URLs still need a separately reachable address, while SSH uses the existing
port forward and WSL uses localhost integration.
Annotation screenshots are transferred to that caller's host before delivery,
with caller/connection revalidation and cleanup of unaccepted uploads. A failed
or unsupported transfer warns in the app and returns text without local paths.
SSH/cloud screenshot transfer requires a Linux/macOS desktop; WSL mapping is
supported by the Windows desktop.

A few commands work from files alone and
need no running app; they say so below.

## A second app

One Sheprd app is the primary: it owns the control socket, the saved tabs,
and the app's state files (drafts, worktree notes, window layout, and the
like), and runs the updater and the services that act for the whole
computer. Launching Sheprd again on Linux or Windows brings that app
forward. `sheprd --new-instance` starts a secondary app beside it instead:
it shows the same daemons and terminals, and opens with the primary's tabs
and state as they were, but saves none of its changes, does not update
itself, and does not answer `sheprd COMMAND`, which keeps going to the
primary. Its window title ends in "(Secondary)", and it says so as it opens.
Any launch that finds another app answering on the control socket starts
as a secondary in the same way.

A secondary reads each daemon's device tags, text shortcuts, and favorite
agents, but keeps its own edits to them to itself, so they end when it
quits. Marking an agent read reaches its daemon from either app, as it
does from a phone: the agent was read either way.
Denying a usage panel's Keychain access there still takes the grant out
of the saved copy, so a later launch never reads that item without asking,
and machines added over Bluetooth connect through their relays from either
app.

On Windows, `sheprd.exe` is a console program, so a shell waits for it and
sees its exit code; the installers put its directory on `PATH`. The Start menu
opens `sheprd-launcher.exe` instead, which starts it without a console
window.

```sh
sheprd --help              # every command
sheprd COMMAND --help      # one command
```

## Options and output

For app-kept work and tab commands from remote Herdr 2 terminals, the managed
shim supports scoped `tab [list]` and `tab close-finished [ID...] [--dry-run]`,
notes, mute/status, worktree dialogs/listing, `worktree create --yes`, setup/run scripts, checkpoint
restore, Teleport, and fan-out with scoped replies and the same confirmation
policy. See [the remote work contract](remote-core-work.md) for host/window
identity, bounds, cancellation, and the full-binary-only Git commands. Remote
tab and notes listings are restricted to the caller's workspace/host.

Every command accepts:

- `--json`: print one JSON document instead of text. Errors become
  `{"error": {"code", "message"}}` on standard output.
- `--window ID`: act in that window (IDs come from `window list`). By default
  a command acts in the window showing the caller's workspace
  (`HERDR_WORKSPACE_ID`, which Herdr sets in every pane). In a Herdr 2
  (herdr-core) terminal the caller is that terminal (`HC_TERMINAL_ID`, which
  herdr-core sets in every terminal): the command acts in the window and
  workspace of the tab holding it, and pages it opens and their notes belong
  to it as they would to a Herdr pane. When no window shows it, as for a
  session the app does not show, the command exits 5 rather than act on
  another session's window. Outside both, it acts in the frontmost window.
  From a herdr-core terminal in a workspace Sheprd keeps for Herdr 2, `work`
  notes, mutes, scripts, fan-out, `checkpoint restore`, and `host pr` target
  that workspace without requiring a Herdr 1 snapshot. Scripts and fan-out
  use the same host capabilities and trust/confirmation flow as its menu;
  dialogs refuse a caller on a host the window is not currently showing.
  A terminal in no workspace the window keeps cannot use these workspace commands.
  Teleport works from a workspace the app keeps for Herdr 2 on this
  computer, as its menu does.

| Exit | Meaning |
| --- | --- |
| 0 | Done |
| 1 | Refused or failed |
| 2 | Invalid arguments, or an address or file that cannot be shown |
| 3 | Sheprd is not running |
| 4 | Nothing yet: no notes, no event, no pull request, condition not met |
| 5 | The window, workspace, tab, host, or file is not there |
| 6 | A dialog is open in the window, or the app is busy |
| 7 | The app did not answer in time |
| 8 | Not available on this platform or in this version of the app |

## Commands

### App and windows

| Command | What it does |
| --- | --- |
| `status` | Whether the app runs, its version and control protocol, windows, and hosts |
| `app focus\|hide\|quit` | Bring the app forward, hide it, or quit it (Herdr keeps running) |
| `window [list]` | Windows with their IDs, size, workspace, and hosts |
| `window alerts` | The alerts the window kept, newest first, including those held back by quiet hours; `run clear_all_notifications` empties them |
| `window new [--session NAME]` | Another window, of your own Herdr session or a named local session |
| `window focus ID` | Bring a window forward |
| `window fullscreen [on\|off\|toggle]` | |
| `window size [WIDTHxHEIGHT]` | Print or set the window's size; windows cannot be moved |
| `window detach\|reconnect` | Detach from, or reconnect to, the selected host |
| `ui settings [PAGE]` | Open a Settings page, such as `ui settings voice` for speech accounts. Omit PAGE to list pages and row IDs |
| `ui highlight ROW_ID` | Open Settings at that row, scroll it into view, and highlight it |
| `ui guide TEXT [--highlight ROW_ID]` | Update one persistent top banner (three lines maximum), optionally opening and highlighting a Settings row |
| `ui guide --clear` | Dismiss the banner and highlight; the person can also dismiss it |
| `ui sidebar\|statusbar\|menubar [on\|off\|toggle]` | For this window and session. `menubar` is the in-window menu bar on Linux and Windows; macOS, whose menus are the system's, exits 8 |
| `ui font-size +\|-\|reset\|POINTS` | The terminal font size for this session |
| `ui traces [--host ID\|--tag TAG\|--all]` | Without options, read prepared replication status, the current `filter`, and indexed `hosts` with stable IDs and device tags. `peers` report `waiting`, `syncing`, `ready`, or `failed` (with `error`). With a filter, open Traces for that host or existing device label, or clear the source filter. Unknown hosts/tags exit 5; usual `--json` and `--window` targeting applies. Cached hosts remain filterable offline. For recent concurrency, daily peaks, and participants, use the companion’s [traces overlap command](traces.md#host-command-line). |
| `ui tour [CHAPTER]` | Open the welcome tour over the window, at its first chapter or at `welcome`, `workspaces`, `chats`, `worktrees`, `pull-requests`, `machines`, `phone`, or `make-it-yours`. It only explains the app; the person reads and closes it. Requires `[features] onboarding_tour = true` (Settings > Labs). Exits 6 while a dialog that cannot close holds the window or an agent's card, such as a secret or code prompt, shows there; the tour never covers one. Exits 8 while the feature flag is off or in a Moonframe window |
| `ui agent-group [NAME\|all]` | List the agents panel's coordinator groups, marking the one shown, or show one group's sessions with its coordinator first, or `all` of them, for this window and session. Exits 5 for a group no coordinator names and 8 unless `[sidebar] coordinator_suffix` is set and the agents panel is shown |
| `ui panel workspaces\|overview\|pull-requests\|issues\|tasks\|security\|automations\|bots\|ports\|usage\|traces\|memory\|library` | Show an activity bar section: Workspaces with the sidebar expanded, Overview of what needs you on every host, the focused workspace's pull requests or issues across the window, Beads tasks across the window's projects, the vulnerability reports and Dependabot alerts of your repositories, every host's automation scripts and runs, [Bots](bots.md) on this computer, every port this computer's user listens on, every host's plan usage, local and replicated agent session history and connected-host sync status in [Traces](traces.md), repository agent memory, or everything sent in chats in the [Library](library.md) |
| `run COMMAND` | Any app command by its `[keybindings]` name, as the palette runs it. `run new_tmux_terminal` (tmux-enabled builds) and `run new_core_terminal` open a terminal on that backend regardless of the default |
| `commands` | The names `run` accepts (no app needed) |
| `open DIR` | Open a folder as **Open Project** in the palette does, starting the app if needed (below) |

`open DIR` checks the folder where you run it and resolves it to an absolute,
canonical path. A path that does not exist exits 5; a file, or a folder in a
device namespace (`\\.\…`, `\\?\GLOBALROOT\…`, and on Unix `/dev`, `/proc`,
`/sys`), exits 1. The app then opens the command palette on
its projects and opens the folder there, which focuses the workspace already
rooted in it or starts one, on the window's local Herdr, and brings the window
forward. A dialog open in the window refuses it (exit 6); the palette shows
anything that goes wrong after that, such as the folder disappearing.

When no Sheprd is running and no `--window` is given, `open` starts the app,
as a plain `sheprd` would, then asks again every quarter second until the
window has connected to the local Herdr and accepts the folder. It waits at
most 20 seconds after starting the app, then exits 7. Explorer's **Open in
Sheprd** entry, which both Windows installers add, runs this command through
`sheprd-launcher.exe`, so no console window appears.

### Demo

A demo is a second Sheprd with made-up projects, terminals, and agents, in a
profile of its own ([plan](demo-mode-plan.md)): under `<state>/demo/`, or in
a private `/tmp/sheprd-demo-<uid>` when its socket paths would not fit there
(`SHEPRD_DEMO_HOME` overrides both, for tests). `app.log` in the profile holds
what the demo app printed. It
joins a made-up herdr-core, runs no program, reads none of your sign-ins,
settings, or ports, and leaves your own sessions alone. **Sheprd › Try the
Demo**, **Help › Try the Demo**, the macOS Dock menu, the Command Palette's
**Try the Demo**, and `sheprd --demo [--preset NAME]` open one too; in the
demo, the menus and the violet strip at the window's foot offer **Journal**,
**Start Over**, and **Exit Demo** (hidden with `--bare`).
These commands run here, whether or not your own Sheprd runs.

| Command | What it does |
| --- | --- |
| `demo [status]` | Every demo profile, newest first: whether a demo runs in it, its process, and how many journal entries it holds |
| `demo start [--preset starter\|team\|warrior\|stress] [OPTIONS]` | Open a demo in a new profile: `starter` is one computer with two projects, an agent in a chat (ACP) and one in its terminal (CLI); `team` (the default) is three hosts with agents of eight kinds; `warrior` is eight hosts and dozens of agents; `stress` is twelve hosts and ~300 agents. Options: `--scenario FILE\|tour\|pr-failing-checks`, `--seed N`, `--hosts N`, `--agents N`, `--tps N`, `--clock auto\|manual`, `--bare`, `--profile NAME`. Profiles no demo runs in are removed after two minutes |
| `demo stop` | Ask every running demo to quit. Exits 4 when none runs |
| `demo reset [--preset NAME]` | Stop running demos and open a fresh one, of the newest demo's preset unless another is named |
| `demo start --phone [--lan]` | Also serve the demo to the iOS and Android apps: the demo app runs its own `sheprd-remote-control` for the profile only, named for the demo's computer, with no push relay, listening on this computer only, or with `--lan` on every network interface, never advertised over Bonjour; `--lan` prints a warning that the daemon is reachable on the network until the demo closes. Its log is the profile's `remote.log` |
| `demo pair [--simulator\|--emulator\|--device]` | Print a pairing link for the newest demo started with `--phone`, for an iOS simulator (`127.0.0.1`, the default), an Android emulator (`10.0.2.2`), or a phone on the network, and approve the phone that claims it within three minutes. For a demo started with `--lan`, any phone is approved only after you confirm in the terminal that it shows the same code On a simulator: `xcrun simctl launch DEVICE so.pen.herdr.remote -pairLink LINK`; on Android, paste the link in Pair |
| `demo journal [--lines N] [--follow] [--kind KIND]` | What the newest demo's requests would have done instead of doing it: commands run, prompts sent, keys typed, tabs saved, PR/issue/beads/automation actions (default 50 entries). `--follow` streams new entries; `--kind` filters by effect name (e.g. `run`, `send`, `pr_action`). Exits 4 when there is no demo |
| `demo tick [N]` | Advance the running demo's fake core servers by `N` ticks (default `1`), useful with `--clock manual` |
| `demo set AGENT STATE` | Force a named demo agent or chat into `working`, `blocked`, `idle`, `done`, or `failed` |
| `demo stats` | Print tick count, sent/missed terminal output events, and journal entry count for the running demo |

To drive a running demo, run any other command in its profile's environment:
`env -i HOME=P/home XDG_STATE_HOME=P/state XDG_CONFIG_HOME=P/config sheprd
tab list`, where `P` is the profile `demo status` prints. `just test-demo`
does that for every panel and tab, and fails if the demo started a process or
opened a network socket.

### The app's own tabs

| Command | What it does |
| --- | --- |
| `tab [list] [--workspace]` | Pages, code, reviews, Devices, and Herdr 2 terminal tabs with IDs. `--workspace` restricts the listing to the caller's workspace and host, includes the terminal backend in each JSON pane, per-pane agent/lifecycle status and `close_finished` eligibility, and with `--json` returns `{"tabs": [...], "omitted": N}` |
| `tab close-finished [ID...] [--dry-run]` | Revalidate live core state and close only Herdr 2 terminal tabs in the caller's workspace and host whose panes are all definitively finished (`done` while running). Protects the caller's tab, preserves focus, rejects cross-workspace/cross-host IDs, and returns closed and skipped tabs with reasons (`--dry-run` previews without closing) |
| `tab focus\|close ID` | |
| `browser open\|reload\|feedback` | Files and web addresses open in a background tab. Use `--focus` to select it or `--beside` for a visible split. From a Herdr 2 terminal that a Sheprd on another computer shows, a page opens in the window the person used last, there or here, and `reload` reaches both (see [remote core browser](remote-core-browser.md#where-the-person-is)). See [browser tabs](../crates/sheprd-gpui/README.md#browser-tabs) |
| `browser list` | Page tabs only. A tab with `phone_controlled: true` is busy until handover. See [live tabs](mobile-browser.md). |
| `browser navigate ID URL` | Load another address in a page tab |
| `browser back\|forward ID` | |
| `browser zoom ID +\|-\|reset\|PERCENT` | Zoom a page tab a step, back to 100%, or to 50-300%; the tab keeps it |
| `browser text ID` | Read the page’s text in the background |
| `browser screenshot ID PATH` | Capture the page without selecting the tab, at most 2000 px a side (macOS and Linux X11/XWayland). Both screenshot and text report busy if an inactive Mac window would need to create the page |
| `code open FILE[:LINE]` | A read-only code tab at a line |
| `code edit FILE[:LINE]` | Your terminal editor, in a new pane beside yours |
| `devices` | The Devices overview |
| `machine [open [NAME]]` | The virtual machine called NAME (default `default`) in a background tab, started or resumed if it is not running. Closing the tab leaves it running; quitting Sheprd saves or gracefully shuts it down (Apple silicon Macs and Linux KVM hosts) |
| `machine start NAME` | Start it without a tab, resuming it if it was saved; `machine agent` tells when it is ready |
| `machine claim NAME [--wait S]` | Atomically reserve for the calling pane/terminal for 15 idle minutes; repeat to renew. Busy exits 6. `--wait` (1–600 seconds) retries with progress on stderr every five seconds, preserving JSON stdout |
| `machine release NAME` | Release your own reservation when finished; another owner gets exit 6 |
| `machine list` | Sheprd VM slots in use, total limit, and slots available (2 on macOS; RAM-bounded on Linux KVM), followed by each machine's reservation owner and idle seconds remaining (or unreserved), state, CPUs, memory, display, and disk use. Exits 4 when there are none |
| `machine set NAME [--cpus N] [--memory GB] [--display fit\|WxH]` | What it boots with next, after it next shuts down |
| `machine suspend NAME` | Save it and stop it; it resumes where it was when next shown (when supported by the guest/backend) |
| `machine delete NAME` | Add a notice to review deletion in Settings and free its disk; the user confirms there |
| `machine new\|create NAME --from IMAGE` | Make a machine from an image: a sparse/reflink clone with its own identity so several can run at once |
| `machine new\|create NAME --os linux\|windows\|custom [--iso PATH]` | On Linux KVM: provision a pinned Ubuntu Wayland VM (`--os linux`), a Windows 11 Secure Boot + TPM 2.0 VM (`--os windows --iso PATH`), or a Bring-Your-Own Custom QEMU VM (`--os custom`, writes editable `qemu.json`) |
| `machine new [NAME]` | Add a notice that the user can click to open Virtual Machines settings and confirm creating a new VM (`NAME` or `default`). Exits 2 when `NAME` exists |
| `machine image [list]` | The images machines can start from. Exits 4 when there are none |
| `machine image save MACHINE IMAGE` | Keep a shut down machine as an image. Exits 6 while it runs or is suspended |
| `machine image delete IMAGE` | Add a notice to review deletion in Settings; the user confirms there. Machines made from it stay |
| `machine setup [NAME]` | Open a background VM tab with the setup guide on the right. It tracks automatic desktop setup on Linux and guides sign-in, agent installation and permissions on macOS |
| `machine agent NAME` | Whether Sheprd Agent answers inside the running machine: its screen size in pixels and available capabilities, including input and screenshots (see [Linux VMs](#working-inside-a-linux-vm) and [virtual Macs](#working-inside-a-virtual-mac)). Exits 1 when it does not answer |
| `machine exec NAME [--timeout S] [--cwd DIR] -- COMMAND...` | Run a command as the machine's logged-in user and print its output, as `cloud exec` does |
| `machine screenshot NAME PATH` | Write a PNG of the machine's screen to PATH |
| `machine click NAME X Y [--right] [--double]` | Click at a point of the machine's screen, in the screenshot's pixels |
| `machine type NAME TEXT` | Type text in the machine as from a keyboard, at most 4096 characters at once |
| `machine key NAME KEY` | Press a key in the machine, with modifiers: `return`, `escape`, `tab`, `cmd+q`, `cmd+shift+4` |
| `machine --host HOST VERB ...` | `open`, `start`, `claim`, `release`, `list`, `suspend`, `agent`, `exec`, `screenshot`, `click`, `type`, or `key` run by the Sheprd on another Mac this window reaches (a host ID or label), when both slots here are busy (see [Virtual Macs on other computers](#virtual-macs-on-other-computers)). Exits 6 when the user declines, 8 when HOST has no Sheprd running, is too old, or cannot be reached |
| `orchestrator [--repo PATH]` | Show the Issues section narrowed to your checkout's project, or PATH's |
| `orchestrator restart RUN [--repo PATH]` | Open the user's confirmation to restart a loaded, owned Herdr 2 run in this project with its saved prompt/model and existing checkout; requires the running app |
| `orchestrator adopt RUN [--repo PATH]` | Read the current process of a loaded legacy run and prepare the user's adoption confirmation; grants no authority until confirmed and revalidated |
| `orchestrator items\|issues\|prs\|tasks` | What it last synced, from its local database (no app needed); `tasks` is the repository's Beads tasks, with each one's assignee, priority, and blockers in `--json` |
| `review` | The review of your workspace's uncommitted changes |
| `px0 [open]` | Open a background px0 tab on your local workspace's checkout (macOS and Windows) |

`px0 open` reuses one editor tab per workspace. It discovers a local px0
workbench or starts an installed px0; `config set px0.url http://127.0.0.1:7777/`
selects an existing workbench, and `config unset px0.url` restores automatic
discovery. `--json` returns the opened tab ID and workspace. Exit 0 means the
tab opened; startup errors appear in that tab with Retry. Remote workspaces
and builds without embedded pages return exit 8. See [px0](../crates/sheprd-gpui/README.md#px0).

### Worktrees and agents

Memory is kept per Git repository on the host the repository is on, in
`repositories/<id>/memory.sqlite3` under Sheprd's state directory, keyed by
the Git common directory every worktree of it shares. Each repository keeps
at most 2000 entries; pinned ones stay, and the least recently used of the
rest go first. Agents learn when to use it from the managed skill. In
`sheprd-acp` chats, the note sent ahead of the first prompt also explains it
and shows `memory index` and the chats started on this computer in the last
6 hours (`memory recent`, at most 8), and each prompt after brings up to 3
entries that share at least two of its keywords and were not shown yet in
that chat.

| Command | What it does |
| --- | --- |
| `labels [list\|add TAG\|rename OLD NEW\|remove TAG] [--worktree] [--pane ID\|--workspace ID]` | Manage labels on the calling agent, or on its checkout with `--worktree`. An explicit pane or workspace uses the local remote-control daemon’s ID. A workspace selects the checkout directly. WSL sessions share checkout labels within the same distribution. The group of unlisted Herdr 2 terminals can span folders and supports only individual agent labels. iOS shows the combined labels on chat and terminal agent rows. Names are case-insensitive, with up to eight labels of 24 characters per target. Renaming or removing affects only the selected target. Requires Remote control on the host. |
| `notes [list]` | Every worktree note |
| `notes get\|clear`, `notes set TEXT` | The note on your checkout (its repository and branch) |
| `library [list] [--kind media\|mockup\|file\|link] [--from me\|agents] [--repo NAME] [--limit N]` | What people and agents sent in this computer's chats and those of the computers Sheprd read ([Library](library.md)): pictures, live pages, files, and links, newest first (default 20, at most 200), each with its ID, caption, address, chat, and computer. A link is listed once, with `shared` in `--json` counting how often it was sent. Exits 4 when there are none (no app needed) |
| `library search WORDS [--kind K] [--from WHO] [--repo NAME] [--limit N]` | The items holding every word in their caption, file name, address, chat, agent, computer, or repository. Exits 4 when nothing matches (no app needed) |
| `library path ITEM` | Where the item's file is on this computer. Exits 5 when it was purged or is not in the library, and 1 when only another computer has it (no app needed) |
| `memory [list] [--all] [--limit N]` | What agents learned about the current directory's repository: pinned entries first, then the most recently used, of the repository and the current branch (`--all`: every branch's). Exits 4 when there are none (no app needed) |
| `memory search WORDS [--all] [--limit N]` | Entries holding every word as a prefix, else any of them, best first; each found counts as used. Exits 4 when nothing matches (no app needed) |
| `memory index [--chars N]` | What an agent should see before it starts, within N characters (default 3000): pinned entries, the branch's own, then the most recently used, with how many more there are (no app needed) |
| `memory get ID` | One entry with its details (no app needed) |
| `memory add [--branch] [--kind KIND] [--name NAME] [--pin] [--details TEXT] TEXT` | Keep TEXT (at most 500 bytes; details up to 16 KiB) for the next agent in any worktree, tab, or chat of the repository, or with `--branch` for the current branch only. KIND is `fact` (default), `gotcha`, `command`, `decision`, `preference`, or `handoff`. With `--name`, a later add of that name updates the entry; the same text again only marks it used. Secrets, tokens, invisible characters, and prompt markup are refused (no app needed) |
| `memory recent [--hours N] [--limit N]` | The chats the person started on this computer in the last N hours (default 6, 1 to 24), newest first: when, the repository (or folder) and branch, and the first prompt, flattened and cut to 300 characters. `sheprd-acp` keeps each new chat's first typed prompt (not a continued chat's, a guest's, a command, or one under 10 characters) for a day in the host's `recent.sqlite3`, most 200; prompts memory would refuse are not kept. Expired ones go when the next chat opens the file. A guest's first prompt is not shown the list. Exits 4 when there are none (no app needed) |
| `memory pin\|unpin ID`, `memory forget ID` | Pin an entry (first in every listing, never dropped; at most 50), unpin it, or remove it; exits 5 when there is none (no app needed) |
| `worktree [status]`, `worktree mute\|unmute` | JSON includes the worktree backend when known (`herdr`, `herdr-core`, `tmux`, or `mixed`). Reports whether your worktree's notifications are muted; silence them or let them through again |
| `progress PERCENT [--label TEXT]` | Show how far your work has come (0 to 100, `15` or `15%`) on your space's row in the sidebar, with TEXT, at most 80 characters, such as `Running tests`. Each layout draws it its own way: Classic rows a bar under the label (normal) or a meter before the percent (compact), Minimal a fill behind the row, Superset a ring around the icon, Orca a bar along the card, and the folded rail a ring around the status dot. Report again as it moves. Reports stay in this app, in memory; nothing reaches the daemon. Works from SSH hosts' Herdr 2 terminals through the managed shim (Python 3). Exits 2 for a percent over 100 |
| `progress busy\|done [--label TEXT]`, `progress failed [PERCENT] [--label TEXT]` | Work with no known end, finished work (cleared after 8 seconds), or work that stopped short. A report nobody updates for 30 minutes goes by itself |
| `progress [status]`, `progress clear` | What your space shows now, or remove it |
| `worktree list` | List app-kept Git workspaces on the caller's host, with host, workspace, path, branch and linked-checkout status; unopened Git checkouts are in the Existing picker. A workspace on a main checkout another one already uses gets a fifth column, `shared:checkout`, or `shared:contended` while agents work in both; JSON has it as `shared_checkout` |
| `space create [DIR] [--label NAME] [--backend BACKEND] [--focus\|--no-focus]` | Create a new space (workspace) in the background on the caller's host, or on the selected host outside a workspace. Without `--backend`, picks the backend you used last (`herdr`, `herdr-core`, or `tmux`) when the host can run it, else the backend with the most open spaces, else your terminal backend setting. Pass `--backend herdr`, `herdr-core`, or `tmux` to override (and remember it as your last-used backend). `DIR` defaults to the caller's or frontmost workspace folder (relative paths are resolved here, and local paths are checked off the UI thread); `--label` sets its display name; `--focus` switches the window to the new space (`--no-focus` is accepted for compatibility). Waits until the space's first terminal starts and opens its tab (returning the failure and cleaning up the workspace if the backend refuses); prints tab-separated `host`, `workspace`, `backend`, `label`, `path`, and `pane` (for a space with only a chat, use `chat new --new-space NAME`); `--json` returns `{host, workspace, backend, label, path, pane?}` |
| `space list` | Every space Sheprd keeps on the caller's host, Git checkout or not (Herdr 2, tmux, and worktree spaces), in sidebar order: one tab-separated line each with ID, label, and folder, and `own` after the caller's own space; `--json` returns `{spaces: [{workspace, label, path, own?}], omitted}`; an answer too long for one message keeps the first spaces and counts the rest in `omitted`. Exits 4 when there are none. Herdr 1 workspaces are listed by `herdr workspace list` |
| `space close ID... [--force] [--dry-run]` | Close other spaces Sheprd keeps on the caller's host (Herdr 2, tmux, and worktree spaces; IDs from `sheprd space list`), as each one's menu Close does: their tabs close and their terminals end. Never closes the caller's own space, and leaves a space with an agent working or waiting on the person open unless `--force`. `--dry-run` reports what would close. Prints one tab-separated line per ID: ID, outcome (`closed`, `would close`, `not found`, `caller's own`, `busy`), and label, then the busy terminals; `--json` returns `{spaces: [{workspace, label?, outcome, busy?}], dry_run}`. Exits 1 when any named space stays open. Herdr 1 workspaces close with `herdr workspace close` |
| `space closed [list] [--repo PATH] [--gone] [--merged]` | The closed spaces the window's hosts keep: the dotted Spaces rows of folders whose last tab closed, kept so they can reopen. One tab-separated line each: ID, folder state (`exists`, `gone`, or `unknown` off this computer), last pull request (`#328 merged`), branch, label, and folder; JSON has `id`, `host`, `label`, `path`, `exists`, `branch`, `repository` (the Git directory), `linked`, and `pr` (`number`, `state`, `url`); an answer too long for one message keeps the first spaces and counts the rest in `omitted`. A `--repo` naming one space's folder stands for that space's whole repository. `--repo` keeps one repository's spaces (its main checkout, its Git directory, or a space's folder; relative paths are resolved here), `--gone` those whose folder no longer exists, `--merged` those whose pull request was merged; filters narrow together. Folders are checked off the UI thread. Exits 4 when none match |
| `space closed forget ID... \| --gone \| --merged \| --repo PATH \| --all [--dry-run]` | Forget closed spaces so their rows leave every window's sidebar: those named by ID (all must exist, else exit 5 and nothing goes), those matching every filter given, or with `--all` every one. Only the reopen entry goes: no folder, branch, or terminal is touched, which is why nothing asks to confirm, as the sidebar's Remove Project does not. `--dry-run` prints what would go. Rows of linked worktrees whose checkout was removed also go by themselves while the app runs |
| `worktree groups` | List the local desktop’s named project groups and their IDs. JSON output includes each group’s fold state. |
| `worktree create [BRANCH] [--backend BACKEND] [--base REF] [--cwd DIR] [--agent NAME [--prompt TEXT]] [--yes]`, `worktree open`, `worktree delete` | Open the caller's new-worktree, existing-checkout, or deletion dialog; the user confirms in the app. `create` works from any workspace, Herdr 1's included; `open` and `delete` from a Herdr 2 workspace. Pass `--backend herdr`, `herdr-core`, `tmux`, or `t3code` to preselect the backend (without it, the dialog offers the backend the last worktree created from it used, when the host can run it), and `--base` with a local branch or `HEAD` to preselect the commit the new branch starts from; a branch the repository lacks leaves `HEAD` chosen and says so in the dialog. `create` acts on the repository of the caller's workspace, not of the current directory; `--cwd DIR` branches the repository of `DIR` instead, through a workspace open in it on the caller's host (the deepest one holding `DIR`, else its repository's main checkout), and refuses when none is open there. With `--yes`, `create` creates the worktree at once instead, without the dialog, on any backend: Herdr 1's daemon makes a Herdr 1 worktree in the background, and Git the others. It waits until the new checkout's workspace exists, behind the caller's, and prints its host, workspace, path, and branch, or exits 1 with the refusal. Without `BRANCH` it generates one, as the dialog proposes, without `--backend` it uses the backend the dialog would offer, and without `--base` it starts where the dialog would. With `--yes`, `--base` is read in the repository as Git reads it: a local branch first, so a tag of the same name cannot shadow it, else a remote branch such as `origin/main`, a tag, or a commit, which the new branch starts from without tracking it; a name that is none of these exits 1 naming the repository, the local branch it probably meant, and `--cwd`; a setup script not yet trusted still asks. `--yes` works from a terminal on this computer and, through the managed shim, from a Herdr 2 terminal on an SSH host, which waits up to 120 seconds for the answer (600 with `--agent`). Host identity follows the caller, including SSH, cloud and WSL devices |
| `worktree create --agent codex --prompt "Fix the failing tests" --yes` | Start a chat in the new herdr-core worktree. The optional prompt requires an enabled chat agent and accepts up to 16 KiB. With `--yes`, Sheprd keeps focus on your current workspace and waits up to five minutes for worktree setup, including any trust decision. The agent starts after setup succeeds or you skip it. The command waits up to ten minutes overall for the agent to start and accept the message. Without `--yes`, review the agent and prompt in the dialog. If startup fails after creation, the checkout remains available. |
| `feedback [--wait S]` | Notes the user sent your pane from pages, reviews, or terminals |
| `checkpoint [list]` | Checkpoints of the current directory's checkout, newest first (no app needed) |
| `checkpoint create [LABEL]` | Take one now (no app needed) |
| `checkpoint diff A [B]` | What changed between two, or since one (no app needed) |
| `checkpoint restore [ID]` | Open the checkpoints dialog; you confirm there |
| `scripts [list]` | The repository's `.herdr/worktree.toml` scripts (no app needed) |
| `scripts setup\|run` | Run one in a new tab; an unseen script still asks first. Setup first copies the ignored files `.worktreeinclude` names from the main checkout. Archive removes the worktree, so it stays behind the app's delete dialog |
| `teleport --to HOST` | Open the teleport dialog for your linked worktree, reviewing HOST; you confirm there |
| `fan-out PROMPT [--agent KIND[:N]]...` | Open the fan-out dialog prefilled; you start it there |
| `chat [status]` | The `sheprd-acp` chat panes of the window's host, this machine or an SSH host: agent, status, model, context window use, and whether the chat view or the terminal shows |
| `chat convert [--pane ID]` | Move the terminal agent in your pane (or ID, else the focused one) into a `sheprd-acp` chat in the same pane, keeping its conversation. From a Herdr 2 or tmux pane, your pane is your terminal (`HC_TERMINAL_ID`, or `SHEPRD_TERMINAL_ID` in tmux), whose id in `chat` is `core:` and the terminal's (see [Moving a terminal agent into a chat](rich-chat.md#moving-a-terminal-agent-into-a-chat)). In tmux only Claude moves, and whether it is idle is read after the move starts, so a refusal shows in the window rather than as an exit code. Returns once the move has started; `chat` shows the chat when it attaches. Exits 6 while the agent works, 5 when the pane has no terminal agent, and 8 for an agent or pane that cannot move. `config set chat.auto_convert true` moves every new agent this way ([Opening new agents as chats](rich-chat.md#opening-new-agents-as-chats)) |
| `chat resume [--pane ID] [--cwd PATH \| --all] [SESSION]` | The earlier Claude and Codex sessions on this computer a chat can continue, newest first, read from the traces index: those of the project (its Git repository and every worktree) of `--cwd`, else of the pane `--pane` names, else of the current folder; `--all` lists every project's. Each line shows the session id, agent, branch, message count, age, title, and the chat already running it (`open_in` in `--json`). With SESSION, continue that session in a background chat tab in its own folder, in the workspace of the pane (or your own); a session a chat in any window already runs, or one a chat was just started for, is never started twice: the answer names that chat, or exits 6 while it starts. A chat's composer offers the same as `/resume` (see [Resuming an earlier session](rich-chat.md#resuming-an-earlier-session)). Exits 4 when none are listed, 5 for a session not found, and 8 when the window cannot start a chat on this computer |
| `chat commands [--pane ID]` | List the agent's slash commands, including advertised `skill:` entries, for the caller's chat or the focused chat. `--json` includes names, descriptions, hints and `complete` (false if the reply was truncated). Exits 4 for an empty list and 5 for no chat. |
| `chat suggestions [--pane ID]` | List up to 100 distinct prompt suggestions from the loaded chat, newest replies first, as in [`/suggestions`](rich-chat.md#suggested-next-message). Defaults to the caller's pane, then the focused chat. `--json` returns `pane_id` and `suggestions` with each `label`, optional `shortcut` id and `sent` flag for an exact match to the next prompt. Exits 4 for no suggestions and 5 for no available chat. Requires control protocol 36. |
| `chat shortcuts` | Your text shortcuts, the prompts every chat's composer offers (type `/`, or click **+**), with pinned shortcuts first and the rest ordered by `most_used` (default) or `manual`: each label and its text. `--json` adds each one's `id`, `title`, `uses`, and `pinned`, the list's `sort` and `updated_ms`, and `complete`, false when the list holds more text than one answer carries. The list is the same on this computer, every connected SSH host with `sheprd-remote-control`, and the phones paired with them; Settings > Text Shortcuts edits it. The phones' issue worktree prompt template, kept in the same list, is left out. Exits 4 when there are none |
| `chat inbox [settle\|snooze --until-ms UNIX_MS\|wake\|reopen\|undo\|cancel] [--pane ID]` | Inspect or organize a live [mobile inbox](mobile-inbox.md) chat through the running app. With no action, print its state. Snooze takes an absolute Unix millisecond deadline within 366 days. Cancel withdraws a pending one-time resume. The CLI cannot schedule one. |
| `chat favorite [on\|off\|toggle] [--pane ID]` | Star or unstar the agent in your pane (or ID, else the focused one; default: toggle). Favorites are listed first in the agents panel and on paired phones whatever the sort. Each host's `sheprd-remote-control` keeps its own agents' favorites, so every desktop and phone reaching it shows the same stars. From a Herdr 2 pane, your pane is your terminal, `core:` and its id. Exits 5 when the pane runs no agent the window can star |
| `chat unread [on\|off\|toggle] [--pane ID]` | Mark the agent in your pane (or ID, else the focused one) unread (`on`) or read (`off`) (default: toggle). An agent is unread while it has a reply no one read on any device: the agents panel shows a dot, paired phones a dot and a bold row, and its next reply marks it again. Each host's `sheprd-remote-control` keeps what was read of its own agents. Exits 5 when the pane runs no agent the window can mark |
| `chat pr [list]` | Run as the agent of a `sheprd-acp` chat: the pull requests that chat's side rail lists, oldest first, each with its repository, address, and what was done to it (`created`, `pushed`, `edited`, `commented`, `reviewed`, `ready`, `merged`, `closed`, `reopened`, or `viewed` for one it only read). Reaches the chat named by `SHEPRD_CHAT_ENDPOINT`, which the chat sets on its agent, over the chat's own socket; Sheprd need not run. Exits 4 when there are none, 2 outside a chat, and 3 when the chat cannot be reached (see [Pull requests in a chat's rail](#pull-requests-in-a-chats-rail)) |
| `chat pr add URL` | List a pull request (`https://github.com/OWNER/REPO/pull/N`) in your chat's rail, for one you changed without `gh`. Exits 2 for an address that is not a GitHub pull request |
| `chat rail [list] [TARGET]` | List the panels that were added to a chat's right sidebar. `TARGET` is `--pane ID`, `--cwd PATH`, or `--worktree`, else your own chat (see [Panels in a chat's right sidebar](#panels-in-a-chats-right-sidebar)). Exits 4 when there are none |
| `chat rail add ID --title TEXT [PARTS] [TARGET]` | Add a panel built from flags, such as `--progress 3/5` and `--button "Fix=send:Fix the build"`, or replace the one with that ID. Exits 2 for a panel that is not valid, and 5 when no running chat is in the pane |
| `chat rail add JSON\|-\|@FILE [TARGET]` | The same from panel JSON, given as text, on standard input (`-`), or in a file. `upsert` and `set` are other names for `add` |
| `chat rail remove ID [TARGET]` | Remove a panel |
| `chat rail run [--name NAME] [--id ID] [--title TITLE] [--worktree] -- COMMAND...` | Run a test command and show it live in a right-sidebar panel (`tests` unless `--id` names another): a row per `NAME` (the command itself by default) with a progress bar while it runs, then green or red, and a row for each test that failed. Runs naming the same panel share it, side by side or in turn. Counts come from cargo test, cargo-nextest, pytest, swift test, `go test -v`, Gradle, Jest, and Vitest; any other command shows as running, then passed or failed by its exit status. Output passes through unchanged (to standard error with `--json`), and it exits with the command's own status, or 127 when the command cannot start, even when the panel cannot be shown. Stopping it (Ctrl+C, SIGTERM) stops the command and the processes it started. The command gets no terminal input. `--worktree` shares the panel with every chat tab of the worktree and works outside a chat |
| `chat voice [on\|off\|toggle] [--pane ID]` | Open voice mode over the chat in your pane (or ID, else the focused one), or end it (default: toggle): it listens on the microphone, sends what the person says as a spoken prompt once they pause, and reads the answer aloud (see [Voice mode](rich-chat.md#voice-mode)). Needs a transcription provider in Settings > Voice; without one, voice mode opens and asks for it. Exits 5 when the pane shows no chat that takes prompts |
| `chat show\|hide\|toggle [--pane ID]` | Show the native chat view over your pane (or ID, else the focused one), or its terminal |
| `chat switch [AGENT] [--model MODEL] [--pane ID]` | Inspect the current ACP agent/provider, current model, available ACP agents, and selectable models for your chat (or `--pane ID`, else the focused chat) when both `AGENT` and `--model` are omitted, or switch its ACP agent/provider (`antigravity`, `claude`, `codex`, `copilot`, `gemini`, `kimi`, `muse`, `opencode`, `pi`) and/or `--model MODEL` (matched by id or display name). When run inside a `sheprd-acp` chat without `--pane` or `--window`, reaches that chat directly over `SHEPRD_CHAT_ENDPOINT` so it works with or without Sheprd running (including on SSH hosts). Switching to another agent while a turn is running schedules the switch for when that turn finishes, preserving the conversation handoff; switching models on the current agent applies immediately. Exits 5 when the pane has no chat, 8 when the chat cannot switch or the agent is not installed, and 1 for an unknown model |
| `chat new [AGENT] --new-space NAME [--prompt TEXT \| --prompt-file PATH]` | Create a background space on the caller’s host in its workspace folder, with the ACP chat as its only tab. Uses the caller’s Herdr 2 or tmux backend. Otherwise uses tmux when configured and Herdr 2 by default. Inherits the agent and settings as below. Waits for the tab to open and returns the same fields as `space create`, including the chat’s `pane`. Cannot be combined with `--pane`. Requires control protocol 35. |
| `chat new [AGENT] [--pane ID] [--prompt TEXT \| --prompt-file PATH]` | Open a background tab running a `sheprd-acp` chat with a built-in agent (`antigravity`, `claude`, `codex`, `copilot`, `gemini`, `kimi`, `muse`, `opencode`, `pi`) in the workspace and folder of your pane (or ID). `--prompt` or `--prompt-file` (`-` reads standard input) groups the delegated task on the calling turn’s iOS Live Activity and starts it with a brief, at most 96 KB, sent as its first prompt and shown as the calling agent's rather than the person's (see [Starting a chat with a brief](rich-chat.md#starting-a-chat-with-a-brief)); exits 2 for an empty, binary, or longer brief. A chat on an SSH, cloud, or WSL host (Herdr 1, Herdr 2, or tmux) reads a private copy of the brief made there first; exits 8 when that host's `sheprd-acp` predates briefs or the copy cannot be made. Run by a chat's agent, it starts a chat like that one: AGENT left out is the chat's own agent, and the chat's own agent, named or not, starts with the chat's model, thinking level, permission mode, and auto-accepting (see [Starting a chat like this one](rich-chat.md#starting-a-chat-like-this-one)); AGENT may be left out only there. While its agent is idle, a chat on this machine can switch to another installed agent from its composer, which hands the new agent the conversation. On an SSH host the tab runs that host's `sheprd-acp` (see [Chats on SSH hosts](#chats-on-ssh-hosts)). A Herdr 2 caller gets a background tab in its workspace and folder (see [Chats in Herdr 2 panes](rich-chat.md#chats-in-herdr-2-panes)). Exits 8 when `sheprd-acp` is missing here, the host cannot be reached, or the agent is not installed on it (`sheprd-acp agents` lists those that are) |

The mobile [chat continuation](rich-chat.md#fork-from-this-response-on-a-phone)
API uses `POST /api/v2/continuations` with paired authentication. Send
`action: history` with a workspace, `session` with that workspace and a listed
id, `links` with a pane, or `response` with pane, session, through (the turn
summary entry id) and ended (its Unix time in milliseconds). A session or
response preview returns a device-bound ticket. Pass it to `open` with
an installed agent and mode `context`, `status` (last reply),
`provider` (Codex only when the preview offers `native`), or `resume`
(original session only). Poll `status` with the same ticket. Repeating
`open` on the same ticket never launches another pane. Previews expire
after ten minutes or on restart and may be evicted under pressure.
The host passes `sheprd-acp --continuation ID AGENT` a private one-use
launch identifier. The quoted conversation never appears in shell arguments.

On Linux, set `SHEPRD_CHAT_HIBERNATE_MINUTES` for `sheprd-acp` to change when eligible native Claude and Codex agents sleep (30 minutes by default, `0` to disable). See [Idle chat memory](rich-chat.md#idle-chat-memory).

### Hosts

A focus asked for on a connected host the window is not showing, such as
`herdr --machine Homelab agent focus NAME`, switches the window to that host
when it moves the host to another tab. The daemon reports nothing when the
target is already its focused tab, or when the focus only moves between panes
of one tab, so a script that must end up on the host runs `sheprd host select`
as well. A focus waits until you stop typing or composing, so keys meant for
one host do not reach another, and choosing a host yourself in the meantime
cancels it. It leaves the host restored at the next launch as it was.
It does not take the window while a dialog is open, or from another window
already showing the host. A tab or workspace opening on a background host does
not take it either.

| Command | What it does |
| --- | --- |
| `host [list]`, `host select ID` | The window's hosts, with their tags and, for an SSH or cloud host whose own Sheprd offers a newer release, that release (`update` in `--json`); show another one |
| `host mute\|unmute [HOST]` | Silence a host's notifications as a whole, or let them through again, by ID or label; absent, your host. Works while it is offline |
| `host pause\|resume HOST \| --tag TAG \| --all` | Pause a saved SSH or cloud host by ID or label, as its menu header's power switch does, every saved host carrying `TAG`, as a sidebar tag section's pause button does, or with `--all` every saved remote host while leaving Local connected, as the sidebar heading's **Pause all but local** button and Local's context menu do: each stays listed, greyed, but Sheprd disconnects from it until it is resumed; its own Herdr and terminals keep running. `host list` shows it as `disabled`. Exits 5 when no host carries `TAG`, or 8 for this computer, a WSL distribution, a tag with no pausable hosts, or `--all` when no remote host can be paused |
| `host tag ID [TAG...]` | Replace the tags that group a host in the sidebar and on paired phones; with no tags, clear them. Each computer's daemon keeps its own tags, so a host away gets the edit once it is back |
| `host setup` | Open the app's window that sets up every other host like this computer: herdr-core, `sheprd-acp`, the coding agents installed here, and the repositories the window shows here (see [Setting up every host](#setting-up-every-host)). Nothing installs until the user confirms there. Prints the hosts it reads; brings up the window already open instead of another |
| `host update [HOST \| --all]` | Ask in the app to update the Sheprd app running on an SSH or cloud host, by ID or label (default: your workspace's host), as its header's Update pill does, or with `--all` across every connected host running Sheprd and this computer; the user confirms once there (see [Updating Sheprd on other machines](#updating-sheprd-on-other-machines)). Exits 4 with the reason when nothing can update, 5 when no connected host has that name, 6 while a dialog is open, 8 for this computer without `--all`, which `update` covers |
| `pr [status]\|checks\|comments\|open` | Your branch's pull request, on the window's selected host. `comments` needs your workspace focused. `status` also says where it sits in a GitHub stack and what merging there would do (`stack` in `--json`: its layers bottom first with a status word each, a `verdict` of `merged`, `ready`, `blocked`, or `unread` when a layer below it was not read, and for `blocked` the lowest layer read in the way and why), and its place in the merge queue (`queue`: `position`, `state`, `eta_seconds`); both are `null` when it is in none |
| `pr create` | Open the Git popup on Create pull request for your focused local checkout. A core terminal must itself be the focused pane, not just share its workspace. The user confirms with F6 then Enter or a click. Changing checkouts cancels the action. Only then does the existing native action push the branch and create the pull request using Sheprd's GitHub sign-in, with the latest commit's subject as its title. No `gh` login or exported token is needed. The command returns when the popup opens, not when a pull request is created; follow with `pr status` after confirmation. Exits 1 when signed out, not focused, already open, or still checking the checkout, 6 while another menu, dialog, or Git operation is open, 8 for unsupported remote/non-Git checkouts |
| `pr merge` | Open the Git popup's merge dialog for your branch's pull request, which must be your focused workspace's. On a GitHub stack it lands the open pull requests below it too, bottom first, through GitHub's asynchronous merge API. The user picks the method and confirms with F6 then Enter or a click. Escape cancels. Exits 1 with the reason when it is not open, a draft, already queued, or its stack is blocked (`The stack cannot merge yet: #1362 is checks failed`), 6 while a menu or dialog is open |
| `pr queue add\|remove` | Open the confirmation that adds your branch's pull request (with the open layers of its stack below it) to its base branch's merge queue, or takes it out; the user confirms there. Exits 1 when the branch has no merge queue, or the pull request is already in it or not in it |
| `pr quota` | Last reported GraphQL points used, limit, and remaining, plus rate-limit retry delays for the window's GitHub accounts. `--json` returns records merged by login: known observations are preferred, then the latest reset window and greatest usage within it; retry delays retain the longest pause. Usage is never summed across credentials. Unavailable quotas are `null`. No network request is made. |
| `pr review [URL] [--service ID] [--branch BRANCH]` | Queue an asynchronous review (`trigger_code_review`) for `URL` (a GitHub pull request or GitLab merge request URL; Sheprd need not run) or for your workspace branch's active pull request, on review service `ID` or on every enabled one that is signed in and offers reviews (Settings → Providers → Review services). `--branch` overrides the repository default branch (defaults to the PR base branch or `main`). Prints each service's answer; exits 1 when every one failed |
| `pr greptile [URL] [--branch BRANCH]` | `pr review --service greptile`, its name from before review services |
| `ports [list]` | Ports your workspace listens on, and forwards |
| `ports forward\|unforward PORT` | Forward a port of the SSH host to this machine |
| `ports open PORT` | `localhost:PORT` in a tab, forwarded first when remote |
| `ports all` | Every TCP port this computer's user listens on, as the Ports section lists them, whoever started it: bind address, a clear name (a macOS app's name, or what an interpreter runs, such as `vite` or `manage.py runserver`), process, pid, command line, project and working directory, CPU and resident memory, uptime, whether it is paused or a system listener, and the Herdr workspace that started it. Keeps the section's scan running for a minute and waits up to 20 seconds for its first listing. macOS and Linux only (exit 8 elsewhere); exits 4 when nothing listens |
| `ports stop\|pause PORT` | Ask in the app to stop (SIGTERM, then SIGKILL a few seconds later) or pause (SIGSTOP) the processes listening on `PORT` of this computer. Nothing is signalled until the user confirms there; exits 5 when nothing of yours listens on it, 6 while a dialog is open |
| `ports resume PORT` | Resume (SIGCONT) the paused processes listening on `PORT` of this computer; exits 5 when none is paused |
| `usage`, `system` | Plan usage and load of the selected host: CPU, memory, disk, uptime, and its GPU and video memory when it has one and `show_gpu_load` or `show_sidebar_gpu_load` is on |
| `capacity [--range 24h\|7d\|30d\|90d]` | Each device's CPU and memory over the range (default `30d`) from the capacity history Sheprd records while it runs, as the Usage section's Machines page shows it: one step every 30 minutes, 4 hours, a day, or 2 days, each its busiest half hour (`null` where nothing was recorded), the range's busy peak, and a verdict (`collecting`, `headroom`, `tight`, `upgrade`) with its reason. Exits 4 when no device has a host to sample |
| `usage pick` | The agent the tab strip's Agent button would start a chat with now: the one last started or picked, unless its plan is spent or close to its limit and another installed agent's is not, with the reason when it would start another. Lists each installed agent's room (`ample`, `unknown`, `tight`, `spent`) with its use, reset, and when it runs out at its pace, as the status bar last read them; reads nothing itself. Exits 4 when no agent can start (see [Choosing the agent](rich-chat.md#choosing-the-agent)) |
| `security` | Private vulnerability reports in triage (titles and metadata only, never their descriptions) and open Dependabot alerts of the github.com repositories the window's workspaces hold, most severe first, as the Security section last read them. Exits 4 when there are none |
| `security open REPOSITORY ALERT\|GHSA` | Show alert `ALERT` (its number) or private report `GHSA` (its GHSA ID) of `REPOSITORY` (`owner/name`) in the Security section, beside its list: the fix, the advisory, and the dependency for an alert; the report, its advisory draft, and its conversation for a report. Only items the section lists open; nothing on GitHub changes |
| `automation approve FILE [--host ID]` | Open the approval of the automation script `FILE` in the app: its plan, caps, and content hash, for the user to approve or cancel. The command approves nothing. `FILE` is the script's path on the host as `sheprd-automate status` lists it, resolved here when it exists; `--host` names the host by ID or label (default: your workspace's host). Exits 5 when the host does not list the script, 6 while a dialog is open or the host was not read yet |
| `automation run FILE\|NAME [--trigger T] [--host ID] [--selection \| --space ... \| --pane ... \| --pr ... \| --issue ... \| --repo ... \| --file ...]` | Start an already-approved automation script on its host (by script path or unique script name). Never approves a script. `--selection` passes the window's active selection (multi-selected spaces, open Orchestrator PR/issue, focused chat, or focused space); explicit input flags are repeatable within one kind |
| `cloud [list]` | Saved cloud machines (no app needed) |
| `cloud add` | Open the settings that add one |
| `cloud images [list]` | Sandbox images built from projects' recipes (no app needed) |
| `cloud images build [PROVIDER]` | Build the current repository's sandbox images ahead of a dispatch |
| `cloud setup ID` | Run the `[cloud]` setup script on a saved machine again, in a new tab once the window shows it. `ID` is the machine ID from `cloud list`, its host ID, or its label |
| `cloud create PROVIDER [--count N] [--template T] [--preset P] [--sandbox] [--no-install] [--no-setup]` | Ask in the window to create up to 16 machines; the user confirms there, once for all of them. Prints the batch to follow (below) |
| `cloud exec ID [--timeout S] [--cwd DIR] -- COMMAND...` | Run a command on a saved machine through the app's connection to it, and print its output (below) |
| `cloud destroy ID... \| --batch BATCH` | Ask in the window to delete saved machines at their providers and forget them; the user confirms there, once for all of them. Prints the batch to follow (below) |
| `cloud wait BATCH [--timeout S]` | Each machine of a batch once all are settled, or after S seconds (default 60, at most 600) |
| `cloud batches` | The batches the app keeps, newest last; the oldest are left out when they would not fit in one answer |
| `processes [--pane ID \| --terminal ID]` | The processes under a Herdr pane or a herdr-core terminal, with CPU and memory; by default the caller's own (`HC_TERMINAL_ID`, else `HERDR_PANE_ID`). No app needed |
| `search symbol\|file QUERY` | Go to Symbol or Go to File over the current checkout (no app needed) |

### Settings and services

| Command | What it does |
| --- | --- |
| `config [path]` | The settings files (no app needed) |
| `config list` | List settings by dotted key with descriptions, current file values, and sources (no app needed) |
| `config search QUERY...` | Match every word in the key or description, ignoring case. An empty search result returns exit code 4 and `[]` under `--json` |
| `config get\|set\|unset KEY [VALUE]` | Read or change `config-gpui.local.toml`, keeping its comments. Sheprd rejects unknown keys and invalid values without writing to disk. Most changes apply at once (no app needed) |
| `config set use_xwayland true` | Enable embedded browser tabs on a Linux Wayland desktop with XWayland. Quit and reopen Sheprd to run all its windows through XWayland. Other apps on the same X11 display may see window contents and record keystrokes, including terminal passwords. Set it to `false` and restart to return to native Wayland |
| `config set scrollbar_width 8` | Set the resting width of vertical scrollbars in logical pixels (integer from 2 to 12). Use `config unset scrollbar_width` to restore the default of 6 |
| `config set scrollbar_grab_width 24` | Set the hover and drag area for vertical scrollbars in chat, orchestrator, review and Settings (8–48 logical pixels, at least the expanded thumb plus 2). Use `config unset scrollbar_grab_width` to restore the default of 16 |
| `config set sidebar.show_agent_tab_names true` | Show tab names beside agents in Spaces when `agents_placement` is `nested` |
| `config check` | Report invalid settings, exit 1 if any |
| `config get\|set\|unset link_handlers [ARRAY]` | Read or configure explicit [Herdr 2 link-handler adapters](link-handlers.md); execution still requires a terminal link click |
| `config get\|set\|unset link_plugins [ARRAY]` | Opt in to installed plugin directories on exact hosts; read only link actions with manifest platform filtering, never startup/build/event hooks |
| `config reload` | Reread Herdr's config and this app's |
| `theme [list]`, `theme set NAME` | The app theme. A device's terminal theme is `config set devices.ID.theme NAME`, with the ID from `host list` minus its `ssh:` prefix |
| `font [list]`, `font set NAME`, `font reset` | |
| `language [status]`, `language list`, `language set system\|TAG` | The language set and the locale Sheprd shows, the languages available for direct selection plus pseudo-locales, or save the `language` setting (a BCP 47 tag; `en-XA` and `en-XB` are pseudo-locales). `system` also uses Simplified Chinese when it matches the OS's preferred languages. Only `status` asks the app, and without it reports what it would show |
| `keybinds [list]`, `keybinds check` | Shortcuts; custom Herdr commands this client cannot reach |
| `caffeine [status]`, `caffeine on\|off\|toggle [--for 30m]` | Keep the machine awake |
| `sound [list]`, `sound play [done\|request]`, `bell` | Preview the selected theme at `sound.volume` percent, even while muted. The terminal bell is separate |
| `ui settings sound`, `config set sound.enabled false`, `config set sound.theme orc`, `config set sound.volume 30` | Open Sound settings, mute automatic notifications and chat cues, choose `classic`, `orc`, `duck` or `arcade`, or set volume (0–100) |
| `update [status]`, `update check` | Never downloads or installs. `--json` adds the running app's `current` version |
| `update install [--confirmed]` | Open the App Updates window for the user to approve installation. Returns busy (exit 6) if App Updates is already open or opening. `--confirmed` is how another Sheprd that reaches this machine over SSH hands over an update its user approved there: the app downloads, verifies, installs, and restarts as for a paired phone. It is refused from this app's own panes and terminals |
| `integrations [list]` | What Herdr offers the selected host |
| `integrations install-skill` | Install the agent skill (no app needed) |
| `logs [--lines N] [--path]` | The app's log (no app needed) |
| `diagnostics bundle PATH` | A redacted report for a bug, with the newest crash reports (no app needed) |

Find a setting by what it does, then use its dotted key with `config get` or
`config set`. Search looks only at keys and descriptions, so a query never
matches a private value.

```sh
sheprd config search terminal font
sheprd config search "reading width" --json
sheprd config list --json
```

`list` and `search` read the same files as `get`. Each JSON array entry has
a `key`, `description`, typed `value`, `source` (`local`, `default`, or `unset`),
and `redacted` flag. An unset key has no value in either file and may use a
built-in or platform default. Commented examples supply documentation only.
Credential fields, the VS Code server URL and chat environment variables are
masked. Unset and masked values appear as JSON `null`. Other settings can still
contain private text, so review the output before sharing it.

Boat's sandbox lifetime uses the existing config commands:

```sh
sheprd config set boat.auto_stop never
sheprd config set boat.auto_stop '"7200"'  # seconds, stored as a string
sheprd config get boat.auto_stop --json
sheprd cloud add                         # open Cloud devices, then choose Boat
```

`never` is the default: billing continues until the sandbox is stopped in Boat.
Numeric deadlines are fixed, even during active SSH work; trials require at
most 7200 seconds. The setting applies on create and resume. In Boat settings,
**Finish setup** extends a running sandbox from now or disables its deadline.

**Recover creation** retries a persisted creation request with its original
options and key; forgetting an unresolved request requires confirmation there.

What a new cloud machine installs and runs when it first connects is set the
same way, and `cloud setup` runs it again on one already saved:

```sh
sheprd config set cloud.agents '["claude", "opencode"]'
sheprd config set cloud.setup '"git config --global pull.rebase true"'
sheprd config set cloud.coder.agents '[]'   # nothing extra on Coder
sheprd cloud setup herdr-tidy-lark-aa
```

An agent that needs machines of its own asks for them with `cloud create`,
then follows the batch with `cloud wait` until each is ready:

```sh
sheprd cloud create coder --count 10 --template dev --json
sheprd cloud wait 3 --timeout 600 --json   # again while it exits 4
```

The window asks once, saying how many machines of which provider, how they
are made, and that the provider bills each until it is destroyed. Once
confirmed, each machine is made on its own, saved as a device, given Herdr
when it lacks it (unless `--no-install`), and has the `[cloud]` setup script
run on it in a login shell from its home directory, without a terminal
(unless `--no-setup`). Only then is it `ready`; `cloud wait` shows each
machine's step meanwhile, and its device ID once saved. A failed setup script
fails the machine with the end of its output, but the machine stays saved;
destroy it like any other. Coder takes `--template` and `--preset` by name
(without them, the deployment's only template and its default preset);
Azure makes a Container Apps sandbox with `--sandbox`. Boat and Railway make
their machines one at a time. Providers are named by key or name: azure,
boat, boxd, coder, container, daytona, opensandbox, railway, sprites. The device
list keeps at most 64 cloud devices, counting those being made.

`cloud exec` runs one command on a saved cloud machine, named as for
`cloud setup`, through the same authenticated command the app connects with
(`coder ssh`, a provider's SSH gateway, and so on), so the agent needs no
credentials of its own. Everything after `--` is the command, word for word;
it gets no input. `--cwd` runs it in a directory, `~/` being the machine's
home. `--timeout` (default 120 seconds, at most 600) counts everything,
including waiting for a stopped machine to start; past it the command is
stopped. Its stdout comes back on stdout and its stderr on stderr, each cut
to its last 64 or 32 KiB and with terminal controls removed; `--json` gives
`{"device", "status", "stdout", "stderr", "truncated"}`. It exits 0 when the
command exited 0, and 1 otherwise. It asks nothing: like the agent's own
shell, it acts on the user's machine at once. Git pushes from a machine need
credentials there, such as Coder's external auth or a `gh auth login` in the
`[cloud]` setup script.

```sh
sheprd cloud exec herdr-tidy-lark-aa --cwd ~/code -- git clone https://github.com/me/app
sheprd cloud exec herdr-tidy-lark-aa --cwd ~/code/app -- sh -c 'git switch -c fix && make test'
```

An agent that worked on cloud machines removes them with `cloud destroy`,
naming each by its machine ID, host ID, or label (a label two machines share
is refused), or with `--batch` every machine a batch named. The window asks
once, listing each machine and what happens to it: Azure, Boat, boxd, Coder,
Container, Daytona, OpenSandbox, and Sprites delete the machine with what
goes with it and then forget it here;
Railway VMs cannot be deleted from this app, so they are only forgotten and
expire on their own. A dialog already open refuses the request (exit 6).

```sh
sheprd cloud destroy coder:5d1c… herdr-tidy-lark-aa --json
sheprd cloud wait 3 --timeout 600 --json
```

`cloud wait` exits 0 once every machine went as asked, 1 once the batch
settled otherwise (a machine failed, with why, or the user said no), and 4
while it is still waiting for the user or running. A batch keeps going if the
command or the window that asked goes away; the app keeps the last 32.

Focus-on-hover between split terminal panes is on by default. Disable it with
`sheprd config set focus_follows_mouse false`.
The change applies live; `config get focus_follows_mouse` reads it back.

An unnamed tab shows its number. To show its agent's terminal title instead,
run `sheprd config set tab_labels.agent_title true`.

### Working inside a Linux VM

On a Linux KVM host, `sheprd machine new dev --os linux` creates an Ubuntu
VM. Open it with `sheprd machine open dev`. The first boot resizes the disk
and reboots. The guide on the right explains the text console and waits
for Sheprd Agent to confirm the desktop is ready. Closing it leaves setup
running. Reopen it with `sheprd machine setup dev` or **Set up for agents**
in Virtual Machines settings. Once the desktop has reported ready, the
guide stays closed on future starts.

Leave the VM running with internet access for a few minutes while
it installs Sway, XWayland, GNOME Web and the guest tools. The browser opens
automatically. Click **Web** or **Terminal** in the top panel to launch
either app, or press **Super+B** or **Super+Enter** inside the VM.

Sheprd Agent starts with the Wayland session. Check for `desktop_ready` in
`sheprd machine agent dev --json`. To open a page without waiting for the
browser to exit, then inspect it once loaded, run

```sh
sheprd machine exec dev -- systemd-run --user --collect epiphany-browser https://example.com/
sheprd machine screenshot dev /tmp/dev.png
```

Use `machine click`, `machine type` and `machine key` on the guest screen.
The KVM tab maps the pointer to the visible guest image and uses the
desktop’s own cursor. New KVM guests use Pixman to render Sway. If an
older VM leaves stale blocks when windows move, add
`export WLR_RENDERER=pixman` before `exec sway` in the guest’s
`~/.bash_profile`. Save your work and restart the guest to apply it.

If an older VM stops at a shell after reboot, check
`sudo systemctl status sheprd-provision` inside the VM. If the installer
was skipped or failed, run `sudo systemctl restart sheprd-provision`.
On success it replaces the console login with the graphical session.

### Working inside a virtual Mac

`machine list --json` includes `capacity: {"in_use": 2, "limit": 2, "available": 0, "others": 0}`
when all VM slots are occupied. Starting and saving VMs, and a live macOS installer, count until they
stop. macOS allows two VMs whoever runs them, so `in_use` also counts the VMs of other
programs, such as Tart's CI runners, and `others` says how many of those there are. Reservations and
running slots are separate: an unreserved running VM can be claimed and reused
while slots are full, but an unreserved stopped VM cannot start. `machine open`,
`setup`, and `claim` return busy (exit 6) with “No VM slots available: 2 of 2 in
use” when a new slot is needed. `claim --wait` retries capacity as well as ownership.
An existing reservation can be renewed even when VM slots are full. This keeps
ownership during preparation; starting the VM still requires a free slot.

Releasing a reservation does not stop its VM or free a running slot.

Reserve a shared VM with `machine claim NAME` before opening or using it,
and release it with `machine release NAME` after stopping your guest jobs.
Claims are shared across windows, expire after 15 idle minutes, and clear
when Sheprd quits. Guest commands renew the holder's claim and refuse other
panes while it is held. These coordinate this app's callers, not external
SSH/VM tools. After expiry or restart, reserve again. `machine list --json`
includes an optional `reservation` string identifying the owner. When both
VMs are busy, tell the user you are waiting, try `machine claim NAME --wait 60`,
and report when acquired. This does not boot the machine or promise guest
readiness. No FIFO queue is promised.


### Remote host & Android displays (`display`)

Stream or capture a remote host's desktop display (`host` or `host:ID`) or an
ADB-connected Android device (`android:SERIAL`) on a connected remote host or
this computer (locally, only Android devices are listed):

```sh
sheprd display list [--host HOST] [--json]
sheprd display open android:emulator-5554 [--pane ID] [--host HOST]
sheprd display record start [--pane ID] [--machine]
sheprd display record stop [--pane ID] [--machine]
sheprd display record status [--pane ID] [--machine] --json
sheprd display record start|stop|status --tab ID
sheprd display close [--pane ID]
sheprd display screenshot android:emulator-5554 /tmp/android.jpg [--host HOST] [--width 1280]
```

To attach a running virtual device to the calling chat for [mobile viewing and managed input](mobile-devices.md), use the local desktop command below. Specify `--pane ID` when the caller has no pane. No command here launches or shuts down a device.

```sh
sheprd display device ios:UDID [--pane ID] [--json]
sheprd display device android:emulator-5554 [--pane ID] [--json]
sheprd display device TARGET --status [--pane ID] [--json]
sheprd display device TARGET --input '{"kind":"tap","x":4000,"y":3000}' [--pane ID]
sheprd display device TARGET --detach [--pane ID]
```

Attach and status return `id`, `managed` and `phone_controlled`. Input requires an isolated managed target with no pending or active phone claim. Tap and swipe use coordinates from 0 through 9999. Swipe adds `end_x` and `end_y`. Rotate needs only `kind`. Insert takes `text`. Never put secrets on a command line. Wait for handback after a busy response. Detach removes the attachment and ends viewing.

The existing display commands work separately.

- `list` probes the host via `sheprd-acp display list --json` over the shared
  host connection (`SshLane::Quick` on SSH) and exits `4` when no displays are
  found.
- `open` opens the inline live `SHFM`/`SHCF` preview panel in the named or
  focused chat pane; `close` closes it and immediately stops capture.
- `record` controls the display already streaming in the named chat, the
  caller's pane, or the focused chat, in that order. Add `--machine` for the
  chat's VM viewer. Use `--tab ID` alone for a visible Linux KVM or borrowed
  VM tab from `sheprd tab list`. Wait for the viewer's first frame before
  starting. The command never opens a viewer or selects a different device.
- `stop` returns `saving` immediately. Poll `status --json` with the same
  target until `status.state` is `saved` (read `status.path`) or `failed`
  (read `status.message`). The other states are `idle` and `recording`
  (with `status.seconds`). The viewer owns the last result. Keep it visible
  while recording. You can still stop or query a hidden VM tab in the same
  workspace until you close the tab. See [recording a live screen](../crates/sheprd-gpui/README.md#recording-a-live-screen)
  for file locations, automatic stops and format limits.
- `screenshot` captures one scaled JPEG frame and writes it to `PATH` on this
  computer.

### Virtual Macs on other computers

When both slots here are busy, `machine --host HOST` borrows a virtual Mac
on another Mac this window reaches, by its host ID or label. This app runs
the request there with `sheprd machine lend` over its connection to that
host, so that Mac's own Sheprd runs the machine and keeps its claims, which
name this computer and the pane that asked. Nothing is copied: the other
Mac makes machines from its own images.

Opening, starting, or claiming a machine there adds a notice in this window.
Click it to review the request and choose **Use once**, **Always use HOST** (kept in `[machine] borrow_from`),
or **Wait for a slot here**. Waiting or closing the dialog exits 6. `open`
starts the machine there and adds a background tab here drawn from its frames,
which come a few times a second and shrink on a slow link; clicks and keys
in that tab reach the machine unless an agent holds it. A screenshot's
`PATH` is on this computer.

A Mac lends unless `[machine] lend = false`, and never while it keeps Tart
VMs or runs VMs of other programs, which share its two slots: `machine
list --json` there names why in `lending`. Exits 8 when the host has no
Sheprd running, has one too old to lend, or cannot be reached.

### Sheprd Agent

`machine agent`, `exec`, `screenshot`, `click`, `type`, and `key` work
inside a running virtual Mac through Sheprd Agent, a small app in the guest
that answers the app over the machine's vsock device: no network, and
nothing outside the machine can reach it. A new machine's tab shows a
setup guide beside it that walks through what follows and checks each
step through the agent; `machine setup NAME` or Settings > Virtual machines >
Set up for agents shows it again. Every machine boots with a
read-only disk from the app, Sheprd Agent, which shows on its desktop.
Install the agent once by double-clicking Install Sheprd Agent.pkg there:
it puts `Sheprd Agent.app` in `/Applications` and starts it at each login.
Allow it when macOS asks about Accessibility (for input), and switch it on
in the Screen & System Audio Recording pane the installer opens (for
screenshots: macOS shows no prompt for it), then shut the machine down and
keep it as an image, so every machine made from it has the agent and its
permissions. It needs the user logged in, so turn on automatic login before
saving the image. The disk comes with builds made by `just bundle`; release
builds do not carry it yet.

`machine exec` runs a command as that user, with a Terminal's `PATH`, in
`--cwd` when given (`~/` being their home). Its output comes back as
`cloud exec`'s does, and it exits 0 when the command did. At its `--timeout`, the agent stops the command and everything it started, and the command exits 7. Points for
`machine click` are in the screenshot's pixels, top-left first, so an agent
reads `machine screenshot` and clicks what it sees. Like `cloud exec`, none
of these asks first: they act only inside a machine the user made, as the
agent's own shell does on this one. macOS ignores synthetic input in
password fields and some of its own prompts, and signing in to an Apple
Account still needs the user.

```sh
sheprd machine exec test-1 -- xcodebuild -scheme App test
sheprd machine screenshot test-1 /tmp/screen.png
sheprd machine click test-1 1280 812
sheprd machine type test-1 "hello"
sheprd machine key test-1 cmd+s
```

### Remote control

| Command | What it does |
| --- | --- |
| `remote [status]` | Whether remote control is on and its daemon runs: its port, version, the addresses it serves with network labels and daemon-host interface names, its certificate authority fingerprint, paired and connected devices, and each relay it listens on with its name, description, and tags, whether it is listening, and its round trip (`[remote] relays`, and relays Sheprd on another computer shared with it). JSON includes optional `status.address_details` keyed by origin, and `status.relays` keyed by relay with a `state` of `standby` (configured, not connected until a paired device gave its relay keys or a pairing is open; text says `standing by until a paired device uses it`), `connecting`, `listening` (with its round trip `rtt_ms` once measured), or `failed` (with its `error`), and the `name`, `description`, and `tags` its `[remote] relays` entry gives it, if any; older daemons omit them. Each relay's `token` is whether the daemon listens there with a private relay's listen token (text says `with a listen token`); it is `false` from older daemons. When another process holds the port, the daemon still runs and serves phones through its relays: `status.port_held_by` names the holder (text says `Port N is held by …`), and the daemon takes the port once it frees. A stray remote control daemon of the same user serving another state directory, such as a test run, is asked to exit; any other program is left alone. With `[remote] web_share` on, a `Web share:` line gives the web app's public address, or why it waits; JSON has `status.web` with a `state` of `waiting`, `no_zone` (with the `relay`), `issuing` (with the `url`), `ready` (with the `url` and `expires`, seconds since the Unix epoch), or `failed` (with the `error` and, when known, the `url`); older daemons omit it |
| `remote devices` | The paired devices with their IDs, when each was last seen, whether it gets notifications, and the other machines it was paired with from here or is being paired with. JSON includes each device's optional `via` (the computer that vouched for it) and `hosts`, each with a `state` of `offered`, `allowed`, `asking`, `pending`, `paired`, or `failed`. Exits 4 when there are none |
| `remote push-status` | How the daemon sends iPhone pushes: `off` (push relay off) or `push_relay` (through the Sheprd push relay, `push.sheprd.org`, the only way a computer sends them; a daemon from before this may say `own_key`, shown as a mode this Sheprd does not know), and how the last alert and Live Activity push went since the daemon started (`delivered`, `gone`, `limited`, `refused` with its status, `unreachable`, or `unsent`) and when, then each linked SSH or cloud host's own, asked over SSH by running its `sheprd-remote-control push-status` (nothing is installed to ask; a host without a daemon, or too old to know the verb, shows as unknown). Read-only: the push relay is turned on in Settings > Remote control, after its explanation. JSON has `enabled`, `push_relay` (the setting), `error`, `status` with `mode`, `alert`, and `live_activity` (each `at_ms` and `outcome`, absent until one went out), and `hosts` (at most 32, each `name` with its `status` or `error`, absent when no host is linked); it names no token, handle, or device. A daemon that is down or too old to answer leaves `status` null with an `error`; that alone does not say which, so `remote status` tells whether it runs |
| `remote test-push` | Sends each paired iPhone registered for alerts one sealed test alert now, through the push relay, as the phone's own Settings > Send Test Push does, and prints one line per phone with what came of it (`delivered` means Apple took it). It only notifies the user's own phones. Exits 4 when nothing was sent (the push relay is off on the daemon, or no phone has registered for alerts) and 1 when a push failed. JSON has `mode` and `pushes`, each `device` (its name as paired) and `outcome` (`refused` adds `status`); it names no token or handle. Settings > Remote control has the same button while the push relay is on |
| `remote pair [--address HTTPS_ORIGIN]` | Open the pairing window (or bring the open one forward), preferring Tailscale by default. Choose an address in the window, or pass an exact origin from `remote status` (for example `https://100.101.102.103:7443`). The QR and its token show only there, and the user approves the phone there. An unavailable address is reported in the window |
| `remote add-link` | Open Add Device > Nearby Sheprd with another computer's pairing link filled in, read from standard input (at most 8 KiB; white space a chat inserted is dropped). The link comes from that computer's Remote control > Pair device > Copy link and lets this computer pair with it through its relays from any network, without Bluetooth. It is never an argument, a terminal on standard input is refused so it is not shown, and it is never printed or logged. Nothing is claimed until the user clicks Pair there, and the other computer's user still compares the code and clicks Allow. Works whether or not remote control is on here. Exits 2 for text that is not a pairing link |
| `remote relays token ENDPOINT [--clear]` | Keep this computer's listen token for a private relay, read from standard input (at most 1 KiB, trimmed; 16 to 255 printable characters without spaces), or with `--clear` forget it. The token is never an argument, a terminal on standard input is refused so it is not shown, and it is never printed or logged. ENDPOINT is a relay address such as `relay.example.org`. Works whether or not the relay is in `[remote] relays` and whether remote control is on; a running daemon reconnects with it, and Sheprd offers it again to your other machines. Exits 2 for a bad address or token, or empty standard input |
| `remote restart` | Restart the daemon from the binary beside the app, as after a rebuild or update; phones reconnect on their own. Exits 6 while the service is already changing |
| `remote revoke DEVICE` | Ask in the window to revoke a paired device, named by its ID from `remote devices` or its name (a name two devices share is refused); the user confirms there |
| `remote shares` | Active read-only shared sessions and uploaded static snapshots on this computer (share ID, pane, mode or history scope, tool flag, link-preview card, live grants/viewers when live, and relay; never link secrets). Exits 4 when there are none |
| `remote share [--pane ID]` | Open the **Share this session** dialog in Sheprd for `ID` (default: the caller's or open chat pane), where the owner chooses live sharing or an encrypted static snapshot, previews guest-visible content, picks the link-preview card (transcript by default, or activity), sets the expiry up to the relay's maximum, and confirms creating, stopping, or deleting a read-only link |

Remote control is turned on in Settings > Remote control, or with
`config set remote.enabled true`; the app then installs the `sheprd-remote-control`
daemon as a user service and keeps it in line with the `[remote]` settings.
The web share, which serves the web app at a public HTTPS address under the
first relay's web zone with a certificate only this computer holds
([web shares](web-share-plan.md)), is turned on in the same place, or with
`config set remote.web_share true`; `remote status` then gives its address.
While it is off, `remote status` says so and exits 0; `pair`, `devices`,
`shares`, `revoke`, and `restart` exit 1. A dialog already open in the window refuses `pair`, `share`, and
`revoke` (exit 6). `--json` gives `{"enabled", "running", "status", "error"}`
for `status`, where `status` is the daemon's own report, `{"devices": [...]}` for `devices`, `{"shares": [...]}` for `shares`, and `{"relay", "token"}` for
`relays token`: the relay as normalized and whether a token is now kept.
Phones never need a listen token; only computers that listen on a private
relay do.

Standalone phone PR/check/log reads are opt-in per computer. After signing in
with `gh auth login` on that host, set `[remote] github_cli = true` and restart
its remote-control service. The foreground daemon accepts
`sheprd-remote-control serve --state-dir DIR --github-cli`. This permits paired
phones to read the listed workspaces using that host's GitHub CLI credential.
For [Git from Changes](mobile-git.md), publishing GitHub.com commits and
opening pull requests requires its own opt-in. The service reads
`github_publish = true` under `[remote]`. A foreground daemon accepts
`sheprd-remote-control serve --state-dir DIR --github-publish`.
This grants paired devices access to publish with the host’s active gh
account. Neither option changes the phone’s own GitHub account.

Separately, the iPhone app may borrow a GitHub sign-in to read GitHub itself,
only while the phone's **Share GitHub sign-in** switch is on (each device in
`devices --json` has `share_github`); the switch is set in the pairing dialog
and in Settings, never from this command. See the
[scope, cache and access policy](../crates/sheprd-remote-control/README.md#workspace-pull-requests-and-titles).

```sh
sheprd remote status --json
sheprd remote revoke d_6f1c
sheprd remote relays token relay.example.org < ~/relay-token.txt
sheprd remote relays token relay.example.org --clear
```

### Phone

Agents bring the person to a screen of the Sheprd phone app, or put a note
in front of them there. A phone is driven only while the app is open on it
and its person left **Let agents open screens** on for this computer (that
computer's page in the app's Settings; on by default). It refuses while its
app is locked, and shows which computer's agent opened a screen. Nothing
pairs, approves, or changes a setting from here. Remote control must be on.

| Command | What it does |
| --- | --- |
| `phone [list]` | The phones connected that let agents open screens, by name and device ID, the one used last first. Exits 4 when there are none |
| `phone state` | The screen in front: `home`, `workspaces`, `pull_requests`, `settings`, `new_workspace`, or one of this computer's `chat`, `term`, `workspace`, or `changes` with its pane or workspace; none for another computer's screen or a form. Says when the app is locked |
| `phone open [PANE]` | Show a pane of this computer: its chat, else its terminal. Without PANE, your own pane (`HERDR_PANE_ID`); from a Herdr 2 terminal, name it |
| `phone open home\|workspaces\|prs\|settings\|new-workspace` | Show a tab, or the form starting a workspace on this computer |
| `phone open chat PANE`, `phone open term PANE` | Show a chat or a terminal |
| `phone open workspace\|changes [WORKSPACE]` | Show a workspace, or its changes; default your workspace (`HERDR_WORKSPACE_ID`) |
| `phone targets` | List Settings page names and highlight targets, without contacting a phone |
| `phone open settings [PAGE]` | Open Settings or a named page, including nested delivery, desk-hold, and text-shortcuts pages |
| `phone highlight TARGET` | Open the target's page, scroll to it, and highlight the control |
| `phone guide TEXT [--highlight TARGET]` | Replace the persistent top banner, optionally highlighting a control; maximum three lines including the source |
| `phone guide --clear` | Clear this computer's banner and highlight; tapping the banner also dismisses both and opens the caller's chat, and its close button only dismisses |
| `phone show TEXT` | A note on the phone, from this computer's agent (at most 500 characters); tapping it opens the caller's chat |
| `phone paste [TEXT]` | Put TEXT, else the text piped in, on the phone's clipboard (up to 16 KiB, kept as it is), with a note saying so that does not repeat it. The iOS app must be active to accept the paste. It stays on that phone only, not on the person's other devices, for 10 minutes. Pipe a secret, such as a token, rather than putting it on the command line; a terminal on standard input is refused |
| `phone relay add URL [--token-stdin]` | Request approval in the phone's Settings > Relays. Success means the request was presented. The person must approve it before the phone saves or shares anything. A private relay's listen token goes with it: the one piped in with `--token-stdin` (a terminal is refused), else this computer's own for that relay, when it has one. The phone keeps the token in its keychain and shares the relay and token with each of its paired computers (`PUT /api/relay/shared`), which listen there too until the phone withdraws it or is unpaired. A token is sent only for an `https` relay |
| `phone luau DIR [--screen NAME] [--watch]` | Lay a Luau screen's `.luau` files (a folder named as the app's, such as `ios/Luau/pull-requests`) over the ones the app bundles; it reloads keeping its state, and the answer lists what loading found: problems (exits 1), warnings, the last logs. `--watch` pushes again on every save until stopped, prints each answer (one JSON object a line with `--json`), and pushes again every 3 seconds a save the phone did not take, as while it is locked. A debug build of the app only; a TestFlight or App Store build refuses |
| `phone luau DIR --reset` | Back to the bundled Luau of that screen |
| `phone share FILE` | Publish a private copy on this computer and print its seven-day chat link. With `--json`, read the `url` field. For an iOS (`.ipa`) or Android (`.apk`) app, also open its install link on a relay that serves them and print its page; `--json` adds `install` (`page`, `install`, `title`, `version`), or `install_error` |
| `phone links [COMPUTER]` | How the phone reaches each paired computer: status, why it is offline, the address in use, and when it was last seen. With COMPUTER (its name on the phone or device id there), also each address's last try (trying, answered, or failed and why) in the order the phone tries them, then the relay, and the phone's recent link log. Only this computer's own entry names its addresses, device id, and log; another computer's gives each try by kind of address (Tailscale, Local network, relay) and its result. Refused while the app is locked |
| `phone retry [COMPUTER]` | The phone retries every link not online at once, or reconnects COMPUTER's. Works while the app is locked, where COMPUTER is ignored so the answer never says which computers are paired |
| `phone open computer COMPUTER` | Show a paired computer's page, with its addresses and their last tries |
| `phone snapshot [--out FILE]` | A JPEG of what the app shows, written to FILE or printed as a path; the person sees a note that it was taken. Refused while it shows another computer's chat or terminal, or a tab while another computer is paired. A debug build only |

For a screencast, run `sheprd phone share walkthrough.mp4` on the paired
computer that serves the chat. Use the returned URL as the target of a Markdown
link. A tap downloads the copy through the paired connection, plays movies, previews
supported documents, and offers Share to save it. The computer must be reachable
during download. Each file can be up to 512 MiB. The host holds up to 256 files
and 2 GiB in total. Expired copies are reclaimed by the daemon or the next share.

### Share

The macOS Share Sheet extension (`SheprdShare.appex`) and scripts use `sheprd share`
to inspect available hosts, projects, installed ACP agents (with their models,
thinking levels, and modes), and open chats, and to launch a new Git worktree +
ACP chat (or message an existing chat) with up to four screenshot attachments.

| Command | What it does |
| --- | --- |
| `share [catalog]` | List configured hosts, projects, open worktrees (with PR numbers), installed ACP agents (with models, thinking levels, and modes), and open chats. Also refreshes `~/.local/state/herdr/gpui/share-catalog.json` |
| `share dispatch --project PATH [--host ID] [--branch NAME] [--title TITLE] [--agent AGENT] [--model ID] [--thought ID] [--mode ID] [--auto-accept] [--image PATH]... [--no-focus] [--prompt TEXT \| PROMPT...]` | Create a new Git worktree on HOST, start an ACP chat with AGENT and the chosen model/thinking/mode, attach up to four PNG/JPEG/GIF/WebP screenshots, and send the prompt |
| `share dispatch --workspace ID [--host ID] [--agent AGENT] [--model ID] [--thought ID] [--mode ID] [--auto-accept] [--image PATH]... [--no-focus] [--prompt TEXT \| PROMPT...]` | Start a new ACP chat with AGENT inside an existing worktree/workspace on HOST, attach up to four PNG/JPEG/GIF/WebP screenshots, and send the prompt |
| `share dispatch --pane ID [--host ID] [--image PATH]... [--no-focus] [--prompt TEXT \| PROMPT...]` | Send up to four screenshots and a prompt directly to an existing ACP chat pane |

Phone-driving commands take `--device ID|NAME`; without it, the phone with
the most recent connection traffic is selected. This is not proof of user
attention. Each native phone chat prompt carries the authenticated device
ID in its Sheprd note. Agents should pass that ID explicitly, including
when two phones are connected, and follow the latest message when the user
switches devices. The note is appended to the new turn; earlier messages
and the stable instructions are not rewritten, preserving their cacheable
prefix. Desktop or unidentified prompts do not inherit an earlier phone.
`phone targets --json` lists stable Settings page and highlight names. For
example, `phone guide "This controls push delivery" --highlight push-relay
--device ID` opens Notifications and highlights the push-relay switch. Guides
remain until cleared or dismissed, or the phone backgrounds, locks, or revokes
that computer's permission. Repeating `guide` updates the existing banner.
Run from a Herdr pane, `show`, `paste`, `guide`, and `highlight` name the caller's pane
(`HERDR_PANE_ID`), so a tap on the note brings the person back to that agent's
chat, or its terminal; from outside a pane, or for a pane the phone does not
list, the tap only dismisses it. Opening, highlighting, and guiding do not
change settings. Keep notes short;
long text is clipped to the three-line banner. `ui settings --json` discovers
the desktop's available Settings pages and row IDs; `ui guide` and `ui highlight`
use those row IDs. Desktop guidance is scoped to the caller's main window and
shared with its Settings window.

Exits 1 when the phone refuses (locked, or agents turned off for this
computer) or a name is two phones', 2 for a blank or overlong note or paste, 5 for
a pane or workspace not on this computer, and 7 when the phone does not
answer within a few seconds, as when it went to the background. `--json`
gives the daemon's answer: `{"answer": "phones", "phones": [{"device",
"name", "active_ms"}]}`, `{"answer": "no_phone"}`, or `{"answer": "driven",
"phone", "outcome"}`, where `outcome` is `{"outcome": "done", "state":
{"screen", "locked"}}` or `{"outcome": "refused", "reason"}` with a `reason`
of `locked`, `not_found`, `off`, or `other`.

```sh
sheprd phone open
sheprd phone open changes
sheprd phone show "Tests pass; the PR is ready for review"
pass show relay/listen-token | sheprd phone paste --device ID
sheprd phone relay add https://relay.example.org --device ID
sheprd phone luau ios/Luau/pull-requests --watch
sheprd phone snapshot --out /tmp/phone.jpg
sheprd phone state --json
sheprd phone links m4max
sheprd phone retry m4max
```

### Fleet

Your computers and phones as one fleet (`docs/relay-plan.md`, Fleet): a
host added on one is reached from every other, each with its own keys.
Every change is confirmed in Settings > Fleet; nothing is signed from the
command line.

| Command | What it does |
| --- | --- |
| `fleet [status]` | The fleet as this computer's daemon keeps it: its id, the members (computers and phones, who admitted each, which is this computer), the hosts (who added each, how many computers may reach each, and the `ssh` target this computer reaches it by when it may), members cut off by a removal whose history has not arrived, and members that signed in two places. Exits 4 when this computer is in no fleet, and 1, with the reason, when its daemon cannot be read |
| `fleet members`, `fleet hosts` | One of those lists. JSON is `{"members": [...]}` or `{"hosts": [...]}` |
| `fleet open` | Show Settings > Fleet, where a fleet is created or, from a computer in none, joined through a member this Sheprd reaches; computers this Sheprd reaches are invited, one by one or all at once; and hosts are shared with the computers ticked |
| `fleet remove MEMBER` | Ask in Settings > Fleet to remove a member, named by its ID from `fleet status` or its name (a name two members share is refused). The user picks why there: a compromised member takes the members and hosts it added with it |
| `fleet remove-host HOST` | Ask in Settings > Fleet to remove a host everywhere, by its ID or name; the user confirms there |
| `fleet scrub MACHINE` | Ask in Settings > Fleet to remove every way a fleet reaches a machine this Sheprd connects to, named by its device ID or name: `sheprd-remote-control fleet scrub` and `sheprd-relay-agent fleet scrub` over SSH, each when installed, remove its `sheprd-fleet:` lines and the agent's entries. The last resort for a host no member can reach or a fleet that is gone; nothing is signed, and the user confirms there |
| `fleet invite MACHINE`, `fleet invite --all` | Ask in Settings > Fleet to invite a computer this Sheprd reaches over SSH that is in no fleet, named by its device ID or name, or, with `--all`, offer to invite every such computer at once; the user confirms there. Refused when this computer is no member |
| `fleet join [MACHINE]` | Offer in Settings > Fleet to join the fleet a computer this Sheprd reaches over SSH is a member of, while this computer is in none; MACHINE, by device ID or name, must be one. The member admits it over SSH once the user clicks Join there. Refused when this computer is in a fleet already |
| `fleet update` | Ask in Sheprd to update the Sheprd app across every reachable computer and Sheprd host in the fleet, plus this computer; the user confirms once there. Each machine checks or downloads the signed release, installs it, and restarts (this computer updates after the remote requests go out). Exits 4 when nothing can update, 5 when this computer is in no fleet, 6 while a dialog is open |

`--json` for `status` gives the daemon's view: `fleet`, `me`, `members`,
`hosts` (each with `grants` and an optional `target`), `removed`,
`suspended`, `equivocating`, `pending`, and `heads`. `remove`,
`remove-host`, `scrub`, `invite`, and `join` exit 5 when nothing of that
name is there, and `invite --all` and `join` when there is nothing to
invite or join.

```sh
sheprd fleet status --json
sheprd fleet remove "old laptop"
sheprd fleet invite --all
sheprd fleet join studio
sheprd fleet update
```

### Mods

| Command | What it does |
| --- | --- |
| `mod [list]` | The mods the window runs: where each draws, its palette commands, and its last error. Exits 4 when there are none |
| `mod reload NAME` | Read a mod's files again now, starting it over. Exits 5 when no mod of that name runs |
| `mod open NAME` | Show a mod's activity bar app in the window's body. Exits 5 when no running mod of that name has one, 8 while the activity bar is off |
| `mod panel [show\|hide\|toggle]` | The panel of mod sections on the window's right: whether it shows and which mods have a section, or show, hide, or toggle it (also the `toggle_mod_panel` command) |
| `mod logs NAME [--lines N]` | The last lines (default 50, at most 200) the mod wrote with `sheprd.log`. Exits 4 when there are none |
| `mod check DIR` | Load a mod folder, run its `init` and `view` once against an empty state, and report what it draws. Runs here; Sheprd need not run. Exits 1 with the error and its line when the mod is invalid |

Mods are folders of sandboxed Luau in `<config>/sheprd/gpui-mods/` that add
status bar items, sidebar sections, and palette commands; saving a file
reloads its mod. See [Mods](mods.md). `--json` gives `{"dir", "mods": [...]}`
for `list`, each with `name`, `places`, `commands`, `drawn`, and `error`, and
`{"name", "valid", "elements", "places", "hash", "log"}` for `check`.

```sh
sheprd mod check ~/.config/sheprd/gpui-mods/agents
sheprd mod logs agents --lines 20
```

### Review services

| Command | What it does |
| --- | --- |
| `review-service [list]` | The review services Sheprd reads findings from: id, kind, API URL, whether each is on and signed in. Runs here; Sheprd need not run. Exits 4 when there are none |
| `review-service check URL [--api-key KEY] [--pr URL [--trigger]] [--tenant ORG]` | Check that a review service works with Sheprd, with the same client the app uses: OAuth discovery and, against a server that approves on its own, a headless sign-in (a wrong PKCE verifier must be refused); a made-up token refused with 401; `tools/list`; then each tier (account, findings, reviews, security). The key may come from `SHEPRD_REVIEW_API_KEY` instead of `--api-key`. `--pr` calls the findings and review tools on a pull request the server knows; `--trigger` queues a real review there. Runs here. Exits 1 when a check fails. The `sheprd-review-services` skill tells how to build one |

Review services are servers whose code review and security findings show in a
chat's right pane: Greptile, Sheprd's self-hosted reviewer, or any server built
with the `sheprd-review-services` skill. Set them up in Settings → Providers →
Review services, or under `[[reviews.services]]` in `config-gpui.toml`.

### Suggestions

| Command | What it does |
| --- | --- |
| `suggest [list]` | The suggestions waiting, newest first: key, title, what taking it does, age, and why. Exits 4 when there are none |
| `suggest add TITLE (--prompt TEXT [--agent AGENT] \| --open SECTION) [--reason TEXT] [--key KEY]` | Offer a suggestion behind the status bar lightbulb. Taking it starts a chat with AGENT (else Claude when the window offers it, else the first agent offered) whose first prompt is TEXT (at most 8 KB), or shows an activity bar SECTION, as `ui panel` names them. One with the same KEY replaces it. Not offered while KEY was dismissed in the last day or command suggestions are off; the answer says so |
| `suggest dismiss KEY` | Withdraw it; KEY is not suggested again for a day |
| `suggest show` | Open the suggestions list, even when the status bar is hidden. Use Up and Down to select, Enter to accept, and Escape to close. Exits 4 when there are none |

Suggestions propose what to do next outside any prompt, each with why it is
offered and one action. Besides those scripts and agents add, Sheprd offers
two itself. After four hours away, the first input in a window adds a
suggestion to review the past day's pull requests with an agent. The status
bar lightbulb wiggles once unless motion is reduced. It stays amber until
you open the list. Nothing opens automatically or takes keyboard focus.
When today's tokens across every
machine reach twice a usual day's (the average of the week's days with usage,
read every 15 minutes from [Traces](traces.md)), it suggests the Usage
section. **Later** hides a suggestion for four hours; dismissing it keeps its
key quiet for a day. Settings > Notifications > Suggestions turns each kind
off; Settings > Status Bar > Suggestions (`[status_bar] suggestions = false`)
leaves the lightbulb chip out of the bar. The `[suggestions]` table tunes them:

```toml
[suggestions]
enabled = true
away = true
away_hours = 4
# away_prompt = "Tell me what I need to do next…"
usage_spike = true
usage_ratio = 2.0
commands = true
```

`--json` gives `{"suggestions": [...]}` for `list`, each with `key`, `kind`
(`away`, `usage_spike`, or `command`), `title`, `reason`, `action`, and
`age_seconds`; `{"key", "offered"}` for `add`; `{"key", "found"}` for
`dismiss`; and `{"count"}` for `show`.

```sh
sheprd suggest add "Review the release notes" --key release-notes \
  --reason "v1.4 was tagged" --prompt "Draft release notes for v1.4"
sheprd suggest add "Look at usage" --open usage
```

### MCP

| Command | What it does |
| --- | --- |
| `mcp [serve]` | Speak the [Model Context Protocol](https://modelcontextprotocol.io/) on standard input and output, for an MCP client that starts it. Lists no tools while MCP server is off |
| `mcp config [--client claude-code\|claude-desktop\|codex\|cursor]` | What to paste into a client, or every client's, so it starts this executable's server. Runs here; Sheprd need not run |
| `mcp gateway` | Serve tools configured in Settings > MCP to an external stdio client |
| `mcp servers list` or `mcp servers status [NAME]` | Read local approval and sign-in. Add `--json` for gateway availability, [folder rules and cached tools](mobile-mcp.md) |
| `mcp servers add NAME URL` or `mcp servers add NAME EXECUTABLE [-- ARG...]` | Review a new server in Settings > MCP |
| `mcp servers enable\|disable\|remove\|sign-in\|sign-out\|share NAME` | Open the requested change for review on the computer |

The [gateway](mcp-gateway.md) shares upstream tools across agents. Changes
require the desktop app. A successful request opens the review. Confirm the
action there and check the result with `status`. Keep secrets out of arguments.

```sh
sheprd mcp servers add issues https://example.org/mcp
sheprd mcp servers add local /opt/example/server -- --stdio
sheprd mcp servers sign-in issues
sheprd mcp servers status issues --json
```

Sheprd's MCP server lets an MCP client, such as Claude Desktop, Claude Code,
Codex, or Cursor, use what the commands on this page reach. It is **off by
default**: turn on **MCP server** in Settings > General (`[features] mcp =
true`). Settings > General also copies the `mcpServers` setting Claude Desktop
and Cursor read. Builds without the `mcp` Cargo feature, which release builds
include, have neither the command nor the switch.

```sh
sheprd mcp config --client claude-code   # prints: claude mcp add sheprd -- /path/to/sheprd mcp
sheprd mcp config --client codex --json
```

Each tool is the `sheprd` command it is named after, run with `--json`: the
same targeting (the caller's pane from `HERDR_PANE_ID` and the other Herdr
variables when the client runs in a Herdr pane, else the frontmost window),
the same bounds, and an optional `window` argument as `--window`. A tool's
answer carries the command's text and its JSON as `structuredContent` (a list
comes as `{"result": [...]}`). A failure is a tool error starting with the
exit code's name below (`not_running`, `not_found`, `busy`, `timeout`,
`unsupported`, `refused`), followed by the message. Memory and checkpoint tools
act on the repository of the directory the client starts `sheprd mcp` in.

| Reads | Changes or opens a dialog |
| --- | --- |
| `status`, `window_list`, `window_alerts`, `tab_list` | `browser_open`, `browser_navigate`, `browser_reload` |
| `browser_list`, `browser_text`, `browser_feedback` | `code_open` |
| `worktree_list`, `chat_status`, `notes_get`, `notes_list` | `notes_set` |
| `memory_index`, `memory_list`, `memory_search`, `memory_get` | `memory_add`, `memory_pin`, `memory_forget` |
| `checkpoint_list`, `checkpoint_diff` | `checkpoint_create`, `checkpoint_restore` (dialog) |
| `pr_status`, `pr_checks`, `pr_comments` | `ports_open`, `ports_forward` |
| `ports_list`, `usage`, `system`, `security_list` | `worktree_create`, `fan_out`, `teleport` (dialogs) |
| `wait` | |

Requests `sheprd mcp` sends are marked as relayed for the client, by the name
it gave (control protocol 16). The app refuses them while the switch is off,
and when one opens a dialog the window says which client asked. Restoring a
checkpoint, creating a worktree, fanning out, and teleporting happen only once
the user confirms in that dialog. Like the `sheprd` commands, the other tools
act at once: `memory_add`, `memory_pin`, `memory_forget` (which removes an
entry), `notes_set`, `checkpoint_create`, and opening pages, files, and
ports. Quitting
the app, running any palette command, stopping processes on ports, `cloud
exec`, settings changes, pairing, updates, and mods have no tool. The plan and
its later steps are in [MCP plan](mcp-plan.md).

### Events

`events` prints what happened in the app: windows opening, closing, and
gaining focus; the app's tabs opening and closing; notes kept for a pane;
worktree notes changing; host status changes; file locks (`lock`, when
acquired, released, expired, force-unlocked, or deadlocked); and cloud batches
moving on (`cloud_batch`, with the batch and its phase: `confirming`, `running`,
`done`, or `cancelled`). Each event has a sequence
number; pass back the `INSTANCE:SEQ` cursor a call prints with `--after` to
get only newer events. A cursor from an earlier run of the app gets every
event the new run has kept, so a restart never hides events.

```sh
sheprd events --follow --kind tab_closed
sheprd wait tab-closed 12 --timeout 600
sheprd wait window            # also waits for the app to start
```

### File locks

`lock` coordinates concurrent agents working in multiple tabs of the same checkout with path-scoped advisory leases, atomic multi-path claims, FIFO starvation barriers, and exact Wait-For Graph deadlock detection.

Two paths on the same host conflict when one is equal to or a component-prefix ancestor of the other (so `src/foo` does not conflict with `src/foobar`, while claiming `.` or `--all` locks the entire checkout). Every command accepts `--json` and `--window`.

| Command | What it does |
| --- | --- |
| `lock claim [PATH... \| --all] [--wait S] [--reason TEXT] [--hook]` | Atomically claim one or more files or folders (or the checkout root with `--all`) for 15 idle minutes; repeat to renew. `--wait` (1–600s) parks for instant wakeup and reports progress on stderr every 5s, including when a holder is blocked waiting on user input. Exact Wait-For Graph cycle detection rejects deadlocks immediately (exit 6, JSON `error.code = "deadlock"` with the cycle). `--hook` marks the lease turn-scoped (auto-released at turn end). |
| `lock release [PATH... \| --all] [--hook-only]` | Release this pane's own locks (`--hook-only` keeps manual claims). Attempting to release another pane's lock exits 6. |
| `lock [list] [--all]` | List active locks and parked waiters in the caller's checkout (or across all checkouts with `--all`). Exits 4 when there are none. |
| `lock check PATH...` | Non-mutating conflict check; exits 0 when available or owned by this pane, 6 when held by another pane. |
| `lock unlock --force PATH...` | Open a confirmation dialog in Sheprd to break another pane's lock on `PATH...` (breaks immediately if all matching locks belong to the caller). |
| `lock hook pre-tool-use [--wait S]` | Managed `PreToolUse` hook handler: claims files for edit tools and the checkout root for mutating Git commands in `Bash`, fails open outside Sheprd or when `locks.auto_hooks` is off, blocks with exit 2 on deadlock/timeout, and blocks with a re-read reminder if a file changed while waiting. |
| `lock hook release-turn` | Managed `Stop` / `SessionEnd` hook handler: releases turn-scoped (`--hook`) locks for this pane while keeping manual leases. |
| `lock hooks install claude\|codex\|opencode` | Install opt-in file-lock hooks for an agent without replacing user hooks. Enable automatic locking with `sheprd config set locks.auto_hooks true`. |

### Persistent modals & agent interactions

`modal` triggers persistent in-window modals, always-on-top global HUD alerts (such as YubiKey touch prompts), secret-safe vault injection (`0600` `.env` file or private vault without entering chat history or LLM context), the floating Dynamic Progress Pill, shared human + agent runbooks, drop-zones, focused mini-diffs, spotlights, and semantic audio + Edge Light cues. Every subcommand accepts `--json` and `--window`.

```sh
sheprd modal [list]
sheprd modal show|urgent --title TITLE [--scope window|all] [--choices 'A|B'] [--quick-reply] [--cue CUE] [--spaces current|all] [BODY...]
sheprd modal countdown --title TITLE [--seconds N] [--scope window|all] [--spaces current|all] [BODY...]
sheprd modal otp [--title TITLE] [--spaces current|all] [BODY...]
sheprd modal oauth --url URL [--code CODE] [--title TITLE] [--spaces current|all] [BODY...]
sheprd modal secret --key NAME --dest env-file:PATH|keychain:NAME [--title TITLE] [--reason TEXT] [--save-keychain]
sheprd modal progress --title TITLE [--percent 0..100] [--step TEXT] [--done] [--spaces current|all]
sheprd modal runbook --title TITLE 'agent: Step 1 | you: Tap YubiKey'
sheprd modal drop [--title TITLE] [--accept '.png,.ips'] [--scope all|window] [--spaces current|all]
sheprd modal diff [--title TITLE] [--file PATH] DIFF...
sheprd modal spotlight --title TITLE --target TARGET [--step '1/2'] [BODY...]
sheprd modal cue yubikey|decision|secret|countdown|done
sheprd modal clear [--id ID | --all]
```

With remote control on, a `modal secret` run in a chat on this computer also
shows in that chat on paired phones, which can answer it from their vault.
The first answer, here or on a phone, closes it everywhere, and the chat gets
a receipt that never holds the value.

The floating HUD and progress pill stay on the macOS Space they opened on.
`urgent`, `otp`, and `oauth` follow the person to every Space so a blocker
such as a YubiKey touch is never missed. Pass `--spaces all` (or the
`spaces: all` header in a chat directive) to show anything on every Space,
or `--spaces current` to keep a blocker on its Space.

## Updating Sheprd on other machines

When a machine you reach over SSH (or a cloud device) runs its own Sheprd app,
this app reads that app's update state every 30 minutes by running
`sheprd update status --json` there, through the same connection the
Automations section uses. It looks for `sheprd` or `herdr-gpui` on the
machine's `PATH` (Homebrew's, `~/.local/bin`, packages), then in
`/Applications/Sheprd.app` and `~/Applications/Sheprd.app`. A machine without
Sheprd is looked at again every six hours, and one whose app is not running
shows nothing.

When that app offers a newer release, the host's sidebar header shows an
**Update** pill. Clicking it, or `sheprd host update HOST`, opens a
confirmation naming the machine and both versions. To update an entire fleet
or every connected Sheprd (including this computer) at once, use
**Settings > Fleet**, **Update All Sheprd…** in the app menu or App Updates
dialog, `sheprd fleet update`, or `sheprd host update --all`: one confirmation
lists every computer that will update and any that are offline or skipped
(confirm with F6 then Enter or a click), dispatches
`sheprd update install --confirmed --json` to each remote host first, and
starts this computer's own update only after every in-flight remote install
request across all windows has returned. `HOST` accepts any enabled
saved profile's ID or label from `host list`; profiles for different sessions on
the same SSH machine share its update state. Confirming runs
`sheprd update install --confirmed --json` there. The remote app's own
updater then downloads the release, checks it against the key that build
embeds, installs it, and restarts, as it does for a paired phone. Its
daemons, terminals, and agents keep running. The pill shows **Updating…**
until the machine reports the new version, and **Update failed**, with the
reason and a retry, if it reports an error or takes longer than 20
minutes. Temporary terminal disconnects preserve the confirmed update and its
deadline; removing or disabling the machine stops tracking it. If a later read
shows the new running version, an earlier failure clears automatically. A machine
whose Sheprd predates `update install` says so; update it there once.

## Setting up every host

**Set Up All Hosts…** in the app menu, or `sheprd host setup`, opens a
window of its own that gives every other enabled SSH and cloud host what
this computer has. The main window stays in use the whole time. It first reads this computer: the coding agents it has (Claude Code,
Codex, Gemini CLI, OpenCode) and the Git repositories behind the folders the
window shows here, each by its `origin` and its folder under your home. A
repository outside your home, or whose remote is a local path, is left out.
It then reads each host, four at a time, and lists what that host lacks,
ticked, with how it would install:

- **herdr-core**: the release's pinned build, as the device menu's
  **Install herdr-core** does.
- **Chats (sheprd-acp)**: the release's static build for a Linux host, or
  this app's own build for a host like this computer, where chats there
  look for it first. A development build never builds it from source here.
- **Agents**: with mise when the host has mise (installing Node.js through
  mise when the host has no npm), else with the agent's own installer
  (Claude Code, OpenCode) or `npm install -g`. Claude Code always uses its
  own installer. An agent the host cannot install says what it needs.
- **Repositories**: `git clone` into the same folder under the host's home.
  Git never asks for a password there (`GIT_TERMINAL_PROMPT=0`, and SSH in
  batch mode unless `GIT_SSH_COMMAND` is set), so a host without access to
  the remote fails and says so. A folder that already holds something else
  is left alone.

Untick anything you do not want, then **Install**: the ticked items install
without further questions, four hosts at a time, each item showing its
progress. Then each agent that a host has without a sign-in is asked for, one
at a time: **Open sign-in** opens a tab on that host running the agent's own
sign-in (`claude`, `codex login --device-auth`, `gemini`, or
`opencode auth login`) in the main window, brought to the front, which
shows a link or code to finish on this computer. The setup window stays open
beside it: **Signed in** checks the host and moves on once it has the
sign-in; **Skip** and **Skip this host** move on without it. The check only
looks for the agent's credential file, its Keychain item, or its API key
variable, and never reads what they hold. The menu item and `host setup`
bring up the window already open, or start again once its setup ended.
Closing the window, or **Cancel**, ends the setup and stops the installs
still running.

The remote app refuses `--confirmed` from callers that report a Herdr pane
or terminal, so an agent there cannot pass for the user. That identity is
whatever the caller reports, so it is a guard, not a security boundary.
Anything that can run commands as that user on the machine could start the
update anyway, but only a release signed by the app's update key is ever
installed.

## What stays in the app

Commands never bypass a confirmation. Restoring a checkpoint, teleporting a
worktree, fanning out a prompt, running a worktree script the app has not
seen, creating or destroying cloud machines, adding a cloud machine, pairing
a phone for remote control, and revoking one open the app's own dialog
(archiving a worktree and approving a phone have no command at all), already
pointed at your checkout, the machines, or the device named, and the user
confirms there.
`cloud exec` asks nothing because it confirms nothing: it is the agent's own
work, run on a machine the user saved. Launching the app or requesting a new
terminal can start the appropriate local daemon: installed Herdr 1, or a
user-installed/bundled herdr-core. Existing Herdr 1 sessions are not migrated,
and no command upgrades a personal daemon. `update` never installs the app
without the user: `update install` opens its dialog, and `--confirmed` comes
only from another Sheprd whose user approved it in that app's dialog;
`cloud create` installs Herdr only on the machines the user confirmed, as
creating them in Settings does.

Adding an SSH or local network device, or a nearby Sheprd over Bluetooth,
has no command: the Add Device dialog runs it, and the other computer opens
`remote pair`. On macOS and Linux, SSH setup stays in Add Device with native
progress, confirmation buttons, and masked password responses. Its private
terminal belongs to the app (see the Native Shell README's "Local Network
access"); it creates no workspace or terminal tab.

Herdr 1 scrollback search is not repeated here: `herdr pane read` covers it. Moving a
window and capturing a whole window have no command because the app cannot
do them.

## Links

`sheprd URL`, with a `sheprd://` (or legacy `herdr-gpui://`) link as the only
argument, hands the link to the running app, or starts the app and follows it
once it is connected. On Windows the installer registers both schemes; on Linux
`org.sheprd.Sheprd.desktop` registers `x-scheme-handler/sheprd` and
`x-scheme-handler/herdr-gpui` with `Exec=sheprd %u`, so desktop launchers,
browsers, and notification clicks invoke this directly.

| Link | What the app does |
| --- | --- |
| `sheprd://open?path=PATH` | Focus the workspace showing the Git checkout or worktree at `PATH`, or ask in the window before opening one there |
| `sheprd://device?id=ID` | Show the device `host list` names `ID` |
| `sheprd://notification?tag=TAG` | Open the pane of a notification this app posted |
| `sheprd://relay?endpoint=ENDPOINT&token=TOKEN` | Open Settings > Remote control offering the private relay `ENDPOINT` and its listen token, as sheprd.org/relay links a relay it deployed; nothing is saved until the user clicks Add |
| `sheprd://share?link=SHARE_URL` | Open **Continue a shared session** for the shared session or snapshot at `SHARE_URL` (percent-encoded, with its `#` secret), as a guest page's **Continue in Sheprd** button links it: Sheprd reads the conversation through `sheprd-remote-control share-open`, and the guest picks a folder and an agent; the new chat gets the conversation as a file named in a draft, and nothing is sent until the guest sends it |

A link is untrusted input, checked by the command and again by the app: only
those shapes, each parameter once, bounded lengths, no control characters, and
an absolute local path without `..` (on Windows a drive path, never a UNC or
`\\?\` one), and for a relay an address `[remote] relays` takes and a token
a relay would. A link only ever shows something; it never runs a command. A
refused link exits 2, an unknown device or notification 5, as for commands.
The request is `{"method": "link", "caller", "op": {"url"}}`.

## The protocol

One JSON request line, one JSON response line, then the socket closes. A
request is `{"method", "caller", "op"}`, where `caller` carries the pane,
workspace, daemon socket, and window, and `op` is tagged with `"op"`. Browser
requests keep their original flat form (`browser.open`, `browser.reload`,
`browser.feedback`, `notes.send`). A request `sheprd mcp` relays also carries
`"via": {"mcp": {"client": NAME}}`, in its `caller` or, for
`browser.feedback`, beside `pane_id`. `status` reports the protocol version,
currently 16. Requests and responses are bounded to 256 KiB, a request that
waits says for how long (at most 600 seconds), and the app answers at most a
few requests at a time.

### Windows

On Windows the same lines travel over a named pipe,
`\\.\pipe\herdr-gpui-control-SID`, where `SID` is your Windows user's
security identifier. When `XDG_STATE_HOME` is set, a hash of the state
directory is appended, so a test or side-by-side install gets a pipe of its
own; without it, every shell of yours reaches the same app whatever `HOME` it
has. Pipe names are shared by all users of the machine, so:

- The app creates the pipe owned by you, with a DACL that grants only your
  SID and inherits nothing, so no other user can connect or add an instance.
- It creates it as the first instance and rejects remote clients
  (`PIPE_REJECT_REMOTE_CLIENTS`), so it never joins a pipe someone else made
  and nothing off this machine can reach it. If another user made the name
  first, the app does not listen, and logs why.
- `sheprd COMMAND` opens the pipe at identification level, so the server
  can learn who called but cannot act as you, and checks that the pipe's
  owner is you before it sends anything. A pipe someone else owns is refused
  with exit 1.

A pipe has no receive or send timeout. Reads poll with `PeekNamedPipe`, as
the daemon client does; writes have no deadline, so the app's out buffer
holds a whole answer and the connection bound limits what a stalled caller
can hold.

## Pull requests in a chat's rail

A `sheprd-acp` chat lists the pull requests its agent worked on or read in the
**Pull requests** section of its side rail, beside the plan and the changed
files, on every client attached to it. The chat program reads them from the
agent's finished commands: `gh pr create`, `edit`, `merge`, `comment`,
`review`, `ready`, `close`, and `reopen`, `gh api` writes to
`repos/OWNER/REPO/pulls/N`, and `git push` output that links to a pull
request. Only `https://github.com/OWNER/REPO/pull/N` addresses are kept, at
most 64 a chat.

`gh pr view`, `diff`, `checks`, and `checkout`, and a `gh api` `GET` of
`repos/OWNER/REPO/pulls/N`, list a pull request as `viewed`, while the chat
has fewer than 32. Reading one the chat already lists changes nothing.
Automations, Greptile, and the phone's "finished" notification leave out one
only read.
`gh pr list` and `gh pr status` list nothing.

A read names its pull request by address, by number with `--repo`, or by what
it printed. A bare number, such as `gh pr diff 2882`, or the `number` of
`gh pr view --json`, belongs to the repository `gh` would pick in the folder
the command ran in (the call's own folder, else the chat's, then any plain
`cd` before it), read from that checkout's Git configuration: the
`gh repo set-default` choice, else the `upstream`, `github`, or `origin`
remote, when it is on github.com. A read that gives no number and prints none,
such as `gh pr diff` for the current branch, lists nothing.

For a pull request changed another way, the agent runs
`sheprd chat pr add URL`; the note sent ahead of the first prompt tells it
so when a `sheprd` command is beside the chat program.

To request a merge through Sheprd without an agent provider's GitHub
connector, use the `request_pull_request_merge` tool on `sheprd-rail` with
the PR's GitHub URL, or run this in the chat for the same confirmation.

```sh
sheprd chat rail add merge-7 --title 'OWNER/REPO#7' \
  --button 'Merge=merge:https://github.com/OWNER/REPO/pull/7'
```

A merge button in a chat-specific panel also lists the PR in that chat's
**Pull requests** so a phone can open it. A successful command means the
request was shown. Only the person can confirm the merge in Sheprd.

A chat another agent started with `sheprd chat new --prompt` also lists
each pull request it creates or pushes to in the starting chat's rail, so an
orchestrating agent sees what the agents it spawned opened, under
**Mentioned**. This needs both chats on the same computer and lasts as long
as the started chat's program runs.

The pull request of the branch the chat's workspace has out leads, colored as
its sidebar badge is, whether or not the agent touched it. Every other one is
under **Mentioned**, newest first, muted and without its checks, whatever the
agent did to it. Which is the branch's comes from Sheprd's own lookup, so all
are under Mentioned until that finds one: when not signed in to GitHub, or for
a moment after the pull request is opened. Each row shows the number, and the
title when Sheprd knows it; a click opens it there, else its page on GitHub.

While the branch's pull request is open, its branch, merge state, and CI
follow it: how many checks passed, then each failed and running check with the
step it stopped on. Click a failed job to see its steps, log, and
**Fix in chat**, which adds a prompt about it to the composer. When Sheprd's
lookups drop a pull request it keeps showing the last answer, for up to 30
minutes, until a new one arrives.

## Panels in a chat's right sidebar

Any program on the computer a chat runs on can put a panel in that chat's
right sidebar: a deploy script, a Git hook, a CI watcher, or another agent.
Sheprd itself need not run. Say whose sidebar with one of:

| Target | Where the panel shows |
| --- | --- |
| `--pane ID` | The one chat in that pane (`sheprd chat` lists them), also when the app is closed. A chat's endpoint id (its `SHEPRD_CHAT_ENDPOINT`) works too, and is the only way to name a chat that keeps no record of its pane, such as one in tmux or started with extra agent arguments |
| `--cwd PATH` | Every chat in that folder's worktree, including ones opened later. No chat need run |
| `--worktree` | Every chat in your own worktree, or with `--pane` in that chat's |
| none | Your own chat, when its agent runs the command |

Each place holds up to eight panels. Adding a panel with the same ID replaces
it, so a script updates its panel by running the command again:

```sh
sheprd chat rail add deploy --cwd ~/code/app --title "Deploy" \
  --badge "accent:running" --progress "Steps=3/5" \
  --row "Host=web-1" --done "Build" --todo "Migrate" \
  --button "Roll back=send:Roll back the deploy" \
  --button "Open logs=https://logs.example.com/42"
sheprd chat rail remove deploy --cwd ~/code/app
```

Parts show in the order they are given, and neighbours of one kind are
grouped: `--text`, `--callout`, `--item`, `--log`, `--row KEY=VALUE`, `--todo`,
`--done`, and `--progress [LABEL=]N[/MAX]` (a percentage without `MAX`).
`--badge` and `--pinned` are for the header. A text, badge, or button label may
start with a color: `muted:`, `accent:`, `success:`, `warning:`, `danger:`, or
`purple:`.

A button is `--button "LABEL=ACTION"`:

| Action | On click |
| --- | --- |
| `send:PROMPT` | Shows the whole prompt; **Send** then sends it to the chat's agent as the person's message |
| `draft:PROMPT` | Puts the prompt in the composer |
| `copy:TEXT` | Copies the text |
| `https://...` | Opens the address |
| `merge:PR_URL` | Merges the GitHub pull request after a second click, if a fresh read finds it open, green, and free of conflicts |

`--when CONDITION:PR_URL` after a button shows it only while one of its
conditions holds: `pr_ready`, `pr_conflicts`, `checks_failed`, or
`greptile_below:N`. The app checks them live, also after your program ended:

```sh
PR=https://github.com/OWNER/REPO/pull/7
sheprd chat rail add ship --pane w1:p2 --title "Ship #7" \
  --button "success:Merge=merge:$PR" --when "pr_ready:$PR" \
  --button "danger:Fix CI=send:Fix the failing checks" --when "checks_failed:$PR"
```

No button runs a command: a panel can only ask the agent, and only when the
person clicks. Panel JSON, up to 32 KB, also has tables, metrics, scores,
groups, choices, toggles, and actions on list rows:

```sh
echo '{"id":"size","title":"Bundle","body":[
  {"type":"grid","items":[{"label":"app.js","value":"412 KB","delta":"+3%","tone":"warning"}]}
]}' | sheprd chat rail add - --cwd .
```

## Recovering a kept Herdr 2 chat

At the shell prompt core restored after unexpected chat loss, run
`sheprd-acp restore "$HERDR_ACP_ENDPOINT"` (PowerShell:
`sheprd-acp restore $env:HERDR_ACP_ENDPOINT`). This is the companion program's
command, independent of the desktop control socket. It checks the original
terminal/socket/endpoint/folder, claims the endpoint for the process lifetime,
and resumes only the recorded agent session. Run it on the terminal's host;
it never falls back to a local or Herdr 1 session. See
[Herdr 2 recovery](rich-chat.md#herdr-2-recovery) for supported launches,
automatic new-terminal recovery and its remaining limits.

## Chats on SSH hosts

Native chat views are on by default: turn off **ACP chats** in Settings >
General (`acp_chats = false` under `[features]`) to go without them. While it
is off, chat panes show their terminal and `chat new` exits 8.

Set the reading width with `sheprd config set chat.max_width 1200`, or use
`0` for the full available width. Bounded widths range from 320 to 4000 logical
pixels; the default is 800. Settings > Chat offers the same width slider and
**Full-width chat** switch. Turn off desktop message effects with
`sheprd config set chat.message_effects false` or **Settings > Chat > Message effects**.
Set how far a chat shakes when an agent asks for attention with `::wizz` with
`sheprd config set chat.wizz_shake 30`, a percentage of the widest shake from
0 to 100 (default 30), or **Settings > Chat > Wizz shake**; `0` keeps the chat
still. With the system's reduce motion on, it never shakes.

A chat on an SSH host shows in the native chat view like a local one. Sheprd
runs `sheprd-acp connect ID` on the host over the same SSH connection it uses
for Herdr, and the program there sees an ordinary client on its own socket.
Starting a chat there (`chat new`, or the workspace menu) runs the host's own
`sheprd-acp`, looked for in `~/.herdr/bin`, `~/.cargo/bin`, `~/.local/bin`, and
then the remote `PATH`. Install it on the host with:

```sh
cargo install --locked --git https://github.com/sheprd-labs/sheprd sheprd-acp --root ~/.herdr
```

The workspace menu offers only the agents whose own ACP command is installed
on the host, as `sheprd-acp agents` lists them; an agent `npx` would have to
download first is left out.

Files dropped on a remote chat are copied to the host first, into private
temporary files under its `${TMPDIR:-/tmp}`, and the copies are attached.
While they copy, each file's chip in the composer fills as its bytes go
out, the footer shows the bytes sent of the total, and a chip's × cancels
the whole drop, removing what already reached the host. Files dropped on a
Herdr 2 terminal on another host show the same chips along the pane's foot
until their paths are pasted; × or Escape cancels the copy there.

Herdr 2 chats also use saved cloud connectors and, on Windows, the selected
WSL distribution. ACP installed for phone pairing by this release is reused
before searching user bins, app bundles and PATH. An empty app-kept workspace
opens a new core chat tab rather than falling back to Herdr 1.

`chat status --json` returns opaque pane keys, the terminal `backend`, and the optional conversation `service` (`t3_code` for T3 Code threads). Local core keys remain
`core:TERMINAL`; remote core keys include their host scope. Pass the returned
key unchanged to `chat new --pane`, `chat convert --pane`, or
`chat show|hide|toggle --pane`. An explicit unknown core key is refused rather
than targeting a Herdr 1 pane. `chat new --pane` adds a background tab in the named pane’s workspace.
Use `chat new --new-space NAME` to give the chat its own space. See
[remote core chat acceptance](remote-core-chats.md) for platform prerequisites
and pending runtime checks.

For a [chat moved to another computer](chat-continuation.md),
`sheprd chat status` shows `read-only` on the original computer. Scripts can
check `input_mode` for `read_only` with `--json`. Use the paired phone to
review, confirm or recover a move.

### Existing agent rendering

Set `chat.render_existing = true`, with `features.acp_chats` left on, to
render existing Linux Codex/Claude conversations automatically. The original
terminal input remains interactive in the same pane. `chat status --json`
reports `input_mode` (`chat`, `terminal`, or `read_only`) and `session_id`;
`blocked` status means the running agent needs input. `chat show/hide/toggle`
still switches the pane presentation, without starting or stopping its agent.
