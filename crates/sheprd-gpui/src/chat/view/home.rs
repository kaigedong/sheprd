//! The first prompt, in the same composer as every later turn.

mod hosts;

use super::{Hues, settings::bypass};
use crate::{
    SheprdWindow,
    chat::{
        chats::{ChatPane, Menu},
        main_ci,
        modes::switch_to,
        resume,
    },
    config::{corners, mix},
    i18n::fl,
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{OptionCategory, OptionKind, Transcript};
use sheprd_github::pull_request::Outcome;

pub(super) struct Mode<'a> {
    id: &'a str,
    name: &'a str,
    description: Option<&'a str>,
    selected: bool,
}

/// Like the settings row, prefer the mode option to the older list.
pub(super) fn modes(transcript: &Transcript) -> impl Iterator<Item = Mode<'_>> {
    let option = transcript.option(OptionCategory::Mode);
    let select = option.and_then(|option| match &option.kind {
        OptionKind::Select { choices, current } => Some((choices, current)),
        OptionKind::Toggle { .. } => None,
    });
    let legacy = transcript.modes.as_ref().filter(|_| option.is_none());
    select
        .into_iter()
        .flat_map(|(choices, current)| {
            choices.iter().map(move |choice| Mode {
                id: &choice.id,
                name: &choice.name,
                description: choice.description.as_deref(),
                selected: *current == choice.id,
            })
        })
        .chain(legacy.into_iter().flat_map(|modes| {
            modes.available.iter().map(|mode| Mode {
                id: &mode.id,
                name: &mode.name,
                description: mode.description.as_deref(),
                selected: modes.current == mode.id,
            })
        }))
}

fn icon(path: &'static str, color: u32) -> Svg {
    svg()
        .path(path)
        .size(px(14.))
        .flex_none()
        .text_color(rgb(color))
}

