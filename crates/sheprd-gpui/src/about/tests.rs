#![allow(clippy::unwrap_used)]
use super::*;
use core::prelude::v1::test;

mod en_xa;

/// The visible copyright must not drift from the repository's NOTICE.
#[test]
fn copyright_tracks_the_repository_notice() {
    let notice = include_str!("../../../../NOTICE");
    let holder = notice
        .lines()
        .find_map(|line| line.strip_prefix("Copyright "))
        .unwrap();
    let copyright = format!("{COPYRIGHT_YEAR} {AUTHOR} {LICENSE}");
    assert!(copyright.contains(holder), "{copyright} lacks {holder}");
    assert!(notice.contains("Apache License, Version 2.0"));
    assert!(LICENSE.contains("Apache-2.0"));
}

/// Classic macOS puts About first in the application menu, above a separator.
#[test]
fn about_leads_the_application_menu() {
    let menus = crate::menus(&crate::config::Config::default());
    let application = menus.first().unwrap();
    assert_eq!(application.name.as_ref(), "Sheprd");
    let MenuItem::Action { name, action, .. } = application.items.first().unwrap() else {
        panic!("the application menu must start with an action");
    };
    assert_eq!(name.as_ref(), "About Sheprd");
    assert!(action.partial_eq(&crate::RunCommand {
        command: crate::controls::Command::About,
    }));
    assert!(matches!(application.items[1], MenuItem::Separator));
    assert!(matches!(
        application.items.last().unwrap(),
        MenuItem::Action { name, .. } if name.as_ref() == "Quit Sheprd"
    ));
}

#[gpui::test]
fn about_box_shows_build_identity_and_opens_links(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    for width in [800., 360.] {
        cx.update(|window, cx| view.update(cx, |view, cx| view.open_about(window, cx)));
        cx.simulate_resize(size(px(width), px(600.)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let about = cx.debug_bounds("about").unwrap();
        let icon = cx.debug_bounds("about-icon").unwrap();
        let name = cx.debug_bounds("about-name").unwrap();
        let version = cx.debug_bounds("about-version").unwrap();
        let homepage = cx.debug_bounds("about-homepage").unwrap();
        let repository = cx.debug_bounds("about-repository").unwrap();
        let releases = cx.debug_bounds("about-releases").unwrap();
        let copyright = cx.debug_bounds("about-copyright").unwrap();
        let close = cx.debug_bounds("about-close").unwrap();
        assert_eq!(icon.size, size(px(72.), px(72.)));
        let rows = [
            icon, name, version, homepage, repository, releases, copyright, close,
        ];
        for row in rows {
            assert!(row.top() >= about.top() && row.bottom() <= about.bottom());
            assert!(row.left() >= about.left() && row.right() <= about.right());
        }
        // Header, then the tiles in order, then the footer.
        for (above, below) in [
            (icon, name),
            (name, version),
            (version, homepage),
            (homepage, repository),
            (repository, releases),
            (releases, copyright),
        ] {
            assert!(above.bottom() <= below.top());
        }
        // The tiles share one width; the footer holds the credit and OK.
        assert_eq!(homepage.size.width, repository.size.width);
        assert_eq!(homepage.size.width, releases.size.width);
        assert!(copyright.right() <= close.left());
        assert!(about.right() <= px(width));
        assert_eq!(
            cx.debug_bounds("about-build").is_some(),
            env!("HERDR_BUILD_WORKTREE") == "1"
        );
        // Herdr's site belongs to the install prompt, not here.
        assert!(cx.debug_bounds("about-website").is_none());

        for (selector, url) in [
            ("about-homepage", HOMEPAGE.to_owned()),
            ("about-repository", REPOSITORY.to_owned()),
            ("about-releases", release_notes()),
            ("about-author", "https://pen.so".to_owned()),
            ("about-twitter", "https://x.com/fabienpenso".to_owned()),
        ] {
            let link = cx.debug_bounds(selector).unwrap();
            cx.simulate_click(link.center(), Modifiers::default());
            let opened = cx.opened_url().unwrap();
            assert_eq!(opened, url);
            assert!(!opened.contains("herdr.dev"), "{selector}: {opened}");
            view.read_with(cx, |view, _| {
                assert_eq!(view.menu.page, Some(Page::About));
            });
        }

        // Both the OK button and Escape close the box without other effects.
        cx.simulate_click(close.center(), Modifiers::default());
        view.read_with(cx, |view, _| assert!(view.menu.page.is_none()));
        cx.update(|window, cx| view.update(cx, |view, cx| view.open_about(window, cx)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.simulate_keystrokes("escape");
        view.read_with(cx, |view, _| assert!(view.menu.page.is_none()));
    }
}

/// At a large UI font the footer wraps rather than running past the box or
/// under OK.
#[gpui::test]
fn large_text_keeps_the_footer_inside_the_box(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    view.update(cx, |view, _| view.config.ui.size = 20.);
    for width in [800., 360.] {
        cx.update(|window, cx| view.update(cx, |view, cx| view.open_about(window, cx)));
        cx.simulate_resize(size(px(width), px(700.)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let about = cx.debug_bounds("about").unwrap();
        let close = cx.debug_bounds("about-close").unwrap();
        let parts = ["about-copyright", "about-author", "about-twitter"]
            .map(|selector| cx.debug_bounds(selector).unwrap());
        for row in parts.iter().chain([&close]) {
            assert!(row.left() >= about.left() && row.right() <= about.right());
            assert!(row.top() >= about.top() && row.bottom() <= about.bottom());
        }
        for part in parts {
            assert!(!part.intersects(&close), "{part:?} overlaps OK {close:?}");
        }
        cx.simulate_keystrokes("escape");
    }
}

/// A release links its own notes; a source build, which has none, all of them.
#[test]
fn release_notes_follow_the_build() {
    let url = release_notes();
    if crate::RELEASE_BUILD {
        assert_eq!(
            url,
            format!("{REPOSITORY}/releases/tag/v{}", crate::APP_VERSION)
        );
    } else {
        assert_eq!(url, format!("{REPOSITORY}/releases"));
    }
}

#[gpui::test]
fn the_in_app_menu_opens_the_about_box(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            // Anchor the popup to the status bar so the row is on screen.
            view.menu.anchor = point(px(60.), px(560.));
            view.open_menu(window, cx);
        })
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let row = cx.debug_bounds("menu-about").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    view.read_with(cx, |view, _| assert_eq!(view.menu.page, Some(Page::About)));
}
