//! Keeping the chat's thread on disk: its record once a prompt reached an
//! agent, a segment per agent, and every entry in its transcript file.

use sheprd_chat_protocol::{
    EntryId,
    thread::{self, Record, Segment, Thread, ThreadId, file::Contents},
};

use crate::session::tests::threads::{handed_to_codex, respond_as, sent_prompt};
use crate::session::tests::*;

mod continuation;

/// A chat that may switch between Claude and Codex, keeping thread `id` in
/// `dir`, whose agent opened session `s1`; `load` continues a session.
fn kept(dir: &std::path::Path, id: ThreadId, load: Option<&str>) -> Harness {
    kept_with(dir, id, load, None)
}

/// The chat's folder: absolute on every platform, as a record needs.
pub(super) fn work() -> PathBuf {
    std::env::temp_dir()
}

/// The thread in `dir`, once the chat that held it has let go. Its lock is
/// an OS file lock, and a child process another test is starting holds a
/// copy of every open file until it runs its program, so a lock just
/// dropped can stay held for a moment.
pub(super) fn reopen(dir: &std::path::Path, id: ThreadId) -> ThreadStart {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match ThreadStart::read(dir.to_owned(), id) {
            Err(thread::Error::Locked) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            result => return result.unwrap(),
        }
    }
}

/// [`kept`], opening with `history` from the agent's own log.
fn kept_with(
    dir: &std::path::Path,
    id: ThreadId,
    load: Option<&str>,
    history: Option<Transcript>,
) -> Harness {
    let mut harness = harness_with(Config {
        choices: load.is_none().then(|| vec![Agent::Claude, Agent::Codex]),
        cwd: work(),
        history,
        load: load.map(str::to_owned),
        thread: Some(reopen(dir, id)),
        ..config()
    });
    harness.session.start();
    let initialize = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(
        initialize,
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
    );
    match load {
        Some(_) => {
            let open = harness.last_request("session/load")["id"].as_i64().unwrap();
            // The session replays what the thread's file already holds.
            harness.agent_says("replayed");
            harness.respond(open, json!({}));
        }
        None => {
            let open = harness.last_request("session/new")["id"].as_i64().unwrap();
            harness.respond(open, json!({"sessionId": "s1"}));
        }
    }
    harness
}

fn record(dir: &std::path::Path, id: &ThreadId) -> Option<Record> {
    Record::read(&thread::record_path(dir, id)).ok()
}

fn contents(dir: &std::path::Path, id: &ThreadId) -> Contents {
    Contents::read(&thread::transcript_path(dir, id)).unwrap()
}

#[test]
fn a_thread_is_kept_once_a_prompt_reaches_its_agent() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut harness = kept(dir.path(), id, None);
    // Nothing is kept for a chat no one wrote in.
    assert!(record(dir.path(), &id).is_none());
    assert_eq!(
        harness.transcript().thread.as_ref().unwrap().segments[0]
            .session
            .as_deref(),
        Some("s1")
    );

    let turn = prompt(&mut harness, 1, "Fix the build\nplease");
    let kept = record(dir.path(), &id).expect("kept from the first prompt");
    assert_eq!(kept.title, "Fix the build");
    assert_eq!(kept.cwd, work());
    assert_eq!(
        kept.thread.segments,
        [Segment {
            after: None,
            agent: Agent::Claude,
            model: None,
            session: Some("s1".to_owned()),
        }]
    );
    harness.agent_says("Fixed");
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    // The turn's end writes its entries, each at its latest.
    let written = contents(dir.path(), &id);
    assert!(written.entries.iter().any(|entry| matches!(
        &entry.kind,
        EntryKind::User { text, .. } if text.starts_with("Fix the build")
    )));
    assert!(written.entries.iter().any(|entry| matches!(
        &entry.kind,
        EntryKind::Agent { text } if text == "Fixed"
    )));
}

