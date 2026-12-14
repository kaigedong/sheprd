//! The `resume` case: the `/resume` picker open over a chat, listing the
//! earlier sessions of its project from a fixture traces index the app
//! reads as it would its own: the chat's own session, marked as open, one
//! in a worktree, and one in a subfolder; a fourth, of another project, is
//! left out.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use sheprd_chat_protocol::{SessionInfo, Transcript};
use sheprd_client::herdr::AgentKind;
use sheprd_traces::{Host, Root, Store, redact::Redactor};

use crate::traces::service::{Service, Snapshot};

const FOLDER: &str = "/work/sheprd"; // i18n: data
const CURRENT: &str = "7f1c2a90-0d1e-4c55-9b0a-3c4e5f6a7b8c"; // i18n: data

/// The chat runs the newest session, in the project's main checkout.
pub(super) fn transcript(transcript: &mut Transcript) {
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: Some(FOLDER.into()),
        id: CURRENT.into(),
        title: None,
    });
}

/// One Claude Code session log under `logs`, written `minutes` ago, with
/// `turns` prompts.
fn log(
    logs: &Path,
    (session, minutes, turns): (&str, i64, usize),
    (cwd, branch): (&str, &str),
    title: &str,
) -> Result<()> {
    let at = chrono::Utc::now() - chrono::Duration::minutes(minutes);
    let line = |text: &str| {
        serde_json::json!({
            "type": "user",
            "timestamp": at.to_rfc3339(),
            "sessionId": session,
            "cwd": cwd,
            "gitBranch": branch,
            "message": {"content": text},
        })
        .to_string()
    };
    let mut text = format!(
        "{}\n",
        serde_json::json!({"type": "summary", "summary": title})
    );
    for turn in 0..turns {
        text.push_str(&line(&format!("{title} ({turn})")));
        text.push('\n');
    }
    std::fs::write(logs.join(format!("{session}.jsonl")), text).context("writing a fixture log")
}

/// Writes the fixture's session logs under `dir` and indexes them, as the
/// app's traces watcher would; the index's path. Blocking.
pub(super) fn index(dir: &Path) -> Result<PathBuf> {
    // The index lives only in a folder no other user can read.
    let mut private = std::fs::DirBuilder::new();
    private.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut private, 0o700);
    private
        .create(dir)
        .context("creating the fixture's folder")?;
    let logs = dir.join("logs");
    std::fs::create_dir_all(&logs).context("creating the fixture's logs")?;
    let worktree = "/work/sheprd/.worktrees/chat-rail"; // i18n: data
    log(
        &logs,
        (CURRENT, 3, 14),
        (FOLDER, "main"),
        "Add /resume to the chat composer", // i18n: data
    )?;
    log(
        &logs,
        ("019a3b2c-4d5e-7f60-8a9b-0c1d2e3f4a5b", 95, 40),
        (worktree, "feat/chat-rail"),
        "List pull requests in the chat rail", // i18n: data
    )?;
    log(
        &logs,
        ("c3d4e5f6-a7b8-4c9d-8e0f-1a2b3c4d5e6f", 60 * 26, 6),
        ("/work/sheprd/crates/sheprd-acp", "main"), // i18n: data
        "Why does the restored chat lose its draft?", // i18n: data
    )?;
    log(
        &logs,
        ("d4e5f6a7-b8c9-4d0e-9f1a-2b3c4d5e6f7a", 30, 3),
        ("/elsewhere/website", "main"), // i18n: data
        "Another project, not listed",  // i18n: data
    )?;
    let path = dir.join("traces.sqlite3");
    let _ = std::fs::remove_file(&path);
    let mut store = Store::open(&path).context("opening the fixture index")?;
    let host = Host {
        id: Host::id_of("preview"),
        label: "preview".into(),   // i18n: data
        user: "me@preview".into(), // i18n: data
        os: std::env::consts::OS.into(),
    };
    let roots = [Root {
        agent: AgentKind::Claude,
        dir: logs,
    }];
    let now = chrono::Utc::now().timestamp_millis();
    sheprd_traces::index(&mut store, &host, &roots, &Redactor::new(None), now)
        .context("indexing the fixture logs")?;
    Ok(path)
}

/// Builds the fixture's index off the UI thread, in a folder of this
/// process's own, and has the app read it as its own.
pub(super) async fn prepare(cx: &mut gpui::AsyncApp) -> Result<()> {
    let dir = std::env::temp_dir().join(format!("sheprd-resume-preview-{}", std::process::id()));
    let path = cx
        .background_executor()
        .spawn(async move { index(&dir) })
        .await?;
    cx.update(|cx| {
        let (service, _) = Service::fixture(path, Snapshot::default());
        cx.set_global(service);
    });
    Ok(())
}
