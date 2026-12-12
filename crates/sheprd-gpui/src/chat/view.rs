//! The chat view over a pane: a header, the entries on a timeline, what
//! waits on the user, the composer, and a rail with the plan and the files
//! the turn changed. Everything is drawn from the session and the bodies
//! prepared when entries changed; nothing here reads a socket. Program text
//! is untrusted and only ever drawn as text.

mod activity;
mod automations;
mod buttons;
pub(crate) use automations::chat_cwd;
mod composer;
mod copy;
mod credit;
pub(crate) mod diagram;
mod disclosure;
mod display;
mod earlier;
mod effects;
mod embeds;
mod entries;
mod files;
pub(super) mod guest;
mod history;
mod home;
mod jump;
mod layout;
mod live_screen;
mod loading;
mod luau;
mod machine;
mod next_steps;
#[cfg(feature = "integration-test")]
pub(super) use machine::seed_preview as seed_machine_preview;
#[cfg(test)]
pub(super) use machine::shown_for_test as machine_shown_for_test;
mod pane_menu;
mod panels;
mod pinned;
mod poll;
pub(crate) mod rail;
mod resume;
mod rich;
pub(crate) mod running;
mod scrollbar;
pub(crate) mod selection;
mod sent;
mod settings;
mod shortcuts;
pub(super) mod sign_in;
mod spoken;
mod summary;
mod text;
mod tool_pane;
mod uploads;
pub(crate) mod viewer;
mod widgets;
mod working;

pub(super) use settings::matching;
#[cfg(test)]
pub(super) use shortcuts::shortcut_mark;
mod visuals;

use crate::chat::chats::{ChatInput, ChatPane};
use crate::i18n::fl;
use crate::{
    SheprdWindow,
    config::{Theme, corners},
    fonts::StyledFont,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::Status;
use sheprd_client::protocol::{PaneSurfaceFrame, SurfaceRect};

/// Where a chat view goes: over a Herdr pane's cells, at their place on the
/// terminal canvas, or filling a herdr-core pane of the given size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Place {
    At(Bounds<Pixels>),
    Fill(Size<Pixels>),
}

impl Place {
    /// The box the view lays out in, for the parts whose shape follows its
    /// width.
    fn bounds(self) -> Bounds<Pixels> {
        match self {
            Self::At(bounds) => bounds,
            Self::Fill(size) => Bounds::new(Point::default(), size),
        }
    }
}

/// Where a pane's cells are, relative to the terminal canvas: the box the
/// chat view paints in and takes the pointer over, and that its composer
/// places the IME in.
pub(crate) fn pane_bounds(rect: SurfaceRect, cell_width: f32, cell_height: f32) -> Bounds<Pixels> {
    Bounds::new(
        point(
            px(f32::from(rect.x) * cell_width),
            px(f32::from(rect.y) * cell_height),
        ),
        size(
            px(f32::from(rect.width) * cell_width),
            px(f32::from(rect.height) * cell_height),
        ),
    )
}

/// Small text needs text contrast even when the theme's colored marks use 3:1.
fn text_ink(color: u32, background: u32) -> u32 {
    crate::contrast::ink_on_chrome(color, [background; 3], 4.5)
}

impl SheprdWindow {
    /// The configured reading width, or the entire available conversation
    /// area, less a host's ruler on either side.
    pub(super) fn chat_column(&self, content: impl IntoElement) -> Div {
        let width = self.config.chat.max_width;
        let ruler = self.chat_ruler().then_some(px(super::turns::MIN_GUTTER));
        div()
            .w_full()
            .flex()
            .justify_center()
            .when_some(ruler, Styled::px)
            .child(
                div()
                    .debug_selector(|| "chat-reading-column".into())
                    .w_full()
                    .min_w_0()
                    .when(width != 0, |column| column.max_w(px(f32::from(width))))
                    .child(content),
            )
    }

    /// Messages use the terminal's configured size and follow its zoom controls.
    pub(in crate::chat) fn chat_text_size(&self) -> f32 {
        self.config.terminal.size
    }