impl SheprdWindow {
    pub(in crate::chat) fn chat_mode_key(
        &mut self,
        pane_id: &str,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(chat) = self.chats.pane(pane_id) else {
            return false;
        };
        let open = matches!(chat.menu, Some(Menu::HomeModes | Menu::HomeHosts));
        if open && event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            self.toggle_chat_menu(
                pane_id,
                chat.menu.clone().unwrap_or(Menu::HomeModes),
                window,
                cx,
            );
            return true;
        }
        if event.keystroke.key != "tab"
            || event.keystroke.modifiers != Modifiers::shift()
            || !chat.target.is_local()
            || chat.input() != super::ChatInput::Composer
            || chat.session.transcript().status != super::Status::Idle
            || (chat.menu.is_some() && !open)
            || !chat.composer.as_ref().is_some_and(|input| {
                let input = input.read(cx);
                input.focus.is_focused(window) && !input.is_composing()
            })
        {
            return false;
        }
        if event.is_held || chat.session.pending_mode().is_some() {
            return true;
        }
        let Some(command) = sheprd_chat_protocol::assist::next_mode(chat.session.transcript())
        else {
            return false;
        };
        self.chat_send(pane_id, command, cx);
        true
    }

    pub(super) fn chat_home_heading(&self) -> Div {
        div()
            .debug_selector(|| "chat-empty".into())
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .justify_end()
            .items_center()
            .child(
                div()
                    .debug_selector(|| "chat-home".into())
                    .text_center()
                    .pb(px(10.))
                    .text_size(px(self.chat_text_size() + 9.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(self.theme.foreground))
                    .child(fl!("chat-home-title")),
            )
    }

    pub(super) fn chat_home_footer(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        // Let the normal composer menus use the space above the composer.
        if !matches!(chat.menu, None | Some(Menu::HomeModes | Menu::HomeHosts)) {
            return div().id("chat-home-footer");
        }
        let project = self.home_project(chat);
        let mut content = div()
            .flex()
            .flex_col()
            .px(px(12.))
            .pb(px(12.))
            .gap(px(16.))
            .text_size(self.chat_small_text())
            .text_color(rgb(self.theme.subtext()));
        if let Some(status) = self.home_launch_status(chat) {
            content = content.child(
                div()
                    .debug_selector(|| "chat-home-progress".into())
                    .text_center()
                    .text_color(rgb(self.theme.primary()))
                    .child(status),
            );
        } else {
            content = content.child(self.home_place(
                chat,
                project.and_then(|repo| repo.branch.as_deref()),
                cx,
            ));
            if chat.menu == Some(Menu::HomeHosts) {
                content = content.child(self.home_hosts(chat, cx));
            } else if chat.menu == Some(Menu::HomeModes) {
                content = content.child(self.home_permissions(chat, cx));
            } else {
                content = content.child(self.home_starters(chat, project, cx));
                if let Some(project) = project
                    && self.can_resume_chat()
                {
                    content = content.children(self.home_sessions(chat, project, cx));
                }
            }
        }
        div()
            .id("chat-home-footer")
            .min_h_0()
            .flex_grow(1.)
            .overflow_y_scroll()
            .child(self.chat_column(content))
    }

    fn home_place(&self, chat: &ChatPane, branch: Option<&str>, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let transcript = chat.session.transcript();
        let pending = chat.session.pending_mode();
        let current =
            modes(transcript).find(|mode| pending.map_or(mode.selected, |id| id == mode.id));
        let place = self.home_location(chat, cx);
        let branch = if chat.place.worktree {
            Some(fl!(
                "chat-home-base",
                branch = safe_text(branch.unwrap_or("HEAD"), 120)
            ))
        } else if chat.place.host.is_some() {
            Some(fl!("chat-home-main-checkout"))
        } else {
            branch.map(|branch| safe_text(branch, 120))
        };
        let pane = chat.target.pane_id.clone();
        let open = chat.menu == Some(Menu::HomeModes);
        let warning = current
            .as_ref()
            .is_some_and(|mode| bypass(mode.id, mode.name));
        let color = if warning {
            Hues::of(theme).yellow
        } else {
            theme.foreground
        };
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .items_center()
            .child(place)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .overflow_hidden()
                    .when_some(branch, |row, branch| {
                        row.child(icon("icons/git-branch.svg", theme.muted))
                            .child(div().min_w_0().truncate().child(branch))
                    }),
            )
            .when(modes(transcript).next().is_some(), |row| {
                row.child(
                    div()
                        .id("chat-home-mode")
                        .debug_selector(|| "chat-home-mode".into())
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .rounded(px(corners::CONTROL))
                        .px(px(8.))
                        .py(px(6.))
                        .text_color(rgb(color))
                        .cursor_pointer()
                        .when(open, |button| button.bg(rgb(theme.active)))
                        .hover(|button| button.bg(rgb(theme.active)))
                        .child(icon("icons/shield.svg", color))
                        .child(div().min_w_0().max_w(px(210.)).truncate().child(
                            current.map_or_else(
                                || fl!("chat-home-permissions"),
                                |mode| {
                                    let name = safe_text(mode.name, 80);
                                    if pending.is_some() {
                                        fl!("chat-home-changing", mode = name)
                                    } else {
                                        name
                                    }
                                },
                            ),
                        ))
                        .child(icon(
                            if open {
                                "icons/chevron-up.svg"
                            } else {
                                "icons/chevron-down.svg"
                            },
                            theme.muted,
                        ))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.toggle_chat_menu(&pane, Menu::HomeModes, window, cx);
                        })),
                )
            })
    }

    fn home_permissions(&self, chat: &ChatPane, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let pane = chat.target.pane_id.clone();
        let transcript = chat.session.transcript();
        let heading = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .text_color(rgb(theme.foreground))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("chat-home-permissions")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(fl!("chat-home-cycle")),
            )
            .child(
                div()
                    .id("chat-home-close")
                    .debug_selector(|| "chat-home-close".into())
                    .cursor_pointer()
                    .p(px(5.))
                    .rounded(px(corners::SMALL))
                    .hover(|button| button.bg(rgb(theme.active)))
                    .child(icon("icons/close.svg", theme.foreground))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.toggle_chat_menu(&pane, Menu::HomeModes, window, cx)
                    })),
            );
        let choices = modes(transcript).enumerate().map(|(index, mode)| {
            let pane = chat.target.pane_id.clone();
            let command = chat
                .session
                .pending_mode()
                .is_none()
                .then(|| switch_to(transcript, mode.id))
                .flatten();
            let color = if bypass(mode.id, mode.name) {
                Hues::of(theme).yellow
            } else {
                theme.foreground
            };
            self.home_card(("chat-home-choice", index).into())
                .debug_selector(move || format!("chat-home-choice-{index}"))
                .flex_basis(relative(0.47))
                .min_w(px(210.))
                .items_center()
                .when(mode.selected, |card| {
                    card.border_color(rgb(theme.primary()))
                        .bg(rgb(theme.surface))
                })
                .child(icon("icons/shield.svg", color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .text_color(rgb(color))
                                .font_weight(FontWeight::MEDIUM)
                                .child(safe_text(mode.name, 80)),
                        )
                        .children(
                            mode.description
                                .map(|text| div().child(safe_text(text, 200))),
                        ),
                )
                .when(mode.selected, |card| {
                    card.child(icon("icons/check.svg", theme.primary()))
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.toggle_chat_menu(&pane, Menu::HomeModes, window, cx);
                    if let Some(command) = &command {
                        this.chat_send(&pane, command.clone(), cx);
                    }
                }))
        });
        div()
            .debug_selector(|| "chat-home-permissions".into())
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(heading)
            .child(div().flex().flex_wrap().gap(px(8.)).children(choices))
    }

    fn home_card(&self, id: ElementId) -> Stateful<Div> {
        let theme = &self.theme;
        div()
            .id(id)
            .flex()
            .flex_grow(1.)
            .gap(px(6.))
            .p(px(12.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(mix(theme.background, theme.foreground, 14)))
            .cursor_pointer()
            .hover(|card| {
                card.bg(rgb(theme.surface))
                    .border_color(rgb(theme.primary()))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    fn home_starters(
        &self,
        chat: &ChatPane,
        project: Option<&crate::chat::home::Project>,
        cx: &mut Context<Self>,
    ) -> Div {
        let hues = Hues::of(&self.theme);
        let mut cards = Vec::new();
        if let Some(checks) = self.chat_main_ci(chat)
            && checks.outcome() == Some(Outcome::Failed)
            && project.is_none_or(|repo| repo.branch.as_deref() == Some(&checks.branch))
        {
            let branch = safe_text(&checks.branch, 128);
            let detail = format!("{branch} · {}", main_ci::summary(checks));
            cards.push((
                "chat-home-ci",
                icon("icons/error.svg", hues.red),
                fl!("chat-home-ci"),
                detail,
                fl!(
                    "chat-home-fix",
                    branch = branch,
                    commit = checks.short_oid().to_owned()
                ),
            ));
        }
        if let Some(repo) = project {
            if let Some(item) = self.chat_review_request(&repo.common, cx) {
                let id = safe_text(&item.identifier, 40);
                cards.push((
                    "chat-home-review",
                    icon("icons/pull-request.svg", hues.blue),
                    fl!("chat-home-review", id = id.clone()),
                    safe_text(&item.title, 120),
                    fl!("chat-home-review-prompt", id = id),
                ));
            }
            if let Some((id, text)) = &repo.handoff {
                cards.push((
                    "chat-home-handoff",
                    icon("icons/sparkles.svg", hues.purple),
                    fl!("chat-home-handoff"),
                    safe_text(text, 120),
                    fl!("chat-home-continue", id = id.to_string()),
                ));
            }
        }
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .children(cards.into_iter().map(|(id, mark, title, detail, prompt)| {
                let pane = chat.target.pane_id.clone();
                self.home_card(id.into())
                    .debug_selector(move || id.into())
                    .flex_col()
                    .flex_basis(px(170.))
                    .min_w_0()
                    .child(mark)
                    .child(
                        div()
                            .truncate()
                            .text_color(rgb(self.theme.foreground))
                            .text_size(px(self.chat_text_size()))
                            .font_weight(FontWeight::MEDIUM)
                            .child(title),
                    )
                    .child(div().truncate().child(detail))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let Some(input) = this
                            .chats
                            .pane(&pane)
                            .filter(|chat| chat.shows_home())
                            .and_then(|chat| chat.composer.clone())
                        else {
                            return;
                        };
                        this.focus_chat(&pane, window, cx);
                        input.update(cx, |input, cx| {
                            let text = if input.text().is_empty() {
                                prompt.clone()
                            } else {
                                format!("{}\n{prompt}", input.text())
                            };
                            input.set_text_at(&text, text.len(), cx);
                        });
                    }))
            }))
    }

    fn home_sessions(
        &self,
        chat: &ChatPane,
        repo: &crate::chat::home::Project,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let theme = &self.theme;
        let now = crate::memory::io::now_unix();
        let rows = self
            .home_recent(repo)
            .iter()
            .filter(|row| !resume::runs(chat.session.transcript(), &row.session))
            .take(3);
        let mut rows = rows.peekable();
        rows.peek()?;
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .pb(px(4.))
                        .child(fl!("chat-home-recent", repo = safe_text(&repo.label, 80))),
                )
                .children(rows.enumerate().map(|(index, row)| {
                    let pane = chat.target.pane_id.clone();
                    let picked = row.clone();
                    div()
                        .id(("chat-home-recent", index))
                        .debug_selector(move || format!("chat-home-recent-{index}"))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(6.))
                        .py(px(5.))
                        .rounded(px(corners::SMALL))
                        .cursor_pointer()
                        .hover(|row| row.bg(rgb(theme.active)))
                        .child(icon("icons/chat.svg", theme.muted))
                        .child(div().flex_1().min_w_0().truncate().child(
                            row.title.as_deref().map_or_else(
                                || fl!("chat-resume-untitled"),
                                |title| safe_text(title, 120),
                            ),
                        ))
                        .children(row.updated_at.map(|at| {
                            div()
                                .text_color(rgb(theme.muted))
                                .child(crate::ago::text(crate::ago::since(at / 1000, now)))
                        }))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.pick_chat_resume(&pane, picked.clone(), window, cx)
                        }))
                })),
        )
    }
}
