#![allow(clippy::unwrap_used)]
use super::*;

#[test]
fn pages_only_navigate_to_web_addresses() {
    for allowed in [
        "https://a.test/",
        "http://localhost:3000/x",
        "about:blank",
        "herdr-preview://localhost/index.html",
    ] {
        assert!(Navigation::Local.allows(allowed), "{allowed}");
    }
    for denied in [
        "file:///etc/passwd",
        "vscode://file/x",
        "mailto:a@b.test",
        "data:text/html,x",
        "herdr-preview://elsewhere/x",
    ] {
        assert!(!Navigation::Local.allows(denied), "{denied}");
    }
}

#[test]
fn a_chat_page_stays_on_its_local_page() {
    let chat = Navigation::for_tab(TabId::panel(1), false, true);
    let tab = Navigation::for_tab(TabId::test(1), false, true);
    let attachment = Navigation::for_tab(TabId::test(1), true, true);
    assert_eq!(chat, Navigation::Confined);
    assert_eq!(attachment, chat);
    assert_eq!(tab, Navigation::Local);
    for allowed in ["about:blank", "herdr-preview://localhost/index.html"] {
        assert!(chat.allows(allowed), "{allowed}");
    }
    for denied in [
        "https://a.test/?leak=1",
        "http://localhost:3000/x",
        "https://herdr-preview.localhost.evil.com/leak",
        "https://herdr-preview.localhost:8443/leak",
    ] {
        assert!(!chat.allows(denied), "{denied}");
        assert!(!attachment.allows(denied), "{denied}");
        assert!(tab.allows(denied), "{denied}");
    }
}

