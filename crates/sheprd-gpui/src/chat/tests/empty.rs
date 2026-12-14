//! A connected chat with no entries still tells the user what to do.

use super::*;
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::{Command, Mode, Modes, OptionValue, SessionInfo};
use sheprd_client::ConnectTarget;

#[gpui::test]
fn the_first_message_replaces_the_empty_chat_prompt(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = overlay::attach_with(&view, &program, snapshot(cursor(1, 0), Vec::new()), cx);

    assert!(cx.debug_bounds("chat-home").is_some());
    assert!(cx.debug_bounds("chat-composer").is_some());

    send(
        &mut stream,
        &change(
            Change::Push {
                entry: agent(1, "Hello."),
            },
            cursor(1, 1),
        ),
    );
    wait_until(|| {
        overlay::poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats
                .pane("w1:p1")
                .is_some_and(|chat| !chat.session.transcript().entries.is_empty())
        })
    });
    assert!(cx.debug_bounds("chat-home").is_none());
}

#[gpui::test]
fn permissions_close_on_escape_and_send_the_legacy_mode(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.modes = Some(Modes {
        available: ["default", "plan", "bypassPermissions"]
            .into_iter()
            .map(|id| Mode {
                id: id.into(),
                name: id.into(),
                description: Some("Mode details".into()),
            })
            .collect(),
        current: "default".into(),
    });
    let mut stream = overlay::attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    let button = cx.debug_bounds("chat-home-mode").unwrap();
    assert!(button.top() >= cx.debug_bounds("chat-composer").unwrap().bottom());
    cx.simulate_click(button.center(), Modifiers::default());
    overlay::poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-home-permissions").is_some());
    cx.simulate_keystrokes("escape");
    overlay::poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-home-permissions").is_none());
    cx.simulate_click(button.center(), Modifiers::default());
    overlay::poll(&view, &program, cx);
    let plan = cx.debug_bounds("chat-home-choice-1").unwrap();
    cx.simulate_click(plan.center(), Modifiers::default());
    overlay::poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-home-permissions").is_none());
    let Some(ClientMessage::Command { command, .. }) = read(&mut stream) else {
        panic!("expected a mode command")
    };
    assert_eq!(command, Command::SetMode { id: "plan".into() });
}

#[gpui::test]
fn shift_tab_cycles_the_mode_setting_and_preserves_the_draft(cx: &mut TestAppContext) {
    use sheprd_chat_protocol::{Choice, ConfigOption, OptionCategory, OptionKind};
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Codex");
    transcript.status = Status::Idle;
    transcript.options.push(ConfigOption {
        category: OptionCategory::Mode,
        id: "approval".into(),
        name: "Permissions".into(),
        description: None,
        kind: OptionKind::Select {
            current: "plan".into(),
            choices: ["default", "plan"]
                .into_iter()
                .map(|id| Choice {
                    id: id.into(),
                    name: id.into(),
                    description: None,
                    group: None,
                })
                .collect(),
        },
    });
    let mut stream = overlay::attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    cx.simulate_input("Keep this");
    cx.simulate_keystrokes("shift-tab");
    overlay::poll(&view, &program, cx);
    let Some(ClientMessage::Command { id, command }) = read(&mut stream) else {
        panic!("expected a mode command")
    };
    assert_eq!(
        command,
        Command::SetOption {
            id: "approval".into(),
            value: OptionValue::Choice {
                id: "default".into()
            }
        }
    );
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.chats.pane("w1:p1").unwrap().session.pending_mode(),
            Some("default")
        )
    });
    send(
        &mut stream,
        &ServerMessage::Ack {
            id,
            rejected: Some(sheprd_chat_protocol::Rejection::UnknownMode),
        },
    );
    wait_until(|| {
        overlay::poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats
                .pane("w1:p1")
                .unwrap()
                .session
                .pending_mode()
                .is_none()
        })
    });
    assert!(cx.debug_bounds("chat-problem").is_some());
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.chats
                .pane("w1:p1")
                .unwrap()
                .composer
                .as_ref()
                .unwrap()
                .read(cx)
                .text(),
            "Keep this"
        )
    });
}

