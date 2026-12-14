//! A single, isolated naming action for both tabs and workspaces.

use crate::{SheprdWindow, i18n::fl, menu::danger};
use gpui::{prelude::*, *};

impl SheprdWindow {
    /// The naming row of the open rename dialog, when it offers naming.
    pub(crate) fn render_naming(&self, cx: &mut Context<Self>) -> Option<Div> {
        let naming = self.menu.naming.as_ref()?;
        let theme = &self.theme;
        let busy = naming.is_running();
        let button = div()
            .id("naming-alone")
            .debug_selector(|| "naming-alone".into())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(crate::config::corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .text_color(rgb(theme.subtext()))
            .child(
                svg()
                    .path("icons/sparkles.svg")
                    .size(px(14.))
                    .flex_none()
                    .text_color(rgb(theme.muted)),
            )
            .child(if busy {
                fl!("naming-running")
            } else {
                fl!("naming-with-agent", agent = naming.agent().display_name())
            })
            .when(busy, |button| {
                button.opacity(0.6).cursor(CursorStyle::OperationNotAllowed)
            })
            .when(!busy, |button| {
                button
                    .cursor_pointer()
                    .hover(|button| button.bg(rgb(theme.active)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.start_naming(window, cx);
                    }))
            });
        let row = div().flex().child(button);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(row)
                .children(naming.error().map(|error| {
                    div()
                        .debug_selector(|| "naming-error".into())
                        // No width of its own, so the dialog sets it and the
                        // message wraps inside it.
                        .w_0()
                        .min_w_full()
                        .text_color(danger(theme))
                        .child(error.to_owned())
                })),
        )
    }
}
