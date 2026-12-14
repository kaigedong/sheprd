//! Paint-phase probes shared by the headless layout and native full-window tests.
//! Headless NoopTextSystem ignores font-run lengths, so only the native smoke
//! test can catch GPUI's stale truncation runs. Keep headless checks for geometry.
#![allow(clippy::unwrap_used)]
use crate::SheprdWindow;
use anyhow::{Context as _, Result, ensure};
use gpui::{
    App, Bounds, ElementId, Global, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    SharedString, TextLayout, Window, prelude::*, px,
};
#[cfg(test)]
use gpui::{ArenaClearNeeded, Entity, Modifiers, point, size};
#[cfg(test)]
use sheprd_client::ConnectTarget;
use sheprd_client::protocol::*;
#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
mod agent_groups;
#[cfg(test)]
mod agent_menu;
#[cfg(test)]
mod agent_row_rescroll;
#[cfg(test)]
mod agent_rows;
#[cfg(test)]
mod agents_header;
#[cfg(all(test, feature = "coder"))]
mod coder_dialog;
#[cfg(test)]
mod configured_rows;
#[cfg(test)]
mod core_agents;
#[cfg(test)]
mod device_footer;
#[cfg(test)]
mod device_footer_setting;
#[cfg(test)]
mod device_multi_select;
#[cfg(all(test, feature = "azure"))]
mod device_removing;
#[cfg(test)]
mod device_sessions_unfold;
#[cfg(test)]
mod device_tag_groups;
#[cfg(test)]
mod device_tag_pause;
#[cfg(test)]
mod devices_layout;
#[cfg(test)]
mod disk_line;
#[cfg(test)]
mod dormant_rows;
#[cfg(test)]
mod drafted_agents;
#[cfg(test)]
mod elastic_indent;
#[cfg(test)]
mod favorite_agents;
#[cfg(test)]
mod fixture_window;
#[cfg(test)]
mod fold_all_hosts;
#[cfg(test)]
mod gpu_line;
#[cfg(test)]
mod host_agents;
#[cfg(test)]
mod host_groups;
#[cfg(test)]
mod host_nesting;
#[cfg(test)]
mod host_origin;
#[cfg(test)]
mod host_wash;
#[cfg(test)]
mod hub_worktree_depth;
#[cfg(test)]
mod layouts;
#[cfg(test)]
mod listening_ports;
#[cfg(test)]
mod local_counts_chip;
#[cfg(test)]
mod mark_sizes;
#[cfg(test)]
mod merged_hosts;
#[cfg(test)]
mod minimal_pull_requests;
#[cfg(test)]
mod mod_places;
#[cfg(test)]
mod monitor_rows;
#[cfg(test)]
mod mutes;
#[cfg(test)]
mod nested_agent_tab_names;
#[cfg(test)]
mod nested_agents;
#[cfg(test)]
mod nested_tab_reorder;
#[cfg(test)]
mod older_rows;
#[cfg(test)]
mod other_device_prs;
#[cfg(test)]
mod palette;
#[cfg(test)]
mod palette_header;
#[cfg(test)]
mod pane_names;
#[cfg(test)]
mod picker_scroll;
#[cfg(test)]
mod plain_folder_icon;
#[cfg(test)]
mod probe_bar;
#[cfg(test)]
mod probe_scale;
#[cfg(test)]
mod probes;
#[cfg(test)]
mod repository_icons;
#[cfg(test)]
mod resize_grip;
#[cfg(test)]
mod row_drag;
#[cfg(test)]
mod rtl_layouts;
#[cfg(test)]
mod search;
#[cfg(test)]
mod selection_scroll;
#[cfg(test)]
mod shared_checkout_popover;
#[cfg(test)]
mod short_list_scroll;
#[cfg(test)]
mod sidebar_cache;
#[cfg(test)]
mod space_origin;
#[cfg(test)]
mod space_picks;
#[cfg(test)]
mod space_progress;
#[cfg(test)]
mod spacing_overrides;
#[cfg(test)]
mod split_pane;
#[cfg(test)]
mod status_bar;
#[cfg(test)]
mod status_icons;
#[cfg(test)]
mod sticky_hosts;
#[cfg(test)]
mod superset_badges;
#[cfg(test)]
mod superset_dots;
#[cfg(test)]
mod superset_pull_requests;
#[cfg(test)]
mod text_width;
#[cfg(test)]
mod unread_agents;
#[cfg(test)]
mod update_download_caption;
#[cfg(test)]
mod update_notes;
#[cfg(test)]
mod update_notes_scrollbar;
#[cfg(test)]
mod update_panel;
#[cfg(test)]
mod upstream;
#[cfg(test)]
mod workspace_click_hover;
#[cfg(test)]
mod workspace_double_click;
#[cfg(test)]
mod workspace_menu;
#[cfg(test)]
mod workspace_menu_name;
#[cfg(test)]
mod worktree_identity;
#[cfg(test)]
mod worktree_note_trunk;
#[cfg(test)]
mod worktree_notes;
#[cfg(test)]
mod worktree_rows;

