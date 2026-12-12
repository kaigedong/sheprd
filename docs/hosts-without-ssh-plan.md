# Plan: Hosts without SSH

A computer added over Bluetooth, or shared through the fleet, is reached
today only through its SSH server: the relay tunnel ends in the host's
`sheprd-remote-control` daemon, which splices a desktop's session to
`127.0.0.1:22` (`crate::ssh_access`, `relay/serve.rs`). When the host's
SSH server is off (Remote Login turned off by hand, or every day by a
management policy), the other computer sees "the host is unreachable" and
can do nothing there.

Phones never use SSH. They reach the same daemon through the same relays and
use its HTTPS API: chats, terminal tabs, workspaces, changes, uploads,
search, usage, and the live socket (`docs/remote-control-plan.md`,
`docs/ios-app-plan.md`). This plan grows that API in two steps:

1. Add to the API what desktops still do over SSH, as typed operations a
   phone can use too.
2. Let a desktop use the API as its fallback when SSH does not answer.

SSH stays the way desktops reach a host, for desktops paired before this
and for new ones. Nothing changes for a desktop that reaches SSH. The API is
only the way in when SSH is not available, and the desktop goes back to SSH
as soon as SSH answers again.

Read `AGENTS.md` first; its rules apply throughout.

## Security model

A management policy that turns SSH off every day is a security control.
Terminals over the API give the same access to the computer that SSH did.
This mode must therefore be at least as hard to get into as SSH, and it
must never be a quiet way around such a policy. Every later section follows
these rules.

### The same keys as SSH

A desktop already reaches the host with two keys: its tunnel key, which the
relay session proves, and the SSH key it logs in with. Sheprd creates that
SSH key at pairing (`desktop/keys.rs`, `ssh_public_key`), and the host has
stored its public half since the claim (`"ssh": { "public_key" }`). The API
way in asks for the same two keys and no new one, so it is exactly as hard
to get into as SSH is today.

- **Tunnel key.** The tunnel handshake proves the desktop's tunnel key and
  pins the host's key, as today.
- **SSH key, as a signature.** To open an API session, the desktop signs:
  - the tunnel's handshake hash;
  - the host's identity;
  - a fresh nonce from the daemon.

  The host checks the signature against the SSH public key it stored for
  that device. For a fleet member, it checks against the SSH key in the
  member's bundle (`fleet/grants.rs`), the key its SSH access already
  trusts.
- **Separate from SSH logins.** The signed bytes start with a fixed
  namespace (`api@sheprd`), framed as SSHSIG (`ssh-keygen -Y sign`) is. An
  API signature can never be taken as an SSH authentication or as a
  signature for anything else, and the reverse.
- **Channel binding.** Because the handshake hash is signed, a signature
  only works on the tunnel it was made on and cannot be replayed.
- **No bearer tokens for desktops.** A desktop's API session is that signed
  tunnel and nothing else. The daemon issues no token that could be
  replayed against the network listener. The API also listens on the
  network (`bind = "all"`), and phone tokens are not tied to their
  transport.

