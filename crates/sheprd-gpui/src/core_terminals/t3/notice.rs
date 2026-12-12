//! The notice shown when Sheprd could not sign in to the T3 Code server on
//! this computer on its own, or T3 later revoked its token: what went
//! wrong, and a button to try again.

use super::{Failure, T3};
use crate::{
    SheprdWindow,
    i18n::fl,
    remote::{DialogTone as Tone, dialog_button as button},
    window::NoticeCard,
};
use gpui::{prelude::*, *};

impl SheprdWindow {
    pub(crate) fn t3_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.notice_shown(NoticeCard::T3Connect) {
            return None;
        }
        let state = cx.global::<T3>();
        let pairing = state.pairing.is_some();
        let (title, detail, action) = match state.failure {
            Some(Failure::NoCommand) => (
                fl!("core-terminals-t3-failed"),
                fl!("core-terminals-t3-failed-no-command"),
                fl!("core-terminals-t3-retry"),
            ),
            Some(Failure::Other) => (
                fl!("core-terminals-t3-failed"),
                fl!("core-terminals-t3-failed-detail"),
                fl!("core-terminals-t3-retry"),
            ),
            None => (
                fl!("core-terminals-t3-signed-out"),
                fl!("core-terminals-t3-signed-out-detail"),
                fl!("core-terminals-t3-reconnect"),
            ),
        };
        let theme = &self.theme;
        let connect = button(
            theme,
            "t3-connect",
            if pairing {
                fl!("core-terminals-t3-connecting")
            } else {
                action
            },
            Tone::Primary,
            !pairing,
        )
        .map(|control| self.chrome_stop(crate::window::chrome_focus::Region::Notices, control))
        .when(!pairing, |control| {
            control.on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.connect_t3(cx);
            }))
        });
        let later = button(
            theme,
            "t3-not-now",
            fl!("core-terminals-t3-not-now"),
            Tone::Plain,
            true,
        )
        .map(|control| self.chrome_stop(crate::window::chrome_focus::Region::Notices, control))
        .on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            this.dismiss_t3(cx);
        }));
        let accent = theme.ink(theme.palette[4]);
        let card = div()
            .id("t3-notice")
            .debug_selector(|| "t3-notice".into())
            .min_w_0()
            .w_full()
            .max_w(px(360.))
            .occlude()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(10.))
            .rounded(px(crate::config::corners::PANEL))
            .border_1()
            .border_color(rgb(accent))
            .bg(rgb(theme.surface))
            .text_color(rgb(theme.foreground))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().text_color(rgb(theme.muted)).child(detail))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(later)
                    .child(connect),
            )
            .children(self.overlay_probe(crate::browser::Overlay::Notice(NoticeCard::T3Connect)));
        Some(card.into_any_element())
    }
}
