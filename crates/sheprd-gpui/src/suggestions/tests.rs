#![allow(clippy::unwrap_used)]

use crate::suggestions::{
    Action, Kind, Store, Suggestion, SuggestionsConfig, chip::wiggle, store::DISMISSED_FOR, usage,
};
use crate::{
    SheprdWindow,
    sidebar::layout_tests::{fixture_window, full_draw},
};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use std::time::{Duration, Instant, SystemTime};

const HOUR: Duration = Duration::from_secs(3600);

fn open(key: &str, at: SystemTime) -> Suggestion {
    Suggestion {
        key: key.into(),
        kind: Kind::Command,
        title: format!("Look at {key}"),
        reason: "Because".into(),
        action: Action::Open {
            panel: crate::sidebar::ActivityPanel::Usage,
        },
        at,
        hidden_until: None,
    }
}

fn keys(store: &Store, now: SystemTime) -> Vec<String> {
    store.shown(now).map(|item| item.key.clone()).collect()
}

#[test]
fn offering_a_key_again_replaces_it_and_the_newest_comes_first() {
    let now = SystemTime::now();
    let mut store = Store::default();
    assert!(store.offer(open("a", now)));
    assert!(store.offer(open("b", now)));
    assert!(store.offer(open("a", now)));
    assert_eq!(keys(&store, now), ["a", "b"]);
    assert_eq!(store.take("a").map(|item| item.key), Some("a".into()));
    assert_eq!(keys(&store, now), ["b"]);
}

#[test]
fn later_hides_a_suggestion_until_then() {
    let now = SystemTime::now();
    let mut store = Store::default();
    store.offer(open("a", now));
    assert!(store.later("a", now + HOUR));
    assert!(keys(&store, now).is_empty());
    assert_eq!(keys(&store, now + 2 * HOUR), ["a"]);
    assert!(!store.later("missing", now));
    // Offered again, as the usage check does every 15 minutes, it stays hidden.
    assert!(store.offer(open("a", now)));
    assert!(keys(&store, now).is_empty());
    assert_eq!(keys(&store, now + 2 * HOUR), ["a"]);
}

#[test]
fn a_dismissed_key_stays_quiet_for_a_day_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("suggestions.json");
    let now = SystemTime::now();
    let mut store = Store::at(Some(path.clone()));
    store.offer(open("deploy", now));
    assert!(store.dismiss("deploy", now));
    assert!(!store.offer(open("deploy", now + HOUR)));
    store.flush();

    let mut restarted = Store::at(Some(path));
    assert!(!restarted.offer(open("deploy", now + HOUR)));
    assert!(restarted.offer(open("other", now + HOUR)));
    assert!(restarted.offer(open("deploy", now + DISMISSED_FOR + HOUR)));
}

#[test]
fn an_absence_counts_only_past_the_threshold() {
    let now = SystemTime::now();
    let away = Some(4 * HOUR);
    let mut store = Store::default();
    assert_eq!(store.seen(now, away), None, "never seen before");
    assert_eq!(store.seen(now + HOUR, away), None);
    assert_eq!(store.seen(now + 6 * HOUR, away), Some(5 * HOUR));
    assert_eq!(store.seen(now + 7 * HOUR, away), None);
    assert_eq!(
        store.seen(now + 20 * HOUR, None),
        None,
        "absences offer nothing"
    );
}

#[test]
fn kinds_turned_off_are_dropped() {
    let now = SystemTime::now();
    let mut store = Store::default();
    store.offer(open("a", now));
    store.offer(usage::suggestion(3., 0, now));
    let revision = store.revision();
    store.retain_kinds(|kind| kind != Kind::Command);
    assert_eq!(keys(&store, now), ["usage-spike-0"]);
    assert!(store.revision() > revision);
}

