# Session model

Sheprd supports backends that disagree about what a session is. Herdr 1 owns
workspaces, tabs, panes, and agents. herdr-core and the tmux adapter each own terminals. The goal
is one model the app reads whichever backend runs, so a feature stops depending
on Herdr 1's snapshot and a new backend costs an adapter rather than a rewrite.

## tmux

Sheprd keeps one session per terminal on the host's `tmux -L sheprd` server.
The stored address consists of the workspace host and a `tmux-<UUID>` terminal ID.
Tabs, splits and mirrors reuse the app's saved pane tree. Each attaching view
owns a control client and a local emulator. Detaching drops the client, while
closing a driving pane ends its session. Tmux reports the live working directory
and pane process ID. A Sheprd chat publishes its status, title and endpoint
through the session environment, including while its view is detached. The
tmux server owns the programs and their scrollback. Stopping that server or
rebooting the host ends those processes. When an owning view reopens after a new
host boot, or after the server that ran it stopped within the same boot, the
adapter recreates its managed shell or ACP chat with the same pane ID. A
reopened chat helper first proves the previous helper and the agent it
started gone. A shell reopens in the folder it was last in: the desktop's inventory
saves a running shell's new folder to its recovery record when tmux reports
that it moved. Tabs the desktop saved in a Herdr 1 workspace keep that backend,
so the desktop starts Herdr 1 for them at launch even with tmux selected. The ACP helper records the endpoint, built-in agent, session ID and
provider history directories and workspace labels on the machine that runs the chat. A tmux-enabled remote service also reopens recorded chats after a host reboot or a stopped server, at startup and every 30 seconds, even with the desktop closed. It requires
the provider to load that exact session. Shell screen contents and arbitrary
programs have no comparable continuation protocol.

The desktop's terminal worker depends on `Backend` and `Terminal`.
`WatchBackend` adds an ordered event stream for herdr-core. The tmux desktop
inventory uses polling. The tmux adapter takes a scoped `CommandHost` for remote
execution, so SSH, WSL and cloud authentication stay in `sheprd-remote`. Paired phone and web clients can open, continue and start managed tmux chats through a tmux-enabled remote service. Raw terminal control and shared workspace documents, Teleport
and daemon-launched automations still have their own Herdr-specific callers.
The existing `sheprd-t3` client owns the T3 conversation integration. A T3
thread keeps its server and thread identity regardless of the terminal backend.
The desktop lists a T3 server on this computer as the Herdr app's spaces are
listed: each project a read-only workspace for this run only, each thread an
agent, and a thread's chat a herdr-core tab once opened (`core_terminals/t3.rs`).
Further T3 work belongs at the conversation layer, where transcripts, sending a
turn and approvals can be implemented against the T3 server. The existing
[T3 integration plan](t3-plan.md) describes what the client already supports.

### Remaining work for Herdr-free feature parity

| Feature | Current dependency | Interface needed |
| --- | --- | --- |
| Phone and web terminal control | Phones read, type into, scroll, hold the size of and close Herdr 2 and tmux panes, and split, zoom, rename and close saved Herdr 2 and tmux tabs with Sheprd open or closed (`hub/core/arrange.rs`, `hub/tmux/{pane,arrange}.rs`). Each backend is still reached through its own module, not the terminal traits; layouts live in Sheprd's saved tabs, the core's spaces document and the daemon's own `core-tabs.json` | Use the terminal traits for the screen, driving lease, input and scrollback. Give shared layout storage its own revisioned read/write interface. A daemon-owned layout for tmux terminals no saved tab holds yet. |
| Teleport | `sheprd-remote/src/teleport/terminals.rs` routes each app tab's terminal to herdr-core or the host's tmux server by its ID; the review picks each tab's destination backend (`job/plan.rs`); the source retires only after the destination shows the resumed session and the app records the arrival | tmux reports no agent session or turn state: only Claude Code's process record proves a tmux agent idle or resumed, so other agents hand off there (the note counts once its size settles). Neither backend offers an atomic session-bound stop. |
| Fan-out and orchestrator | `sheprd-remote/src/work/owned_agent` starts agents with an atomic ownership label and checks it, the saved launch and the live foreground process before messaging or ending one, through `core_cli` on any scriptable host, so Herdr 2 lanes and runs work on SSH, cloud and WSL hosts too. With tmux selected they still run in herdr-core | A tmux implementation needs a readiness and foreground-identity signal for an agent's own command line; tmux reports only the program's name, and only Sheprd chats publish status. Chat lanes would also need chat-aware recovery (the saved `sheprd-acp` argv and endpoint) and endpoint-based messaging. |
| Scheduled automations | `sheprd-automate/src/drive.rs` follows the desktop's `terminal_backend` on the same host unless `config.toml` sets `terminals`, and drives Herdr 1, herdr-core or tmux; each step and agent row records its backend | On tmux, terminal-mode agent steps are refused for the same missing readiness signal; chat-mode steps run. Remote hosts follow their own desktop settings file only when one exists there. |
| Converting an existing CLI agent into a chat | Herdr 2: `sheprd-core-client/src/convert.rs` verifies the current process and its recorded conversation. tmux: `sheprd-tmux/src/convert.rs` checks the job in front of the pane's shell, its PID and birth, and Claude's own record of that process | Claude converts on tmux. Codex, Copilot and OpenCode need a per-pane turn-status reporter for tmux before Sheprd may interrupt one. |
| Agent notes and remote browser requests | Replies go through the owning backend: Herdr 1 tokens, the control socket for local Herdr 2 and tmux, and terminal labels for remote Herdr 2 (open, reload, feedback, ack). Remote tmux panes have no route; notes for a remote Herdr 2 or tmux plain agent wait for `feedback` instead of being typed | Verify that the same agent still owns the receiving pane (today: agent name for local Herdr 2, daemon boot for Herdr 1, nothing for remote Herdr 2 or tmux), and a remote tmux request channel. |
| Recovery after only a tmux chat's helper is lost | A pane whose helper exits while its server runs shows as ended; recovery covers reboots and stopped servers | Treat a nonzero helper exit in a live server as loss, as herdr-core's kept terminals do, with the same guard against a running agent. |
| Inline images in Herdr 2 and tmux panes | The driving Herdr 2 view answers kitty `a=q` checks that herdr-core hands it. herdr-core leaves the pty's pixel size at zero and repaints no images on attach; tmux answers terminal queries itself | The core sets the pty's pixel size from the viewer's cell size and repaints kept images to a new viewer. tmux has no route for a viewer's answers, so detection there stays unsupported. |
| Personal tmux servers | The desktop lists Sheprd's dedicated server | Moonmux demonstrates read-only discovery on other sockets. External pane identities need the host, server lifetime and pane ID, and explicit ownership before a destructive operation. |

