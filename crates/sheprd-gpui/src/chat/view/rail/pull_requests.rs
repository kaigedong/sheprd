//! The rail's Pull requests section: the pull request of the branch the
//! chat's checkout has out, colored as its badge is, with its branch, merge
//! state, and CI (see `checks`) when known. Every other one the agent worked
//! on or read follows under Mentioned, newest first, muted and without them.

use super::{Heading, LINE, ROWS, chat_rail_badge, chat_section_rows};
use crate::{
    SheprdWindow,
    chat::{Surface, chats::ChatPane, rail_folds::RailSection},
    config::corners,
    fonts::StyledFont,
    i18n::fl,
    notifications::safe_text,
    pull_request::{Tone, tone_color},
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::PullRequest;
use sheprd_github::pull_request::MergeState;

/// What a row shows of a pull request beyond its number.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Known {
    pub(crate) title: Option<String>,
    pub(crate) tone: Option<Tone>,
}

/// The tone a listed item's own state word gives, when it settles one:
/// what the section knows of a pull request no checkout looked up.
pub(super) fn state_tone(state: &str) -> Option<Tone> {
    match state.to_ascii_lowercase().as_str() {
        "merged" => Some(Tone::Merged),
        "closed" => Some(Tone::Attention),
        _ => None,
    }
}

impl SheprdWindow {
    /// The pull request of the branch the chat's workspace has out, as its
    /// sidebar row knows it, whether or not the agent touched it.
    pub(crate) fn chat_own_pull_request(&self, chat: &ChatPane) -> Option<PullRequest> {
        let (index, id) = match &chat.target.surface {
            Surface::Herdr => {
                let snapshot = self.live.snapshot.as_deref()?;
                let pane = snapshot
                    .panes
                    .iter()
                    .find(|pane| pane.pane_id == chat.target.pane_id)?;
                (self.selected_endpoint, pane.workspace_id.clone())
            }
            Surface::Core(_) | Surface::RemoteCore { .. } => {
                let tab = match &chat.target.surface {
                    Surface::RemoteCore { host, terminal } => {
                        self.core_terminals.tab_of_on(host, terminal)
                    }
                    Surface::Core(terminal) => self.core_terminals.tab_of(terminal),
                    Surface::Herdr => None,
                }?;
                let (scope, id) = self.core_terminals.tab_workspace(tab)?;
                let index = self
                    .endpoints
                    .iter()
                    .position(|endpoint| crate::browser::scope(endpoint) == *scope)?;
                (index, id.clone())
            }
        };
        let view = self.endpoint_pr_view(index)?;
        let sessions = self.sessions(index);
        let workspace = sessions.each().find_map(|session| session.workspace(&id))?;
        PullRequest::parse(&self.cached_workspace_pr(&view, workspace)?.url)
    }

    /// Records `pr` as what a lookup found for the branch of the Herdr 1
    /// workspace holding `pane`.
    #[cfg(any(test, feature = "mockup"))]
    pub(crate) fn seed_chat_own_pull_request(
        &mut self,
        pane: &str,
        pr: sheprd_github::pull_request::PullRequest,
    ) {
        let sessions = self.sessions(self.selected_endpoint);
        let input = self.live.snapshot.as_deref().and_then(|snapshot| {
            let pane = snapshot.panes.iter().find(|shown| shown.pane_id == pane)?;
            let workspace = sessions.herdr_1.as_ref()?.workspace(&pane.workspace_id)?;
            crate::pull_request::session_workspace_input(
                workspace,
                &crate::pull_request::Origin::Local,
            )
        });
        if let Some(input) = input {
            self.seed_pr(input, pr, std::time::Instant::now());
        }
    }

    /// What the app's pull request lookups, or else the Pull requests
    /// section, know of `pull`.
    pub(crate) fn chat_pull_request_known(&self, pull: &PullRequest, cx: &App) -> Known {
        if let Some(pr) = self.rail_pull_request(&pull.url) {
            return Known {
                title: Some(pr.title.clone()),
                tone: Some(pr.tone()),
            };
        }
        let Some(view) = self.section_view() else {
            return Known::default();
        };
        view.read(cx)
            .pull_request_at(&pull.url)
            .map(|item| Known {
                title: Some(item.title.clone()),
                tone: state_tone(&item.state),
            })
            .unwrap_or_default()
    }