#[derive(Default)]
struct TextProbes(std::collections::BTreeMap<String, (Bounds<Pixels>, String, Pixels)>);
impl Global for TextProbes {}

#[cfg(test)]
#[derive(Default)]
struct TextColors(std::collections::BTreeMap<String, gpui::Hsla>);
#[cfg(test)]
impl Global for TextColors {}

/// The native driver has no VisualTestContext to look up the icon button.
#[derive(Default)]
pub(crate) struct AccountClose(pub Option<Bounds<Pixels>>);
impl Global for AccountClose {}

#[derive(Default)]
pub(crate) struct PaintedProbes(
    pub std::collections::BTreeMap<String, PaintedText>,
    Option<anyhow::Error>,
);
impl Global for PaintedProbes {}

impl PaintedProbes {
    fn record(&mut self, text: String, result: Result<PaintedText>) {
        match result {
            Ok(probe) => {
                self.0.entry(text).or_insert(probe);
            }
            Err(error) if self.1.is_none() => {
                let error = error.context(format!("native paint probe {text:?}"));
                eprintln!("SIDEBAR native paint FAIL: {error:#}");
                self.1 = Some(error);
            }
            Err(_) => {}
        }
    }

    // Retain the first failure even when a later frame clears the paint cache.
    // The smoke driver consumes it before reporting success, outside paint/FFI.
    pub(crate) fn check(&mut self) -> Result<()> {
        self.1.take().map_or(Ok(()), Err)
    }
}

#[derive(Default)]
pub(crate) struct VerifyChildGeometry(pub bool);
impl Global for VerifyChildGeometry {}

#[derive(Debug)]
#[cfg_attr(not(feature = "integration-test"), allow(dead_code))]
pub(crate) struct PaintedText {
    pub bounds: Bounds<Pixels>,
    pub mask: Bounds<Pixels>,
    pub cached: String,
    pub glyph_text: String,
    pub width: Pixels,
    pub clipped: bool,
}

// Delegate every phase to the production SharedString element. Native checks
// inspect the glyph stream used by paint, not just the cached backing string.
pub(crate) struct ProbeText(pub SharedString);

impl Element for ProbeText {
    type RequestLayoutState = TextLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, TextLayout) {
        self.0.request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut TextLayout,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0.prepaint(id, inspector_id, bounds, state, window, cx);
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut TextLayout,
        prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0
            .paint(id, inspector_id, bounds, state, prepaint, window, cx);
        let Some(line) = state.line_layout_for_index(0) else {
            if cx.has_global::<PaintedProbes>() {
                cx.default_global::<PaintedProbes>().record(
                    self.0.to_string(),
                    Err(anyhow::anyhow!("missing first text line")),
                );
            }
            return;
        };
        let width = line.unwrapped_layout.width;
        cx.default_global::<TextProbes>().0.insert(
            self.0.to_string(),
            (state.bounds(), state.wrapped_text(), width),
        );
        #[cfg(test)]
        cx.default_global::<TextColors>()
            .0
            .insert(self.0.to_string(), window.text_style().color);
        if !cx.has_global::<PaintedProbes>() {
            return;
        }
        let result = self.inspect(bounds, state, window, cx);
        cx.default_global::<PaintedProbes>()
            .record(self.0.to_string(), result);
    }
}

