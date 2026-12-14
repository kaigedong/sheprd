//! A native view of a `herdr-acp` chat, drawn over the pane the program runs
//! in. The program is the agent's only ACP client and draws its own terminal
//! view; it also listens on a private endpoint (a socket on Unix, a named
//! pipe on Windows), and this window attaches there as one more client of
//! the same conversation. Both views stay
//! interactive: a prompt, a cancel, or a permission answer may come from
//! either, and the first answer to a request wins.
//!
//! The pane names its program through a metadata token holding an
//! [`EndpointId`]; the address is derived from it (in this user's own state
//! directory on Unix), never read from daemon data, and only for a daemon on
//! this machine that this user owns. Each attached pane has a worker
//! ([`link`]) that does the blocking I/O, a [`session`] that applies what it
//! reads, and a view drawn from prepared state. A pane whose endpoint cannot
//! be reached shows its terminal cells as before.
// i18n: migrated

pub(crate) mod audio;
mod auto_convert;
mod background;
pub(crate) mod brief;
pub(crate) mod cache;
pub(crate) mod chats;
pub(crate) mod ci_steps;
pub(crate) mod code_block;
mod code_choices;
mod convert;
pub(crate) mod core_pane;
pub(crate) mod diagram;
mod discovery;
pub(crate) mod drafts;
mod earlier;
pub(crate) mod effects;
mod existing;
mod glide;
mod harnesses;
mod home;
mod link;
mod list;
mod long_form;
pub(crate) mod main_ci;
pub(crate) mod modes;
pub(crate) mod next_steps;
#[cfg(feature = "mockup")]
pub(crate) mod notes;
mod outline;
pub(crate) mod page;
pub(crate) mod pasted;
pub(crate) mod pending_draft;
mod pick;
pub(crate) mod prepared;
#[cfg(feature = "integration-test")]
pub(crate) mod preview;
pub(crate) mod pull_requests;
pub(crate) mod rail_cli;
pub(crate) mod rail_folds;
pub(crate) mod rail_merge;
pub(crate) mod rail_pulls;
pub(crate) mod rail_run;
pub(crate) mod rail_state;
pub(crate) mod rail_target;
mod reader;
pub(crate) mod remote_route;
mod restore;
mod results;
pub(crate) mod resume;
mod rich;
pub(crate) mod screen_link;
mod selection;
mod session;
mod shortcuts;
pub(crate) mod start;
mod summary;
pub(crate) mod switch;
mod talk;
mod terminal;
mod text;
mod tool_pane;
mod tool_state;
pub(crate) mod turns;
mod upload;
mod user_text_file;
pub(crate) mod view;
pub(crate) mod visual;
pub(crate) mod widgets;
mod window;

pub(crate) use auto_convert::Typed;
// The host map draws its diagram as chat answers do.
pub(crate) use chats::{ChatInput, Chats, LauncherDeck, RowPreview, Toward};
#[cfg(feature = "diagram")]
pub(crate) use diagram::Chart;
pub(crate) use text::duration as format_duration;
#[cfg(feature = "diagram")]
pub(crate) use view::diagram::picture::{Palette as DiagramPalette, picture as diagram_picture};

/// The wall clock in milliseconds since the Unix epoch, which the program
/// on this machine stamps a running turn with.
pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Milliseconds since `since`, for the timings the log records.
pub(super) fn millis_since(since: std::time::Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}
pub(crate) use convert::Error as ConvertError;
pub(crate) use pick::short_text;
pub(crate) use start::{AgentChoice, Error as StartError, PROGRAM_ENV, Program, shell_words};

use sheprd_chat_protocol::{ByeReason, EndpointId};
use std::io;

