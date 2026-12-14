/* Sheprd feature directory, rendered by site.js.
   Sources and release notes in design/sheprd-website/FEATURE-INVENTORY.md.
   status: shipped (in releases, on by default) | optin (in releases, off by default)
           | experimental (docs or UI say so) | beta (closed beta), source (in the code, release unverified) | planned
   where:  platform caveat, empty when it works on macOS, Linux and Windows. */
(function () {
  "use strict";

  var STATUS = {
    source: { label: "In source", cls: "st-source" },
    shipped: { label: "Shipped", cls: "st-shipped" },
    optin: { label: "Opt-in", cls: "st-optin" },
    experimental: { label: "Experimental", cls: "st-experimental" },
    beta: { label: "Closed beta", cls: "st-beta" },
    planned: { label: "Planned", cls: "st-planned" }
  };

  var AREAS = [
    { id: "terminals", name: "Terminals & agents", blurb: "Native panes for every agent CLI you already use." },
    { id: "chat", name: "Native agent chat", blurb: "ACP chats drawn as a real chat, not a terminal." },
    { id: "workspaces", name: "Workspaces & worktrees", blurb: "One row per checkout, with the status that matters." },
    { id: "parallel", name: "Parallel work", blurb: "Dispatch, fan out, teleport and roll back." },
    { id: "git", name: "Review & Git", blurb: "Read the diff, leave notes, commit, push, open the PR." },
    { id: "orchestrate", name: "Issues & pull requests", blurb: "From an issue to an agent in one click." },
    { id: "hosts", name: "Hosts & cloud", blurb: "Local, SSH, WSL, containers and cloud machines." },
    { id: "browser", name: "Browser & previews", blurb: "Pages beside the terminal, with notes for the agent." },
    { id: "usage", name: "Usage & system", blurb: "Plan limits and machine load where you can see them." },
    { id: "look", name: "Look & feel", blurb: "Themes, layouts, fonts and keyboard control." },
    { id: "extend", name: "Mods, automations & CLI", blurb: "Extend the app; let agents drive it." },
    { id: "phone", name: "Phone, tablet & watch", blurb: "Answer your agents away from the desk." },
    { id: "sharing", name: "Sharing & collaboration", blurb: "Share work with other people." },
    { id: "trust", name: "Updates & trust", blurb: "Signed updates, keychain secrets, logs that stay local." }
  ];

  // [area, name, description, status, where]
  var ROWS = [
    ["terminals", "Native terminal painting", "Sheprd draws terminal cells, splits, colors and cursors natively with Rust and GPUI.", "shipped", ""],
    ["terminals", "Choose your terminal backend", "Use the bundled backend or choose another, including tmux, in Settings → Tabs. Existing panes keep their original backend.", "shipped", "tmux must be installed on the host"],
    ["terminals", "Sessions outlive the window", "The terminal server owns every process. Close, detach or update the app and your agents keep running.", "shipped", ""],
    ["terminals", "Agent status everywhere", "Idle, working, blocked and done dots on every tab, row and badge, from the server's own snapshot.", "shipped", ""],
    ["terminals", "Find, copy mode, smooth scroll", "Scrollback search, a Vim-like keyboard copy mode, pixel-smooth scrolling and OSC 52 clipboard.", "shipped", ""],
    ["terminals", "Images and file drops", "Paste or drop images into agents; dropped files are uploaded first on SSH hosts.", "shipped", "Uploads: macOS and Linux"],
    ["terminals", "Annotate terminal text", "Select output, write a note, send it to the agent in that pane.", "shipped", ""],
    ["terminals", "Accessible terminal", "Terminal text exposed to VoiceOver, Narrator and NVDA, with dictation and IME composition.", "shipped", ""],
    ["chat", "ACP chats", "Chat with Antigravity, Claude Code, Codex, Copilot, Gemini, Kimi Code, Muse Code, OpenCode or Pi. Inspect plans, permissions and tool changes.", "shipped", "Local and SSH hosts"],
    ["chat", "Chat layouts", "Timeline, Bubbles, Terminal, Document and Cards views of the same conversation.", "shipped", ""],
    ["chat", "Rich messages", "Markdown, equations, Mermaid, images and small interactive cards agents can send.", "shipped", "Live HTML: macOS, Windows and Linux on X11 or XWayland"],
    ["workspaces", "Worktree sidebar", "Linked worktrees nest under their checkout with PR number, diff counts, ahead/behind and agent status.", "shipped", ""],
    ["workspaces", "New worktree, agent included", "Name a branch or pick a PR or issue; the new checkout opens with Claude Code or Codex already running.", "shipped", "Agent start: macOS and Linux"],
    ["workspaces", "Worktree scripts and notes", "Trusted setup, run and archive scripts per repo, and one-line notes on each checkout.", "shipped", ""],
    ["workspaces", "Overview: what needs you", "Agents waiting on you, failed runs and finished work to review, with snooze, pin and reopen.", "shipped", ""],
    ["workspaces", "Command palette", "Double-Shift palette over workspaces, agents, commands and projects with live pane preview.", "shipped", ""],
    ["workspaces", "Go to File, Go to Symbol", "Fast symbol and file search over local checkouts; open in your editor or a code tab.", "shipped", ""],
    ["workspaces", "Editor groups", "Side-by-side groups with draggable tabs, restored with the window.", "shipped", ""],
    ["parallel", "Smart Dispatch", "Ranks connected machines by spare cores and load, then lets you choose where to create the worktree.", "shipped", "macOS and Linux clients"],
    ["parallel", "Fan-out", "One prompt across several agents and machines; compare the results, keep one, clean up the rest.", "shipped", "macOS and Linux clients"],
    ["parallel", "Teleport", "Move the branch, edits and pane layout. Programs restart and compatible agent sessions resume.", "shipped", "macOS and Linux clients"],
    ["parallel", "Agent checkpoints", "A hidden Git snapshot at every agent turn, newest 50 per branch; diff or restore any of them.", "shipped", "Windows clients: not for SSH hosts"],
    ["parallel", "Move panes between devices", "Move a pane to a new tab, workspace or another machine with its agent session.", "shipped", "macOS and Linux clients"],
    ["git", "Review Changes", "PR-style diff of uncommitted or branch changes, unified or split, with notes you send to the agent.", "shipped", "Local checkouts"],
    ["git", "Commit, push, open the PR", "The title-bar Git menu commits, pushes, creates and merges pull requests and shows checks.", "shipped", ""],
    ["git", "PR badges", "Each worktree shows its PR colored by checks, reviews and merge state.", "shipped", "Needs GitHub sign-in"],
    ["git", "Code search index", "A heuristic symbol index across Rust, Swift, Go, Python, TypeScript, Java and more.", "shipped", ""],
    ["orchestrate", "Issues across repositories", "GitHub, GitLab and Beads issues from every repository in the window, filtered and sorted.", "shipped", ""],
    ["orchestrate", "Pull request board", "PRs grouped by what they wait on: your review, yours to fix, ready to merge. Comment and merge in place.", "shipped", "GitHub; GitLab MRs not yet"],
    ["orchestrate", "Dispatch an agent from an issue", "Pick agent, model and branch; a worktree is created and the agent starts. Or run a read-only PR review.", "shipped", ""],
    ["orchestrate", "Security inbox", "Dependabot alerts and private vulnerability reports across your repositories, most severe first.", "shipped", "github.com"],
    ["orchestrate", "GitHub and GitLab sign-in", "Device flow, the GitHub CLI or a token; several accounts; GitLab OAuth or tokens, self-managed too.", "shipped", ""],
    ["hosts", "Saved SSH machines", "Every machine in one sidebar, one shared login per host, MFA hosts through your ControlMaster.", "shipped", "Windows: no connection sharing"],
    ["hosts", "All Devices view", "Spaces and agents across every machine, with a two-hour activity heatmap per device.", "shipped", ""],
    ["hosts", "Nearby machine suggestions", "Suggests hosts from your SSH config, Tailscale peers and Bonjour.", "shipped", ""],
    ["hosts", "Ports and forwarding", "Listening ports per workspace; click to open, tunnelled automatically from remote machines.", "shipped", "Forwarding: macOS and Linux"],
    ["hosts", "WSL distributions", "WSL distributions as devices, with load, usage, ports and checkpoints.", "shipped", "Windows"],
    ["hosts", "Containers per agent", "Isolated Docker or Podman containers with limits and idle auto-stop, built from your project's image.", "shipped", "macOS and Linux clients"],
    ["hosts", "Coder and Azure", "Create Coder workspaces and Azure VMs or Container Apps sandboxes as devices.", "shipped", "macOS and Linux clients"],
    ["hosts", "More cloud sandboxes", "Daytona, Fly Sprites, Boat, Railway and self-hosted OpenSandbox.", "experimental", "macOS and Linux clients"],
    ["browser", "Browser tabs", "Web pages beside your terminals; agents open their previews there with one command.", "shipped", "macOS, Windows and Linux on X11 or XWayland"],
    ["browser", "Page annotations and picks", "Pin notes to elements, text or regions and send them to the agent; mockups return the variant you pick.", "shipped", "macOS, Windows and Linux on X11 or XWayland"],
    ["browser", "VS Code and px0 tabs", "VS Code for the Web and the px0 review workbench as tabs in a space.", "shipped", "macOS, Windows and Linux on X11 or XWayland"],
    ["usage", "Plan usage for 85+ AI services", "Claude, Codex, Copilot, Cursor, Gemini, OpenRouter and many more: closest-to-limit in the status bar, details on click.", "shipped", ""],
    ["usage", "Machine load", "CPU, memory, disk and uptime per machine, read over SSH for remote hosts.", "shipped", ""],
    ["usage", "GPU and network quality", "GPU and VRAM load, and latency and loss in the status bar.", "optin", ""],
    ["usage", "Keep awake", "One click keeps the machine awake while agents work, or for a set time from the CLI.", "shipped", ""],
    ["look", "Hundreds of themes", "Built-ins plus every Ghostty theme, live preview, favorites, light and dark pairs that follow the OS.", "shipped", ""],
    ["look", "Sidebar and tab layouts", "Comfortable, compact, superset, orca, minimal and more; seven tab styles; status indicator sets.", "shipped", ""],
    ["look", "Fonts, backdrop, contrast", "Four font roles, translucent or picture backdrops, Mica on Windows 11, and a contrast floor for app marks.", "shipped", ""],
    ["look", "Rebind everything", "A shortcuts editor with per-platform profiles and prefix chords.", "shipped", ""],
    ["look", "Languages", "English and Korean, plus partial Japanese and Simplified Chinese with English fallback.", "source", "Desktop"],
    ["extend", "Mods in Luau", "Sandboxed scripts that add status items, sidebar sections, panels, palette commands or whole apps, live-reloaded.", "shipped", ""],
    ["extend", "Automations", "Scheduled Luau jobs that pull, test, start agents and notify, run only after you approve the exact script.", "shipped", ""],
    ["extend", "Command line (CLI)", "Control Sheprd over a local socket. Manage pages, notes, checkpoints, Teleport, cloud hosts, usage and more.", "shipped", ""],
    ["extend", "Managed agent skills", "Installs skills so Claude Code and other agents know how to use the app, with your consent.", "shipped", ""],
    ["phone", "Remote control from any phone", "An installable web app served from your computer: follow chats, answer questions, get Web Push.", "optin", "Any modern phone browser"],
    ["phone", "Pairing approved on both screens", "QR plus a matching code, then Allow on the desktop. Its own certificate authority, over LAN or Tailscale.", "optin", ""],
    ["phone", "One phone, every machine", "Approving a phone also enrols it on the SSH and cloud machines your computer uses.", "optin", ""],
    ["phone", "Native iPhone and iPad app", "See all your computers in Home, dictate prompts and use the terminal or iPad split view.", "shipped", "iPhone and iPad"],
    ["phone", "Live Activities, widgets, Watch", "Lock-screen progress, Needs-You widgets, Controls, Siri, and an Apple Watch companion.", "experimental", "Apple devices · support varies"],
    ["phone", "Nearby pairing", "Pair a phone nearby over Bonjour or Bluetooth, no camera needed.", "experimental", "Bluetooth needs device testing"],
    ["phone", "Android app", "Native app for phones, tablets and foldables. Chats, terminals, diffs and pull requests.", "beta", "Android 10+"],
    ["trust", "Signed in-app updates", "Ed25519-signed manifests, separate download and install approvals, Homebrew, APT, DNF and pacman aware.", "shipped", "Windows: when signed"],
    ["trust", "Secrets in your OS keychain", "Keychain, Secret Service or Credential Manager, or a private file if you opt in. Teleport can lend your GitHub CLI token to a destination that cannot reach GitHub, and its review says so first.", "shipped", ""],
    ["trust", "Logs and crash reports", "A local log window and redacted diagnostic bundles. Nothing is uploaded.", "shipped", ""],
    ["trust", "Verifiable releases", "Checksums, Sigstore signatures, build provenance and an SBOM on every release.", "shipped", ""],

    // Newly documented features. Verify release availability before changing status.
    ["chat", "Long-form editor", "Expand the composer, format a Markdown brief, preview it and check the word count before sending.", "source", "Desktop"],
    ["chat", "Voice mode", "Speak a prompt and listen as replies arrive. Your chosen transcription service processes audio and may charge for it.", "source", "Desktop · provider required"],
    ["chat", "Switch agents mid-chat", "Pick a different agent for your next turn while the current agent finishes.", "source", "Desktop and mobile"],
    ["chat", "Queue or steer", "Queue a follow-up, then choose whether to steer the current turn with it.", "source", "Supported agents"],
    ["chat", "Suggested replies", "Reuse a text shortcut or choose a next step. Revisit earlier suggestions with /suggestions.", "source", "Chat · command on desktop"],
    ["chat", "Interactive replies", "Agents can put forms, choices, tables and charts directly in the conversation.", "source", "Desktop and mobile"],
    ["chat", "Diagrams", "Inspect Mermaid and Graphviz DOT diagrams alongside the explanation.", "source", "Desktop and mobile"],
    ["chat", "Actions and effects", "Open links with action buttons, see when they expire and follow emphasized results in chat.", "source", "Desktop and mobile"],
    ["chat", "Live HTML previews", "Try a page in the conversation and return a selection to the agent.", "source", "Desktop · external browser on native Wayland"],
    ["chat", "Resume a conversation", "Find an earlier Claude or Codex session across the project’s worktrees with /resume.", "source", "Desktop"],
    ["chat", "Move terminal agents into chat", "Continue a supported CLI conversation in a native chat in the same pane.", "source", "Agent and terminal backend dependent"],
    ["chat", "Inspect context", "Check the instructions and context sent to an agent. Follow tool calls, sub-agents and background shells.", "source", "Desktop"],
    ["chat", "Repository memory", "Keep useful facts and decisions across chats and worktrees of one repository on this computer.", "source", "Desktop"],
    ["chat", "Conversation timeline", "Jump between prompts in a long conversation without scrolling through each tool call.", "source", "Desktop"],
    ["chat", "Chat sidebar", "Follow local test runs, branch checks, pull requests and links shared in the conversation.", "source", "Desktop"],
    ["chat", "Briefs and quick questions", "Start a fresh chat with a brief or ask a short question without composing a new project plan.", "source", "Desktop"],
    ["workspaces", "T3 Code projects", "Bring local T3 Code threads into the sidebar. Start a T3 chat on a computer paired with T3 Code.", "source", "Configured computers"],
    ["workspaces", "Start with a prompt", "Choose the branch, agent and first prompt together before creating the worktree.", "source", "Supported hosts and backends"],
    ["workspaces", "Library", "Search images, videos, files, HTML pages and links across chats and connected computers. Return to the original conversation.", "source", "Desktop and mobile"],
    ["workspaces", "Agent and worktree labels", "Group related work and tap a label to filter Home on mobile.", "source", "Desktop and mobile"],
    ["workspaces", "Navigation history", "Go back and forward through tabs, splits, hosts and activity screens.", "source", "Desktop"],
    ["workspaces", "Older worktrees", "Fold worktrees idle for a week into a shorter sidebar list.", "source", "Desktop"],
    ["workspaces", "Temporary second window", "Open a separate app instance that does not save its own layout.", "source", "Desktop"],
    ["git", "Merge from chat", "Review the branch’s pull request and merge it when ready. Ask the agent to address blockers.", "source", "Desktop · eligible pull requests"],
    ["git", "Review services", "Use Greptile, a self-hosted reviewer or a custom review service for pull requests.", "source", "Configured integrations"],
    ["git", "Remote pull requests", "Read a repository’s pull requests using the account configured on its SSH host.", "source", "Connected SSH hosts"],
    ["orchestrate", "CI details", "Identify the failed step on a pull request and check the default branch from the chat sidebar.", "source", "Desktop"],
    ["orchestrate", "Delegated work", "Follow pull requests from the agents a parent agent launched.", "source", "Desktop"],
    ["hosts", "Fleet", "See which linked computers are online and keep track of their connections.", "source", "Paired computers"],
    ["hosts", "Device pairing link", "Pair computers over a relay using a link and confirmation on both devices.", "source", "Remote control"],
    ["hosts", "Relay directory", "Choose an available public relay or add your own endpoint for remote connections.", "source", "Remote control"],
    ["hosts", "Live device preview", "Watch a supported device or simulator stream directly in the conversation.", "source", "Compatible hosts"],
    ["hosts", "Screen recording", "Record an active device stream or a supported virtual machine viewer.", "source", "Supported viewers"],
    ["hosts", "Virtual machines", "Inspect available VM slots, start a machine and follow its display.", "source", "Supported macOS and Linux hosts"],
    ["sharing", "Live session link", "Preview the guest view, choose how much history to show and set an expiry for a read-only live link.", "source", "Share-enabled relay"],
    ["sharing", "Encrypted snapshot", "Share a fixed copy of the selected conversation history. Later replies stay out of the snapshot.", "source", "Snapshot-enabled relay"],
    ["sharing", "Continue in Sheprd", "Read a shared session and use its shared context to start your own chat.", "source", "Desktop · compatible links"],
    ["sharing", "Guest prompts", "Inspect a proposed message from an external guest tool before allowing it into your chat.", "source", "Guest integration · separate from read-only links"],
    ["sharing", "Share previews", "Choose a transcript or activity preview for a session link. Rich replies render on the shared page.", "source", "Supported relays"],
    ["sharing", "Share to Sheprd", "Send text, a URL or up to four pictures to an existing chat or start a task in a new worktree.", "source", "iPhone, iPad and Android"],
    ["usage", "Traces", "Search session histories across computers by date, agent, model, host, project or branch.", "source", "Desktop · supported agents"],
    ["usage", "Tokens and estimated cost", "Compare token totals and estimated API cost across computers. Estimates can differ from your actual subscription bill.", "source", "Desktop and mobile"],
    ["usage", "Plan credit", "Estimate how much of a provider’s plan window a prompt uses when enough local history is available.", "source", "Supported plans"],
    ["usage", "You", "See your own prompts, active days and active hours alongside agent time.", "source", "Desktop and mobile"],
    ["usage", "Usage cards", "Preview and share personal usage or estimated cost in several layouts, including Story and Grid.", "source", "Desktop and mobile"],
    ["usage", "Replay and Square", "Export a six-second portrait video or a square PNG of cumulative activity for the selected period.", "source", "iPhone, iPad and Android"],
    ["usage", "Machine history", "Compare CPU and memory over time using heatmaps, lines or bars. See capacity advice based on daily peaks.", "source", "iPhone, iPad and Android"],
    ["extend", "MCP server", "Allow external clients such as Claude Desktop, Cursor and Codex to use Sheprd tools through sheprd mcp.", "source", "Desktop · opt-in"],
    ["extend", "MCP gateway", "Configure a server once, then use its tools across compatible agents. Manage sign-in and folder access.", "source", "Settings → MCP"],
    ["extend", "Commit reviews", "Run a local review agent when a commit arrives in a selected repository.", "source", "Approved automation"],
    ["extend", "PR and issue automations", "React to failed checks and review results or start agents on matching issues.", "source", "Approved automation"],
    ["extend", "Automation budgets", "Choose repositories and limit agents per run, running time and tokens per day.", "source", "Per host"],
    ["extend", "Custom sidebar panels", "Scripts can put buttons, updates and lists beside a conversation.", "source", "Desktop · CLI"],
    ["extend", "Settings search", "List and search settings, descriptions and current values from the command line.", "source", "Desktop · CLI"],
    ["phone", "New Workspace", "Select a computer, project, branch and first prompt. Create in the background to keep reading your current chat.", "source", "iPhone, iPad and Android"],
    ["phone", "Mobile backend picker", "Choose Herdr, T3 Code or tmux when the computer offers it. Your desktop default stays the same.", "source", "iPhone, iPad and Android"],
    ["phone", "Mobile MCP settings", "Discover servers, import compatible configurations and manage access on a paired computer.", "source", "iPhone, iPad and Android"],
    ["phone", "Dictation", "Speak into the composer and edit the transcription before sending.", "source", "iPhone, iPad and Android"],
    ["phone", "Mobile terminal", "Type commands in a live terminal on the paired computer using dedicated key rows.", "source", "iPhone, iPad and Android"],
    ["phone", "Usage across machines", "Switch between one computer and combined totals from the machine picker.", "source", "iPhone, iPad and Android"],
    ["phone", "Search across computers", "Find workspaces, chats, messages, terminals, pull requests and issues in Search.", "source", "iPhone and iPad"],
    ["phone", "Start a project", "Create a project or start a chat outside a repository from a computer’s Workspaces menu.", "source", "iPhone and iPad"],
    ["phone", "Quick questions", "Ask an agent from the bar above the tabs.", "source", "iPhone"],
    ["phone", "Git signing", "Inspect a signing request and use Face ID to approve a commit from a configured computer.", "source", "iPhone · setup required"],
    ["phone", "Share this session", "Choose a relay and create a live link or snapshot from the Session sheet.", "source", "iPhone and iPad"],
    ["phone", "Live Updates", "Follow agent progress from system notifications and reply to requests without opening the chat.", "source", "Android 16 · compatible devices"],
    ["phone", "Android shortcuts", "Open Talk to Sheprd from Quick Settings or use the Needs You home screen widget.", "source", "Android"],
    ["phone", "Adaptive workspace", "Use a split list and detail view on larger screens, including foldables and tablets.", "source", "Android"],
    ["phone", "Release history", "Read recent beta and production changes in Settings.", "source", "iPhone, iPad and Android"],
    ["trust", "Phone vault", "Keep secrets behind biometric authentication and respond to a supported request from a paired computer.", "source", "iPhone, iPad and Android"],
    ["trust", "Notification privacy", "Choose how much activity detail appears on the lock screen.", "source", "Supported mobile devices"],
    ["trust", "Update notes", "Inspect the changes in a desktop release before updating.", "source", "Desktop"],
    ["chat", "Agent sign-in", "Start the sign-in flow for a supported agent from its chat.", "source", "Desktop"],
    ["chat", "Continue a turn", "Pick up after stopping a turn or handing the conversation to another agent.", "source", "Supported chats"],
    ["chat", "Sharing sidebar", "Return to links and page thumbnails in Shared here without scrolling back through the thread.", "source", "Desktop"],
    ["trust", "Pair a nearby computer", "Find another computer nearby or enter a pairing link, then confirm the connection on both devices.", "source", "Compatible computers"]
  ];

  var FEATURES = ROWS.map(function (r, i) {
    return { id: "f" + i, area: r[0], name: r[1], desc: r[2], status: r[3], where: r[4] };
  });

  function el(tag, cls, text) {
    var n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  }

  function badge(status) {
    var s = STATUS[status];
    return el("span", "st " + s.cls, s.label);
  }

  /* Render a searchable, filterable directory into root. Concepts style the
     .fd-* classes; the markup stays semantic so keyboard and screen readers work. */
  function render(root, opts) {
    opts = opts || {};
    var bar = el("div", "fd-bar");
    var label = el("label", "fd-search");
    var span = el("span", "sr-only", "Search features");
    var input = el("input");
    input.type = "search";
    input.placeholder = opts.placeholder || "Search " + FEATURES.length + " features…";
    input.autocomplete = "off";
    label.appendChild(span);
    label.appendChild(input);
    bar.appendChild(label);

    var chips = el("div", "fd-chips");
    chips.setAttribute("role", "group");
    chips.setAttribute("aria-label", "Filter by status");
    var active = "all";
    ["all"].concat(Object.keys(STATUS)).forEach(function (k) {
      var b = el("button", "fd-chip", k === "all" ? "All" : STATUS[k].label);
      b.type = "button";
      b.dataset.status = k;
      b.setAttribute("aria-pressed", k === "all" ? "true" : "false");
      b.addEventListener("click", function () {
        active = k;
        chips.querySelectorAll("button").forEach(function (o) { o.setAttribute("aria-pressed", o === b ? "true" : "false"); });
        apply();
      });
      chips.appendChild(b);
    });
    bar.appendChild(chips);
    root.appendChild(bar);

    var count = el("p", "fd-count");
    count.setAttribute("aria-live", "polite");
    root.appendChild(count);

    var groups = el("div", "fd-groups");
    var items = [];
    AREAS.forEach(function (a) {
      var sec = el(opts.collapsible ? "details" : "section", "fd-group");
      sec.dataset.area = a.id;
      if (opts.collapsible) sec.open = !!opts.open;
      var head = el(opts.collapsible ? "summary" : "div", "fd-group-head");
      var h = el("h3", "fd-group-title", a.name);
      var n = FEATURES.filter(function (f) { return f.area === a.id; }).length;
      head.appendChild(h);
      head.appendChild(el("span", "fd-group-count", n + ""));
      if (!opts.collapsible) head.appendChild(el("p", "fd-group-blurb", a.blurb));
      sec.appendChild(head);
      var ul = el("ul", "fd-list");
      FEATURES.filter(function (f) { return f.area === a.id; }).forEach(function (f) {
        var li = el("li", "fd-item");
        li.dataset.status = f.status;
        var top = el("div", "fd-item-top");
        top.appendChild(el("strong", "fd-name", f.name));
        top.appendChild(badge(f.status));
        li.appendChild(top);
        li.appendChild(el("p", "fd-desc", f.desc));
        if (f.where) li.appendChild(el("p", "fd-where", f.where));
        li._text = (f.name + " " + f.desc + " " + f.where + " " + a.name).toLowerCase();
        items.push(li);
        ul.appendChild(li);
      });
      sec.appendChild(ul);
      groups.appendChild(sec);
    });
    root.appendChild(groups);

    function apply() {
      var q = input.value.trim().toLowerCase();
      var shown = 0;
      items.forEach(function (li) {
        var ok = (active === "all" || li.dataset.status === active) && (!q || li._text.indexOf(q) !== -1);
        li.hidden = !ok;
        if (ok) shown++;
      });
      groups.querySelectorAll(".fd-group").forEach(function (g) {
        var any = g.querySelector(".fd-item:not([hidden])");
        g.hidden = !any;
        if (opts.collapsible && (q || active !== "all") && any) g.open = true;
      });
      count.textContent = shown + " of " + items.length + " features";
    }
    input.addEventListener("input", apply);
    apply();
    return { input: input };
  }

  function counts() {
    var c = { total: FEATURES.length };
    Object.keys(STATUS).forEach(function (k) { c[k] = FEATURES.filter(function (f) { return f.status === k; }).length; });
    return c;
  }

  window.Sheprd = {
    STATUS: STATUS,
    AREAS: AREAS,
    FEATURES: FEATURES,
    badge: badge,
    counts: counts,
    renderDirectory: render,
    /* Measured at commit 8e03793da with tokei over git-tracked first-party files;
       see design/sheprd-website/FEATURE-INVENTORY.md. */
    METRICS: {
      commit: "8e03793da",
      crates: 26,
      rustProdLoc: 378965,
      rustTestLoc: 224291,
      rustTests: 8493,
      swiftLoc: 18900,
      usageProviders: 87,
      cliCommands: "about 60"
    }
  };
})();
