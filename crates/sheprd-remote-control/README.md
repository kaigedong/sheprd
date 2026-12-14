# Remote control daemon

`sheprd-remote-control` serves this machine's `sheprd-acp` chats to paired phones over
HTTPS: a mobile web app (installable as a PWA) that lists workspaces, follows
chats, answers agent questions, and receives push notifications. The plan is
`docs/remote-control-plan.md`.

The daemon is a user service that Sheprd installs when Remote control is
turned on, and it keeps running when the app quits. It never stops or
upgrades a Herdr daemon, and starts only herdr-core, only on a machine
without Herdr 1 (below).

[Bots](../../docs/bots.md) adds private profile operations for paired phones and a separate signed text-only API for invited devices.

## Workspace Git

[Git from Changes](../../docs/mobile-git.md) describes checkout claims,
paired requests, operation receipts and the separate `--github-publish`
permission. Enabling GitHub CLI reads alone never enables publishing.

## Single-chat moves

[Continue on another computer](../../docs/chat-continuation.md) describes the authenticated chat move API, fleet transfer, limits and recovery.

## Recording a live screen

Open a live VM, Android device or host display in a chat and tap **Record**.
On iOS, use the circle button. Tap **Stop** to save a silent video on the
device you are watching from. No screen or camera permission is needed on
that device. Only the streamed picture enters the clip.

- On iOS, the share menu in a live viewer lists the app’s recordings by date.
  Pick a recording and use **Save to Files** to export it.
- On Android, look in **Downloads → Sheprd**.
- On the web, the browser downloads an MP4 or, where needed, a WebM.
  Recording requires canvas capture and MediaRecorder. Keep the page open
  until the download starts. The browser stops at ten minutes or about 96 MiB.

