//! Signing a chat's agent in from the chat: the card offers the agent's
//! ways to sign in, a click starts one, and a code the login asks for goes
//! to the sign-in, never to the agent.

use super::*;
use crate::SheprdWindow;
use gpui::{Entity, EntityInputHandler, Modifiers, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::{AuthMethodKind, AuthOption, AuthPrompt, AuthState, Command};
use sheprd_client::ConnectTarget;

fn needs(state: AuthState) -> ServerMessage {
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = snapshot(cursor(1, 0), Vec::new())
    else {
        unreachable!();
    };
    transcript.auth = Some(AuthPrompt {
        agent: "codex".into(),
        agent_name: "Codex".into(),
        methods: vec![
            AuthOption {
                id: "api_key".into(),
                name: "Use OpenAI API Key".into(),
                description: None,
                kind: AuthMethodKind::ApiKey,
            },
            AuthOption {
                id: "device_auth".into(),
                name: "Sign in with ChatGPT (Device Code)".into(),
                description: Some("Shows a short code.".into()),
                kind: AuthMethodKind::DeviceCode,
            },
        ],
        state,
    });
    ServerMessage::Snapshot { cursor, transcript }
}

#[gpui::test]
fn a_click_on_the_card_starts_signing_in(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let required = needs(AuthState::Required {
        message: "Codex needs you to sign in".into(),
    });
    let mut stream = overlay::attach_with(&view, &program, required, cx);
    wait_until(|| {
        cx.run_until_parked();
        overlay::poll(&view, &program, cx);
        cx.debug_bounds("chat-sign-in").is_some()
    });
    let method = cx.debug_bounds("chat-sign-in-method-1").unwrap();
    cx.simulate_click(method.center(), Modifiers::default());
    let Some(ClientMessage::Command { command, .. }) = read(&mut stream) else {
        panic!("a command");
    };
    assert_eq!(
        command,
        Command::StartAuth {
            method_id: "device_auth".into(),
        }
    );
    view.read_with(cx, |view, _| {
        let pane = view.chats.panes().next().unwrap();
        let started = pane.sign_in.started().unwrap();
        assert_eq!(started.method(), "device_auth");
    });
}

#[gpui::test]
fn a_code_the_sign_in_asks_for_goes_to_it_not_the_agent(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let asking = needs(AuthState::InProgress {
        method_id: "api_key".into(),
        url: None,
        user_code: None,
        instructions: "Paste your API key".into(),
        expects_code: true,
        code_label: Some("API key".into()),
    });
    let mut stream = overlay::attach_with(&view, &program, asking, cx);
    wait_until(|| {
        cx.run_until_parked();
        overlay::poll(&view, &program, cx);
        cx.debug_bounds("chat-sign-in").is_some()
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let pane = view.chats.panes().next().unwrap();
            let pane_id = pane.target.pane_id.clone();
            let input = pane.composer.clone().unwrap();
            input.update(cx, |input, cx| {
                input.replace_text_in_range(None, " sk-test \n", window, cx);
            });
            view.send_chat_composer(&pane_id, cx);
        });
    });
    let Some(ClientMessage::Command { command, .. }) = read(&mut stream) else {
        panic!("a command");
    };
    assert_eq!(
        command,
        Command::SubmitAuthCode {
            value: "sk-test".into(),
        }
    );
    view.update(cx, |view, cx| {
        let pane = view.chats.panes_mut().next().unwrap();
        assert_eq!(pane.composer.as_ref().unwrap().read(cx).text(), "");
        let transcript = pane.session.transcript().clone();
        assert_eq!(
            pane.history.older(&transcript),
            None,
            "the key stays out of history"
        );
    });
}

#[gpui::test]
fn a_key_left_when_the_sign_in_stops_asking_is_cleared(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let asking = needs(AuthState::InProgress {
        method_id: "api_key".into(),
        url: None,
        user_code: None,
        instructions: "Paste your API key".into(),
        expects_code: true,
        code_label: Some("API key".into()),
    });
    let mut stream = overlay::attach_with(&view, &program, asking, cx);
    wait_until(|| {
        cx.run_until_parked();
        overlay::poll(&view, &program, cx);
        cx.debug_bounds("chat-sign-in").is_some()
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let input = view.chats.panes().next().unwrap().composer.clone().unwrap();
            input.update(cx, |input, cx| {
                input.replace_text_in_range(None, "sk-test", window, cx);
            });
        });
    });
    // The sign-in times out on the chat's computer.
    let ServerMessage::Snapshot { transcript, .. } = needs(AuthState::Failed {
        message: "timed out".into(),
    }) else {
        unreachable!();
    };
    let auth = transcript.auth;
    send(&mut stream, &change(Change::Auth { auth }, cursor(1, 1)));
    wait_until(|| {
        cx.run_until_parked();
        overlay::poll(&view, &program, cx);
        view.read_with(cx, |view, cx| {
            let pane = view.chats.panes().next().unwrap();
            pane.composer.as_ref().unwrap().read(cx).text().is_empty()
        })
    });
    view.read_with(cx, |view, _| {
        let pane = view.chats.panes().next().unwrap();
        assert!(
            pane.error.is_some(),
            "the person is told why the box emptied"
        );
    });
}

fn auth_of(message: ServerMessage) -> Option<AuthPrompt> {
    let ServerMessage::Snapshot { transcript, .. } = message else {
        unreachable!();
    };
    transcript.auth
}

fn composer_text(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| {
        let pane = view.chats.panes().next().unwrap();
        pane.composer.as_ref().unwrap().read(cx).text().to_owned()
    })
}

fn type_in(view: &Entity<SheprdWindow>, text: &str, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let input = view.chats.panes().next().unwrap().composer.clone().unwrap();
            input.update(cx, |input, cx| {
                input.replace_text_in_range(None, text, window, cx);
            });
        });
    });
}

#[gpui::test]
fn an_unsent_message_waits_aside_while_the_sign_in_asks(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let required = || {
        needs(AuthState::Required {
            message: "Codex needs you to sign in".into(),
        })
    };
    let mut stream = overlay::attach_with(&view, &program, required(), cx);
    wait_until(|| {
        cx.run_until_parked();
        overlay::poll(&view, &program, cx);
        cx.debug_bounds("chat-sign-in").is_some()
    });
    type_in(&view, "half a message", cx);
    // The person picks the API key: the box empties for the key.
    let asking = auth_of(needs(AuthState::InProgress {
        method_id: "api_key".into(),
        url: None,
        user_code: None,
        instructions: "Paste your API key".into(),
        expects_code: true,
        code_label: Some("API key".into()),
    }));
    send(
        &mut stream,
        &change(Change::Auth { auth: asking }, cursor(1, 1)),
    );
    wait_until(|| {
        cx.run_until_parked();
        overlay::poll(&view, &program, cx);
        composer_text(&view, cx).is_empty()
    });
    // They cancel before pasting: the message comes back, untouched.
    let cancelled = auth_of(required());
    send(
        &mut stream,
        &change(Change::Auth { auth: cancelled }, cursor(1, 2)),
    );
    wait_until(|| {
        cx.run_until_parked();
        overlay::poll(&view, &program, cx);
        composer_text(&view, cx) == "half a message"
    });
    view.read_with(cx, |view, _| {
        let pane = view.chats.panes().next().unwrap();
        assert!(pane.error.is_none(), "nothing was cleared");
    });
}
