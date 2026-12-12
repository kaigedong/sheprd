//! The header's token meter, which is also the slider for each host's cap.
use super::*;
use crate::automations::cap::{fraction, step, stop_at};
use gpui::{ScrollDelta, ScrollEvent, point, px};
use std::time::SystemTime;

#[test]
fn the_track_runs_through_the_stops_evenly() {
    assert_eq!(fraction(1_000_000), 0.);
    assert_eq!(fraction(500_000_000), 1.);
    assert_eq!(fraction(0), 0.);
    assert_eq!(fraction(u64::MAX), 1.);
    for tokens in [1_000_000, 10_000_000, 75_000_000, 500_000_000] {
        assert_eq!(stop_at(fraction(tokens)), tokens);
    }
    // A cap between stops sits between them, and snaps to the nearer one.
    let between = fraction(12_000_000);
    assert!(between > fraction(10_000_000) && between < fraction(15_000_000));
    assert_eq!(stop_at(between), 10_000_000);
    assert_eq!(step(10_000_000, 1), 15_000_000);
    assert_eq!(step(10_000_000, -1), 7_500_000);
    assert_eq!(step(500_000_000, 1), 500_000_000);
    assert_eq!(step(1_000_000, -3), 1_000_000);
    assert_eq!(
        Action::SetTokensPerDay { tokens: 20_000_000 }.args(),
        ["caps", "tokens-per-day", "20000000"]
    );
}

#[gpui::test]
fn scrolling_the_meter_shows_the_new_cap_until_the_host_reports_it(cx: &mut gpui::TestAppContext) {
    let (view, cx) = section::window(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.automations.install_for_test(
                wanted(Machine::Local, "This computer"),
                Read::Ready(Arc::new(status())),
            );
            view.show_activity_panel(ActivityPanel::Automations, window, cx);
        });
    });
    section::draw(cx);

    let track = cx.debug_bounds("automations-cap-0").unwrap();
    cx.simulate_event(ScrollEvent {
        position: track.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(10.))),
        ..Default::default()
    });
    section::draw(cx);
    // The default 10M cap moves one stop up at once, before any host write.
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.automations.cap_pending.get(&Machine::Local),
            Some(&15_000_000)
        );
        assert!(
            view.automations
                .host(&Machine::Local)
                .unwrap()
                .busy
                .is_none()
        );
    });

    // A read that still has the old cap keeps the moved one shown; the read
    // with the new cap ends the wait.
    let mut old = status();
    old.caps.max_tokens_per_day = 10_000_000;
    let mut new = status();
    new.caps.max_tokens_per_day = 15_000_000;
    view.update(cx, |view, _| {
        let at = SystemTime::now();
        view.automations.install(&Machine::Local, Ok(old), at);
        assert!(view.automations.cap_pending.contains_key(&Machine::Local));
        view.automations.install(&Machine::Local, Ok(new), at);
        assert!(view.automations.cap_pending.is_empty());
    });
}

#[gpui::test]
fn each_hosts_cap_keeps_its_own_save(cx: &mut gpui::TestAppContext) {
    let (view, cx) = section::window(cx);
    let pi = Machine::Ssh("pi".into());
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.automations.install_for_test(
                wanted(Machine::Local, "This computer"),
                Read::Ready(Arc::new(status())),
            );
            view.automations
                .install_for_test(wanted(pi.clone(), "pi"), Read::Ready(Arc::new(status())));
            view.preview_automation_cap(&Machine::Local, 20_000_000, cx);
            view.preview_automation_cap(&pi, 5_000_000, cx);
            // Moving the second slider leaves the first one's save waiting.
            assert!(view.automations.cap_commit.contains_key(&Machine::Local));
            assert!(view.automations.cap_commit.contains_key(&pi));
        });
    });
}
