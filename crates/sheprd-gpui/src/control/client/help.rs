//! Usage text for every control command.
use crate::cli::control::FAMILIES;

const COMMON: &str = "\
Every command accepts --json, printing one JSON document, and --window ID,
acting in that window (IDs come from `window list`). By default a command
acts in the window showing the caller's workspace (HERDR_WORKSPACE_ID), or,
in a herdr-core terminal (HC_TERMINAL_ID), the tab holding it, and exits 5
when no window shows it; outside both, in the frontmost window.
Exit status: 0 done, 1 refused, 2 invalid arguments, 3 Sheprd not running,
4 nothing yet (no notes, no event), 5 not found, 6 busy (a dialog is open),
7 timed out, 8 unsupported on this platform or by this app version.";

const BROWSER: &str = "\
sheprd browser open URL|FILE [--workspace ID] [--focus|--no-focus] [--beside|--tab]
    Show a web address, or a local HTML file, in a browser tab of the running
    Sheprd. The tab joins the caller's own workspace (HERDR_WORKSPACE_ID),
    or the frontmost one outside Herdr. Showing the same page again from the
    same pane reuses and reloads its tab. Bare hosts such as localhost:3000
    are accepted. A file is served with the other files in its folder.
    Files and web addresses open in a background tab. --focus selects the
    page, and --beside places it in a split beside the caller's terminal.
    The page goes where the person is: in a Herdr 2 terminal that a Sheprd
    on another computer shows over SSH, when the person used that window
    more recently than any window here showing the terminal, it opens there
    (a file is fetched from this computer as the page asks, with the files
    beside it). Of several such windows, the one used last opens it; with
    none here or elsewhere, the command exits 5. A forwarded page is asked
    for, not confirmed, and always opens as a tab. --window keeps it here.
sheprd browser reload
    Reload the pages this pane opened, for example after editing the file,
    here and in windows on other computers that show this terminal.
sheprd browser feedback [--wait SECONDS]
    Print the notes the user sent about this pane's pages and have not been
    delivered yet. With --wait, wait up to SECONDS (at most 600) for them.
    Notes are otherwise typed into this pane as a prompt once it is idle.
sheprd browser list
    List page tabs with their IDs.
sheprd browser close|back|forward|text TAB
    Close a page tab, go back or forward in it, or print its visible text.
sheprd browser navigate TAB URL
    Load another web address in a page tab.
sheprd browser zoom TAB +|-|reset|PERCENT
    Zoom a page tab in or out a step, back to 100%, or to PERCENT (50-300),
    as the font size keys do while it is focused. The tab keeps its zoom.
sheprd browser screenshot TAB PATH
    Save a PNG of the page without selecting it (macOS). An unloaded page
    in an inactive Mac window reports busy for screenshot and text.
sheprd browser skill
    Print the agent skill that explains these commands.
sheprd browser example
    Print an example explainer page built on the kit Sheprd serves to local
    pages at /.sheprd/kit.css and /.sheprd/kit.js.
Exit status: 0 done, 1 refused, 2 invalid arguments, 3 Sheprd not running,
4 no notes (feedback), 5 no such tab or workspace, 6 busy, 7 timed out,
8 unsupported on this platform.";