#[test]
fn a_switch_adds_a_segment_and_its_handoff_to_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut harness = kept(dir.path(), id, None);
    let codex = handed_to_codex(&mut harness);
    let thread = harness.transcript().thread.clone().unwrap();
    assert_eq!(record(dir.path(), &id).unwrap().thread, thread);
    let [claude, taking_over] = thread.segments.as_slice() else {
        panic!("{thread:?}");
    };
    assert_eq!(
        (claude.agent, claude.session.as_deref()),
        (Agent::Claude, Some("s1"))
    );
    assert_eq!(
        (taking_over.agent, taking_over.session.as_deref()),
        (Agent::Codex, Some("c1"))
    );
    // Codex began after the last entry Claude's turn left.
    let reply = harness
        .transcript()
        .entries
        .iter()
        .find(|entry| matches!(&entry.kind, EntryKind::Turn(_)))
        .unwrap()
        .id;
    assert_eq!(taking_over.after, Some(reply));

    let (turn, _) = sent_prompt(&mut harness, &codex, "next");
    respond_as(&mut harness, 1, turn, json!({"stopReason": "end_turn"}));
    let written = contents(dir.path(), &id);
    assert!(written.entries.iter().any(
        |entry| matches!(&entry.kind, EntryKind::Handoff(handoff) if handoff.to == Agent::Codex)
    ));
}

#[test]
fn ending_the_chat_writes_what_waits() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut harness = kept(dir.path(), id, None);
    prompt(&mut harness, 1, "hello");
    harness.agent_says("still streaming");
    assert_eq!(harness.input(Input::Shutdown), Flow::Exit);
    assert!(
        contents(dir.path(), &id)
            .entries
            .iter()
            .any(|entry| matches!(
                &entry.kind,
                EntryKind::Agent { text } if text == "still streaming"
            ))
    );
}

#[test]
fn a_continued_thread_goes_on_in_its_segment_after_its_entries() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut thread = Thread::new(id, Agent::Claude);
    thread.opened("s1");
    Record {
        created_ms: 1,
        cwd: work(),
        thread: thread.clone(),
        title: "Earlier".to_owned(),
        updated_ms: 1,
    }
    .write(dir.path())
    .unwrap();
    let mut writer = thread::file::Writer::open(dir.path(), &id).unwrap();
    let earlier = sheprd_chat_protocol::Entry {
        id: EntryId(40),
        kind: EntryKind::User {
            guest: None,
            text: "Earlier".to_owned(),
            files: 0,
            note: None,
        },
    };
    let replayed = sheprd_chat_protocol::Entry {
        id: EntryId(41),
        kind: EntryKind::Agent {
            text: "replayed".to_owned(),
        },
    };
    writer.append(&[&earlier, &replayed]).unwrap();

    let mut harness = kept(dir.path(), id, Some("s1"));
    assert_eq!(harness.transcript().thread.as_ref(), Some(&thread));
    prompt(&mut harness, 1, "again");
    assert_eq!(harness.input(Input::Shutdown), Flow::Exit);
    let written = contents(dir.path(), &id);
    // The replay is not written twice, and new entries follow the file's.
    assert_eq!(
        written
            .entries
            .iter()
            .filter(|entry| matches!(
                &entry.kind,
                EntryKind::Agent { text } if text == "replayed"
            ))
            .count(),
        1
    );
    let again = written
        .entries
        .iter()
        .find(|entry| matches!(&entry.kind, EntryKind::User { text, .. } if text == "again"))
        .unwrap();
    assert!(again.id > EntryId(40), "{again:?}");
    assert_eq!(record(dir.path(), &id).unwrap().title, "Earlier");
}

#[test]
fn a_continued_thread_with_another_session_starts_a_segment() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut thread = Thread::new(id, Agent::Codex);
    thread.opened("c1");
    Record {
        created_ms: 1,
        cwd: work(),
        thread,
        title: "Earlier".to_owned(),
        updated_ms: 1,
    }
    .write(dir.path())
    .unwrap();
    let harness = kept(dir.path(), id, Some("s1"));
    let segments = &harness.transcript().thread.as_ref().unwrap().segments;
    assert_eq!(segments.len(), 2);
    assert_eq!(segments[1].agent, Agent::Claude);
}