    pub(super) fn render_chat_rail_pull_requests(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let own = self.chat_own_pull_request(chat);
        let mentioned: Vec<&PullRequest> = chat
            .session
            .transcript()
            .mentioned_pull_requests(own.as_ref())
            .collect();
        let count = mentioned.len() + usize::from(own.is_some());
        if count == 0 {
            return None;
        }
        let theme = &self.theme;
        let hues = super::super::Hues::of(theme);
        let small = self.chat_small_text();
        let mut rows = own
            .iter()
            .map(|pull| (pull, true))
            .chain(mentioned.iter().map(|pull| (*pull, false)))
            .take(ROWS)
            .enumerate()
            .map(|(index, (pull, own))| {
                let cached = own.then(|| self.rail_pull_request(&pull.url)).flatten();
                let known = self.chat_pull_request_known(pull, cx);
                let color = match known.tone {
                    _ if !own => theme.muted,
                    Some(tone) => tone_color(tone, theme),
                    None => theme.subtext(),
                };
                let url = pull.url.clone();
                let label = known.title.unwrap_or_else(|| pull.repo.clone());
                let title_row = div()
                    .id(("chat-rail-pull-request", index))
                    .debug_selector(move || format!("chat-rail-pull-request-{index}"))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .mx(px(-4.))
                    .px(px(4.))
                    .py(px(2.))
                    .rounded(px(corners::SMALL))
                    .cursor_pointer()
                    .hover(|row| row.bg(rgb(theme.active)))
                    .text_size(small)
                    .child(
                        svg()
                            .flex_none()
                            .path("icons/pull-request.svg")
                            .size(px(11.))
                            .text_color(rgb(color)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when(!own, |label| label.text_color(rgb(color)))
                            .child(safe_text(&label, 200)),
                    )
                    .child(chat_rail_badge(
                        format!("#{}", pull.number),
                        rgb(color),
                        small,
                    ))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        cx.open_url(&url);
                    });

                let details = cached.as_deref().map(|pr| {
                    let merge_chip = match pr.merge_state_status {
                        MergeState::Clean => Some((fl!("chat-rail-merge-clean"), hues.green)),
                        MergeState::Dirty => Some((fl!("chat-rail-merge-conflicts"), hues.red)),
                        MergeState::Blocked => Some((fl!("chat-rail-merge-blocked"), hues.yellow)),
                        MergeState::Behind => Some((fl!("chat-rail-merge-behind"), theme.muted)),
                        _ => None,
                    };
                    let mut col = div().flex().flex_col().gap(px(5.)).pl(px(17.));
                    if !pr.head_ref_name.is_empty() && !pr.base_ref_name.is_empty() {
                        col = col.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_size(small * 0.9)
                                .text_color(rgb(theme.muted))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_font(&self.config.terminal)
                                        .child(safe_text(&pr.head_ref_name, 64)),
                                )
                                .child(format!("→ {}", safe_text(&pr.base_ref_name, 32)))
                                .children(merge_chip.map(|(text, hue)| {
                                    div().ml_auto().flex_none().text_color(rgb(hue)).child(text)
                                })),
                        );
                    }
                    // Only the branch's own pull request has details, its CI,
                    // and, once it is ready, a button to merge it.
                    col.children(self.render_chat_rail_checks(chat, pr, index, cx))
                        .children(self.render_chat_rail_merge_now(chat, pr, cx))
                });

                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(title_row)
                    .children(details)
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        if !mentioned.is_empty() {
            let heading = div()
                .debug_selector(|| "chat-rail-mentioned".into())
                .text_size(small * 0.92)
                .text_color(rgb(theme.muted))
                .child(fl!("chat-rail-mentioned"));
            rows.insert(usize::from(own.is_some()), heading.into_any_element());
        }
        let body = div()
            .debug_selector(|| "chat-pull-requests".into())
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(rows)
            .children(self.chat_rail_more(count));
        Some(self.render_chat_rail_section(
            chat,
            RailSection::PullRequests,
            Heading {
                badge_color: rgb(theme.muted),
                action: None,
                below_header: None,
                full: chat_section_rows(count) * LINE * 2.5,
                step: None,
                summary: count.to_string(),
                title: fl!("chat-rail-pull-requests"),
            },
            body,
            cx,
        ))
    }
}