#[test]
fn page_reports_are_bounded() {
    let pages = Pages::default();
    for index in 0..EVENT_CAPACITY + 10 {
        report(
            &pages.outbox.sender,
            Event::Title(Source::Tab(TabId::test(0)), index.to_string()),
        );
    }
    assert_eq!(
        std::iter::from_fn(|| pages.next_event()).count(),
        EVENT_CAPACITY
    );
    assert!(pages.next_event().is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_capture_returns_false_when_not_embedded() {
    let _wayland = super::super::linux::set_embedded_for_test(false);
    let pages = Pages::default();
    let rect = super::super::annotate::Rect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 50.0,
    };
    assert!(!pages.capture(TabId::test(1), rect, 1));
}

#[cfg(windows)]
#[test]
fn a_page_closed_while_built_is_not_kept() {
    let mut pages = Pages::default();
    let (kept, closed, gone) = (TabId::test(1), TabId::test(2), TabId::test(3));
    for (number, id) in (1..).zip([kept, closed, gone]) {
        pages.building.insert(id, build(number));
    }
    assert!(pages.is_building(kept));
    // A tab being built is one the window has, so closing or dropping
    // it reaches the build.
    assert_eq!(pages.ids().count(), 3);
    pages.close(closed);
    pages.retain(|id| id != gone);
    assert!(!pages.is_building(closed) && !pages.is_building(gone));
    assert!(pages.finish_building(kept, 1).is_some());
    assert!(pages.finish_building(closed, 2).is_none());
    assert!(pages.finish_building(gone, 3).is_none());
    // A build finishes once.
    assert!(pages.finish_building(kept, 1).is_none());
    assert!(!pages.is_building(kept));
}

#[cfg(windows)]
#[test]
fn only_a_tabs_latest_build_is_kept() {
    let mut pages = Pages::default();
    let tab = TabId::test(1);
    // Closed while built, as a changed VS Code server closes its page,
    // then built again: the first build finishing first leaves the
    // second one building.
    pages.building.insert(tab, build(1));
    pages.close(tab);
    pages.building.insert(tab, build(2));
    assert!(pages.finish_building(tab, 1).is_none());
    assert!(pages.is_building(tab));
    assert!(pages.finish_building(tab, 2).is_some());
}

#[cfg(windows)]
#[test]
fn a_page_built_goes_where_it_was_last_sent() {
    let mut pages = Pages::default();
    let tab = TabId::test(1);
    pages.building.insert(tab, build(1));
    let web = |url: &str| Location::Web {
        url: WebUrl::try_from(url).unwrap(),
    };
    pages.load(tab, &web("https://a.test/"));
    pages.load(tab, &web("https://b.test/"));
    let built = pages.finish_building(tab, 1).map(|build| build.location);
    assert_eq!(built, Some(Some(web("https://b.test/"))));
}

#[test]
fn explicit_web_navigation_replaces_the_offline_view_even_during_build() {
    let mut pages = Pages::default();
    let tab = TabId::test(1);
    pages.offline.insert(tab);
    pages.building.insert(tab, build(1));
    let web = Location::Web {
        url: WebUrl::try_from("https://a.test/").unwrap(),
    };
    pages.load(tab, &web);
    assert!(!pages.offline.contains(&tab));
    assert!(!pages.is_building(tab));
}

fn build(number: u64) -> Build {
    Build {
        number,
        location: None,
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn popup_navigation_allows_web_and_refuses_preview_and_local_schemes() {
    let popup = Navigation::Web;
    for allowed in [
        "https://accounts.example/oauth",
        "http://localhost:3000/callback?code=1",
        "about:blank",
        "about:srcdoc",
    ] {
        assert!(popup.allows(allowed), "{allowed}");
    }
    for denied in [
        "herdr-preview://localhost/index.html",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/html,hi",
        "vscode://file/x",
        "mailto:a@b.test",
    ] {
        assert!(!popup.allows(denied), "{denied}");
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn popup_reports_wait_for_their_tab() {
    let mut pages = Pages::default();
    let (popup, tab) = (Source::Popup(7), TabId::test(3));
    let title = |text: &str| Event::Title(popup, text.to_owned());
    // A popup no tab adopted reports to no one.
    report(&pages.outbox.sender, title("before"));
    assert!(pages.next_event().is_none());
    pages.adopted.insert(7, tab);
    report(&pages.outbox.sender, title("after"));
    report(
        &pages.outbox.sender,
        Event::Posted(
            popup,
            r#"{"kind":"cancel"}"#.into(),
            super::super::PostedFrom::Elsewhere,
        ),
    );
    pages
        .outbox
        .closed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(7);
    assert!(
        matches!(pages.next_event(), Some(Event::Title(id, text)) if id == tab && text == "after")
    );
    assert!(matches!(
        pages.next_event(),
        Some(Event::Posted(id, body, super::super::PostedFrom::Elsewhere))
            if id == tab && body == r#"{"kind":"cancel"}"#
    ));
    assert!(matches!(pages.next_event(), Some(Event::Closed(id)) if id == tab));
    // Its tab closing forgets it.
    pages.close(tab);
    report(&pages.outbox.sender, title("gone"));
    assert!(pages.next_event().is_none());
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn popup_closes_survive_a_full_queue() {
    let mut pages = Pages::default();
    let tab = TabId::test(4);
    pages.adopted.insert(5, tab);
    for index in 0..EVENT_CAPACITY + 10 {
        report(
            &pages.outbox.sender,
            Event::Title(Source::Popup(5), index.to_string()),
        );
    }
    // A close no tab adopted is forgotten rather than kept.
    pages
        .outbox
        .closed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .extend([5, 6]);
    let events: Vec<Event> = std::iter::from_fn(|| pages.next_event()).collect();
    assert_eq!(events.len(), EVENT_CAPACITY + 1);
    assert!(matches!(events.last(), Some(Event::Closed(id)) if *id == tab));
    assert!(
        pages
            .outbox
            .closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    );
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn tab_reports_skip_unadopted_popups_in_order() {
    let pages = Pages::default();
    let tab = TabId::test(1);
    report(
        &pages.outbox.sender,
        Event::Title(Source::Popup(9), "lost".into()),
    );
    report(
        &pages.outbox.sender,
        Event::Loaded(Source::Tab(tab), "https://a.test/".into()),
    );
    assert!(matches!(pages.next_event(), Some(Event::Loaded(id, _)) if id == tab));
    assert!(pages.next_event().is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_outbox_parent_xid_clears_when_pages_drops() {
    let pages = Pages::default();
    let outbox = pages.outbox.clone();
    assert!(outbox.parent_x11().is_none());

    pages.outbox.set_parent_xid(0x0040_0007);
    assert_eq!(outbox.parent_x11().and_then(|p| p.xid()), Some(0x0040_0007));

    drop(pages);
    assert!(outbox.parent_x11().is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_close_and_drop_disarm_popup_close_guards() {
    let mut pages = Pages::default();
    let tab = TabId::test(11);
    let closed = pages.outbox.closed.clone();
    let (guard, trigger) = super::super::popup::CloseGuard::arm(move || {
        closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(42);
    });
    pages.adopted.insert(42, tab);
    pages.close_guards.insert(tab, guard);

    pages.close(tab);
    trigger();
    assert!(pages.next_event().is_none());
    assert!(
        pages
            .outbox
            .closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    );

    // Dropping Pages disarms every remaining adopted popup's guard too.
    let closed = pages.outbox.closed.clone();
    let (guard2, trigger2) = super::super::popup::CloseGuard::arm(move || {
        closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(43);
    });
    let outbox_closed = pages.outbox.closed.clone();
    pages.adopted.insert(43, TabId::test(12));
    pages.close_guards.insert(TabId::test(12), guard2);
    drop(pages);
    trigger2();
    assert!(
        outbox_closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    );
}