impl ProbeText {
    fn inspect(
        &self,
        bounds: Bounds<Pixels>,
        state: &TextLayout,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<PaintedText> {
        // Inspect the actual native glyph stream consumed by WrappedLine::paint.
        // Its backing string can be longer than the shaped font runs (GPUI 0.2.2).
        let line = state
            .line_layout_for_index(0)
            .context("missing first text line")?;
        let layout = &line.unwrapped_layout;
        let text = state.text();
        let mask = window.content_mask().bounds;
        let mut glyph_text = String::new();
        let mut clipped = !line.wrap_boundaries.is_empty();
        let baseline = bounds.origin.y
            + (state.line_height() - layout.ascent - layout.descent) / 2.
            + layout.ascent;
        for run in &layout.runs {
            for glyph in &run.glyphs {
                let ch = text
                    .get(glyph.index..)
                    .and_then(|text| text.chars().next())
                    .with_context(|| format!("invalid glyph source index {}", glyph.index))?;
                let ink = cx
                    .text_system()
                    .typographic_bounds(run.font_id, layout.font_size, ch)?;
                let left = bounds.origin.x + glyph.position.x + ink.origin.x;
                let right = left + ink.size.width;
                let top = baseline + glyph.position.y - ink.bottom();
                let bottom = top + ink.size.height;
                if ink.size.width > px(0.) && ink.size.height > px(0.) {
                    clipped |= left < mask.left()
                        || right > mask.right()
                        || top < mask.top()
                        || bottom > mask.bottom();
                }
                // Resolve the ID independently, not merely its cached source index.
                let expected = window.text_system().shape_line(
                    ch.to_string().into(),
                    layout.font_size,
                    &[window.text_style().to_run(ch.len_utf8())],
                    None,
                );
                let expected = expected
                    .runs
                    .first()
                    .and_then(|run| run.glyphs.first())
                    .context("independent glyph shaping produced no glyph")?;
                ensure!(
                    expected.id == glyph.id,
                    "painted glyph ID for {ch:?}: actual {:?}, expected {:?}",
                    glyph.id,
                    expected.id
                );
                glyph_text.push(ch);
            }
        }
        let probe = PaintedText {
            bounds,
            mask,
            cached: state.wrapped_text(),
            glyph_text,
            width: layout.width,
            clipped,
        };
        // These extra fixture rows leave the original smoke/performance labels
        // untouched. Check their native glyphs whenever the whole row is visible.
        if cx.default_global::<VerifyChildGeometry>().0
            && matches!(
                self.0.as_ref(),
                "sidebar-child" | "sidebar-child-with-a-long-readable-branch-name"
            )
            && bounds.top() >= mask.top()
            && bounds.bottom() <= mask.bottom()
            // The expected column assumes the window leaves the default
            // sidebar width alone. A frame painted mid-resize, such as the
            // return from a 320px check, can narrow it.
            && super::sidebar_width(None, f32::from(window.viewport_size().width))
                == super::SIDEBAR_WIDTH
        {
            // The activity bar, when shown, puts the sidebar beside it.
            let (mode, bar) = window
                .root::<SheprdWindow>()
                .flatten()
                .map(|view| {
                    let view = view.read(cx);
                    let bar = if view.activity_bar_shown() {
                        super::activity::BAR_WIDTH
                    } else {
                        0.
                    };
                    (view.config.layout.mode, bar)
                })
                .unwrap_or_default();
            probe.verify_child(&self.0, mode, bar, window.scale_factor())?;
            eprintln!("SIDEBAR child verified: {}", probe.glyph_text);
        }
        Ok(probe)
    }
}

/// Whether a painted edge or width is within one device pixel of its logical
/// value. Layout snaps edges to device pixels (`scale` per logical pixel), so
/// at a fractional scale such as Windows' default 150% a column may land a
/// fraction of a logical pixel from where it was laid out.
pub(crate) fn within_device_pixel(actual: Pixels, expected: Pixels, scale: f32) -> bool {
    (actual - expected).abs() < px(1. / scale.max(1.))
}

impl PaintedText {
    /// Truncation keeps the longest prefix that fits beside the ellipsis. The
    /// next glyph need not fit, so the fixture allows one glyph plus an ellipsis
    /// of unused room, just as its child-row checks do.
    pub(crate) fn fills_truncated_column(&self) -> bool {
        self.glyph_text.ends_with('\u{2026}') && self.width > self.bounds.size.width - px(16.)
    }

