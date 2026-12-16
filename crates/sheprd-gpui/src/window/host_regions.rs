//! The window in pieces, for a host that lays them out itself: each region
//! draws through the same methods as the whole window, so state and listeners
//! stay on `SheprdWindow`. The sizes a layout needs come from [`Sizes`], since
//! only this view knows them.

use super::SheprdWindow;
use crate::fonts::StyledFont as _;
use crate::session_model::Sessions;
use crate::sidebar::{ActivityPanel, BAR_WIDTH, SidebarMode};
use gpui::{AnyElement, AnyView, Context, Div, Empty, Window, div, prelude::*, px, rgb};

/// A piece of the window a host places.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    ActivityBar,
    /// Leaves a button slot above Settings for the Moonframe editor.
    ActivityBarWithEditor,
    Build,
    SidebarActions,
    Worktrees,
    /// Native workspaces list mounted beneath a Moonframe layout header that
    /// already draws the view switcher, grouping controls, and sidebar toggle.
    WorktreesHostedHeader,
    /// DeepSeek-style Antigravity (`agy acp`) workspace & session sidebar view.
    AntigravitySessions,
    /// Search and virtualized results inside the new worktree dialog.
    WorktreeListing,
    Agents,
    /// The device picker under the sidebar's lists, as the sidebar ends with
    /// it, while `[sidebar] device_footer` shows it.
    Devices,
    /// The row over the activity bar and sidebar: the traffic lights' room,
    /// and Back and Forward.
    Header,
    FullHeader,
    /// The in-window menu bar across the top of the window (Linux and Windows).
    MenuBar,
    /// Menus, toasts and what else draws over the window, in its coordinates,
    /// so the host paints it over the whole window, outside its layout. It takes
    /// no clicks of its own.
    Overlay,
    /// The right-hand panel beside the terminals: each mod's section placed
    /// there and the changed files, as the status bar holds mods' items.
    /// While a host mounts it, the main body leaves it out.
    Panel,
    Sidebar,
    /// The workspaces heading and sidebar toggle over the list or rail.
    SidebarTitle,
    StatusBar,
    /// What ends the title bar: the checkout's changes and branch, the
    /// account, and the details toggle. The tab strips leave its room free.
    TitleBar,
}

impl Region {
    /// Whether the region is part of what the classic window draws in its
    /// cached sidebar view, and so is reused until the window or the sidebar
    /// is notified rather than rebuilt on every frame (see `embed`).
    pub(crate) fn cached(self) -> bool {
        matches!(
            self,
            Self::ActivityBar
                | Self::ActivityBarWithEditor
                | Self::SidebarActions
                | Self::Worktrees
                | Self::WorktreesHostedHeader
                | Self::AntigravitySessions
                | Self::Agents
                | Self::Devices
                | Self::Sidebar
                | Self::SidebarTitle
        )
    }
}

/// The sizes the regions want, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    pub activity_bar: f32,
    pub build: f32,
    /// The device picker's height, or zero while it is hidden.
    pub devices: f32,
    pub header: f32,
    /// Room kept on the main view's right for the mod or changes panel, so
    /// the floated title bar end stays over the tab strip instead of covering it.
    pub header_right: f32,
    /// The width the right-hand panel takes while it opens, shows or closes,
    /// or zero while it is closed or covered; a host that mounts
    /// [`Region::Panel`] gives it this much.
    pub panel: f32,
    /// How far down the main view the tab strip starts: under the in-window
    /// menu bar, whose end carries the window controls, where it is shown.
    pub header_top: f32,
    pub full_header: bool,
    /// The window's height, which the left column's sections share.
    pub height: f32,
    /// The column holding the activity bar and sidebar.
    pub left: f32,
    /// The in-window menu bar's height across the top of the window, or zero
    /// when hidden, in Zen mode, or on macOS.
    pub menu_bar: f32,
    /// Whether the layout needs the complete sidebar (device tree, nested agents or rail).
    pub sidebar_region: bool,
    /// Zen mode leaves only the focused content.
    pub zen: bool,
    pub sidebar_title: f32,
    pub status_bar: f32,
    /// The title bar's end, as last drawn.
    pub titlebar: f32,
}

