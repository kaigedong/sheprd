//! Direct client for native `sheprd-acp` chats over their attach socket.
//! Lets automations inspect whether an opened chat is idle, read the pull
//! requests it tracks (with their `OWNER/REPO`), send follow-up prompts, and
//! wait for a submitted prompt's own turn to finish.

use sheprd_chat_protocol::{EndpointId, Rejection, Status, endpoint_address};
use sheprd_client::login_env;
use sheprd_core_client::agent::Until;
use std::{
    io,
    path::{Path, PathBuf},
};

#[cfg(unix)]
use sheprd_chat_protocol::{
    Change, ClientKind, ClientMessage, Command, CommandId, REVISION, ServerMessage, VERSION,
    read_frame, write_frame,
};
#[cfg(unix)]
use sheprd_core_client::agent::READY_TIMEOUT;
#[cfg(unix)]
use std::{
    os::unix::net::UnixStream,
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
const POLL: Duration = Duration::from_millis(200);
#[cfg(unix)]
const POLL_SLICE: Duration = Duration::from_millis(500);
/// Once bytes are readable on the socket, a single frame must complete within
/// this bound; a mid-frame timeout closes the stream instead of desynchronizing
/// frame boundaries.
#[cfg(unix)]
const FRAME_READ_TIMEOUT: Duration = Duration::from_secs(30);

/// The command line of a `sheprd-acp` chat running `harness`, with
/// `agent_args` passed on to the agent itself.
pub fn argv(acp_program: &Path, harness: &str, agent_args: &[String]) -> Vec<String> {
    let mut argv = vec![
        acp_program.to_string_lossy().into_owned(),
        harness.to_owned(),
    ];
    if !agent_args.is_empty() {
        argv.push("--".to_owned());
        argv.extend(agent_args.iter().cloned());
    }
    argv
}

#[derive(Debug, thiserror::Error)]
#[cfg_attr(not(unix), allow(dead_code))]
pub enum Error {
    #[error("the chat agent is busy; skipped because idle_only is set")]
    Busy,
    #[error("the chat closed before finishing ({reason})")]
    Closed { reason: String },
    #[error("could not connect to chat endpoint {endpoint}: {source}")]
    Connect {
        endpoint: String,
        #[source]
        source: io::Error,
    },
    #[error("timed out waiting for chat {endpoint}")]
    Expired { endpoint: String },
    #[error("the chat agent failed: {message}")]
    Failed { message: String },
    #[error("the queued prompt was held after the previous turn stopped")]
    Held,
    #[error("chat {endpoint} has no attach socket path on this host")]
    NoAddress { endpoint: String },
    #[error("sheprd-acp was not found beside sheprd-automate or on PATH")]
    ProgramMissing,
    #[error("chat protocol error: {0}")]
    Protocol(#[from] sheprd_chat_protocol::Error),
    #[error("the chat is read-only and cannot accept prompts")]
    ReadOnly,
    #[error("the chat refused the prompt: {0}")]
    Rejected(Rejection),
    #[error("stopped on request")]
    Stopped,
    #[cfg(not(unix))]
    #[error("connecting to native chat sockets is not supported on this platform yet")]
    UnsupportedPlatform,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// What an opened native chat reports in its initial snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatState {
    pub binding: Option<String>,
    pub agent: String,
    pub queued: bool,
    pub status: Status,
    pub blocked: bool,
    pub read_only: bool,
    /// `(owner/repo, pr_number)` pairs tracked in the chat's PR rail.
    pub pull_requests: Vec<(String, u64)>,
}

impl ChatState {
    pub fn is_idle(&self) -> bool {
        self.status == Status::Idle && !self.blocked && !self.read_only
    }
}

/// Locates `sheprd-acp` (or `herdr-acp`) beside this executable or on `PATH`.
pub fn find_program() -> Option<PathBuf> {
    find_beside(&["sheprd-acp", "herdr-acp"])
}

/// Locates the first of `names` beside this executable or on `PATH`.
pub fn find_beside(names: &[&str]) -> Option<PathBuf> {
    let names = names
        .iter()
        .map(|name| format!("{name}{}", std::env::consts::EXE_SUFFIX))
        .collect::<Vec<_>>();
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| std::fs::canonicalize(exe).ok())
        .and_then(|exe| exe.parent().map(Path::to_owned));
    let mut dirs = Vec::new();
    if let Some(dir) = beside {
        dirs.push(dir);
    }
    if let Some(path) = login_env::path().or_else(|| std::env::var_os("PATH")) {
        dirs.extend(std::env::split_paths(&path).filter(|dir| dir.is_absolute()));
    }
    if let Some(home) = sheprd_client::local_path::home_dir() {
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join(".herdr/bin"));
        dirs.push(home.join(".cargo/bin"));
    }
    for dir in [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/home/linuxbrew/.linuxbrew/bin",
    ] {
        dirs.push(PathBuf::from(dir));
    }
    for dir in dirs {
        for name in &names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Reads the current status and pull requests of an existing native chat.
pub fn inspect(endpoint: &EndpointId, until: Until<'_>) -> Result<ChatState> {
    let address = address_for(endpoint)?;
    inspect_at(&address, endpoint.as_str(), until)
}

/// Waits until a freshly started native chat opens its socket and reaches `Idle`.
pub fn wait_ready(endpoint: &EndpointId, until: Until<'_>) -> Result<ChatState> {
    let address = address_for(endpoint)?;
    wait_ready_at(&address, endpoint.as_str(), until)
}

/// Sends a prompt to a native chat, optionally checking `idle_only` and
/// optionally waiting until the submitted prompt's own turn finishes.
pub fn send_prompt(
    endpoint: &EndpointId,
    text: &str,
    idle_only: bool,
    wait: bool,
    until: Until<'_>,
) -> Result<()> {
    let address = address_for(endpoint)?;
    send_prompt_at(&address, endpoint.as_str(), text, idle_only, wait, until)
}

/// Check the approved identity on the same connection that receives the prompt.
#[cfg(unix)]
pub(crate) fn send_bound(
    endpoint: &EndpointId,
    key: &str,
    text: &str,
    idle: bool,
    until: Until<'_>,
) -> Result<()> {
    let (stream, state) = connect_and_snapshot(&address_for(endpoint)?, endpoint.as_str(), until)?;
    send_bound_over((stream, state), endpoint, key, text, idle, until)
}

#[cfg(unix)]
fn send_bound_over(
    connection: (UnixStream, ChatState),
    endpoint: &EndpointId,
    key: &str,
    text: &str,
    idle: bool,
    until: Until<'_>,
) -> Result<()> {
    let (stream, state) = connection;
    if state.binding.as_deref() != Some(key) {
        return Err(Error::ReadOnly);
    }
    if idle && state.queued {
        return Err(Error::Busy);
    }
    check_until(endpoint.as_str(), until)?;
    let command = Command::BoundPrompt {
        endpoint: endpoint.clone(),
        key: key.to_owned(),
        idle_only: idle,
        text: text.to_owned(),
    };
    match send_command_over(
        stream,
        state,
        endpoint.as_str(),
        command,
        idle,
        false,
        until,
    ) {
        Err(Error::Rejected(Rejection::WatchBusy)) if idle => Err(Error::Busy),
        result => result,
    }
}
#[cfg(not(unix))]
pub(crate) fn send_bound(_: &EndpointId, _: &str, _: &str, _: bool, _: Until<'_>) -> Result<()> {
    Err(Error::UnsupportedPlatform)
}

fn address_for(endpoint: &EndpointId) -> Result<PathBuf> {
    endpoint_address(endpoint).ok_or_else(|| Error::NoAddress {
        endpoint: endpoint.to_string(),
    })
}

#[cfg(unix)]
fn check_until(endpoint: &str, until: Until<'_>) -> Result<()> {
    match until.check() {
        Ok(()) => Ok(()),
        Err(sheprd_core_client::Error::Stopped) => Err(Error::Stopped),
        Err(_) => Err(Error::Expired {
            endpoint: endpoint.to_owned(),
        }),
    }
}

#[cfg(unix)]
fn connect_and_snapshot(
    address: &Path,
    endpoint: &str,
    until: Until<'_>,
) -> Result<(UnixStream, ChatState)> {
    check_until(endpoint, until)?;
    let stream = UnixStream::connect(address).map_err(|source| Error::Connect {
        endpoint: endpoint.to_owned(),
        source,
    })?;
    handshake_stream(stream, endpoint, until)
}

#[cfg(unix)]
pub(crate) fn handshake_stream(
    mut stream: UnixStream,
    endpoint: &str,
    until: Until<'_>,
) -> Result<(UnixStream, ChatState)> {
    let write_timeout = until
        .deadline
        .saturating_duration_since(Instant::now())
        .min(FRAME_READ_TIMEOUT)
        .max(Duration::from_millis(50));
    let _ = stream.set_write_timeout(Some(write_timeout));
    write_frame(
        &mut stream,
        &ClientMessage::Hello {
            client: ClientKind::Cli,
            revision: REVISION,
            since: None,
            version: VERSION,
            drafts: false,
            auth: false,
            initial_tail: 0,
            lazy_media: false,
            viewed: false,
        },
    )?;
    loop {
        match read_server_message(&mut stream, endpoint, until)? {
            ServerMessage::Welcome { .. } => {}
            ServerMessage::Snapshot { transcript, .. } => {
                // An agent that only read a pull request is not the one
                // working on it.
                let pull_requests = transcript
                    .worked_pull_requests()
                    .map(|pr| (pr.repo.clone(), pr.number))
                    .collect();
                let state = ChatState {
                    agent: transcript.agent.clone(),
                    binding: endpoint
                        .parse::<EndpointId>()
                        .ok()
                        .and_then(|id| sheprd_automation::chat_key(&id, &transcript)),
                    queued: !transcript.queued.is_empty(),
                    status: transcript.status.clone(),
                    blocked: transcript.is_blocked(),
                    read_only: transcript.read_only,
                    pull_requests,
                };
                return Ok((stream, state));
            }
            ServerMessage::Bye { reason } => {
                return Err(Error::Closed {
                    reason: format!("{reason:?}"),
                });
            }
            ServerMessage::Change { .. }
            | ServerMessage::DeltaSnapshot(_)
            | ServerMessage::History { .. }
            | ServerMessage::Media { .. }
            | ServerMessage::Outline { .. }
            | ServerMessage::Ack { .. } => {}
        }
    }
}

/// Polls `stream` until bytes are ready (checking `until` on every short slice)
/// and then reads one complete frame without retrying mid-frame timeouts.
#[cfg(unix)]
fn read_server_message(
    stream: &mut UnixStream,
    endpoint: &str,
    until: Until<'_>,
) -> Result<ServerMessage> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};

    loop {
        check_until(endpoint, until)?;
        let slice = until
            .deadline
            .saturating_duration_since(Instant::now())
            .min(POLL_SLICE);
        let timeout = Timespec {
            tv_sec: i64::try_from(slice.as_secs()).unwrap_or(1),
            tv_nsec: i64::from(slice.subsec_nanos()),
        };
        let mut fds = [PollFd::new(stream, PollFlags::IN)];
        match poll(&mut fds, Some(&timeout)) {
            Ok(0) => continue,
            Ok(_) => break,
            Err(rustix::io::Errno::INTR) => continue,
            Err(errno) => {
                return Err(Error::Protocol(sheprd_chat_protocol::Error::Io(
                    io::Error::from(errno),
                )));
            }
        }
    }
    check_until(endpoint, until)?;
    let frame_timeout = until
        .deadline
        .saturating_duration_since(Instant::now())
        .min(FRAME_READ_TIMEOUT)
        .max(Duration::from_millis(50));
    let _ = stream.set_read_timeout(Some(frame_timeout));
    match read_frame::<_, ServerMessage>(stream) {
        Ok(Some(message)) => Ok(message),
        Ok(None) => Err(Error::Closed {
            reason: "end of stream".to_owned(),
        }),
        Err(sheprd_chat_protocol::Error::Io(ref error))
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            Err(Error::Expired {
                endpoint: endpoint.to_owned(),
            })
        }
        Err(error) => Err(Error::Protocol(error)),
    }
}