fn family(name: &str) -> &'static str {
    match name {
        "status" => {
            "sheprd status\n    Whether Sheprd runs, its version, protocol, windows, and hosts.\n    Exits 3 when it does not run."
        }
        "skill" => "sheprd skill\n    Print the agent skill describing these commands.",
        "app" => {
            "sheprd app focus|hide|quit\n    Bring the app forward, hide it, or quit it. Quitting leaves Herdr\n    and its terminals running."
        }
        "open" => {
            "sheprd open DIR\n    Open the folder as Open Project in the command palette does: focus its\n    workspace, or start one there, and bring the window forward. DIR must\n    be an existing folder. With no Sheprd running, starts it and waits up\n    to 20 seconds for its window to reach the local Herdr (exit 7 past that)."
        }
        "window" => {
            "sheprd window [list]\n    The app's windows, with IDs for --window.\nsheprd window alerts\n    The alerts the window kept, newest first, including those held back\n    by quiet hours or with delivery off.\nsheprd window new [--session NAME]\n    Open another window: of the caller's own Herdr session, of a named\n    local session, or outside Herdr of the frontmost window's host.\nsheprd window focus ID\nsheprd window fullscreen [on|off|toggle]\nsheprd window size [WIDTHxHEIGHT]\n    Print the window's size, or resize it. Windows cannot be moved.\nsheprd window detach|reconnect\n    Detach from, or reconnect to, the window's selected host."
        }
        "ui" => {
            "sheprd ui settings [PAGE]\n    Open Settings and list pages and row IDs, or open PAGE, such as voice for speech accounts.\nsheprd ui highlight ROW_ID\nsheprd ui guide TEXT [--highlight ROW_ID]\nsheprd ui guide --clear\n    Point out a Settings row or update one persistent three-line banner.\n    The person can dismiss it; --clear removes banner and highlight.\n    These commands do not change settings.\nsheprd ui sidebar [on|off|toggle]\nsheprd ui statusbar [on|off|toggle]\nsheprd ui menubar [on|off|toggle]\nsheprd ui font-size +|-|reset|POINTS\nsheprd ui panel workspaces|overview|pull-requests|issues|tasks|security|automations|bots|ports|usage|traces|memory|library\nsheprd ui traces [--host ID|--tag TAG|--all]\n    Read prepared replication status, indexed host IDs, and the current filter.\n    With a filter, show Traces for that host or existing device label, or all hosts.\nsheprd ui tour [welcome|workspaces|chats|worktrees|pull-requests|machines|phone|make-it-yours]\n    Open the welcome tour over the window, at its first chapter or the one\n    named. It only explains the app; the person reads it and closes it.\n    Needs [features] onboarding_tour = true (Settings > Labs).\nsheprd ui agent-group [NAME|all]\n    List the agents panel's coordinator groups, or show one group's sessions\n    with its coordinator first. Needs [sidebar] coordinator_suffix.\n    For this window and session; settings are changed with `config`."
        }
        "tab" => {
            "sheprd tab [list] [--workspace]\n    The app's own tabs: pages, code, reviews, Devices, and Herdr 2 terminal\n    tabs. With --workspace, lists only the caller's workspace and host with\n    per-pane agent/lifecycle status and close-finished eligibility. JSON also reports each pane’s backend.\n    Herdr 1 terminal tabs belong to Herdr: use `herdr tab`.\nsheprd tab close-finished [ID...] [--dry-run]\n    Revalidate live agent status and close only Herdr 2 terminal tabs in the\n    caller's workspace and host whose panes are all definitively finished\n    (`done` while running). Never closes the caller's own tab, mirrors, pages,\n    working/blocked/idle/unknown/mixed tabs, or tabs outside the caller's\n    workspace and host. Preserves focus and returns closed and skipped tabs\n    with reasons. With --dry-run, previews without closing.\nsheprd tab focus|close ID\n    Show a tab, switching to its workspace, or close it."
        }
        "code" => {
            "sheprd code open FILE[:LINE]\n    Show a local file read-only in a code tab, at LINE.\nsheprd code edit FILE[:LINE]\n    Open it in your terminal editor ($VISUAL, $EDITOR) in a new pane."
        }
        "devices" => {
            "sheprd devices [open]\n    Open the Devices overview tab in the caller's workspace."
        }
        "display" => {
            "sheprd display [list] [--host HOST]\n    List streamable displays on HOST (or the focused window's host): remote desktop displays and ADB-connected Android devices (local host lists Android devices only). Exits 4 when none are found.\nsheprd display open TARGET [--pane ID] [--host HOST]\n    Open the inline live display viewer in a chat pane. TARGET is `host`, `host:ID`, or `android:SERIAL`.\nsheprd display close [--pane ID]\n    Close the inline live display viewer in a chat pane.\nsheprd display screenshot TARGET PATH [--host HOST] [--width PX]\n    Capture a scaled JPEG frame from TARGET and write it to PATH."
        }
        "machine" => {
            "sheprd machine [open [NAME]]\n    Open the virtual machine called NAME (default: default) in a background tab of the\n    caller's workspace, starting or resuming it. Closing the tab leaves it\n    running; quitting Sheprd saves or gracefully shuts it down. Supported on\n    Apple silicon Macs (Virtualization.framework) and Linux hosts (KVM/QEMU).\nsheprd machine setup [NAME]\n    Open the setup guide beside the VM. On Linux it explains the automatic\n    desktop installation and waits for Sheprd Agent. On macOS it walks\n    through sign-in, agent installation and permissions.\nsheprd machine start NAME\n    Start it without a tab, resuming it if it was saved. `machine agent`\n    tells when it is ready.\nsheprd machine claim NAME [--wait S]\n    Reserve for this pane for 15 idle minutes. Repeat to renew. --wait (1-600)\n    reports progress on stderr while busy, including full VM capacity.\n    Claims clear when Sheprd quits. Releasing a claim does not stop the VM.\nsheprd machine release NAME\n    Release your reservation when finished.\nsheprd machine list\n    VM slots in use/total/available, then machines and reservations. Exits 4 when\n    there are none.\nsheprd machine set NAME [--cpus N] [--memory GB] [--display fit|WxH]\n    What it boots with next, after it next shuts down.\nsheprd machine suspend NAME\n    Save it and stop it; it resumes where it was when next shown (when supported).\nsheprd machine delete NAME\n    Add a notice to review deletion and free its disk. The user confirms in Settings.\nsheprd machine new|create NAME --from IMAGE\n    Make a machine from an image, as a sparse/reflink clone that takes little\n    real space until it changes, with an identity of its own.\nsheprd machine new|create NAME --os linux|windows|custom [--iso PATH]\n    Provision a Linux Wayland VM, a Windows 11 VM (--iso required, Secure Boot +\n    swtpm), or a Custom QEMU VM (writes editable qemu.json) on Linux KVM.\nsheprd machine new [NAME]\n    Add a notice to review creation in Settings.\nsheprd machine image [list]\n    The images machines can start from. Exits 4 when there are none.\nsheprd machine image save MACHINE IMAGE\n    Keep a shut down machine as an image. Exits 6 while it runs or is\n    suspended.\nsheprd machine image delete IMAGE\n    Add a notice to review deletion. The user confirms in Settings.\n\nInside a running machine, through Sheprd Agent there:\nsheprd machine agent NAME\n    Whether the agent answers: its screen size, capabilities, and permissions.\n    Exits 1 when it does not answer.\nsheprd machine exec NAME [--timeout S] [--cwd DIR] -- COMMAND...\n    Run COMMAND as the logged-in user, with no input, for at most S seconds\n    (default 120, at most 600). Prints as cloud exec does; exits 0 when it\n    did, 7 when it was stopped at S, 1 otherwise.\nsheprd machine screenshot NAME PATH\n    Write a PNG of its screen to PATH.\nsheprd machine click NAME X Y [--right] [--double]\n    Click at X,Y in the screenshot's pixels.\nsheprd machine type NAME TEXT\n    Type TEXT as from a keyboard (at most 4096 characters).\nsheprd machine key NAME KEY\n    Press a key, with modifiers: return, escape, tab, cmd+q, cmd+shift+4.\n\nOn another computer this window reaches:\nsheprd machine --host HOST open|start|claim|release|list|suspend|agent|exec|screenshot|click|type|key ...\n    Run it by the Sheprd on HOST (a host ID or label), which lends its\n    virtual machines unless it keeps Tart VMs, runs other programs' VMs, or\n    has lending off. Opening, starting, or claiming one first asks the\n    user here whether to borrow (exit 6 when they decline); `open` shows\n    it in a tab here drawn from its frames. A screenshot's PATH is on this\n    computer. Exits 8 when HOST has no Sheprd running or cannot be reached."
        }
        "orchestrator" => {
            "sheprd orchestrator [open] [--repo PATH]\n    Show the Issues section narrowed to the caller's project, or PATH's.\nsheprd orchestrator restart RUN [--repo PATH]\n    Open the confirmation to restart a loaded Herdr 2 run in this project.\n    The user confirms; its checkout is kept and its saved prompt/model reused.\nsheprd orchestrator adopt RUN [--repo PATH]\n    Inspect a legacy run's current process and prepare an explicit adoption\n    confirmation. No control authority is granted until the user confirms.\nsheprd orchestrator items|issues|prs|tasks [--repo PATH]\n    List what it last synced, from its local database (no network).\n    Runs here; Sheprd need not run. Exits 4 before its first sync."
        }
        "review" => {
            "sheprd review [open]\n    Open the review of the caller's workspace's uncommitted changes."
        }
        "chat" => {
            "sheprd chat [status]\n    The window's sheprd-acp chat panes on this machine or an SSH host: pane, agent, status,\n    and whether the native chat view or the terminal shows. JSON includes the terminal backend and any known chat service. Exits 4 when\n    there are none.\nsheprd chat shortcuts\n    The text shortcuts every chat's composer offers, in order: each label,\n    then its text. The same list on every computer and phone that shares\n    them; Settings > Text Shortcuts edits it. Exits 4 when there are none.\nsheprd chat pr [list]\nsheprd chat pr add URL\n    Run as the agent of a sheprd-acp chat: the pull requests the chat's side\n    rail lists, or add one by its GitHub address\n    (https://github.com/OWNER/REPO/pull/N) that you changed without `gh`;\n    `gh pr` commands are picked up on their own. Reaches the chat named by\n    SHEPRD_CHAT_ENDPOINT, which the chat gives its agent; Sheprd need not\n    run. `list` exits 4 when there are none; exits 2 for an address that is\n    not a pull request or outside a chat, and 3 when the chat cannot be\n    reached.\nsheprd chat rail [list] [TARGET]\nsheprd chat rail add ID --title TEXT [PARTS] [TARGET]\nsheprd chat rail add JSON|-|@FILE [TARGET]\nsheprd chat rail remove ID [TARGET]\nsheprd chat rail run [--name NAME] [--id ID] [--title TITLE] [--worktree] -- COMMAND...\n    Panels in a chat's right sidebar, from any program on this computer.\n    Adding an ID again replaces its panel. TARGET is --pane ID (the chat in\n    that pane, or a chat's endpoint id), --cwd PATH (every chat in that\n    folder's worktree, also ones opened later; none need run), or\n    --worktree (every chat in the caller's, or --pane's, worktree); else the\n    caller's own chat. Sheprd need not run.\n    PARTS show in the order given; neighbours of a kind are grouped:\n      --text TEXT  --callout TEXT  --item TEXT  --log LINE\n      --row KEY=VALUE  --todo TEXT  --done TEXT\n      --progress [LABEL=]N[/MAX]\n      --button LABEL=ACTION, where ACTION is send:PROMPT (shown, then sent\n        to the agent once confirmed), draft:PROMPT (put in the composer), copy:TEXT,\n        merge:PR_URL (merges after a second click), or an https:// address\n      --when CONDITION:PR_URL, after a button: shown only while one of its\n        conditions holds: pr_ready, pr_conflicts, checks_failed, or\n        greptile_below:N\n      --badge TEXT, --pinned: in the header\n    Text, badge, and button labels take a color first, as in\n    \"danger:Disk full\": muted, accent, success, warning, danger, or purple.\n    Panel JSON has more parts, such as tables and metrics. Exits 2 for a\n    panel that is not valid and 5 when no running chat is in the pane.\n    `run` runs a test command and shows it live in the panel ID (default:\n    tests): a row per NAME (default: the command) with a progress bar, then\n    green or red, and the tests that failed. Runs naming the same panel share\n    it, side by side or in turn. Counts come from cargo test, cargo-nextest,\n    pytest, swift test, go test -v, Gradle, Jest, and Vitest; any other command\n    shows as running, then passed or failed. Output passes through and it\n    exits with the command's own status, 127 when it cannot start, whether or\n    not the panel shows. With --json the output goes to standard error.\nsheprd chat favorite [on|off|toggle] [--pane ID]\n    Star or unstar the agent in the pane, else the caller's own, else the\n    focused one (default: toggle). Favorites are listed first in the agents\n    panel and on paired phones, whatever the sort; each host's\n    sheprd-remote-control keeps its own. Exits 5 when the pane runs no agent.\nsheprd chat unread [on|off|toggle] [--pane ID]\n    Mark the agent in the pane, else the caller's own, else the focused one,\n    unread (on) or read (off) (default: toggle). An agent is unread while it\n    has a reply no one read on any device; the agents panel and paired phones\n    mark it, and its next reply marks it again. Each host's\n    sheprd-remote-control keeps what was read. Exits 5 when the pane runs no\n    agent.\nsheprd chat voice [on|off|toggle] [--pane ID]\n    Open voice mode over the chat in the pane, else the caller's own, else\n    the focused one, or end it (default: toggle). It listens on the\n    microphone, sends what the person says as a spoken prompt once they\n    pause, and reads the answer aloud; a transcription provider must be\n    chosen in Settings > Voice. Exits 5 when the pane shows no chat that\n    takes prompts.\nsheprd chat show|hide|toggle [--pane ID]\n    Show the native chat view over the pane, or its terminal, for this\n    window. The pane is the caller's own, else the focused one. Exits 5 when\n    it runs no chat the window can show.\nsheprd chat switch [AGENT] [--model MODEL] [--pane ID]\n    List the current ACP agent/provider, current model, available ACP agents,\n    and selectable models for the chat (when both AGENT and --model are left\n    out), or switch its ACP agent/provider (antigravity, claude, codex,\n    copilot, gemini, kimi, muse, opencode, or pi) and/or model (by id or\n    display name). When run by a chat's own agent without --pane or --window,\n    reaches that chat directly over SHEPRD_CHAT_ENDPOINT even if Sheprd is\n    not running. Switching to another agent while a turn is running schedules\n    the switch for when the current turn finishes, handing the conversation\n    over to the new agent. Exits 5 when the pane has no chat, 8 when the\n    chat cannot switch or the agent is not installed, and 1 for an unknown\n    model.\nsheprd chat new [AGENT] [--pane ID | --new-space NAME] [--prompt TEXT | --prompt-file PATH]\n    Open a background tab running a sheprd-acp chat with AGENT (antigravity, claude, codex, copilot,\n    gemini, kimi, muse, opencode, or pi) in the workspace and folder of the pane, else the\n    caller's own. --new-space NAME creates a background space on the caller's\n    host in its workspace folder, with the chat as its only tab. It uses the\n    caller's Herdr 2 or tmux backend, otherwise the configured tmux or Herdr 2.\n    It waits for the tab and prints the same fields as space create.\n    --prompt or --prompt-file (- reads standard input) gives it a\n    brief, at most 96 KB, sent as its first prompt and shown as the calling\n    agent's rather than the person's. Its first line names the task on the\n    calling turn's shared iOS Live Activity.\n    A remote chat needs a host that accepts a private copy of the brief\n    (exit 8 if unsupported). Run by a chat's agent, it starts a chat like that one: AGENT\n    defaults to the chat's agent, which starts with the chat's model,\n    thinking, permission mode, and auto-accepting. On an SSH host the tab runs that host's sheprd-acp, from\n    ~/.herdr/bin or PATH. A Herdr 2 caller gets a background tab in its workspace and folder. The chat view\n    attaches once the program starts.\n    Exits 8 when ACP chats are off in Settings, sheprd-acp is missing here,\n    the host cannot be reached, or the agent is not installed there.\nsheprd chat convert [--pane ID]\n    Move the terminal agent in the pane, else the caller's own (its Herdr 2\n    terminal, HC_TERMINAL_ID, first), else the focused one, into a sheprd-acp chat in the same pane: stops its CLI\n    with Ctrl+C and continues its session, with its messages, in the chat.\n    Claude, Codex, Copilot, and OpenCode, once idle; a draft in its input\n    is lost. Exits 6 while the agent works and 8 for an agent or pane that\n    cannot move.\nsheprd chat resume [--pane ID] [--cwd PATH | --all]\nsheprd chat resume [--pane ID] SESSION\n    List the earlier Claude and Codex sessions on this computer that a\n    chat can continue, newest first: those of the project\n    (Git repository, every worktree) of --cwd, else of the pane when --pane\n    names one, else of the current folder; --all lists every project's. Each\n    shows its session id, agent, branch, messages, age, title, and the chat\n    already running it. With SESSION, continue it in a background chat tab\n    in the session's own folder, in the workspace of the pane, else the\n    caller's own; a session a chat already runs is not started again, and\n    the answer names that chat (exit 6 while one starts for it). Chats type /resume for the same list.\n    Exits 4 when none are listed, 5 for a session not found, and 8 when the\n    window cannot start a chat on this computer."
        }
        "px0" => {
            "sheprd px0 [open]\n    Open the caller's px0 editor tab in the background on its local checkout.\n    Discovers a running workbench or starts installed px0 lazily.\n    px0.url configures an existing loopback HTTP workbench.\n    Success means the tab opened; server startup errors appear there.\n    Embedded pages require macOS or Windows; remote workspaces are unsupported."
        }
        "notes" => {
            "sheprd notes [list]\n    Every worktree note, most recently edited first.\nsheprd notes get|clear\nsheprd notes set TEXT...\n    The note on the caller's checkout (its repository and branch), or the\n    focused workspace's outside a Herdr pane. Notes are one line of at most\n    500 characters. `list` and `get` exit 4 when there is none."
        }
        "labels" => "sheprd labels [list|add TAG|rename OLD NEW|remove TAG] [--worktree] [--pane ID | --workspace ID]
    Manage the calling agent’s labels on this computer. --pane selects a pane by its
    remote-control id. --worktree selects the agent’s checkout; --workspace selects
    a checkout by workspace id. Every agent in that checkout shows its labels.
    Requires the local remote-control daemon. --json returns the resulting tags.",
        "lock" => {
            "sheprd lock claim [PATH... | --all] [--wait S] [--reason TEXT] [--hook]
    Atomically claim one or more files or folders (or the checkout root with
    --all) for this pane for 15 idle minutes; repeat to renew. Component-aware
    prefix matching prevents overlapping file/directory edits across tabs.
    --wait (1-600) parks for instant wakeup and reports progress on stderr
    every 5s, including when a holder is blocked waiting on user input.
    Exact Wait-For Graph cycle detection rejects deadlocks immediately (exit 6,
    JSON code \"deadlock\"). --hook marks the lease turn-scoped (auto-released
    when the turn ends).
sheprd lock release [PATH... | --all] [--hook-only]
    Release this pane's locks (or only turn-scoped hook locks with --hook-only).
    Attempting to release another pane's lock exits 6.
sheprd lock [list] [--all]
    List active locks and waiters in the caller's checkout (or across all
    checkouts with --all). Exits 4 when there are none.
sheprd lock check PATH...
    Non-mutating conflict check; exits 0 when available or owned by this pane,
    6 when held by another pane.
sheprd lock unlock --force PATH...
    Ask in Sheprd to break another pane's lock on PATH...; the user confirms
    in the window.
sheprd lock hook pre-tool-use [--wait S]
sheprd lock hook release-turn
    Managed agent hook entrypoints (fail-open outside Sheprd or when
    locks.auto_hooks is off).
sheprd lock hooks install claude|codex|opencode
    Install opt-in file-lock hooks for an agent without replacing user hooks."
        }
        "library" => {
            "sheprd library [list] [--kind media|mockup|file|link] [--from me|agents]
               [--repo NAME] [--limit N]
    What people and agents sent in the chats of this computer and the ones
    Sheprd read: pictures, live pages, files, and links, newest first, with
    the agent's caption. One line each: ID, time, kind, name, address, chat,
    and computer. A link sent several times is listed once.
sheprd library search WORDS... [--kind KIND] [--from me|agents] [--repo NAME]
                       [--limit N]
    The items holding every word in a caption, file name, address, or chat.
sheprd library path ITEM
    Where the item's file is on this computer. Exits 5 when it was purged,
    1 when it is on another computer.
    These run here; Sheprd need not run. `list` and `search` exit 4 when
    they find nothing. `ui panel library` shows the section, which also
    purges old files."
        }
        "memory" => {
            "sheprd memory [list] [--all] [--limit N]\n    What agents learned about the current directory's repository: pinned\n    entries first, then the most recently used, of the repository and this\n    branch (--all: every branch's too).\nsheprd memory search WORDS... [--all] [--limit N]\n    Entries holding every word (as prefixes), else any, best first.\n    Search before starting a task.\nsheprd memory index [--chars N]\n    What an agent should see first, within N characters (default 3000):\n    pinned entries, this branch's, then the most recently used.\nsheprd memory get ID\n    One entry with its details.\nsheprd memory add [--branch] [--kind KIND] [--name NAME] [--pin]\n                  [--details TEXT] TEXT...\n    Keep TEXT (at most 500 bytes; more goes in --details, up to 16 KiB) for\n    the next agent in any worktree, tab, or chat of this repository, or with\n    --branch only for this branch's work. KIND is fact (default), gotcha,\n    command, decision, preference, or handoff. With --name, a later add of\n    that name updates the entry instead of adding another. Secrets, tokens,\n    and prompt markup are refused.\nsheprd memory pin|unpin ID\n    Pinned entries come first and are never dropped; at most 50.\nsheprd memory forget ID\n    Remove an entry that is wrong or no longer true.\nsheprd memory recent [--hours N] [--limit N]\n    The chats the person started on this computer in the last N hours\n    (default 6, at most 24), newest first, with their repository, branch,\n    and first prompt. Chats started close together are often one piece of\n    work; a new chat's first note lists them too.\n    These run here, on the host the repository is on; Sheprd need not run.\n    `list`, `search`, `index`, and `recent` exit 4 when they find nothing."
        }
        "demo" => {
            "sheprd demo [status]\n    Every demo profile, newest first, and whether a demo runs in it.\nsheprd demo start [--preset starter|team|warrior|stress] [--scenario NAME|PATH] [--seed N] [--hosts N] [--agents N] [--tps N] [--clock auto|manual] [--bare] [--profile DIR] [--phone [--lan]]\n    Open a demo: a second Sheprd with made-up projects, terminals, chats,\n    PRs, issues, security alerts, Beads tasks, traces, memory, automations,\n    and a sample mod in a profile of its own. starter shows one computer,\n    two projects, and a chat beside a terminal agent; team (the default)\n    three hosts; warrior eight hosts and dozens of agents; stress twelve\n    hosts and ~300 agents. --scenario accepts a built-in name (tour,\n    pr-failing-checks) or a TOML scenario file. --clock manual holds the\n    clock until `sheprd demo tick`. --bare hides the demo banner for\n    screenshots. --profile reuses an explicit directory. --phone also serves\n    the demo to Sheprd mobile apps.\nsheprd demo stop\n    Ask every running demo to quit. Exits 4 when none runs.\nsheprd demo reset [--preset NAME] [start options...]\n    Stop running demos and open a fresh one, inheriting the newest demo's\n    options unless overridden.\nsheprd demo pair [--simulator|--emulator|--device]\n    Print a pairing link for the newest demo started with --phone and\n    approve the phone that claims it.\nsheprd demo journal [--lines N] [--follow] [--kind EFFECT]\n    What the newest demo's requests would have done instead of doing it:\n    commands run, prompts sent, keys typed, PR/Beads/automation actions\n    (default 50 entries). --follow streams new entries as they arrive.\nsheprd demo tick [N]\n    Advance the newest running demo's simulation clock by N ticks (default 1).\nsheprd demo set AGENT working|blocked|done|idle|failed\n    Force agents matching AGENT (terminal address, app name, or `all`) into\n    a deterministic state.\nsheprd demo stats [--json]\n    Print runtime metrics for the newest running demo (hosts, terminals,\n    agents, chats, streams in flight, ticks, events sent/missed, journal).\n    These run here; your own Sheprd need not run."
        }
        "mcp" => {
            "sheprd mcp [serve]\n    Speak the Model Context Protocol on standard input and output, for an\n    MCP client (Claude Desktop, Claude Code, Codex, Cursor) that starts it.\n    Its tools read and drive what Sheprd shows or keeps, as these commands\n    do. Lists no tools until MCP server is on in Settings > General.\nsheprd mcp config [--client claude-code|claude-desktop|codex|cursor]\n    What to paste into a client so it starts this executable's server."
        }
        "worktree" => {
            "sheprd worktree groups\n    List the local Moonframe project groups with their IDs.\nsheprd worktree list\n    List app-kept Git workspaces on the caller's host; one sharing a main\n    checkout with another shows shared:checkout or shared:contended.\nsheprd worktree create [BRANCH] [--backend herdr|herdr-core|tmux|t3code] [--base REF] [--cwd DIR] [--agent NAME [--prompt TEXT]] [--yes]\n    --agent starts a herdr-core chat. --prompt supplies its first message\n    (up to 16 KiB). With --yes the chat opens in the background and the\n    command waits for it to accept the message.\nsheprd worktree open\nsheprd worktree delete\n    Open the create, existing-checkout, or delete dialog for the caller's\n    workspace; the user confirms in Sheprd. create works from any workspace,\n    open and delete from a Herdr 2 one. --base preselects the local branch\n    the new branch starts from.\n    create acts on the caller's workspace's repository, not the current\n    directory's: --cwd DIR branches the repository of DIR instead, through a\n    workspace open in it on the caller's host.\n    With --yes, create creates at once instead, without the dialog, on any\n    backend, and waits: the new worktree's workspace opens behind the\n    caller's, and its host, workspace, path, and branch print once it\n    exists. --base is then read as Git reads it: a local branch first, else\n    a remote branch (origin/main), a tag, or a commit, which the new branch\n    starts from without tracking it. Without BRANCH, a branch is generated, as the dialog proposes\n    one; without --backend, the dialog's choice is used. Works from a\n    terminal on this computer or an SSH host's Herdr 2 terminal; a setup\n    script not yet trusted still asks.\nsheprd worktree [status]\n    Whether the caller's worktree is muted. JSON also reports its backend when known.\nsheprd worktree mute|unmute\n    Silence its notifications, or let them through again. Mutes stay in\n    this app; nothing reaches the daemon."
        }
        "space" => {
            "sheprd space create [DIR] [--label NAME] [--backend herdr|herdr-core|tmux] [--focus|--no-focus]
    Create a new space (workspace) in the background on the caller's host,
    or on the selected host outside a workspace. Without --backend, picks
    the backend you used last (Herdr 1, Herdr 2, or tmux) when the host can
    run it, else the backend with the most open spaces, else your terminal
    backend setting. DIR defaults to the caller's workspace folder; --label
    sets its name. --focus switches the window to the new space. Waits until
    the first terminal starts and prints host, workspace ID, backend, label,
    folder, and pane ID. For just a chat, use `sheprd chat new --new-space NAME`.
sheprd space list
    Every space Sheprd keeps on the caller's host, Git checkout or not:
    one line each with ID, label, and folder, `own` after the caller's.
sheprd space close ID... [--force] [--dry-run]
    Close other spaces Sheprd keeps on the caller's host (Herdr 2, tmux,
    and worktree spaces; IDs from `sheprd space list`), as each one's
    menu Close does: their tabs close and their terminals end. Never the
    caller's own space; one with an agent working or waiting on you only
    with --force. --dry-run prints what would close. One line per ID: ID,
    outcome, label. Exits 1 when any stays open. Herdr 1 workspaces close
    with `herdr workspace close`.