#[test]
fn an_earlier_days_spike_goes_once_the_day_changes() {
    let now = SystemTime::now();
    let mut store = Store::default();
    store.offer(usage::suggestion(3., 0, now));
    store.offer(open("a", now));
    assert!(!store.retain_usage_day("usage-spike-0"), "still today");
    assert!(store.retain_usage_day("usage-spike-86400000"));
    assert_eq!(keys(&store, now), ["a"]);
}

#[test]
fn a_spike_needs_a_usual_day_to_compare_with() {
    let week = [100_000, 0, 120_000, 80_000, 0, 100_000, 400_000];
    assert_eq!(usage::spike(&week, 2.), Some(4.));
    assert_eq!(usage::spike(&week, 5.), None, "below the ratio");
    // Days without usage do not make a usual day smaller.
    let quiet_days = [0, 0, 0, 100_000, 100_000, 100_000, 300_000];
    assert_eq!(usage::spike(&quiet_days, 2.), Some(3.));
    // Too few days with usage to know what is usual.
    assert_eq!(
        usage::spike(&[0, 0, 0, 0, 100_000, 100_000, 900_000], 2.),
        None
    );
    // Too few tokens today, however quiet the week was.
    assert_eq!(usage::spike(&[10, 10, 10, 10, 10, 10, 150_000], 2.), None);
    assert_eq!(usage::spike(&[], 2.), None);
}

#[test]
fn the_config_reads_its_table_and_clamps_what_it_must() {
    let config: SuggestionsConfig =
        toml::from_str("away_hours = 2\nusage_ratio = 0.5\naway_prompt = \"  What now?  \"")
            .unwrap();
    assert_eq!(config.away_after(), Some(2 * HOUR));
    assert_eq!(config.spike_ratio(), Some(1.2));
    assert_eq!(config.away_prompt(), "What now?");
    assert!(config.offers(Kind::Command));

    let off = SuggestionsConfig {
        away_hours: 0.,
        ..SuggestionsConfig::default()
    };
    assert_eq!(off.away_after(), None);
    let disabled = SuggestionsConfig {
        enabled: false,
        ..SuggestionsConfig::default()
    };
    assert_eq!(disabled.away_after(), None);
    assert_eq!(disabled.spike_ratio(), None);
    assert!(!disabled.offers(Kind::Away));
    assert!(!SuggestionsConfig::default().away_prompt().is_empty());
}