Phone apps save Motion JPEG MP4, with a limit of one hour or 36,000 frames.
They keep the preview quality and size at the start of the recording. The
phone and web viewers receive snapshots, so their recordings follow that
slower cadence, including Eco and On action modes. Pausing, closing the
viewer, switching targets, backgrounding or a stream error ends the clip.
For higher frame rates use the [desktop viewer](../sheprd-gpui/README.md#recording-a-live-screen).

## Herdr 1 sessions

With the optional `tmux` feature, the service also discovers managed local
tmux chats and serves their private ACP endpoints to paired phone and web
clients. Choosing tmux in the host's desktop settings sends new chats there.
When the service starts after a host reboot, it resumes up to 64 chats with a saved
provider session even while the desktop is closed. Install a tmux-enabled
`sheprd-acp` alongside the service. Raw terminal control still requires Herdr.

The daemon follows the Herdr 1 session at `--herdr-socket` (discovered when
absent) and every other running session of this user's installation
(`herdr --session NAME`, under `sessions/` in Herdr's configuration
directory), so a computer that runs only named sessions still shows phones
all of them. The installation is the one that socket is in, as the desktop
resolved it, since the service's environment may lack the shell's
`XDG_CONFIG_HOME`. Sessions are listed again every 30 seconds: one started or
stopped later is followed or let go without a restart. A named session's
workspace, tab, and pane ids carry `herdr:NAME:`, and its requests go to its
own API socket. The session at `--herdr-socket` keeps its ids, and desktop
pull request data is matched against it. A new workspace goes to that
session, or to the alphabetically first named session that answers when it
does not.

A socket outside such an installation (a sandbox's, or a development
daemon's) keeps the daemon to that one session: no other is followed. Chats
are bounded across all sessions, the primary's first and then by name.

Each workspace names the session it is in (`session` in `/api/v2/home`):
`default` for the root session, `NAME` for a named one, by where its socket
is in the installation; Herdr 2 workspaces name none. The phone's Workspaces
tab lists a computer's repositories under each session's name when more than
one session has workspaces, and as before otherwise. A new worktree started
from a repository there names its session, and opens in it.

herdr-core reports no branch or repository, so the core's worker reads each
Herdr 2 workspace's from its folder with Git (cached for five seconds), as
Herdr does: the repository is keyed by its common Git folder, which its linked
worktrees share, and named after it. The phone then lists Herdr 2 workspaces
under their repository and branch beside Herdr 1's. The group of terminals no
tab holds has no one folder, and stays apart.

Pairing a phone gives it this computer, not one session: a paired phone can
read and type into every session the daemon follows, including one started
after it was paired.

## Herdr 2 terminals

The daemon lists terminals from both Herdr 1 and a running herdr-core.
The managed service receives the socket and session resolved by the desktop,
so it joins the same core even when its service environment differs.
A foreground daemon discovers herdr-core through
`HC_SOCKET`, the core's configured socket, or its default session socket.
`HC_SESSION` selects the session. Explicit `--core-socket PATH --core-session NAME`
arguments override discovery. Remote control joins an existing core. When
no core answers and Herdr 1 neither answers nor is installed (no `herdr`
beside the daemon, in `~/.herdr/bin`, `~/.cargo/bin`, `~/.local/bin`, or on
`PATH`), a phone opening its home view, or asking for a new tab, chat, or
workspace, runs `herdr-core server start --json` from those folders first,
as on a cloud machine set up with only the pinned core. A failed start is
tried again from a view at most once a minute, and new work reports why it
failed. A core with nothing in it, and nothing else answering, lists an
empty **Herdr 2** workspace in the home folder, so a phone can start a chat
or offer that folder for a new workspace. Where Herdr 1 is installed, moving to Herdr 2 stays
the user's choice. Choosing Herdr 2 in New Workspace can start it.

Herdr 1 workspaces and chats keep their existing behavior.

When the Herdr desktop app's `herdr-app` document exists in the core,
the phone shows its local spaces in document order, with their tabs and
split panes. Named spaces keep their names. Unnamed spaces use the first
terminal's current repository or folder, with `~` for home, and are listed
under that folder's checkout; a phone's new tab or worktree there starts
from it. Spaces from
other machines are omitted. A terminal Sheprd's own tabs hold stays in that
tab and its split, even when a space holds it too. Unlisted terminals stay in
**Herdr 2**.
The worker reads the document after a terminal or document changes and at
least every 3 seconds, and parses it only when its version changes. It accepts at most 1 MiB,
256 spaces and tabs, and 16 terminal panes per tab within 16 tree levels.
A malformed or oversized document falls back to Sheprd's saved tabs.

Once any client has written the core's shared workspaces document,
`sheprd.spaces` (`docs/shared-spaces-plan.md`), the workspaces Sheprd keeps
for Herdr 2 and their tabs come from it instead of `browser-tabs.json`, so
every computer and phone showing the core lists the same ones. A tab of the
document is `core:tab:` and its document id. While the document was never
written (version 0), or does not read, the saved tabs below stand in for it,
with their numeric tab ids.

Without a valid `herdr-app` document, Herdr 2 tabs in Sheprd's kept tabs keep
their workspace and split membership. The file is read beside the explicit
remote `--state-dir`
(for example, `gpui/browser-tabs.json` beside `gpui/remote`), using the
desktop state context instead of the service environment. The daemon reads Herdr 1 tabs for its primary
socket and the named local sessions it follows. A named session keeps its
own workspace IDs and saved tab scope when the phone renames or splits a tab.
This keeps a phone-created chat under its project after desktop adoption. The workspaces Sheprd keeps for
Herdr 2 terminals in the same file come first, in the user's order, with
their names and folders, even before they hold a tab. A tab or chat a phone
starts in a workspace is labelled with it (`sheprd.workspace`): the daemon
lists it there at once, and Sheprd gives it a tab of its own there. A new
workspace a phone starts on Herdr 2 is labelled with its folder
(`sheprd.new_workspace`): it is listed apart, named for that folder, until
Sheprd keeps a workspace there and puts the chat in it.
Other core terminals appear in a **Herdr 2** workspace, including terminals
created by `hc` and the desktop's shell when Herdr 1 is absent. Status comes
from the core's terminal records. The phone reports **Herdr not running**
only when neither source answers.

Renaming a Herdr 2 tab, a chat or terminal pane in one, or a workspace
Sheprd keeps for Herdr 2 goes to Sheprd too, which names it as its own
menus do; the daemon then shows the names Sheprd saved with the tab.

A phone opens a Herdr 2 pane through the same screen and input endpoints
as a Herdr 1 pane. The server uses `sheprd-terminal` to emulate raw core
output and sends complete ANSI screens through the existing stream.
Keys and pastes use the terminal's current modes, including bracketed paste.
The pane opens as an observer at its current dimensions, so watching changes
nothing on the desktop. The first key or paste takes the driver's role at the
terminal's current size. A view sized to the phone holds the terminal at the
phone's size by taking the driver's role at it; when the view closes the pane
observes again, and the core sizes the terminal back to its previous driver,
as Herdr 1 does when a direct attach drops. The latest phone's size wins.
Each screen keeps 1,000 lines of history, painted by the core when the pane is
first opened, which the web app reads back and the native app scrolls through.
A phone closes a Herdr 2 pane, or a tab with every pane in it, chats
included, as closing a Herdr 1 tab does.

Sheprd keeps a Herdr 2 tab's layout with the tab. While the desktop reports
itself open, a phone's split, zoom, rename, or close of a saved tab is routed
through `control::layout` to its window. A split is answered once its shell is
in the tab and refused as busy while another terminal is starting. With the
desktop closed, `hub::core::arrange` writes the change to the shared
document as `sheprd_session::spaces` edits, made again over another
client's write that landed first, or edits that tab in the saved tabs file
while the document was never written; Sheprd reads the layout when it
starts. A document tab no saved tab of the running desktop holds is changed
in the document directly. With the desktop closed and the document written,
closing a kept workspace ends its terminals and forgets it, and deleting its
linked worktree runs `git worktree remove` without `--force`, so a checkout
with changes stays, and keeps the branch. A phone's new workspace or
worktree is written to the document with its first tab, titled with the
agent's name, joining a kept workspace in the same folder; its terminal
keeps the `sheprd.new_workspace` label for desktops of earlier versions. Tabs outside Sheprd's saved layout use
the remote daemon's own persisted layout and can also be split, zoomed and
renamed. Tabs from the Herdr desktop app's `herdr-app` document remain owned by
that app and cannot be rearranged here. Closing ends the named terminals.
Native and web routes use the same arrangement fallback; a stale desktop-open
report can still route a request to a desktop that no longer answers.
The daemon keeps at most 16 shared core attachments and releases each after
30 seconds without a screen read or input request, unless a phone holds it at
its size. When all 16 are held, the one idle longest gives way to a new pane if
it has been idle for 5 seconds.

Native New Workspace clients use `GET /api/v2/new` to list available
`backends` (desktop worktree names) and `terminals` (installed terminal
agents). Both creation routes accept an optional `backend`. An explicit
choice overrides the host preference and repository owner. Herdr 2 can
start the local core for this request. Only Herdr 1 accepts a session.
With `opens: "shell"`, optional `terminal` names an installed agent.
T3 Code requires a paired host and launches its own chat. The phone keeps
the choice in the existing recent-workspace record after creation.

`GET /api/v2/new/sources` includes `bases` with HEAD and up to 300 local
branch tips. A new branch can use the displayed full commit ID as `base`.
Checking out an existing branch keeps its current tip.

Without an explicit choice, a repository already open in Herdr 1 keeps
its worktrees there. Other new work follows the host preference and the
available daemons. Herdr 1 terminals stay listed
and keep working, and a failure is shown rather than retried on Herdr 1. New
work carries workspace labels so it appears in the selected workspace or a new
workspace for its folder. For a new chat on a branch, the daemon creates the Git
worktree itself (`hub::core::create::Source::open_worktree`), then starts the
chat there. A failed start removes the checkout only when it is certain that
nothing started; an ambiguous failure retains it. Without a core, new work goes
to Herdr 1.

This is not full backend parity. External app-owned layouts, standalone GitHub
checks and chat-process recovery have separate limitations. The repository's
[acceptance matrix](../../docs/herdr2-acceptance.md) tracks source evidence and
pending runtime checks; an implementation entry is not a native test result.

Phone-created shells recover in place after program loss. Chats do not: if
`sheprd-acp` is lost, the terminal finishes rather than recovering as a shell
that still carries an unavailable chat endpoint label.

## Control protocol

`control` is the wire between Sheprd and the daemon: one request and one
response per connection, as length-prefixed JSON frames
(`sheprd_chat_protocol::write_frame`) over a private endpoint at
`control::address(state_dir)`. Sheprd depends on this crate with
`default-features = false`, which leaves out the server and Tokio, and calls
`control::request` from a background thread.

## Relays

With `[remote] relays = ["https://relay.example.org"]` (`--relay URL`), the
daemon listens on each relay over QUIC (`relay`), so a paired phone reaches
it from any network (`docs/relay-plan.md`). Its route key and tunnel keys
live in `STATE_DIR/relay/` (0600). A signed-in phone reads
`GET /api/relay` (the route, the relays, and the tunnel identity to pin)
and sends its own keys with `POST /api/relay` (`{dial, tunnel}`, base64url),
over a path it already trusts. Each listener names the dial keys of devices
that sent them, again whenever one does or a device is revoked; each dial
runs the end-to-end tunnel (`sheprd-tunnel`) admitting only a paired
device's tunnel key, then serves the same router over it with hyper, the
device's own private address standing in for a peer address. Inside, the
phone still signs in with its device key and a bearer token. The relay's
QUIC pin is read from its `/v1/info` over HTTPS. `sheprd remote status`
shows each relay's state.

Sheprd on another computer shares its relays with this one by running
`sheprd-remote-control relays --offer` over SSH (`control::relays`): each
computer's list replaces what it shared before, is kept in
`STATE_DIR/relay/shared.json`, and is listened on at once beside this
computer's own `[remote] relays`, which it never changes. When the daemon
does not answer, the command writes the file itself; the daemon builds each
change on the file and reads it again every minute, so no offer is lost.

A private relay admits only computers presenting its operator's listen
token. Sheprd keeps this computer's tokens in `STATE_DIR/relay/tokens.json`
(`app::relay_tokens`, mode 0600), never in the config, and sends the
daemon `RelayTokens` to read them again; a listener whose token changed
reconnects with the new one. An offer may carry `tokens`, keyed by relay,
so the user's other computers listen on the private relays shared with
them; those are kept with the shared relays and dropped with them. An
older daemon ignores the field. `sheprd remote status` says, per relay,
whether it is listened on with a token (`token`), never the token.

Bluetooth pairing works from another network: the sealed nearby offer
also carries `relay` (the same fields as `GET /api/relay`), revealing it
opens a one-dial pairing key on each relay derived from the offer's
token, and a dial with that key runs the tunnel's pairing handshake, so
the phone can claim with no shared network. A claim may carry
`relay: {dial, tunnel}`, stored with the device on Allow.

## Pairing and authentication

`auth` (server only) holds the pairing the desktop dialog opens, the paired
devices in `devices.json` (0600, replaced atomically), challenge-signed
sessions, and per-address rate limits. It is synchronous and takes every time
as milliseconds since the Unix epoch, so the server calls it under a mutex and
tests pass explicit times.

### Updating from a phone

`POST /api/v2/update` asks Sheprd to update, and this daemon only relays
(`control::app_update`). Sheprd sends `AppUpdate` with each poll while a window
runs its updater, and the answer hands it a phone's request, which its updater
carries out up to the restart. Each report names the app's process, and a
request goes only to the run a phone saw, so it cannot update unseen an app
reopened later, however soon. Without a report for 15 seconds the app counts as
closed and a request is refused. A machine with no app open
cannot update from a phone.

### Other machines

Allowing a phone also pairs it directly with the SSH and cloud machines Herdr
UI connects to (`control::hosts`, `auth::links`). This daemon only relays.
Sheprd names the machines with `Hosts`, and the desktop's `Approve` lists
the ticked ones. The phone sends one new key per machine to
`POST /api/v2/hosts/{host}/pair`. Sheprd takes each request
(`HostPairings`) and reports back (`HostPaired`). Revoking a phone owes each
machine a revocation, kept in `host-revokes.json` until Sheprd clears it.

On a machine, Sheprd runs `sheprd-remote-control enroll` over SSH, which
`app::enroll` implements. It takes the phone's key and this computer's name
on stdin. No APNs key travels: every computer notifies the phone through the
push relay. An older Sheprd's `apns` field is ignored, and a key an earlier
enroll copied to `STATE_DIR/apns/` is left there unused, since the machine
cannot tell it from one its owner put there. It installs the user service unless one is installed, turns
on `[remote]` in that machine's Sheprd settings when there are any, and
asks the running daemon to add the phone (`Enroll`). Then it prints the
machine's fingerprint and addresses. `sheprd-remote-control revoke --device ID`
undoes it.

A phone also gets its relay keys to a computer it cannot reach through
one it can (`control::host_relay`, `auth::host_relays`). It signs fresh
keys with the device key it holds for the far computer and posts them to
`POST /api/v2/hosts/relay` on the near one, posting the same request again
to read where it stands. Sheprd takes each request (`HostRelays`) and runs
`sheprd-remote-control relay-enroll` over SSH, first on the machine the
phone's pairing names, then on every other one, without installing it
anywhere. The machine whose fingerprint the request names checks the
signature against the phone's own key, keeps the keys, and answers with its
relays, signed with its CA key over the request and the answer
(`RelayEnroll`). Sheprd passes over an answer whose certificate does not
hash to the request's fingerprint or whose signature does not check out,
and reports the first one that does (`HostRelayed`); this daemon and the
phone check it again. Because
the phone signs, the near computer cannot attach keys to a device it does
not hold, and this works for a computer the phone paired directly too.

Another computer's Sheprd can pair the way a phone does, over Bluetooth,
when the two share no network (`docs/relay-plan.md`, Adding a nearby
Sheprd from another network). `sheprd-remote-control desktop-pair` runs
the phone's side of the code exchange, with Sheprd carrying its frames on
stdio, then claims through this computer's relays with an `ssh-ed25519`
key. On Allow, this daemon adds that key to `~/.ssh/authorized_keys`,
restricted to loopback and marked with the device's ID (`ssh_access`), and
splices that device's relay sessions to the local SSH server instead of
serving it the API. Revoking the device removes the line. `relay-connect`
is the `ProxyCommand` the adding side's `ssh` runs.

The pairing QR prefers a Tailscale address when one is available, then a LAN
address. The desktop dialog highlights the Tailscale connection and reveals
alternatives under **Other addresses**. Each address names its interfaces on
the daemon's host (for example `utun12`, `en0`, or `bridge100`), with a network
label and reachability guidance. A private IP alone does not identify Wi-Fi
versus Ethernet, and a CGNAT address alone does not prove Tailscale. Unknown
interfaces, including those from older daemons, are labelled unavailable.
After a development rebuild, restart the background daemon in Settings >
Remote control and reopen pairing to get the new metadata. An older daemon's
offer shows this instruction in the dialog; rebuilding the GUI alone does not
replace an already-running daemon.
The same metadata is included in `remote status` and its JSON output.
The desktop dialog lets you select any advertised HTTPS address and
keeps that choice when the QR token refreshes. Use Up/Down to select an address
with the keyboard, or Home/End to select the first/last; the selected row stays
visible, automatically revealing alternatives. Right/Left expand/collapse the
other addresses without changing the selection. Escape closes the dialog. For pairing across networks,
connect both devices to the same Tailscale network and allow access to the
remote-control port (7443 by default). Local addresses still work on the same
network. Pair and install the phone app from the stable Tailscale address to
avoid tying its browser origin to temporary Wi-Fi. Bluetooth is not used.

The native pairing dialog, shown with synthetic addresses and an inactive QR:

| Light | Dark |
| --- | --- |
| ![Tailscale-first pairing](../../docs/screenshots/remote-pairing-light.png) | ![Selected IPv6 address with alternatives collapsed](../../docs/screenshots/remote-pairing-dark.png) |

[Expanded alternatives in a narrow native window](../../docs/screenshots/remote-pairing-narrow.png).

### Fleet

A person's computers and phones form one fleet (`docs/relay-plan.md`,
Fleet), so a host added on one reaches every other. `control::fleet`
holds its signed log, without the `server` feature so Sheprd shares it:
operations signed with each member's own P-256 key, linked by hash to
the ones their signer had seen, and the state they compute, the same on
every member whatever order they arrived in. A removal voids what the
removed member signed without having seen it, and every conflict
resolves to the safer side. The iOS app's Swift copy
(`SheprdRemoteCore/Fleet`) is checked against the vectors its tests
write.

The daemon's part is `crate::fleet`: its fleet key and copy of the log
in `STATE_DIR/fleet`, what Sheprd asks over the control socket
(`Request::Fleet`), and what the log grants. As a host, this computer
gives each computer member allowed on it an `authorized_keys` line
tagged `sheprd-fleet:FLEET:MEMBER`, restricted to loopback, names its
dial key on the relays, and splices its tunnel to SSH; as a member, it
keeps a relay record for each fleet host it may reach. `fleet apply`
and `fleet bundle` are the halves Sheprd on another computer runs here
over SSH, and `fleet checkpoint` compacts and prunes the log on demand
(online through the daemon, or offline under the fleet lock). Live
computer members also checkpoint and prune automatically before signing
when the log nears or hits its operation bounds and proactively on
background ticks, and `fleet apply` / `POST /api/v2/fleet/sync` carry the
pruned checkpoint snapshot to peers whose heads predate the root.
Removals pass from daemon to daemon inside the relay tunnel,
so they land while every Sheprd window is shut; a removal whose history
has not arrived cuts its target off at once.

Phones reach the fleet through any member daemon they are paired with.
Every call needs a paired device's session:

| Call | What it does | Bounds |
| --- | --- | --- |
| `GET /api/v2/fleet?member=ID` | The fleet as this computer sees it (`View`) and its heads. For `ID`, a live member, also the fleet, sequence number, and parents its next operation signs on, the hosts it linked with each one's latest record, its CA's certificate, and its signature (`routes`), which the phone checks against the host id, and where hosts take direct connections. A computer in no fleet answers only empty heads. | The fleet's own bounds |
| `POST /api/v2/fleet/sync` | `{heads, ops}` as `fleet apply` takes them: the operations are checked like any member's, and the answer (`Applied`) carries what the phone lacks. A removal floods the fleet at once. A computer in no fleet refuses (409) rather than joining one. | 64 operations, 256 KiB decoded, 64 heads |
| `POST /api/v2/fleet/join` | `{bundle, signature}`: a phone's bundle and its signature over the fleet id and the bundle. It is kept in memory for Sheprd to list (`Ask::Joins`) and admit with `Ask::Admit` after a person's approval; nothing admits it here. | 8 at once, one per device, 10 minutes |

`fleet::links` follows the log: a live phone member's `Link` for this
computer's own host makes its key a paired device here, for the API
only (no SSH, GitHub sharing off), with the dial and tunnel keys of the
phone's own bundle as its relay keys unless another device or member
holds them (`Devices` keeps each relay key on one record and refuses
every clash), named `fleet-` and 16 bytes of the key's hash so the
phone knows its id. It goes when the phone is removed or links another key; one
revoked here by hand stays revoked.

## Workspace pull requests and titles

Mobile workspace headers show the PR number and the same readiness/lifecycle
tone as the desktop: green for ready, yellow for pending checks/review, orange
for blocked/behind, red for attention, purple for merged, and muted for drafts
or unknown state. Tapping the badge opens its PR.

By default, Sheprd publishes its PR cache through the private control socket.
Standalone reads require explicit permission **on each computer**:

1. Sign in with `gh auth login` on that computer as the user running the
   remote-control service. For least privilege, use a repository-scoped token
   granting read access to pull requests, checks/statuses, metadata and Actions
   logs for the repositories to expose. Repository/SSO restrictions still apply.
2. Set `github_cli = true` under `[remote]` in that computer's Sheprd settings,
   then apply/restart its remote-control service. For a foreground daemon, pass
   `sheprd-remote-control serve --state-dir DIR --github-cli` instead.

This authorizes every paired phone to read PR information for the workspaces
that computer lists. A paired SSH/cloud machine uses **its own** `gh` sign-in;
enrollment does not copy the desktop's GitHub credential or enable this option.
The daemon reads `gh auth token --hostname github.com` through the existing
bounded credential reader. These reads never save the token or send it to a
phone. Lending a sign-in to the iPhone app (`GET /api/v2/github/token`) is a
separate, per-device choice, the **Share GitHub sign-in** switch, and does
not depend on this option (`docs/ios-github-plan.md`).
Remove the option and restart the service to disable standalone reads; `gh auth
logout` revokes use of the CLI sign-in after cached answers expire.

When enabled, the daemon owns badges, checks and failing Actions log reads even
with Sheprd closed, including saved and daemon-owned Herdr 2 workspaces. Its
worker asks local Git to identify the checkout and uses the shared GitHub PR
lookup and log reader. Successful absence of a PR is distinct from missing
sign-in, denied scope, offline/error and throttled reads. The iOS Changes screen
asks without requiring an existing badge and displays failures and whether
standalone reads were enabled (`github` in `/api/v2/home`). Older daemons leave
that capability out.

In the mobile web app, each workspace's **Checks** link opens the authenticated
check list even before a PR badge is available. Failed Actions jobs offer
**Read failing log**; errors stay visible with Refresh/Retry. Log excerpts are
escaped text, and the service worker caches only the app shell, never checks
or logs.

The cache holds at most 128 checkouts for 60 seconds, keyed by folder, branch,
HEAD and a digest of Git's effective configuration (including arbitrary tracked
remotes and includes). Identity is checked again after each completed read,
including log downloads. Only one GitHub read runs at once;
cache misses are paced at two seconds, errors pause the account for a minute,
and rate-limit errors for an hour. Badges prefetch one listed checkout per tick,
so large workspace lists converge incrementally. Logs are offered only for
failed jobs in the workspace's verified PR, bounded by the shared 64 MiB read
limit and 8 KiB excerpt. PR/checks/log failures never become an empty successful
check list. API reads require pairing and reject workspaces absent from the
current host layout. Updates reach open lists through the patch stream; boot,
workspace, directory and branch identities fence badge publication.

