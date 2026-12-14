//! Chats in herdr-core panes, attached in a headless window: a mirror tab
//! shows none, a click moves the pane in use without a Herdr connection,
//! and the CLI's default pane is the herdr-core chat holding the keyboard.

use super::{overlay::open, *};
use crate::{
    SheprdWindow, browser::TabId, chat::core_pane::key, core_terminals::panes::Panes,
    sidebar::layout_tests::full_draw,
};
use gpui::{Entity, TestAppContext, VisualTestContext};
use sheprd_backend::{RunState, TerminalId, TerminalInfo};
use sheprd_client::{ConnectTarget, protocol::AgentStatus};
use std::collections::BTreeMap;

mod home;
mod pane_menu;
mod pane_name;
mod remote;

fn id(name: &str) -> TerminalId {
    TerminalId::new(name).unwrap()
}

fn info(name: &str, endpoint: Option<&str>) -> TerminalInfo {
    TerminalInfo {
        agent: AgentStatus::Unknown,
        cwd: None,
        foreground: endpoint.map(|_| sheprd_backend::Process {
            name: "sheprd-acp".into(),
            pid: 42,
            argv: vec!["sheprd-acp".into()],
        }),
        id: id(name),
        labels: endpoint
            .map(|endpoint| {
                BTreeMap::from([(sheprd_chat_protocol::TOKEN.to_owned(), endpoint.to_owned())])
            })
            .unwrap_or_default(),
        name: None,
        reporter: None,
        state: RunState::Running,
        title: None,
    }
}

const DRIVEN: u64 = 1;
const MIRROR: u64 = 2;

/// A window whose only chat runs in herdr-core terminal t1, split beside a
/// shell in t2 that is in use, with a mirror tab of t1; the chat attached to
/// `program`.
fn attached(
    cx: &mut TestAppContext,
) -> (Entity<SheprdWindow>, Peer, Program, &mut VisualTestContext) {
    attached_on(cx, ConnectTarget::Local)
}

fn attached_on(
    cx: &mut TestAppContext,
    target: ConnectTarget,
) -> (Entity<SheprdWindow>, Peer, Program, &mut VisualTestContext) {
    let (view, _peer, cx) = open(cx, target.clone());
    let program = Program::new();
    let endpoint = "fedcba9876543210fedcba9876543210";
    view.update(cx, |view, _| {
        // The fixture's Herdr pane runs no chat here.
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.agents[0].tokens.clear();
        let mut panes = Panes::single(id("t1"));
        panes
            .split(&id("t1"), crate::core_terminals::panes::Axis::Row, id("t2"))
            .unwrap();
        view.core_terminals.show_for_test(
            TabId::test(DRIVEN),
            panes,
            false,
            vec![info("t1", Some(endpoint)), info("t2", None)],
        );
        view.core_terminals
            .set_active(TabId::test(DRIVEN), id("t2"));
        view.core_terminals.show_for_test(
            TabId::test(MIRROR),
            Panes::single(id("t1")),
            true,
            Vec::new(),
        );
        if target.is_remote() {
            // This fixture has no Herdr 1 or live core transport. Discovery
            // uses the seeded core metadata; no installed-agent probe runs.
            view.live.status = crate::state::ConnectionStatus::Disconnected;
            let scope = crate::browser::scope(&view.endpoints[view.selected_endpoint]);
            for tab in [DRIVEN, MIRROR] {
                view.core_terminals.rehost_for_test(
                    TabId::test(tab),
                    scope.clone(),
                    target.clone(),
                );
            }
        }
    });
    let path = program.path.clone();
    let poll = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.poll_chats_with(
                    &mut |_, since, resend| {
                        crate::chat::link::Link::start(path.clone(), since, resend)
                    },
                    window,
                    cx,
                );
            });
            full_draw(window, cx).clear(cx);
        });
    };
    poll(cx);
    let (mut stream, _) = program.accept();
    send(&mut stream, &welcome());
    send(
        &mut stream,
        &snapshot(cursor(1, 0), vec![agent(1, "Ready.")]),
    );
    wait_until(|| {
        poll(cx);
        view.read_with(cx, |view, _| {
            view.chats
                .pane(&view.core_chat_key(TabId::test(DRIVEN), &id("t1")))
                .is_some_and(|chat| chat.available() && chat.composer.is_some())
        })
    });
    (view, stream, program, cx)
}

#[gpui::test]
fn only_the_tab_that_drives_the_terminal_gives_its_chat_the_keyboard(cx: &mut TestAppContext) {
    let (view, _stream, _program, cx) = attached(cx);
    cx.update(|window, cx| {
        let view = view.read(cx);
        assert_eq!(
            view.chats
                .pane(&key(&id("t1")))
                .map(|chat| &chat.target.surface),
            Some(&Surface::Core(id("t1")))
        );
        assert!(
            view.core_chat_focus(TabId::test(DRIVEN), &id("t1"), window, cx)
                .is_some()
        );
        // A mirror only watches: no composer, no permission buttons.
        assert!(
            view.core_chat_focus(TabId::test(MIRROR), &id("t1"), window, cx)
                .is_none()
        );
        assert!(view.core_terminals.drives(TabId::test(DRIVEN)));
        assert!(!view.core_terminals.drives(TabId::test(MIRROR)));
    });
}

