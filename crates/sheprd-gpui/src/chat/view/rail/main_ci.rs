//! The rail's CI section for a chat on the default branch: the newest
//! commit's run, its verdict in the header, and each check that failed or
//! still runs, so a person sees whether `main` is green without GitHub.

use super::{Heading, Hues, LINE, ROWS, chat_section_rows};
use crate::{
    SheprdWindow,
    chat::{chats::ChatPane, rail_folds::RailSection},
    config::corners,
    fonts::StyledFont,
    i18n::fl,
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use sheprd_github::pull_request::Outcome;

/// The glyph and hue a check's outcome shows with.
fn mark(outcome: Option<Outcome>, hues: &Hues, muted: u32, accent: u32) -> (&'static str, u32) {
    match outcome {
        Some(Outcome::Passed) => ("✓", hues.green),
        Some(Outcome::Failed) => ("✕", hues.red),
        Some(Outcome::Pending) => ("◌", accent),
        Some(Outcome::Skipped) | None => ("–", muted),
    }
}

impl SheprdWindow {
    pub(super) fn render_chat_rail_main_ci(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let checks = self.chat_main_ci(chat)?;
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let accent = crate::menu::accent(theme);
        let small = self.chat_small_text();
        let outcome = checks.outcome();
        let (glyph, hue) = mark(outcome, &hues, theme.muted, theme.primary());
        let runs = checks.runs_url.clone();
        let commit = div()
            .id("chat-rail-main-ci-commit")
            .debug_selector(|| "chat-rail-main-ci-commit".into())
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
            .child(div().flex_none().text_color(rgb(hue)).child(glyph))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(safe_text(&checks.headline, 200)),
            )
            .child(
                div()
                    .flex_none()
                    .text_font(&self.config.terminal)
                    .text_color(rgb(theme.muted))
                    .child(checks.short_oid().to_owned()),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_: &ClickEvent, _, cx| {
                cx.stop_propagation();
                cx.open_url(&runs);
            });
        // Only what needs a look: failures first, then what still runs.
        let mut shown: Vec<_> = checks
            .checks()
            .filter(|check| matches!(check.outcome, Outcome::Failed | Outcome::Pending))
            .collect();
        shown.sort_by_key(|check| check.outcome != Outcome::Failed);
        let count = shown.len();
        let rows = shown
            .into_iter()
            .take(ROWS)
            .enumerate()
            .map(|(index, check)| {
                let (glyph, hue) = mark(Some(check.outcome), &hues, theme.muted, theme.primary());
                let url = check.url.map(str::to_owned);
                div()
                    .id(("chat-rail-main-ci-check", index))
                    .debug_selector(move || format!("chat-rail-main-ci-check-{index}"))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .mx(px(-4.))
                    .px(px(4.))
                    .pl(px(21.))
                    .py(px(1.))
                    .rounded(px(corners::SMALL))
                    .text_size(small * 0.92)
                    .child(div().flex_none().text_color(rgb(hue)).child(glyph))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(safe_text(check.name, 128)),
                    )
                    .when_some(url, |row, url| {
                        row.cursor_pointer()
                            .hover(|row| row.bg(rgb(theme.active)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(move |_: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                cx.open_url(&url);
                            })
                    })
            })
            .collect::<Vec<_>>();
        let body = div()
            .debug_selector(|| "chat-main-ci".into())
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(commit)
            .children(rows)
            .children(self.chat_rail_more(count));
        let badge_color = match outcome {
            Some(Outcome::Passed) => rgb(hues.green),
            Some(Outcome::Failed) => rgb(hues.red),
            Some(Outcome::Pending) => accent,
            _ => rgb(theme.muted),
        };
        Some(self.render_chat_rail_section(
            chat,
            RailSection::MainCi,
            Heading {
                badge_color,
                action: None,
                below_header: None,
                full: (chat_section_rows(count) + 1.) * LINE,
                step: None,
                summary: crate::chat::main_ci::summary(checks),
                title: fl!("chat-rail-main-ci", branch = checks.branch.clone()),
            },
            body,
            cx,
        ))
    }
}