## Where it stands

| Layer | Herdr 1 | herdr-core | tmux |
| --- | --- | --- | --- |
| Terminals (`sheprd-backend`) | Not implemented; `sheprd-client` talks to the daemon | `CoreBackend` | `sheprd_tmux::Tmux` implements the same lifecycle and attached-view traits as `CoreBackend` |
| Tab and pane layout | The daemon's snapshot | `sheprd_session::panes`, saved with the tab | The same saved pane tree, scoped to the desktop |
| Workspaces | The daemon's snapshot | Kept by the app beside its tabs (`browser-tabs.json`'s `workspaces`, read by `SavedTabs::workspaces`), under the scope of the host whose core runs them (this computer, or a saved SSH, cloud, or WSL host), listed after Herdr 1's, except that the sidebar lays out both as one list, so a kept worktree nests under its repository's Herdr 1 checkout and the reverse (`Sessions::merged`), and on this computer a repository's linked worktrees from both list in the order they were made, by their `.git` file's time, each keeper's own order kept (`session_model::Births`). Dragging a row reorders both keepers' rows as one list: each keeper gets the move its own rows make, and the list's order is saved on this computer (`browser-tabs.json`'s `mixed`, by scope) to interleave the two by (`session_model::Order`); with no Herdr 1 installed, the first is `core_terminals::WORKSPACE`. A terminal started outside the app for a workspace, as by a phone, carries `sheprd_session::WORKSPACE_LABEL` and gets a tab there (`core_terminals::adopt`) | Kept by the desktop, including a local Home workspace when Herdr is absent |
| Agents | The daemon's snapshot | `TerminalInfo::agent`, per terminal; which agent by `sheprd_core_client::agent_kind` | Sheprd chats publish agent status, title and endpoint in their tmux session. Other programs expose their foreground command |
| Commands | 43 `sheprd_client::Method` variants | Handled per feature in `core_terminals` | The terminal worker handles input, history and resizing. The adapter handles listing, spawning and closing |
| `Session` | `session_model::of_snapshot`, cached per snapshot in `LiveState::session` | `Session::core`, rebuilt on the window tick from the app's tabs and the core's terminals | The app builds the same kept-workspace session from saved tabs and its tmux inventory |

`sheprd-session` holds what is already shared: the pane tree, the reader of the
app's saved tabs, which the remote control daemon used to parse as untyped JSON,
and `Session`: workspaces, their tabs, and agents, each workspace marked with the
`Keeper` that carries out what is asked of it. A test in the app reads what the
app saves through the saved tabs reader, so the two cannot drift apart.

`SheprdWindow::sessions` gives a host's sessions together: Herdr 1's, and the
one over herdr-core, on this computer and on each saved host whose workspaces
the app keeps. Readers walk both, so a reader moved onto
it lists Herdr 2 work beside Herdr 1's.