#[gpui::test]
fn a_click_on_a_core_chat_moves_the_pane_in_use_without_herdr(cx: &mut TestAppContext) {
    let (view, _stream, _program, cx) = attached(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            // No Herdr frame is ready for input.
            view.live.surface = None;
            assert!(!view.input_ready());
            assert_eq!(
                view.core_terminals.chat_split_at(TabId::test(DRIVEN)),
                Some(id("t2"))
            );
            // What a click on the chat runs.
            view.focus_chat(&key(&id("t1")), window, cx);
            assert_eq!(
                view.core_terminals.chat_split_at(TabId::test(DRIVEN)),
                Some(id("t1"))
            );
        });
    });
}

#[gpui::test]
fn the_default_pane_is_the_core_chat_holding_the_keyboard(cx: &mut TestAppContext) {
    let (view, _stream, _program, cx) = attached(cx);
    cx.update(|window, cx| {
        assert_eq!(view.read(cx).focused_core_chat_key(window, cx), None);
        let focus = view
            .read(cx)
            .core_chat_focus(TabId::test(DRIVEN), &id("t1"), window, cx)
            .unwrap();
        window.focus(&focus, cx);
        assert_eq!(
            view.read(cx).focused_core_chat_key(window, cx).as_deref(),
            Some("core:t1")
        );
    });
}

#[gpui::test]
fn a_core_chat_hides_the_terminal_cells_beneath_it(cx: &mut TestAppContext) {
    let (view, _stream, _program, cx) = attached(cx);
    let pane = cx.update(|_, cx| crate::core_terminals::tests::scripted_view("t1", cx));
    // What the pane draws: its chat over its terminal view.
    let covered = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                drop(view.core_pane_body(TabId::test(DRIVEN), &id("t1"), &pane, cx));
            });
            pane.read(cx).covered()
        })
    };
    // The chat paints its own ground. The terminal's cells under it would
    // cover a page in the chat on macOS and stay put while it scrolls.
    assert!(covered(cx));
    // Turned back to its terminal, the pane paints its cells again.
    view.update(cx, |view, _| {
        assert!(view.chats.set_raw(&key(&id("t1")), true))
    });
    assert!(!covered(cx));
}

#[gpui::test]
fn a_completed_html_fence_is_presented_beside_the_core_chat_rail(cx: &mut TestAppContext) {
    use crate::{
        chat::page::{ChatPage, PAGE_HEIGHT, PageKey},
        config::HtmlRender,
        core_terminals::tests::commands::window_with_split,
    };
    use gpui::{px, size};

    let (view, cx, tab) = window_with_split(cx, &["t1"]);
    cx.simulate_resize(size(px(1280.), px(860.)));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.features.acp_chats = true;
            view.config.chat.render_html = HtmlRender::Default;
            view.live.surface = None;
            view.core_terminals.show_for_test(
                tab,
                Panes::single(id("t1")),
                false,
                vec![info("t1", Some("fedcba9876543210fedcba9876543210"))],
            );
            view.show_core_pane(tab, &id("t1"), window, cx);
        });
    });
    let program = Program::new();
    let message = agent(
        1,
        "```html\n<!doctype html><html><body>Ready</body></html>\n```",
    );
    let _stream = overlay::attach_with(&view, &program, snapshot(cursor(1, 0), vec![message]), cx);
    assert!(cx.debug_bounds("chat-show-page").is_some());

    // A headless window has no WebKit. Supply the panel that opening the fence creates.
    let panel = TabId::panel(1);
    view.update(cx, |view, _| {
        let chat = view.chats.pane_mut("core:t1").unwrap();
        chat.rail = true;
        chat.rail_state.pinned_open = true;
        let key = PageKey {
            entry: EntryId(1),
            part: 0,
        };
        chat.pages.push(ChatPage::new(key, panel));
        chat.remeasure(key.entry);
    });
    overlay::poll(&view, &program, cx);
    overlay::poll(&view, &program, cx);
    let card = cx.debug_bounds("chat-page").unwrap();
    assert!(card.right() < cx.debug_bounds("chat-rail").unwrap().left());
    assert!(cx.debug_bounds("chat-hide-page").is_some());
    assert!(card.size.height > px(PAGE_HEIGHT));

    // PageElement records the body at prepaint, then the next frame presents it.
    let mut body = card;
    body.origin.y = card.bottom() - px(PAGE_HEIGHT);
    body.size.height = px(PAGE_HEIGHT);
    view.read_with(cx, |view, cx| {
        view.browser.drawn_pages().borrow_mut().insert(panel, body);
        assert!(view.presentable_pages(cx).contains(&panel));
    });
}
