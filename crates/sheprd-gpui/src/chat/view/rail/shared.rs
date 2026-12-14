//! The `Shared here` section of the chat right sidebar: the latest
//! pictures, files, pages, and links sent in this chat (`crate::library`).
//! Pictures and HTML pages are cards, a page's from how it last showed in a
//! chat and marked as HTML; files and links are lines. A link with its
//! site's social card shows it small at the right of its line, and the
//! newest such link shows it large, above its line.

use super::{Heading, LINE};
use crate::{
    SheprdWindow,
    chat::{chats::ChatPane, rail_folds::RailSection},
    config::corners,
    i18n::fl,
    library::{self, Act},
};
use gpui::{prelude::*, *};
use sheprd_library::Kind;

/// Pictures in a row, and how tall each is.
const ACROSS: usize = 3;
const PICTURE: f32 = 64.;
/// How tall the newest link's social card is, and how large the others'.
const LINK_CARD: f32 = 96.;
const LINK_THUMB: (f32, f32) = (56., 35.);

impl SheprdWindow {
    pub(super) fn render_chat_rail_shared(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let loaded = self.chat_library(chat)?;
        let look = self.library_look();
        let theme = &self.theme;
        let (pictures, lines) = library::split(&loaded.listing.items);
        let fetching = |item: &sheprd_library::Item| {
            self.library.fetching.is_some_and(|(id, _)| id == item.id)
        };
        let rows = pictures.chunks(ACROSS);
        let link_card = |item: &sheprd_library::Item| {
            (item.kind == Kind::Link)
                .then(|| loaded.thumbs.get(&item.id))
                .flatten()
        };
        // The newest link a card was read for.
        let featured = lines
            .iter()
            .find(|item| item.kind == Kind::Link)
            .filter(|item| link_card(item).is_some())
            .map(|item| item.id);
        let full = rows.len() as f32 * (PICTURE + 4.)
            + (lines.len() as f32 * 2. + 2.) * LINE
            + featured.map_or(0., |_| LINK_CARD + 4.);
        let (active, surface, muted) = (theme.active, theme.surface, theme.muted);
        let body = div()
            .debug_selector(|| "chat-rail-shared".into())
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(rows.map(|row| {
                let empty = ACROSS - row.len();
                div()
                    .flex()
                    .gap(px(4.))
                    .children(row.iter().map(|item| {
                        let target = (*item).clone();
                        let pane_id = chat.target.pane_id.clone();
                        let thumb = loaded.thumbs.get(&item.id);
                        let page = item.kind == Kind::Mockup;
                        div()
                            .id(SharedString::from(format!("chat-rail-shared-{}", item.id)))
                            .role(Role::Button)
                            .debug_selector(|| format!("chat-rail-shared-{}", item.id))
                            .aria_label(library::label(item))
                            .flex_1()
                            .min_w_0()
                            .h(px(PICTURE))
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .rounded(px(corners::SMALL))
                            .border_1()
                            .border_color(rgb(active))
                            .bg(rgb(surface))
                            .cursor_pointer()
                            .when(fetching(item), |picture| picture.opacity(0.5))
                            .child(match thumb {
                                // A page's corner whole, its title
                                // included, whatever the card's shape.
                                Some(image) => img(image.clone())
                                    .size_full()
                                    .object_fit(if page {
                                        ObjectFit::Contain
                                    } else {
                                        ObjectFit::Cover
                                    })
                                    .into_any_element(),
                                // A page no chat has drawn yet.
                                None if page => {
                                    look.icon(library::kind_icon(item.kind), 20., muted)
                                }
                                None => div().into_any_element(),
                            })
                            .children(
                                library::badge(&look, item)
                                    .map(|badge| badge.left(px(3.)).bottom(px(3.))),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                if page {
                                    this.act_on_library_item(&target, Act::Open, window, cx);
                                } else {
                                    this.open_chat_shared(&pane_id, &target, window, cx);
                                }
                            }))
                    }))
                    .children((0..empty).map(|_| div().flex_1()))
            }))
            .children(lines.iter().map(|item| {
                let target = (*item).clone();
                let card = link_card(item);
                let large = featured == Some(item.id);
                let picture = |image: &std::sync::Arc<Image>| {
                    div()
                        .flex_none()
                        .overflow_hidden()
                        .rounded(px(corners::SMALL))
                        .border_1()
                        .border_color(rgb(active))
                        .bg(rgb(surface))
                        .child(img(image.clone()).size_full().object_fit(ObjectFit::Cover))
                };
                let line = div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_w_0()
                    .child(library::tile(&look, item, 26.))
                    .child(library::line(&look, item))
                    .children(card.filter(|_| !large).map(|image| {
                        picture(image)
                            .debug_selector(|| "chat-rail-shared-link-thumb".into())
                            .w(px(LINK_THUMB.0))
                            .h(px(LINK_THUMB.1))
                    }));
                div()
                    .id(SharedString::from(format!("chat-rail-shared-{}", item.id)))
                    .role(Role::Button)
                    .debug_selector(|| format!("chat-rail-shared-{}", item.id))
                    .aria_label(library::label(item))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .p(px(3.))
                    .rounded(px(corners::SMALL))
                    .cursor_pointer()
                    .when(fetching(item), |line| line.opacity(0.5))
                    .hover(move |line| line.bg(rgb(active)))
                    .children(card.filter(|_| large).map(|image| {
                        picture(image)
                            .debug_selector(|| "chat-rail-shared-link-card".into())
                            .w_full()
                            .h(px(LINK_CARD))
                    }))
                    .child(line)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.act_on_library_item(&target, Act::Open, window, cx);
                    }))
            }))
            .children(library::thread(chat).map(|thread| {
                look.compact_button("chat-rail-shared-all", fl!("library-open-library"))
                    .debug_selector(|| "chat-rail-shared-all".into())
                    .self_start()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_chat_library(thread.clone(), window, cx);
                    }))
            }));
        Some(self.render_chat_rail_section(
            chat,
            RailSection::Shared,
            Heading {
                badge_color: rgb(theme.muted),
                action: None,
                below_header: None,
                full,
                step: None,
                summary: loaded.listing.counts.total().to_string(),
                title: fl!("chat-rail-shared"),
            },
            body,
            cx,
        ))
    }
}
