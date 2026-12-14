#![allow(clippy::unwrap_used)]
use super::*;

mod brief;
mod core_routing;
mod favorite;
mod like;
mod new_space;
mod switch;
mod unread;
mod voice;
use crate::{
    control::protocol::{Caller, chat::Reply},
    sidebar::layout_tests::fixture_window,
};

fn call(op: ChatOp) -> Call<ChatOp> {
    Call {
        caller: Caller::default(),
        op,
    }
}

fn code(response: &Response) -> Option<ErrorCode> {
    match response {
        Response::Error { code, .. } => Some(*code),
        _ => None,
    }
}

#[gpui::test]
fn chat_requests_need_a_window(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        assert_eq!(
            code(&serve(
                call(ChatOp::Inbox {
                    pane: None,
                    action: None,
                    until_ms: None
                }),
                cx
            )),
            Some(ErrorCode::NoWindow)
        );
        assert_eq!(
            code(&serve(call(ChatOp::Status), cx)),
            Some(ErrorCode::NoWindow)
        );
    });
}

#[gpui::test]
fn a_window_without_chats_lists_none_and_shows_none(cx: &mut gpui::TestAppContext) {
    let (_view, cx) = cx.add_window_view(fixture_window);
    cx.cx.update(|cx| {
        assert_eq!(
            serve(call(ChatOp::Status), cx),
            Response::Chat {
                reply: Reply::Chats { chats: Vec::new() }
            }
        );
        let show = serve(
            call(ChatOp::View {
                switch: crate::control::protocol::app::Switch::On,
                pane: Some("w1:p1".into()),
            }),
            cx,
        );
        assert_eq!(code(&show), Some(ErrorCode::NotFound));
    });
}

#[gpui::test]
fn a_new_chat_names_a_known_agent_and_needs_herdr_acp(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.cx.update(|cx| {
        let unknown = serve(
            call(ChatOp::New {
                agent: Some("cursor".into()),
                pane: None,
                prompt: None,
            }),
            cx,
        );
        assert_eq!(code(&unknown), Some(ErrorCode::InvalidRequest));
    });
    view.update(cx, |view, _| {
        view.chats.program = crate::chat::Program::Missing;
    });
    cx.cx.update(|cx| {
        let missing = serve(
            call(ChatOp::New {
                agent: Some("claude".into()),
                pane: None,
                prompt: None,
            }),
            cx,
        );
        assert_eq!(code(&missing), Some(ErrorCode::Unsupported));
    });
}

#[gpui::test]
fn converting_needs_chats_on_and_an_agent_to_move(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, _| view.config.features.acp_chats = false);
    cx.cx.update(|cx| {
        let off = serve(call(ChatOp::Convert { pane: None }), cx);
        assert_eq!(code(&off), Some(ErrorCode::Unsupported));
    });
}

#[test]
fn a_caller_in_a_core_terminal_converts_its_own_terminal() {
    let from_core = Caller {
        terminal_id: Some("t7".into()),
        ..Caller::default()
    };
    assert_eq!(callers_pane(&from_core).as_deref(), Some("core:t7"));
    let from_herdr = Caller {
        pane_id: Some("w1:p1".into()),
        ..Caller::default()
    };
    assert_eq!(callers_pane(&from_herdr).as_deref(), Some("w1:p1"));
    // Neither: the focused pane is the window's to pick.
    assert_eq!(callers_pane(&Caller::default()), None);
}

mod shortcuts;

#[gpui::test]
fn palette_commands_and_suggestions_read_only_the_target_chat(cx: &mut gpui::TestAppContext) {
    use crate::control::protocol::chat::SuggestionInfo;
    use sheprd_chat_protocol::{Cursor, Entry, EntryId, EntryKind, ServerMessage, Transcript};
    let (view, cx) = cx.add_window_view(fixture_window);
    switch::attach_gemini_pane(&view, cx);
    view.update(cx, |view, _| {
        let mut transcript = Transcript::new("Gemini");
        transcript
            .commands
            .push(sheprd_chat_protocol::SlashCommand {
                name: "review".into(),
                hint: None,
                description: "Review changes".into(),
            });
        transcript.entries.push(Entry {
            id: EntryId(1),
            kind: EntryKind::Agent {
                text: "Done.\n::next Run it".into(),
            },
        });
        view.chats
            .pane_mut("p1")
            .unwrap()
            .session
            .receive(ServerMessage::Snapshot {
                cursor: Cursor::new_epoch(),
                transcript: Box::new(transcript),
            })
            .unwrap();
    });
    cx.cx.update(|cx| {
        let Response::Chat {
            reply: Reply::Commands {
                commands, complete, ..
            },
        } = serve(
            call(ChatOp::Commands {
                pane: Some("p1".into()),
            }),
            cx,
        )
        else {
            panic!("expected commands")
        };
        assert!(complete);
        assert_eq!(commands[0].name, "review");
        let request = |pane: &str| {
            call(ChatOp::Suggestions {
                pane: Some(pane.into()),
            })
        };
        assert_eq!(
            code(&serve(request("missing"), cx)),
            Some(ErrorCode::NotFound)
        );
        assert_eq!(
            serve(request("p1"), cx),
            Response::Chat {
                reply: Reply::Suggestions {
                    pane_id: "p1".into(),
                    suggestions: vec![SuggestionInfo {
                        label: "Run it".into(),
                        shortcut: None,
                        sent: false
                    }],
                },
            }
        );
    });
}
