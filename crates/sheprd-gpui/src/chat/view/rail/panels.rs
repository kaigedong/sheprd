//! Renders agent-authored [`RailPanel`] sections in the chat right sidebar and
//! executes their safe user-triggered actions (`draft`, `send`, `open_url`,
//! `copy`; a button's `merge_pull_request` is `chat::rail_merge`'s).

use super::{
    super::Hues,
    chat_rail_badge,
    components::{render_rail_badge, render_rail_progress},
    order::{DragPreview, RailSectionDrag, agent_panel_key, worktree_panel_key},
};
use crate::{
    SheprdWindow,
    chat::{chats::ChatPane, rail_state::worktree_state_key},
    config::corners,
    i18n::fl,
    notifications::safe_text,
    window::Flash,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{RailAction, RailPanel, RailSource, WorktreeRailPanel};

impl SheprdWindow {
    /// Renders one tab-scoped agent-authored [`RailPanel`] as a collapsible,
    /// draggable section in the right sidebar.
    pub(super) fn render_agent_rail_panel(
        &self,
        chat: &ChatPane,
        panel: &RailPanel,
        cx: &mut Context<Self>,
    ) -> Div {
        let hues = Hues::of(&self.theme);
        self.render_rail_panel_card(
            chat,
            panel,
            &panel.id,
            agent_panel_key(&panel.id),
            format!("chat-rail-panel-{}", panel.id),
            div()
                .flex_none()
                .text_color(rgb(hues.purple))
                .child("✦")
                .into_any_element(),
            fl!("chat-rail-source-agent"),
            rgb(hues.purple),
            cx,
        )
    }

    /// Renders one worktree-scoped [`WorktreeRailPanel`] (authored by an
    /// automation or any agent in the same worktree) as a collapsible,
    /// draggable section in the right sidebar.
    pub(super) fn render_worktree_rail_panel(
        &self,
        chat: &ChatPane,
        entry: &WorktreeRailPanel,
        cx: &mut Context<Self>,
    ) -> Div {
        let hues = Hues::of(&self.theme);
        let state_id = worktree_state_key(&entry.panel.id);
        let (icon, badge_label, badge_color) = match entry.source {
            RailSource::Automation => (
                svg()
                    .flex_none()
                    .path("icons/automations.svg")
                    .size(px(11.))
                    .text_color(rgb(hues.blue))
                    .into_any_element(),
                fl!("chat-rail-source-automation"),
                rgb(hues.blue),
            ),
            RailSource::Agent => (
                div()
                    .flex_none()
                    .text_color(rgb(hues.blue))
                    .child("✦")
                    .into_any_element(),
                fl!("chat-rail-source-worktree"),
                rgb(hues.blue),
            ),
        };
        self.render_rail_panel_card(
            chat,
            &entry.panel,
            &state_id,
            worktree_panel_key(&entry.panel.id),
            format!("chat-rail-worktree-panel-{}", entry.panel.id),
            icon,
            badge_label,
            badge_color,
            cx,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_rail_panel_card(
        &self,
        chat: &ChatPane,
        panel: &RailPanel,
        state_id: &str,
        drag_key: String,
        selector_id: String,
        icon: AnyElement,
        source_badge: String,
        source_color: Rgba,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let active = theme.active;
        let open = chat.rail_state.is_panel_open(state_id);
        let pane_id = chat.target.pane_id.clone();
        let title = safe_text(&panel.title, 160);
        let drag = RailSectionDrag::new(&pane_id, drag_key, title.clone(), theme);

        let toggle_pane = pane_id.clone();
        let toggle_id = state_id.to_owned();
        let header = div()
            .id(SharedString::from(selector_id.clone()))
            .debug_selector(move || selector_id.clone())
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
            .text_size(small)
            .child(super::super::disclosure::chevron(open, theme))
            .child(icon)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme.foreground))
                    .child(title),
            )
            .child(chat_rail_badge(source_badge, source_color, small * 0.85))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(4.))
                    .children(
                        panel
                            .badge
                            .as_ref()
                            .map(|b| render_rail_badge(b, theme, small)),
                    ),
            )
            .on_drag(drag, |drag, _, _, cx| {
                cx.new(|_| DragPreview::from_drag(drag))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if let Some(chat) = this.chats.pane_mut(&toggle_pane) {
                    chat.rail_state.toggle_panel(&toggle_id);
                }
                cx.notify();
            }));

        let below = panel
            .below_header
            .as_ref()
            .map(|progress| render_rail_progress(progress, true, theme, small));

        let body = open.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(7.))
                .children(panel.body.iter().enumerate().map(|(index, component)| {
                    self.render_rail_component(chat, state_id, index, component, cx)
                }))
        });

        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(header)
            .children(below)
            .children(body)
    }

    /// Executes a user-triggered [`RailAction`] from a rail button or list row.
    /// A row's `send` only drafts: a row shows no prompt before its click, so
    /// only a button, whose hover shows it, sends (`send_rail_prompt`).
    pub(super) fn run_rail_action(
        &mut self,
        pane_id: &str,
        action: &RailAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            // The prompt goes in the composer for the user to read and send.
            RailAction::Draft { prompt } | RailAction::Send { prompt } => {
                self.add_chat_result(pane_id, prompt.clone(), window, cx);
            }
            // Only a button merges, through its confirmation.
            RailAction::MergePullRequest { .. } => {}
            RailAction::OpenUrl { url } => {
                if url.starts_with("https://") {
                    cx.open_url(url);
                }
            }
            RailAction::Copy { text } => {
                crate::window::clipboard::write::write_item(
                    ClipboardItem::new_string(text.clone()),
                    cx,
                );
                self.show_flash(
                    Flash::success(fl!("chat-rail-copied-text", text = safe_text(text, 80))),
                    cx,
                );
            }
        }
    }

    /// A `send` button's confirmed prompt, which showed in full above the
    /// confirmation, goes to the agent as the user's next turn, queued while
    /// it works. It says so only once the chat took it, and returns whether
    /// it did.
    pub(crate) fn send_rail_prompt(
        &mut self,
        pane_id: &str,
        prompt: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(origin) = self.chats.pane(pane_id).map(|chat| chat.target.origin(cx)) else {
            return false;
        };
        self.chat_send(
            pane_id,
            sheprd_chat_protocol::Command::Prompt {
                attachments: Vec::new(),
                origin: Some(origin),
                text: prompt.to_owned(),
            },
            cx,
        );
        let refused = self.chats.pane(pane_id).and_then(|chat| chat.error.clone());
        let taken = refused.is_none();
        let flash = match refused {
            None => Flash::success(fl!("chat-rail-sent")),
            Some(error) => Flash::warning(fl!("chat-rail-send-failed", error = error.to_string())),
        };
        self.show_flash(flash, cx);
        taken
    }
}
