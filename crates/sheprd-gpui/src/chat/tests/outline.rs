//! The outline of a long chat: every prompt on the timeline while only the
//! newest entries are loaded, and a tick paging back to its prompt.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::{
    SheprdWindow,
    chat::session::{HistoryState, Session},
    sidebar::hosted::Action,
};
use gpui::{Entity, ListOffset, TestAppContext, VisualTestContext, px};
use serde_json::Value;
use sheprd_chat_protocol::{Command, CommandId, OutlineGap, OutlineTurn, Rejection};
use sheprd_client::ConnectTarget;

const PANE: &str = "w1:p1";

fn user(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            guest: None,
            files: 0,
            note: None,
            text: text.into(),
        },
    }
}

fn older(id: u64) -> OutlineTurn {
    OutlineTurn {
        id: EntryId(id),
        label: format!("prompt {id}"),
        summary: format!("reply {id}"),
    }
}

fn truncated(at: Cursor, entries: Vec<Entry>) -> ServerMessage {
    let mut message = snapshot(at, entries);
    if let ServerMessage::Snapshot { transcript, .. } = &mut message {
        transcript.truncated = true;
    }
    message
}

fn asked(message: Option<ClientMessage>) -> (CommandId, EntryId) {
    match message {
        Some(ClientMessage::Command {
            id,
            command: Command::LoadOutline { before },
        }) => (id, before),
        other => panic!("expected LoadOutline, got {other:?}"),
    }
}

fn ids(session: &Session) -> Vec<u64> {
    session.older_prompts().map(|turn| turn.id.0).collect()
}

#[test]
fn a_session_keeps_the_prompts_truncation_drops_and_asks_again_after_a_new_epoch() {
    let mut session = Session::default();
    session.begin();
    session.receive(welcome()).unwrap();
    session
        .receive(truncated(
            cursor(1, 5),
            vec![user(10, "ten"), agent(11, "yes"), user(12, "twelve")],
        ))
        .unwrap();
    assert!(!session.prompts_known());
    let (id, before) = asked(session.request_outline());
    assert_eq!(before, EntryId(10));
    assert!(session.request_outline().is_none(), "asked once");

    // The live window moves on before the answer, which still leaves no gap.
    session
        .receive(change(
            Change::Truncate {
                before: EntryId(12),
            },
            cursor(1, 6),
        ))
        .unwrap();
    session
        .receive(ServerMessage::Outline {
            id,
            turns: vec![older(1), older(5)],
            gap: None,
        })
        .unwrap();
    session
        .receive(ServerMessage::Ack { id, rejected: None })
        .unwrap();
    assert_eq!(ids(&session), [1, 5, 10]);
    assert!(session.prompts_known());

    session
        .receive(truncated(cursor(2, 0), vec![user(40, "other")]))
        .unwrap();
    assert_eq!(ids(&session), [0; 0]);
    assert_eq!(asked(session.request_outline()).1, EntryId(40));
}

#[test]
fn an_older_program_refuses_quietly_and_a_lost_request_is_made_again() {
    let mut session = Session::default();
    session.begin();
    session.receive(welcome()).unwrap();
    session
        .receive(truncated(cursor(1, 5), vec![user(10, "ten")]))
        .unwrap();
    let (first, _) = asked(session.request_outline());
    session.lost(&Error::Closed);
    assert!(session.request_outline().is_none(), "not connected");
    session.begin();
    session.receive(welcome()).unwrap();
    let (id, _) = asked(session.request_outline());
    assert_ne!(id, first);
    session
        .receive(ServerMessage::Ack {
            id,
            rejected: Some(Rejection::Unsupported),
        })
        .unwrap();
    assert_eq!(session.rejection(), None);
    assert!(session.request_outline().is_none());
    assert!(!session.prompts_known());
}

fn turns(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Value {
    view.read_with(cx, |view, _| view.hosted_chat_turns())
}

fn redraw(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
}

/// A chat with entries 100 to 139 loaded and three prompts before them.
fn outlined(
    view: &Entity<SheprdWindow>,
    program: &Program,
    gap: Option<OutlineGap>,
    cx: &mut VisualTestContext,
) -> Peer {
    view.update(cx, |view, _| {
        view.hosted = true;
        view.config.features.moonframe_tools = true;
        view.config.chat.max_width = 400;
    });
    let mut entries = vec![user(100, "newest")];
    entries.extend((101..140).map(|id| agent(id, "Some of the reply.")));
    let mut stream = attach_with(view, program, truncated(cursor(1, 0), entries), cx);
    poll(view, program, cx);
    let (id, before) = asked(read(&mut stream));
    assert_eq!(before, EntryId(100));
    send(
        &mut stream,
        &ServerMessage::Outline {
            id,
            turns: vec![older(1), older(20), older(60)],
            gap,
        },
    );
    send(&mut stream, &ServerMessage::Ack { id, rejected: None });
    wait_until(|| {
        poll(view, program, cx);
        redraw(view, cx);
        turns(view, cx)["entries"]
            .as_array()
            .is_some_and(|entries| entries.len() == 4 + usize::from(gap.is_some()))
    });
    stream
}

fn click(view: &Entity<SheprdWindow>, entry: u64, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.hosted_action(
                Action::ChatTurn {
                    pane: PANE.into(),
                    entry,
                },
                window,
                cx,
            );
        });
    });
    redraw(view, cx);
}

