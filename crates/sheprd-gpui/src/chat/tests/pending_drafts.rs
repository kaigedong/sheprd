//! A draft held for a chat that is still starting lands in its message box,
//! unsent, once the chat attaches, and is dropped if it never does.

use super::{
    overlay::{attach_with, open},
    *,
};
use crate::{SheprdWindow, chat::pending_draft};
use gpui::TestAppContext;
use sheprd_chat_protocol::EndpointId;
use sheprd_client::ConnectTarget;

const ENDPOINT: &str = "0123456789abcdef0123456789abcdef";

fn idle() -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

fn composer_text(view: &gpui::Entity<SheprdWindow>, cx: &mut gpui::VisualTestContext) -> String {
    view.read_with(cx, |view, cx| {
        let pane = view
            .chats
            .panes()
            .find(|pane| pane.target.endpoint.to_string() == ENDPOINT)
            .unwrap();
        pane.composer.as_ref().unwrap().read(cx).text().to_owned()
    })
}

#[gpui::test]
fn a_held_draft_waits_for_its_chat_then_fills_the_message_box(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let endpoint: EndpointId = ENDPOINT.parse().unwrap();
    let draft = "Here is a conversation someone shared with me: /state/abc.md.";
    cx.update(|_, cx| pending_draft::hold(endpoint.clone(), draft.into(), cx));
    // Before the chat attaches, the draft waits.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.apply_pending_drafts(Instant::now(), window, cx)
        })
    });
    assert!(cx.update(|_, cx| pending_draft::waiting(&endpoint, cx)));

    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.apply_pending_drafts(Instant::now(), window, cx)
        })
    });
    assert!(!cx.update(|_, cx| pending_draft::waiting(&endpoint, cx)));
    assert_eq!(composer_text(&view, cx), draft);
    // It is a draft: the agent has not been asked anything.
    view.read_with(cx, |view, _| {
        let pane = view.chats.panes().next().unwrap();
        assert!(pane.session.transcript().entries.is_empty());
    });
}

#[gpui::test]
fn a_draft_whose_chat_never_attaches_is_dropped(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let endpoint: EndpointId = "00000000000000000000000000000001".parse().unwrap();
    cx.update(|_, cx| pending_draft::hold(endpoint.clone(), "text".into(), cx));
    let later = Instant::now() + pending_draft::KEEP;
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.apply_pending_drafts(later, window, cx))
    });
    assert!(!cx.update(|_, cx| pending_draft::waiting(&endpoint, cx)));
}
