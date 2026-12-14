//! Pausing and resuming every pausable device in a sidebar tag group at once.

use super::*;
use crate::device_tags::Tags;
use std::sync::Arc;

const WORK_A: &str = "ssh:0123456789abcdef0123456789abcdef";
const WORK_B: &str = "ssh:fedcba9876543210fedcba9876543210";
const PERSONAL_A: &str = "ssh:11111111111111111111111111111111";

fn saved_remote(
    id: &str,
    label: &str,
    enabled: bool,
    view: &SheprdWindow,
) -> crate::endpoint::Endpoint {
    let mut endpoint = crate::endpoint::Endpoint::new(
        id.into(),
        label.into(),
        ConnectTarget::Ssh {
            target: format!("dev@{label}"),
            session: "default".into(),
        },
        enabled,
    );
    endpoint.live.snapshot = view.live.snapshot.clone();
    endpoint
}

fn pause_window<'a>(
    cx: &'a mut gpui::TestAppContext,
    tags: &[(&str, &[&str])],
    enabled: &[(&str, bool)],
) -> (Entity<SheprdWindow>, &'a mut gpui::VisualTestContext) {
    let tags = Arc::new(Tags::tagged(tags));
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        crate::bind_keys(cx);
        let view = cx.new(|cx| fixture_window(window, cx));
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.endpoints[0].connection.target = ConnectTarget::Local;
            view.endpoints[0].collapsed = true;
            for &(id, on) in enabled {
                let mut endpoint = saved_remote(id, id, on, view);
                endpoint.collapsed = true;
                view.endpoints.push(endpoint);
            }
            view.device_tags = tags;
        })
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    reveal_in_spaces(&view, cx, "device-tag-pause-work");
    (view, cx)
}

/// Clicks `at` without parking the executor, so queued `herdr machine`
/// background writes stay pending instead of touching a catalog on disk.
fn click_without_parking(cx: &mut gpui::VisualTestContext, at: gpui::Point<Pixels>) {
    cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                button: gpui::MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
        window.dispatch_event(
            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                button: gpui::MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            }),
            cx,
        );
    });
}

#[gpui::test]
fn clicking_a_tag_sections_pause_button_pauses_and_resumes_the_whole_group(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = pause_window(
        cx,
        &[
            (WORK_A, &["work"]),
            (WORK_B, &["work"]),
            (PERSONAL_A, &["personal"]),
        ],
        &[(WORK_A, true), (WORK_B, true), (PERSONAL_A, true)],
    );
    // Sections with pausable devices get a pause button; Untagged with only
    // Local does not.
    assert!(cx.debug_bounds("device-tag-pause-work").is_some());
    assert!(cx.debug_bounds("device-tag-pause-personal").is_some());
    assert!(cx.debug_bounds("device-tag-pause-").is_none());

    // Clicking Work's button pauses every Work device without folding Work or
    // touching Personal.
    let button = cx.debug_bounds("device-tag-pause-work").unwrap().center();
    click_without_parking(cx, button);
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    view.read_with(cx, |view, _| {
        assert!(view.device_paused(WORK_A));
        assert!(view.device_paused(WORK_B));
        assert!(!view.device_paused(PERSONAL_A));
        assert!(!view.device_tag_folded(WORK_A));
    });

    // Clicking it again resumes every Work device.
    let button = cx.debug_bounds("device-tag-pause-work").unwrap().center();
    click_without_parking(cx, button);
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    view.read_with(cx, |view, _| {
        assert!(!view.device_paused(WORK_A));
        assert!(!view.device_paused(WORK_B));
        assert!(!view.device_paused(PERSONAL_A));
    });
}

#[gpui::test]
fn a_partially_paused_group_pauses_the_remaining_devices_first(cx: &mut gpui::TestAppContext) {
    let (view, cx) = pause_window(
        cx,
        &[(WORK_A, &["work"]), (WORK_B, &["work"])],
        &[(WORK_A, false), (WORK_B, true)],
    );
    view.read_with(cx, |view, _| {
        assert!(view.device_paused(WORK_A));
        assert!(!view.device_paused(WORK_B));
    });

    let button = cx.debug_bounds("device-tag-pause-work").unwrap().center();
    click_without_parking(cx, button);
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    view.read_with(cx, |view, _| {
        assert!(view.device_paused(WORK_A));
        assert!(view.device_paused(WORK_B));
    });

    // Now that all are paused, the next click resumes them both.
    let button = cx.debug_bounds("device-tag-pause-work").unwrap().center();
    click_without_parking(cx, button);
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    view.read_with(cx, |view, _| {
        assert!(!view.device_paused(WORK_A));
        assert!(!view.device_paused(WORK_B));
    });
}
