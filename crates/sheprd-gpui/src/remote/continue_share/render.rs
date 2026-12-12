//! Drawing the "Continue a shared session" sheet, in the share dialog's
//! style: its header, boxes, segments, and buttons.
// i18n: migrated

use super::{ContinueShare, Control, Phase, Role, Shared, fetch};
use crate::fonts::StyledFont;
use crate::{
    SheprdWindow,
    config::{Theme, corners},
    i18n::fl,
    remote::{
        dialog::{Tone, button},
        share::render::segment,
    },
};
use gpui::{prelude::*, *};

impl SheprdWindow {
    pub(in crate::remote) fn render_continue_share(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let Some(sheet) = &self.menu.continue_share else {
            return div();
        };
        let small = px((self.config.ui.size - 1.).max(10.));
        let sheet_div = div()
            .debug_selector(|| "continue-share".into())
            .flex()
            .flex_col()
            .p(px(12.))
            .gap(px(10.))
            .child(self.render_continue_share_header(sheet, theme, small, cx));
        match &sheet.phase {
            Phase::Loading => sheet_div
                .child(
                    boxed(theme)
                        .debug_selector(|| "continue-share-loading".into())
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(crate::progress::spinner(
                            "continue-share-spinner",
                            14.,
                            rgb(theme.subtext()),
                        ))
                        .child(
                            div()
                                .text_color(rgb(theme.subtext()))
                                .child(fl!("continue-share-loading")),
                        ),
                )
                .child(footer(theme, None, cx)),
            Phase::Failed(error) => sheet_div
                .child(self.render_continue_share_failure(error, theme, small, cx))
                .child(footer(theme, None, cx)),
            Phase::Ready(shared) => sheet_div
                .child(self.render_continue_share_folder(sheet, theme, small, cx))
                .child(self.render_continue_share_agents(sheet, theme, small, cx))
                .child(render_preview(shared, theme, small))
                .child(
                    boxed(theme)
                        .debug_selector(|| "continue-share-warning".into())
                        .flex_row()
                        .items_start()
                        .gap(px(6.))
                        .text_size(small)
                        .child(
                            svg()
                                .path("icons/shield.svg")
                                .size(px(12.))
                                .mt(px(2.))
                                .flex_none()
                                .text_color(rgb(theme.foreground)),
                        )
                        .child(div().flex_1().child(fl!("continue-share-warning"))),
                )
                .children(sheet.error().map(|error| {
                    div()
                        .debug_selector(|| "continue-share-error".into())
                        .text_size(small)
                        .text_color(crate::menu::danger(theme))
                        .child(crate::notifications::safe_text(error, 240))
                }))
                .child(footer(
                    theme,
                    Some(self.render_continue_share_start(sheet, theme, cx)),
                    cx,
                )),
        }
    }

    fn render_continue_share_header(
        &self,
        sheet: &ContinueShare,
        theme: &Theme,
        small: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let subline = match &sheet.phase {
            Phase::Ready(shared) => fl!(
                "continue-share-subline",
                agent = crate::notifications::safe_text(&shared.transcript.agent, 40),
                relay = shared.relay.clone(),
                count = shared.messages
            ),
            Phase::Loading | Phase::Failed(_) => fl!(
                "continue-share-subline-relay",
                relay = crate::notifications::safe_text(sheet.link.host(), 80)
            ),
        };
        div()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(fl!("continue-share-title")),
                    )
                    .child(
                        div()
                            .debug_selector(|| "continue-share-subline".into())
                            .text_size(small)
                            .text_color(rgb(theme.subtext()))
                            .child(subline),
                    ),
            )
            .child(
                div()
                    .id("continue-share-close-x")
                    .size(px(22.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(corners::CONTROL))
                    .cursor_pointer()
                    .hover(|btn| btn.bg(rgb(theme.active)))
                    .child(
                        svg()
                            .path("icons/close.svg")
                            .size(px(12.))
                            .text_color(rgb(theme.subtext())),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.dismiss_menu(window, cx);
                    })),
            )
    }

    fn render_continue_share_failure(
        &self,
        error: &fetch::Error,
        theme: &Theme,
        small: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let (title, next, retry) = failure_text(error);
        boxed(theme)
            .debug_selector(|| "continue-share-failed".into())
            .gap(px(4.))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(crate::menu::danger(theme))
                    .child(title),
            )
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(next),
            )
            .when(retry, |el| {
                el.child(
                    div().flex().justify_end().child(
                        button(
                            theme,
                            "continue-share-retry",
                            fl!("continue-share-retry"),
                            Tone::Plain,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.read_continue_share(cx);
                        })),
                    ),
                )
            })
    }

    fn render_continue_share_folder(
        &self,
        sheet: &ContinueShare,
        theme: &Theme,
        small: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let folder = sheet.folder.as_ref().map_or_else(
            || fl!("continue-share-folder-none"),
            |folder| crate::notifications::safe_text(&folder.to_string_lossy(), 200),
        );
        row(theme, small, fl!("continue-share-folder")).child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .debug_selector(|| "continue-share-folder".into())
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(corners::CONTROL))
                        .bg(rgb(theme.background))
                        .border_1()
                        .border_color(rgb(theme.active))
                        .text_font(&self.config.terminal)
                        .text_size(small)
                        .child(folder),
                )
                .child(
                    button(
                        theme,
                        "continue-share-choose",
                        fl!("continue-share-choose"),
                        Tone::Plain,
                        !sheet.starting(),
                    )
                    .when(sheet.keyed() == Some(Control::Folder), |btn| {
                        keyed_ring(btn, theme)
                    })
                    .when(!sheet.starting(), |btn| {
                        btn.on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.choose_share_folder(cx);
                        }))
                    }),
                ),
        )
    }

    fn render_continue_share_agents(
        &self,
        sheet: &ContinueShare,
        theme: &Theme,
        small: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let label = row(theme, small, fl!("continue-share-agent"));
        let Some(agents) = self.share_agents() else {
            return label.child(
                div()
                    .debug_selector(|| "continue-share-agents-loading".into())
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("continue-share-agents-loading")),
            );
        };
        if agents.is_empty() {
            return label.child(
                div()
                    .debug_selector(|| "continue-share-agents-none".into())
                    .text_size(small)
                    .text_color(crate::menu::danger(theme))
                    .child(fl!("continue-share-agents-none")),
            );
        }
        let chosen = sheet.agent_in(&agents);
        let starting = sheet.starting();
        let keyed = sheet.keyed() == Some(Control::Agent);
        label.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .text_size(small)
                .children(agents.into_iter().map(|agent| {
                    segment(
                        theme,
                        SharedString::from(format!("continue-share-agent-{}", agent.name())),
                        agent.display_name().to_owned(),
                        chosen == Some(agent),
                    )
                    .flex_none()
                    .when(keyed && chosen == Some(agent), |segment| {
                        keyed_ring(segment, theme)
                    })
                    .when(!starting, |segment| {
                        segment.on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.pick_share_agent(agent, cx);
                        }))
                    })
                })),
        )
    }

    fn render_continue_share_start(
        &self,
        sheet: &ContinueShare,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let enabled = self.can_start_continue_share();
        let label = if sheet.starting() {
            fl!("continue-share-starting")
        } else {
            fl!("continue-share-start")
        };
        button(theme, "continue-share-start", label, Tone::Primary, enabled)
            .when(enabled && self.menu.opened_without_user_gesture, |btn| {
                self.explicit_confirmation(btn)
            })
            .when(enabled, |btn| {
                btn.on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.start_continue_share(window, cx);
                }))
            })
    }
}