#[cfg(unix)]
pub(crate) fn inspect_at(address: &Path, endpoint: &str, until: Until<'_>) -> Result<ChatState> {
    let (_, state) = connect_and_snapshot(address, endpoint, until)?;
    Ok(state)
}

#[cfg(unix)]
pub(crate) fn wait_ready_at(address: &Path, endpoint: &str, until: Until<'_>) -> Result<ChatState> {
    let ready_until = Until {
        deadline: until.deadline.min(Instant::now() + READY_TIMEOUT),
        ..until
    };
    loop {
        check_until(endpoint, ready_until)?;
        match connect_and_snapshot(address, endpoint, ready_until) {
            Ok((mut stream, mut state)) => loop {
                match &state.status {
                    Status::Idle => return Ok(state),
                    Status::Failed { message, .. } => {
                        return Err(Error::Failed {
                            message: message.clone(),
                        });
                    }
                    Status::Exited { message, .. } => {
                        return Err(Error::Closed {
                            reason: message.clone(),
                        });
                    }
                    Status::Starting | Status::Working => {}
                }
                match read_server_message(&mut stream, endpoint, ready_until)? {
                    ServerMessage::Change {
                        change: Change::Status { status },
                        ..
                    } => {
                        state.status = status;
                    }
                    ServerMessage::Snapshot { transcript, .. } => {
                        state.blocked = transcript.is_blocked();
                        state.read_only = transcript.read_only;
                        state.status = transcript.status;
                    }
                    ServerMessage::Bye { reason } => {
                        return Err(Error::Closed {
                            reason: format!("{reason:?}"),
                        });
                    }
                    _ => {}
                }
            },
            Err(Error::Connect { .. }) => {
                thread::sleep(POLL);
            }
            Err(error) => return Err(error),
        }
    }
}

