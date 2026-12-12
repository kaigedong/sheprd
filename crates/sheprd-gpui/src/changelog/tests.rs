//! When the list is read again, which releases count as new, and the two
//! columns of App Updates that show them.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::{
    SheprdWindow,
    sidebar::layout_tests::{draw_update_state, fixture_window, full_draw},
    updater::{Change, ChangeKind, Error, State},
};
use gpui::{Entity, TestAppContext, VisualTestContext, px, size};

fn release(version: &str, changes: &[(ChangeKind, &str)]) -> ReleaseChanges {
    ReleaseChanges {
        version: version.into(),
        beta: false,
        published: Some(1_797_012_301),
        changes: changes
            .iter()
            .map(|(kind, text)| Change {
                kind: *kind,
                text: (*text).into(),
            })
            .collect(),
        omitted: 0,
    }
}

/// Recent has no desktop changes yet, above the latest production release.
fn releases() -> Vec<ReleaseChanges> {
    use ChangeKind::{Added, Fixed};
    vec![
        ReleaseChanges {
            beta: true,
            ..release("20261211.134", &[])
        },
        release(
            "20261211.131",
            &[
                (Added, "Find spaces by PR number"),
                (Fixed, "Keep the warning"),
            ],
        ),
    ]
}

fn window(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        crate::bind_keys(cx);
        fixture_window(window, cx)
    });
    cx.simulate_resize(size(px(1000.), px(800.)));
    (view, cx)
}

fn shown(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    view.read_with(cx, |view, _| view.update_reader.selected.clone())
}

#[test]
fn only_an_old_list_or_one_without_the_offer_is_read_again() {
    let mut store = Changelog::default();
    assert!(store.stale(UpdateChannel::Beta, None), "never read");
    store.releases = releases().into();
    store.read = Some((Instant::now(), UpdateChannel::Beta));
    assert!(!store.stale(UpdateChannel::Beta, Some("20261211.134")));
    assert!(store.stale(UpdateChannel::Beta, Some("20261211.135")));
    assert!(store.stale(UpdateChannel::Stable, None), "another channel");
    // A failure is not retried on every poll of the updater.
    store.failed = Some(Error::HttpStatus(503).into());
    assert!(!store.stale(UpdateChannel::Beta, Some("20261211.135")));
    store.loading = Some(Task::ready(()));
    assert!(!store.stale(UpdateChannel::Stable, None), "already reading");
}

#[test]
fn a_pending_beta_in_recent_does_not_force_a_refresh() {
    let store = Changelog {
        releases: releases().into(),
        read: Some((Instant::now(), UpdateChannel::Beta)),
        ..Changelog::default()
    };
    assert!(!store.stale(UpdateChannel::Beta, Some("20261211.133")));
    assert!(store.stale(UpdateChannel::Beta, Some("20261211.135")));
    assert!(store.stale(UpdateChannel::Beta, Some("20261211.130")));
}

#[test]
fn releases_after_the_one_seen_are_new() {
    let mut store = Changelog {
        running: "20261211.134".into(),
        ..Changelog::default()
    };
    assert!(!store.is_new("20261211.134"), "nothing was seen yet");
    store.seen = Some("20261211.99".into());
    assert!(store.is_new("20261211.131"));
    assert!(!store.is_new("20261211.99"));
    // After going back to an older release, nothing is marked.
    store.seen = Some("20261212.1".into());
    assert_eq!(store.seen(), None);
}

#[gpui::test]
fn the_dialog_opens_on_the_newest_release_that_changed_something(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    cx.update(|_, cx| Changelog::hold(cx, releases(), "20261211.134", Some("20261211.99")));
    let (panel, action) = draw_update_state(cx, &view, &State::Current);
    assert!(panel.size.width > px(600.), "two columns: {panel:?}");
    assert!(panel.contains(&action.unwrap().center()));
    assert!(cx.debug_bounds("changelog-change-1").is_some());
    assert!(cx.debug_bounds("changelog-nothing").is_none());
    // Only a new release that changed something is marked.
    assert!(cx.debug_bounds("changelog-new-0").is_none());
    assert!(cx.debug_bounds("changelog-new-1").is_some());
    assert!(cx.debug_bounds("changelog-version-2").is_none());

    let page = cx.debug_bounds("app-update-notes-page").unwrap();
    cx.simulate_click(page.center(), Default::default());
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://github.com/sheprd-labs/sheprd/releases/tag/v20261211.131")
    );

    let first = cx.debug_bounds("changelog-version-0").unwrap();
    cx.simulate_click(first.center(), Default::default());
    assert_eq!(shown(&view, cx).as_deref(), Some("20261211.134"));
    assert!(cx.debug_bounds("changelog-nothing").is_some());
}

#[gpui::test]
fn the_arrow_keys_step_through_the_releases_and_stop_at_the_ends(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    cx.update(|_, cx| Changelog::hold(cx, releases(), "20261211.134", None));
    draw_update_state(cx, &view, &State::Current);
    for (key, version) in [
        ("up", "20261211.134"),
        ("down", "20261211.131"),
        ("down", "20261211.131"),
        ("up", "20261211.134"),
    ] {
        cx.simulate_keystrokes(key);
        assert_eq!(shown(&view, cx).as_deref(), Some(version), "{key}");
    }
}