Issue-dispatched agents keep explicit issue/PR captions. Old wrapper-only
`pasted_content` titles fall back to useful names on both desktop and phone.

| Light browser preview | Dark browser preview |
| --- | --- |
| ![PR numbers and status colors](../../docs/screenshots/remote-pr-badges-light.png) | ![PR numbers and status colors in dark mode](../../docs/screenshots/remote-pr-badges-dark.png) |

## Saved certificates and Home Screen pairing

The CA, its key, and server certificates/keys live in the daemon's persistent
`STATE_DIR/tls/` directory (`ca.pem`, `ca-key.pem`, `leaf.pem`, and per-IP
`leaf-ip4-*.pem` / `leaf-ip6-*.pem` files), under Herdr
UI's state directory: for example `~/.local/state/herdr/gpui/remote/tls/`.
Certificate files are private (`0600` on Unix), written
atomically, and reused across ordinary restarts and rebuilds. Each IP has its own
saved server certificate, signed by the same CA: a new LAN IP gets a new leaf
without replacing the Tailscale leaf. Returning IPs reuse their saved certificates.
IP clients normally send no TLS SNI, so the TCP connection's local destination
selects the certificate. DNS names use a separate leaf; custom certificate files
are left alone. Existing shared certificates are migrated without changing the
certificate for any address they still cover. Each leaf renews near its own expiry.
Transient link-local addresses (`169.254.x.x` and `fe80::/10`) are excluded from
pairing discovery so temporary adapters do not rotate a stable connection's certificate.
If a replacement cannot be saved, it is not presented; a running resolver keeps
its existing certificate. Trusting the CA on the phone covers these renewals.

