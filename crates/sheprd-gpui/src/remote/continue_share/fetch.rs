//! Reading a shared session through `sheprd-remote-control share-open`, the
//! daemon binary beside the app: the link goes on its standard input only
//! (never its arguments, which other users can list), and its answer is the
//! session's transcript as JSON. Blocking: run it off the UI thread.

use crate::link::ShareLink;
use sheprd_chat_protocol::Transcript;
use std::{
    io::{Read, Write},
    process::{ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

const PROGRAM: &str = "sheprd-remote-control";
const VERB: &str = "share-open";
/// How long the helper may take to reach the relay and read the session.
const TIMEOUT: Duration = Duration::from_secs(40);
/// The answer: a bounded transcript and its envelope.
pub(super) const MAX_ANSWER: usize = 6 * 1024 * 1024;
/// The helper's reason is one line; an older helper prints its usage.
const MAX_REASON: usize = 4096;
const POLL: Duration = Duration::from_millis(50);
/// The answer's format this app reads.
const VERSION: u32 = 1;

/// Why a shared session could not be read.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("the share link is not valid")]
    InvalidLink,
    #[error("the share has ended")]
    Gone,
    #[error("the share link has expired")]
    Expired,
    #[error("the sharing computer is offline")]
    Offline,
    #[error("the share needs a newer Sheprd")]
    Version,
    #[error("{PROGRAM} is not installed beside the app")]
    Missing,
    #[error("{PROGRAM} is too old to open shares")]
    Outdated,
    #[error("{PROGRAM} did not answer in time")]
    TimedOut,
    #[error("{PROGRAM} could not be run")]
    Run(#[source] std::io::Error),
    #[error("{PROGRAM}'s answer is larger than {MAX_ANSWER} bytes")]
    TooLarge,
    #[error("{PROGRAM}'s answer could not be read")]
    Malformed(#[source] serde_json::Error),
    /// The helper's one-line reason, cleaned of anything that is not text.
    #[error("{0}")]
    Failed(String),
}

/// A shared session, as the helper read it.
#[derive(Clone, Debug)]
pub(crate) struct Fetched {
    /// The relay's host, which the sheet names.
    pub(crate) relay: String,
    pub(crate) transcript: Transcript,
}

/// What reads a shared session; tests give canned answers.
pub(crate) type Fetch = fn(&ShareLink) -> Result<Fetched, Error>;

/// What the helper left behind.
#[derive(Debug, Default)]
pub(super) struct Output {
    /// Its exit code, `None` when a signal ended it.
    pub(super) code: Option<i32>,
    pub(super) stdout: Vec<u8>,
    pub(super) stderr: Vec<u8>,
}

#[derive(serde::Deserialize)]
struct Answer {
    version: u32,
    relay: String,
    transcript: Transcript,
}

/// Reads the session `link` shares with the helper beside the app.
pub(crate) fn helper(link: &ShareLink) -> Result<Fetched, Error> {
    let program = crate::bundled::locate(PROGRAM).ok_or(Error::Missing)?;
    let mut command = sheprd_client::new_command(program);
    command.arg(VERB);
    let output = run(command, link.expose().as_bytes(), TIMEOUT)?;
    interpret(output, link)
}

/// Runs `command` with `input` on its standard input, reading at most
/// [`MAX_ANSWER`] bytes of its answer, and ends it after `timeout`.
pub(super) fn run(
    mut command: std::process::Command,
    input: &[u8],
    timeout: Duration,
) -> Result<Output, Error> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Its own group, so ending it ends what it started, which could
    // otherwise hold its output open.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => Error::Missing,
        _ => Error::Run(error),
    })?;
    // A writer of its own: a helper that never reads cannot stall this one.
    let writer = child.stdin.take().map(|mut stdin| {
        let input = input.to_vec();
        thread::spawn(move || {
            let _ = stdin.write_all(&input);
        })
    });
    let stdout = child.stdout.take().map(|out| reader(out, MAX_ANSWER + 1));
    let stderr = child.stderr.take().map(|err| reader(err, MAX_REASON));
    let deadline = Instant::now() + timeout;
    let status = wait(&mut child, deadline);
    if status.is_err() {
        crate::owned_process::kill(&mut child);
        let _ = child.wait();
    }
    let stdout = stdout.and_then(|out| out.join().ok()).unwrap_or_default();
    let stderr = stderr.and_then(|err| err.join().ok()).unwrap_or_default();
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    let status = status?;
    Ok(Output {
        code: status.code(),
        stdout,
        stderr,
    })
}

fn reader(stream: impl Read + Send + 'static, limit: usize) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stream.take(limit as u64).read_to_end(&mut bytes);
        bytes
    })
}

fn wait(child: &mut std::process::Child, deadline: Instant) -> Result<ExitStatus, Error> {
    loop {
        if let Some(status) = child.try_wait().map_err(Error::Run)? {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            return Err(Error::TimedOut);
        }
        thread::sleep(POLL);
    }
}

/// What the helper's exit and answer mean.
pub(super) fn interpret(output: Output, link: &ShareLink) -> Result<Fetched, Error> {
    let reason = String::from_utf8_lossy(&output.stderr);
    match output.code {
        Some(0) => {
            if output.stdout.len() > MAX_ANSWER {
                return Err(Error::TooLarge);
            }
            let answer: Answer =
                serde_json::from_slice(&output.stdout).map_err(Error::Malformed)?;
            if answer.version != VERSION {
                return Err(Error::Version);
            }
            let relay = url::Url::parse(&answer.relay)
                .ok()
                .and_then(|url| url.host_str().map(str::to_owned))
                .unwrap_or_else(|| link.host().to_owned());
            Ok(Fetched {
                relay: crate::notifications::safe_text(&relay, 80),
                transcript: answer.transcript,
            })
        }
        // An older helper refuses the verb with its usage.
        // i18n: data
        Some(2) if reason.contains("Usage: sheprd-remote-control") => Err(Error::Outdated),
        Some(2) => Err(Error::InvalidLink),
        Some(3) => Err(Error::Gone),
        Some(4) => Err(Error::Expired),
        Some(5) => Err(Error::Offline),
        Some(6) => Err(Error::Version),
        _ => Err(Error::Failed(one_line(&reason, link))),
    }
}

/// The helper's first line, without the link's secret should it echo it.
fn one_line(reason: &str, link: &ShareLink) -> String {
    let line = reason
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    // i18n: data
    let line = line
        .strip_prefix("herdr-remote: share-open: ")
        .unwrap_or(line);
    let secret = link
        .expose()
        .split_once('#')
        .map_or("", |(_, secret)| secret);
    let line = if secret.is_empty() {
        line.to_owned()
    } else {
        line.replace(secret, "…")
    };
    crate::notifications::safe_text(&line, 200)
}
