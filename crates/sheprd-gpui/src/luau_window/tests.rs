use super::{Action, Bridge, Data, Feed, Menu, action};
use async_channel::bounded;

#[test]
fn each_message_becomes_its_action() {
    let of = |key: &'static str| action(&Data::map([(key, "x".into())]));
    assert_eq!(of("command"), Some(Action::Command("x".into())));
    assert_eq!(
        of("focus_workspace"),
        Some(Action::FocusWorkspace {
            endpoint: None,
            workspace: "x".into()
        })
    );
    assert_eq!(
        of("focus_pane"),
        Some(Action::FocusPane {
            endpoint: None,
            pane: "x".into()
        })
    );
    assert_eq!(of("panel"), Some(Action::Panel("x".into())));
    assert_eq!(of("toggle_device"), Some(Action::ToggleDevice("x".into())));
    assert_eq!(of("select_device"), Some(Action::SelectDevice("x".into())));
    assert_eq!(of("usage"), Some(Action::Usage("x".into())));
    assert_eq!(
        action(&Data::map([("usage_refresh", true.into())])),
        Some(Action::UsageRefresh)
    );
}

#[test]
fn a_row_on_another_device_names_it() {
    let message = Data::map([
        ("menu", "workspace".into()),
        ("workspace", "w1".into()),
        ("endpoint", "studio".into()),
    ]);
    assert_eq!(
        action(&message),
        Some(Action::Menu(Menu::Workspace {
            endpoint: Some("studio".into()),
            workspace: "w1".into()
        }))
    );
    let fold = Data::map([
        ("toggle_repository", "repo".into()),
        ("endpoint", "studio".into()),
    ]);
    assert_eq!(
        action(&fold),
        Some(Action::ToggleRepository {
            endpoint: Some("studio".into()),
            key: "repo".into()
        })
    );
    assert_eq!(
        action(&Data::map([("fold_all", true.into())])),
        Some(Action::FoldAll(true))
    );
    // A device's menu needs the device.
    assert_eq!(action(&Data::map([("menu", "device".into())])), None);
}

#[test]
fn a_message_asking_for_nothing_known_is_no_action() {
    assert_eq!(action(&Data::map([("other", "x".into())])), None);
    assert_eq!(action(&Data::map([("command", 3.into())])), None);
}

#[test]
fn a_full_queue_drops_an_action_without_blocking() {
    let (actions, received) = bounded(1);
    let bridge = Bridge {
        actions,
        feed: Feed::default(),
    };
    let message = || Data::map([("command", "x".into())]);
    for _ in 0..3 {
        if let Some(action) = action(&message()) {
            let _ = bridge.actions.try_send(action);
        }
    }
    assert_eq!(received.len(), 1);
}

#[test]
fn state_a_provider_not_started_yet_is_offered_again() {
    let feed = Feed::default();
    let mut last = None;
    assert!(!feed.offer(&mut last, serde_json::json!({ "a": 1 })));
    assert_eq!(last, None);
}

#[test]
fn state_already_published_is_not_published_again() {
    let feed = Feed::default();
    let state = serde_json::json!({ "a": 1 });
    let mut last = Some(state.clone());
    assert!(feed.offer(&mut last, state.clone()));
    assert_eq!(last, Some(state));
}

#[test]
fn a_dropped_row_and_a_dragged_edge_become_their_actions() {
    let dropped = Data::map([
        ("move_workspace", "c".into()),
        ("target", "b".into()),
        ("after", true.into()),
    ]);
    assert_eq!(
        action(&dropped),
        Some(Action::MoveWorkspace {
            workspace: "c".into(),
            target: "b".into(),
            after: true
        })
    );
    // A move needs its target.
    assert_eq!(action(&Data::map([("move_workspace", "c".into())])), None);
    let edge = |phase: &str, clicks: f64| {
        action(&Data::map([
            ("sidebar_width", true.into()),
            ("phase", phase.into()),
            ("dx", 12.5.into()),
            ("clicks", clicks.into()),
        ]))
    };
    assert_eq!(
        edge("down", 2.0),
        Some(Action::SidebarWidth {
            phase: super::Drag::Down { reset: true },
            dx: 12.5
        })
    );
    assert_eq!(
        edge("move", 1.0),
        Some(Action::SidebarWidth {
            phase: super::Drag::Move,
            dx: 12.5
        })
    );
    assert_eq!(edge("hover", 1.0), None);
}

