//! Automations under +, the popover, and the strip that
//! follows a run the chat started. Nothing here starts a run: clicking Run
//! would ask this machine's `herdr-automate`, so the strip is drawn from a
//! run read to its end.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::automations::{ChatRun, ChatScope, Machine, Read, Wanted, chat_fixtures};
use crate::{SheprdWindow, teleport::Host};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use sheprd_client::ConnectTarget;
use std::sync::Arc;

fn snapshot() -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Ready.")];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

/// This machine, as read with one chat automation on it.
fn offer(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    view.update(cx, |view, _| {
        let Ok(host) = Host::new(&ConnectTarget::Local) else {
            panic!("this machine's host");
        };
        view.automations.install_for_test(
            Wanted {
                machine: Machine::Local,
                label: "This Mac".into(),
                endpoint: None,
                host,
            },
            Read::Ready(Arc::new(chat_fixtures::status())),
        );
    });
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
}

fn pane_id(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> String {
    view.update(cx, |view, _| {
        view.chats
            .panes()
            .next()
            .map(|pane| pane.target.pane_id.clone())
            .unwrap_or_default()
    })
}

#[gpui::test]
fn plus_shows_automations_only_when_the_host_offers_an_automation(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, snapshot(), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-automations").is_none());
    offer(&view, cx);
    poll(&view, &program, cx);
    let files = cx.debug_bounds("chat-attach-files").unwrap();
    let automations = cx.debug_bounds("chat-automations").unwrap();
    assert!(files.right() <= automations.left());
}

#[gpui::test]
fn the_popover_lists_the_automation_with_a_scope_switch(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, snapshot(), cx);
    offer(&view, cx);
    poll(&view, &program, cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    click(cx, "chat-automations");
    poll(&view, &program, cx);
    let popover = cx.debug_bounds("chat-automations-popover").unwrap();
    let composer = cx.debug_bounds("chat-composer").unwrap();
    assert!(popover.bottom() <= composer.top());
    let row = cx.debug_bounds("chat-automation-0").unwrap();
    let run = cx.debug_bounds("chat-automation-run-0").unwrap();
    assert!(row.contains(&run.center()));
    assert!(cx.debug_bounds("chat-automation-1").is_none());
    assert!(cx.debug_bounds("chat-automations-open").is_some());
    let pane = pane_id(&view, cx);
    let scope = |view: &Entity<SheprdWindow>, cx: &mut VisualTestContext| {
        view.update(cx, |view, _| view.automations.chats.scope(&pane))
    };
    assert_eq!(scope(&view, cx), ChatScope::Pane);
    click(cx, "chat-automations-scope-all");
    poll(&view, &program, cx);
    assert_eq!(scope(&view, cx), ChatScope::All);
    // The switch keeps the popover open.
    assert!(cx.debug_bounds("chat-automations-popover").is_some());
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-automations-popover").is_none());
}

#[gpui::test]
fn the_strip_follows_the_chat_s_run_until_dismissed(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, snapshot(), cx);
    offer(&view, cx);
    let pane = pane_id(&view, cx);
    view.update(cx, |view, _| {
        view.automations.chats.runs.insert(
            pane.clone(),
            ChatRun::read_for_test(Machine::Local, "pr-gate", chat_fixtures::prompted()),
        );
    });
    poll(&view, &program, cx);
    let strip = cx.debug_bounds("chat-automation-strip").unwrap();
    let composer = cx.debug_bounds("chat-composer").unwrap();
    assert!(strip.bottom() <= composer.top());
    for check in [
        "chat-automation-check-0",
        "chat-automation-check-1",
        "chat-automation-check-2",
    ] {
        assert!(strip.contains(&cx.debug_bounds(check).unwrap().center()));
    }
    assert!(cx.debug_bounds("chat-automation-check-3").is_none());
    // A finished run offers Dismiss rather than Stop.
    assert!(cx.debug_bounds("chat-automation-stop").is_none());
    click(cx, "chat-automation-dismiss");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-automation-strip").is_none());
}