| Reader | On `Session` |
| --- | --- |
| Devices overview: counts, agent lines, search | Yes |
| Sidebar workspace rows, rail, search, reorder, previous and next workspace | Yes |
| Window title | Yes |
| Tab strip | Herdr 1's tabs only while its workspace is in front (`herdr_workspace_in_front`) |
| Palette Go To and jump list | Kept workspaces added beside Herdr 1's rows |
| Workspace menu | Kept workspaces: rename, close, a note once Git names the checkout, new and deleted worktrees, which the app makes with Git (`sheprd_remote::work`), fan-out, and worktree scripts, which run in herdr-core tabs (`worktree_scripts::kept`) |
| Fan-out, smart dispatch, orchestrator | Kept workspaces on this computer and on connected SSH, cloud and WSL hosts (`dispatch_keeps`): Git makes the worktree, fan-out and orchestrator agents start in a labelled herdr-core terminal (`sheprd_remote::work::owned_agent`), and the app keeps a workspace for each checkout. With tmux selected, smart dispatch opens tmux tabs while fan-out and orchestrator agents stay in herdr-core; orchestrator chat dispatch needs local Herdr 1 |
| Merged cleanup | Kept linked checkouts whose cached pull request merged (`merged_cleanup::kept`), with host-scoped repository, branch, HEAD, dirty-state and archive-script revalidation; PR discovery is still limited to the origins supported by the GitHub cache |
| Git status, pull request prefetch, worktree rule, notes | Kept workspaces whose folder Git names (`core_terminals::checkouts`) |
| Agent checkpoints | Yes: `sheprd_vcs::checkpoint::Checkpoints::observe` takes a `Session`; Herdr 2's is watched as its own endpoint |
| Mods state: workspaces, agents, focus | Yes |

herdr-core reports no Git facts, so the app asks Git for each kept workspace's
folder on a worker (`sheprd_vcs::git::identity`): its branch, its repository's
common directory as the worktree key, and whether it is a linked worktree.
An unnamed root space follows its first terminal's live folder, using the
checkout's top-level folder inside Git and `~` for the home directory, as
Herdr does. The lookup runs on that terminal's host in the same background
worker, which also caches that host's home directory. The last reported folder
keeps naming a space during a disconnect; it does not make cached agent status
current. Explicit names and linked worktree names stay fixed. The same first
terminal's live folder drives new terminals and chats, Git/PR metadata, and
upstream counts. Its last folder is persisted through last-terminal closure
and restart; persistence never replaces the saved label with a basename.

Remote kept workspaces read their Git identity on their own SSH, cloud or WSL
host and keep separate metadata caches, even when paths coincide. Worktree
creation, opening, deletion and setup/run/archive scripts use that same route.
Archive terminal completion is scoped to its core; switching devices cannot
turn another core's exit into permission to delete a checkout.

The app still reads `ClientShell*` types directly in about 67 files. That is the
work left.

## Moving the app onto it

Move one reader at a time, in separate pull requests, so parallel work conflicts
as little as possible:

1. Add `Session` to `sheprd-session`: workspaces, tabs, and agents as domain
   types, built from a `ClientShellSnapshot` in the app (`session_model`)
   rather than through a new dependency here; a `From` impl would need one,
   as both types are foreign to the app. It is a model, not a mirror of the wire types: only what
   features read, and nothing the daemon's protocol alone needs.
2. Keep it next to `LiveState::snapshot`, built once when a snapshot lands, so
   render paths stay thin and revision fencing stays where it is.
3. Move readers that only list things first: the overview, then the sidebar's
   workspace rows, the tab strip, and the palette.
4. Move commands last. Each becomes an intent the backend carries out or
   refuses, so a backend without the capability says so instead of failing late.
5. Build a `Session` from herdr-core: several workspaces, saved by the app. This
   replaces `core_terminals::WORKSPACE` and is what the default flip in the
   Herdr 2 rollout waits on. Done: a new workspace is the app's with Herdr 2
   chosen for new terminals or with no Herdr 1 installed. A kept workspace in
   front (`SheprdWindow::kept_in_front`) is the window's workspace whatever
   Herdr 1 focuses, and choosing anything of Herdr 1's hands the front back.

## Decisions

- Herdr 2 workspaces and their tabs live in the core's `sheprd.spaces`
  document (`docs/shared-spaces-plan.md`), so every computer and phone showing
  a core lists the same ones. The app's saved tabs stand in for it until any
  client writes it.
- Sheprd's tabs win, on the phone and the desktop alike. The Herdr desktop
  app's `herdr-app` document lists what they do not hold, so a terminal in both
  stays in Sheprd's tab and its split. Both read it with
  `sheprd_session::herdr_app`. The desktop shows its spaces after the
  workspaces it keeps, for this run only: they are never saved or written to
  `sheprd.spaces`. Closing one hides it until Herdr drops it, and its
  terminals keep running. A new tab or split in one is refused, because Herdr
  would never list the new terminal.
- No daemon of our own. Add one only for something that must run while the app
  is closed and that neither `doc.*` nor `sheprd-automate` can hold.
