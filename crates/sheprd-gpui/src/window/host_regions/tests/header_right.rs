use super::*;
use sheprd_mods::{Manifest, Needs, Node, Panel, Place, Size, Text, Tone, Weight};

pub(super) fn panel_manifest(name: &str, title: &str) -> Manifest {
    Manifest {
        name: name.to_owned(),
        places: vec![Place::Panel],
        commands: Vec::new(),
        activity: None,
        panel: Panel {
            title: Some(title.to_owned()),
            order: 100,
        },
        needs: Needs::default(),
    }
}

pub(super) fn panel_text(text: &str) -> Node {
    Node::Text(Text {
        text: text.to_owned(),
        tone: Tone::Normal,
        size: Size::Normal,
        weight: Weight::Normal,
        truncate: false,
        strike: false,
    })
}

#[gpui::test]
fn the_title_bar_end_clears_the_right_mod_panel(cx: &mut TestAppContext) {
    let (view, cx) = hosted(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(780.)));
    cx.update(|window, cx| window.draw(cx).clear(cx));

    // Without a right panel, the floated title bar sits flush against the edge.
    let sizes = cx.update(|window, cx| view.read(cx).region_sizes(window));
    assert_eq!(sizes.header_right, 0.);

    // Opening a right mod panel (such as the Session panel) shifts the floated
    // title bar left by the panel's exact width so it stays over the tab
    // strip's trailing spacer instead of covering the panel's header.
    view.update(cx, |view, cx| {
        view.titlebar_width = 220.;
        view.mods.insert_drawn(
            panel_manifest("demo-panel", "Session"),
            Some(panel_text("TODO")),
        );
        view.update_mod_panel();
        cx.notify();
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let panel = cx.debug_bounds("mod-panel").unwrap();
    let trailing = cx.debug_bounds("strip-titlebar-trailing").unwrap();
    let window_width = cx.update(|window, _| window.viewport_size().width);
    let sizes = cx.update(|window, cx| view.read(cx).region_sizes(window));

    assert!(sizes.header_right >= 160., "got {}", sizes.header_right);
    assert!(
        (f32::from(panel.size.width) - sizes.header_right).abs() < 1.,
        "panel width {:?} vs header_right {}",
        panel.size.width,
        sizes.header_right
    );
    // The floated region's right edge (`window_width - header_right`) lands on
    // the tab strip's trailing spacer, clear of the panel's header.
    let floated_right = window_width - px(sizes.header_right);
    assert!(
        (f32::from(trailing.right()) - f32::from(floated_right)).abs() < 1.,
        "trailing right {:?} vs floated right {:?}",
        trailing.right(),
        floated_right
    );
    assert!(floated_right <= panel.left() + px(1.));

    // Zen mode hides the right panel and resets the inset.
    view.update_in(cx, |view, window, cx| {
        view.command(crate::Command::ToggleZenMode, window, cx);
        assert_eq!(view.region_sizes(window).header_right, 0.);
        view.command(crate::Command::ToggleZenMode, window, cx);
        assert!(view.region_sizes(window).header_right >= 160.);
    });

    // An activity section replaces the body and mod panel, clearing the inset.
    view.update_in(cx, |view, window, cx| {
        view.config.sidebar_style.activity_bar = true;
        view.select_activity_panel(ActivityPanel::Overview, window, cx);
        assert_eq!(view.region_sizes(window).header_right, 0.);
        view.select_activity_panel(ActivityPanel::Workspaces, window, cx);
        assert!(view.region_sizes(window).header_right >= 160.);
    });
}

#[gpui::test]
fn the_title_bar_end_clears_the_changes_panel_and_ignores_a_hidden_panel(cx: &mut TestAppContext) {
    let (view, cx) = hosted(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(780.)));
    view.update(cx, |view, cx| {
        view.config.show_changes_panel = true;
        view.update_mod_panel();
        cx.notify();
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let panel = cx.debug_bounds("mod-panel").unwrap();
    let sizes = cx.update(|window, cx| view.read(cx).region_sizes(window));
    assert!(
        (f32::from(panel.size.width) - sizes.header_right).abs() < 1.,
        "changes panel width {:?} vs header_right {}",
        panel.size.width,
        sizes.header_right
    );

    // A panel hidden from the start takes no room.
    let (hidden, cx) = hosted(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(780.)));
    hidden.update(cx, |view, cx| {
        view.mods.set_panel_hidden(true);
        view.config.show_changes_panel = true;
        view.update_mod_panel();
        cx.notify();
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(cx.debug_bounds("mod-panel").is_none());
    let sizes = cx.update(|window, cx| hidden.read(cx).region_sizes(window));
    assert_eq!(sizes.header_right, 0.);
}

/// A host shell subscribing through [`crate::embed::Host::observe_sizes`]
/// receives the new `header_right` whenever an already-open right panel
/// changes width (both from a resize drag and from viewport clamping inside
/// `with_mod_panel`, without an external `cx.notify()`).
#[gpui::test]
fn observe_sizes_receives_header_right_when_the_panel_resizes(cx: &mut TestAppContext) {
    struct SizeSubscriber {
        _subscription: gpui::Subscription,
        seen: Vec<f32>,
    }

    let (view, cx) = hosted(cx);
    cx.simulate_resize(gpui::size(px(1200.), px(780.)));
    view.update(cx, |view, cx| {
        view.mods.insert_drawn(
            panel_manifest("demo-panel", "Session"),
            Some(panel_text("TODO")),
        );
        view.update_mod_panel();
        cx.notify();
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let subscriber = cx.update(|window, cx| {
        let host = crate::embed::Host::for_test(view.clone());
        cx.new(|cx| SizeSubscriber {
            _subscription: host.observe_sizes(window, cx, |this: &mut SizeSubscriber, sizes, _| {
                this.seen.push(sizes.header_right);
            }),
            seen: Vec::new(),
        })
    });
    let initial = cx.debug_bounds("mod-panel").unwrap().size.width;
    assert!(initial >= px(220.), "unexpected initial panel {initial:?}");

    // Dragging the panel's left resize handle notifies the host with the new
    // panel width.
    let handle = cx.debug_bounds("mod-panel-resize").unwrap().center();
    cx.simulate_mouse_down(handle, gpui::MouseButton::Left, gpui::Modifiers::default());
    cx.simulate_mouse_move(
        gpui::point(handle.x - px(20.), handle.y),
        Some(gpui::MouseButton::Left),
        gpui::Modifiers::default(),
    );
    cx.simulate_mouse_move(
        gpui::point(handle.x - px(80.), handle.y),
        Some(gpui::MouseButton::Left),
        gpui::Modifiers::default(),
    );
    cx.simulate_mouse_up(
        gpui::point(handle.x - px(80.), handle.y),
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();

    let dragged = cx.debug_bounds("mod-panel").unwrap().size.width;
    assert!(dragged > initial + px(20.), "{dragged:?} <= {initial:?}");
    let seen = subscriber.read_with(cx, |s, _| s.seen.clone());
    assert!(
        seen.last()
            .is_some_and(|last| (*last - f32::from(dragged)).abs() < 1.),
        "expected observe_sizes to deliver dragged width {dragged:?}, got {seen:?}"
    );

    // Narrowing the window clamps the already-open panel during render without
    // an external `cx.notify()`; `last_drawn_width` must notify `observe_sizes`.
    subscriber.update(cx, |s, _| s.seen.clear());
    cx.simulate_resize(gpui::size(px(720.), px(780.)));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();

    let clamped = cx.debug_bounds("mod-panel").unwrap().size.width;
    assert!(clamped < dragged, "{clamped:?} >= {dragged:?}");
    let seen = subscriber.read_with(cx, |s, _| s.seen.clone());
    assert!(
        seen.last()
            .is_some_and(|last| (*last - f32::from(clamped)).abs() < 1.),
        "expected observe_sizes to deliver clamped width {clamped:?}, got {seen:?}"
    );

    // Narrowing past MIN_PANEL hides the panel and reports 0.
    subscriber.update(cx, |s, _| s.seen.clear());
    cx.simulate_resize(gpui::size(px(480.), px(780.)));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();

    assert!(cx.debug_bounds("mod-panel").is_none());
    let seen = subscriber.read_with(cx, |s, _| s.seen.clone());
    assert_eq!(
        seen.last().copied(),
        Some(0.),
        "expected observe_sizes to deliver 0 when panel hides, got {seen:?}"
    );
}
