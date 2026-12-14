//! The new worktree dialog's branch form, in two columns so it fits the
//! dialog without scrolling. The left holds what the checkout is for: its
//! name, the first prompt, and the agent that takes it. The right holds
//! where it is made: the host, branch, base, backend, and the folder.

use crate::{SheprdWindow, dispatch::Destination, i18n::fl, menu::worktree_backend::Backend};
use gpui::{prelude::*, *};

/// The right column's width, in multiples of the UI font size.
const WHERE_WIDTH: f32 = 19.;

impl SheprdWindow {
    pub(super) fn render_new_worktree_form(
        &self,
        destination: Destination<'_>,
        creating: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let font = &self.config.ui;
        let caption = |text: String| {
            div()
                .flex_none()
                .text_size(px(font.size * 0.85))
                .text_color(rgb(theme.muted))
                .child(text)
        };
        let Some(source) = &self.menu.worktree else {
            return div();
        };
        // Set each frame, like the caption beside it, so the accessible name
        // follows a language change; unchanged is a no-op.
        source.name.update(cx, |input, cx| {
            input.set_label(&fl!("worktree-source-name"), cx);
        });
        let known_host = !matches!(destination, Destination::Sandbox(_));
        let t3 = self.worktree_backend() == Backend::T3;
        let unasked = self.worktree_prompt_unasked();
        let typed = self.worktree_prompt_typed(cx);
        let prompt = source.prompt.clone();
        let prompt_focus = prompt.read(cx).focus.clone();
        let prompt_frame = div()
            .id("worktree-prompt")
            .debug_selector(|| "worktree-prompt".into())
            .flex_1()
            .min_h(px(font.line_height() * 3. + 14.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(crate::config::corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .cursor_text()
            // A click below the text still lands in the field.
            .on_click(move |_, window, cx| window.focus(&prompt_focus, cx))
            .child(prompt);
        let left = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(6.))
            .child(caption(fl!("workspace-dialog-name")))
            .child(
                div()
                    .debug_selector(|| "worktree-name".into())
                    .child(source.name.clone()),
            )
            .child(caption(fl!("worktree-prompt-label")))
            .child(prompt_frame)
            // Said only once a prompt is typed, so an empty field stays quiet;
            // its line is kept either way, so the field never jumps.
            .child(
                div()
                    .flex_none()
                    .h(px(font.line_height()))
                    .truncate()
                    .text_color(rgb(theme.subtext()))
                    .children(unasked.filter(|_| typed).map(|why| {
                        div()
                            .debug_selector(|| "worktree-prompt-unasked".into())
                            .child(why)
                    })),
            )
            .children(
                self.menu
                    .landing
                    .as_ref()
                    .filter(|_| known_host && !t3)
                    .map(|picker| self.render_landing(picker, cx)),
            );
        let right = div()
            .debug_selector(|| "worktree-where".into())
            .flex()
            .flex_col()
            .flex_none()
            .w(px(font.size * WHERE_WIDTH))
            .gap(px(6.))
            .children(self.menu.dispatch.as_ref().map(|picker| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(caption(fl!("worktree-prompt-where")))
                    .child(self.render_host_column(picker, cx))
            }))
            .child(caption(fl!("workspace-dialog-branch")))
            .child(self.render_dialog_input(cx))
            .child(caption(fl!("workspace-dialog-base")))
            .child(self.render_worktree_base(creating, cx))
            .child(caption(fl!("workspace-dialog-backend")))
            .child(self.render_worktree_backend(creating, cx))
            .when(t3, |right| {
                right.child(
                    div()
                        .text_color(rgb(theme.subtext()))
                        .child(fl!("workspace-dialog-t3-pair")),
                )
            });
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap(px(14.))
            .child(left)
            .child(right)
    }

    /// What creating does, with what it starts from, as the footer's
    /// folder says on hover: it never grants the repository trust.
    pub(in crate::menu) fn new_worktree_creates(&self, destination: Destination<'_>) -> String {
        let base = self
            .menu
            .worktree_source()
            .map(|source| source.base.label())
            .or_else(|| {
                self.menu
                    .target
                    .as_ref()
                    .map(|target| target.base_label().to_owned())
            })
            .unwrap_or_default();
        let base = base.as_str();
        match destination {
            Destination::Host(host) if host.repository == crate::dispatch::Repository::Missing => {
                fl!(
                    "workspace-dialog-creates-on-clone",
                    base = base,
                    host = host.label.as_str()
                )
            }
            Destination::Host(host) => fl!(
                "workspace-dialog-creates-on",
                base = base,
                host = host.label.as_str()
            ),
            Destination::Sandbox(sandbox) => fl!(
                "workspace-dialog-creates-in",
                machine = crate::dispatch::sandbox_words(sandbox),
                base = base
            ),
            Destination::Here => fl!("workspace-dialog-creates-here", base = base),
        }
    }

    /// Where the checkout goes, as the footer shows it beside the buttons.
    pub(in crate::menu) fn new_worktree_folder(&self, destination: Destination<'_>) -> String {
        match destination {
            Destination::Host(host) => {
                fl!("workspace-dialog-host-chooses", host = host.label.as_str())
            }
            Destination::Sandbox(_) => fl!("workspace-dialog-its-daemon-chooses"),
            Destination::Here => self.checkout_preview(),
        }
    }
}