    /// `bar` is the width of the activity bar left of the sidebar, if any;
    /// `scale` is the window's device pixels per logical pixel; see
    /// [`within_device_pixel`].
    fn verify_child(
        &self,
        input: &str,
        mode: crate::config::LayoutMode,
        bar: f32,
        scale: f32,
    ) -> Result<()> {
        let near = |actual, expected| within_device_pixel(actual, expected, scale);
        let look = super::layout::for_mode(mode).fit(super::SIDEBAR_WIDTH);
        let layout = look.density;
        // Menu labels share text keys, and retained paint probes can still
        // describe the previous layout. Compute the sidebar column directly.
        // The child row draws no fold chevron, so its label also takes the
        // chevron's column.
        let left =
            px(bar + look.content_x() + layout.child_indent() + super::STATUS_WIDTH + layout.gap());
        // A worktree group's member draws no chevron, so its name also
        // takes the arrow column.
        let width = px(look.content_width(super::SIDEBAR_WIDTH)
            - super::STATUS_WIDTH
            - layout.gap()
            - layout.child_indent());
        ensure!(
            near(self.bounds.left(), left),
            "child label left: actual {:?}, expected {left:?}",
            self.bounds.left()
        );
        ensure!(
            near(self.bounds.size.width, width),
            "child label width: actual {:?}, expected {width:?}",
            self.bounds.size.width
        );
        ensure!(
            self.mask.size.width == self.bounds.size.width,
            "child mask width: actual {:?}, expected {:?}",
            self.mask.size.width,
            self.bounds.size.width
        );
        ensure!(
            self.glyph_text == self.cached,
            "child glyphs {:?} differ from cached text {:?}",
            self.glyph_text,
            self.cached
        );
        ensure!(!self.clipped, "child glyphs clipped: {}", self.glyph_text);
        if input == "sidebar-child" {
            ensure!(
                self.glyph_text == input,
                "short child label changed: {:?}",
                self.glyph_text
            );
        } else {
            ensure!(
                self.glyph_text.starts_with("sidebar-child")
                    && self.glyph_text.ends_with('\u{2026}'),
                "long child label did not truncate correctly: {:?}",
                self.glyph_text
            );
            // GPUI keeps the longest prefix that fits beside the ellipsis
            // and drops the glyph that would not, so a correct truncation
            // can fall one glyph plus the ellipsis short. Segoe UI on Windows
            // leaves 13px where macOS's system font left under 12.
            ensure!(
                self.fills_truncated_column(),
                "child glyph width {:?} did not fill label width {:?}",
                self.width,
                self.bounds.size.width
            );
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) struct SidebarFixture(pub(crate) Entity<SheprdWindow>);

#[cfg(test)]
impl Render for SidebarFixture {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

/// Render the actual status bar without the unrelated terminal canvas.
#[cfg(test)]
struct StatusBarFixture(Entity<SheprdWindow>);

#[cfg(test)]
impl Render for StatusBarFixture {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0
            .update(cx, |view, cx| view.render_status_bar(window, cx))
    }
}

#[cfg(test)]
pub(crate) fn status_bar_fixture(
    cx: &mut gpui::TestAppContext,
) -> (Entity<SheprdWindow>, &mut gpui::VisualTestContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| fixture_window(window, cx));
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        StatusBarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    (view, cx)
}

#[cfg(test)]
pub(crate) fn assert_operation_status_visible(
    view: &Entity<SheprdWindow>,
    cx: &mut gpui::VisualTestContext,
) {
    if cx.debug_bounds("tab-operation-status").is_some() {
        return;
    }
    let connection_status_drawn = cx.debug_bounds("connection-status").is_some();
    let detail = cx.update(|_, cx| {
        let view = view.read(cx);
        format!(
            "local_error={:?}, connection_message={:?}, script_slot_status={:?}, live_status={:?}, live_error={:?}, status_bar_visible={}, zen_layout={}, connection_status_drawn={connection_status_drawn}",
            view.local_error,
            view.connection_message(),
            view.script_slot_status(),
            view.live.status,
            view.live.error,
            view.status_bar_visible,
            view.zen_layout(),
        )
    });
    panic!("tab-operation-status missing: {detail}");
}

pub(crate) const REPO_KEY: &str = if cfg!(windows) {
    "C:/fixture/agent-launcher/.git"
} else {
    "/fixture/agent-launcher/.git"
};

pub(crate) fn snapshot(workspace_count: usize) -> ClientShellSnapshot {
    snapshot_with_repo_key(workspace_count, REPO_KEY)
}

/// A second enabled device for multi-host sidebar fixtures.
#[cfg(test)]
pub(crate) fn fixture_remote() -> crate::endpoint::Endpoint {
    crate::endpoint::Endpoint::new(
        "ssh:test".into(),
        "Remote".into(),
        ConnectTarget::Ssh {
            target: "unused".into(),
            session: "default".into(),
        },
        true,
    )
}

/// SSH fixtures describe the POSIX host, not the platform running the test.
#[cfg(test)]
pub(crate) fn ssh_snapshot(workspace_count: usize) -> ClientShellSnapshot {
    snapshot_with_repo_key(workspace_count, "/fixture/agent-launcher/.git")
}

fn snapshot_with_repo_key(workspace_count: usize, repo_key: &str) -> ClientShellSnapshot {
    serde_json::from_value(serde_json::json!({
        "boot_id": "layout-test", "revision": 1,
        "update_install_command": "", "latest_release_notes_available": false,
        "integration_updates_available": false, "worktree_directory": "",
        "tab_bar_right": [], "tab_bar_right_separator": "", "agent_order": [],
        // A workspace always has at least one tab; two here so the agents panel
        // has a tab label to show, as it does against a live daemon.
        "tabs": (0..2).map(|i| serde_json::json!({
            "tab_id": format!("t{i}"), "workspace_id": "w0", "number": i + 1,
            "label": format!("tab {}", i + 1), "custom_label": false,
            "zoomed": false, "focused": i == 0, "agent_status": "working"
        })).collect::<Vec<_>>(),
        "panes": [], "commands": [],
        "workspaces": (0..workspace_count).map(|i| serde_json::json!({
            "workspace_id": format!("w{i}"), "active_tab_id": "t0",
            // The main checkout's shell stands in its repository, as Herdr opens it.
            "new_workspace_cwd": if i == 3 { repo_key.trim_end_matches("/.git") } else { "/tmp" },
            "number": i + 1,
            "label": match i { 0 => "herdr", 1 => "herdr-gpui-sidebar-rendering-regression-investigation", 3..=5 => "agent-launcher", _ => "another workspace" },
            "custom_label": false,
            "branch": match i { 0 => "main", 2 => "1256789", 3 => "develop", 4 => "worktree/sidebar-child", 5 => "worktree/sidebar-child-with-a-long-readable-branch-name", _ => "fix/sidebar-label-width-and-overflow-regression" },
            "worktree": if (3..=5).contains(&i) { serde_json::json!({
                "key": repo_key, "label": "agent-launcher", "is_linked_worktree": i != 3
            }) } else { serde_json::Value::Null },
            "tokens": [], "focused": i == 0, "agent_status": "working"
        })).collect::<Vec<_>>(),
        "agents": (["review", "Investigate sidebar rendering and verify long agent labels"].into_iter().enumerate().map(|(i, name)| serde_json::json!({
            "pane_id": format!("p{i}"), "workspace_id": if i == 0 { "w0" } else { "w1" },
            "tab_id": if i == 0 { "t0" } else { "none" },
            "name": name, "display_agent": if i == 0 { "Claude Code" } else { "agent" }, "agent": "claude",
            "agent_status": "working", "state_change_seq": 0, "state_labels": [],
            "tokens": [], "focused": false
        })).collect::<Vec<_>>())
    })).unwrap()
}

#[cfg(test)]
/// Draw one preview state in a freshly opened panel and return its bounds.
pub(crate) fn draw_update_state(
    cx: &mut gpui::VisualTestContext,
    view: &Entity<SheprdWindow>,
    state: &crate::updater::State,
) -> (Bounds<Pixels>, Option<Bounds<Pixels>>) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.update_window.present(Some(state.clone()));
            cx.notify();
        });
        full_draw(window, cx).clear(cx);
    });
    let panel = cx.debug_bounds("app-update-panel").unwrap();
    (panel, cx.debug_bounds("app-update-action"))
}