#[cfg(unix)]
pub(crate) fn send_prompt_at(
    address: &Path,
    endpoint: &str,
    text: &str,
    idle_only: bool,
    wait: bool,
    until: Until<'_>,
) -> Result<()> {
    let (stream, state) = connect_and_snapshot(address, endpoint, until)?;
    send_prompt_over(stream, state, endpoint, text, idle_only, wait, until)
}

/// Phase of a prompt submitted while waiting for its own turn to complete.
#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WaitPhase {
    /// Submitted while the chat was already working; wait for the old turn to
    /// end or for our prompt to leave the queue before tracking turn completion.
    WaitingForOurTurn {
        seen_in_queue: bool,
        old_turn_ended: bool,
    },
    /// Waiting for our prompt's turn to begin (`Status::Working` / `Turn::Some`).
    StartingOurTurn,
    /// Our prompt's turn is running; the next `Status::Idle` / `Turn::None` ends it.
    RunningOurTurn,
    /// Our prompt's turn finished.
    Done,
}

#[cfg(unix)]
pub(crate) fn send_prompt_over(
    stream: UnixStream,
    state: ChatState,
    endpoint: &str,
    text: &str,
    idle_only: bool,
    wait: bool,
    until: Until<'_>,
) -> Result<()> {
    let command = Command::Prompt {
        text: text.to_owned(),
        attachments: Vec::new(),
        origin: None,
    };
    send_command_over(stream, state, endpoint, command, idle_only, wait, until)
}