    /// Captions, hints, and labels beside the chat's prose: a step smaller,
    /// never below a readable floor.
    pub(in crate::chat) fn chat_small_text(&self) -> Pixels {
        px((self.chat_text_size() - 1.).max(10.))
    }

    /// A tool call's text: its command, files, and output. Smaller than
    /// the prose and muted, so the agent's answer reads first.
    pub(in crate::chat) fn chat_tool_text(&self) -> Pixels {
        px((self.chat_text_size() - 2.).max(10.))
    }

    /// The interface font at the chat's prose size, for its native fields.
    pub(in crate::chat) fn chat_font(&self) -> crate::config::FontConfig {
        crate::config::FontConfig {
            size: self.chat_text_size(),
            ..self.config.ui.clone()
        }
    }
}

/// The logo of the agent a chat runs, by its display name.
pub(super) fn agent_icon(agent: &str) -> &'static str {
    crate::icons::AgentIcon::from_identity(Some(agent.to_ascii_lowercase().as_str())).path()
}

/// Theme colors the view uses, by meaning.
pub(super) struct Hues {
    pub(super) blue: u32,
    pub(super) green: u32,
    pub(super) purple: u32,
    pub(super) red: u32,
    pub(super) yellow: u32,
}

impl Hues {
    pub(super) fn of(theme: &Theme) -> Self {
        Self {
            blue: theme.ink(theme.palette[4]),
            green: theme.ink(theme.palette[2]),
            purple: theme.ink(theme.palette[5]),
            red: theme.ink(theme.palette[1]),
            yellow: theme.ink(theme.palette[3]),
        }
    }
}

fn status_label(status: &Status) -> String {
    match status {
        Status::Starting => fl!("chat-status-starting"),
        Status::Idle => fl!("chat-status-idle"),
        Status::Working => fl!("chat-status-working"),
        Status::Failed { .. } => fl!("chat-status-failed"),
        Status::Exited { .. } => fl!("chat-status-exited"),
    }
}

/// The status, with how long the running turn has taken once it passes a
/// second.
pub(super) fn status_text(transcript: &sheprd_chat_protocol::Transcript) -> String {
    let label = status_label(&transcript.status);
    match transcript.turn {
        Some(turn) if transcript.status == Status::Working => {
            let elapsed = super::now_ms().saturating_sub(turn.started_ms);
            if elapsed < 1000 {
                return label;
            }
            fl!(
                "chat-status-elapsed",
                status = label,
                elapsed = super::text::duration(elapsed)
            )
        }
        _ => label,
    }
}

impl SheprdWindow {
    /// The chat views over the panes of the frame on screen. A popup covers
    /// the panes, so none are drawn under it.
    pub(crate) fn render_chats(
        &self,
        surface: Option<&PaneSurfaceFrame>,
        cx: &mut Context<Self>,
    ) -> Vec<crate::terminal::GridOverlay> {
        let Some(surface) = surface.filter(|surface| surface.popup.is_none()) else {
            return Vec::new();
        };
        let cell_height = self.config.terminal.line_height();
        surface
            .panes
            .iter()
            .flat_map(|pane| {
                if let Some(loading) = self.render_chat_loading(pane, surface, cx) {
                    return vec![loading];
                }
                let Some(chat) = self.chats.pane(&pane.pane_id) else {
                    return Vec::new();
                };
                if !chat.available() {
                    return Vec::new();
                }
                let bounds = pane_bounds(pane.inner_rect, self.cell_width, cell_height);
                if self.chats.raw(&pane.pane_id) {
                    return vec![crate::terminal::GridOverlay::top_bar(
                        bounds,
                        pane.inner_rect.y == 0,
                        self.render_chat_switch(&pane.pane_id, Place::At(bounds), cx),
                    )];
                }
                if let Some(layout) = self.chat_terminal_layout(pane, surface) {
                    let mut views = Vec::with_capacity(2);
                    if layout.conversation.height > 0 {
                        let conv_bounds =
                            pane_bounds(layout.conversation, self.cell_width, cell_height);
                        views.push(crate::terminal::GridOverlay::fill(
                            conv_bounds,
                            layout.conversation.y == 0,
                            self.render_chat(chat, Place::At(conv_bounds), cx),
                        ));
                    }
                    if layout.divider.height > 0 {
                        views.push(self.render_chat_terminal_bar(chat, layout, cx));
                    }
                    return views;
                }
                vec![crate::terminal::GridOverlay::fill(
                    bounds,
                    pane.inner_rect.y == 0,
                    self.render_chat(chat, Place::At(bounds), cx),
                )]
            })
            .collect()
    }