impl SheprdWindow {
    pub(crate) fn region_sizes(&self, window: &Window) -> Sizes {
        let width = f32::from(window.viewport_size().width);
        Sizes {
            activity_bar: if self.activity_bar_leads() {
                BAR_WIDTH
            } else {
                0.
            },
            build: if self.zen_layout() {
                0.
            } else if env!("HERDR_BUILD_WORKTREE") == "1" {
                crate::worktree_banner::HEIGHT + crate::demo::ui::height()
            } else {
                crate::demo::ui::height()
            },
            devices: if self.device_footer_shown() {
                crate::sidebar::DEVICE_FOOTER_HEIGHT
            } else {
                0.
            },
            header: crate::titlebar::HEIGHT,
            // The panel is the host's then, beside the main view, not in it.
            header_right: if self.hosted_panel {
                0.
            } else {
                self.mod_panel_inset(width)
            },
            header_top: if self.menu_bar_shown() && !self.zen_layout() && !self.hosted_menu_bar {
                self.application_bar_height(window)
            } else {
                0.
            },
            full_header: self.hosted_full_header == Some(true),
            height: f32::from(window.viewport_size().height),
            left: self.sidebar_column_width(width).unwrap_or(0.),
            menu_bar: if self.menu_bar_shown() && !self.zen_layout() {
                self.application_bar_height(window)
            } else {
                0.
            },
            panel: self.mod_panel_inset(width),
            sidebar_region: self.sidebar_mode() != SidebarMode::Expanded
                || !self.device_footer_shown()
                || self
                    .mods
                    .entries()
                    .any(|(_, entry)| entry.places().contains(&sheprd_mods::Place::Sidebar))
                || !self.config.layout.mode.lists_workspaces()
                || (self.config.show_agents
                    && self.config.agents_placement == crate::config::AgentsPlacement::Nested),
            zen: self.zen_layout(),
            sidebar_title: self.activity_title_height(),
            status_bar: if self.status_bar_visible && !self.zen_layout() {
                self.status_bar_height()
            } else {
                0.
            },
            titlebar: self.titlebar_width,
        }
    }

    /// Text in a region starts as it does at the window's root.
    fn region_root(&self) -> Div {
        div()
            .size_full()
            .bg(self.fill().ground())
            .min_h_0()
            .text_color(rgb(self.theme.foreground))
            .text_font(&self.config.ui)
            .text_size(px(self.config.ui.size))
    }

    pub(crate) fn render_region(
        &mut self,
        region: Region,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let content = self.region_content(region, window, cx);
        // A region sits outside the main body, whose root handles Tab and
        // Escape for the chrome regions (`chrome_focus_key`); without its own
        // listener, Escape would leave focus in a panel or bar it reached.
        div()
            .size_full()
            .capture_key_down(cx.listener(Self::suggestion_key))
            .capture_key_down(cx.listener(Self::chrome_focus_key))
            .child(content)
            .into_any_element()
    }