Today both keys sit, unencrypted and private to the user, in Sheprd's state
folder. Whoever can read that folder gets in over SSH today, and so would
get in over the API. Keeping the SSH key in hardware (the Secure Enclave or
a TPM, signing through an agent) would protect both ways in at once. That
is separate work, listed under [Later](#later). Because the signature
follows SSHSIG's framing, an agent can make it once the key lives there.

### Only through the tunnel

The plan adds two kinds of routes, and they are guarded differently.

- **Shared operations** (phase 1: Git writes, files, ports, processes,
  settings, setup) serve phones and desktops alike:
  - Phones use them with the sign-in they have today: TLS and a bearer
    token, over the network or the relay. Phones have no SSH key, and this
    plan does not change how they sign in.
  - A desktop uses them only on its signed tunnel and never gets a token.

  The phone API's own hardening (binding tokens to their transport) is
  separate work; see [Open questions](#open-questions).
- **Desktop-only routes**, which are the three streams and their tickets,
  answer only on a signed desktop tunnel:
  - the session began with purpose byte `5`;
  - its proven tunnel key belongs to the device or fleet member whose
    SSH-key signature opened it;
  - that device or member is still allowed in without SSH.

  The network listener and phone sessions refuse them, whatever
  credentials a request carries.

Every request is checked against its session's own device or member, never
one named in the request.

### Only the person at the host allows it

- It is off for every device until the person at the host allows that
  device, in Settings > Remote control > **Let this computer in without
  SSH**. Allowing it is per device, with an optional expiry, and the
  setting says plainly that it gives terminal access like SSH does.
- Allowing it takes a click in the host's own UI. It cannot be granted:
  - over the API;
  - by settings sync;
  - by the fleet log, whose SSH grants (`state.allowed` in
    `fleet/grants.rs`) other members can write;
  - from the command line, without a confirmation shown at the host.

  Otherwise someone could enable it from a remote SSH shell just before a
  policy turns SSH off.
- A fleet member that sends `5` needs this same local approval. Its fleet
  SSH grant does not count.
- The docs tell users to check their organization's policy before
  allowing a device.

### Visible, logged, and revocable

- The host's status bar shows when another computer is connected this
  way, and Settings lists which ones, each with Revoke.
- The host keeps an audit log, as sshd's authentication log does, and
  Settings shows it beside Revoke. It records each API session's start and
  end, the device, each stream opened, and each write operation. It records
  no terminal contents.
- Revoking a device, its approval expiring, or the person turning it off
  ends every API session and stream of that device at once. This uses the
  revocation watch the SSH splice already uses (`relay/serve.rs`, `ssh`).
- Removing a fleet member ends its API sessions as it ends its SSH
  sessions.

### Downgrade

A malicious relay can drop SSH sessions to push a desktop onto the API.
That gains it nothing, for three reasons:
- the API is end-to-end authenticated as strongly as SSH;
- it exists only for devices the host allowed;
- the desktop trusts an "SSH is off" notice only after the tunnel
  handshake, and the notice never stops it retrying SSH.

The relay itself can never send that notice or open an API session.

### Limits

- The API never runs arbitrary shell scripts for a client (see
  [Typed operations, not a shell](#typed-operations-not-a-shell)).
- Stream targets are fixed by the daemon, never named by the client.
- The first-byte read and the signature check each have a deadline.
- Sessions and streams per device, buffers per stream, and failed openings
  per device are capped.

## What exists

| Piece | Where | State |
| --- | --- | --- |
| Relay tunnel to the host's daemon, both sides proven, identity pinned | `sheprd-tunnel`, `relay/serve.rs` | Built |
| Purpose byte at the start of a fleet session (`1` SSH, `2` removal, `3` sync, `4` follow) | `sheprd-relay-agent/src/removal.rs`, `relay/serve.rs` | Built |
| Desktops paired over Bluetooth as devices of the daemon (`devices.json`, `ssh` set) | `desktop/claim.rs`, `auth` | Built; the API device key sent with the claim is thrown away (`claim::body`) |
| Phone sign-in: P-256 device key signs a challenge, short bearer tokens | `auth`, `/api/session` | Built |
| Live WebSocket following views | `native::live`, `/api/v2/live` | Built |
| Herdr 2 terminals for phones: screen reads, keys, paste | `hub::core`, `/api/term/*` | Built; screens are polled text, not the core's byte stream |
| Chats for phones: transcripts, prompts, answers | `hub::chat`, `/api/v2/chat/*` | Built |
| Changes, one file's diff, checks (read-only) | `native::changes` | Built |
| A desktop browser tab's loopback page, proxied | `native::browser_page` | Built, limited to the tabs Sheprd sent |

## What desktops still do over SSH

Step 0 audited every SSH caller in the desktop's crates: about 150 call
sites. Each feature's calls go through `run_script(ScriptHost::Ssh)`, the
shared SSH master (`ssh::mux`), or one of the stdio bridges. Their targets:
- **Stream:** one of phase 2's three byte streams.
- **Operation:** a typed API operation.
- **Needs SSH:** stays SSH-only, with the reason given.

"RC" is a `sheprd-remote-control` subcommand the desktop runs on the host.

| Feature | Over SSH today | Target |
| --- | --- | --- |
| Herdr 2 terminals | `core_bridge::ssh` (`herdr-core connect` on stdio) | Stream: Herdr 2 |
| Herdr 2 tab badges (branch, worktree) | `core_terminals/checkouts` Git reads | Operation |
| Herdr 1 terminals | `ssh::connect` bridge | Stream: Herdr 1 |
| Herdr 1 sessions menu (list, delete) | `sheprd-client/src/sessions.rs` scripts | Operation |
| Herdr 1 pane commands: move, Overview reply, naming, background line, chat landing, adopting a running agent | `herdr` CLI through `teleport::Host` | Operation |
| Chats and the chat multiplexer | `sheprd-acp connect`, `observe`, `multiplex` | Stream: chats |
| Chat agents, install, API keys, brief, convert, uploads | `herdr-acp agents`, `chat/brief/remote.rs`, `chat/convert*`, `chat/upload.rs` | Operation |
| Checkpoints | `sheprd-vcs` checkpoint scripts | Operation (step 1) |
| Changes, diff, review, commit, push | None: local checkouts only | Phones only (step 1) |
| Pull requests and repositories: remote URLs, the host's `gh` sign-in, avatars, PR checkout fetch, GitLab, new-worktree refs | `git config`, `gh auth token/login`, `repo_items` scripts | Operation |
| Files: host pages, uploads, drops, transfers | `browser/host_file.rs`, `upload_files`, `deliver`, `remove_uploaded_files` | Operation (step 2) |
| Listening ports (scan) | `sheprd-usage` shell on the host | Operation (step 3) |
| Port forwards, remote browser pages, VS Code server | `ssh -L`, shared master leases, `code serve-web` | HTTP proxy for listed ports (step 3); TCP forwards need SSH |
| Processes | None: local only | No change |
| Settings sync: favorites, read state, tags, text shortcuts, relay offers | RC `favorites`, `read`, `tags`, `shortcuts`, `relays` | Operation; most routes exist |
| Personal automations | `herdr-automate personal put` | Operation |
| Herdr settings (pane history) | `herdr_settings/remote.rs` reads and writes `config.toml` | Operation |
| Phone pairing and fleet: presence, enroll, revoke, relay enroll, push status, PR badges, share, fleet apply/bundle/admit | RC subcommands | Operation |
| Library, traces exchange | `sheprd-acp library`, `traces exchange` (one-shot and `--stream`) | Operation; the traces stream rides the chats stream |
| Displays: list, frame, live stream | `sheprd-acp display` | Operation; the live stream rides the chats stream |
| Plan usage, system load | persistent `/bin/sh -s` probe | Operation |
| Virtual Mac lending | `sheprd machine lend` | Operation |
| Automations section, worktree scripts, `.worktreeinclude`, link handlers | `herdr-automate`, scripts | Operation |
| Worktrees, fan-out, dispatch, kept worktrees, merged cleanup | `sheprd_remote::work` | Operation |
| Agents on PATH, host setup survey, agent installs, repo clones | `installed_programs`, `host_setup` scripts | Operation |
| Updating Sheprd on the host | `sheprd update status/install` | Operation; `/api/v2/update` exists |
| Remote browser shim and skill | `remote_browser/install.rs` | Operation |
| Teleport, carry, cloud sandbox reads, orchestrator (reads and writes) | about 80 `teleport::Host` calls, Git bundles | Operation, later (open question) |
| Installing herdr-core, `sheprd-remote-control`, `sheprd-acp`, `herdr-automate`, the relay agent; PATH setup | copy over stdin, download scripts | Needs SSH: bootstrap before the daemon exists |
| Add Device, probes, `ssh-copy-id`, host keys, route ping, enrolling through a peer | `ssh` itself | Needs SSH: these set up SSH |
| Restarting the daemon or relay agent | service restart script | Needs SSH: it restarts the API's own server |
| tmux backend | `tmux -CC` on the Stream lane | Needs SSH: a host without herdr-core |
| Windows hosts' ports and load | PowerShell session | Needs SSH (open question on Windows) |
| Cloud gateways: Railway, Daytona, Boat, Azure | their own `ssh` | Needs SSH: the provider's transport |
| The daemon's fallback share over SSH | `sharing/remote.rs` | Needs SSH: it already has the API path |

Phase 2's host-operations seam covers the Operation rows, one feature
group at a time. A host reached without SSH shows each group that has no
operation yet as needing SSH, so terminals and chats, the streams, can ship
before every group has moved.

## Typed operations, not a shell

The API adds operations, never a "run this script" endpoint. A script endpoint
would be SSH without SSH's audit trail, and a phone has no use for it. Each
operation:

- is a route or a live-socket message with typed, bounded inputs and outputs,
  checked against what the host already lists (a workspace, a checkout, a
  known port), the way `native::browser_page` serves only known tabs;
- runs its blocking work off the async runtime, with deadlines and output
  caps matching the script it replaces (`ScriptLimits`);
- sits behind the device's sign-in, the `Origin` check, and the rate limits
  phones already have. For a desktop, it sits behind its signed tunnel
  instead (see [Security model](#security-model));
- resolves every path under the workspace's root without following
  symlinks out of it (`openat` with `O_NOFOLLOW`, or the Windows equivalent).
  It refuses `..`, absolute paths, and device files, and an upload never
  overwrites a file unless the client asked to replace that file;
- proxies only to a port the scanner listed on loopback, with the `Host`
  header rewritten and no redirects followed off it;
- runs Git as the person at the host would: hooks run and push uses the
  host's credentials, as they did over SSH. A phone's Commit and Push say so
  in their confirmation;
- is recorded in the host's audit log when it writes anything;
- is listed in a new `GET /api/v2/capabilities`, so a client of another
  version learns what this host can do and hides the rest.

The implementations reuse the code the scripts call where it can run on the
host itself: `sheprd-vcs` for Git, the port scanner, the settings readers.
The host's daemon then runs the same Rust the desktop ran remotely.

## One connection seam

Today each feature chooses its own way to the host:
- `run_script` with a `ScriptHost`;
- a command on the shared SSH master;
- `teleport::Host`;
- one of the stdio bridges.

About 150 call sites know that the host is reached over SSH (see the
inventory). Hosts already have more transports than SSH: this machine, WSL,
cloud providers' commands, and the demo. This plan adds one more, and the
next (a direct QUIC link, say) should not mean another 150 edits. So every
remote connection goes through one place, defined by traits in
`sheprd-client`, and a transport is one implementation of them.

### The traits

```rust
/// One host as this client reaches it. Sheprd keeps one per saved host;
/// every feature goes through it and never names a transport.
pub trait Link: Send + Sync {
    /// How the host is reached, for the sidebar and for logs.
    fn transport(&self) -> Transport;
    /// Opens a byte stream to one of the host's services. Blocking.
    fn open(&self, service: Service) -> Result<Opened>;
    /// Runs one typed operation on the host: its request's JSON in, its
    /// answer's JSON out, within `limits`. Blocking.
    fn call_raw(&self, name: &str, request: &[u8], limits: CallLimits) -> Result<Vec<u8>>;
    /// The shell scripts of features not yet moved to operations: `None` on
    /// a transport that runs no shell, such as the API.
    fn scripts(&self) -> Option<&dyn Scripts> { None }
}

/// An open stream to a host's service: a concrete `sheprd_client::Stream`
/// (a Unix socket, or a named pipe on Windows), whose timeouts the clients
/// set as they do today, and what keeps the other end alive for as long as
/// the stream lives: the `ssh` or `wsl.exe` child of a bridge, or the pump
/// task of the socket-pair adapter. Dropping it ends both.
pub struct Opened {
    stream: Stream,
    keeper: Keeper,
}

/// One typed operation, defined once and shared by the client and the
/// host's daemon.
pub trait Operation: Serialize + DeserializeOwned {
    const NAME: &'static str;
    const LIMITS: CallLimits;
    type Answer: Serialize + DeserializeOwned;
}

/// `link.call(&op)`, typed, for any `Link`.
pub trait LinkExt: Link {
    fn call<O: Operation>(&self, op: &O) -> Result<O::Answer>;
}
impl<L: Link + ?Sized> LinkExt for L {}
```

- `Service` is a closed enum: `Herdr2`, `Herdr1 { session }`, `Chats`. A
  caller can never name a path or a port.
- `Link` is object-safe, so the app holds `Arc<dyn Link>`.
- `Opened` keeps the concrete `Stream` the clients need rather than a
  boxed `Read + Write`. `Core::over_stream` sets read and write timeouts
  on a `Stream`, and `Core::bridged` ties a `Bridge` child's life to the
  connection. Two changes follow:
  - Today's `Bridge` becomes one `Keeper` (its child) beside its stream.
  - The core, chat, and Herdr 1 clients each gain one constructor taking an
    `Opened`, which replaces `bridged`: it holds the keeper for the
    connection's life and uses the stream as `over_stream` does.

  The API transport's socket-pair adapter gives the same `Opened`: one end
  of the pair as the stream, and its pump task as the keeper. So no client
  knows which transport it runs over.
- `LinkExt` gives typed calls on top. `Operation` lives in `sheprd-client`,
  which the daemon already depends on, so request and answer types are
  defined once, with no mirror types.

### Transports

| Implementation | `call_raw` | `open` | `scripts` |
| --- | --- | --- | --- |
| `ShellLink` (SSH, WSL, this machine, cloud commands) | runs `sheprd-remote-control call NAME` on the host, request on stdin, answer on stdout | today's bridges (`core_bridge`, `ssh::connect`, `sheprd-acp multiplex`) | today's `run_script` |
| `ApiLink` (the relay, no SSH) | `POST /api/v2/call/{name}` on the signed tunnel | the WebSocket streams, through the socket-pair adapter | `None` |
| `DemoLink`, and a fake for tests | answered in process | in-process cores | `None` |

The ladder in [Choosing the way in](#choosing-the-way-in) is the one place
that builds a host's `Link`. `Hosts::link(&host) -> Arc<dyn Link>` returns
the current one and replaces it when the way in changes. Features never
construct a transport.

### One implementation on the host

The daemon keeps one registry of operations: each `NAME` maps to its
handler. Three callers use it:
- `sheprd-remote-control call NAME`, which `ShellLink` runs;
- `POST /api/v2/call/{name}`, which `ApiLink` sends, on the signed tunnel
  only;
- the phone's REST routes, such as checkpoints, which call the same
  handlers.

So an operation is written once, as Rust on the host, and every transport
runs the same code. "The host's daemon runs the same Rust the desktop ran
remotely" then holds for SSH too.

- **Discovery.** A `capabilities` operation lists the names this host
  knows.
- **Older hosts.** A host can be unable to run an operation in three ways,
  and `ShellLink` names each one:
  - its `sheprd-remote-control` knows `call` but not this name, and replies
    `UnknownOperation`;
  - its `sheprd-remote-control` predates `call`: it refuses the command
    line with status 2 and prints no reply, which is `TooOld`;
  - it has none: the call script exits 127, or the program is not found,
    which is `NoRemoteControl`.

  `call` itself always exits 0 once the operation ran, with the answer or
  the refusal in its reply. Only these three cases are
  `Error::unsupported()`, and only then does a feature fall back to its
  old script, when `scripts()` offers one; otherwise it says the host needs
  an update. Every other failure, such as a timeout, a lost connection, or
  an operation that failed on the host, may come after a write began. It
  is reported and never retried another way.

### Moving features over

1. **The seam.** Add the traits and `ShellLink`. `ShellLink`'s `scripts()`
   wraps today's `run_script`, so nothing changes yet. Then route the
   inventory's callers through `Hosts::link` one feature group at a time:
   `teleport::Host`, `remote_route`, the bridges, and direct `run_script`
   calls. That is mechanical, and each group is its own PR.
2. **Operations.** A group moves from `link.scripts()` to typed
   operations: the operation and its handler are added on the host, the
   feature calls `link.call`, and the group's script is deleted once every
   supported host version has the operation.
3. **The API transport.** `ApiLink` arrives with phase 2. Each group
   already on operations works through it with no change of its own. The
   rest show that they need SSH until they move.

Checkpoints are the first group: phase 1's step 1 already runs them on
the host (`sheprd_vcs::checkpoint::direct`).

## Phase 1: SSH features in the API, for phones too

Each step ships alone, with a phone screen where it is useful.

0. **Inventory.** Done: see the table above.
1. **Changes, writes.** Checkpoints (list, take, restore), through
   `sheprd-vcs` on the host: the desktop's only Git use over SSH. Commit
   and push join them for phones; desktops already commit and push
   locally. The desktop has no "discard a file" action, so none is added.
2. **Files.** List a folder under a workspace, read a file (bounded, text or
   image), and upload any file into a workspace, beside the existing picture
   uploads. The phone can browse and preview a checkout.
3. **Ports.** List each workspace's listening ports (the scanner the
   desktop runs remotely), and proxy HTTP to any of them, generalizing
   `browser_page` from known tabs to listed ports. The phone opens a dev
   server.
4. **Settings.** Herdr settings join
   favorites, read, tags, and text shortcuts, which already have their API
   (`/api/v2/shortcuts`). The desktop's sync moves from its `sync.rs` scripts
   to those routes rather than gaining new ones.
5. **Agents and setup.** Install the pinned herdr-core (`core_install`
   locally), and chat brief where it is missing.

Automations, worktree scripts, link handlers, Teleport, tmux, and the
orchestrator readers stay SSH-only in this phase. Phase 2 hides them on a
host reached without SSH.

## Phase 2: desktops over the API

### Getting in

- **No new key.** The desktop signs with the SSH key it already has (see
  [The same keys as SSH](#the-same-keys-as-ssh)). Desktops paired before
  this need no registration step and no new pairing. The API way in works
  for them as soon as both sides run this version and the host allows
  them. The P-256 key the claim sends stays unused, as today.

  The desktop signs in process, with `ed25519-dalek`, which the workspace
  already uses. It reads the OpenSSH key file Sheprd wrote. If parsing that
  file needs a crate, it is a small, maintained one, added only for this.
  A desktop whose SSH key changed since pairing is refused, and Settings
  tells it to pair again.
- **Choose the API in the tunnel.** Today the daemon reads nothing from a
  Bluetooth-paired desktop's session. It dials `127.0.0.1:22` at once
  (`relay/serve.rs`, `desktop`), so with sshd off the dial fails before any
  byte from the desktop is read. Only `fleet_session` reads a first byte.
  The plain desktop path changes to read the first byte too, before it dials
  anything:
  - `5` (API), a new purpose byte, asks for the API instead of
    `127.0.0.1:22`.
  - Any other byte is SSH: the daemon dials sshd and replays the byte, as
    `fleet_session` does today.

  An SSH client's first byte is `S` (from `SSH-2.0-`), so old desktops keep
  working. This relies on the client speaking first. OpenSSH does, and the
  fleet path already relies on it. The read has a deadline, so a session
  that sends nothing ends rather than holding a task. A fleet member sends
  `5` with the fleet proof, as it does for SSH.
- **Fleet members have no device record.** A computer that reaches this
  host only through the fleet was never paired here, so it has no entry in
  `devices.json`, and the fleet proof `supersede`s any earlier pairing of
  its tunnel key. Its API identity is the fleet member itself:
  - `fleet_session` accepts `5` after the fleet proof, as it accepts `1`;
  - the SSH-key signature below is checked against the SSH key in the
    member's bundle;
  - the session is bound to the member's id, not a device id.

  Approval, the audit log, the status bar, and Revoke list fleet members
  beside paired devices, keyed by member id. Revoking one, or removing it
  from the fleet, ends its API sessions, as `still_allowed` ends its SSH
  sessions. No `/api/session` sign-in or bearer token is involved for
  either kind.
- After `5`, the daemon sends a fresh nonce. The desktop answers with its
  SSH-key signature over the nonce, the tunnel's handshake hash, and the
  host's identity. The daemon checks the signature against that device's
  stored SSH key, and checks that the device is allowed in without SSH.
  Only then does it serve the API on that tunnel, bound to that device. It
  issues no bearer token.

  Any failure ends the session with no detail. The daemon records the
  failure in the audit log and counts it toward the device's limit on
  failed openings.
- **No TLS inside the tunnel.** Phones run TLS inside the tunnel because
  the API is an HTTPS service and they also reach it over the network. A
  desktop's API session is only ever relayed. The tunnel already gives it:
  - both computers' keys, pinned;
  - post-quantum hybrid encryption (`sheprd-tunnel`);
  - rekeying.

  HTTP and WebSockets therefore run straight over the tunnel, served by the
  same router with `hyper`. That leaves no certificate authority for the
  desktop to pin and nothing to downgrade. A session the daemon serves this
  way is marked as a signed desktop tunnel, and only routes that accept that
  mark answer on it.

### Streams

A desktop needs streams, not screens, so three bounded byte streams join the
API, each a WebSocket on the desktop's tunnel. Each is the protocol the
desktop already speaks over SSH stdio:

| Stream | Daemon side | Desktop side |
| --- | --- | --- |
| Herdr 2 | the core's socket (`--core-socket`), as `herdr-core connect` bridges it | the core connection, over the WebSocket (see below) |
| Chats | `sheprd-acp` attach endpoints, multiplexed (`sheprd-chat-protocol`) | the chat link's multiplexer |
| Herdr 1 | `herdr-client.sock`, as the Herdr 1 bridge does | the client worker's stream |

The desktop's clients do not take an arbitrary stream today. `Core::bridged`
takes a `sheprd_client::Bridge`, which is an `ssh` or `wsl.exe` child
(`sheprd-client/src/ssh.rs`). The generic `Core::over` is `pub(crate)`, and
`Core::over_stream` takes a `sheprd_client::Stream`: a Unix socket, or a
named pipe on Windows. All of them block, while the WebSocket is async.

Each stream therefore gets one adapter in `sheprd-client`. The adapter opens
a socket pair and runs a pump task that copies between the WebSocket and one
end of the pair. It hands the other end to the existing constructor
(`over_stream` for Herdr 2). The pump task applies the same write timeout as
a bridge.

A dropped WebSocket does not close the pair. If it did, `Core` would read
EOF, report `Error::Lost`, and end its worker, and a new `Core` starts with
a fresh `Hello` instead of continuing the old byte stream. So while the
WebSocket is down:
- the pump task keeps the pair and the client on it alive, and reconnects
  with the stream's resume token (see Resume below);
- writes from the client wait in a bounded buffer, and the write timeout
  still applies, so a client blocked past it sees the stall as it would
  over SSH;
- the daemon likewise keeps its own connection to the core's socket, chat
  endpoint, or client socket open, and keeps a bounded tail of what it sent.

The pair closes, and the client sees a lost connection, only when:
- resume fails;
- the resume window expires;
- the device's access is revoked;
- the daemon ends the stream.

The chat link and the
Herdr 1 client worker get the same adapter. Step 0 confirms which
constructor each one takes. A public constructor over a new stream type
would be the alternative, but it would widen three crates' APIs for one
transport.

The daemon checks each stream's target as the bridges do (the core's own
socket, a chat endpoint Herdr lists, the client socket), never a path a
client names. Flow control stays the protocol's own; the daemon caps buffers
per stream and streams per device.

Two ideas come from Rex (`crates/sheprd-rex`), whose server splits a control
channel from its data channels:

- **One-time tickets.** A stream is opened only with a ticket from the
  session's control requests. A ticket is single-use, expires within
  seconds, and is valid only on the tunnel that asked for it. A stream
  can therefore never be opened from outside a signed session, even on the
  same tunnel.
- **Resume.** A stream that drops (a relay change, a laptop waking up) gets
  a resume token and the byte offset it reached. The daemon keeps a bounded
  tail of each stream for a short time, so the desktop picks up where it
  stopped instead of reattaching from scratch. The resume token, too, is
  only valid on a new signed tunnel of the same device.

### Choosing the way in

Each saved host gets an ordered list of ways in:

1. SSH on the host's address, when it has one.
2. SSH through the relays (today's `r-ID.sheprd.invalid`).
3. The API through the relays, when the host allows it.

A host is tried in that order. SSH always comes first, and the API is used
only when neither SSH way answers. A desktop on the API keeps trying SSH in
the background, on each new connection and every few minutes while it
stays connected. When SSH answers, new sessions go back to SSH; open
terminals and chats stay where they are until they reconnect. A relayed SSH
session the daemon refuses because sshd is off (the
`SshServer` error added in #2208) can tell the desktop so with a one-line
notice before it closes. The daemon writes that line before any SSH banner
could arrive. Sheprd's relay connector reads it, because it sits between the
tunnel and `ssh`; `ssh` itself ignores lines that come before the banner and
would never show it. The connector records that SSH is off on that host and
ends the session. The desktop then uses the API at once instead of
waiting out SSH's timeout. It still retries SSH in the background as above.

Every feature reaches the host through its `Link` (see
[One connection seam](#one-connection-seam)). A feature with no operation
yet shows that it needs SSH on this host, never a generic failure. The
sidebar names how the host is reached (`via relay (sfo3), no SSH`).

## Tests

- Integration tests on a loopback relay, as `desktop/tests/flow.rs` does:
  - a desktop allowed in without SSH reaches the API and the three streams
    with no SSH server;
  - one not allowed gets nothing;
  - a revoked one loses its streams at once;
  - a plain Bluetooth-paired desktop still reaches SSH with no purpose byte,
    and one that sends `5` reaches the API with sshd stopped;
  - a session that sends nothing ends at the first-byte deadline;
  - a signature made on one tunnel is refused on another, and a valid
    desktop session's routes are refused on the network listener;
  - a signature by another SSH key, or by the right key under another
    namespace, is refused. An API signature is refused as an SSH login, and
    an SSH login signature is refused by the API;
  - a fleet-only computer (no device record here) with sshd stopped reaches
    the API after the host approves it. Its signature is checked against its
    bundle's SSH key. One that is not approved gets nothing, and removing it
    from the fleet ends its streams at once;
  - `keys.bin` without the SSH key opens no API session;
  - a stream ticket is refused a second time, after it expires, and on
    another tunnel. A resumed stream continues at its byte offset, and a
    resume token is refused for another device;
  - allowing a device over the API, by settings sync, or through the fleet
    log has no effect; only the host's own UI allows it;
  - an approval's expiry and turning the setting off end open streams at
    once, and the audit log records each session, stream, and write.
- The stream adapters, separating a temporary drop from a final close:
  - a WebSocket dropped and resumed within the window leaves the socket
    pair and its `Core` running, with no new `Hello`, and no byte lost or
    repeated in either direction;
  - a failed or expired resume, or a revoke, closes the pair, and the client
    sees a lost connection;
  - closing the pair from the client's side ends the WebSocket;
  - a stalled peer is kept within the write timeout, and the buffers stay
    within their bounds during a drop.
- The relay connector reads the "SSH is off" notice and records it, and
  `ssh` never sees it.
- Each phase 1 operation: bounds, refused targets (a path outside the
  workspace, a symlink out of it, `..`, an unlisted port, a redirect off a
  proxied port), and that its result matches the script it
  replaces on the same checkout.
- The route split: each phase 1 operation answers a signed-in phone and a
  signed desktop tunnel. A stream or ticket route refuses a phone's token,
  and the network listener refuses those routes whatever the credentials.
- The desktop's ladder: SSH off on the fixture host falls back to the API,
  and SSH coming back is preferred again on the next connection. A desktop
  that reaches SSH never opens an API session.
- Upgrading: a desktop paired before this keeps working over SSH unchanged,
  and falls back to the API once SSH is turned off and the host allows it,
  with no new pairing or registration.

## Open questions

- Port forwarding beyond HTTP (a database port) needs a TCP stream. Is that
  in scope, given that it is the most SSH-like part?
- Phones can already type into terminals (`/api/term/{pane}/keys`) with
  bearer tokens that are not tied to their transport. The phone API should
  get the same channel binding and audit log; that is separate from this
  plan.
- Teleport moves Git bundles and starts processes on the host. Does it get
  operations, or stay SSH-only?
- Windows hosts have no SSH by default. Is this the way desktops reach them
  at all?

## Later

- **The SSH key in hardware.** Create the desktop's SSH key in the Secure
  Enclave or a TPM and sign through an agent, so copying Sheprd's state
  folder no longer gets anyone in over SSH or the API. This is separate
  work. It helps SSH as much as this plan, and the SSHSIG framing above is
  what lets an agent sign API sessions too.
