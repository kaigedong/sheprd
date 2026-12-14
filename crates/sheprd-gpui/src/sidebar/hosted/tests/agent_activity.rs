use super::*;
use crate::chat::{Route, Surface, Target};
use sheprd_chat_protocol::{
    Change, Cursor, EndpointId, Entry, EntryId, EntryKind, ServerMessage, SessionInfo, Status,
    Tool, ToolKind, ToolStatus, Transcript, VERSION,
};
use std::time::Instant;

fn attach_chat(view: &mut SheprdWindow, pane_id: &str, transcript: Transcript) {
    let target = Target {
        endpoint: EndpointId::random(),
        existing: None,
        pane_id: pane_id.to_owned(),
        route: Route::Local,
        surface: Surface::Herdr,
    };
    let _ = view
        .chats
        .reconcile(vec![target], Instant::now(), &mut |_, _, _| {
            Err(crate::chat::Error::NotAttached)
        });
    let pane = view.chats.pane_mut(pane_id).unwrap();
    pane.session.begin();
    pane.session
        .receive(ServerMessage::Welcome {
            agent: transcript.agent.clone(),
            pane: Some(pane_id.to_owned()),
            version: VERSION,
        })
        .unwrap();
    pane.session
        .receive(ServerMessage::Snapshot {
            cursor: Cursor {
                epoch: uuid::Uuid::nil(),
                seq: 1,
            },
            transcript: Box::new(transcript),
        })
        .unwrap();
}

#[gpui::test]
fn hosted_agents_surface_live_chat_title_and_activity_and_invalidate_stamp_selectively(
    cx: &mut TestAppContext,
) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    view.update(cx, |view, cx| {
        let mut snapshot = crate::sidebar::layout_tests::snapshot(2);
        snapshot.agents[0].display_agent = Some("Antigravity".into());
        snapshot.agents[0].name = Some("Antigravity".into());
        snapshot.agents[0].agent = Some("antigravity".into());
        snapshot.agents[0].title = None;
        snapshot.agents[0].agent_status = AgentStatus::Working;
        view.live.snapshot = Some(Arc::new(snapshot));

        let mut transcript = Transcript::new("Antigravity");
        transcript.status = Status::Working;
        transcript.session = Some(SessionInfo {
            restored_entries: Default::default(),
            can_steer: false,
            continued: None,
            cwd: None,
            id: "sess-1".into(),
            title: Some("Improve details agents panel".into()),
        });
        transcript.entries.push(Entry {
            id: EntryId(1),
            kind: EntryKind::Tool(Tool {
                call_id: "c1".into(),
                content: Vec::new(),
                kind: ToolKind::Edit,
                locations: vec!["crates/sheprd-gpui/moonframe/app/mods/details/main.luau".into()],
                parent: None,
                started_ms: Some(1_000),
                status: ToolStatus::InProgress,
                title: "edit".into(),
            }),
        });
        attach_chat(view, "p0", transcript);

        let state = view.hosted_state(cx);
        let agents = state.main["agents"].as_array().unwrap();
        let p0 = agents.iter().find(|agent| agent["pane"] == "p0").unwrap();
        assert_eq!(p0["title"], "Improve details agents panel");
        assert_eq!(p0["activity"], "Editing details/main.luau");
        assert_eq!(p0["status"], "working");

        // Starting an agent reply changes activity to "Writing…" and invalidates Stamp.
        let before_reply = view.hosted_stamp();
        let chat = view.chats.pane_mut("p0").unwrap();
        chat.session
            .receive(ServerMessage::Change {
                cursor: Cursor {
                    epoch: uuid::Uuid::nil(),
                    seq: 2,
                },
                change: Change::Replace {
                    entry: Entry {
                        id: EntryId(1),
                        kind: EntryKind::Tool(Tool {
                            call_id: "c1".into(),
                            content: Vec::new(),
                            kind: ToolKind::Edit,
                            locations: vec![
                                "crates/sheprd-gpui/moonframe/app/mods/details/main.luau".into(),
                            ],
                            parent: None,
                            started_ms: Some(1_000),
                            status: ToolStatus::Completed,
                            title: "edit".into(),
                        }),
                    },
                },
            })
            .unwrap();
        chat.session
            .receive(ServerMessage::Change {
                cursor: Cursor {
                    epoch: uuid::Uuid::nil(),
                    seq: 3,
                },
                change: Change::Push {
                    entry: Entry {
                        id: EntryId(2),
                        kind: EntryKind::Agent {
                            text: "Updated".into(),
                        },
                    },
                },
            })
            .unwrap();
        assert!(
            view.hosted_stamp() != before_reply,
            "tool completion and reply start must invalidate hosted stamp"
        );
        let state = view.hosted_state(cx);
        let p0 = state.main["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|agent| agent["pane"] == "p0")
            .unwrap();
        assert_eq!(p0["activity"], "Writing…");

        // Streaming token chunks into the same Agent entry must NOT invalidate Stamp.
        let before_chunk = view.hosted_stamp();
        view.chats
            .pane_mut("p0")
            .unwrap()
            .session
            .receive(ServerMessage::Change {
                cursor: Cursor {
                    epoch: uuid::Uuid::nil(),
                    seq: 4,
                },
                change: Change::Append {
                    id: EntryId(2),
                    text: " the details panel.".into(),
                },
            })
            .unwrap();
        assert!(
            view.hosted_stamp() == before_chunk,
            "streaming reply chunks must not force hosted state rebuilds"
        );

        // Changing session title invalidates Stamp immediately.
        view.chats
            .pane_mut("p0")
            .unwrap()
            .session
            .receive(ServerMessage::Change {
                cursor: Cursor {
                    epoch: uuid::Uuid::nil(),
                    seq: 5,
                },
                change: Change::Session {
                    session: Some(SessionInfo {
                        restored_entries: Default::default(),
                        can_steer: false,
                        continued: None,
                        cwd: None,
                        id: "sess-1".into(),
                        title: Some("Details panel polish".into()),
                    }),
                },
            })
            .unwrap();
        assert!(
            view.hosted_stamp() != before_chunk,
            "session title updates must invalidate hosted stamp"
        );
        let state = view.hosted_state(cx);
        let p0 = state.main["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|agent| agent["pane"] == "p0")
            .unwrap();
        assert_eq!(p0["title"], "Details panel polish");
    });
}
