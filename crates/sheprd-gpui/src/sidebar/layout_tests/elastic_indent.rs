//! Nesting steps narrow with the sidebar, so a narrow one keeps its labels.
use super::*;
use crate::config::SidebarOverrides;

/// How far `sidebar-child`, a worktree under a second host's sibling, sits
/// from the sidebar's leading edge in a sidebar `width` wide.
fn worktree_offset(
    cx: &mut gpui::TestAppContext,
    mode: crate::config::LayoutMode,
    overrides: SidebarOverrides,
    width: f32,
) -> f32 {
    let (_fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            view.config.layout.mode = mode;
            view.config.sidebar_style.overrides = overrides;
            view.sidebar_width = Some(width);
            let mut remote = crate::endpoint::Endpoint::new(
                "ssh:test".into(),
                "Remote".into(),
                ConnectTarget::Ssh {
                    target: "unused".into(),
                    session: "default".into(),
                },
                true,
            );
            remote.live.snapshot = view.live.snapshot.clone();
            view.endpoints.push(remote);
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    cx.simulate_resize(size(px(1000.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let sidebar = cx.debug_bounds("sidebar").unwrap();
    assert_eq!(sidebar.size.width, px(width), "{mode}");
    let child = cx
        .debug_bounds("name-sidebar-child")
        .unwrap_or_else(|| panic!("{mode}: missing worktree"));
    f32::from(child.left() - sidebar.left())
}

/// Every layout steps a worktree in less in a narrow sidebar than in a
/// roomy one, so its name starts further left.
#[gpui::test]
fn worktrees_step_in_less_in_a_narrow_sidebar(cx: &mut gpui::TestAppContext) {
    for mode in crate::config::LayoutMode::ALL
        .into_iter()
        .filter(|mode| mode.lists_workspaces())
    {
        let narrow = worktree_offset(cx, mode, SidebarOverrides::default(), 180.);
        let roomy = worktree_offset(cx, mode, SidebarOverrides::default(), 480.);
        assert!(narrow < roomy, "{mode}: {narrow} is not left of {roomy}");
    }
}

/// An indent the config file sets holds at every width.
#[gpui::test]
fn a_configured_indent_holds_at_every_width(cx: &mut gpui::TestAppContext) {
    let mode = crate::config::LayoutMode::default();
    let fixed = SidebarOverrides {
        indent: Some(24.),
        ..SidebarOverrides::default()
    };
    let narrow = worktree_offset(cx, mode, fixed, 180.);
    let roomy = worktree_offset(cx, mode, fixed, 480.);
    assert_eq!(narrow, roomy);
}

/// A roomy sidebar keeps each preset's steps; a narrow one shrinks them to
/// floors that still leave a worktree's guide room, and never below the
/// preset.
#[test]
fn fit_keeps_presets_when_roomy_and_floors_when_narrow() {
    for mode in crate::config::LayoutMode::ALL {
        let look = crate::sidebar::layout::for_mode(mode);
        let roomy = look.fit(480.).density;
        assert_eq!(roomy, look.density, "{mode}");
        let narrow = look.fit(crate::sidebar::SIDEBAR_LEAST).density;
        let guide = crate::sidebar::STATUS_WIDTH + narrow.gap;
        assert!(narrow.child_indent <= look.density.child_indent, "{mode}");
        assert!(
            narrow.child_indent > guide || look.density.child_indent <= guide,
            "{mode}: no room for the guide"
        );
        assert!(narrow.nest <= look.density.nest, "{mode}");
        assert!(narrow.card_indent <= look.density.card_indent, "{mode}");
    }
}