    fn region_content(
        &mut self,
        region: Region,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match region {
            Region::ActivityBar | Region::ActivityBarWithEditor if self.activity_bar_leads() => {
                self.region_root()
                    .child(self.activity_bar_with_slot(region == Region::ActivityBarWithEditor, cx))
                    .into_any_element()
            }
            // On the sidebar's fill, as the sidebar ends with it.
            Region::Devices if self.device_footer_shown() => self
                .sidebar_list_root()
                .child(self.render_device_footer(cx))
                .into_any_element(),
            Region::Worktrees | Region::WorktreesHostedHeader | Region::Agents => {
                let indicators = self.sidebar_view.read(cx).indicators();
                let width = self.expanded_sidebar_width(window);
                let root = self.sidebar_list_root().relative();
                if region == Region::Agents {
                    root.child(self.render_agent_section(indicators, width, window, cx))
                        .into_any_element()
                } else {
                    let hosted_header =
                        region == Region::WorktreesHostedHeader && self.activity_bar_leads();
                    let (list, drag) = self.sidebar_worktrees_with_header(
                        indicators,
                        width,
                        hosted_header,
                        window,
                        cx,
                    );
                    root.child(list).child(drag).into_any_element()
                }
            }
            Region::AntigravitySessions => self.render_antigravity_sessions_region(window, cx),
            Region::SidebarActions => self
                .sidebar_list_root()
                .child(self.sidebar_actions(cx))
                .into_any_element(),
            Region::Build if !self.zen_layout() => self
                .region_root()
                .children(self.render_worktree_banner())
                .into_any_element(),
            Region::FullHeader => self
                .region_root()
                .child(self.render_titlebar(window, cx))
                .into_any_element(),
            Region::Header => self
                .region_root()
                .child(self.sidebar_header(window, cx))
                .into_any_element(),
            Region::MenuBar => {
                self.note_hosted(Hosted::MenuBar, cx);
                if crate::menus::IN_WINDOW && !self.zen_layout() {
                    self.region_root()
                        .child(self.render_application_bar(window, cx))
                        .into_any_element()
                } else {
                    Empty.into_any_element()
                }
            }
            Region::WorktreeListing if self.luau_new_worktree_open() => {
                self.with_worktree(|this| {
                    if this.worktree_listing() {
                        this.render_hosted_worktree_listing(window, cx)
                    } else {
                        Empty.into_any_element()
                    }
                })
            }
            Region::Overlay => {
                // See-through: it only holds what draws over the window.
                let menu_bounds = self.menu.application_bar.content.clone();
                let root = div().size_full().relative().flex().flex_col().child(
                    gpui::canvas(move |bounds, _, _| menu_bounds.set(bounds), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                );
                let mut root = root.child(AnyView::from(self.mark_layer.clone()));
                self.append_overlays(&mut root, window, cx);
                root.into_any_element()
            }
            Region::Panel => {
                self.note_hosted(Hosted::Panel, cx);
                // An activity section or a mod app covers the body, and the
                // panel goes with it, as in the classic window.
                let slide = (self.activity_section().is_none() && self.mod_app().is_none())
                    .then(|| self.mod_panel_slide(window, cx))
                    .flatten();
                match slide {
                    Some(slide) => self
                        .region_root()
                        .flex()
                        .justify_end()
                        .child(slide)
                        .into_any_element(),
                    None => Empty.into_any_element(),
                }
            }
            Region::Sidebar => self.render_sidebar_region(window, cx),
            Region::SidebarTitle if self.activity_bar_leads() => self
                .region_root()
                .child(self.panel_title(ActivityPanel::Workspaces, window, cx))
                .into_any_element(),
            Region::StatusBar if self.status_bar_visible => self
                .region_root()
                .child(self.render_status_bar(window, cx))
                .into_any_element(),
            Region::TitleBar => self.render_titlebar_region(window, cx),
            _ => Empty.into_any_element(),
        }
    }

    /// The title bar's end at its own width, which it reports so the shell
    /// can size the region and the rightmost strip can leave it free.
    fn render_titlebar_region(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.entity().downgrade();
        let end = self.titlebar_end(window, cx).relative().child(
            gpui::canvas(
                move |bounds, _, cx| {
                    let width = f32::from(bounds.size.width).ceil();
                    let _ = view.update(cx, |this, cx| {
                        if this.titlebar_width != width {
                            this.titlebar_width = width;
                            cx.notify();
                        }
                    });
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );
        self.region_root()
            .bg(self.fill().panel(self.theme.surface))
            .flex()
            .items_center()
            .justify_end()
            .child(end)
            .into_any_element()
    }

    fn render_sidebar_region(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.activity_section().is_some() || self.mod_app().is_some() {
            return Empty.into_any_element();
        }
        let indicators = self.sidebar_view.read(cx).indicators();
        let sidebar = match self.sidebar_mode() {
            SidebarMode::Expanded => self.render_sidebar(indicators, window, cx),
            SidebarMode::Rail => self.render_rail(indicators, window, cx),
            SidebarMode::Hidden => return Empty.into_any_element(),
        };
        self.region_root()
            .flex()
            .flex_col()
            .when(self.activity_bar_leads(), |panel| {
                panel.child(self.panel_title(ActivityPanel::Workspaces, window, cx))
            })
            .child(div().flex().flex_1().min_h_0().child(sidebar))
            .into_any_element()
    }

    /// Notes that the host drew `Region::MenuBar` in the current frame.
    pub(crate) fn note_hosted_menu_bar(&mut self, cx: &mut Context<Self>) {
        self.note_hosted(Hosted::MenuBar, cx);
    }

    /// Notes that the host drew `region` in the current frame, so the main
    /// body leaves it to the host from now on.
    fn note_hosted(&mut self, region: Hosted, cx: &mut Context<Self>) {
        let (hosted, seen) = region.of(self);
        seen.set(true);
        if !*hosted {
            *hosted = true;
            cx.notify();
        }
    }

    /// Per-frame hosted sweeps: forget chats that left the screen, and clear
    /// `hosted_menu_bar` or `hosted_panel` if a reloaded layout stopped
    /// rendering `Region::MenuBar` or `Region::Panel`.
    pub(super) fn hosted_frame_sweeps(&self, cx: &mut Context<Self>) -> [AnyElement; 3] {
        [
            self.chat_turns_sweep(cx).into_any_element(),
            self.hosted_sweep(Hosted::MenuBar, cx).into_any_element(),
            self.hosted_sweep(Hosted::Panel, cx).into_any_element(),
        ]
    }

    fn hosted_sweep(&self, region: Hosted, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let seen = match region {
            Hosted::MenuBar => self.hosted_menu_bar_seen.clone(),
            Hosted::Panel => self.hosted_panel_seen.clone(),
        };
        let view = cx.entity().downgrade();
        gpui::canvas(
            |_, _, _| {},
            move |_, _, _, cx| {
                let mounted = seen.replace(false);
                let _ = view.update(cx, |this, cx| {
                    let (hosted, _) = region.of(this);
                    if *hosted != mounted {
                        *hosted = mounted;
                        cx.notify();
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    /// What draws over the window, last so it covers the rest of `root`.
    /// Append in place: moving a full `Div` through a builder chain keeps
    /// extra stack slots live while a dialog renders on Windows' UI thread.
    pub(super) fn append_overlays(
        &mut self,
        root: &mut impl ParentElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A layout's overlay region may draw before the window's own render
        // ticks the motion. Observe a popup that just opened or closed here,
        // or its first frame shows it settled and the next restarts its fade.
        self.tick_menu_appear(window);
        // The same foreground workspace as the sidebar, even when a kept
        // workspace hides the daemon's focus. Never light for a background agent.
        let sessions = self.sessions(self.selected_endpoint);
        let kept = self.kept_in_front();
        // Active semantic interaction cue temporarily overrides Edge Light tint.
        let cue_override = crate::agent_interactions::InteractionStore::try_global(cx)
            .and_then(|store| store.read(cx).active_edge_cue(std::time::Instant::now()));
        let rounded = cfg!(target_os = "macos") && !window.is_fullscreen();
        if let Some(cue) = cue_override {
            root.extend([super::edge_light::frame_for_cue(
                cue,
                self.config.edge_light,
                rounded,
            )]);
        } else if let Some(workspace) = sessions.keyed().find_map(|(keeper, session)| {
            session.workspace(Sessions::front_of(keeper, session, kept)?)
        }) {
            root.extend([super::edge_light::frame(
                workspace.status,
                self.config.edge_light,
                rounded,
            )]);
        }
        root.extend(self.render_tab_ghost(cx));
        root.extend(self.render_core_note(cx).map(IntoElement::into_any_element));
        root.extend(self.unanchored_suggestions(cx));
        root.extend(self.render_toasts(window, cx));
        root.extend(self.render_agent_interactions(window, cx));
        root.extend(self.render_file_transfer(window, cx));
        root.extend(self.render_menu_leaving(window, cx));
        // A custom Luau picker handles the sheet it opened.
        if self.menu.page.is_some() && !self.hosted_picker_open() {
            root.extend([self.render_menu(window, cx).into_any_element()]);
        }
        root.extend(self.render_tour(window, cx));
    }
}

/// A region the main body draws itself until a host mounts it.
#[derive(Clone, Copy)]
enum Hosted {
    MenuBar,
    Panel,
}

impl Hosted {
    /// Whether the host draws it, and whether it did this frame.
    fn of(self, view: &mut SheprdWindow) -> (&mut bool, &std::cell::Cell<bool>) {
        match self {
            Self::MenuBar => (&mut view.hosted_menu_bar, &view.hosted_menu_bar_seen),
            Self::Panel => (&mut view.hosted_panel, &view.hosted_panel_seen),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
