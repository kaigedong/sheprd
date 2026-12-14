//! `/resume` in the composer: the picker lists this computer's earlier
//! sessions of the chat's project, and a session a chat already runs is
//! shown rather than started again.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::{
    SheprdWindow,
    traces::service::{Service, Snapshot},
};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::SessionInfo;
use sheprd_client::{ConnectTarget, herdr::AgentKind};
use sheprd_traces::{Host, Store, redact::Redactor};
use std::path::Path;

/// One Claude Code session log of `session` in `cwd`, under `logs`,
/// written `minutes` ago.
fn log(logs: &Path, (session, minutes): (&str, i64), cwd: &str, prompt: &str) {
    let at = chrono::Utc::now() - chrono::Duration::minutes(minutes);
    let line = serde_json::json!({
        "type": "user",
        "timestamp": at.to_rfc3339(),
        "sessionId": session,
        "cwd": cwd,
        "message": {"content": prompt},
    });
    std::fs::write(logs.join(format!("{session}.jsonl")), format!("{line}\n")).unwrap();
}

/// The app's index of this computer's sessions, at `dir`: this chat's,
/// an earlier one under its folder, and one of another project.
fn index(dir: &Path, folder: &str, cx: &mut TestAppContext) {
    let logs = dir.join("logs");
    std::fs::create_dir(&logs).unwrap();
    log(&logs, ("current", 1), folder, "This chat");
    log(
        &logs,
        ("earlier", 30),
        &format!("{folder}/crates"),
        "An earlier fix",
    );
    log(
        &logs,
        ("elsewhere", 5),
        "/somewhere/else",
        "Another project",
    );
    let path = dir.join("private/traces.sqlite3");
    let host = Host {
        id: Host::id_of("fixture"),
        label: "fixture".into(),
        user: "me@fixture".into(),
        os: "test".into(),
    };
    let roots = [sheprd_traces::Root {
        agent: AgentKind::Claude,
        dir: logs,
    }];
    let mut store = Store::open(&path).unwrap();
    let now = chrono::Utc::now().timestamp_millis();
    sheprd_traces::index(&mut store, &host, &roots, &Redactor::new(None), now).unwrap();
    let (service, _) = Service::fixture(path, Snapshot::default());
    cx.update(|cx| cx.set_global(service));
}

/// A chat running session `current` in `folder`.
fn in_folder(folder: &str) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Ready.")];
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: Some(folder.into()),
        id: "current".into(),
        title: None,
    });
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

/// The program found, once the window's own search for it has ended, so
/// that search cannot replace the one held here.
fn found_program(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    view.update(cx, |view, _| {
        view.chats.program = crate::chat::Program::Found(PathBuf::from("/opt/herdr-acp"));
    });
}

fn composer_text(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| {
        let pane = view.chats.pane("w1:p1").unwrap();
        pane.composer.as_ref().unwrap().read(cx).text().to_owned()
    })
}

fn settle(view: &Entity<SheprdWindow>, program: &Program, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    poll(view, program, cx);
}

#[gpui::test]
fn resume_lists_this_projects_sessions_and_shows_the_open_one(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let folder = project.path().to_str().unwrap().to_owned();
    index(dir.path(), &folder, cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, in_folder(&folder), cx);
    found_program(&view, cx);
    cx.simulate_input("/res");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-resume-completion").is_some());
    cx.simulate_input("ume");
    cx.simulate_keystrokes("enter");
    settle(&view, &program, cx);
    // The command opened the picker rather than reaching the agent.
    assert!(cx.debug_bounds("chat-resume-popover").is_some());
    assert_eq!(composer_text(&view, cx), "");
    assert!(cx.debug_bounds("chat-resume-row-0").is_some());
    assert!(cx.debug_bounds("chat-resume-row-1").is_some());
    assert!(cx.debug_bounds("chat-resume-row-2").is_none());
    // The search narrows the list.
    cx.simulate_input("earlier");
    settle(&view, &program, cx);
    assert!(cx.debug_bounds("chat-resume-row-0").is_some());
    assert!(cx.debug_bounds("chat-resume-row-1").is_none());
    cx.simulate_keystrokes("escape");
    settle(&view, &program, cx);
    assert!(cx.debug_bounds("chat-resume-popover").is_none());
    // Picking the session this chat runs closes the picker, starting none.
    cx.simulate_input("/resume");
    cx.simulate_keystrokes("enter");
    settle(&view, &program, cx);
    let row = cx.debug_bounds("chat-resume-row-0").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    settle(&view, &program, cx);
    assert!(cx.debug_bounds("chat-resume-popover").is_none());
    view.read_with(cx, |view, _| {
        assert!(!view.chat_starting());
        assert_eq!(view.chat_running("current").as_deref(), Some("w1:p1"));
        assert!(view.chat_running("earlier").is_none());
    });
}