/// The ring on the control the keyboard is on.
fn keyed_ring(control: Stateful<Div>, theme: &Theme) -> Stateful<Div> {
    control.border_2().border_color(rgb(theme.primary()))
}

/// The share dialog's inset box.
fn boxed(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .p(px(8.))
        .rounded(px(corners::CONTROL))
        .bg(rgb(theme.background))
        .border_1()
        .border_color(rgb(theme.active))
}

/// A labelled row; the caller adds its control.
fn row(theme: &Theme, small: Pixels, label: String) -> Div {
    div().flex().flex_col().gap(px(4.)).child(
        div()
            .text_size(small)
            .text_color(rgb(theme.subtext()))
            .child(label),
    )
}

fn render_preview(shared: &Shared, theme: &Theme, small: Pixels) -> Div {
    row(theme, small, fl!("continue-share-preview")).child(
        boxed(theme)
            .debug_selector(|| "continue-share-preview".into())
            .gap(px(4.))
            .when(shared.preview.is_empty(), |el| {
                el.child(
                    div()
                        .text_size(small)
                        .text_color(rgb(theme.subtext()))
                        .child(fl!("continue-share-preview-empty")),
                )
            })
            .children(shared.preview.iter().map(|(role, text)| {
                let role = match role {
                    Role::User => fl!("continue-share-role-user"),
                    Role::Agent => fl!("continue-share-role-agent"),
                };
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(6.))
                    .text_size(small)
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(theme.subtext()))
                            .child(role),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(text.clone()))
            })),
    )
}

/// Cancel, and the primary button when there is one.
fn footer(theme: &Theme, primary: Option<Stateful<Div>>, cx: &mut Context<SheprdWindow>) -> Div {
    div()
        .flex()
        .justify_end()
        .gap(px(8.))
        .pt(px(2.))
        .child(
            button(
                theme,
                "continue-share-cancel",
                fl!("continue-share-cancel"),
                Tone::Plain,
                true,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.dismiss_menu(window, cx);
            })),
        )
        .children(primary)
}

/// What went wrong, what to do next, and whether trying again may help.
pub(super) fn failure_text(error: &fetch::Error) -> (String, String, bool) {
    use fetch::Error;
    match error {
        Error::InvalidLink => (
            fl!("continue-share-invalid"),
            fl!("continue-share-invalid-next"),
            false,
        ),
        Error::Gone => (
            fl!("continue-share-gone"),
            fl!("continue-share-gone-next"),
            false,
        ),
        Error::Expired => (
            fl!("continue-share-expired"),
            fl!("continue-share-expired-next"),
            false,
        ),
        Error::Offline | Error::TimedOut => (
            fl!("continue-share-offline"),
            fl!("continue-share-offline-next"),
            true,
        ),
        Error::Version => (
            fl!("continue-share-version"),
            fl!("continue-share-version-next"),
            false,
        ),
        Error::Missing | Error::Outdated => (
            fl!("continue-share-helper"),
            fl!("continue-share-helper-next"),
            false,
        ),
        Error::Run(_) | Error::TooLarge | Error::Malformed(_) => (
            fl!("continue-share-failed"),
            fl!("continue-share-failed-next"),
            true,
        ),
        Error::Failed(reason) => (
            fl!("continue-share-failed"),
            fl!("continue-share-failed-reason", reason = reason.clone()),
            true,
        ),
    }
}