fn window(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    cx.add_window_view(fixture_window)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

fn press(cx: &mut VisualTestContext, selector: &str) {
    let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
    let at = cx.debug_bounds(selector).unwrap().center();
    cx.simulate_click(at, Modifiers::default());
    draw(cx);
}

#[gpui::test]
fn the_chip_shows_while_suggestions_wait_and_lists_them(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    draw(cx);
    assert!(cx.debug_bounds("suggestions-chip").is_none());

    let now = SystemTime::now();
    view.update(cx, |view, cx| {
        view.offer_suggestions(vec![open("a", now), open("b", now)], cx);
    });
    draw(cx);
    assert!(cx.debug_bounds("suggestions-chip").is_some());
    press(cx, "suggestions-chip");
    assert!(cx.debug_bounds("suggestions-list").is_some());
    assert!(cx.debug_bounds("suggestion-list-row-a").is_some());
    assert!(cx.debug_bounds("suggestion-list-row-b").is_some());

    press(cx, "suggestion-list-dismiss-a");
    assert!(cx.debug_bounds("suggestion-list-row-a").is_none());
    assert!(cx.debug_bounds("suggestions-list").is_some());

    // The last one gone, the list and the chip go too.
    press(cx, "suggestion-list-later-b");
    assert!(cx.debug_bounds("suggestions-list").is_none());
    assert!(cx.debug_bounds("suggestions-chip").is_none());

    view.update(cx, |view, cx| {
        view.config.status_bar.suggestions = false;
        view.offer_suggestions(vec![open("c", now)], cx);
    });
    draw(cx);
    assert!(
        cx.debug_bounds("suggestions-chip").is_none(),
        "left out of the bar"
    );
    view.read_with(cx, |view, cx| assert_eq!(view.suggestion_count(cx), 1));

    view.update(cx, |view, cx| {
        view.config.status_bar.suggestions = true;
        view.config.suggestions.enabled = false;
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("suggestions-chip").is_none(), "turned off");
}

#[test]
fn the_bulb_wiggles_once_and_respects_reduced_motion() {
    let angle = |ms| wiggle(Duration::from_millis(ms), false).unwrap();
    assert_eq!(angle(0), 0.);
    assert!(angle(72) < 0. && angle(216) > 0.);
    assert!(angle(648).abs() < angle(72).abs());
    assert_eq!(wiggle(Duration::from_millis(720), false), None);
    assert_eq!(wiggle(HOUR, false), None);
    assert_eq!(wiggle(Duration::from_millis(72), true), None);
}

#[gpui::test]
fn returning_only_marks_the_bulb_until_the_list_opens(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    draw(cx);
    let arrive = |cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, cx| {
            Store::update(cx, |store| store.seen(SystemTime::now() - 6 * HOUR, None));
            view.active = true;
            view.last_input = Some(Instant::now());
            window.focus(&view.focus, cx);
            let focus = window.focused(cx);
            view.tick_suggestions(cx);
            assert_eq!(window.focused(cx), focus);
            assert!(view.menu.page.is_none());
            assert!(!view.suggestions.popover);
            let start = view.suggestions.returned.unwrap();
            view.tick_suggestions(cx);
            assert_eq!(view.suggestions.returned, Some(start));
            let store = Store::of(cx).unwrap();
            let mut shown = store.shown(SystemTime::now());
            let away = shown.next().unwrap();
            assert_eq!(away.kind, Kind::Away);
            assert!(matches!(&away.action, Action::Chat { prompt, .. } if !prompt.is_empty()));
            assert!(shown.next().is_none());
            away.key.clone()
        })
    };
    let key = arrive(cx);
    draw(cx);
    assert!(cx.debug_bounds("suggestions-chip").is_some());
    assert!(cx.debug_bounds("suggestions-list").is_none());
    press(cx, "suggestions-chip");
    assert!(cx.debug_bounds("suggestions-list").is_some());
    view.read_with(cx, |view, cx| {
        assert!(view.suggestions.returned.is_none());
        assert!(Store::of(cx).unwrap().recap_seen().is_some());
    });
    press(cx, &format!("suggestion-list-later-{key}"));
    assert!(cx.debug_bounds("suggestions-chip").is_none());
    view.update(cx, |view, cx| {
        view.tick_suggestions(cx);
        assert!(view.suggestions.returned.is_none());
    });
    arrive(cx);
}

#[gpui::test]
fn a_hidden_bulb_stays_quiet_but_suggest_show_still_works(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    view.update(cx, |view, cx| {
        view.config.status_bar.suggestions = false;
        Store::update(cx, |store| store.seen(SystemTime::now() - 6 * HOUR, None));
        view.active = true;
        view.last_input = Some(Instant::now());
        view.tick_suggestions(cx);
        assert!(view.menu.page.is_none());
    });
    draw(cx);
    assert!(cx.debug_bounds("suggestions-chip").is_none());
    assert!(cx.debug_bounds("suggestions-list").is_none());
    view.update(cx, |view, cx| view.open_suggestions(cx));
    draw(cx);
    assert!(cx.debug_bounds("suggestions-list").is_some());
    cx.update(|window, cx| {
        window.focus(&view.read(cx).focus.clone(), cx);
        window.dispatch_keystroke(crate::keymap::parse_keystroke("escape").unwrap(), cx);
    });
    draw(cx);
    assert!(cx.debug_bounds("suggestions-list").is_none());
}