/// Chat panes attached at once; more rest ([`chats`]) or show their terminal.
/// A chat off screen costs a socket, two threads, and its transcript: its
/// list and text are prepared only once it shows, so switching to any of
/// them is instant.
const MAX_CHATS: usize = 256;
/// Chat panes attached at once on an SSH host whose multiplexer is down: as
/// many as the host's shared stream connections carry
/// (`sheprd_client::SshLane::Stream`, two of 8). Past it each chat would log
/// in on its own, and through a relay, which holds each device's key to a
/// few sessions, those are refused. With the multiplexer up, all of them
/// share one channel, and the host takes [`sheprd_chat_protocol::mux::MAX_STREAMS`].
const MAX_SSH_CHATS: usize = 16;
/// Direct chats attached at once on a relay SSH host. All lanes share one
/// 8-channel master there so the host stays within the relay's per-key
/// session cap; capping direct chats leaves channels free for short scripts
/// and the chat multiplexer itself.
const MAX_RELAY_DIRECT_CHATS: usize = 6;
/// Chat panes attached at once on a cloud machine or WSL distribution, each
/// of which runs a process of its own through the machine's connector.
const MAX_REMOTE_CHATS: usize = 16;
/// Commands waiting for their acknowledgement, per pane.
const MAX_PENDING: usize = 32;
/// Messages a worker holds for the window before it gives the connection up
/// as too far behind; the program then replays from the cursor.
const MAX_EVENTS: usize = 1024;
/// Connection failures in a row after which the pane shows its terminal.
const MAX_FAILURES: u32 = 3;

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    /// A change that does not fit the transcript this client holds.
    #[error("a chat change does not fit the transcript")]
    Apply(#[source] sheprd_chat_protocol::Error),
    #[error("too many chat commands are waiting for an answer")]
    Busy,
    #[error("the chat program left: {0:?}")]
    Bye(ByeReason),
    #[error("the chat program closed the connection")]
    Closed,
    #[error("could not reach the chat program")]
    Connect(#[source] io::Error),
    #[error(transparent)]
    Convert(#[from] convert::Error),
    #[error("`{name}` cannot be a chat environment variable")]
    EnvironmentName { name: String },
    #[error(
        "[chat.env] holds more than {} variables or {} bytes",
        crate::config::chat::MAX_ENV,
        crate::config::chat::MAX_ENV_BYTES
    )]
    EnvironmentSize,
    #[error("the chat program did not greet first")]
    Handshake,
    #[error("[chat.mirrors] needs at most 16 valid pane and endpoint identifiers")]
    MirrorConfig,
    #[error("no private directory holds chat sockets")]
    NoEndpointDir,
    /// A relay host's shared connection is full or not up: a login of the
    /// chat's own would be another dial the relay counts, so it waits.
    #[error("waiting for a shared connection to the host")]
    NoSharedLogin,
    #[error("the chat view is not attached")]
    NotAttached,
    #[error("the chat view fell behind the program")]
    Overflow,
    #[error(transparent)]
    Pasted(#[from] pasted::Error),
    #[error("could not read from the chat program")]
    Read(#[source] sheprd_chat_protocol::Error),
    #[error("This is a read-only transcript; use the agent's terminal to reply")]
    ReadOnly,
    #[error("could not reach the chat program on its host")]
    Remote(#[source] sheprd_client::Error),
    #[error("could not start the chat worker")]
    Spawn(#[source] io::Error),
    #[error(transparent)]
    Start(#[from] start::Error),
    #[error("chat change {got:?} does not follow {after:?}")]
    Stream {
        after: Option<sheprd_chat_protocol::Cursor>,
        got: sheprd_chat_protocol::Cursor,
    },
    #[error("the chat program speaks protocol version {0}")]
    Version(u32),
    // keep-sorted end
}

impl Error {
    /// Whether trying again cannot help, so the pane keeps its terminal.
    fn permanent(&self) -> bool {
        matches!(
            self,
            Self::Version(_) | Self::Bye(ByeReason::Version { .. }) | Self::NoEndpointDir
        )
    }

    /// Whether the client's copy no longer fits the program's stream, so the
    /// next connection asks for a whole snapshot. A view that fell behind,
    /// as one left in the background does, also starts over from one: a
    /// replay of every chunk it missed would scroll through them all.
    fn desynced(&self) -> bool {
        matches!(self, Self::Stream { .. } | Self::Apply(_) | Self::Overflow)
    }
}

/// The pane a chat belongs to, the program it talks to, and how the window
/// reaches that program.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Target {
    pub(crate) endpoint: EndpointId,
    pub(crate) existing: Option<existing::Binding>,
    /// The chat's key in the window: a Herdr pane's id, or for a herdr-core
    /// terminal the key [`core_pane::key`] makes. Code that acts on the pane
    /// itself matches [`Self::surface`] instead.
    pub(crate) pane_id: String,
    pub(crate) route: Route,
    pub(crate) surface: Surface,
}

/// Which daemon's pane a chat is drawn over.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub(crate) enum Surface {
    /// A pane of the selected Herdr, drawn over its surface frame.
    #[default]
    Herdr,
    /// A herdr-core terminal, drawn over its pane in a herdr-core tab.
    Core(sheprd_backend::TerminalId),
    RemoteCore {
        host: crate::core_terminals::Host,
        terminal: sheprd_backend::TerminalId,
    },
}

impl Target {
    /// Whether the chat reaches its program over its host's multiplexer,
    /// while the host has one up. An observed existing agent runs
    /// `sheprd-acp observe` there on a channel of its own instead.
    pub(crate) fn rides_multiplexer(&self, multiplexed: bool) -> bool {
        multiplexed && self.existing.is_none()
    }

    /// Whether the chat's program runs on this machine, so the paths in its
    /// conversation name files here.
    pub(crate) fn is_local(&self) -> bool {
        self.route == Route::Local
    }

    /// Where a prompt typed here comes from, as the chat's program sees it:
    /// this app, on its machine or reaching it from another, with the
    /// person's text shortcuts its chips show a suggestion of.
    pub(crate) fn origin(&self, cx: &gpui::App) -> sheprd_chat_protocol::Origin {
        use sheprd_chat_protocol::{Device, Origin, Via};
        let via = if self.is_local() {
            Via::Local
        } else {
            Via::Remote
        };
        // The chat offers the agent's `::next` suggestions as chips.
        Origin {
            suggests: true,
            shortcuts: crate::text_shortcuts::Store::current(cx).hints(),
            ..Origin::new(Device::Desktop, via)
        }
    }
}

/// How the window reaches a chat's program.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Route {
    /// Its socket in this user's private directory on this machine.
    Local,
    /// A saved cloud machine or WSL distribution, through its authenticated connector.
    Remote(sheprd_client::ConnectTarget),
    /// `herdr-acp connect` on the SSH host the daemon runs on, carried over
    /// `ssh`; the program there is reached as that host's user.
    Ssh(String),
}

/// Folders a remote `sheprd-acp` is looked for in before the remote `PATH`,
/// which a noninteractive SSH shell often leaves short. `~/.herdr/bin` is
/// where `cargo install --root ~/.herdr` puts it. A Mac has it only inside the
/// app bundle, which never joins `PATH`, under either name the updater accepts.
const REMOTE_PROGRAM_DIRS: &[&str] = &[
    "$HOME/.herdr/bin",
    "$HOME/.cargo/bin",
    "$HOME/.local/bin",
    "$HOME/Applications/Herdr.app/Contents/MacOS", // i18n: data
    "$HOME/Applications/Sheprd.app/Contents/MacOS", // i18n: data
    "/Applications/Herdr.app/Contents/MacOS",      // i18n: data
    "/Applications/Sheprd.app/Contents/MacOS",     // i18n: data
];

impl Route {
    /// Whether this route's chats reach their SSH host over its
    /// multiplexer now.
    pub(crate) fn multiplexed(&self) -> bool {
        matches!(self, Self::Ssh(host) if link::multiplexed(host))
    }

    /// How many chats attach at once over this route, at most: those on
    /// the host's multiplexer while it is up, and the direct ones.
    pub(crate) fn max_chats(&self) -> usize {
        let multiplexed = self.multiplexed();
        let streams = if multiplexed {
            sheprd_chat_protocol::mux::MAX_STREAMS
        } else {
            0
        };
        streams + self.max_direct_chats(multiplexed)
    }

    /// How many chats attach at once over this route with a connection of
    /// their own. On an SSH host each takes a channel of its shared logins,
    /// and the multiplexer, while `multiplexed`, takes one of them too.
    pub(crate) fn max_direct_chats(&self, multiplexed: bool) -> usize {
        match self {
            Self::Ssh(host) if sheprd_client::relay_host::is_relay_target(host) => {
                MAX_RELAY_DIRECT_CHATS - usize::from(multiplexed)
            }
            Self::Ssh(_) => MAX_SSH_CHATS - usize::from(multiplexed),
            Self::Remote(_) => MAX_REMOTE_CHATS,
            Self::Local => MAX_CHATS,
        }
    }

    pub(super) fn remote_name(&self) -> Option<&str> {
        match self {
            Self::Local => None,
            Self::Ssh(host) => Some(host),
            Self::Remote(sheprd_client::ConnectTarget::Wsl { distro, .. }) => Some(distro),
            #[cfg(feature = "cloud")]
            Self::Remote(sheprd_client::ConnectTarget::Cloud { machine, .. }) => Some(machine),
            Self::Remote(_) => Some("remote"),
        }
    }
}

fn remote_program_script_with(args: &str, missing: &str) -> String {
    let installed = crate::remote::links::install::chat_path(crate::APP_VERSION);
    let dirs = |program: &str| -> String {
        REMOTE_PROGRAM_DIRS
            .iter()
            .map(|dir| format!("\"{dir}/{program}\" "))
            .collect()
    };
    let sheprd_dirs = dirs("sheprd-acp");
    let herdr_dirs = dirs("herdr-acp");
    format!(
        // i18n: data
        "for p in {installed} {sheprd_dirs}; do [ -x \"$p\" ] && exec \"$p\" {args}; done; \
         p=\"$(command -v sheprd-acp)\" && [ -x \"$p\" ] && exec \"$p\" {args}; \
         for p in {herdr_dirs}; do [ -x \"$p\" ] && exec \"$p\" {args}; done; \
         p=\"$(command -v herdr-acp)\" && [ -x \"$p\" ] && exec \"$p\" {args}; \
         echo \"sheprd-acp is not installed here: install it in ~/.herdr/bin\" >&2; {missing}"
    )
}

/// The remote `/bin/sh` script that runs the first `sheprd-acp` found with
/// `args`, or says where it looked and exits 127. `args` must be shell-safe;
/// callers nesting this script in another shell must quote the complete script.
/// Static paths are checked before `command -v` so normal launches fork no
/// subshells.
pub(crate) fn remote_program_script(args: &str) -> String {
    remote_program_script_with(args, "exit 127")
}

/// [`remote_program_script`] for an interactive terminal tab (Herdr 2 or tmux)
/// with no outer shell: when `sheprd-acp` is missing on the remote host, prints
/// the install hint and execs a login shell in place instead of leaving an
/// exited tab.
pub(crate) fn remote_interactive_program_script(args: &str) -> String {
    remote_program_script_with(
        args,
        // i18n: data
        "if [ -n \"${SHELL:-}\" ] && [ -x \"$SHELL\" ]; then exec \"$SHELL\" -l; fi; exec /bin/sh",
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
