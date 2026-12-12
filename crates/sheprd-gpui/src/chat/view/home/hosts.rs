//! The destination of a first prompt. Keep the endpoint's route as well
//! as its id so an edited device cannot receive a draft meant for another.

use super::{ChatPane, Menu, icon};
use crate::{SheprdWindow, config::corners, dispatch, i18n::fl, notifications::safe_text};
use gpui::{prelude::*, *};

impl SheprdWindow {
    pub(crate) fn home_hosts_open(&self) -> bool {
        self.chats
            .panes()
            .any(|chat| chat.menu == Some(Menu::HomeHosts) && chat.shows_home())
    }

    pub(super) fn home_location(&self, chat: &ChatPane, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let ready = self.home_workspace(chat).is_some()
            && Self::home_agent(chat.session.transcript()).is_some();
        let host = match &chat.place.host {
            Some((id, target)) => self
                .endpoints
                .iter()
                .find(|ep| ep.id == *id && ep.connection.target == *target)
                .map_or_else(|| fl!("dispatch-tag-offline"), |ep| ep.label.clone()),
            None => self
                .chat_host_label(&chat.target.route)
                .unwrap_or_else(|| fl!("chat-home-local")),
        };
        let key = chat.target.pane_id.clone();
        let open = chat.menu == Some(Menu::HomeHosts);
        let button = div()
            .id("chat-home-host")
            .debug_selector(|| "chat-home-host".into())
            .flex()
            .items_center()
            .min_w_0()
            .gap(px(5.))
            .px(px(6.))
            .py(px(5.))
            .rounded(px(corners::CONTROL))
            .cursor_pointer()
            .when(open, |row| row.bg(rgb(theme.active)))
            .hover(|row| row.bg(rgb(theme.active)))
            .child(icon("icons/computer.svg", theme.subtext()))
            .child(
                div()
                    .min_w_0()
                    .max_w(px(165.))
                    .truncate()
                    .child(safe_text(&host, 80)),
            )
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
                this.toggle_chat_menu(&key, Menu::HomeHosts, window, cx)
            }));
        let choices = [
            (false, "chat-home-here", fl!("chat-home-here")),
            (true, "chat-home-worktree", fl!("chat-home-worktree")),
        ]
        .into_iter()
        .map(|(worktree, id, label)| {
            let key = chat.target.pane_id.clone();
            let selected = chat.place.worktree == worktree;
            let enabled = !worktree || ready;
            div()
                .id(id)
                .debug_selector(move || id.into())
                .rounded(px(corners::SMALL))
                .px(px(8.))
                .py(px(3.))
                .child(label)
                .when(selected, |row| {
                    row.bg(rgb(theme.active)).text_color(rgb(theme.foreground))
                })
                .when(!enabled, |row| row.opacity(0.55))
                .when(enabled, |row| {
                    row.cursor_pointer()
                        .hover(|row| row.bg(rgb(theme.active)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(pane) = this.chats.pane_mut(&key) {
                                pane.place.worktree = worktree;
                                pane.menu = None;
                                pane.error = None;
                                cx.notify();
                            }
                        }))
                })
        });
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .child(button)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .rounded(px(corners::CONTROL))
                    .border_1()
                    .border_color(rgb(theme.active))
                    .p(px(2.))
                    .children(choices),
            )
    }

    pub(super) fn home_hosts(&self, chat: &ChatPane, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let repo = self
            .home_project(chat)
            .map_or("", |repo| repo.label.as_str());
        let ready = self.home_workspace(chat).is_some()
            && Self::home_agent(chat.session.transcript()).is_some();
        let candidates = self.dispatch_candidates(repo, cx);
        let rows = candidates
            .into_iter()
            .enumerate()
            .map(|(index, candidate)| {
                let key = chat.target.pane_id.clone();
                let target = self
                    .endpoints
                    .iter()
                    .find(|ep| ep.id == candidate.endpoint_id)
                    .map(|ep| ep.connection.target.clone());
                let selected = chat
                    .place
                    .host
                    .as_ref()
                    .map_or(candidate.current, |(id, route)| {
                        *id == candidate.endpoint_id && target.as_ref() == Some(route)
                    });
                let enabled = candidate.current || (ready && candidate.online && target.is_some());
                let status = if candidate.online {
                    let load = dispatch::cpu(&candidate)
                        .map(|cpu| format!(" · {cpu:.0}% CPU"))
                        .unwrap_or_default();
                    format!(
                        "{}{} · {}",
                        fl!("chat-home-online"),
                        load,
                        fl!("dispatch-agents-working", count = candidate.working)
                    )
                } else {
                    fl!("dispatch-tag-offline")
                };
                let host = target
                    .filter(|_| !candidate.current)
                    .map(|target| (candidate.endpoint_id, target));
                self.home_card(("chat-home-machine", index).into())
                    .debug_selector(move || format!("chat-home-machine-{index}"))
                    .flex_basis(relative(0.47))
                    .min_w(px(200.))
                    .items_center()
                    .when(selected, |row| {
                        row.border_color(rgb(theme.primary()))
                            .bg(rgb(theme.surface))
                    })
                    .child(icon("icons/computer.svg", theme.subtext()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(theme.foreground))
                                    .child(safe_text(&candidate.label, 80)),
                            )
                            .child(div().truncate().child(status)),
                    )
                    .when(selected, |row| {
                        row.child(icon("icons/check.svg", theme.primary()))
                    })
                    .when(!enabled, |row| row.opacity(0.55).cursor_default())
                    .when(enabled, |row| {
                        row.on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(pane) = this.chats.pane_mut(&key) {
                                pane.place.host = host.clone();
                                pane.error = None;
                            }
                            this.toggle_chat_menu(&key, Menu::HomeHosts, window, cx);
                        }))
                    })
            });
        let key = chat.target.pane_id.clone();
        let pair = key.clone();
        div()
            .debug_selector(|| "chat-home-hosts".into())
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_color(rgb(theme.foreground))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("chat-home-hosts"))
                    .child(
                        div()
                            .id("chat-home-host-close")
                            .p(px(5.))
                            .cursor_pointer()
                            .rounded(px(corners::SMALL))
                            .hover(|row| row.bg(rgb(theme.active)))
                            .child(icon("icons/close.svg", theme.foreground))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.toggle_chat_menu(&key, Menu::HomeHosts, window, cx)
                            })),
                    ),
            )
            .child(div().flex().flex_wrap().gap(px(8.)).children(rows))
            .child(
                div()
                    .id("chat-home-pair")
                    .cursor_pointer()
                    .py(px(6.))
                    .text_color(rgb(theme.primary()))
                    .child(fl!("chat-home-pair"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.toggle_chat_menu(&pair, Menu::HomeHosts, window, cx);
                        this.open_device_setup(window, cx);
                    })),
            )
    }
}