Safari and Home Screen installations have separate storage. Transfer tokens
are single-use and scoped to the browser's current pairing; pairing again
clears an older transfer token. An unpaired Home Screen app can also scan a
fresh desktop pairing code directly, without reinstalling the shortcut.

## Commit signing

A paired phone can sign the commits and tags agents make here
(`docs/remote-signing-plan.md`). Git runs this program as `gpg.ssh.program`:
a first argument of `-Y` is Git asking, and anything but `-Y sign -n git`
goes to the real `ssh-keygen`. `sheprd-acp` sets that in its agents'
environment alone, once a phone has enrolled a key. `signing-key` prints the
key Git should name.

The helper sends the whole object over the control socket (`Request::Signing`)
and polls for the answer. `signing` holds at most 8 requests, only in memory,
and drops one whose helper stops polling. It asks phones by a sealed push and
over `/api/v2/signing/requests`, checks the signature against the enrolled
key and that object, and only then gives it to Git. After 10 minutes of
silence a commit is made unsigned and a tag fails; until a phone next looks,
later commits go unsigned at once. A denial always fails: Git before 2.45
would make such a tag unsigned, so the helper stops it, without the reason. With no enrolled
phone, or no daemon, the helper signs as the person's own Git settings say;
so do requests already waiting when the last phone's key goes.

