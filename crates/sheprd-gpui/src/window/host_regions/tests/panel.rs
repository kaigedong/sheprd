use super::header_right::{panel_manifest, panel_text};
use super::*;
use gpui::{Entity, Render, size};

/// Draws the hosted main body with the right-hand panel beside it, at the
/// width the window asks for, as Moonframe's stock layout does.
struct HostedPanelShell {
    view: Entity<SheprdWindow>,
    mount_panel: bool,
}

impl Render for HostedPanelShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sizes = self.view.read(cx).region_sizes(window);
        let panel = self.mount_panel.then(|| {
            self.view
                .update(cx, |view, cx| view.render_region(Region::Panel, window, cx))
        });
        div()
            .size_full()
            .flex()
            .child(div().flex_1().min_w_0().h_full().child(self.view.clone()))
            .when_some(panel, |row, panel| {
                row.child(div().w(px(sizes.panel)).h_full().flex_none().child(panel))
            })
    }
}

fn shell(cx: &mut TestAppContext) -> (Entity<HostedPanelShell>, &mut VisualTestContext) {
    let (shell, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = crate::sidebar::layout_tests::fixture_window(window, cx);
            view.hosted = true;
            view.mods.insert_drawn(
                panel_manifest("demo-panel", "Session"),
                Some(panel_text("TODO")),
            );
            view.update_mod_panel();
            view
        });
        HostedPanelShell {
            view,
            mount_panel: true,
        }
    });
    cx.simulate_resize(size(px(1200.), px(780.)));
    (shell, cx)
}

fn draw(shell: &Entity<HostedPanelShell>, cx: &mut VisualTestContext) {
    shell.update(cx, |_, cx| cx.notify());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

#[gpui::test]
fn a_hosted_panel_sits_beside_the_body_not_in_it(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    let view = shell.read_with(cx, |shell, _| shell.view.clone());
    draw(&shell, cx);
    draw(&shell, cx);
    assert!(view.read_with(cx, |view, _| view.hosted_panel));

    let sizes = cx.update(|window, cx| view.read(cx).region_sizes(window));
    // The title bar's end no longer makes room: the panel is beside the body.
    assert_eq!(sizes.header_right, 0.);
    assert!(sizes.panel >= 160., "got {}", sizes.panel);

    let panel = cx.debug_bounds("mod-panel").unwrap();
    let body = cx.debug_bounds("window-body").unwrap();
    assert!(
        (f32::from(panel.size.width) - sizes.panel).abs() < 1.,
        "panel {:?} vs size {}",
        panel.size.width,
        sizes.panel
    );
    assert!(
        body.right() <= panel.left() + px(1.),
        "{body:?} overlaps {panel:?}"
    );
    assert!((panel.right() - px(1200.)).abs() < px(1.));
    assert!(cx.debug_bounds("mod-panel-demo-panel-header").is_some());

    // Zen mode keeps the terminals alone, whoever draws the panel.
    view.update_in(cx, |view, window, cx| {
        view.command(crate::Command::ToggleZenMode, window, cx);
        assert_eq!(view.region_sizes(window).panel, 0.);
    });
    draw(&shell, cx);
    assert!(cx.debug_bounds("mod-panel").is_none());
}

#[gpui::test]
fn removing_the_panel_region_restores_the_body_panel(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    let view = shell.read_with(cx, |shell, _| shell.view.clone());
    draw(&shell, cx);
    assert!(view.read_with(cx, |view, _| view.hosted_panel));

    // A reloaded layout without `ui.mount "panel"` gets the body's own panel
    // back, and the title bar's end makes room for it again.
    shell.update(cx, |shell, _| shell.mount_panel = false);
    draw(&shell, cx);
    assert!(!view.read_with(cx, |view, _| view.hosted_panel));
    draw(&shell, cx);
    let sizes = cx.update(|window, cx| view.read(cx).region_sizes(window));
    assert!(sizes.header_right >= 160., "got {}", sizes.header_right);
    let panel = cx.debug_bounds("mod-panel").unwrap();
    let body = cx.debug_bounds("window-body").unwrap();
    assert!(panel.left() >= body.left() && panel.right() <= body.right() + px(1.));

    shell.update(cx, |shell, _| shell.mount_panel = true);
    draw(&shell, cx);
    assert!(view.read_with(cx, |view, _| view.hosted_panel));
}

/// Escape returns the keyboard to the terminal from the hosted panel, which
/// sits outside the main body's own key handling.
#[gpui::test]
fn escape_leaves_the_hosted_panel(cx: &mut TestAppContext) {
    use crate::window::chrome_focus::Region as Chrome;
    let (shell, cx) = shell(cx);
    let view = shell.read_with(cx, |shell, _| shell.view.clone());
    // Focus events reach listeners only in the active window.
    cx.update(|window, _| window.activate_window());
    draw(&shell, cx);
    view.update(cx, |view, _| view.chrome_region = Some(Chrome::ModPanel));
    draw(&shell, cx);
    // The region's first stop takes focus on the next frame, which the test
    // window does not run; move it here, as the classic panel's test does.
    cx.update(|window, cx| window.focus_next(cx));
    draw(&shell, cx);
    let focused = |view: &Entity<SheprdWindow>, cx: &mut VisualTestContext| {
        cx.update(|window, cx| view.read(cx).focus.is_focused(window))
    };
    assert!(!focused(&view, cx), "a panel control holds the keyboard");
    assert_eq!(
        view.read_with(cx, |view, _| view.chrome_region),
        Some(Chrome::ModPanel)
    );

    let keystroke = crate::keymap::parse_keystroke("escape").unwrap();
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    draw(&shell, cx);
    assert_eq!(view.read_with(cx, |view, _| view.chrome_region), None);
    assert!(focused(&view, cx), "Escape gives the terminal the keyboard");
}
