//! First prompt delivery between a desktop home and its new core chat.

use super::*;

#[gpui::test]
fn home_holds_the_draft_until_the_new_chat_accepts_it(cx: &mut TestAppContext) {
    const SOURCE: &str = "w1:p1";
    const DESTINATION: &str = "fedcba9876543210fedcba9876543210";
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _source = overlay::attach_with(&view, &program, snapshot(cursor(1, 0), Vec::new()), cx);
    cx.simulate_input("first task");
    view.update(cx, |view, _| {
        view.core_terminals.show_for_test(
            TabId::test(DRIVEN),
            Panes::single(id("t1")),
            false,
            vec![info("t1", Some(DESTINATION))],
        );
        view.track_home_for_test(SOURCE, DESTINATION.parse().unwrap(), "first task");
    });
    overlay::poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-home-progress").is_some());
    let (mut dest, _) = program.accept();
    send(&mut dest, &welcome());
    // Older destination programs can publish Idle before the final
    // permission change. Neither send nor discard the launch at that point.
    let mut initial = snapshot(cursor(2, 0), vec![]);
    if let ServerMessage::Snapshot { transcript, .. } = &mut initial {
        transcript.auto_accept = true;
    }
    send(&mut dest, &initial);
    wait_until(|| {
        overlay::poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats
                .pane(&key(&id("t1")))
                .is_some_and(|pane| pane.session.transcript().auto_accept)
        })
    });
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane(SOURCE).unwrap();
        assert!(pane.error.is_none());
        assert_eq!(
            view.home_launch_status(pane),
            Some(crate::i18n::fl!("chat-home-starting", agent = "Claude"))
        );
    });
    send(
        &mut dest,
        &change(Change::AutoAccept { on: false }, cursor(2, 1)),
    );
    for rejected in [Some(sheprd_chat_protocol::Rejection::NotReady), None] {
        wait_until(|| {
            overlay::poll(&view, &program, cx);
            view.read_with(cx, |view, _| {
                let pane = view.chats.pane(SOURCE).unwrap();
                view.home_launch_status(pane)
                    .is_some_and(|status| status == crate::i18n::fl!("chat-home-sending"))
            })
        });
        let Some(ClientMessage::Command {
            id,
            command: sheprd_chat_protocol::Command::Prompt { text, .. },
        }) = read(&mut dest)
        else {
            panic!("first prompt")
        };
        assert_eq!(text, "first task");
        view.update(cx, |view, cx| {
            let input = view.chats.pane(SOURCE).unwrap().composer.clone().unwrap();
            assert_eq!(input.read(cx).text(), "first task");
            view.submit_chat_prompt(SOURCE, &input, cx);
            assert_eq!(input.read(cx).text(), "first task");
        });
        send(&mut dest, &ServerMessage::Ack { id, rejected });
        wait_until(|| {
            overlay::poll(&view, &program, cx);
            view.read_with(cx, |view, _| {
                view.home_launch_status(view.chats.pane(SOURCE).unwrap())
                    .is_none()
            })
        });
        view.update(cx, |view, cx| {
            let pane = view.chats.pane(SOURCE).unwrap();
            let draft = pane.composer.as_ref().unwrap().read(cx).text();
            if rejected.is_some() {
                assert_eq!(draft, "first task");
                assert!(pane.error.is_some());
                view.track_home_for_test(SOURCE, DESTINATION.parse().unwrap(), "first task");
            } else {
                assert_eq!(draft, "");
            }
        });
    }
}