#[test]
fn a_thread_that_cannot_be_written_says_so_once_and_stops() {
    let dir = tempfile::tempdir().unwrap();
    let threads = dir.path().join("threads");
    let id = ThreadId::random();
    let mut harness = kept(&threads, id, None);
    // A directory where the record should be prevents its atomic rename.
    std::fs::create_dir(thread::record_path(&threads, &id)).unwrap();
    let turn = prompt(&mut harness, 1, "hello");
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    prompt(&mut harness, 1, "again");
    let warnings: Vec<_> = harness
        .notices()
        .into_iter()
        .filter(|(level, text)| {
            *level == NoticeLevel::Warning && text.contains("can no longer be kept")
        })
        .collect();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
}

#[test]
fn a_chat_without_a_thread_sends_none() {
    let harness = ready();
    assert_eq!(harness.transcript().thread, None);
}

fn user_entry(id: u64, text: &str) -> sheprd_chat_protocol::Entry {
    sheprd_chat_protocol::Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            guest: None,
            text: text.to_owned(),
            files: 0,
            note: None,
        },
    }
}

#[test]
fn a_new_thread_keeps_the_conversation_a_resumed_session_opened_with() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut history = Transcript::new("Claude");
    history.entries = vec![user_entry(7, "From the agent's log")];
    let mut harness = kept_with(dir.path(), id, Some("s1"), Some(history));
    // Kept at once: the conversation already started.
    let kept = record(dir.path(), &id).expect("kept as the session opened");
    assert_eq!(kept.title, "From the agent's log");
    assert_eq!(harness.input(Input::Shutdown), Flow::Exit);
    let written = contents(dir.path(), &id);
    assert_eq!(written.entries[0], user_entry(7, "From the agent's log"));
    // What the session replayed is the conversation too.
    assert!(written.entries.iter().any(|entry| matches!(
        &entry.kind,
        EntryKind::Agent { text } if text == "replayed"
    )));
}

#[test]
fn a_thread_kept_by_a_newer_program_is_not_written_over() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let path = thread::record_path(dir.path(), &id);
    std::fs::write(&path, br#"{"version":99}"#).unwrap();
    assert!(matches!(
        ThreadStart::read(dir.path().to_owned(), id),
        Err(thread::Error::Json(_) | thread::Error::Version(_))
    ));
}

#[test]
fn a_late_update_to_an_entry_the_window_then_drops_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut harness = kept(dir.path(), id, None);
    prompt(&mut harness, 1, "hello");
    let call = |id: &str, text: &str, status: &str| {
        json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": id, "kind": "execute",
            "status": status, "content": [{"type": "content", "content": {"type": "text", "text": text}}]})
    };
    harness.update(call("first", "", "pending"));
    // Enough small calls to write what waits, "first" still pending.
    for at in 0..64 {
        harness.update(call(&format!("small-{at}"), "", "completed"));
    }
    assert!(
        contents(dir.path(), &id)
            .entries
            .iter()
            .any(|entry| matches!(
                &entry.kind,
                EntryKind::Tool(tool) if tool.call_id == "first"
            ))
    );
    // Edits, which the window drops whole rather than clipping as it does
    // finished command output.
    let edit = |text: String| json!([{"type": "diff", "path": "/work/a", "newText": text}]);
    let big = "x".repeat(200 * 1024);
    for at in 0..9 {
        harness.update(
            json!({"sessionUpdate": "tool_call", "toolCallId": format!("big-{at}"),
            "title": "edit", "kind": "edit", "status": "completed", "content": edit(big.clone())}),
        );
    }
    // "first" ends with an edit that takes the window past its bound, so the
    // window drops it as it changes.
    harness.update(
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "first",
        "status": "completed", "content": edit("y".repeat(250 * 1024))}),
    );
    assert!(
        !harness.transcript().entries.iter().any(|entry| matches!(
            &entry.kind,
            EntryKind::Tool(tool) if tool.call_id == "first"
        )),
        "the window still holds it"
    );
    let written = contents(dir.path(), &id);
    let first = written
        .entries
        .iter()
        .find_map(|entry| match &entry.kind {
            EntryKind::Tool(tool) if tool.call_id == "first" => Some(tool),
            _ => None,
        })
        .unwrap();
    assert_eq!(first.status, sheprd_chat_protocol::ToolStatus::Completed);
}