#[cfg(unix)]
fn send_command_over(
    mut stream: UnixStream,
    state: ChatState,
    endpoint: &str,
    command: Command,
    idle_only: bool,
    wait: bool,
    until: Until<'_>,
) -> Result<()> {
    if state.read_only {
        return Err(Error::ReadOnly);
    }
    match &state.status {
        Status::Failed { message, .. } => {
            return Err(Error::Failed {
                message: message.clone(),
            });
        }
        // An exited agent the chat starts again takes the prompt.
        Status::Exited {
            message,
            restarts: false,
        } => {
            return Err(Error::Closed {
                reason: message.clone(),
            });
        }
        _ => {}
    }
    if idle_only && !state.is_idle() {
        return Err(Error::Busy);
    }
    let id = CommandId::random();
    write_frame(&mut stream, &ClientMessage::Command { id, command })?;
    let mut acked = false;
    let mut phase = if state.status == Status::Working {
        WaitPhase::WaitingForOurTurn {
            seen_in_queue: false,
            old_turn_ended: false,
        }
    } else {
        WaitPhase::StartingOurTurn
    };
    while !acked || (wait && phase != WaitPhase::Done) {
        match read_server_message(&mut stream, endpoint, until)? {
            ServerMessage::Ack {
                id: ack_id,
                rejected,
            } if ack_id == id => {
                if let Some(rejection) = rejected {
                    return Err(Error::Rejected(rejection));
                }
                acked = true;
            }
            ServerMessage::Change {
                change: Change::Queue { queued },
                ..
            } => {
                let entry = queued.iter().find(|item| item.id == id);
                match (phase, entry) {
                    (_, Some(item)) if item.held => return Err(Error::Held),
                    (WaitPhase::WaitingForOurTurn { .. }, Some(item)) if item.steered => {
                        phase = WaitPhase::RunningOurTurn;
                    }
                    (
                        WaitPhase::WaitingForOurTurn {
                            ref mut seen_in_queue,
                            ..
                        },
                        Some(_),
                    ) => {
                        *seen_in_queue = true;
                    }
                    (
                        WaitPhase::WaitingForOurTurn {
                            seen_in_queue: true,
                            ..
                        },
                        None,
                    ) => {
                        // Dequeued to run as the active turn.
                        phase = WaitPhase::RunningOurTurn;
                    }
                    _ => {}
                }
            }
            ServerMessage::Change {
                change: Change::Status { status },
                ..
            } => match status {
                Status::Failed { message, .. } => return Err(Error::Failed { message }),
                Status::Exited { message, .. } => {
                    return Err(Error::Closed { reason: message });
                }
                Status::Working => match phase {
                    WaitPhase::StartingOurTurn => phase = WaitPhase::RunningOurTurn,
                    WaitPhase::WaitingForOurTurn {
                        old_turn_ended: true,
                        ..
                    } => phase = WaitPhase::RunningOurTurn,
                    _ => {}
                },
                Status::Idle => match phase {
                    WaitPhase::RunningOurTurn if acked => phase = WaitPhase::Done,
                    WaitPhase::WaitingForOurTurn {
                        ref mut old_turn_ended,
                        ..
                    } => *old_turn_ended = true,
                    _ => {}
                },
                Status::Starting => {}
            },
            ServerMessage::Change {
                change: Change::Turn { turn },
                ..
            } => match (phase, turn.is_some()) {
                (WaitPhase::StartingOurTurn, true) => phase = WaitPhase::RunningOurTurn,
                (
                    WaitPhase::WaitingForOurTurn {
                        old_turn_ended: true,
                        ..
                    },
                    true,
                ) => phase = WaitPhase::RunningOurTurn,
                (WaitPhase::RunningOurTurn, false) if acked => phase = WaitPhase::Done,
                (
                    WaitPhase::WaitingForOurTurn {
                        ref mut old_turn_ended,
                        ..
                    },
                    false,
                ) => *old_turn_ended = true,
                _ => {}
            },
            ServerMessage::Bye { reason } => {
                return Err(Error::Closed {
                    reason: format!("{reason:?}"),
                });
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn inspect_at(_address: &Path, _endpoint: &str, _until: Until<'_>) -> Result<ChatState> {
    Err(Error::UnsupportedPlatform)
}

#[cfg(not(unix))]
pub(crate) fn wait_ready_at(
    _address: &Path,
    _endpoint: &str,
    _until: Until<'_>,
) -> Result<ChatState> {
    Err(Error::UnsupportedPlatform)
}

#[cfg(not(unix))]
pub(crate) fn send_prompt_at(
    _address: &Path,
    _endpoint: &str,
    _text: &str,
    _idle_only: bool,
    _wait: bool,
    _until: Until<'_>,
) -> Result<()> {
    Err(Error::UnsupportedPlatform)
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests;
