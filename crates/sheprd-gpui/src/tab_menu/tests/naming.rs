//! Naming a tab from its rename page with an agent (`crate::naming`).

use crate::tab_menu::tests::*;
use crate::{naming::Error, window::MockPeer};

/// A window whose tab `w1:t1` has its rename page open, connected through a
/// peer that takes `tab.rename`.
fn renaming(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, MockPeer, &mut VisualTestContext) {
    let peer = MockPeer::advertising(&["tab.rename"]);
    let (view, cx) = cx.add_window_view(|window, cx| {
        crate::bind_keys(cx);
        let mut view = crate::sidebar::layout_tests::fixture_window(window, cx);
        peer.prepare(&mut view, cx);
        view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Local;
        view
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_tab_menu("w1:t1", None, Point::default(), window, cx);
            view.activate_tab_menu(Action::Rename, window, cx);
        });
    });
    (view, peer, cx)
}

fn field(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.tab_rename_text(cx).unwrap())
}

fn begin(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> u64 {
    view.update(cx, |view, cx| view.begin_naming_for_test(cx))
}

fn finish(
    view: &Entity<SheprdWindow>,
    request: u64,
    answer: Result<String, Error>,
    cx: &mut VisualTestContext,
) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.finish_naming_for_test(request, answer, window, cx)
        })
    });
}

#[gpui::test]
fn the_rename_page_only_offers_an_isolated_session(cx: &mut TestAppContext) {
    let (view, _peer, cx) = renaming(cx);
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::RenameTab));
        let naming = view.menu.naming.as_ref().unwrap();
        assert_eq!(naming.agent(), sheprd_chat_protocol::Agent::Claude);
        assert!(!naming.is_running());
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(cx.debug_bounds("naming-alone").is_some());
    assert!(cx.debug_bounds("naming-agent").is_none());
}

#[gpui::test]
fn the_latest_answer_renames_the_tab_at_once(cx: &mut TestAppContext) {
    let (view, _peer, cx) = renaming(cx);
    assert_eq!(field(&view, cx), "main");
    let old = begin(&view, cx);
    let current = begin(&view, cx);
    finish(&view, old, Ok("Old answer".into()), cx);
    assert!(view.read_with(cx, |view, _| {
        view.menu.naming.as_ref().unwrap().is_running()
    }));
    assert_eq!(
        field(&view, cx),
        "main",
        "a replaced request's answer is dropped"
    );
    finish(&view, current, Ok("Push relay".into()), cx);
    assert_eq!(field(&view, cx), "Push relay");
    // Submitted as Rename would be, without the person pressing it: the
    // fixture's surface takes no input yet, so the page stays open on the
    // name with the reason, as it would for a click on Rename.
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::RenameTab));
        let error = view.menu.tab.as_ref().unwrap().error.clone().unwrap();
        assert!(error.contains("not ready"), "{error}");
    });
}

#[gpui::test]
fn a_name_typed_while_the_agent_thinks_is_kept(cx: &mut TestAppContext) {
    let (view, _peer, cx) = renaming(cx);
    let request = begin(&view, cx);
    view.update(cx, |view, cx| view.fill_tab_rename("Mine", cx));
    finish(&view, request, Ok("Theirs".into()), cx);
    assert_eq!(field(&view, cx), "Mine");
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::RenameTab));
        assert!(view.menu.tab.as_ref().unwrap().pending.is_none());
        assert!(!view.menu.naming.as_ref().unwrap().is_running());
    });
}

#[gpui::test]
fn a_failure_is_told_and_leaves_the_field(cx: &mut TestAppContext) {
    let (view, _peer, cx) = renaming(cx);
    let request = begin(&view, cx);
    finish(
        &view,
        request,
        Err(Error::TimedOut {
            agent: "Claude".into(),
        }),
        cx,
    );
    view.read_with(cx, |view, _| {
        let error = view.menu.naming.as_ref().unwrap().error().unwrap();
        assert!(error.contains("did not answer in time"), "{error}");
    });
    assert_eq!(field(&view, cx), "main");
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(cx.debug_bounds("naming-error").is_some());
}

#[gpui::test]
fn closing_the_page_drops_the_request(cx: &mut TestAppContext) {
    let (view, _peer, cx) = renaming(cx);
    let request = begin(&view, cx);
    cx.update(|window, cx| view.update(cx, |view, cx| view.dismiss_menu(window, cx)));
    // Its answer, arriving late, changes nothing.
    finish(&view, request, Ok("Late".into()), cx);
    view.read_with(cx, |view, _| {
        assert!(view.menu.naming.is_none());
        assert!(view.menu.tab.is_none());
    });
}