fn page_asked(stream: &mut Peer) -> (CommandId, EntryId) {
    match read(stream) {
        Some(ClientMessage::Command {
            id,
            command: Command::LoadHistory { before, .. },
        }) => (id, before),
        other => panic!("expected LoadHistory, got {other:?}"),
    }
}

fn page(stream: &mut Peer, id: CommandId, from: u64, to: u64) {
    let entries = (from..to)
        .map(|id| match id {
            1 | 20 | 60 => user(id, &format!("prompt {id}")),
            _ => agent(id, "Some of the reply."),
        })
        .collect();
    send(
        stream,
        &ServerMessage::History {
            id,
            entries,
            has_more: from > 1,
            trimmed: false,
        },
    );
    send(stream, &ServerMessage::Ack { id, rejected: None });
}

#[gpui::test]
fn the_timeline_shows_every_prompt_and_a_tick_pages_back_to_one(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = outlined(&view, &program, None, cx);
    let shown = turns(&view, cx);
    assert_eq!(shown["entries"][0]["label"], "1/4 · prompt 1");
    assert_eq!(shown["entries"][0]["summary"], "reply 1");
    assert_eq!(shown["entries"][3]["label"], "4/4 · newest");
    assert_eq!(shown["selected"], "100");

    // At once: the tick is marked, and the header says it is loading.
    click(&view, 20, cx);
    assert_eq!(turns(&view, cx)["selected"], "20");
    assert!(cx.debug_bounds("chat-history-loading").is_some());
    let (id, before) = page_asked(&mut stream);
    assert_eq!(before, EntryId(100));
    page(&mut stream, id, 50, 100);

    // The prompt is further back still: the next page is asked for.
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(PANE).unwrap().session.transcript().entries[0].id == EntryId(50)
        })
    });
    let (id, before) = page_asked(&mut stream);
    assert_eq!(before, EntryId(50));
    assert_eq!(turns(&view, cx)["selected"], "20");
    page(&mut stream, id, 1, 50);
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(PANE).unwrap().session.history_state() == HistoryState::Complete
        })
    });
    redraw(&view, cx);
    let top = view.read_with(cx, |view, _| {
        let pane = view.chats.pane(PANE).unwrap();
        assert_eq!(pane.seeking(), None);
        pane.list.logical_scroll_top().item_ix
    });
    assert_eq!(top, 19, "entry 20 is at the top");
    let shown = turns(&view, cx);
    assert_eq!(shown["selected"], "20");
    assert_eq!(shown["entries"].as_array().unwrap().len(), 4);
}

#[gpui::test]
fn scrolling_away_gives_up_paging_back(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = outlined(&view, &program, None, cx);
    click(&view, 1, cx);
    let (id, _) = page_asked(&mut stream);
    view.update(cx, |view, _| {
        let pane = view.chats.pane_mut(PANE).unwrap();
        pane.glide.user_scrolled();
        pane.list.scroll_to(ListOffset {
            item_ix: 5,
            offset_in_item: px(0.),
        });
    });
    page(&mut stream, id, 50, 100);
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(PANE).unwrap().session.transcript().entries[0].id == EntryId(50)
        })
    });
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane(PANE).unwrap();
        assert_eq!(pane.seeking(), None);
        // Still on the entry that was the sixth.
        assert_eq!(pane.list.logical_scroll_top().item_ix, 55);
    });
}

#[gpui::test]
fn the_marker_of_deleted_prompts_counts_them_and_goes_to_the_next_one(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let gap = OutlineGap {
        after: EntryId(1),
        deleted: Some(6),
        unnamed: 0,
    };
    let mut stream = outlined(&view, &program, Some(gap), cx);
    let shown = turns(&view, cx);
    assert_eq!(shown["entries"][0]["label"], "1/10 · prompt 1");
    assert_eq!(shown["entries"][1]["id"], "2");
    assert!(shown["entries"][1]["day"].is_string());
    assert!(shown["entries"][1]["summary"].is_string());
    assert_eq!(shown["entries"][2]["label"], "8/10 · prompt 20");
    assert_eq!(shown["entries"][4]["label"], "10/10 · newest");

    // Nothing is left to show there: the first prompt after it is.
    click(&view, 2, cx);
    assert_eq!(turns(&view, cx)["selected"], "20");
    page_asked(&mut stream);
}

