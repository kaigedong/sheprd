//! Codex without an ACP adapter. `codex app-server` speaks JSON-RPC on its
//! standard input and output, the protocol OpenAI's own editor extension
//! and Python SDK drive, and this module translates between it and the
//! session's ACP. OpenAI marks the app server experimental, so messages of
//! kinds this module does not know are skipped, and `herdr-acp codex --acp`
//! keeps the `codex-acp` adapter for when a release changes them.

mod approval;
mod background;
mod bridge;
mod items;
mod settings;

use std::ffi::OsString;

use crate::harness::{Reach, Translated};

/// The program this module starts.
pub(crate) const PROGRAM: &str = "codex";

/// The arguments that start Codex's app server.
pub(crate) fn args() -> Vec<OsString> {
    vec!["app-server".into()]
}

/// How the session reaches `codex app-server`.
pub(crate) fn reach() -> Box<dyn Reach> {
    Box::new(Translated(bridge::Bridge::default()))
}

#[cfg(test)]
mod tests;

/// An old app server may ignore an unknown field and fork the whole session.
/// Probe the same binary before giving it a parent id. No model call, login
/// or live thread is needed to inspect the stable protocol.
pub(crate) fn fork(
    program: &std::ffi::OsStr,
    point: sheprd_chat_protocol::thread::continuation::CodexPoint,
) -> anyhow::Result<Box<dyn Reach>> {
    use std::{
        process::Stdio,
        time::{Duration, Instant},
    };
    let dir = tempfile::tempdir()?;
    let mut command = sheprd_client::new_command(program);
    let mut child = command
        .args(["app-server", "generate-json-schema", "--out"])
        .arg(dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            anyhow::ensure!(status.success(), "Could not check Codex fork support");
            break;
        }
        if started.elapsed() > Duration::from_secs(6) {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("Codex fork support check timed out");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let schema: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("v2/ThreadForkParams.json"))?)?;
    anyhow::ensure!(
        schema.pointer("/properties/lastTurnId").is_some(),
        "Update Codex to fork a response"
    );
    Ok(Box::new(Translated(bridge::Bridge::for_fork(point))))
}
