//! The right sidebar beside the ACP chat entries: enriched GitHub pull
//! requests, agent-authored panels (`RailPanel`), the agent's plan, running
//! work (sub-agents, shells, monitors, tasks), and changed files. Every
//! section folds to one line, can be shown/hidden via `Sections`, and can be
//! reordered by dragging its title. The `◫` header button is always available
//! when the pane fits so the sidebar can be opened even on an empty chat.

pub(crate) mod activity;
mod automations;
pub(super) mod checks;
mod chrome;
mod components;
mod controls;
mod live_buttons;
mod main_ci;
mod merge_now;
pub(super) mod order;
mod panels;
pub(super) mod pull_requests;
#[cfg(feature = "reviews")]
mod reviews;
mod shared;

use self::{
    activity::{Group, running_height},
    order::{
        DragPreview, RailSectionDrag, agent_panel_key, is_hidden, reorder, section_key,
        sort_position, worktree_panel_key,
    },
};
use super::{
    super::{chats::ChatPane, prepared::total_lines},
    Hues,
    disclosure::chevron,
};
use crate::i18n::fl;
use crate::{
    SheprdWindow, chat::rail_folds::RailSection, config::corners, motion, notifications::safe_text,
    panel_resize::PanelDrag,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::PlanStatus;

/// Narrowest pane that shows the rail beside the entries.
const MIN_PANE: f32 = 640.;
/// The share of the pane the rail may take, however wide it was dragged.
const MAX_SHARE: f32 = 0.5;
/// Plan steps, changed files, and ended work listed; the rest are counted.
const ROWS: usize = 24;
/// The height of a plan step or a changed file, for growing a fold.
const LINE: f32 = 26.;

/// The rows a section of `count` lists.
fn chat_section_rows(count: usize) -> f32 {
    count.min(ROWS) as f32
}

/// What a section's header says.
struct Heading {
    /// An independent action beside the count, available even when folded.
    action: Option<Stateful<Div>>,
    /// Accent color for the header's count/status badge.
    badge_color: Rgba,
    /// Optional content always shown beneath the header, even when folded (e.g.
    /// the plan's progress bar).
    below_header: Option<Div>,
    /// How tall the section's body grows to, for its fold.
    full: f32,
    /// The plan's current step while the plan is folded. It is the agent's
    /// text, so it stays apart from the words around it.
    step: Option<String>,
    summary: String,
    title: String,
}

/// A tinted pill badge matching the rail's count and status pills.
pub(super) fn chat_rail_badge(text: impl Into<SharedString>, color: Rgba, size: Pixels) -> Div {
    div()
        .flex_none()
        .px(px(5.))
        .rounded(px(corners::SMALL))
        .bg(color.opacity(0.18))
        .text_color(color)
        .text_size(size)
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

/// A 1px hairline between rendered rail sections.
pub(super) fn chat_rail_divider(color: u32) -> Div {
    div().w_full().h(px(1.)).bg(rgb(color))
}

/// Whether a pane of `bounds` is wide enough for the rail.
pub(super) fn fits(bounds: Bounds<Pixels>) -> bool {
    bounds.size.width >= px(MIN_PANE)
}

/// The last two parts of a path, which name a file well enough in the rail.
pub(crate) fn short_path(path: &str) -> &str {
    let mut cuts = path.rmatch_indices(['/', '\\']).map(|(index, _)| index);
    cuts.nth(1).map_or(path, |cut| &path[cut + 1..])
}

impl SheprdWindow {
    pub(crate) fn chat_rail_has_content(&self, chat: &ChatPane) -> bool {
        let transcript = chat.session.transcript();
        let has_reviews = {
            #[cfg(feature = "reviews")]
            {
                self.chat_reviews(chat)
                    .is_some_and(|(reviews, _, _)| reviews.has_content())
            }
            #[cfg(not(feature = "reviews"))]
            {
                false
            }
        };
        !transcript.plan.is_empty()
            || !transcript.activities.is_empty()
            || !chat.prepared.changed().is_empty()
            || !transcript.pull_requests.is_empty()
            || !transcript.rail_panels.is_empty()
            || !transcript.worktree_rail_panels.is_empty()
            || self.chat_rail_has_automations(chat)
            || self.chat_main_ci(chat).is_some()
            || self.chat_library(chat).is_some()
            || has_reviews
    }

    /// Whether the rail is drawn in a pane of `bounds`.
    pub(super) fn chat_rail_shows(&self, chat: &ChatPane, bounds: Bounds<Pixels>) -> bool {
        if !fits(bounds) || !chat.rail {
            return false;
        }
        chat.rail_state.pinned_open || self.chat_rail_has_view(chat)
    }

    fn chat_rail_has_view(&self, chat: &ChatPane) -> bool {
        // Project-wide checks, panels and files can be present before the
        // first prompt. Only an explicit toggle opens the rail on home.
        if chat.shows_home() {
            return false;
        }
        if !self.chat_rail_uses_luau() {
            return self.chat_rail_has_content(chat);
        }
        let transcript = chat.session.transcript();
        let has_worktree = transcript
            .worktree_rail_panels
            .iter()
            .any(|entry| !is_hidden(&self.chat_rail_hidden, &worktree_panel_key(&entry.panel.id)));
        let has_agent = transcript
            .rail_panels
            .iter()
            .any(|panel| !is_hidden(&self.chat_rail_hidden, &agent_panel_key(&panel.id)));
        let has_automations = !is_hidden(
            &self.chat_rail_hidden,
            section_key(RailSection::Automations),
        ) && self.chat_rail_has_automations(chat);
        let has_shared = !is_hidden(&self.chat_rail_hidden, section_key(RailSection::Shared))
            && self.chat_library(chat).is_some();
        if has_agent || has_worktree || has_automations || has_shared {
            return true;
        }
        match self.mods.chat_rail.tree(&chat.target.pane_id) {
            Some(Some(_)) => true,
            Some(None) => self.mods.chat_rail.error().is_some(),
            None => self.chat_rail_has_content(chat) || self.mods.chat_rail.error().is_some(),
        }
    }

    fn chat_rail_fold(&self, chat: &ChatPane, section: RailSection) -> motion::Toggle {
        let starts_open = !self
            .chat_rail_folded
            .iter()
            .any(|key| key == section_key(section));
        chat.rail_folds.section(section, starts_open)
    }

    fn remember_rail_fold(&mut self, key: &str, open: bool) {
        crate::preferences::remember_rail_fold(&mut self.chat_rail_folded, key, open);
        self.save_chrome();
    }

    /// A section's header, which folds it on click and reorders it on drag,
    /// over its `body`.
    fn render_chat_rail_section(
        &self,
        chat: &ChatPane,
        section: RailSection,
        heading: Heading,
        body: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let active = theme.active;
        let heading_full = heading.full;
        let fold = self.chat_rail_fold(chat, section);
        let open = fold.is_open();
        let shown = fold.shown(motion::now());
        let pane = chat.target.pane_id.clone();
        let drag = RailSectionDrag::new(
            &pane,
            section_key(section).to_owned(),
            heading.title.clone(),
            theme,
        );
        let toggle = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            if let Some(chat) = this.chats.pane_mut(&pane) {
                let open = chat.rail_folds.toggle(section, motion::now());
                this.remember_rail_fold(section_key(section), open);
            }
            cx.notify();
        };
        let view = cx.entity().downgrade();
        let has_action = heading.action.is_some();
        let header = div()
            .id(("chat-rail-section", section.index()))
            .debug_selector(move || format!("chat-rail-section-{}", section.index()));
        let header = crate::accessibility::expandable(header, open, view, toggle.clone())
            .role(Role::Button)
            .mx(px(-4.))
            .px(px(4.))
            .py(px(3.))
            .rounded(px(corners::SMALL))
            .cursor_grab()
            .hover(move |row| row.bg(rgb(active)))
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(self.chat_small_text())
            .child(chevron(open, theme))
            .child(
                div()
                    .when(has_action, |title| title.flex_1().min_w_0().truncate())
                    .when(!has_action, |title| title.flex_none())
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(theme.muted))
                    .child(heading.title),
            )
            .child(
                div()
                    .when(has_action, |end| end.flex_none())
                    .when(!has_action, |end| end.flex_1().min_w_0())
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(4.))
                    .text_color(rgb(theme.muted))
                    .children(
                        heading
                            .step
                            .map(|step| div().min_w_0().truncate().child(step)),
                    )
                    .children(heading.action)
                    .child(chat_rail_badge(
                        heading.summary,
                        heading.badge_color,
                        self.chat_small_text(),
                    )),
            )
            .on_drag(drag, |drag, _, _, cx| {
                cx.new(|_| DragPreview::from_drag(drag))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                toggle(this, window, cx);
            }));
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(header)
            .children(heading.below_header)
            .when(shown > 0., |section| {
                section.child(
                    div()
                        .overflow_hidden()
                        .when(shown < 1., |fold| fold.max_h(px(heading_full * shown)))
                        .opacity(shown)
                        .child(body),
                )
            })
    }

    /// The header's rail button (always shown when `fits`), and the plan's
    /// progress pill while the rail is hidden.
    pub(super) fn render_chat_rail_controls(
        &self,
        chat: &ChatPane,
        fits: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let plan = &chat.session.transcript().plan;
        let shown =
            fits && chat.rail && (chat.rail_state.pinned_open || self.chat_rail_has_view(chat));
        let mut controls = Vec::new();
        if !shown && !plan.is_empty() {
            let done = plan
                .iter()
                .filter(|step| step.status == PlanStatus::Completed)
                .count();
            let working = plan
                .iter()
                .any(|step| step.status == PlanStatus::InProgress);
            controls.push(
                div()
                    .debug_selector(|| "chat-plan-pill".into())
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(7.))
                    .h(px(20.))
                    .rounded_full()
                    .bg(rgb(theme.surface))
                    .text_size(px(self.config.ui.size))
                    .text_color(rgb(theme.subtext()))
                    .child(
                        svg()
                            .path(if working {
                                "icons/status-solid-working.svg"
                            } else {
                                "icons/status-solid-done.svg"
                            })
                            .size(px(9.))
                            .text_color(rgb(if working { hues.yellow } else { hues.green })),
                    )
                    .child(fl!("chat-plan-progress", done = done, total = plan.len()))
                    .into_any_element(),
            );
        }
        if fits {
            let pane_id = chat.target.pane_id.clone();
            controls.push(
                div()
                    .id("chat-rail-toggle")
                    .debug_selector(|| "chat-rail-toggle".into())
                    .flex_none()
                    .flex()
                    .items_center()
                    .px(px(6.))
                    .h(px(22.))
                    .rounded(px(corners::CONTROL))
                    .cursor_pointer()
                    .when(shown, |button| button.bg(rgb(theme.active)))
                    .hover(|button| button.bg(rgb(theme.active)))
                    .child(
                        svg()
                            .path("icons/panel-right.svg")
                            .size(px(13.))
                            .text_color(rgb(theme.foreground)),
                    )
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        if let Some(pane) = this.chats.pane_mut(&pane_id) {
                            if shown {
                                pane.rail = false;
                                pane.rail_state.pinned_open = false;
                                pane.rail_state.customize_open = false;
                            } else {
                                pane.rail = true;
                                pane.rail_state.pinned_open = true;
                            }
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        controls
    }

    pub(super) fn render_chat_rail(
        &self,
        chat: &ChatPane,
        bounds: Bounds<Pixels>,
        docking: Option<f32>,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.chat_rail_shows(chat, bounds) {
            return None;
        }
        let rail = if self.chat_rail_uses_luau() {
            self.render_luau_chat_rail(chat, cx)?
        } else {
            self.render_native_chat_rail(chat, cx)?
        };
        // Let the composer follow its new center as the rail slides in.
        Some(rail.when_some(
            docking.filter(|_| !chat.rail_state.pinned_open),
            |rail, progress| {
                let width = px(self.chat_rail_width.width(self.viewport_width))
                    .min(bounds.size.width * MAX_SHARE);
                rail.mr(width * (progress - 1.)).opacity(progress)
            },
        ))
    }

    fn render_luau_chat_rail(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let theme = &self.theme;
        let pane_id = &chat.target.pane_id;
        let error = self.mods.chat_rail.error().map(ToString::to_string);
        let pending = self.mods.chat_rail.is_pending();
        let transcript = chat.session.transcript();
        let worktree_panels: Vec<_> = transcript
            .worktree_rail_panels
            .iter()
            .filter(|entry| {
                !is_hidden(&self.chat_rail_hidden, &worktree_panel_key(&entry.panel.id))
            })
            .collect();
        let agent_panels: Vec<_> = transcript
            .rail_panels
            .iter()
            .filter(|panel| !is_hidden(&self.chat_rail_hidden, &agent_panel_key(&panel.id)))
            .collect();
        let automations = (!is_hidden(
            &self.chat_rail_hidden,
            section_key(RailSection::Automations),
        ))
        .then(|| self.render_chat_rail_automations(chat, cx))
        .flatten();
        let shared = (!is_hidden(&self.chat_rail_hidden, section_key(RailSection::Shared)))
            .then(|| self.render_chat_rail_shared(chat, cx))
            .flatten();
        let has_panels = !worktree_panels.is_empty()
            || !agent_panels.is_empty()
            || automations.is_some()
            || shared.is_some();
        let body = match self.mods.chat_rail.tree(pane_id) {
            Some(Some(tree)) => Some(self.render_chat_rail_node(pane_id, tree, cx)),
            Some(None) if error.is_none() && !has_panels && !chat.rail_state.pinned_open => {
                return None;
            }
            Some(None) | None => None,
        };
        let mut rendered_panels: Vec<Div> =
            Vec::with_capacity(worktree_panels.len() + agent_panels.len() + 1);
        for entry in worktree_panels {
            rendered_panels.push(self.render_worktree_rail_panel(chat, entry, cx));
        }
        if let Some(automations) = automations {
            rendered_panels.push(automations);
        }
        for panel in agent_panels {
            rendered_panels.push(self.render_agent_rail_panel(chat, panel, cx));
        }
        rendered_panels.extend(shared);
        let rail = div()
            .id("chat-rail")
            .debug_selector(|| "chat-rail".into())
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(12.))
            .py(px(10.))
            .overflow_y_scroll()
            .border_l_1()
            .border_color(rgb(theme.active))
            .bg(self.fill().panel(theme.sidebar_background()))
            .text_size(px(self.config.ui.size))
            .text_color(rgb(theme.foreground))
            .children(error.map(|message| {
                div()
                    .debug_selector(|| "chat-rail-error".into())
                    .text_size(self.chat_small_text())
                    .text_color(rgb(theme.ink(theme.palette[1])))
                    .child(SharedString::from(message))
            }))
            .children(rendered_panels)
            .children(body)
            .when(pending, |rail| {
                rail.child(
                    canvas(
                        |_, window, _| window.request_animation_frame(),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_0(),
                )
            });
        let frame = div().id("chat-rail-frame").flex_none().h_full().child(rail);
        Some(self.resizable_panel(
            frame,
            "chat-rail-resize",
            PanelDrag::ChatRail,
            Some(MAX_SHARE),
            cx,
        ))
    }

    fn render_native_chat_rail(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let theme = &self.theme;
        let transcript = chat.session.transcript();

        let mut sections: Vec<(String, Div)> = Vec::new();
        if let Some(main_ci) = self.render_chat_rail_main_ci(chat, cx) {
            sections.push((section_key(RailSection::MainCi).to_owned(), main_ci));
        }
        if let Some(pull_requests) = self.render_chat_rail_pull_requests(chat, cx) {
            sections.push((
                section_key(RailSection::PullRequests).to_owned(),
                pull_requests,
            ));
        }
        #[cfg(feature = "reviews")]
        if let Some(reviews) = self.render_chat_rail_reviews(chat, cx) {
            sections.push((section_key(RailSection::Reviews).to_owned(), reviews));
        }
        for entry in &transcript.worktree_rail_panels {
            let key = worktree_panel_key(&entry.panel.id);
            sections.push((key, self.render_worktree_rail_panel(chat, entry, cx)));
        }
        if let Some(automations) = self.render_chat_rail_automations(chat, cx) {
            sections.push((
                section_key(RailSection::Automations).to_owned(),
                automations,
            ));
        }
        for panel in &transcript.rail_panels {
            let key = agent_panel_key(&panel.id);
            sections.push((key, self.render_agent_rail_panel(chat, panel, cx)));
        }
        if let Some(plan) = self.render_chat_rail_plan(chat, cx) {
            sections.push((section_key(RailSection::Plan).to_owned(), plan));
        }
        for (section, title) in [
            (RailSection::Subagents, fl!("chat-rail-subagents")),
            (RailSection::Shells, fl!("chat-rail-shells")),
            (RailSection::Monitors, fl!("chat-rail-monitors")),
            (RailSection::Tasks, fl!("chat-rail-tasks")),
        ] {
            let group = Group::of(transcript, section);
            if !group.is_empty() {
                let body = self.render_chat_rail_activities(chat, section, &group, cx);
                let full = running_height(group.running.len()) + LINE;
                let badge_color = if group.running.is_empty() {
                    rgb(theme.muted)
                } else {
                    crate::menu::accent(theme)
                };
                let el = self.render_chat_rail_section(
                    chat,
                    section,
                    Heading {
                        badge_color,
                        action: None,
                        below_header: None,
                        full,
                        step: None,
                        summary: group.summary(),
                        title,
                    },
                    body,
                    cx,
                );
                sections.push((section_key(section).to_owned(), el));
            }
        }
        if let Some(files) = self.render_chat_rail_changed(chat, cx) {
            sections.push((section_key(RailSection::Changed).to_owned(), files));
        }
        if let Some(shared) = self.render_chat_rail_shared(chat, cx) {
            sections.push((section_key(RailSection::Shared).to_owned(), shared));
        }

        // Apply user's persisted drag-and-drop order and hidden-section filter.
        let mut indexed: Vec<(usize, String, Div)> = sections
            .into_iter()
            .filter(|(key, _)| !is_hidden(&self.chat_rail_hidden, key))
            .enumerate()
            .map(|(idx, (key, el))| (idx, key, el))
            .collect();
        indexed.sort_by_key(|(idx, key, _)| sort_position(&self.chat_rail_order, key, *idx));

        let present_keys: Vec<String> = indexed.iter().map(|(_, k, _)| k.clone()).collect();
        let visible_count = indexed.len();
        let accent = theme.primary();
        let mut body_children: Vec<AnyElement> =
            Vec::with_capacity(indexed.len().saturating_mul(2));
        for (idx, (_, key, section_div)) in indexed.into_iter().enumerate() {
            if idx > 0 {
                body_children.push(chat_rail_divider(theme.active).into_any_element());
            }
            let drop_key = key.clone();
            let keys_snapshot = present_keys.clone();
            let pane_id = chat.target.pane_id.clone();
            let slot = div()
                .id(SharedString::from(format!("chat-rail-slot-{key}")))
                .flex()
                .flex_col()
                .border_t_2()
                .border_color(transparent_black())
                .drag_over::<RailSectionDrag>(move |style, _, _, _| style.border_color(rgb(accent)))
                .on_drop(cx.listener(move |this, drag: &RailSectionDrag, _, cx| {
                    if drag.pane_id != pane_id {
                        return;
                    }
                    if reorder(
                        &mut this.chat_rail_order,
                        &keys_snapshot,
                        &drag.key,
                        Some(&drop_key),
                    ) {
                        this.save_chrome();
                        cx.notify();
                    }
                }))
                .child(section_div);
            body_children.push(slot.into_any_element());
        }

        // Bottom drop tail so dragging a section to the end works cleanly.
        if visible_count > 1 {
            let keys_snapshot = present_keys.clone();
            let pane_id = chat.target.pane_id.clone();
            body_children.push(
                div()
                    .id("chat-rail-drop-end")
                    .h(px(14.))
                    .w_full()
                    .border_t_2()
                    .border_color(transparent_black())
                    .drag_over::<RailSectionDrag>(move |style, _, _, _| {
                        style.border_color(rgb(accent))
                    })
                    .on_drop(cx.listener(move |this, drag: &RailSectionDrag, _, cx| {
                        if drag.pane_id != pane_id {
                            return;
                        }
                        if reorder(&mut this.chat_rail_order, &keys_snapshot, &drag.key, None) {
                            this.save_chrome();
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
            );
        } else if visible_count == 0 {
            body_children.push(self.render_chat_rail_empty().into_any_element());
        }

        let moving = chat.rail_folds.moving(motion::now());
        let topbar = self.render_chat_rail_topbar(chat, visible_count, cx);
        let customize = chat
            .rail_state
            .customize_open
            .then(|| self.render_chat_rail_customize(chat, cx));

        let rail = div()
            .id("chat-rail")
            .debug_selector(|| "chat-rail".into())
            .size_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(rgb(theme.active))
            .bg(self.fill().panel(theme.sidebar_background()))
            .child(topbar)
            .children(customize)
            .child(
                div()
                    .id("chat-rail-scroll")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .overflow_y_scroll()
                    .children(body_children),
            )
            .when(moving, |rail| {
                rail.child(
                    canvas(
                        |_, window, _| window.request_animation_frame(),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_0(),
                )
            });
        let frame = div().id("chat-rail-frame").flex_none().h_full().child(rail);
        Some(self.resizable_panel(
            frame,
            "chat-rail-resize",
            PanelDrag::ChatRail,
            Some(MAX_SHARE),
            cx,
        ))
    }

    fn chat_rail_more(&self, count: usize) -> Option<Div> {
        (count > ROWS).then(|| {
            div()
                .text_size(self.chat_small_text())
                .text_color(rgb(self.theme.muted))
                .child(fl!("chat-more", count = count - ROWS))
        })
    }

    fn render_chat_rail_plan(&self, chat: &ChatPane, cx: &mut Context<Self>) -> Option<Div> {
        let plan = &chat.session.transcript().plan;
        if plan.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let small = self.chat_small_text();
        let done = plan
            .iter()
            .filter(|step| step.status == PlanStatus::Completed)
            .count();
        let step = plan
            .iter()
            .find(|step| step.status == PlanStatus::InProgress)
            .filter(|_| !self.chat_rail_fold(chat, RailSection::Plan).is_open())
            .map(|step| safe_text(&step.content, 80));
        let body = div()
            .debug_selector(|| "chat-plan".into())
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(plan.iter().take(ROWS).map(|step| {
                let (icon, color) = match step.status {
                    PlanStatus::Completed => ("icons/status-solid-done.svg", hues.green),
                    PlanStatus::InProgress => ("icons/status-solid-working.svg", hues.yellow),
                    PlanStatus::Pending => ("icons/status-outline-idle.svg", theme.muted),
                };
                div()
                    .flex()
                    .gap(px(6.))
                    .text_size(small)
                    .child(
                        svg()
                            .flex_none()
                            .mt(px(2.))
                            .path(icon)
                            .size(px(11.))
                            .text_color(rgb(color)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .when(step.status == PlanStatus::Completed, |text| {
                                text.text_color(rgb(theme.subtext())).line_through()
                            })
                            .when(step.status == PlanStatus::InProgress, |text| {
                                text.font_weight(FontWeight::SEMIBOLD)
                            })
                            .child(safe_text(&step.content, 300)),
                    )
            }))
            .children(self.chat_rail_more(plan.len()));
        let ratio = (done as f32 / plan.len() as f32).clamp(0., 1.);
        let progress = div()
            .debug_selector(|| "chat-plan-progress".into())
            .w_full()
            .h(px(4.))
            .rounded_full()
            .bg(rgb(theme.active))
            .child(
                div()
                    .h_full()
                    .w(relative(ratio))
                    .rounded_full()
                    .bg(rgb(hues.green)),
            );
        let badge_color = if done == plan.len() {
            rgb(hues.green)
        } else {
            rgb(theme.muted)
        };
        Some(self.render_chat_rail_section(
            chat,
            RailSection::Plan,
            Heading {
                badge_color,
                action: None,
                below_header: Some(progress),
                full: chat_section_rows(plan.len()) * LINE,
                step,
                summary: format!("{done}/{}", plan.len()),
                title: fl!("chat-rail-plan"),
            },
            body,
            cx,
        ))
    }

    fn render_chat_rail_changed(&self, chat: &ChatPane, cx: &mut Context<Self>) -> Option<Div> {
        let changed = chat.prepared.changed();
        if changed.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let small = self.chat_small_text();
        let count = fl!("chat-rail-files", count = changed.len());
        let summary = match total_lines(changed) {
            Some(lines) if !self.chat_rail_fold(chat, RailSection::Changed).is_open() => {
                format!("{count} +{} \u{2212}{}", lines.added, lines.removed)
            }
            _ => count,
        };
        let body = div()
            .debug_selector(|| "chat-changed".into())
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(changed.iter().take(ROWS).map(|diff| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(small)
                    .child(
                        svg()
                            .flex_none()
                            .path("icons/file.svg")
                            .size(px(11.))
                            .text_color(rgb(theme.subtext())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(safe_text(short_path(&diff.path), 200)),
                    )
                    .children(diff.lines.iter().flat_map(|lines| {
                        [
                            chat_rail_badge(format!("+{}", lines.added), rgb(hues.green), small),
                            chat_rail_badge(
                                format!("\u{2212}{}", lines.removed),
                                rgb(hues.red),
                                small,
                            ),
                        ]
                    }))
            }))
            .children(self.chat_rail_more(changed.len()));
        Some(self.render_chat_rail_section(
            chat,
            RailSection::Changed,
            Heading {
                badge_color: rgb(theme.muted),
                action: None,
                below_header: None,
                full: chat_section_rows(changed.len()) * LINE,
                step: None,
                summary,
                title: fl!("chat-rail-changed"),
            },
            body,
            cx,
        ))
    }
}

#[cfg(test)]
mod tests;