    /// The small button over a pane turned back to its terminal, which
    /// brings the chat view back.
    pub(super) fn render_chat_switch(
        &self,
        pane_id: &str,
        place: Place,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let pane = pane_id.to_owned();
        let row = match place {
            Place::At(_) => div().w_full(),
            Place::Fill(_) => div().absolute().top_0().left_0().right_0(),
        };
        row.flex()
            .justify_end()
            .p(px(6.))
            .child(
                div()
                    .id(SharedString::from(format!("chat-switch-{pane_id}")))
                    .debug_selector(|| "chat-switch".into())
                    .occlude()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(corners::CONTROL))
                    .border_1()
                    .border_color(rgb(theme.active))
                    .bg(rgb(theme.surface))
                    .text_color(rgb(theme.foreground))
                    .text_size(px(self.chat_text_size()))
                    .text_font(&self.config.ui)
                    .cursor_pointer()
                    .hover(|button| button.bg(rgb(theme.active)))
                    .child(
                        svg()
                            .path("icons/note.svg")
                            .size(px(12.))
                            .text_color(rgb(theme.foreground)),
                    )
                    .child(fl!("chat-show-chat"))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.set_chat_raw(&pane, false, window, cx);
                    })),
            )
            .into_any_element()
    }

    pub(super) fn render_chat(
        &self,
        chat: &ChatPane,
        place: Place,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let bounds = place.bounds();
        let rail_shows = self.chat_rail_shows(chat, bounds);
        let theme = &self.theme;
        let pane_id = chat.target.pane_id.clone();
        chat.text_geometry.begin_frame();
        chat.prepared.visuals.begin_frame();
        let home = chat.shows_home();
        let entries = if home {
            self.chat_home_heading().into_any_element()
        } else if chat.session.synced() && chat.session.transcript().entries.is_empty() {
            self.render_chat_empty(chat).into_any_element()
        } else {
            let pane_id = pane_id.clone();
            let entries = list(
                chat.list.clone(),
                cx.processor(move |this, index: usize, window, cx| {
                    let entry = this.render_chat_entry(&pane_id, index, cx);
                    this.load_queued_pages(&pane_id, window, cx);
                    entry
                }),
            )
            .flex_1()
            .min_h_0()
            .into_any_element();
            self.chat_scroll_area(chat, entries, cx).into_any_element()
        };
        let focus_pane = pane_id.clone();
        let key_pane = pane_id.clone();
        let capture_pane = pane_id.clone();
        let move_pane = pane_id.clone();
        let release_pane = pane_id.clone();
        let release_out_pane = pane_id.clone();
        let drop_pane = pane_id.clone();
        div()
            .id(SharedString::from(format!("chat-{pane_id}")))
            .debug_selector(|| "chat-view".into())
            .when_some(
                chat.read_only_focus
                    .as_ref()
                    .filter(|_| chat.input() == ChatInput::ReadOnly),
                |view, focus| view.track_focus(focus),
            )
            .map(|view| match place {
                Place::At(_) => view.relative().size_full(),
                Place::Fill(_) => view.absolute().inset_0(),
            })
            .occlude()
            .overflow_hidden()
            .flex()
            .flex_col()
            // A page in the panel shows from beneath the window's drawing
            // on macOS, so the chat's background paints around it.
            .when(!cfg!(target_os = "macos"), |view| {
                view.bg(rgb(theme.background))
            })
            // Files dragged over the chat become attachments when dropped. The
            // chat occludes the terminal's own drop handler, so it takes the
            // drop and routes it the same way.
            .drag_over::<ExternalPaths>({
                let wash = theme.primary_wash();
                move |style, _, _, _| style.bg(rgb(wash))
            })
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                match place {
                    Place::At(_) => this.drop_chat_files(&drop_pane, paths, window, cx),
                    // A herdr-core pane's chat is not in Herdr's surface, so
                    // its files go straight to it.
                    Place::Fill(_) => {
                        if paths.paths().is_empty() {
                            return;
                        }
                        cx.stop_propagation();
                        this.attach_chat_files(&drop_pane, paths.paths().to_vec(), window, cx);
                    }
                }
            }))
            .text_color(rgb(theme.foreground))
            .text_size(px(self.chat_text_size()))
            .text_font(&self.config.ui)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.focus_chat(&focus_pane, window, cx);
                }),
            )
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                this.move_chat_text(&move_pane, event, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.release_chat_text(&release_pane, cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.release_chat_text(&release_out_pane, cx);
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                this.chat_key_down(&key_pane, event, window, cx);
            }))
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                this.chat_capture_key(&capture_pane, event, window, cx);
            }))
            .capture_action(cx.listener({
                let pane = pane_id.clone();
                move |this, _: &crate::actions::Copy, window, cx| {
                    this.copy_chat_selection(&pane, window, cx);
                }
            }))
            .capture_action(cx.listener({
                let pane = pane_id.clone();
                move |this, _: &crate::actions::SelectAll, window, cx| {
                    this.chat_reader_key(&pane, &crate::actions::edit_key("a"), window, cx);
                }
            }))
            .capture_action(cx.listener({
                let pane = pane_id.clone();
                move |this, _: &crate::actions::Paste, window, cx| {
                    if this.chat_paste(&pane, window, cx) {
                        cx.stop_propagation();
                    }
                }
            }))
            .children(self.chat_ground())
            .children(self.chat_pages_check(chat))
            .child(self.render_chat_header(chat, rail::fits(bounds), cx))
            .children(self.render_chat_machine_unplaced(chat, cx))
            .children(self.render_chat_display_panel(chat, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when_some(
                        Self::chat_wizz_shake(chat, self.config.chat.wizz_shake, cx),
                        |view, (dx, dy)| view.relative().left(px(dx)).top(px(dy)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_h_0()
                                    .when_some(chat.text_focus.as_ref(), |view, focus| {
                                        view.track_focus(focus)
                                    })
                                    .child(entries)
                                    .children(self.chat_turns_probe(chat, cx))
                                    .children(self.render_chat_pinned(chat, cx))
                                    .children(self.render_chat_jump(chat, cx)),
                            )
                            .child(chat.glide.watch(
                                &chat.list,
                                !chat.selection.is_empty() || chat.selection.is_selecting(),
                            ))
                            .children(chat.tool_pane.live.map(|key| {
                                self.chat_column(self.render_tool_pane(chat, key, true, cx))
                            }))
                            .children(
                                self.render_chat_working(chat, rail_shows, cx)
                                    .map(|content| self.chat_column(content)),
                            )
                            .children(
                                self.render_chat_working_steps(chat)
                                    .map(|content| self.chat_column(content)),
                            )
                            .children(
                                self.render_chat_running_table(chat, rail_shows)
                                    .map(|content| self.chat_column(content)),
                            )
                            .children(
                                self.render_chat_sign_in(chat, cx)
                                    .map(|content| self.chat_column(content)),
                            )
                            .children(
                                self.render_chat_permissions(chat, cx)
                                    .into_iter()
                                    .map(|content| self.chat_column(content)),
                            )
                            .children(
                                self.render_chat_queue(chat, cx)
                                    .into_iter()
                                    .map(|content| self.chat_column(content)),
                            )
                            .children(
                                self.render_chat_completions(chat, cx)
                                    .map(|content| self.chat_column(content)),
                            )
                            .when(chat.input() != ChatInput::Terminal, |view| {
                                view.pb(self.backend_label_height())
                                    .child(self.chat_column(self.render_chat_composer(chat, cx)))
                                    .when(home, |view| view.child(self.chat_home_footer(chat, cx)))
                            }),
                    )
                    .children(self.render_chat_rail(chat, bounds, cx)),
            )
            .children(self.render_chat_screen(chat, cx))
            .children(self.render_chat_viewer(chat, bounds, cx))
            .children(self.render_chat_voice(chat, cx))
            .into_any_element()
    }

    /// What to do while a connected chat has no transcript entries yet.
    fn render_chat_empty(&self, chat: &ChatPane) -> Div {
        let theme = &self.theme;
        let transcript = chat.session.transcript();
        let (title, detail) = match &transcript.status {
            Status::Starting => (
                fl!("chat-empty-starting-title"),
                fl!("chat-empty-starting-hint"),
            ),
            Status::Working => (
                fl!("chat-empty-working-title"),
                fl!("chat-empty-working-hint"),
            ),
            Status::Failed { .. } | Status::Exited { .. } => {
                (fl!("chat-empty-ended-title"), fl!("chat-empty-ended-hint"))
            }
            _ => {
                let detail = match chat.input() {
                    ChatInput::Composer => fl!("chat-empty-prompt-hint"),
                    ChatInput::Terminal => fl!("chat-empty-terminal-hint"),
                    ChatInput::ReadOnly => fl!("chat-empty-read-only-hint"),
                };
                (fl!("chat-empty-title"), detail)
            }
        };

        div()
            .debug_selector(|| "chat-empty".into())
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .px(px(24.))
            .child(
                div()
                    .max_w(px(360.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        svg()
                            .path(agent_icon(chat.session.agent()))
                            .size(px(40.))
                            .text_color(rgb(theme.foreground)),
                    )
                    .child(
                        div()
                            .text_size(px(self.chat_text_size() + 4.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme.foreground))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(self.chat_small_text())
                            .text_color(rgb(theme.subtext()))
                            .text_center()
                            .child(detail),
                    ),
            )
    }

    /// The layout's sign that the agent is working on a turn, with what it
    /// left running said after it.
    fn render_chat_working(
        &self,
        chat: &ChatPane,
        rail_shows: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let open = chat.steps.is_open();
        let needs_input = self.chat_needs_input(chat);
        let working = working::Working::of_at(
            chat.session.transcript(),
            super::now_ms(),
            chat.session.last_activity_ms(),
        )
        .map(|working| working::Working { open, ..working })
        .map(|working| {
            if needs_input {
                working.waiting(chat.input())
            } else {
                working
            }
        });
        let row = layout::layout_for(self.config.chat.layout)
            .working(working.as_ref(), &self.chat_look())
            .map(|row| {
                if working.is_none() {
                    return row;
                }
                let pane = chat.target.pane_id.clone();
                row.cursor_pointer().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        if let Some(chat) = this.chats.pane_mut(&pane) {
                            let open = !chat.steps.is_open();
                            chat.steps.set(open, crate::motion::now(), false);
                        }
                        cx.notify();
                    }),
                )
            });
        self.render_chat_running_row(chat, row, working.is_none(), rail_shows, cx)
    }

    /// The chat's background where no page shows: on macOS, where a page
    /// lies beneath the window's drawing. Elsewhere the view paints its
    /// own background.
    fn chat_ground(&self) -> Option<AnyElement> {
        #[cfg(target_os = "macos")]
        return Some(
            crate::browser::ground_around_pages(
                rgb(self.theme.background).into(),
                self.browser.drawn_pages(),
            )
            .into_any_element(),
        );
        #[cfg(not(target_os = "macos"))]
        None
    }

    /// The check that asks for another frame when this chat's pages moved
    /// into or out of view; see [`super::page`].
    fn chat_pages_check(&self, chat: &ChatPane) -> Option<AnyElement> {
        if chat.pages.is_empty() {
            return None;
        }
        let pages = chat
            .pages
            .iter()
            .map(|page| (page.id, page.height))
            .collect();
        Some(
            self.chat_pages_settle(pages, self.chats.presented.clone())
                .into_any_element(),
        )
    }

    /// The terminal's background where no page shows, for the window's
    /// terminal area on macOS; see [`Self::chat_ground`].
    pub(crate) fn terminal_ground(&self, color: Hsla) -> Option<AnyElement> {
        #[cfg(target_os = "macos")]
        return Some(
            crate::browser::ground_around_pages(color, self.browser.drawn_pages())
                .into_any_element(),
        );
        #[cfg(not(target_os = "macos"))]
        {
            let _ = color;
            None
        }
    }

    /// Gives the chat's composer the keyboard and makes its pane Herdr's
    /// focused one.
    pub(in crate::chat) fn focus_chat(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.chats.pane(pane_id).map(ChatPane::input) == Some(ChatInput::Terminal) {
            self.focus_existing_chat_input(pane_id, window, cx);
            return;
        }
        self.note_input();
        let focus = self
            .chats
            .pane(pane_id)
            .and_then(|pane| pane.input_focus(cx));
        if let Some(focus) = focus {
            window.focus(&focus, cx);
        }
        self.focus_chat_surface(pane_id, cx);
        if let Some(pane) = self.chats.pane_mut(pane_id)
            && pane.menu.is_some()
        {
            let closing_shortcuts = pane.menu == Some(super::chats::Menu::Shortcuts);
            pane.menu = None;
            pane.menu_search = None;
            pane.shortcuts.set(false, crate::motion::now(), false);
            if closing_shortcuts {
                self.flush_chat_shortcut_uses(pane_id, cx);
            }
            cx.notify();
        }
    }

    pub(super) fn chat_pane_name(&self, chat: &ChatPane, cx: &App) -> Option<String> {
        match &chat.target.surface {
            crate::chat::Surface::Herdr => {
                let snapshot = self.live.snapshot.as_ref()?;
                let agent = snapshot
                    .agents
                    .iter()
                    .find(|agent| agent.pane_id == chat.target.pane_id)?;
                crate::sidebar::pane_name(agent, snapshot, chat.session.agent())
            }
            crate::chat::Surface::Core(terminal)
            | crate::chat::Surface::RemoteCore { terminal, .. } => {
                let tab = self.core_chat_tab(&chat.target.pane_id)?;
                let (name, _) = self.core_pane_label(tab, terminal, cx);
                let name = crate::notifications::safe_text(&name, 160);
                let name = name.trim();
                (!name.is_empty() && name != chat.session.agent().trim()).then(|| name.to_owned())
            }
        }
    }

    /// The agent and its status, Stop while a turn runs, and the buttons
    /// for the layout, the rail, and the terminal. `rail_fits` says whether the pane is
    /// wide enough to show the rail at all.
    fn render_chat_header(&self, chat: &ChatPane, rail_fits: bool, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let transcript = chat.session.transcript();
        let status = &transcript.status;
        let state = activity::State::of(transcript, self.chat_needs_input(chat));
        let pane_id = chat.target.pane_id.clone();
        let menu_pane = pane_id.clone();
        let button = |id: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .h(px(22.))
                .rounded(px(corners::CONTROL))
                .cursor_pointer()
                .hover(|button| button.bg(rgb(theme.active)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let watching = (transcript.clients > 1).then(|| {
            div()
                .flex_none()
                .text_color(rgb(theme.subtext()))
                .child(fl!("chat-watching", count = transcript.clients))
        });
        let reconnecting = (!chat.attached()).then(|| {
            if chat.syncing() {
                let spin_id = ElementId::Name(format!("chat-syncing-spin-{pane_id}").into());
                div()
                    .debug_selector(|| "chat-syncing".into())
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_color(rgb(theme.subtext()))
                    .child(
                        svg()
                            .path("icons/refresh.svg")
                            .size(px(11.))
                            .flex_none()
                            .text_color(rgb(theme.subtext()))
                            .with_animation(
                                spin_id,
                                Animation::new(crate::motion::duration(
                                    std::time::Duration::from_millis(900),
                                ))
                                .repeat(),
                                |icon, delta| {
                                    icon.with_transformation(Transformation::rotate(percentage(
                                        delta,
                                    )))
                                },
                            ),
                    )
                    .child(fl!("chat-syncing"))
            } else {
                div()
                    .debug_selector(|| "chat-reconnecting".into())
                    .flex_none()
                    .text_color(rgb(hues.yellow))
                    .child(fl!("chat-reconnecting"))
            }
        });
        let share = chat.attached().then(|| {
            let target = chat.target.clone();
            let share_key = crate::remote::share_pane_key(&target);
            let agent = chat.session.agent().to_owned();
            let sharing = crate::remote::Supervisor::is_pane_shared(&share_key, cx);
            let viewers = crate::remote::Supervisor::pane_viewers(&share_key, cx).unwrap_or(0);
            let ink = if sharing {
                crate::menu::accent(theme)
            } else {
                rgb(theme.subtext())
            };
            button("chat-share")
                .when(sharing, |btn| btn.bg(rgb(theme.active)))
                .text_color(ink)
                .child(
                    svg()
                        .path("icons/external.svg")
                        .size(px(12.))
                        .text_color(ink),
                )
                .child(match (sharing, viewers) {
                    (true, 0) => fl!("chat-sharing"),
                    (true, count) => fl!("chat-sharing-watching", count = count),
                    (false, _) => fl!("chat-share"),
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_share_session_for(&target, agent.clone(), window, cx);
                }))
        });
        let layout = {
            let current = self.config.chat.layout;
            button("chat-layout")
                .text_color(rgb(theme.subtext()))
                .child(current.label())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.step_chat_layout(cx);
                }))
        };
        // Without a composer to carry the meter, the header does, where
        // there is room for it.
        let usage = (rail_fits && (chat.input() != ChatInput::Composer))
            .then(|| self.render_chat_usage(chat))
            .flatten();
        let rail = self.render_chat_rail_controls(chat, rail_fits, cx);
        let terminal = {
            let pane_id = pane_id.clone();
            button("chat-terminal")
                .child(
                    svg()
                        .path("icons/terminal.svg")
                        .size(px(13.))
                        .text_color(rgb(theme.foreground)),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.set_chat_raw(&pane_id, true, window, cx);
                }))
        };
        let message = match status {
            Status::Failed { message, .. } | Status::Exited { message, .. }
                if !message.is_empty() =>
            {
                Some(crate::notifications::safe_text(message, 400))
            }
            _ => None,
        };
        // The chat container sets the prose size, so the header pins its
        // own chrome: the tabs' mono face at the interface size.
        div()
            .debug_selector(|| "chat-header".into())
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_chat_pane_menu(&menu_pane, event.position, window, cx);
                }),
            )
            .flex_none()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(rgb(theme.active))
            .text_font(&self.config.tabs)
            .text_size(px(self.config.ui.size))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(12.))
                    .h(px(32.))
                    .child(
                        svg()
                            .flex_none()
                            .path(agent_icon(chat.session.agent()))
                            .size(px(15.))
                            .text_color(rgb(theme.foreground)),
                    )
                    .child(
                        div()
                            .debug_selector(|| "chat-agent".into())
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(crate::notifications::safe_text(chat.session.agent(), 80)),
                    )
                    .children(self.chat_pane_name(chat, cx).map(|name| {
                        div()
                            .debug_selector(|| "chat-pane-name".into())
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(theme.subtext()))
                            .child(name)
                    }))
                    .child(state.mark(theme))
                    .child(
                        div()
                            .debug_selector(|| "chat-status".into())
                            .flex_none()
                            .text_color(rgb(theme.subtext()))
                            .child(state.text(transcript)),
                    )
                    .child(div().flex_1())
                    .children(reconnecting)
                    .children(watching)
                    .children(usage)
                    .children(self.render_chat_machine_control(chat, cx))
                    .children(self.render_chat_display_control(chat, cx))
                    .children(share)
                    .child(self.render_chat_sent_toggle(chat, cx))
                    .child(layout)
                    .children(rail)
                    .child(terminal),
            )
            .children(self.render_chat_sent_banner(chat))
            .children(message.map(|message| {
                div()
                    .px(px(10.))
                    .pb(px(6.))
                    .text_color(rgb(hues.red))
                    .child(message)
            }))
    }
}