#[gpui::test]
fn long_lists_scroll_inside_the_dialog(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let text = "word ".repeat(60);
    let changes: Vec<_> = (0..200)
        .map(|_| (ChangeKind::Security, text.as_str()))
        .collect();
    let many = (1..=20)
        .rev()
        .map(|run| release(&format!("20261211.{run}"), &changes))
        .collect();
    cx.update(|_, cx| Changelog::hold(cx, many, "20261211.20", None));
    for (width, height) in [(620., 430.), (1000., 800.)] {
        cx.simulate_resize(size(px(width), px(height)));
        for state in [
            State::Current,
            State::Ready {
                version: "20261211.20".into(),
            },
            State::Downloading {
                received: 50,
                total: 100,
            },
        ] {
            let (panel, action) = draw_update_state(cx, &view, &state);
            let inside = |bounds: gpui::Bounds<gpui::Pixels>| {
                bounds.left() >= panel.left()
                    && bounds.right() <= panel.right()
                    && bounds.top() >= panel.top()
                    && bounds.bottom() <= panel.bottom() + px(1.)
            };
            assert!(
                panel.top() >= px(0.) && panel.bottom() <= px(height),
                "{state:?} at {width}x{height}: {panel:?}"
            );
            assert!(inside(action.unwrap()), "{state:?}");
            for name in [
                "app-update-close",
                "app-update-notes-page",
                "app-update-releases",
                "changelog-changes",
                "changelog-versions",
            ] {
                let bounds = cx.debug_bounds(name).unwrap();
                assert!(inside(bounds), "{state:?} {name}: {bounds:?} in {panel:?}");
            }
        }
    }
}

#[gpui::test]
fn reading_shows_at_once_and_a_failure_keeps_the_updates_column(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    cx.update(|_, cx| Changelog::hold_loading(cx));
    draw_update_state(cx, &view, &State::Current);
    assert!(cx.debug_bounds("changelog-loading").is_some());
    assert!(cx.debug_bounds("app-update-footer").is_none());

    cx.update(|_, cx| Changelog::hold_failed(cx, Vec::new(), Error::HttpStatus(503).into()));
    draw_update_state(cx, &view, &State::Current);
    assert!(cx.debug_bounds("changelog-retry").is_some());
    assert!(cx.debug_bounds("app-update-footer").is_some());
}

#[gpui::test]
fn a_failed_read_again_keeps_the_list_and_offers_to_retry(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    cx.update(|_, cx| Changelog::hold_failed(cx, releases(), Error::HttpStatus(503).into()));
    draw_update_state(cx, &view, &State::Current);
    assert!(cx.debug_bounds("changelog-versions").is_some());
    let retry = cx.debug_bounds("changelog-retry").unwrap();
    let panel = cx.debug_bounds("app-update-panel").unwrap();
    assert!(panel.contains(&retry.center()));
}

#[gpui::test]
fn the_release_opened_on_is_scrolled_into_view(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    // Many empty rows above the one with a change.
    let mut held: Vec<_> = (2..=40)
        .rev()
        .map(|run| release(&format!("20261211.{run}"), &[]))
        .collect();
    held.push(release("20261211.1", &[(ChangeKind::Fixed, "The change")]));
    cx.update(|_, cx| Changelog::hold(cx, held, "20261211.40", Some("20261210.1")));
    draw_update_state(cx, &view, &State::Current);
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let list = cx.debug_bounds("changelog-versions").unwrap();
    let row = cx.debug_bounds("changelog-version-39").unwrap();
    assert!(
        row.top() >= list.top() && row.bottom() <= list.bottom() + px(1.),
        "{row:?} outside {list:?}"
    );
    // Scrolling by hand afterwards is not undone.
    cx.simulate_event(gpui::ScrollEvent {
        position: list.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(1_000_000.))),
        ..Default::default()
    });
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let top = cx.debug_bounds("changelog-version-0").unwrap();
    assert!(top.top() >= list.top(), "{top:?} in {list:?}");
}

#[gpui::test]
fn a_small_window_or_an_unlisted_offer_keeps_the_single_column(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    cx.update(|_, cx| Changelog::hold(cx, releases(), "20261211.134", None));
    let offered = State::Available {
        version: "9999.0.0".into(),
        notes: "- Its own notes".into(),
    };
    let reader = |view: &Entity<SheprdWindow>, state: State, at, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.update_preview = Some(state);
                view.update_reader_shows(at, cx)
            })
        })
    };
    let room = size(px(1000.), px(800.));
    assert!(reader(&view, State::Current, room, cx));
    assert!(!reader(&view, offered, room, cx));
    assert!(!reader(&view, State::Current, size(px(480.), px(600.)), cx));
}

#[test]
fn the_reader_shows_only_translated_text_under_en_xa() {
    use crate::i18n::leak_tests::{assert_translated, draw, under_en_xa};
    under_en_xa("App Updates reader en-XA leak", |cx, recorder| {
        let held = releases();
        let mut data: Vec<String> = held
            .iter()
            .flat_map(|release| {
                std::iter::once(release.version.clone())
                    .chain(release.changes.iter().map(|change| change.text.clone()))
            })
            .collect();
        data.push(APP_VERSION.into());
        cx.update(|cx| Changelog::hold(cx, held, "20261211.134", Some("20261211.99")));
        let (view, cx) = cx.add_window_view(fixture_window);
        cx.simulate_resize(size(px(1200.), px(900.)));
        draw(cx);
        recorder.baseline();
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_app_update(false, window, cx);
                view.update_preview = Some(State::Current);
                cx.notify();
            })
        });
        draw(cx);
        assert_translated("App Updates reader", &recorder.take(), &data);
    });
}