`STATE_DIR/signing/keys.json` holds the public keys and
`STATE_DIR/signing/audit.jsonl` what was asked and answered, both readable
by the owner only. Any program running as the person can edit the second:
the phone keeps its own log.

## Push notifications

The iOS app opts in per device with `POST /api/apns?pr_ready=true`.
Omitting the flag switches these alerts off. The notifier watches the
existing workspace PR badges. The first observation of each PR is silent,
and a move to Ready sends one sealed alert per head while tracked. No new
GitHub requests are made. Desk holds and the usual alert budget apply.
A held alert is skipped if the PR is gone, no longer ready, or the phone
opted out. There is no Web Push fallback for this iOS preference.

`push` (server feature only) sends Web Push: a VAPID key created once at
`STATE_DIR/push/vapid.pem` (0600), RFC 8291 `aes128gcm` encryption, the
HTTPS post to the phone's push service, the triggers that turn chat changes
into questions, finished turns, and errors, and a per-device throttle. The
service worker receives `push::Message` as JSON.

With excerpt previews, an agent alert leads with the outcome, question or
error. The next line gives the workspace and status, omitting generated
workspace names. A chat finish takes the sentence the agent emphasized or
the first sentence of this turn's reply, falling back to the task title.
Generic previews show only the workspace and status.

