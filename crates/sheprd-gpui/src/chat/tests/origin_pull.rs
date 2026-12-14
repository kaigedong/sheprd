//! A chat in a checkout made for a pull request lists it as soon as it
//! attaches, without opening the rail over the first prompt.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::{
    SheprdWindow,
    repo_items::{Kind, SavedContext},
};
use gpui::{Entity, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::{Change, Command, PullRequest, SessionInfo};
use sheprd_client::ConnectTarget;

const URL: &str = "https://github.com/sheprd-labs/herdr-gpui/pull/1446";
const CHECKOUT: &str = "/work/herdr-gpui-pr-1446";

/// Where the note is kept, the pane's folder, and its workspace's folder.
struct Seed<'a> {
    endpoint: Option<&'a str>,
    kind: Kind,
    pane: &'a str,
    workspace: &'a str,
}

impl Default for Seed<'_> {
    fn default() -> Self {
        Self {
            endpoint: None,
            kind: Kind::PullRequest,
            pane: CHECKOUT,
            workspace: CHECKOUT,
        }
    }
}

/// Seeds the note a New worktree from a pull request (or issue) leaves for
/// `CHECKOUT` under `seed.endpoint` (the window's own by default), and the
/// chat pane's and its workspace's folders.
fn seed(view: &Entity<SheprdWindow>, seed: Seed<'_>, cx: &mut VisualTestContext) {
    view.update(cx, |view, _| {
        let endpoint = seed
            .endpoint
            .map_or_else(|| view.endpoints[0].id.clone(), str::to_owned);
        let saved = SavedContext {
            kind: seed.kind,
            forge: "github".into(),
            repository: "sheprd-labs/herdr-gpui".into(),
            number: 1446,
            title: "Show the pull request at once".into(),
            url: URL.into(),
        };
        view.worktree_origins
            .insert(endpoint, CHECKOUT.into(), Some(saved));
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let pane = snapshot
            .panes
            .iter_mut()
            .find(|pane| pane.pane_id == "w1:p1")
            .unwrap();
        pane.cwd = Some(seed.pane.into());
        pane.foreground_cwd = Some(seed.pane.into());
        let workspace = pane.workspace_id.clone();
        for each in &mut snapshot.workspaces {
            if each.workspace_id == workspace {
                each.new_workspace_cwd = seed.workspace.into();
            }
        }
    });
}

fn session(cwd: &str) -> SessionInfo {
    SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: Some(cwd.into()),
        id: "session".into(),
        title: None,
    }
}

/// Polls a few times, then checks the chat was asked nothing.
fn asked_nothing(
    view: &Entity<SheprdWindow>,
    program: &Program,
    stream: &mut Peer,
    cx: &mut VisualTestContext,
) {
    for _ in 0..3 {
        poll(view, program, cx);
    }
    marker(view, stream, cx);
    assert_eq!(listed(view, cx), 0);
}

fn next(stream: &mut Peer) -> (sheprd_chat_protocol::CommandId, Command) {
    match read(stream) {
        Some(ClientMessage::Command { id, command }) => (id, command),
        other => panic!("expected a command, got {other:?}"),
    }
}

/// Queued behind every earlier command, so one sent by mistake shows here
/// rather than after a timeout.
fn marker(view: &Entity<SheprdWindow>, stream: &mut Peer, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| view.chat_send("w1:p1", Command::Cancel, cx));
    assert_eq!(next(stream).1, Command::Cancel);
}

fn listed(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |view, _| {
        view.chats
            .pane("w1:p1")
            .unwrap()
            .session
            .transcript()
            .pull_requests
            .len()
    })
}

#[gpui::test]
fn a_chat_in_a_pull_request_checkout_lists_it_on_attach(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    seed(&view, Seed::default(), cx);
    let mut stream = attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    let (id, command) = next(&mut stream);
    assert_eq!(command, Command::AddPullRequest { url: URL.into() });
    send(&mut stream, &ServerMessage::Ack { id, rejected: None });
    let pull_request = PullRequest::parse(URL).unwrap();
    send(
        &mut stream,
        &change(Change::PullRequest { pull_request }, cursor(1, 1)),
    );
    wait_until(|| {
        poll(&view, &program, cx);
        listed(&view, cx) == 1
    });
    assert!(cx.debug_bounds("chat-home").is_some());
    assert!(cx.debug_bounds("chat-rail").is_none());
    send(
        &mut stream,
        &change(
            Change::Push {
                entry: agent(1, "Reviewing the checkout."),
            },
            cursor(1, 2),
        ),
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-pull-requests").is_some()
    });
    assert!(cx.debug_bounds("chat-home").is_none());
    for _ in 0..3 {
        poll(&view, &program, cx);
    }
    marker(&view, &mut stream, cx);
}

#[gpui::test]
fn the_sessions_folder_finds_the_checkout_too(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let elsewhere = Seed {
        pane: "/elsewhere",
        ..Seed::default()
    };
    seed(&view, elsewhere, cx);
    let mut stream = attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    marker(&view, &mut stream, cx);
    let session = Some(session(CHECKOUT));
    send(
        &mut stream,
        &change(Change::Session { session }, cursor(1, 1)),
    );
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane("w1:p1").unwrap().session.since() == Some(cursor(1, 1))
        })
    });
    poll(&view, &program, cx);
    assert_eq!(
        next(&mut stream).1,
        Command::AddPullRequest { url: URL.into() }
    );
}

#[gpui::test]
fn an_issue_checkout_lists_nothing(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let issue = Seed {
        kind: Kind::Issue,
        ..Seed::default()
    };
    seed(&view, issue, cx);
    let mut stream = attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    asked_nothing(&view, &program, &mut stream, cx);
}

/// A chat started in another folder of a pull request workspace, or a
/// session resumed elsewhere, is not that checkout's.
#[gpui::test]
fn only_the_chats_own_folder_counts(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let other_checkout = Seed {
        pane: "/work/other-checkout",
        ..Seed::default()
    };
    seed(&view, other_checkout, cx);
    let mut stream = attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    asked_nothing(&view, &program, &mut stream, cx);
}

#[gpui::test]
fn the_sessions_folder_wins_over_the_panes(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    seed(&view, Seed::default(), cx);
    let mut transcript = Transcript::new("Claude");
    transcript.session = Some(session("/work/resumed-elsewhere"));
    let resumed = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let mut stream = attach_with(&view, &program, resumed, cx);
    asked_nothing(&view, &program, &mut stream, cx);
}

/// Another host's note for the same path is not this chat's.
#[gpui::test]
fn another_hosts_note_lists_nothing(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let remote = Seed {
        endpoint: Some("remote-host"),
        ..Seed::default()
    };
    seed(&view, remote, cx);
    let mut stream = attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    asked_nothing(&view, &program, &mut stream, cx);
}
