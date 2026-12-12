//! The share dialog's link-preview card: the owner's pick, the image the host
//! drew for it, and what the created link actually shows.
// i18n: migrated

use super::{PreviewState, ShareDialog, render::segment};
use crate::{
    SheprdWindow,
    config::{Theme, corners},
    i18n::fl,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{prelude::*, *};
use sheprd_remote_control::control::sharing::{
    ShareCard, ShareCreated, ShareHistory, ShareMode, SharePreview, ShareSummary,
};
use std::sync::Arc;

/// The most encoded bytes a card may take: a 1200 × 630 PNG is far smaller.
const MAX_CARD_BYTES: usize = 2 * 1024 * 1024;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The card's thumbnail in the dialog, at its 1200 × 630 shape, beside its
/// notes so the dialog stays short.
const CARD_WIDTH: f32 = 192.;
const CARD_HEIGHT: f32 = 101.;

impl ShareDialog {
    /// Whether creating can go ahead: with no card asked for, or once the
    /// chosen card's preview came back (with its image, or saying the host
    /// cannot draw one). Creating while it loads would send no image.
    pub(super) fn card_ready(&self) -> bool {
        self.card == ShareCard::None || matches!(self.preview, PreviewState::Ready(_))
    }
}

/// Decodes the preview's card, if it has a PNG one. Off the UI thread.
pub(super) fn decode(preview: &SharePreview) -> Option<Arc<Image>> {
    let card = preview.card.as_ref()?;
    if card.png.len() > MAX_CARD_BYTES * 4 / 3 + 4 {
        return None;
    }
    let bytes = STANDARD.decode(&card.png).ok()?;
    bytes
        .starts_with(PNG)
        .then(|| Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
}

pub(super) fn label(card: ShareCard) -> String {
    match card {
        ShareCard::None => fl!("remote-share-card-none"),
        ShareCard::Activity => fl!("remote-share-card-activity"),
        ShareCard::Transcript => fl!("remote-share-card-transcript"),
    }
}

/// The active-shares row text, naming the card when the link shows one.
pub(super) fn active_row(
    entry: &ShareSummary,
    history: String,
    tools: String,
    relay: String,
) -> String {
    match entry.card {
        ShareCard::None => fl!(
            "remote-share-active-row",
            history = history,
            tools = tools,
            relay = relay
        ),
        card => fl!(
            "remote-share-active-row-card",
            history = history,
            tools = tools,
            card = label(card),
            relay = relay
        ),
    }
}

/// What the created link shows, or why it shows no card the owner picked.
pub(super) fn created_note(dialog: &ShareDialog, created: &ShareCreated) -> Option<String> {
    match (created.share.card, dialog.created_card) {
        (ShareCard::None, ShareCard::None) => None,
        (ShareCard::None, _) => Some(fl!("remote-share-card-relay-unsupported")),
        (card, _) => Some(fl!("remote-share-card-created", card = label(card))),
    }
}

impl SheprdWindow {
    pub(super) fn set_share_card(&mut self, card: ShareCard, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        if dialog.card == card {
            return;
        }
        dialog.card = card;
        dialog.error = None;
        self.refresh_share_preview(cx);
        cx.notify();
    }

    pub(super) fn render_share_card_row(
        &self,
        dialog: &ShareDialog,
        theme: &Theme,
        small: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let choice = |card: ShareCard, id: &'static str| {
            segment(theme, id, label(card), dialog.card == card).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.set_share_card(card, cx);
                },
            ))
        };
        let note = |text: String| {
            div()
                .text_size(small)
                .text_color(rgb(theme.subtext()))
                .child(text)
        };
        let mut row = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(note(fl!("remote-share-card-label")))
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .child(choice(ShareCard::Activity, "remote-share-card-activity"))
                    .child(choice(
                        ShareCard::Transcript,
                        "remote-share-card-transcript",
                    )),
            );
        let frame = || {
            div()
                .debug_selector(|| "remote-share-card".into())
                .flex_none()
                .w(px(CARD_WIDTH))
                .h(px(CARD_HEIGHT))
                .rounded(px(corners::CONTROL))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(theme.active))
                .bg(rgb(theme.background))
        };
        let placeholder = |text: String| {
            frame()
                .flex()
                .items_center()
                .justify_center()
                .p(px(12.))
                .text_size(small)
                .text_color(rgb(theme.subtext()))
                .child(text)
        };
        let thumbnail = match (&dialog.preview, &dialog.card_image) {
            (PreviewState::Ready(_), Some(image)) => Some(
                frame().child(
                    img(Arc::clone(image))
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                ),
            ),
            (PreviewState::Ready(_), None) => {
                Some(placeholder(fl!("remote-share-card-unsupported")))
            }
            (PreviewState::Loading, _) => Some(placeholder(fl!("remote-share-card-loading"))),
            // The guest preview below says why it failed.
            (PreviewState::Failed(_), _) => None,
        };
        let mut notes = div().flex().flex_col().flex_1().min_w(px(0.)).gap(px(4.));
        if dialog.mode == ShareMode::Live && dialog.history == ShareHistory::FromNow {
            notes = notes.child(note(fl!("remote-share-card-from-now")));
        }
        notes = notes.child(note(fl!("remote-share-card-note")));
        row = row.child(
            div()
                .flex()
                .items_start()
                .gap(px(10.))
                .children(thumbnail)
                .child(notes),
        );
        row
    }
}