#[test]
fn a_crashed_turn_is_recovered_from_history_without_overwriting_saved_ids() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut first = kept(dir.path(), id, None);
    let turn = prompt(&mut first, 1, "saved");
    first.respond(turn, json!({"stopReason": "end_turn"}));
    prompt(&mut first, 2, "not flushed");
    let before = contents(dir.path(), &id);
    drop(first); // No Shutdown: model a killed chat.

    let mut history = Transcript::new("Claude");
    // IDs in the agent log are unrelated to IDs allocated by the chat.
    history.entries = vec![user_entry(1, "saved"), user_entry(2, "not flushed")];
    let mut resumed = kept_with(dir.path(), id, Some("s1"), Some(history.clone()));
    let transcript = &resumed.session.transcript;
    let saved = before
        .entries
        .iter()
        .find(|entry| matches!(entry.kind, EntryKind::User { .. }))
        .unwrap();
    let display = transcript
        .entries
        .iter()
        .find(|entry| entry.kind == saved.kind)
        .unwrap()
        .id;
    assert_ne!(saved.id, display);
    let session = transcript.session.as_ref().unwrap();
    assert_eq!(session.restored_entries.get(&saved.id), Some(&display));
    let json = serde_json::to_value(session).unwrap();
    assert_eq!(json["restored_entries"][saved.id.0.to_string()], display.0);
    resumed.input(Input::Shutdown);
    let recovered = contents(dir.path(), &id);
    for entry in &before.entries {
        assert!(recovered.entries.contains(entry));
    }
    assert_eq!(
        recovered
            .entries
            .iter()
            .filter(|entry| matches!(
                &entry.kind, EntryKind::User { text, .. } if text == "not flushed"
            ))
            .count(),
        1
    );
    drop(resumed);
    let mut again = kept_with(dir.path(), id, Some("s1"), Some(history));
    again.input(Input::Shutdown);
    let messages = |contents: Contents| {
        contents
            .entries
            .into_iter()
            .filter(|entry| !matches!(entry.kind, EntryKind::Notice { .. }))
            .collect::<Vec<_>>()
    };
    assert_eq!(messages(contents(dir.path(), &id)), messages(recovered));
}

#[test]
fn a_record_without_flushed_entries_recovers_the_load_replay() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut first = kept(dir.path(), id, None);
    prompt(&mut first, 1, "interrupted");
    assert!(contents(dir.path(), &id).entries.is_empty());
    drop(first);
    let mut resumed = kept(dir.path(), id, Some("s1"));
    resumed.input(Input::Shutdown);
    assert!(
        contents(dir.path(), &id)
            .entries
            .iter()
            .any(|entry| matches!(
                &entry.kind, EntryKind::Agent { text } if text == "replayed"
            ))
    );
}

#[test]
fn a_thread_has_one_owner_until_the_chat_releases_it() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let first = kept(dir.path(), id, None);
    assert!(matches!(
        ThreadStart::read(dir.path().to_owned(), id),
        Err(thread::Error::Locked)
    ));
    // Another thread is independent, and dropping its start releases it.
    let other = ThreadId::random();
    drop(ThreadStart::read(dir.path().to_owned(), other).unwrap());
    drop(ThreadStart::read(dir.path().to_owned(), other).unwrap());
    drop(first);
    drop(ThreadStart::read(dir.path().to_owned(), id).unwrap());
}