#[gpui::test]
fn the_long_form_editor_keeps_enter_after_resume_for_a_new_line(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let folder = project.path().to_str().unwrap().to_owned();
    index(dir.path(), &folder, cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, in_folder(&folder), cx);
    found_program(&view, cx);
    let expand = cx.debug_bounds("chat-long-form").unwrap();
    cx.simulate_click(expand.center(), Modifiers::default());
    settle(&view, &program, cx);
    cx.simulate_input("/resume");
    poll(&view, &program, cx);
    // The completion still shows, but Enter writes a new line.
    assert!(cx.debug_bounds("chat-resume-completion").is_some());
    cx.simulate_keystrokes("enter");
    settle(&view, &program, cx);
    assert!(cx.debug_bounds("chat-resume-popover").is_none());
    assert_eq!(composer_text(&view, cx), "/resume\n");
}

#[gpui::test]
fn home_lists_only_earlier_sessions_in_this_repository(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let folder = project.path().to_str().unwrap();
    let git = project.path().join(".git");
    std::fs::create_dir_all(git.join("refs/heads")).unwrap();
    std::fs::create_dir(git.join("objects")).unwrap();
    std::fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    index(dir.path(), folder, cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut snapshot = in_folder(folder);
    let ServerMessage::Snapshot { transcript, .. } = &mut snapshot else {
        unreachable!()
    };
    transcript.entries.clear();
    let _stream = attach_with(&view, &program, snapshot, cx);
    found_program(&view, cx);
    for _ in 0..2 {
        view.update(cx, |view, cx| view.poll_chat_home("w1:p1", cx));
        settle(&view, &program, cx);
    }
    assert!(cx.debug_bounds("chat-home-recent-0").is_some());
    assert!(cx.debug_bounds("chat-home-recent-1").is_none());
    view.read_with(cx, |view, _| {
        let repo = view
            .home_project(view.chats.pane("w1:p1").unwrap())
            .unwrap();
        assert_eq!(repo.branch.as_deref(), Some("main"));
        assert_eq!(view.home_recent(repo)[1].session, "earlier");
    });
}

#[gpui::test]
fn the_worktree_switch_uses_the_chat_checkout_and_preserves_the_draft(cx: &mut TestAppContext) {
    let project = tempfile::tempdir().unwrap();
    let folder = project.path().to_str().unwrap();
    let git = project.path().join(".git");
    std::fs::create_dir_all(git.join("refs/heads")).unwrap();
    std::fs::create_dir(git.join("objects")).unwrap();
    std::fs::write(git.join("HEAD"), "ref: refs/heads/topic\n").unwrap();
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| {
        let ws = &mut Arc::make_mut(view.live.snapshot.as_mut().unwrap()).workspaces[0];
        ws.new_workspace_cwd = folder.into();
        ws.worktree = Some(sheprd_client::protocol::ClientShellWorktree {
            key: git.canonicalize().unwrap().display().to_string(),
            label: "repo".into(),
            is_linked_worktree: false,
        });
        ws.branch = Some("topic".into());
    });
    let program = Program::new();
    let mut snapshot = in_folder(folder);
    let ServerMessage::Snapshot { transcript, .. } = &mut snapshot else {
        unreachable!()
    };
    transcript.entries.clear();
    let _stream = attach_with(&view, &program, snapshot, cx);
    view.update(cx, |view, cx| view.poll_chat_home("w1:p1", cx));
    settle(&view, &program, cx);
    cx.simulate_input("make it faster");
    assert!(cx.debug_bounds("chat-home").is_some());
    for selector in ["chat-home-host", "chat-home-worktree", "chat-home-here"] {
        assert!(cx.debug_bounds(selector).is_none());
    }
    view.update(cx, |view, _| {
        view.chats.pane_mut("w1:p1").unwrap().place = Some(Default::default())
    });
    settle(&view, &program, cx);
    for (selector, selected) in [("chat-home-worktree", true), ("chat-home-here", false)] {
        let button = cx.debug_bounds(selector).unwrap();
        cx.simulate_click(button.center(), Modifiers::default());
        settle(&view, &program, cx);
        view.read_with(cx, |view, _| {
            let pane = view.chats.pane("w1:p1").unwrap();
            assert!(view.home_workspace(pane).is_some());
            assert_eq!(pane.place.as_ref().unwrap().worktree, selected);
        });
        assert_eq!(composer_text(&view, cx), "make it faster");
    }
}
