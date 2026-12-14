use crate::chat::tests::visual::scheduling::*;
use crate::{
    browser::{GroupId, Location, TabId},
    chat::page::{ChatPage, PageKey},
    core_terminals::panes::Panes,
};
use sheprd_backend::TerminalId;

fn show_core_tabs(
    view: &Entity<SheprdWindow>,
    cx: &mut VisualTestContext,
) -> (GroupId, TabId, TabId) {
    view.update(cx, |view, cx| {
        let mut targets = targets();
        let first = TerminalId::new("t1").unwrap();
        let second = TerminalId::new("t2").unwrap();
        let mut panes = Panes::single(first.clone());
        panes
            .split(
                &first,
                crate::core_terminals::panes::Axis::Row,
                second.clone(),
            )
            .unwrap();
        for (target, terminal) in targets.iter_mut().zip([first, second]) {
            target.pane_id = core_pane::key(&terminal);
            target.surface = Surface::Core(terminal);
        }
        install(view, targets);
        let (scope, workspace) = view.browser_key().unwrap();
        let mut add = |observe| {
            let location = Location::core_terminal(panes.clone(), observe);
            let tab = Store::update(cx, |store| {
                store.open(scope.clone(), &workspace, Some(location), None)
            })
            .unwrap();
            view.core_terminals
                .show_for_test(tab, panes.clone(), observe, Vec::new());
            tab
        };
        let driven = add(false);
        let mirror = add(true);
        let layout = view.ensure_layout().unwrap();
        let group = layout.active();
        layout.choose(group, Pick::Page(driven));
        view.live.surface = None;
        (group, driven, mirror)
    })
}

#[gpui::test]
fn inline_html_follows_the_visible_core_chat_without_a_herdr_surface(cx: &mut TestAppContext) {
    use gpui::{Bounds, point, px, size};

    let (view, _peer, cx) = open(cx);
    let (group, driven, mirror) = show_core_tabs(&view, cx);
    view.update(cx, |view, cx| {
        let id = TabId::panel(1);
        let key = PageKey {
            entry: EntryId(1),
            part: 0,
        };
        let page = ChatPage::new(key, id);
        let bounds = Bounds::new(point(px(10.), px(20.)), size(px(600.), px(page.height)));
        view.chats.pane_mut("core:t1").unwrap().pages.push(page);
        let drawn = view.browser.drawn_pages();
        assert!(!view.presentable_pages(cx).contains(&id));
        drawn.borrow_mut().insert(id, bounds);
        assert!(view.presentable_pages(cx).contains(&id));
        assert_eq!(view.chats.presented.borrow().as_slice(), &[id]);

        let menu = crate::chat::chats::Menu::Resume;
        view.chats.pane_mut("core:t2").unwrap().menu = Some(menu.clone());
        assert!(!view.chat_menu_covers_page(id));
        view.chats.pane_mut("core:t1").unwrap().menu = Some(menu);
        assert!(view.chat_menu_covers_page(id));
        view.chats.pane_mut("core:t1").unwrap().menu = None;
        assert!(!view.chat_menu_covers_page(id));

        // Keep the last frame's rectangle through a switch to a mirror or raw terminal.
        view.ensure_layout()
            .unwrap()
            .choose(group, Pick::Page(mirror));
        assert!(!view.presentable_pages(cx).contains(&id));
        view.ensure_layout()
            .unwrap()
            .choose(group, Pick::Page(driven));
        view.chats.set_raw("core:t1", true);
        assert!(!view.presentable_pages(cx).contains(&id));
        view.chats.set_raw("core:t1", false);
        assert!(view.presentable_pages(cx).contains(&id));

        drawn.borrow_mut().clear();
        assert!(!view.presentable_pages(cx).contains(&id));
        assert!(view.chats.presented.borrow().is_empty());
    });
}

#[gpui::test]
fn core_panes_share_the_budget_without_a_herdr_surface_and_skip_hidden_tabs(
    cx: &mut TestAppContext,
) {
    let (view, _peer, cx) = open(cx);
    let previous = take(&view, cx);
    assert_eq!(previous.len(), visual::MAX_RUNNING);
    let (group, driven, mirror) = show_core_tabs(&view, cx);
    // Old jobs still occupy the shared slots even after their panes disappear.
    assert!(take(&view, cx).is_empty());
    for job in previous {
        finish(&view, job, cx);
    }
    let jobs = take(&view, cx);
    assert_eq!(jobs.len(), visual::MAX_RUNNING);
    assert_ne!(jobs[0].pane_id, jobs[1].pane_id);
    assert!(
        jobs.iter()
            .all(|claimed| claimed.pane_id.starts_with("core:"))
    );
    assert!(take(&view, cx).is_empty());
    view.update(cx, |view, _| {
        view.ensure_layout()
            .unwrap()
            .choose(group, Pick::Page(mirror));
    });
    for job in jobs {
        finish(&view, job, cx);
    }
    assert!(
        take(&view, cx).is_empty(),
        "the mirror cannot admit chat work"
    );
    view.update(cx, |view, _| {
        view.ensure_layout()
            .unwrap()
            .choose(group, Pick::Page(driven));
        for pane in ["core:t1", "core:t2"] {
            view.chats.set_raw(pane, true);
        }
    });
    assert!(take(&view, cx).is_empty(), "raw panes show no rich view");
    view.update(cx, |view, _| {
        view.chats.set_raw("core:t2", false);
    });
    let jobs = take(&view, cx);
    assert!(!jobs.is_empty());
    assert!(jobs.iter().all(|claimed| claimed.pane_id == "core:t2"));
    for job in jobs {
        finish(&view, job, cx);
    }
}
