# Bots

A bot belongs to one computer. Create one in **Bots** on the desktop activity
bar, in the iOS Workspaces computer menu, or on a computer's detail page on
either phone. The desktop shows this computer's bots. To open that panel from
the CLI, use `sheprd ui panel bots`. The usual `--window` and `--json` options
apply. Sending, deleting, inviting and revoking stay in the interactive UI.

## Choose how to chat

- **Workspace agent** uses an installed agent and a folder on the computer.
  Save an agent ID and folder as defaults or choose them at launch. On the
  desktop, select a local workspace and pane with a known working folder.
  The launch checks the workspace and folder again after confirmation. After confirmation
  the name, instructions, skill text, memory and task become a normal chat's
  first prompt. This sends the private profile to that agent. Regular chat
  history, permissions, subagent Activity and provider charges apply. Reopen
  these chats in Home or the workspace. A new launch starts a new chat.
  If Android opens a chat whose first prompt was refused, review the unsent
  draft in the composer. If the pane is unavailable or has another draft,
  the task stays in the bot form.
- **Text conversations and shared bots** can use either a direct model provider
  or an isolated ACP agent configured on the bot profile:
  - **Ollama** (default): calls `http://127.0.0.1:11434/api/chat` (or a custom
    HTTPS or local-network HTTP base URL) without redirects or tools. Leave the
    model blank for workspace-only bots. It never starts or downloads a model.
  - **Direct API providers**: **OpenAI**, **Anthropic**, **Gemini**,
    **OpenRouter**, or any **OpenAI-compatible** HTTPS or local-network HTTP
    endpoint (such as LM Studio, vLLM, Groq, Mistral, or xAI). Requests are
    plain text only with no tools, function calls, or redirects. API keys are
    saved privately in Sheprd's own credential store (`~/.config/sheprd` or the
    platform keyring in signed releases, never inside `bots-v1/data.json` and
    never under `~/.herdr`) or read from standard host environment variables
    (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GEMINI_API_KEY`/`GOOGLE_API_KEY`,
    `OPENROUTER_API_KEY`). Saved `OPENAI_API_KEY` is never sent to custom
    OpenAI-compatible URLs.
  - **ACP agents**: any installed built-in Sheprd agent (`antigravity`,
    `claude`, `codex`, `copilot`, `gemini`, `kimi`, `muse`, `opencode`, `pi`)
    or a custom ACP stdio command (`acp_command`, executed directly as argv
    without a shell). Each turn runs inside an OS-level filesystem sandbox
    (`sandbox-exec` on macOS, `bwrap` on Linux) with default-deny file reads
    and writes outside minimal system runtime paths, non-secret user toolchain
    directories (such as `~/.local/bin` and `~/.local/lib`), owner-configured
    script files, and a fresh empty `0700` temporary directory, with a cleared
    allowlisted environment (no host API keys, tokens, or Sheprd/Herdr
    variables), no MCP servers, zero advertised ACP client capabilities (`fs`
    and `terminal` disabled), every `session/request_permission` request
    denied, all other agent-to-client RPC methods refused, deadline-bounded
    stdin writes, and full process-tree teardown (Unix process groups and
    Windows Job Objects). When a matching provider API key is saved in Bots or
    set in the host environment, Sheprd starts an ephemeral loopback auth proxy
    that forwards only model inference endpoints (blocking provider file, batch,
    and account endpoints) so the real API key never enters the sandboxed
    process. On macOS, proxied turns also deny all network access except
    outbound connections to that exact loopback proxy port (blocking cloud
    metadata, other loopback services such as Ollama, LAN, and internet hosts);
    on Linux, guest turns on tool-capable ACP agents fail closed because
    `bwrap --unshare-net` cannot simultaneously reach the host loopback proxy
    (use Claude CLI, Codex CLI, or a direct model provider on Linux). When no
    API key is configured, single-agent host OAuth files are staged into the
    turn's ephemeral `HOME` only for tool-disabled CLIs or owner-only turns
    (shared guest turns on tool-capable ACP agents require a proxied API key). For `claude`,
    Sheprd passes `--restricted --tools "" --strict-mcp-config --disable-slash-commands --permission-mode dontAsk --no-session-persistence`
    (disabling all built-in tools); for `codex`, Sheprd disables shell/app/browser
    tools (`--disable shell_tool --disable unified_exec --disable apps --disable browser_use --disable computer_use -c approval_policy="never" --sandbox read-only --ephemeral --ignore-user-config --ignore-rules`)
    in addition to the OS sandbox. Hosts without an OS sandbox (Windows, or
    Linux without `bwrap`) fail closed for ACP agents that cannot disable
    built-in tools; use Claude CLI or a direct model provider there.
    Check your chosen provider's or agent's data and billing policies before
    enabling sharing. The profile and last six completed exchanges go into each
    turn. Model output is plain text.

Skill instructions are text supplied by the owner. They give no additional
permissions. Workspace agent tool access follows its existing policy.
Text and shared bot chats cannot open owner workspaces, call connectors, read
repository memory, or start Sheprd subagents. There is no bot scheduler or
gateway. Deleting a saved note changes future context. It cannot remove older
messages or copies already sent to an agent or provider.

## Invite someone to a text-only bot

1. The recipient opens **Shared Bots** in iOS Settings or **Shared bots** in
   Android Settings → Computers. They send their public device key to the
   owner through a trusted channel. Compare the key directly with the person.
2. The owner selects a bot with a configured provider or ACP backend, opens
   **People & access**, supplies a label, the verified key and the exact
   instructions to share, then confirms. Leave secrets out. The grant snapshots
   the name, backend target and shared instructions at creation. To change these
   for a recipient, revoke the old access and issue a new invitation.
3. Copy or share the invitation. It includes a direct HTTPS address, pinned
   CA fingerprint and grant ID. Use a LAN or private network where the phone
   can reach that address. The recipient should verify the invitation with
   the owner. The pilot has no relay-only recipient route. The invitation
   does not carry a private key, owner session, API key, or provider login.
4. The recipient pastes it, reviews the brief and expiry, accepts and starts
   a conversation. The phone remembers its last accepted invitation. Save
   other invitations separately to reopen them. Forgetting the invitation
   on the phone does not revoke the grant.

Every grant has separate chats. The owner UI shows the grant and remaining
requests, never its transcript. Guest responses never expose host endpoint URLs,
local ACP commands, workspace folders, private skills/memory, or host provider
and agent inventories. The host administrator and model/agent operator could
read messages. The host stores private JSON under `remote/bots-v1/data.json`,
protected by the local OS account. It is not end-to-end encrypted against the
computer's owner. Ordinary owner chats remain under their usual retention
policies.

The pilot allows 16 profiles, 16 active grants, 8 conversations per scope,
24 recent exchanges per conversation, 4 KiB prompts and 8 KiB replies.
Requests reset at midnight UTC, with 4 per grant, 12 per private text profile
and 80 total per computer. An accepted request reserves a slot even if the
model or agent fails. Each scope has one pending reply. Direct provider requests
ask for at most 1,024 output tokens and every turn times out after 55 seconds.
These are request and inference limits, not a monetary guarantee. Workspace
agent launches are outside this allowance.

## Recovery and revocation

Keep the screen open to retain an unsent draft. On disconnect or an ambiguous
failure, refresh and check the conversation before sending again. There is
no background resend. A stale revision is refused. A pending reply can be
discarded from a refreshed view. This prevents the reply from being saved
but cannot force an external model to stop processing.

Revoking removes the grant and conversations on the host, including the
authority to finish a pending reply. Already delivered copies cannot be
recalled. An offline owner must reconnect and confirm the removal. The
recipient view checks access every 15 seconds while open and pauses if it
loses contact. Grants expire seven days after creation. Expired grants are
excluded on read and removed from disk on the next successful mutation.
A new grant always has a fresh ID. A lost device needs revocation.

## Host interface

The existing remote control HTTPS router serves all three POST paths.
Older hosts return 404. A paired owner's bearer session is required for
`/api/v2/bots`, supporting `list`, `read`, `create`, `edit`, `delete`, `invite`,
`revoke`, `chat`, and `set_key`. UI actions carry the revision of the relevant
scope. The desktop uses the same locked store on a background worker.

The host limits outstanding challenges to 16 per IPv4 address or IPv6 /64
and 256 overall. Each source can request a burst of 32, regaining one per
second. A nonce can only be spent from the same IP address.
Recipients obtain a single-use nonce from `/api/v2/bots/challenge` and send
a signed envelope to `/api/v2/bots/recipient`. The P-256 key is dedicated to
bot access. The signature covers the domain, grant, nonce and exact UTF-8
inner JSON. The host verifies the current grant, the nonce within 60 seconds
and the signature. Only `read`, `check`, `accept`, `new`, `send`, `stop` and
`forget` are recognized in this scope. The host checks membership of every
chat in the authorized scope and rechecks the grant and lease on completion.
No fleet enrollment, session-sharing grants, guest prompts or interactive
workspace ACP attach commands are involved. See [guest prompts](chat-guests.md)
and [session sharing](session-sharing/implementation.md) for those distinct flows.