#[test]
fn restored_tools_keep_their_identity_timing_and_conversation_order() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut first = kept(dir.path(), id, None);
    let turn = prompt(&mut first, 1, "run it");
    first.update(json!({
        "sessionUpdate": "tool_call", "toolCallId": "command-1",
        "title": "command", "kind": "execute", "status": "in_progress",
        "content": [{"type": "diff", "path": "/work/file", "oldText": "before", "newText": "after"}]
    }));
    first.update(json!({
        "sessionUpdate": "tool_call_update", "toolCallId": "command-1", "status": "completed"
    }));
    first.agent_says("finished");
    first.respond(turn, json!({"stopReason": "end_turn"}));
    let saved = contents(dir.path(), &id);
    let tool = saved
        .entries
        .iter()
        .find(|entry| matches!(entry.kind, EntryKind::Tool(_)))
        .unwrap()
        .clone();
    let EntryKind::Tool(saved_tool) = &tool.kind else {
        panic!("tool")
    };
    assert!(saved_tool.started_ms.is_some());
    drop(first);

    let mut history = Transcript::new("Claude");
    history.entries = saved
        .entries
        .iter()
        .filter(|entry| {
            matches!(
                entry.kind,
                EntryKind::User { .. } | EntryKind::Tool(_) | EntryKind::Agent { .. }
            )
        })
        .cloned()
        .collect();
    for (at, entry) in history.entries.iter_mut().enumerate() {
        entry.id = EntryId(at as u64 + 1);
        if let EntryKind::Tool(tool) = &mut entry.kind {
            tool.started_ms = None;
            tool.content = vec![sheprd_chat_protocol::ToolContent::Text {
                text: "Recovered output".to_owned(),
            }];
        }
    }
    // Recovery may also contain a missing entry between two saved entries.
    history.entries.insert(2, user_entry(50, "missing middle"));
    let expected: Vec<_> = history
        .entries
        .iter()
        .map(|entry| entry.kind.clone())
        .collect();
    for _ in 0..2 {
        let mut resumed = kept_with(dir.path(), id, Some("s1"), Some(history.clone()));
        let shown = &resumed.transcript().entries;
        assert_eq!(
            shown
                .iter()
                .take(expected.len())
                .map(|entry| entry.kind.clone())
                .collect::<Vec<_>>(),
            expected
        );
        assert!(shown.windows(2).all(|pair| pair[0].id < pair[1].id));
        resumed.input(Input::Shutdown);
        let kept = contents(dir.path(), &id);
        let tools: Vec<_> = kept
            .entries
            .iter()
            .filter(
                |entry| matches!(&entry.kind, EntryKind::Tool(tool) if tool.call_id == "command-1"),
            )
            .collect();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].id, tool.id);
        let EntryKind::Tool(restored) = &tools[0].kind else {
            panic!("tool")
        };
        assert_eq!(restored.started_ms, saved_tool.started_ms);
        assert!(
            saved_tool
                .content
                .iter()
                .any(|content| matches!(content, sheprd_chat_protocol::ToolContent::Diff { .. }))
        );
        for content in &saved_tool.content {
            assert!(restored.content.contains(content));
        }
        assert_eq!(restored.content.iter().filter(|content| matches!(
            content, sheprd_chat_protocol::ToolContent::Text { text } if text == "Recovered output"
        )).count(), 1);
    }
}

#[test]
fn the_kept_thread_holds_output_the_window_clipped_whole() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut harness = kept(dir.path(), id, None);
    prompt(&mut harness, 1, "build");
    let output = |at: usize| format!("{at}:{}", "x".repeat(32 * 1024));
    for at in 0..80 {
        harness.update(
            json!({"sessionUpdate": "tool_call", "toolCallId": format!("b{at}"),
            "title": "cargo build", "kind": "execute", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": output(at)}}]}),
        );
    }
    let text = |entries: &[sheprd_chat_protocol::Entry], call: &str| {
        entries
            .iter()
            .find_map(|entry| match &entry.kind {
                EntryKind::Tool(tool) if tool.call_id == call => match &tool.content[..] {
                    [sheprd_chat_protocol::ToolContent::Text { text }] => Some(text.clone()),
                    _ => None,
                },
                _ => None,
            })
            .unwrap()
    };
    for call in ["b0", "b1"] {
        assert!(
            text(&harness.transcript().entries, call).len() < 8 * 1024,
            "the window clipped {call}"
        );
    }
    // A later update without output keeps the clipped copy in the window:
    // its title is saved with the whole output, not the clipped copy; new
    // output is saved whole.
    harness.update(
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "b0",
        "status": "completed", "title": "cargo build --release"}),
    );
    harness.update(
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "b1",
        "content": [{"type": "content", "content": {"type": "text", "text": "rebuilt"}}]}),
    );
    // Enough further changes that what waits is written.
    for at in 0..64 {
        harness.agent_says(&format!("{at} "));
    }
    assert_eq!(harness.input(Input::Shutdown), Flow::Exit);
    let written = contents(dir.path(), &id).entries;
    assert_eq!(text(&written, "b0"), output(0));
    let title = written.iter().find_map(|entry| match &entry.kind {
        EntryKind::Tool(tool) if tool.call_id == "b0" => Some(tool.title.as_str()),
        _ => None,
    });
    assert_eq!(title, Some("cargo build --release"));
    assert_eq!(text(&written, "b1"), "rebuilt");
}