/// A frame that renders every view. The sidebar is a cached view, which GPUI
/// replays without recording debug bounds; these tests measure layout, so each
/// of their frames is a full one, as every frame was before the cache.
#[cfg(test)]
pub(crate) fn full_draw(window: &mut Window, cx: &mut App) -> ArenaClearNeeded {
    window.refresh();
    window.draw(cx)
}

/// Center the target where the scroll range allows. Menu and search heights
/// vary by desktop, so scrolling to either end can leave it outside the list.
#[cfg(test)]
pub(in crate::sidebar) fn reveal_in_spaces(
    view: &Entity<SheprdWindow>,
    cx: &mut gpui::VisualTestContext,
    selector: &'static str,
) -> Bounds<Pixels> {
    let list = cx.debug_bounds("spaces-scroll").unwrap();
    let target = cx.debug_bounds(selector).unwrap();
    let scroll = view.read_with(cx, |view, _| view.sidebar_scroll[0].clone());
    let offset = scroll.offset().y + list.center().y - target.center().y;
    scroll.set_offset(point(px(0.), offset));
    // The pinned header uses the previous frame's measurements.
    for _ in 0..2 {
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
    }
    let visible = cx.debug_bounds(selector).unwrap();
    assert!(
        visible.top() >= list.top() && visible.bottom() <= list.bottom(),
        "{selector} outside the list: {visible:?} in {list:?}"
    );
    visible
}

/// Send both halves of Enter. GPUI activates a focused button on release,
/// whereas simulate_keystrokes sends only the key-down event.
#[cfg(test)]
pub(crate) fn press_enter(cx: &mut gpui::VisualTestContext) {
    let enter = gpui::Keystroke::parse("enter").unwrap();
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: enter.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke: enter });
}

/// Lets `frames` display frames pass, `step` apart: each advances the clock,
/// runs the frame callbacks a moving mark waits on, and draws what they
/// invalidated, as the platform would.
#[cfg(test)]
pub(crate) fn run_frames(
    cx: &mut gpui::VisualTestContext,
    frames: usize,
    step: std::time::Duration,
) {
    for _ in 0..frames {
        cx.executor().advance_clock(step);
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
}

#[cfg(test)]
pub(crate) use fixture_window::fixture_window;