#[gpui::test]
fn prompts_the_outline_did_not_name_count_once_when_paged_back(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    // Prompts 10 and 12 are past the outline's cap, and two were deleted.
    let gap = OutlineGap {
        after: EntryId(1),
        deleted: Some(2),
        unnamed: 2,
    };
    let mut stream = outlined(&view, &program, Some(gap), cx);
    assert_eq!(turns(&view, cx)["total"], 8);

    click(&view, 1, cx);
    for (from, to, hidden) in [(11, 100, 3), (1, 11, 2)] {
        let (id, _) = page_asked(&mut stream);
        let entries = (from..to)
            .filter(|id| !(2..5).contains(id))
            .map(|id| match id {
                1 | 10 | 12 | 20 | 60 => user(id, "a prompt"),
                _ => agent(id, "Some of the reply."),
            })
            .collect();
        send(
            &mut stream,
            &ServerMessage::History {
                id,
                entries,
                has_more: from > 1,
                trimmed: false,
            },
        );
        wait_until(|| {
            poll(&view, &program, cx);
            view.read_with(cx, |view, _| {
                view.chats.pane(PANE).unwrap().session.transcript().entries[0].id == EntryId(from)
            })
        });
        redraw(&view, cx);
        let shown = turns(&view, cx);
        assert_eq!(shown["total"], 8, "after the page from {from}");
        let label = shown["entries"][1]["label"].as_str().unwrap();
        assert!(label.contains(&hidden.to_string()), "{label}");
    }
}

#[gpui::test]
fn a_click_on_a_loaded_prompt_gives_up_an_earlier_jump(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = outlined(&view, &program, None, cx);
    click(&view, 1, cx);
    let (id, _) = page_asked(&mut stream);
    // The first row, where the jump holds the list too.
    click(&view, 100, cx);
    assert_eq!(turns(&view, cx)["selected"], "100");
    page(&mut stream, id, 50, 100);
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(PANE).unwrap().session.transcript().entries[0].id == EntryId(50)
        })
    });
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane(PANE).unwrap();
        assert_eq!(pane.seeking(), None);
        assert_eq!(
            pane.list.logical_scroll_top().item_ix,
            50,
            "still on the prompt clicked last"
        );
    });
}

#[gpui::test]
fn a_jump_opens_the_fold_that_paging_back_brings_over_its_prompt(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = outlined(&view, &program, None, cx);
    // The loaded entries hold only the brought conversation's last prompt,
    // with nothing before it to fold.
    let info = sheprd_chat_protocol::SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: Some(EntryId(105)),
        cwd: None,
        id: "s1".into(),
        title: None,
    };
    send(
        &mut stream,
        &change(
            Change::Session {
                session: Some(info),
            },
            cursor(1, 1),
        ),
    );
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            let pane = view.chats.pane(PANE).unwrap();
            pane.session.transcript().session.is_some()
        })
    });
    view.read_with(cx, |view, _| {
        assert!(view.chats.pane(PANE).unwrap().earlier().is_none());
    });

    click(&view, 20, cx);
    let (id, _) = page_asked(&mut stream);
    page(&mut stream, id, 50, 100);
    // The fold is open on the way too, so its rows and the header show.
    let (id, _) = page_asked_polling(&view, &program, &mut stream, cx);
    view.read_with(cx, |view, _| {
        assert!(view.chats.pane(PANE).unwrap().earlier().unwrap().open);
    });
    page(&mut stream, id, 1, 50);
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(PANE).unwrap().seeking().is_none()
        })
    });
    redraw(&view, cx);
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane(PANE).unwrap();
        assert!(!pane.earlier().unwrap().hides(19));
        assert_eq!(pane.list.logical_scroll_top().item_ix, 19);
    });
    assert_eq!(turns(&view, cx)["selected"], "20");
}

/// The next page asked for, once the view took in the one before.
fn page_asked_polling(
    view: &Entity<SheprdWindow>,
    program: &Program,
    stream: &mut Peer,
    cx: &mut VisualTestContext,
) -> (CommandId, EntryId) {
    let first =
        |view: &SheprdWindow| view.chats.pane(PANE).unwrap().session.transcript().entries[0].id;
    let before = view.read_with(cx, |view, _| first(view));
    wait_until(|| {
        poll(view, program, cx);
        view.read_with(cx, |view, _| first(view) != before)
    });
    page_asked(stream)
}
