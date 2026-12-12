//! Renders the Install Herdr modal page.
// i18n: migrated

use crate::{SheprdWindow, direction::Logical, i18n::fl};
use gpui::{prelude::*, *};

impl SheprdWindow {
    pub(super) fn render_install_page(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        div()
            .flex()
            .flex_col()
            .child(div().p(px(8.)).child(fl!("menu-chrome-install-title")))
            .child(div().p(px(8.)).child(fl!("menu-chrome-install-note")))
            .child(
                div()
                    .row()
                    .flex_wrap()
                    .gap(px(8.))
                    .p(px(8.))
                    .child(
                        div()
                            .id("menu-install")
                            .debug_selector(|| "menu-install".into())
                            .p(px(8.))
                            .rounded(px(crate::config::corners::CONTROL))
                            .bg(rgb(theme.active))
                            .cursor_pointer()
                            .child(fl!("menu-chrome-install"))
                            .on_click(|_, _, cx| {
                                cx.stop_propagation();
                                cx.open_url(crate::constants::HERDR_WEBSITE);
                            }),
                    )
                    .child(
                        div()
                            .id("menu-dismiss")
                            .debug_selector(|| "menu-dismiss".into())
                            .p(px(8.))
                            .rounded(px(crate::config::corners::CONTROL))
                            .hover(|button| button.bg(rgb(theme.active)))
                            .cursor_pointer()
                            .child(fl!("menu-chrome-dismiss"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.dismiss_menu(window, cx);
                            })),
                    ),
            )
    }
}