sheprd space closed [list] [--repo PATH] [--gone] [--merged]
    The closed spaces the window's hosts keep: the dotted Spaces rows of
    folders whose last tab closed, kept so they can reopen. One line each:
    ID, folder (exists, gone, or unknown off this computer), last pull
    request, branch, label, and folder. --repo keeps one repository's (its
    main checkout, its Git directory, or a space's folder), --gone those
    whose folder no longer exists, --merged those whose pull request was
    merged; filters narrow together. Exits 4 when none match.
sheprd space closed forget ID... | --gone | --merged | --repo PATH | --all [--dry-run]
    Forget closed spaces, so their rows leave the sidebar: those named by
    ID (each must exist), those matching every filter given, or with --all
    every one. Only the way back is forgotten: no folder, branch, or
    terminal is touched, so nothing asks to confirm. --dry-run prints what
    would go and forgets nothing. Exits 4 when none match, 5 for an
    unknown ID."
        }
        "progress" => {
            "sheprd progress PERCENT [--label TEXT]\n    Show how far your work has come on your space's row in the sidebar:\n    PERCENT is 0 to 100 (15 or 15%), TEXT a short line such as\n    \"Running tests\". Report again as it moves; each layout draws it its\n    own way.\nsheprd progress busy|done [--label TEXT]\nsheprd progress failed [PERCENT] [--label TEXT]\n    Work with no known end, finished work (cleared after a few seconds),\n    or work that stopped short.\nsheprd progress clear\n    Remove it. A report nobody updates for 30 minutes goes by itself.\nsheprd progress [status]\n    What your space shows now. Reports stay in this app; nothing reaches\n    the daemon."
        }
        "feedback" => {
            "sheprd feedback [--wait SECONDS]\n    Notes the user sent this pane: page, review, and terminal notes that\n    were not typed into it. Exits 4 when there are none."
        }
        "checkpoint" => {
            "sheprd checkpoint [list]\n    The current directory's checkout's checkpoints, newest first.\nsheprd checkpoint create [LABEL...]\n    Take one now.\nsheprd checkpoint diff CHECKPOINT [CHECKPOINT]\n    What changed between two, or since one in the working tree (untracked\n    files included).\n    These run here, on the current branch; Sheprd need not run.\nsheprd checkpoint restore [CHECKPOINT]\n    Open the caller's checkout's checkpoints dialog in Sheprd with\n    CHECKPOINT chosen; the user confirms the restore there."
        }
        "scripts" => {
            "sheprd scripts [list]\n    The current directory's repository's worktree scripts\n    (.herdr/worktree.toml). Runs here; Sheprd need not run.\nsheprd scripts setup|run\n    Run one in a new tab of the caller's workspace (setup: linked worktrees\n    only). Sheprd asks before running a script it has not seen. The\n    archive script runs only when a worktree is removed in Sheprd."
        }
        "teleport" => {
            "sheprd teleport --to HOST\n    Open the teleport dialog for the caller's linked worktree, reviewing\n    HOST (a host ID or label). The user confirms the move there."
        }
        "fan-out" => {
            "sheprd fan-out PROMPT... [--agent KIND[:COUNT]]...\n    Open the fan-out dialog for the caller's repository with PROMPT and\n    these agents (claude, codex, ...; at most 6 in all) chosen once the\n    host's agents are known. The user starts it there."
        }
        "pr" => {
            "sheprd pr [status]|checks\n    The pull request of the caller's workspace's branch, as Sheprd last\n    looked it up (selected host only; sign in to GitHub first). Exits 4\n    when there is none.\nsheprd pr comments\n    Its review comments (the workspace must be the focused one).\nsheprd pr open\n    Open it in a browser tab.\nsheprd pr create\n    Open Create pull request in the Git popup for the focused local\n    checkout, using Sheprd's own GitHub sign-in. A core caller must itself\n    be the focused pane, not just share its workspace. Confirm with F6 then Enter\n    or a click. Changing checkouts cancels the action.\n    Nothing is pushed or created by this command. After confirmation,\n    read the result with pr status. Exits 6 while a menu, dialog, or Git\n    operation is open, 8 for remote or non-Git checkouts.\nsheprd pr merge\n    Open Sheprd's merge dialog for it (the workspace must be the focused\n    one); on a GitHub stack it lands the open pull requests below too. The\n    user picks the method and confirms there. Exits 1 with the reason when\n    it cannot merge yet, 6 while a menu or dialog is open.\nsheprd pr queue add|remove\n    Open the confirmation that adds it (with the open layers of its stack\n    below) to its base branch's merge queue, or takes it out.\nsheprd pr quota\n    Last reported GraphQL points and rate-limit retry delays for this\n    window's GitHub accounts. Reads cached state without a network request.\nsheprd pr review [URL] [--service ID] [--branch BRANCH]\n    Queue an asynchronous review on URL (a GitHub pull request or GitLab\n    merge request address; Sheprd need not run), or on the caller's\n    workspace's branch's pull request: on review service ID, or on every\n    enabled one signed in that offers reviews (see `sheprd review-service`).\n    --branch sets the repository's default branch (defaults to the PR's\n    base branch or main). `pr greptile` is `pr review --service greptile`."
        }
        "host" => {
            "sheprd host [list]\n    The window's hosts and their status. Herdr's `machine` command\n    manages saved hosts.\nsheprd host mute|unmute [HOST]\n    Silence a host's notifications as a whole, or let them through again,\n    by ID or label; absent, the caller's host. Works while it is offline.\nsheprd host pause|resume HOST | --tag TAG | --all\n    Pause a saved SSH or cloud host by ID or label, every saved host\n    carrying TAG, or with --all every saved remote host (leaving Local\n    connected): each stays listed, greyed, but Sheprd disconnects from\n    it until it is resumed. Its own Herdr and terminals keep running.\n    `host list` shows it as disabled.\nsheprd host select ID\n    Show that host in the window, as choosing it in the sidebar does.\nsheprd host setup\n    Open the window that sets up every other host like this computer:\n    herdr-core, sheprd-acp for chats, the coding agents installed here,\n    and the repositories the window shows here. The user picks and\n    confirms there; agents that need a sign-in ask one host at a time.\nsheprd host tag ID [TAG...]\n    Replace the tags that group that host in the sidebar and on paired\n    phones; with no tags, clear them.\nsheprd host update [HOST | --all]\n    Ask in Sheprd to update the Sheprd app running on an SSH or cloud\n    host, by ID or label (absent: the caller's), or with --all across\n    every connected host running Sheprd and this computer. The user\n    confirms once; each machine then checks or downloads, installs, and\n    restarts on its own (this computer updates after the remote requests\n    go out). Exits 4 when nothing can update. `host list` shows those\n    that offer a newer release."
        }
        "cloud" => {
            "sheprd cloud [list]\n    Saved cloud machines (Sheprd need not run).\nsheprd cloud add\n    Open the settings that add a machine.\nsheprd cloud setup ID\n    Run the setup script from [cloud] in config-gpui.toml again on a saved\n    machine, named by its ID or label, in a new tab once it is shown.\nsheprd cloud images [list]\n    Sandbox images built from projects' .herdr/sandbox/Dockerfile or dev\n    container (Sheprd need not run). Exits 4 when there are none.\nsheprd cloud images build [PROVIDER]\n    Build the caller's repository's images ahead of a dispatch, for\n    PROVIDER (container, daytona) or every provider that holds them.\n    Settings > Cloud devices shows progress, logs, and Reset.\nsheprd cloud create PROVIDER [--count N] [--template T] [--preset P]\n                        [--sandbox] [--no-install] [--no-setup]\n    Ask in Sheprd to create N machines (at most 16). The user confirms\n    there, once for all of them; prints the batch to follow. Each is ready\n    once saved, with Herdr installed and the [cloud] setup script run.\n    --template and --preset are Coder's, by name; --sandbox is Azure's.\nsheprd cloud exec ID [--timeout S] [--cwd DIR] -- COMMAND...\n    Run COMMAND on a saved machine through the app's own connection to\n    it, with no input, for at most S seconds in all (default 120, at most\n    600). Its stdout and stderr come back as they are, each cut to its\n    end; exits 0 when it did, 1 otherwise. --cwd ~/x is under its home.\nsheprd cloud destroy ID... | --batch BATCH\n    Ask in Sheprd to delete saved machines at their providers and forget\n    them (a provider that cannot delete one only forgets it). The user\n    confirms there, once for all of them; prints the batch to follow.\nsheprd cloud wait BATCH [--timeout S]\n    Each machine of the batch once all are settled, or after S seconds\n    (default 60, at most 600), with its ID once made. Exits 0 when all went\n    as asked, 1 when one failed or the user said no, 4 while it is still\n    going.\nsheprd cloud batches\n    The batches Sheprd keeps."
        }
        "ports" => {
            "sheprd ports [list]\n    Ports the caller's workspace's processes listen on, and forwards.\n    Listening ports are known only while show_listening_ports is on.\nsheprd ports forward|unforward PORT\n    Forward a port of the workspace's SSH host to this machine, or stop.\nsheprd ports open PORT\n    Show localhost:PORT in a browser tab, forwarding it first if remote.\nsheprd ports all\n    Every TCP port this computer's user listens on, whoever started it:\n    process, pid, directory, uptime, and the workspace that started it.\n    macOS and Linux only. Exits 4 when nothing listens.\nsheprd ports stop|pause PORT\n    Ask in Sheprd to stop (SIGTERM, then SIGKILL) or pause (SIGSTOP) the\n    processes listening on PORT of this computer. Nothing is signalled\n    until the user confirms there. Exits 6 while a dialog is open.\nsheprd ports resume PORT\n    Resume (SIGCONT) a paused process listening on PORT."
        }
        "notifications" => {
            "sheprd notifications [status]\n    Whether sheprd-notify, which posts system notifications about this\n    computer's agents while Sheprd is closed, is installed and running, the\n    delivery and when-closed settings it follows, and its last post or error.\n    Settings > Notifications turns it on or off.\n    Runs here; Sheprd need not run. Exits 4 when sheprd-notify is missing."
        }
        "processes" => {
            "sheprd processes [--pane ID | --terminal ID]\n    Show CPU and memory for processes in a Herdr pane, herdr-core terminal,\n    or tmux terminal. Defaults to the calling pane or terminal.\n    Runs here; Sheprd need not run."
        }
        "usage" => {
            "sheprd usage\n    AI plan usage on the window's selected host.\nsheprd usage pick\n    The agent the Agent button would start a chat with now: the one last\n    started or picked, unless its plan is spent or close to its limit and\n    another installed agent's is not. Lists each installed agent's room\n    (ample, unknown, tight, spent) as the status bar last read it. Exits 4\n    when no agent can start."
        }
        "security" => {
            "sheprd security\n    Private vulnerability reports in triage (titles only) and open\n    Dependabot alerts of the github.com repositories the window's\n    workspaces hold, most severe first, as the Security section last read\n    them (sign in to GitHub first). Exits 4 when there are none.\n    `ui panel security` shows the section.\nsheprd security open REPOSITORY ALERT|GHSA\n    Show alert ALERT (its number) or private report GHSA (its GHSA ID) of\n    REPOSITORY (owner/name) in the Security section, beside its list, as\n    the section last read it."
        }
        "automation" => {
            "sheprd automation approve FILE [--host ID]\n    Open the approval of the automation script FILE in Sheprd: its plan,\n    caps, and content hash, for the user to approve or cancel. Nothing is\n    approved by this command. FILE is the script's path on the host, as\n    `sheprd-automate status` lists it; --host names a host by ID or label\n    (default: the caller's host). Exits 5 when the host does not list the\n    script, 6 while a dialog is open. `ui panel automations` shows the\n    section.\nsheprd automation run FILE|NAME [--trigger TRIGGER] [--host ID] [--selection | --space ID|PATH | --pane ID | --pr REF | --issue REF | --repo PATH | --file PATH]...\n    Start an already-approved automation script on its host. Never approves\n    a script. `--selection` passes the window's active selection (selected\n    spaces, open PR/issue, focused chat, or focused space); explicit input\n    flags may repeat for a single kind. Without input flags, `pr` and `pane`\n    actions default to the caller's pane."
        }
        "system" => "sheprd system\n    The window's selected host's load, when Sheprd samples it.",
        "capacity" => {
            "sheprd capacity [--range 24h|7d|30d|90d]\n    Each device's CPU and memory over the range (default 30d) from the\n    capacity history Sheprd records while it runs, as the Usage\n    section's Machines page shows it: a step every 30 minutes, 4 hours,\n    1 day or 2 days, each its busiest half hour, and a verdict (collecting,\n    headroom, tight, upgrade) with its reason. Exits 4 when no device has a\n    host to sample."
        }
        "remote" => {
            "sheprd remote [status]\n    Whether remote control is on and its daemon runs: the addresses it\n    serves, its certificate fingerprint, paired and connected devices, its\n    relays, and the web share's address when [remote] web_share is on.\nsheprd remote devices\n    The paired devices, with when each was last seen. Exits 4 when there\n    are none.\nsheprd remote push-status\n    How iPhone pushes leave this computer: off, or through the push relay\n    (push.sheprd.org), and whether the last alert and Live Activity push\n    worked, then each linked SSH or cloud host's mode, asked there\n    over SSH. Read-only: the push relay is turned off or on in\n    Settings > Remote control.\nsheprd remote test-push\n    Send each paired iPhone registered for alerts one test alert now,\n    through the push relay, and say what came of each, as the phone's own\n    Send Test Push does. Exits 4 when none was sent (the push relay is\n    off, or no phone registered) and 1 when one failed.\nsheprd remote pair [--address HTTPS_ORIGIN]\n    Open the pairing window in Sheprd. Tailscale is preferred by default;\n    choose an address in the window or pass one from remote status.\n    The QR and its token show only there; the user approves the device there.\nsheprd remote revoke DEVICE\n    Ask in Sheprd to revoke a paired device, named by its ID or name;\n    the user confirms there.\nsheprd remote restart\n    Restart the daemon from the binary beside Sheprd, as after a\n    rebuild or update; phones reconnect on their own. Exits 6 while the\n    service is already changing.\nsheprd remote relays token ENDPOINT [--clear]\n    Keep this computer's listen token for a private relay, read from\n    standard input (never an argument; a terminal is refused), or with\n    --clear forget it. Works before the relay is in [remote] relays.\n    Exits 2 for a bad address or token; the token is never printed.\nsheprd remote add-link\n    Open Add Device > Nearby Sheprd with another computer's pairing link\n    (its Pair device > Copy link), read from standard input (never an\n    argument; a terminal is refused). The user clicks Pair there. Exits 2\n    for text that is no pairing link; the link is never printed.\nsheprd remote shares\n    Active read-only shared sessions on this computer (no link secrets),\n    with the link-preview card a link shows, if any, and how many guests\n    are watching now. Exits 4 when there are none.\nsheprd remote share [--pane ID]\n    Open the Share this session dialog in Sheprd for ID (default: the\n    caller's or open chat pane); the owner previews and confirms there.\n    pair, devices, shares, revoke, and restart exit 1 while remote control is off."
        }
        "phone" => {
            "sheprd phone [list]\n    The phones connected that let agents on this computer open screens:\n    the Sheprd app open, with Let agents open screens on for this\n    computer there. Exits 4 when there are none.\nsheprd phone state\n    The screen the phone shows: a tab, or one of this computer's chats,\n    terminals, or workspaces; nothing for another computer's.\nsheprd phone open [PANE]\n    Show a pane on the phone: its chat, else its terminal. Without PANE,\n    your own pane.\nsheprd phone open home|workspaces|prs|settings|new-workspace\nsheprd phone open chat PANE|term PANE\nsheprd phone open workspace|changes [WORKSPACE]\n    Show a tab, a chat or terminal, or a workspace or its changes\n    (default: your workspace).\nsheprd phone targets\n    List Settings pages and highlight targets.\nsheprd phone open settings [PAGE]\nsheprd phone highlight TARGET\nsheprd phone guide TEXT [--highlight TARGET]\nsheprd phone guide --clear\n    Open a Settings page, point out a control, or update one persistent\n    banner (three lines including source). --clear dismisses it; a tap\n    dismisses it and opens your own chat. These commands do not change\n    settings.\nsheprd phone show TEXT\n    Put a note in front of the person on the phone, from this\n    computer's agent; a tap on it opens your own chat.\nsheprd phone paste [TEXT]\n    Put TEXT, else the text piped in (up to 16 KiB, kept as it is), on\n    the phone's clipboard for the person to paste, with a note saying\n    so. It stays on that phone only, for 10 minutes. Pipe a secret\n    rather than typing it on the command line.\nsheprd phone relay add URL [--token-stdin]\n    Ask the person to approve the relay in Settings > Relays on the phone.\n    A private relay's listen token goes with it: the one piped in with\n    --token-stdin, else this computer's own for that relay. The phone\n    shares relay and token with each of its computers, which then listen\n    there too.\nsheprd phone luau DIR [--screen NAME] [--watch]\nsheprd phone luau DIR --reset\n    Lay a Luau screen's .luau files (the folder named as the app's,\n    pull-requests) over the ones the app bundles, reload it keeping its\n    state, and print what loading them found: problems, warnings, logs.\n    --watch pushes again on every save, and every 3 seconds a save the\n    phone did not take; --reset goes back to the bundled files. A debug build of the app only. Exits 1 on problems.\nsheprd phone share FILE\n    Copy a file for paired phones and print a seven-day chat link. For an\n    iOS (.ipa) or Android (.apk) app, also open its install link on a relay\n    that serves them and print its page, which installs it over the air for\n    an hour.\nsheprd phone snapshot [--out FILE]\n    A picture of what the phone shows: written to FILE, else its path\n    printed. Refused while anything of another computer's shows.\nsheprd phone links [COMPUTER]\n    How the phone reaches each paired computer: online, offline and why,\n    the address in use, and when last seen. With COMPUTER (its name on\n    the phone, or device id there), also each address's last try in the\n    order the phone tries them, the relay last, and its recent link log.\n    Another computer's addresses, device id, and log stay on the phone:\n    its tries show by kind of address only.\nsheprd phone retry [COMPUTER]\n    Make the phone retry every link not online now, or reconnect\n    COMPUTER's. Works while the app is locked, which ignores COMPUTER.\nsheprd phone open computer COMPUTER\n    Show a paired computer's page, with its addresses' last tries.\n    Phone-driving commands take --device ID|NAME; the phone used last is the\n    default. Exits 1 when the phone refuses (locked, or agents turned\n    off, an app too old for the command, or no paired COMPUTER by that\n    name), 2 for a blank or overlong note or paste, 5 for a pane or workspace not\n    here, 7 when it does not answer."
        }
        "fleet" => {
            "sheprd fleet [status]\n    The fleet as this computer's daemon keeps it: members, hosts, who\n    admitted or added each, and how many computers may reach each host.\n    Exits 4 when this computer is in no fleet.\nsheprd fleet members|hosts\n    One of those lists.\nsheprd fleet open\n    Show Settings > Fleet, where computers this Sheprd reaches are\n    invited and hosts shared.\nsheprd fleet remove MEMBER\nsheprd fleet remove-host HOST\n    Ask in Settings > Fleet to remove a member (by ID or name; the user\n    picks why there, which decides what goes with it) or a host\n    everywhere. Nothing is removed until the user confirms there.\nsheprd fleet scrub MACHINE\n    Ask in Settings > Fleet to remove every way a fleet reaches a machine\n    this Sheprd connects to (by device ID or name): its authorized_keys\n    lines and the relay agent's entries, over SSH. The last resort for a\n    host no member can reach or a fleet that is gone; the user confirms\n    there.\nsheprd fleet invite MACHINE|--all\n    Ask in Settings > Fleet to invite a computer this Sheprd reaches that\n    is in no fleet (by device ID or name), or every such computer at once.\n    The user confirms there.\nsheprd fleet join [MACHINE]\n    Offer in Settings > Fleet to join the fleet a computer this Sheprd\n    reaches is a member of, while this computer is in none. The user\n    clicks Join there.\nsheprd fleet update\n    Ask in Sheprd to update Sheprd across every reachable computer and\n    Sheprd host in the fleet, plus this computer. The user confirms once;\n    each machine then checks or downloads, installs, and restarts on its\n    own (this computer updates after the remote requests go out). Exits 4\n    when nothing can update."
        }
        "share" => {
            "sheprd share [catalog]\n    List the hosts, projects, open worktrees (with PR numbers), installed ACP\n    agents (with models, thinking levels, and modes), and open chats offered\n    to the macOS share sheet.\nsheprd share dispatch --project PATH [--host ID] [--branch NAME] [--title TITLE]\n    [--agent AGENT] [--model ID] [--thought ID] [--mode ID] [--auto-accept]\n    [--image PATH]... [--no-focus] [--prompt TEXT | PROMPT...]\n    Create a new Git worktree on HOST, start an ACP chat with AGENT and\n    the chosen model/thinking/mode, attach up to 4 screenshots, and send\n    the prompt.\nsheprd share dispatch --workspace ID [--host ID]\n    [--agent AGENT] [--model ID] [--thought ID] [--mode ID] [--auto-accept]\n    [--image PATH]... [--no-focus] [--prompt TEXT | PROMPT...]\n    Start a new ACP chat with AGENT inside an existing worktree/workspace\n    on HOST, attach up to 4 screenshots, and send the prompt.\nsheprd share dispatch --pane ID [--host ID] [--image PATH]... [--no-focus] [--prompt TEXT | PROMPT...]\n    Send screenshots and a prompt directly to an existing ACP chat pane."
        }
        "review-service" => {
            "sheprd review-service [list]\n    The review services Sheprd reads findings from (Settings > Providers >\n    Review services): id, kind, URL, whether each is on and signed in.\n    Runs here; Sheprd need not run. Exits 4 when there are none.\nsheprd review-service check URL [--api-key KEY] [--pr URL [--trigger]] [--tenant ORG]\n    Check that the server at URL works with Sheprd: OAuth (when offered,\n    signing in without a browser if it approves on its own), a bad token\n    refused with 401, tools/list, then each tier: account, findings,\n    reviews, security. The key may come from SHEPRD_REVIEW_API_KEY instead.\n    --pr calls the findings and review tools on a pull request the server\n    knows; --trigger queues a real review there. Runs here. Exits 1 when a\n    check fails. The sheprd-review-services skill tells how to build one."
        }
        "suggest" => {
            "sheprd suggest [list]\n    The suggestions waiting, newest first: key, title, what taking it does,\n    age, and why. Exits 4 when there are none.\nsheprd suggest add TITLE (--prompt TEXT [--agent AGENT] | --open SECTION)\n    [--reason TEXT] [--key KEY]\n    Offer a suggestion in the status bar's suggestions chip and the next\n    Welcome back card. Taking it starts a chat with AGENT (else Claude when\n    the window offers it, else the first agent offered) sending TEXT as its\n    first prompt (at most 8 KB), or shows SECTION (usage, pull-requests,\n    issues, tasks, security, automations, ports, traces, memory, overview,\n    workspaces). One with the same KEY is replaced. Not offered while KEY\n    was dismissed in the last day or Settings turns command suggestions\n    off; the answer says so.\nsheprd suggest dismiss KEY\n    Withdraw it; KEY is not suggested again for a day.\nsheprd suggest show\n    Show the waiting suggestions in the window's Welcome back card. Exits 4\n    when there are none."
        }
        "mod" => {
            "sheprd mod [list]\n    The mods the window runs, where each draws, and any error. Mods are\n    folders in <config>/sheprd/gpui-mods; saving a file reloads its mod.\n    Exits 4 when there are none.\nsheprd mod reload NAME\n    Read a mod's files again now.\nsheprd mod open NAME\n    Show a mod's activity bar app in the window's body. Exits 5 when no\n    running mod of that name has one, 8 while the activity bar is off.\nsheprd mod panel [show|hide|toggle]\n    The panel of mod sections on the window's right: whether it shows and\n    which mods have a section, or show, hide, or toggle it.\nsheprd mod logs NAME [--lines N]\n    The last lines it wrote with sheprd.log (default 50, at most 200).\nsheprd mod check DIR\n    Load a mod folder, run its init and view once, and report what it\n    draws. Runs here; Sheprd need not run. Exits 1 with the error and\n    its line when the mod is invalid."
        }
        "modal" => {
            "sheprd modal [list]\n    List active persistent window/global modals and progress pills.\nsheprd modal show|urgent --title TITLE [--scope window|all] [--choices 'A|B'] [--quick-reply] [--cue CUE] [--spaces current|all] [BODY...]\n    Show a persistent modal in this window or floating above all apps (urgent follows every Space; --spaces sets which).\nsheprd modal countdown --title TITLE [--seconds N] [--scope window|all] [--spaces current|all] [BODY...]\n    Show a timed countdown brake-pedal confirmation modal.\nsheprd modal otp [--title TITLE] [--spaces current|all] [BODY...]\n    Ask for a masked 2FA/OTP code.\nsheprd modal oauth --url URL [--code CODE] [--title TITLE] [--spaces current|all] [BODY...]\n    Open a browser OAuth / device-code handoff HUD.\nsheprd modal secret --key NAME --dest env-file:PATH|keychain:NAME [--title TITLE] [--reason TEXT] [--save-keychain]\n    Request a secret injected directly into a private 0600 env file or vault, never entering chat history or LLM context.\nsheprd modal progress --title TITLE [--percent 0..100] [--step TEXT] [--done] [--spaces current|all]\n    Update the floating always-on-top Dynamic Progress Pill, shown on the current Space unless --spaces all.\nsheprd modal runbook --title TITLE 'agent: Step 1 | you: Tap YubiKey'\n    Pin a shared human + agent runbook checklist to this window.\nsheprd modal drop [--title TITLE] [--accept '.png,.ips'] [--scope all|window] [--spaces current|all]\n    Open a floating file drop-zone asking the user to attach a file.\nsheprd modal diff [--title TITLE] [--file PATH] DIFF...\n    Show a focused one-item diff approval sheet.\nsheprd modal spotlight --title TITLE --target TARGET [--step '1/2'] [BODY...]\n    Point a guided spotlight callout at a pane, line, or worktree.\nsheprd modal cue yubikey|decision|secret|countdown|done\n    Play a semantic audio + Edge Light cue.\nsheprd modal clear [--id ID | --all]\n    Clear active modals/pills for this pane (or --all)."
        }
        "search" => {
            "sheprd search symbol|file QUERY... [--limit N]\n    Go to Symbol or Go to File over the current directory's checkout,\n    printing paths relative to its root. Runs here; Sheprd need not run."
        }
        "config" => {
            "sheprd config [path]\n    The settings files.\nsheprd config get KEY\n    The setting's value, as TOML: your override, else the default.\nsheprd config set KEY VALUE\nsheprd config unset KEY\n    Change a setting in config-gpui.local.toml. VALUE is read as TOML\n    (14, true, [\"a\"], { show = true }), else as text. A value or key\n    Sheprd would not load is refused and the file left as it was.\n    A running Sheprd applies the change at once. KEY is dotted, such\n    as terminal.size. Unsetting a key that is not set exits 4.\nsheprd config check\n    Report settings that do not load and unknown keys, and, when Sheprd\n    runs, fonts that are not installed; exits 1 when there are any.\nsheprd config reload\n    Reread Herdr's config and this app's.\nOnly reload needs Sheprd running."
        }
        "theme" => {
            "sheprd theme [list]\n    The themes there are; * marks the selected one.\nsheprd theme set NAME...\n    Choose and save a theme, or light:NAME,dark:NAME to follow the\n    system appearance. Saved even when Sheprd is not running."
        }
        "font" => {
            "sheprd font [list]\n    The installed font families.\nsheprd font set NAME...\nsheprd font reset\n    The font of every face; reset goes back to the default.\nThese need Sheprd running, which knows the installed fonts."
        }
        "language" => {
            "sheprd language [status]\n    The language set, and the locale Sheprd shows: the best match for\n    the setting, else en-US.\nsheprd language list\n    The languages available for direct selection, each named in itself,\n    and the en-XA and en-XB pseudo-locales.\nsheprd language set system|TAG\n    Save the language setting: system follows the OS's languages; TAG is\n    a BCP 47 tag such as fr-CA. A running Sheprd switches at once.\nOnly status asks Sheprd; without it, status reports what it would show."
        }
        "keybinds" => {
            "sheprd keybinds [list]\n    The window's shortcuts.\nsheprd keybinds check\n    Herdr's custom commands this client cannot reach; exits 1 if any."
        }
        "caffeine" => {
            "sheprd caffeine [status]\nsheprd caffeine on|off|toggle [--for 90s|30m|2h]\n    Keep the display and the machine awake. With --for (at most 24h),\n    caffeine turns off then, unless it was changed in the meantime."
        }
        "sound" => {
            "sheprd sound [list]\n    The notification sounds.\nsheprd sound play [done|request]\n    Play one now, from the file Herdr's sound settings name or the\n    built-in one."
        }
        "bell" => "sheprd bell\n    Ring the system bell, as a terminal bell does.",
        "events" => {
            "sheprd events [--after CURSOR] [--wait SECONDS] [--kind KIND]... [--follow]\n    What happened since CURSOR, the INSTANCE:SEQ the last call printed:\n    windows and tabs opening and closing, notes, host status, and cloud\n    batches. A cursor\n    from an earlier app run gets everything this run kept. --follow keeps\n    printing until interrupted. Kinds:\n    window_opened, window_closed, window_focused, tab_opened, tab_closed,\n    feedback, note, host, cloud_batch."
        }
        "wait" => {
            "sheprd wait feedback|window|online|tab-closed ID [--timeout SECONDS]\n    Wait (default 60, at most 600 seconds). Exits 4 when time runs out."
        }
        "run" => {
            "sheprd run COMMAND\n    Run an app command by its [keybindings] name, as the command palette\n    does, for example toggle_sidebar. See `commands`."
        }
        "commands" => "sheprd commands\n    The commands `run` accepts, with their shortcuts.",
        "logs" => {
            "sheprd logs [--lines N] [--path]\n    The app's latest log records (default 100, at most 5000), or the log file's path.\n    Runs here; Sheprd need not run. Exits 4 when there is no log yet."
        }
        "update" => {
            "sheprd update [status]\nsheprd update check\n    Ask for the latest release. Never downloads or installs. Local\n    builds report updates as off.\nsheprd update install\n    Show the app's update dialog; the user installs from there.\n    Another Sheprd that reaches this machine over SSH runs it with\n    --confirmed once its user approved the update there, and the app\n    then downloads, installs, and restarts. --confirmed is refused from\n    this app's own panes and terminals."
        }
        "diagnostics" => {
            "sheprd diagnostics bundle PATH\n    Write build information, settings diagnostics, your settings\n    overrides, and recent logs to a new file at PATH for a bug report,\n    with home paths shortened and secret-looking values redacted. Read\n    it before sharing. Never replaces an existing file. Runs here."
        }
        "integrations" => {
            "sheprd integrations [list]\n    The agent integrations Herdr offers the window's host. Install them\n    from Sheprd's integrations settings.\nsheprd integrations install-skill\n    Install or update the agent skill for Claude Code and other agents.\n    Runs here; Sheprd need not run."
        }
        _ => "",
    }
}

/// Usage for one family, or the list of families.
pub(super) fn usage(name: Option<&str>) -> String {
    match name {
        Some("browser") => BROWSER.to_owned(),
        Some(name) => format!("{}\n\n{COMMON}", family(name)),
        None => {
            let mut text = String::from("sheprd COMMAND ... [--json] [--window ID]\n\n");
            for (name, summary) in FAMILIES {
                text.push_str(&format!("  {name:<14}{summary}\n"));
            }
            text.push_str("\nRun `sheprd COMMAND --help` for one command's usage.\n\n");
            text.push_str(COMMON);
            text
        }
    }
}