#[test]
fn a_resumed_call_clipped_then_updated_keeps_its_saved_output() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let whole = format!("t:{}", "x".repeat(64 * 1024));
    let call = |text: &str| {
        json!({"sessionUpdate": "tool_call", "toolCallId": "t", "title": "cargo test",
            "kind": "execute", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": text}}]})
    };
    let mut first = kept(dir.path(), id, None);
    let turn = prompt(&mut first, 1, "test");
    first.update(call(&whole));
    first.respond(turn, json!({"stopReason": "end_turn"}));
    drop(first);

    // The agent replays the call as the chat continues; it is shown under a
    // new id and matched to the saved one.
    let mut harness = harness_with(Config {
        cwd: work(),
        load: Some("s1".to_owned()),
        thread: Some(ThreadStart::read(dir.path().to_owned(), id).unwrap()),
        ..config()
    });
    harness.session.start();
    let initialize = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(
        initialize,
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
    );
    let open = harness.last_request("session/load")["id"].as_i64().unwrap();
    harness.update(call(&whole));
    harness.respond(open, json!({}));
    prompt(&mut harness, 1, "build");
    for at in 0..80 {
        harness.update(
            json!({"sessionUpdate": "tool_call", "toolCallId": format!("b{at}"),
            "title": "cargo build", "kind": "execute", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": "y".repeat(32 * 1024)}}]}),
        );
    }
    let tool = |entries: &[sheprd_chat_protocol::Entry]| {
        entries
            .iter()
            .rev()
            .find_map(|entry| match &entry.kind {
                EntryKind::Tool(tool) if tool.call_id == "t" => Some(tool.clone()),
                _ => None,
            })
            .unwrap()
    };
    assert!(
        entry_size(&sheprd_chat_protocol::Entry {
            id: EntryId(0),
            kind: EntryKind::Tool(tool(&harness.transcript().entries)),
        }) < 8 * 1024,
        "the window clipped the replayed call"
    );
    harness.update(
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "t",
        "title": "cargo test --all"}),
    );
    assert_eq!(harness.input(Input::Shutdown), Flow::Exit);
    // Recovery keeps the saved call's own fields; what matters here is
    // that its output is not written over with the clipped copy.
    let saved = tool(&contents(dir.path(), &id).entries);
    assert!(
        saved.content.iter().all(|content| match content {
            sheprd_chat_protocol::ToolContent::Text { text } => text == &whole,
            _ => true,
        }),
        "{:?}",
        saved.content.iter().map(entry_text_len).collect::<Vec<_>>()
    );
}

fn entry_text_len(content: &sheprd_chat_protocol::ToolContent) -> usize {
    match content {
        sheprd_chat_protocol::ToolContent::Text { text } => text.len(),
        _ => 0,
    }
}

#[cfg(unix)]
#[test]
fn a_saved_output_that_cannot_be_read_back_is_said() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut harness = kept(dir.path(), id, None);
    let turn = prompt(&mut harness, 1, "build");
    for at in 0..80 {
        harness.update(
            json!({"sessionUpdate": "tool_call", "toolCallId": format!("b{at}"),
            "title": "cargo build", "kind": "execute", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": "x".repeat(32 * 1024)}}]}),
        );
    }
    // Writable but not readable: the clipped call's saved output cannot be
    // read back, so its update is not written clipped in silence.
    let path = thread::transcript_path(dir.path(), &id);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o200)).unwrap();
    if std::fs::read(&path).is_ok() {
        // Root, as `just stress-linux` runs, reads it regardless.
        return;
    }
    harness.update(
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "b0",
        "title": "cargo build --release"}),
    );
    // The turn's end writes what waits.
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(
        harness
            .notices()
            .iter()
            .any(|(_, text)| text.contains("can no longer be kept")),
        "{:?}",
        harness.notices()
    );
}