Agents in plain terminal tabs, Herdr 1 or Herdr 2, have no transcript, so
`push::terminals` follows their status in the layout on the notifier's
one-second tick. A status counts once it held for two seconds, so detection
flicker and an agent answered at the computer at once push nothing, and what
a pane showed when the daemon first saw it is never announced. Waiting for
the user sends `terminal_asking`, as urgent as a chat's question; finishing a
run sends `terminal_done`. Both open `/term/{pane}` and share the chat tag, so
the badge's clear closes them. The native app gets the same alerts sealed
through APNs, without answer or Reply buttons, and a Live Activity per run
(`apns::terminal`) whose step is the terminal's title.

`POST /api/apns/test` (`web::test_push`) sends the signed-in phone one sealed
alert at once, at high priority, when it asks from Settings: kind `test`, its
own thread, the computer's real badge, and the phone's random id inside the
seal. It goes the way every alert does (`apns::Delivery`, below) and answers
with what the push relay said (`delivered`, `gone`, which also forgets the
handle, `limited`, `refused` with the relay's status, or `unreachable`), 503
when the push relay is off, and 400 when the phone registered no alert
handle. The phone's extension records the id as it opens the alert, so
the app can tell the user whether, and how fast, it arrived.

Each notification decision gets an event id (`push::EventId`) that every
copy of it carries: to each device, held while its owner is near,
coalesced by the throttle, or sent by another way after a failure. The
sealed alert carries it as `event`, and the app's Notification Service
Extension shows a copy it already showed only in place of the first, with
no sound (`Fixtures/notify/repeat.json` holds such copies for both sides'
tests). A copy of one the person already dismissed is taken back moments
later; a build with Apple's notification filtering entitlement drops the
copy outright (`ios/README.md`, Notification filtering).

The app's badge counts agents that want the user (`web::attention`): those
with a question, those Herdr reports blocked, and those that finished and
nobody has opened on a phone or focused in a Herdr client. A background push
moves it when the count changes, and iOS may delay or drop those, so the
number is exact only once the app is open.

### One sender per agent, one notification per chat

A daemon pushes only for its own Herdr session's panes. A herdr-core lists
other machines' spaces beside this one's, and the hub drops them (and any
address with a `/`), so when several linked computers share a core each
agent still has exactly one computer that alerts for it. The notifier's
`own_session` test locks that path from the core's document to the alert.

Pane ids are unique only on one computer, so every identifier a push
service or the phone collapses or groups by is scoped to the computer:

| Identifier | Value |
| --- | --- |
| APNs `apns-collapse-id` | The pairing's scope, `-`, and the chat's tag (`chat-{pane}`); a tag too long for APNs's 64 bytes is digested instead of cut |
| APNs `thread-id` | `scope/pane`; the app's extension replaces it with `AlertKeys.thread(computer:pane:)` once it opens the alert |
| Web Push `Topic` | SHA-256 of the fingerprint and the tag, as 32 base64url characters |

The scope (`apns::alert::scope`) is 16 hex digits of a SHA-256 over the
notify key the phone gave this computer, which the phone makes for each
computer. It is not the CA fingerprint: APNs and the push relay see a
value that tells one phone's computers apart, but that names no computer
and differs for the same computer on another phone. The same pane on two
computers therefore never replaces or groups with the other's
notification, while a newer push for one chat still replaces its older
one. The app opens alerts and routes answers by the sealed `computer`, so
older apps keep working.

### APNs delivery: the push relay, or off

The native app's alerts and Live Activities go out only through the Sheprd
push relay (`apns::Delivery`), chosen at start and logged as `APNs pushes`:

| Mode | When | What travels |
| --- | --- | --- |
| Off | `push_relay = false` (`--no-push-relay`) | Nothing through APNs; `POST /api/apns` answers 503. The native app gets no notifications; alerts go by Web Push only to a browser app that subscribed |
| Push relay | `[remote] push_relay` on (the default) | Through the Sheprd push relay, which holds the app's key (`docs/apns-relay-plan.md`). Every payload is sealed to the phone |

The iOS app has one publisher, so only the push relay holds an APNs key for
it: the daemon reads no key, and never contacts `api.push.apple.com`. An
APNs key an earlier release used, in `STATE_DIR/apns/`, is left on disk and
not read; the daemon logs that it is unused.

The relay reaches handles, which the phone sealed to the relay so this
daemon never sees the token inside. The app registers them with
`POST /api/apns` as `{"handle": "KEYID.BASE64URL", "environment":
"production"}` (`sandbox` for Xcode builds). The answer names the mode,
`"delivery": "push_relay"`, which the app's Settings shows per computer; an
older daemon may answer `own_key`, which the app shows as unknown. The
environment picks one of the two relays compiled in, `push.sheprd.org` and
`push-sandbox.sheprd.org`; no device can name another host.

A phone requests a single Live Activity for overlapping work on this host
with `POST /api/apns?single=true`. Omitting the query selects separate
activities. The authenticated device's registration keeps the preference.
Entering Private ends the phone’s existing cards. Its next registrations carry
a new `epoch` UUID so the host can restart ongoing work on a fresh card.
Older hosts ignore the query, and older phones keep receiving per-pane cards.

A registration that leaves out `push_to_start` or `alert` keeps the one
stored; an explicit `null` clears it (`apns::Update`). The app sends
`{"push_to_start": null, "alert": null, "activities": []}` when its push
relay is turned off, so this daemon drops every handle and pushes nothing
through the push relay again, even when the phone's revocation at the push
relay failed or was refused. Older daemons read the `null` as left out, and
older apps never send it. An app from before the push relay still
registers plain hex tokens: they are accepted and stored, and stored ones
keep loading, so that app keeps registering without errors, but nothing is
ever sent to a token: that app gets no APNs push. The native app holds no
Web Push subscription, so with the push relay off it gets no notifications;
only a browser app the user installed and subscribed gets Web Push.

Through the relay, a Live Activity's `content-state`, and `attributes` on a
start, are each one `sealed` field (`apns::relayed`, info
`sheprd-live-activity-v1`), sealed after the computer's and the phone's
detail choices are applied, to the same notify key alerts use, so a phone
on the relay must register one. Only `event`, `timestamp`,
`attributes-type`, `dismissal-date`, and a fixed "Sheprd" / "New activity"
alert stay readable. Text is cut until the payload fits 4 KB: the earlier
steps first, then the longest text, then the answer buttons with their
permission. `sheprd_apns::RelayClient` takes only a `SealedPush`, which only
sealing builds and which refuses a body with any string that is neither
sealed nor named clear by its builder (the cover, an alert's thread and
collapse id), so plain text cannot reach the relay unnoticed.

A `gone` reply forgets the handle. A stale handle waits for the phone's next registration. When a relay cannot
be reached after its retries, pushes through it, and only it, are dropped
for a minute
(`apns::delivery::OUTAGE_MS`): alerts go by Web Push where the device
subscribed, as any alert the relay did not take does, and activity updates are
dropped rather than queued.

Unpairing a phone revokes its push relay handles at the push relay
(`apns::push_relay_revoke`), so the copies this computer held stop working
before their credentials run out. Every way a device goes counts: Sheprd's
Revoke and `sheprd-remote-control revoke` (both through the running
daemon's control socket), a host replacing a phone it enrolled, the fleet
taking devices away, and `--device-idle-days` expiry. The handles are read from the
device's record just before it goes and queued without waiting, so the
unpair never waits on or fails with the push relay. At most 64 unpaired
devices wait and four revocations run at once, each with the client's own
few tries and none after; while a push relay is out, its revocations are
dropped, and a lost one still ends when its credential does. The log names
no handle or device. Only push relay mode revokes: with `push_relay` turned
off, the daemon makes no connection to the push
relay, and stored handles are kept unused (turning `push_relay` back on
reaches them again without the phone registering); turning off the phone's
own setting is what revokes them then. Handles a phone replaces or drops in
a later registration, such as an ended activity's, are not revoked: the push
relay allows each phone only a few revocations a minute.

`sheprd-remote-control push-status` prints the running daemon's answer to
that request as JSON, or nothing when none answers, so Sheprd on another
computer can show each linked host's push delivery: it runs the verb over
SSH, as it runs `enroll`, without installing anything.

The control socket's `push_status` request (`control::push`) answers with
the mode (`off` or `push_relay`; a daemon from before this said `own_key`
when it sent with its own APNs key, which Sheprd now shows as a mode it
does not know) and how the last alert (a test
push included) and the last Live Activity push went, each with its time
(`apns::Ledger`). It is kept in memory, so a restart, as every change of
mode is, starts it empty, and it names no token, handle, or device. Sheprd
shows it in Settings > Remote control beside the push relay switch, and
`sheprd remote push-status` prints it.

The control socket's `test_push` request (`server::control::test_push`)
sends each phone registered for alerts one sealed test alert, as
`POST /api/apns/test` does for the phone that asks, all at once on the
daemon's runtime, and answers within `control::ASK_WAIT` with the mode and
each phone's name and outcome; one the push relay has not answered by then
counts as `unreachable`. With the push relay off it sends nothing. Sheprd's
Settings > Remote control > Send Test Push and `sheprd remote test-push`
ask it.

## Empty chats

An empty chat opens at its header with the agent's icon and a prompt to start.
Populated chats open at the latest entry; stream updates follow only while the
reader is already at the bottom. The header uses an opaque background and stays
below the status-bar safe area.

![Empty chat in a narrow desktop browser preview](../../docs/screenshots/remote-chat-empty.png)

## Browser controller tests

The phone's scroll-controller regression checks run without browser dependencies:
`node --test scripts/test-remote-chat-scroll.mjs scripts/test-remote-handoff.mjs`
from the repository root.
Node is needed only for these optional checks, not for building the daemon.

## Errors

The crate exports `Error` and `Result<T>`.

## Shared sessions (in development)

The `sharing` module, behind `server`, implements persistent read-only grants,
expiry/revocation, an allowlist transcript projection, a bounded blocking worker,
and a dedicated encrypted relay gateway with a native reference peer. Draft
HTTPS invitations carry anonymous view credentials in the URL fragment and
require an independently trusted relay endpoint to decode. Daemon startup,
owner controls and the browser viewer are still pending. Its owner methods must only run
on the daemon worker after local confirmation; guests get the separate bounded
read schema in `sheprd-chat-protocol::sharing`. See
[implementation progress](../../docs/session-sharing/implementation.md) for the
security boundary, conservative restart behavior, limits and remaining gates.