#[gpui::test]
fn failing_ci_drafts_a_prompt_and_passing_ci_hides_the_card(cx: &mut TestAppContext) {
    use sheprd_github::pull_request::{Outcome, branch_fixture};
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        id: "current".into(),
        cwd: Some("/project".into()),
        title: None,
        continued: None,
        can_steer: false,
    });
    let _stream = overlay::attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    view.update(cx, |view, cx| {
        view.main_ci.seed(
            "/project",
            branch_fixture("main", &[("build", Outcome::Failed)]),
        );
        cx.notify();
    });
    overlay::poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-rail").is_none());
    let toggle = cx.debug_bounds("chat-rail-toggle").unwrap();
    cx.simulate_click(toggle.center(), Modifiers::default());
    overlay::poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-rail").is_some());
    cx.simulate_click(toggle.center(), Modifiers::default());
    overlay::poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-rail").is_none());
    let card = cx.debug_bounds("chat-home-ci").unwrap();
    cx.simulate_click(card.center(), Modifiers::default());
    overlay::poll(&view, &program, cx);
    view.update(cx, |view, cx| {
        let draft = view
            .chats
            .pane("w1:p1")
            .unwrap()
            .composer
            .as_ref()
            .unwrap()
            .read(cx)
            .text();
        assert!(draft.contains("main"), "{draft}");
        view.main_ci.seed(
            "/project",
            branch_fixture("main", &[("build", Outcome::Passed)]),
        );
        cx.notify();
    });
    overlay::poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-home-ci").is_none());
}

#[gpui::test]
fn host_sheet_dismisses_and_a_stale_destination_never_sends_here(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = overlay::attach_with(&view, &program, snapshot(cursor(1, 0), Vec::new()), cx);
    assert!(cx.debug_bounds("chat-home-host").is_none());
    view.update(cx, |view, _| {
        view.chats.pane_mut("w1:p1").unwrap().place = Some(Default::default())
    });
    overlay::poll(&view, &program, cx);
    let button = cx.debug_bounds("chat-home-host").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    overlay::poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-home-hosts").is_some());
    cx.simulate_keystrokes("escape");
    overlay::poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-home-hosts").is_none());
    view.update(cx, |view, cx| {
        let key = "w1:p1";
        let pane = view.chats.pane_mut(key).unwrap();
        pane.place.as_mut().unwrap().host = Some(("missing".into(), ConnectTarget::Local));
        let input = pane.composer.clone().unwrap();
        input.update(cx, |input, cx| input.set_text_at("keep me", 7, cx));
        view.submit_chat_prompt(key, &input, cx);
        assert_eq!(input.read(cx).text(), "keep me");
        assert!(view.chats.pane(key).unwrap().error.is_some());
    });
}

#[gpui::test]
fn startup_keeps_the_composer_in_place_until_enter(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = overlay::attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(Transcript::new("Claude")),
        },
        cx,
    );
    assert!(cx.debug_bounds("chat-home").is_some());
    let start = cx.debug_bounds("chat-composer").unwrap();
    cx.simulate_input("first task");
    send(
        &mut stream,
        &change(
            Change::Status {
                status: Status::Idle,
            },
            cursor(1, 1),
        ),
    );
    wait_until(|| {
        overlay::poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats
                .pane("w1:p1")
                .unwrap()
                .session
                .transcript()
                .status
                == Status::Idle
        })
    });
    assert_eq!(start.top(), cx.debug_bounds("chat-composer").unwrap().top());
    cx.simulate_keystrokes("enter");
    overlay::poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-home").is_none());
    assert!(cx.debug_bounds("chat-empty").is_none());
    // Hold the first frame without depending on the speed of a draw.
    view.update(cx, |view, cx| {
        let chat = view.chats.pane_mut("w1:p1").unwrap();
        assert!(chat.home_sent.is_some());
        chat.home_sent = Some(crate::motion::now() + Duration::from_secs(60));
        cx.set_reduce_motion(false);
    });
    overlay::poll(&view, &program, cx);
    assert_eq!(start.top(), cx.debug_bounds("chat-composer").unwrap().top());
    cx.update(|_, cx| cx.set_reduce_motion(true));
    overlay::poll(&view, &program, cx);
    let bottom = cx.debug_bounds("chat-composer").unwrap().top();
    assert!(bottom > start.top());
    view.update(cx, |view, cx| {
        cx.set_reduce_motion(false);
        view.chats.pane_mut("w1:p1").unwrap().home_sent =
            Some(crate::motion::now() - crate::motion::ENTER);
    });
    overlay::poll(&view, &program, cx);
    assert_eq!(bottom, cx.debug_bounds("chat-composer").unwrap().top());
    assert!(cx.update(|window, cx| view.read(cx).chat_focused(window, cx)));
}