#[test]
fn a_plain_launch_opens_the_luau_window_and_commands_stay_the_apps() {
    let args = |list: &[&str]| -> Vec<std::ffi::OsString> { list.iter().map(Into::into).collect() };
    let kept = || true;
    assert!(super::wanted(&args(&[]), kept));
    assert!(super::wanted(&args(&["--check"]), kept));
    assert!(!super::wanted(&args(&["--classic"]), kept));
    assert!(super::wanted(&args(&["--new-instance"]), kept));
    assert!(!super::wanted(&args(&["--new-instance"]), || false));
    assert!(!super::wanted(
        &args(&["--classic", "--new-instance"]),
        kept
    ));
    assert!(!super::wanted(&args(&["browser", "open", "x.html"]), kept));
    assert!(!super::wanted(&args(&["--socket", "/tmp/c.sock"]), kept));
    assert!(!super::wanted(&args(&["--session", "work"]), kept));
}

#[test]
fn the_setting_chooses_only_for_a_plain_launch() {
    let args = |list: &[&str]| -> Vec<std::ffi::OsString> { list.iter().map(Into::into).collect() };
    assert!(!super::wanted(&args(&[]), || false));
    // `--check` loads the layout without a window, whichever one the user keeps.
    assert!(super::wanted(&args(&["--check"]), || false));
}

#[test]
fn option_at_launch_opens_the_other_window() {
    assert!(super::choose(true, false));
    assert!(!super::choose(true, true));
    assert!(!super::choose(false, false));
    assert!(super::choose(false, true));
}

#[test]
fn overlay_bounds_inset_client_shadow_margins_per_untiled_edge() {
    use moonframe::gpui_kit::{Bounds, Edges, point, px, size};

    let viewport = size(px(1200.), px(800.));
    assert_eq!(
        super::overlay_bounds_for(viewport, Edges::all(px(0.))),
        Bounds::new(point(px(0.), px(0.)), viewport),
    );
    // Floating Linux CSD window: 20px transparent shadow band on all sides.
    assert_eq!(
        super::overlay_bounds_for(viewport, Edges::all(px(20.))),
        Bounds::new(point(px(20.), px(20.)), size(px(1160.), px(760.))),
    );
    // Snapped to the left half: only the untiled right edge keeps a shadow band.
    let snapped_left = Edges {
        top: px(0.),
        right: px(20.),
        bottom: px(0.),
        left: px(0.),
    };
    assert_eq!(
        super::overlay_bounds_for(viewport, snapped_left),
        Bounds::new(point(px(0.), px(0.)), size(px(1180.), px(800.))),
    );
    // Transiently tiny viewports clamp cleanly rather than going negative.
    assert_eq!(
        super::overlay_bounds_for(size(px(10.), px(15.)), Edges::all(px(20.))),
        Bounds::new(point(px(20.), px(20.)), size(px(0.), px(0.))),
    );
}

#[gpui::test]
fn anchored_overlay_hugs_the_inset_frame_from_inside_a_nested_region(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{
        Bounds, Context, Edges, InteractiveElement, IntoElement, ParentElement, Render, Styled,
        Window, div, point, px, size,
    };

    struct Frame {
        paddings: Edges<gpui::Pixels>,
    }

    impl Render for Frame {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let bounds = super::overlay_bounds_for(window.viewport_size(), self.paddings);
            div()
                .size_full()
                .pt(self.paddings.top)
                .pb(self.paddings.bottom)
                .pl(self.paddings.left)
                .pr(self.paddings.right)
                .child(
                    div()
                        .debug_selector(|| "visible-frame".into())
                        .size_full()
                        .pl(px(200.))
                        .child(
                            div().size_full().child(super::anchored_overlay(
                                bounds,
                                div()
                                    .debug_selector(|| "edge-light-overlay".into())
                                    .size_full(),
                            )),
                        ),
                )
        }
    }

    let (_, cx) = cx.add_window_view(|_, _| Frame {
        paddings: Edges::all(px(20.)),
    });
    cx.simulate_resize(size(px(800.), px(500.)));
    cx.update(|window, cx| {
        window.refresh();
        let _ = window.draw(cx);
    });
    let expected = Bounds::new(point(px(20.), px(20.)), size(px(760.), px(460.)));
    assert_eq!(cx.debug_bounds("visible-frame"), Some(expected));
    assert_eq!(cx.debug_bounds("edge-light-overlay"), Some(expected));
}
mod agent_cards;
mod details;
mod devices;
mod fleet_table;
mod focus;
mod host_scope;
mod keys;
mod layouts;
mod new_worktree;
mod pages;
mod stock_chrome;
mod three_pane;
mod turns;

#[test]
fn a_ci_click_opens_its_runs_or_a_check() {
    let open = |check: Option<Data>| {
        let mut pairs = vec![("open_main_ci", Data::from(true))];
        pairs.extend(check.map(|check| ("check", check)));
        action(&Data::map(pairs))
    };
    assert_eq!(open(None), Some(Action::OpenMainCi(None)));
    // Luau counts from 1; the host from 0.
    assert_eq!(
        open(Some(Data::from(2.0))),
        Some(Action::OpenMainCi(Some(1)))
    );
    assert_eq!(open(Some(Data::from(0.0))), None);
    assert_eq!(open(Some(Data::from(1.5))), None);
}