#[gpui::test]
fn taking_a_suggestion_removes_it(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let now = SystemTime::now();
    view.update(cx, |view, cx| {
        view.config.sidebar_style.activity_bar = true;
        view.offer_suggestions(vec![usage::suggestion(3., 0, now)], cx);
        view.open_suggestions(cx);
    });
    draw(cx);
    press(cx, "suggestion-list-take-usage-spike-0");
    view.read_with(cx, |view, cx| {
        assert_eq!(view.suggestion_count(cx), 0);
        assert!(!view.suggestions.popover);
        assert_eq!(
            view.activity_section(),
            Some(crate::sidebar::ActivityPanel::Usage)
        );
    });
}

#[gpui::test]
fn a_section_the_window_cannot_show_keeps_its_suggestion(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let now = SystemTime::now();
    view.update(cx, |view, cx| {
        view.config.sidebar_style.activity_bar = false;
        view.offer_suggestions(vec![usage::suggestion(3., 0, now)], cx);
        view.open_suggestions(cx);
    });
    draw(cx);
    press(cx, "suggestion-list-take-usage-spike-0");
    view.read_with(cx, |view, cx| {
        assert_eq!(view.suggestion_count(cx), 1, "kept");
        assert!(view.suggestions.popover, "still open");
        assert!(
            view.panel_unavailable(crate::sidebar::ActivityPanel::Usage)
                .is_some()
        );
    });
}

#[gpui::test]
fn the_list_closes_when_its_last_suggestion_goes_elsewhere(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let now = SystemTime::now();
    view.update(cx, |view, cx| {
        view.offer_suggestions(vec![open("a", now)], cx);
        view.tick_suggestions(cx);
        view.open_suggestions(cx);
    });
    // As `suggest dismiss` or another window does.
    cx.update(|_, cx| {
        Store::update(cx, |store| store.dismiss("a", now));
    });
    view.update(cx, |view, cx| {
        view.tick_suggestions(cx);
        assert!(!view.suggestions.popover);
    });
}

#[gpui::test]
fn explicit_list_takes_the_selected_suggestion_from_the_keyboard(cx: &mut TestAppContext) {
    for (bulb, key, remaining) in [(true, "enter", "b"), (false, "down enter", "a")] {
        let (view, cx) = window(cx);
        view.update_in(cx, |view, window, cx| {
            view.config.sidebar_style.activity_bar = true;
            view.config.status_bar.suggestions = bulb;
            window.focus(&view.focus, cx);
            let now = SystemTime::now();
            view.offer_suggestions(vec![open("a", now), open("b", now)], cx);
            view.open_suggestions(cx);
        });
        draw(cx);
        assert!(cx.debug_bounds("suggestions-list").is_some());
        cx.simulate_keystrokes(key);
        view.read_with(cx, |view, cx| {
            assert!(!view.suggestions.popover);
            assert_eq!(
                view.activity_section(),
                Some(crate::sidebar::ActivityPanel::Usage)
            );
            assert_eq!(keys(Store::of(cx).unwrap(), SystemTime::now()), [remaining]);
        });
    }
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn both_suggestion_lists_cover_native_pages_until_closed(cx: &mut TestAppContext) {
    #[cfg(target_os = "linux")]
    let _embedded = crate::browser::linux::set_embedded_for_test(true);
    let (view, cx) = window(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(860.)));
    for bulb in [false, true] {
        view.update(cx, |view, cx| {
            view.config.status_bar.suggestions = bulb;
            view.offer_suggestions(vec![open("a", SystemTime::now())], cx);
            view.open_suggestions(cx);
        });
        draw(cx);
        draw(cx);
        let list = cx.debug_bounds("suggestions-list").unwrap();
        view.update(cx, |view, cx| {
            assert!(
                view.presented_overlays()
                    .iter()
                    .any(|bounds| bounds.contains(&list.center()))
            );
            view.close_suggestions(cx);
        });
        draw(cx);
        assert!(view.read_with(cx, |view, _| view.presented_overlays().is_empty()));
    }
}