#[test]
fn continuation_quotes_once_and_records_only_a_source_reference() {
    use thread::continuation::{Launch, Parent};
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let parent = Parent {
        thread: ThreadId::random(),
        through: EntryId(4),
    };
    let mut harness = kept(dir.path(), id, None);
    harness.session.continue_from(Launch {
        fork: None,
        parent: Some(parent.clone()),
        agent: Agent::Claude,
        cwd: work(),
        quote: "distinct excerpt".into(),
    });
    assert!(record(dir.path(), &id).is_none());
    let mut send = |text: &str| {
        harness.command(
            1,
            Command::Prompt {
                origin: None,
                text: text.into(),
                attachments: Vec::new(),
            },
        );
        let request = harness.last_request("session/prompt");
        harness.respond(
            request["id"].as_i64().unwrap(),
            json!({"stopReason":"end_turn"}),
        );
        request.to_string().contains("distinct excerpt")
    };
    assert!(send("next"));
    assert!(!send("again"));
    assert_eq!(record(dir.path(), &id).unwrap().thread.parent, Some(parent));
}

#[test]
fn continuation_maps_provider_id_to_the_persisted_summary() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut harness = harness_with(Config {
        harness: Some(Agent::Codex),
        cwd: work(),
        thread: Some(reopen(dir.path(), id)),
        ..config()
    });
    harness.session.start();
    let init = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(init, json!({"protocolVersion":1,"agentCapabilities":{}}));
    let open = harness.last_request("session/new")["id"].as_i64().unwrap();
    let session = Uuid::new_v4();
    harness.respond(open, json!({"sessionId":session}));
    let prompt = prompt(&mut harness, 1, "question");
    let native = Uuid::new_v4();
    harness.respond(
        prompt,
        json!({"stopReason":"end_turn","sheprdCodexTurn":native}),
    );
    let thread = record(dir.path(), &id).unwrap().thread;
    let saved = contents(dir.path(), &id);
    let last = saved.entries.last().unwrap();
    assert!(
        matches!(&last.kind,EntryKind::Turn(summary) if summary.end==sheprd_chat_protocol::TurnEnd::Done)
    );
    assert_eq!(
        thread.codex_points,
        [thread::continuation::CodexPoint {
            through: last.id,
            session,
            turn: native
        }]
    );
}

#[test]
fn a_failed_thread_write_keeps_cached_historical_images_through_idle_trim() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut chat = kept(dir.path(), id, None);
    chat.session.configure_idle(0);
    let image = sheprd_chat_protocol::Image::new("image/png", "iVBORw0KGgo=".to_owned()).unwrap();
    let (media_id, _) = image.content_meta().unwrap();
    chat.session
        .media
        .insert_full(media_id.clone(), image.clone());
    chat.session
        .media
        .record_disk(media_id.clone(), EntryId(42));
    // Force the same write failure as a full or inaccessible thread store.
    std::fs::create_dir(thread::record_path(dir.path(), &id)).unwrap();
    let turn = prompt(&mut chat, 1, "hello");
    chat.respond(turn, json!({"stopReason": "end_turn"}));
    assert!(chat.session.keep.is_none());
    let later = std::time::Instant::now() + std::time::Duration::from_secs(360);
    assert!(!chat.session.idle_at(later, |_, _| panic!()));
    assert!(chat.session.log.is_empty());
    assert_eq!(chat.session.media.get(&media_id), Some(image));
}
