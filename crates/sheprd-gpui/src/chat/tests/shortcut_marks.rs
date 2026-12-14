//! The mark before each text shortcut: a pin for a pinned one, a speech
//! bubble for the rest, in the popover and after a slash.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::{chat::view::shortcut_mark, text_shortcuts::Store};
use gpui::{
    Element, IntoElement, TestAppContext,
    accesskit::{Node, Role},
    px,
};
use sheprd_client::ConnectTarget;
use sheprd_remote_control::control::shortcuts::{TextShortcut, TextShortcuts};

fn shortcut(id: &str, title: &str, pinned: bool) -> TextShortcut {
    TextShortcut {
        id: id.into(),
        title: title.into(),
        text: "Review everything that changed, and list each risk in order. ".repeat(6),
        uses: 0,
        pinned,
    }
}

/// One pinned, with a title too long for its row, then one not.
fn hold(cx: &mut TestAppContext) {
    let long = "A title far too long for its row ".repeat(6);
    let list = [shortcut("a", &long, true), shortcut("b", "", false)];
    cx.update(|cx| Store::hold(cx, TextShortcuts::new(list, 10)));
}

/// Row `index` of `row`s starts with `kind`'s mark, whole, and not `other`'s.
fn assert_mark(
    cx: &mut gpui::VisualTestContext,
    row: &'static str,
    mark: &'static str,
    other: &'static str,
) {
    let row = cx.debug_bounds(row).unwrap();
    let shown = cx.debug_bounds(mark).unwrap_or_else(|| panic!("{mark}"));
    assert!(cx.debug_bounds(other).is_none(), "{other}");
    assert_eq!(shown.size.width, px(12.), "a long label leaves it whole");
    assert!(shown.left() >= row.left());
    assert!(shown.right() < row.left() + px(24.), "before the label");
    assert!(shown.top() >= row.top() && shown.bottom() <= row.bottom());
}

#[gpui::test]
fn the_popover_marks_pinned_shortcuts_with_a_pin(cx: &mut TestAppContext) {
    hold(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, "Ready.")]),
        cx,
    );
    let button = cx.debug_bounds("chat-attach").unwrap();
    cx.simulate_click(button.center(), Default::default());
    poll(&view, &program, cx);
    assert_mark(
        cx,
        "chat-shortcut-0",
        "chat-shortcut-pin-0",
        "chat-shortcut-bubble-0",
    );
    assert_mark(
        cx,
        "chat-shortcut-1",
        "chat-shortcut-bubble-1",
        "chat-shortcut-pin-1",
    );
}

#[gpui::test]
fn the_slash_list_marks_pinned_shortcuts_with_a_pin(cx: &mut TestAppContext) {
    hold(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, "Ready.")]),
        cx,
    );
    cx.simulate_input("/");
    poll(&view, &program, cx);
    assert_mark(
        cx,
        "chat-shortcut-completion-0",
        "chat-shortcut-completion-pin-0",
        "chat-shortcut-completion-bubble-0",
    );
    assert_mark(
        cx,
        "chat-shortcut-completion-1",
        "chat-shortcut-completion-bubble-1",
        "chat-shortcut-completion-pin-1",
    );
}

#[test]
fn only_the_pin_is_named_for_screen_readers() {
    let mark = |pinned| shortcut_mark("row", 0, pinned, &Default::default()).into_element();
    let pin = mark(true);
    let mut node = Node::new(pin.a11y_role().unwrap());
    pin.write_a11y_info(&mut node);
    assert_eq!(node.role(), Role::Image);
    assert_eq!(node.label(), Some("Pinned"));
    assert!(mark(false).a11y_role().is_none());
}
