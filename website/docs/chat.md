---
title: Native chat
blurb: ACP chats drawn as a real chat, not a terminal.
status: shipped
platforms: macOS, Linux, Windows
---

# Native chat

An agent can run as a chat instead of in its own terminal interface. This page covers starting chats, moving a running terminal agent into one, reading what the agent does, and using chats on SSH hosts.

## How chats work

Chats run through `sheprd-acp`, a program shipped beside the app. It talks to the agent through the [Agent Client Protocol](https://agentclientprotocol.com) inside an ordinary Herdr pane and draws the conversation there, and Sheprd draws the same conversation natively over that pane.

`sheprd-acp` is the agent's only client, so the Herdr TUI, a plain terminal, and every Sheprd window see one conversation. Both views stay live: a prompt or an answer from either shows in both, and the first answer to a permission request wins. Closing Sheprd leaves the chat running in its pane.

The built-in agents are Antigravity, Claude, Codex, Copilot, Gemini, Kimi Code, Muse Code, OpenCode, and Pi. Each has to be installed: `agy acp`, `claude`, `codex` and `pi` (which `sheprd-acp` drives without an ACP adapter), `copilot --acp`, `gemini --acp`, `kimi acp`, `muse acp`, or `opencode acp`. For Antigravity, verify `agy acp --help` shows ACP usage; an IDE launcher also named `agy` may not provide ACP. Sign in through the native ACP flow or `agy acp --login`. Use it as the interactive agent, not as another agent's backend or an automated outer loop. See Google's [ACP guide](https://antigravity.google/docs/ide/extensions/acp/) and [Terms](https://antigravity.google/terms/). The model picker shows the models Antigravity makes available to your account and plan, including Gemini 4 Neon when offered by your `agy` version and entitlement.

For Muse Code, run `muse acp --help` on the chat host to verify that the installed build supports ACP, then sign in with `muse login`. Choose **Muse Code** in **New Chat** or run `sheprd chat new muse`. The chat uses the models, reasoning levels, and approval modes that Muse offers for the session. [Meta’s ACP guide](https://meta-models.github.io/muse-code-sdk/1.4/guides/editors-acp/)

When Antigravity advertises ACP authentication methods, Sheprd asks it to run its native sign-in flow, defaulting to `oauth-personal`. Set `SHEPRD_ANTIGRAVITY_AUTH_METHOD` in the chat environment to choose another advertised method, such as `oauth-business`, `gemini-api-key`, or `agent-platform`. Without an override, `GEMINI_API_KEY` selects `gemini-api-key`, and `GOOGLE_CLOUD_PROJECT` plus `GOOGLE_CLOUD_LOCATION` selects `agent-platform`. Set API keys only in a private environment, never a committed file. The agent handles authentication; Sheprd does not read or store its OAuth tokens. See Google's [authentication methods](https://antigravity.google/docs/ide/extensions/acp/#authentication).

Antigravity receives your prompts directly without Sheprd's prompt templates, memory notes, or device annotations. You can switch to or from Antigravity whenever the current agent is idle, and the agent taking over gets the conversation with your next prompt. If an Antigravity turn goes quiet after replying because a background command kept it open, Sheprd posts a hint after 10 minutes and cancels the turn after 1 hour without dropping queued prompts; set `SHEPRD_ANTIGRAVITY_IDLE_TURN_SECS` to change that ceiling, or `0` to disable auto-cancel.

## Turning chats on and configuring them

ACP chats are on by default. Turn off **ACP chats** in Settings > General, or set `acp_chats = false` under `[features]`, to go without them. While it is off, chat panes show their terminal and `sheprd chat new` exits with code 8.

The `[chat]` table holds the rest:

```toml
[chat]
layout = "bubbles"
render_existing = true
```

### Layouts

The button in a chat's header steps through the layouts, **View > Agent Layout** picks one, and Settings > Chat offers them while ACP chats are on. What a chat does is the same in every layout. Timeline is the default.

| Layout | Value | How it draws |
| --- | --- | --- |
| Timeline | `timeline` | Entries on a line, with an avatar where the speaker changes |
| Bubbles | `bubbles` | Your messages in bubbles on the right, settings under the prompt box, as Claude's app does |
| Terminal | `terminal` | Claude Code's own screen, in the terminal font |
| Document | `document` | Each prompt a heading, with the reply as prose under it |
| Cards | `cards` | Each turn in one card |
| iMessage | `imessage` | Blue and gray bubbles with tails, like Apple's Messages |
| iA | `ia` | One column of about 70 characters a line, your prompts and the agent's steps as quiet notes, earlier turns muted |
| OpenCode | `opencode` | The terminal's font, tinted blocks for prompts and open tool calls, finished calls folded to one line |

Set one from a script:

```sh
sheprd config set chat.layout bubbles
```

Once your prompt scrolls away, every layout pins it over the top of the conversation, cut to two lines. Click it to go back to the prompt.

### Width

The default reading width is 800 logical pixels. In Settings > Chat, turn on **Full-width chat** or set **Chat width** with the slider; custom widths range from 320 to 4,000 and shrink to fit narrower windows.

```sh
sheprd config set chat.max_width 0     # full width
sheprd config set chat.max_width 1200  # custom width
sheprd config unset chat.max_width    # restore the default
```

### Company endpoints

Variables in `[chat.env]` go into the environment of every chat's tab, on this machine or an SSH host. Settings > General edits them as `NAME=value` pairs while ACP chats are on.

```toml
[chat.env]
GH_HOST = "mycompany.ghe.com"
ANTHROPIC_BASE_URL = "https://llm.example.com"
```

> **Note.** These values are stored in plain text. Keep tokens in your shell or the agent's own sign-in.

## Starting a chat

- **From a group's menu.** A group's **…** menu lists **New Chat** with one row per agent. A row opens a tab named after the agent in the focused workspace, in the focused pane's folder.
- **With one click.** Each tab strip offers a button per installed agent that starts its chat in a new tab; **+** still opens a terminal tab. `[chat] launcher` places the buttons: `plus` (the default, sliding out from under **+**), `beside`, `leading`, `trailing`, `button` (one button for the agent last started), or `off`.
- **From the command line.** `sheprd chat new AGENT` does the same from a pane, and `sheprd-acp claude` starts a chat by hand in any pane. Run by a chat's agent, `sheprd chat new` with no agent starts one like that chat: the same agent, model, thinking level, and permission mode. The chat tells its agent so, so asking it to start an agent in a new workspace gets a chat rather than a terminal agent.

The rows and buttons show once the app has found `sheprd-acp`, first beside its own executable and then on the login shell's `PATH`.

In a Herdr 2 tab, starting a chat splits the pane in use and runs the chat beside it, so a tab can hold several chats along with plain terminals. The chat view comes back after a restart and shows in every window that shows the pane. A chat in a terminal on another machine keeps its terminal view, as does a `sheprd-acp` started by hand in a Herdr 2 pane.

## Idle chats

On Linux, native Codex and Claude agents can sleep after 30 idle minutes following a successful turn. Your chat and worktree stay open. Reading the conversation leaves the agent asleep. Sending a message or changing the model or mode resumes the same session. If it cannot resume or restore your settings, the message waits for your review.

Drafts, queued prompts, permission requests, running tasks and unrecognized child processes keep the agent awake. The agent needs a verified session log. Tool processes restart with the agent, so temporary state such as REPL variables can be lost.

To change the timeout for new chats, set `SHEPRD_CHAT_HIBERNATE_MINUTES` in the chat environment under Settings > General. Use whole minutes, or set it to `0` to keep agents awake.

## Resuming an earlier session

Type `/resume` in a chat's composer, or run **Resume a Chat in This Project…** from the palette with a chat focused, to list the earlier Claude and Codex sessions of the chat's project (its Git repository and every worktree of it) on this computer, newest first. Type to filter; Enter or a click continues the session in a new chat tab beside this one. A session a chat in any window already runs is marked **Open** there, and picking it shows that chat instead. `sheprd chat resume` lists them from a shell, and `sheprd chat resume SESSION` continues one.

## Moving a terminal agent into a chat

An agent running in its own CLI can move into a chat without leaving its pane or its conversation. Right-click its tab and choose **Move Agent into Chat**, run the same command from the palette with the agent's pane focused, or:

```sh
sheprd chat convert [--pane ID]
```

The agent's CLI stops, `sheprd-acp --resume` continues the same session in its shell, and the chat opens with the conversation so far and its context window use.

| Agent | Herdr 1 | Herdr 2 | tmux |
| --- | --- | --- | --- |
| Claude | Yes, with its command line's flags, such as `--model` | Yes, with its flags | Yes, with its flags |
| Codex | Yes | Yes, with Sheprd's session integration | No: nothing reports whether it is between turns |
| Copilot | Yes | Yes, with Sheprd's session integration | No: nothing reports whether it is between turns |
| OpenCode | Yes | Yes, with Sheprd's session integration | No: nothing reports whether it is between turns |
| Gemini | No: Herdr reports no session for it | No | No |
| Pi | No: nothing shows its earlier messages yet | No | No |

Each backend moves an agent only with proof of the session that this agent process is running. Sheprd never guesses from the newest session:

- **Herdr 1** needs Herdr's integration: run `herdr integration install claude` (or `codex`, `copilot`, `opencode`), then restart the agent.
- **Herdr 2** reads the session that Sheprd's own integration records for the running process. Run `sheprd-acp session-install codex` (or `copilot`, `opencode`) on the machine that runs the agent, then restart the agent. Claude needs no integration: Sheprd reads `~/.claude/sessions/<pid>.json` and checks it against the process's start time.
- **tmux** reports neither a session nor whether an agent is busy. Sheprd checks that the agent is the job in front of the pane's own shell. It reads the same Claude record, which also says whether Claude is idle. Agents that keep no such record are refused before anything is touched.

A refusal leaves the agent running. Missing or mismatched evidence is a refusal.

Only an idle agent moves. The agent is stopped with Ctrl+C alone, so nothing in its input is submitted, but text in its input is lost and whatever it ran in the background stops with it. If it has not stopped after 30 seconds, the move gives up and the agent keeps running.

The move continues the same session: nothing is sent to the agent as a new prompt. The chat opens at the agent's last prompt and reply, under a **Continued from …'s earlier session** line. On the desktop, **Show N earlier turns** above that prompt opens the rest of the conversation. A context compaction shows as **Context compacted**, with Claude's summary in its details, and slash commands typed in the terminal show as short notes.

Limits:

- Conversion works on this machine and on SSH hosts in all three backends. Herdr 2 and tmux also convert on saved cloud and WSL hosts. On another host, its own `sheprd-acp` reads the agent's process and records there. Windows is not supported.
- In a tmux pane, `sheprd chat convert` returns once the move has started. A refusal, such as for an agent mid-turn, appears in the window afterwards instead of as exit 6.
- Claude's flags carry over, including `--dangerously-skip-permissions`. Other agents start with their default model and permissions, which the composer can change.
- Claude and Codex show the last 8 MiB of their logs. Older messages stay in the agent's context.

## Chats after a reboot

A chat continues its agent's session after a reboot or after the program that ran it was lost, on every terminal backend. The chat comes back in its pane with its earlier messages. A chat you closed or quit stays closed, and Sheprd never starts a second agent on a session whose agent still runs.

| | Herdr 1 | Herdr 2 | tmux |
| --- | --- | --- | --- |
| After a reboot | Yes | Yes | Yes |
| After its server or core stopped | Yes | Yes | Yes |
| After only the chat program was lost | No | Yes | No |
| Hosts | This machine, macOS and Linux | Wherever Sheprd connects to Herdr 2 | This machine and SSH hosts |
| With the desktop closed | No | Yes, for this machine, through the phone service | Yes, for this machine, through the phone service |

**Herdr 1.** When Herdr restores its panes, a pane that ran a chat comes back as a shell in the chat's folder. Sheprd types `sheprd-acp --resume <session> <agent>` into that shell, once, when it sits idle at its prompt in the chat's folder.

**Herdr 2.** Herdr 2 keeps a lost chat's terminal and starts a shell in it. Sheprd starts the chat again in a new terminal in the same place in the tab, with the same folder, agent arguments, and launch environment. It does so only once the old agent and the tools it started have ended. The old shell keeps running, outside the tab. To continue a chat yourself in that shell, run `sheprd-acp restore "$HERDR_ACP_ENDPOINT"` there.

**tmux.** Opening a chat's pane again after a reboot, or after Sheprd's tmux server stopped, starts the chat again in its pane. While Sheprd runs, an open pane does this within a few seconds. Sheprd waits up to 10 seconds for the old agent and its tools to end, and leaves the chat closed if they still run. A chat that fails to continue is not tried again until the next reboot or server stop. Shells reopen in the folder they were last in.

Limits:

- Only the built-in agents. Custom commands are not continued.
- Herdr 1: SSH hosts, Windows, WSL, cloud machines, and a daemon behind a custom socket are not continued. Neither is a chat that kept Claude's flags or other agent arguments, a chat Sheprd never saw live, or one started with `--cwd` in another folder.
- Herdr 1 and tmux: `[chat.env]` variables are not set again.
- Herdr 2: a chat converted from a terminal agent is not continued while the terminal's own shell still runs. On Windows, a tool that the old agent started may still run beside the new one.

## Reading a chat

The header shows how long the running turn has taken, how full the context window is (yellow past 75%, red past 90%), and what the session has cost when the agent reports it. It also stops a turn and switches back to the pane's terminal. Buttons under it pick the agent's model, thinking level, and mode; the gear lists the rest. In the prompt box, `/` completes the agent's commands and Up recalls earlier prompts. During a turn, Enter or Send queues your message for the next turn. To steer an agent that supports it, click the curved arrow on the queued message. Hover over the arrow to see what it does, or click × to withdraw the message.

When a turn finishes, its divider shows how long it took. If the chat recorded a finish time, the divider also shows that time in your local time zone and how long ago it was, such as `1h01 ago`.

### What the agent is doing

While a turn runs, the row above the composer says what the agent is doing, such as `Editing server/purpose.ts… · 42s +1 more 11m 10s`. Click it to list the running steps, each with its own time.

### Tool calls

A folded tool call says what it did: the command, file, search, or sub-agent task. Click its header to open it. Commands show as shell, arguments as JSON, and edits as a red and green diff. **Copy diff** or **Copy code** copies what is drawn, and **Copy original** gives the exact payload. A diff compares only the text the agent reported, so its line numbers are not the file's.

### Sub-agents and background shells

When the agent hands work to a sub-agent or leaves a command running in the background, the row says so, such as `Writing… 12s · 2 sub-agents · 1 shell`. Once the agent is idle it keeps saying what still runs until everything ends. Click it for a table of each one and its state. A sub-agent's call is marked **Sub-agent**, with its steps inside its card.

All supported agents can report shell calls in the right pane. Antigravity’s steps and Muse’s to-dos appear under **Plan**, and workflow calls under **Tasks**. Jobs with a provider-reported lifecycle can continue showing progress after the turn ends.

## Messages and controls

Messages render Markdown and TeX: headings, lists, links, tables, Mermaid and Graphviz diagrams, code with syntax colors, inline and display equations, and attached images. **Ctrl+-**, **Ctrl++** and **Ctrl+0** change text size on Linux and Windows; macOS uses Cmd.

- **Selecting.** Drag across text to select across messages, code, and tables. Tables copy as tab-separated cells, and formulas copy their TeX. Releasing the drag copies the selection, as in terminals; with Herdr's `[ui] copy_on_select = false` it waits for Cmd-C or Ctrl-C instead.
- **Pictures.** A local image the agent links or a tool wrote shows in the chat, on SSH hosts too. A web picture shows as a card and loads only when you press **Load**, since loading it tells that server your address.
- **Code blocks.** Each has **Wrap** and **Copy code** buttons. Settings > Chat sets whether blocks start wrapped (`chat.wrap_code`), with line numbers (`chat.code_line_numbers`), or with alternating line colors (`chat.code_stripes`); a block's own **Wrap** button still changes that block alone.
- **Diagrams.** A `mermaid`, `dot`, or `graphviz` code block draws as a diagram in your theme's colors once its closing fence arrives; while the agent is still writing it, it shows as code. Flowcharts, sequence, class, state, and ER diagrams are drawn; any other kind, or one that does not parse, stays a code block. **Diagram** and **Source** switch a block between the drawing and its text, which you can then select, and **Copy code** copies the text. Turn off **Chat diagrams** in Settings > General (`[features] chat_diagrams`) to keep every such block as code. The iPhone, iPad, and Android apps draw the same diagrams; tap one to open it full screen and zoom.
- **Pages.** An `html` code block, or an HTML file a tool wrote on this machine, gets a **Show page** button. On macOS and Windows the page runs inside the message; on Linux the button opens your browser. **HTML blocks** in Settings > Chat (`chat.render_html`) starts an agent's `html` block as this card (`default`), with its page already loaded (`always`, macOS and Windows), or as code (`never`). **Show code** and **Render webpage** switch each block either way.
- **Permissions and questions.** Chats answer permission requests and single-choice questions. Multi-question, multi-select, and free-text prompts are not supported by every agent.
- **Cards.** A `herdr-ui` code block can render cards, choices, toggles, sliders, tables, and charts. Editing one only changes local state; nothing runs and no prompt is sent until you use an explicit action.

When you scroll up, the conversation stays put and a round button appears, saying **New output below** once more arrives.

## What the agent is told

Besides your words, a chat tells the agent two things it cannot see, in a note ahead of your message that the chat itself does not show:

- **Your instructions.** Instructions for every chat go in `~/.config/sheprd/chat-prompts/instructions.md` (under `XDG_CONFIG_HOME` when set, `%APPDATA%` on Windows), on the machine the agent runs on; existing files under `~/.config/herdr/chat-prompts/` are migrated automatically. The first message of each chat sends them, once: a chat restored after a restart does not send them again unless you edited the file. The file may hold up to 16 KiB; an empty file means no instructions. An older `chat-system-prompt.md` is still read only when `instructions.md` does not exist.
- **Where you are typing.** The desktop app on the agent's machine or on another computer over SSH, the terminal pane's own chat view, or Sheprd's iPhone and iPad app or web app, along with how the phone reached the computer: the local network, Tailscale, or Sheprd's relay. The note goes again only when you switch devices, so moving from your desk to your phone and back mid-chat tells the agent each time, while a phone changing networks does not. Opening the same chat from the desktop app on another computer over SSH also counts, since paths are no longer yours to open.

Where you cannot open files on the agent's machine, as on a phone, the agent is asked to put pictures in the chat instead of giving a path: it saves a screenshot or a mockup as an image and links it, which attaches the picture to the message. HTML mockups are rendered to screenshots first.

### Seeing what the agent was told

**As sent** in a chat's header shows the conversation as the agent received it: above each of your messages, the note that went with it, dimmed and in the terminal font, with **Copy** beside it. When the chat switched agents, the conversation handed to the new one shows there too. A message that went alone shows nothing more. Click **As sent** again to hide the notes. The agent's own system prompt, such as Claude Code's, stays inside the agent, so the chat cannot show it. A chat restored from an agent's log shows the notes the log kept.

### Changing what the agent is told

Every part of the note is a template you can replace. Copy the built-in file from [`crates/sheprd-acp/prompts`](https://github.com/sheprd-labs/sheprd/tree/main/crates/sheprd-acp/prompts) into `~/.config/sheprd/chat-prompts/` on the machine the agent runs on and edit it; chats started afterwards use it, and an empty file brings the built-in text back.

| File | Sent when you are typing |
| --- | --- |
| `intro.md` | Always first: says the note comes from Sheprd |
| `desktop.md` | In the desktop app on the agent's computer |
| `terminal.md` | In the chat view of the agent's terminal pane |
| `remote.md` | Anywhere else that cannot open the agent's files, such as the desktop app over SSH |
| `phone.md` | In the iPhone and iPad app or the phone web app |
| `space-name.md` | Background naming of a space (automatic after an agent turn when **Settings > Chat > Automatically rename spaces** / `[chat] auto_rename_spaces` is on, waiting up to 3 round trips if the agent replies `NONE`, or manual **Name with Claude**, **Name with Codex**, or **Name with Copilot** in Rename workspace); accepts `{{ context }}` (built-in copy in `crates/sheprd-chat-protocol/prompts/space-name.md`) |

`{{ name }}` is replaced by a value:

| Name | Value |
| --- | --- |
| `where` | Where you are typing, such as `on their phone or tablet, in Sheprd's iPhone and iPad app, connected to this computer over Tailscale` |
| `device` | The app, such as `Sheprd's desktop app` |
| `connection` | `this computer`, `SSH`, `the local network`, `Tailscale`, or `Sheprd's encrypted relay` |
| `agent` | The agent's name, such as `Claude` |
| `cwd` | The folder the agent works in |
| `os` | The agent's operating system: `macos`, `linux`, or `windows` |
| `max_pictures` | How many pictures one message attaches |
| `max_image_mb` | The largest picture, in MB |

`instructions.md` may use all but `where`, `device`, and `connection`, since it goes once wherever you are; it is filled in when sent, so `{{ agent }}` follows a switch to another agent. Before any client has said where you are, the place names read as an unknown Sheprd client. A name Sheprd does not know is sent as written, and the chat shows a warning, as it does for a file larger than 16 KiB or not UTF-8 text, which is then skipped for the built-in one.

## Voice mode

Click the waveform button beside a chat's send button to talk with its agent. Voice mode covers that chat with big waves, coloured for who is talking: blue while it listens, orange while the agent works, terracotta while it reads the answer, grey when muted. Speak, then pause: what you said is written down by your transcription provider and sent as a prompt, the answer is read aloud as it arrives, and the microphone listens again. Everything stays in the chat as text, and your prompts are marked **Spoken**.

The buttons under the waves mute the microphone and do what fits the moment: send now without waiting for a pause, interrupt the answer being read, stop the agent while it works, or try again after a problem. The red button or Escape ends voice mode. Without a transcription provider, voice mode asks you to choose one and opens Settings > Voice. Agents can open it with `sheprd chat voice`.

## Voice settings

Settings > Voice connects the speaking voice that reads answers aloud, and below it the **Transcription** provider that writes down what you say in voice mode. Speaking voices are ElevenLabs, OpenAI, Gemini, Deepgram, OpenRouter, and **Custom**: any service answering OpenAI's speech API at an address you name, such as a model server on your own machine at `http://localhost:8000/v1`. Plain HTTP is accepted only for a machine on your own network, its key may be empty where the server asks for none, and a Custom voice stays on this computer, since a phone has no app for a service at an address you typed. The desktop app has no speech recognition of its own, so voice mode needs a cloud provider: OpenAI, Groq, Deepgram, ElevenLabs, Mistral, Google Cloud, or any OpenAI-compatible service at an `https://` address. Choose one, paste its API key, and leave **Model** empty for the provider's default. When none is chosen and the speaking voice uses OpenAI, ElevenLabs, or Deepgram, its key transcribes too, shown as **Speaking voice's provider**. Your audio goes to the provider and uses your credits; the key stays on this computer and is never copied to a paired phone.

## Existing CLI sessions

With `render_existing = true`, Sheprd shows running Codex and Claude CLI conversations as a chat above their original terminal input, without restarting or replacing the agent. Typing, approvals, slash commands, and image paste stay with the CLI. Drag the divider above **Agent input · same session** to size the input, or choose **Compact input**.

This needs a Linux agent host. Only the tail of the log is shown, up to 8 MiB. `sheprd chat show`, `hide`, and `toggle` switch between the chat view and the terminal without starting or stopping the agent, and `sheprd chat status --json` reports the input mode and session ID.

## Chats on SSH hosts

A Herdr 1 chat on a saved SSH host shows in the native chat view like a local one, over the same SSH connection Sheprd uses for Herdr. Starting a chat there runs the host's own `sheprd-acp`, looked for in `~/.herdr/bin`, `~/.cargo/bin`, `~/.local/bin`, and then the remote `PATH`. Install it on the host with:

```sh
cargo install --locked --git https://github.com/sheprd-labs/sheprd sheprd-acp --root ~/.herdr
```

The menu offers only the agents installed on the host, as `sheprd-acp agents` lists them. Files dropped on a remote chat are copied to the host first. Without `sheprd-acp` on the host, the pane keeps its terminal view.

> **Note.** The chat view is not offered for WSL distributions or cloud machines.

See the [command line](cli.md) for every `sheprd chat` command, and the [`sheprd-acp` README](https://github.com/sheprd-labs/sheprd/blob/main/crates/sheprd-acp/README.md) for the program itself.
