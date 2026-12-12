//! Pictures in the entry list, drawn from textures the background
//! prepared, and the agent message that holds diagrams and pictures.

use super::{
    super::{
        prepared::{Part, Picture},
        selection::{Cell, Region},
        visual::{Shown, Visuals},
    },
    activity,
    layout::Voice,
};
use crate::i18n::{Localize, fl};
use crate::{SheprdWindow, config::corners};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Author, EntryId};

/// Widest a picture in a message is drawn, in points.
const IMAGE_WIDTH: f32 = 560.;
/// Widest a picture under a tool call is drawn, in points.
const TOOL_IMAGE_WIDTH: f32 = 240.;
/// Height of the box a visual takes while it is prepared.
const PENDING_HEIGHT: f32 = 48.;

/// How a visual sits in its row.
#[derive(Clone, Copy)]
pub(super) enum Frame {
    Image,
    ToolImage,
}

impl SheprdWindow {
    /// An agent message: Markdown text with diagrams, pages, and pictures
    /// between it.
    pub(super) fn render_chat_message(
        &self,
        pane_id: &str,
        entry: EntryId,
        parts: &[Part],
        visuals: &Visuals,
        voice: Voice,
        cx: &mut Context<Self>,
    ) -> Div {
        // A spotlight looks for the message that asked for it.
        let target = self
            .chats
            .pane(pane_id)
            .filter(|chat| {
                chat.effects
                    .playing(crate::motion::now())
                    .is_some_and(|playing| playing.entry == entry)
            })
            .map(|chat| chat.effects.target.clone());
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .min_w_0()
            .when_some(target, |message, target| {
                message.on_children_prepainted(move |bounds, _, _| {
                    target.set(bounds.into_iter().reduce(|all, part| all.union(&part)));
                })
            })
            .children(parts.iter().enumerate().filter_map(|(index, part)| {
                // Each part scopes its own links' element ids.
                let part = match part {
                    Part::Text(lines) => self
                        .render_chat_lines(
                            "chat-agent",
                            self.chat_text_scope(pane_id, entry, Region::Body(index)),
                            lines,
                            cx,
                        )
                        .into_any_element(),
                    Part::Screen(_) if !self.config.chat.message_effects => return None,
                    Part::Rich(blocks) => {
                        match self.chat_text_scope(pane_id, entry, Region::Body(index)) {
                            Some(scope) => self
                                .render_chat_rich(
                                    (pane_id, crate::chat::view::rich::links::Mode::Configured),
                                    blocks,
                                    visuals,
                                    &scope,
                                    voice,
                                    cx,
                                )
                                .into_any_element(),
                            None => div().into_any_element(),
                        }
                    }
                    Part::Bubble(effect, blocks) => {
                        let order = parts[..index]
                            .iter()
                            .filter(|part| matches!(part, Part::Bubble(..)))
                            .count();
                        match self.chat_text_scope(pane_id, entry, Region::Body(index)) {
                            Some(scope) => self
                                .render_chat_bubble(
                                    pane_id, entry, order, *effect, blocks, visuals, &scope, voice,
                                    cx,
                                )
                                .into_any_element(),
                            None => div().into_any_element(),
                        }
                    }
                    Part::Screen(effect) => self
                        .render_chat_screen_replay(pane_id, entry, *effect, cx)
                        .into_any_element(),
                    Part::BrowserComplete(title) => div()
                        .debug_selector(|| "chat-browser-complete".into())
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(self.chat_tool_text())
                        .text_color(rgb(self.theme.muted))
                        .child(
                            svg()
                                .flex_none()
                                .path("icons/globe.svg")
                                .size(px(14.))
                                .text_color(rgb(self.theme.subtext())),
                        )
                        .child(self.render_chat_text(
                            pane_id,
                            entry,
                            Region::Body(index),
                            Cell::default(),
                            title.clone(),
                            cx,
                        ))
                        .child(activity::State::Completed.mark(&self.theme))
                        .into_any_element(),
                    Part::Buttons(row) => self.render_chat_buttons(pane_id, entry, index, row, cx),
                    Part::Interaction(parsed) => self
                        .render_chat_interaction_chip(pane_id, entry, parsed, cx)
                        .into_any_element(),
                    Part::Cue(_) => return None,
                    Part::Widget(document) => self
                        .render_chat_widget(pane_id, entry, index, document, cx)
                        .into_any_element(),
                    Part::Diagram { chart, code } => self.render_chat_diagram(
                        pane_id,
                        crate::chat::page::PageKey { entry, part: index },
                        chart,
                        code,
                        visuals,
                        cx,
                    ),
                    Part::Html { code, writing } => {
                        self.render_chat_html(pane_id, (entry, index), code, *writing, visuals, cx)
                    }
                    Part::Luau { code } => {
                        self.render_chat_luau(pane_id, entry, index, code, visuals, cx)
                    }
                    Part::File {
                        id,
                        blocks,
                        destination,
                    } => {
                        let content =
                            match self.chat_text_scope(pane_id, entry, Region::Body(index)) {
                                Some(scope) => self
                                    .render_chat_rich(
                                        (pane_id, crate::chat::view::rich::links::Mode::Attachment),
                                        blocks,
                                        visuals,
                                        &scope,
                                        voice,
                                        cx,
                                    )
                                    .into_any_element(),
                                None => div().into_any_element(),
                            };
                        self.render_chat_file(pane_id, (*id, destination), content, visuals, cx)
                    }
                    Part::Picture { alt } => self.render_chat_picture_caption(alt),
                    Part::Remote {
                        id,
                        url,
                        alt,
                        caption,
                    } => self.render_chat_remote_picture(
                        pane_id,
                        entry,
                        index,
                        *id,
                        url,
                        alt,
                        caption.as_deref(),
                        visuals,
                        cx,
                    ),
                };
                Some(div().id(("chat-part", index)).min_w_0().child(part))
            }))
    }

