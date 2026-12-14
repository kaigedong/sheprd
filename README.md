<p align="center">
  <img src="assets/icons/sheprd-icon-badge.png" alt="Sheprd app icon with a notification badge" width="96" height="96">
</p>

<h1 align="center">Sheprd</h1>

<p align="center">
  <a href="https://github.com/sheprd-labs/sheprd/actions/workflows/ci.yml"><img src="https://github.com/sheprd-labs/sheprd/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://discord.gg/GE4JRp8kaX"><img src="https://img.shields.io/badge/Discord-join-5865F2?logo=discord&logoColor=white" alt="Join the Sheprd Discord"></a>
</p>

<p align="center">
  <a href="https://sheprd.org">Website</a> ·
  <a href="#install">Install</a> ·
  <a href="https://sheprd.org/docs/">Docs</a> ·
  <a href="https://github.com/sheprd-labs/sheprd/releases">Releases</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

Sheprd is a native desktop app for running coding agents side by side, locally
or on remote machines. Give Claude Code and Codex separate Git worktrees, see
who needs an answer, and review their changes without leaving the app. Pick up
the same chats and terminals on your phone.

![Sheprd’s Warrior demo showing Claude adding login rate limits beside a terminal with nine passing tests, with projects across eight hosts in the sidebar](docs/screenshots/readme/warrior.webp)

**Try it without connecting an account.** Choose **Help → Try the Demo** or run
`sheprd --demo --preset warrior` for the eight-host setup above.
[Demo mode](docs/cli.md#demo) uses simulated projects, agents, and terminals
in a separate profile. **Exit Demo** closes it and leaves your sessions alone.

## Install

| Platform | Get Sheprd |
| --- | --- |
| macOS | `brew install sheprd-labs/tap/sheprd` |
| Linux | `curl -fsSL https://sheprd.org/install.sh \| sh` |
| Windows (PowerShell) | `irm https://sheprd.org/install.ps1 \| iex` |
| Nix | `nix run github:sheprd-labs/sheprd` |
| iPhone and iPad | [TestFlight](https://sheprd.org/testflight/) · [App Store](https://sheprd.org/ios/) |
| Android | [Google Play closed beta](https://sheprd.org/android/) |

Desktop releases include herdr-core for local terminals. Closing Sheprd leaves
those terminals running. You can also use existing Herdr 1 sessions or
[choose tmux](website/docs/terminals.md#choosing-a-terminal-backend).
See the [install guide](website/docs/install.md) for requirements and manual downloads.

## From a task to a pull request

- **Start in a worktree.** Open a repository with `sheprd open .` and choose
  **File → New Worktree**. Each [worktree](website/docs/worktrees.md) has its own
  files, so one agent can fix a bug while another builds a feature.
- **Follow the work.** Run an installed agent in a terminal or open a
  [native chat](website/docs/chat.md). Watch tool calls, queue a follow-up,
  or [answer from your phone](website/docs/remote-control.md) while a build runs.
- **Review the result.** Open **Review Changes**, click beside a line to leave
  a note, then send all your notes to the agent at once. Track checks
  and review requests across repositories in **Pull Requests**.

![Eight linked worktrees under acme-api, with the rate-limits branch selected and two numbered review notes beside the login and test diffs](docs/screenshots/readme/worktrees.webp)

[Quick start](website/docs/quick-start.md) · [Review and Git](website/docs/review.md) ·
[SSH hosts](website/docs/ssh-hosts.md) · [Virtual machines](docs/cli.md#working-inside-a-virtual-mac) ·
[CLI and MCP](docs/cli.md) · [App updates](docs/updating.md)

## From source

Follow the [setup instructions](CONTRIBUTING.md#setup) for your platform,
then run `just run` from the repository root. See
[the crate map](docs/crate-map.md) for the Rust and GPUI architecture.

### Linux builds

On Ubuntu 24.04 or openSUSE Tumbleweed, run `bash scripts/install-linux-deps.sh`
before building. At runtime you need a [Vulkan driver](website/docs/install.md#vulkan-driver),
ALSA for audio, and `wl-paste` (Wayland) or `xclip` (X11) for terminal paste.

## License

[Apache-2.0](LICENSE) · [Notices](NOTICE) · [Protocol attribution](crates/sheprd-protocol/NOTICE.md)