    /// A picture the user or the agent put in the conversation.
    pub(super) fn render_chat_image(
        &self,
        pane_id: &str,
        author: Author,
        picture: Picture,
        caption: Option<&str>,
        visuals: &Visuals,
        cx: &mut Context<Self>,
    ) -> Div {
        let row = div().flex().min_w_0();
        let row = match author {
            Author::User => row.justify_end(),
            Author::Agent => row.justify_center(),
        };
        row.child(self.render_chat_visual(pane_id, picture, caption, visuals, Frame::Image, cx))
    }

    /// A visual at its own size, narrowed to fit, or a placeholder while it
    /// is prepared. Once drawn, a click shows it large.
    pub(super) fn render_chat_visual(
        &self,
        pane_id: &str,
        picture: Picture,
        caption: Option<&str>,
        visuals: &Visuals,
        frame: Frame,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let widest = match frame {
            Frame::Image => IMAGE_WIDTH,
            Frame::ToolImage => TOOL_IMAGE_WIDTH,
        };
        let boxed = div()
            .debug_selector(|| "chat-visual".into())
            .flex_none()
            .max_w_full()
            .overflow_hidden()
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active));
        match visuals.shown(picture.id) {
            Shown::Ready(drawn) => {
                let scale = (widest / drawn.width).min(1.);
                let (width, height) = (drawn.width * scale, drawn.height * scale);
                let caption_parts = caption.and_then(super::viewer::assets::split_caption);
                let group =
                    SharedString::from(format!("chat-visual-{}-{}", picture.entry.0, picture.part));
                let image = img(drawn.texture.clone())
                    .w(px(width))
                    .h(px(height))
                    .max_w_full()
                    .object_fit(ObjectFit::Contain);
                let actions = drawn
                    .encoded
                    .clone()
                    .filter(|_| width >= 96. && height >= 48.)
                    .map(|encoded| {
                        let copy_encoded = encoded.clone();
                        let download_caption = caption.map(ToOwned::to_owned);
                        let surface = (theme.surface << 8) | 0xeb;
                        div()
                            .absolute()
                            .top(px(6.))
                            .right(px(6.))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .p(px(3.))
                            .rounded(px(corners::CONTROL))
                            .bg(rgba(surface))
                            .border_1()
                            .border_color(rgb(theme.active))
                            .shadow_sm()
                            .opacity(0.)
                            .group_hover(group.clone(), |bar| bar.opacity(1.))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                self.inline_visual_action(
                                    (
                                        "chat-visual-copy",
                                        picture.entry.0 * 16 + picture.part as u64,
                                    ),
                                    "chat-visual-copy",
                                    "icons/copy.svg",
                                    fl!("chat-viewer-copy"),
                                )
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.copy_chat_image(copy_encoded.clone(), cx);
                                    },
                                )),
                            )
                            .child(
                                self.inline_visual_action(
                                    (
                                        "chat-visual-download",
                                        picture.entry.0 * 16 + picture.part as u64,
                                    ),
                                    "chat-visual-download",
                                    "icons/download.svg",
                                    fl!("chat-viewer-download"),
                                )
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.download_chat_image(
                                            encoded.clone(),
                                            download_caption.clone(),
                                            cx,
                                        );
                                    },
                                )),
                            )
                    });
                let header = caption_parts.map(|(title, detail)| {
                    div()
                        .debug_selector(|| "chat-visual-caption".into())
                        .w(px(width))
                        .max_w_full()
                        .px(px(10.))
                        .py(px(6.))
                        .bg(rgb(theme.surface))
                        .border_b_1()
                        .border_color(rgb(theme.active))
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(self.chat_small_text())
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(theme.foreground))
                                .child(title.to_owned()),
                        )
                        .when_some(detail, |bar, detail| {
                            bar.child(
                                div()
                                    .text_size(px((self.chat_text_size() - 2.5).max(10.)))
                                    .text_color(rgb(theme.subtext()))
                                    .child(detail.to_owned()),
                            )
                        })
                });
                let pane_id = pane_id.to_owned();
                boxed
                    .group(group)
                    .flex()
                    .flex_col()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseUpEvent, window, cx| {
                            cx.stop_propagation();
                            this.open_chat_viewer(&pane_id, picture, window, cx);
                        }),
                    )
                    .children(header)
                    .child(
                        div()
                            .relative()
                            .w(px(width))
                            .h(px(height))
                            .max_w_full()
                            .child(image)
                            .children(actions),
                    )
            }
            Shown::Pending => boxed
                .w(px(widest.min(240.)))
                .h(px(PENDING_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(theme.surface))
                .text_size(self.chat_small_text())
                .text_color(rgb(theme.muted))
                .child(fl!("chat-visual-loading")),
            Shown::Failed(error) => boxed
                .px(px(8.))
                .py(px(4.))
                .text_size(self.chat_small_text())
                .text_color(rgb(theme.muted))
                .child(fl!("chat-visual-image-failed", error = error.localize())),
        }
    }

    fn inline_visual_action(
        &self,
        id: impl Into<ElementId>,
        selector: &'static str,
        icon: &'static str,
        label: String,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        div()
            .id(id)
            .debug_selector(move || selector.into())
            .role(Role::Button)
            .aria_label(label)
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(corners::SMALL))
            .cursor_pointer()
            .hover(|button| button.bg(rgb(theme.active)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(crate::icons::icon(icon, 12., theme.foreground))
    }
}
