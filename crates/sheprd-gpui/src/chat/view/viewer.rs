//! Show a picture of the conversation, or one its rail lists, over its chat,
//! with its caption on top and actions to browse, copy to the pasteboard, or
//! download to disk.
//! Clicking the backdrop or picture, or pressing Escape, closes the viewer.

pub(crate) mod assets;
mod shared;

pub(crate) use shared::Reading;

use super::super::{
    chats::ChatPane,
    prepared::{Body, Part, Picture},
    visual::{Drawn, EncodedImage, Shown},
};
use crate::{SheprdWindow, config::corners, i18n::fl, motion};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::EntryKind;
use std::sync::Arc;

/// Space kept between the picture and the chat's horizontal edges.
const MARGIN: f32 = 32.;
/// Vertical room reserved below the picture for viewer controls.
const BOTTOM_MARGIN: f32 = 54.;
/// Vertical room reserved above the picture when it carries a one-line caption.
const CAPTION_MARGIN: f32 = 64.;
/// Vertical room reserved above the picture when its caption has a detail line.
const CAPTION_DETAIL_MARGIN: f32 = 88.;
/// How far past its own size a small picture is enlarged.
const MAX_ZOOM: f32 = 2.;
/// How small the picture starts as it grows in, and ends as it leaves.
const FROM: f32 = 0.94;

/// The caption of `picture` in `chat`, if its entry or remote image link has one.
pub(crate) fn picture_caption(chat: &ChatPane, picture: Picture) -> Option<String> {
    if let Some(entry) = chat.session.transcript().entry(picture.entry)
        && let EntryKind::Image { caption, .. } = &entry.kind
    {
        return caption.clone();
    }
    let body = chat.prepared.body(picture.entry)?;
    let parts = match &*body {
        Body::Message(parts) | Body::Answers { parts, .. } => parts,
        _ => return None,
    };
    match parts.get(picture.part)? {
        Part::Remote { caption, .. } => caption.clone(),
        _ => None,
    }
}

/// Where the picture shown large comes from, and those to either side.
enum Showing {
    /// The conversation's own.
    Chat(Picture),
    /// A linked file, decoded with the same limits as a transcript picture.
    File(std::path::PathBuf, Drawn),
    /// The rail's Shared here section.
    Shared(Box<shared::Gallery>),
}

/// How much of a picture there is to draw.
enum Show<'a> {
    Failed(&'a str),
    /// Its thumbnail, if it has one, until the picture is read.
    Loading(Option<&'a Arc<Image>>),
    Ready(&'a Drawn),
}

/// What the viewer draws now.
struct Frame<'a> {
    caption: Option<String>,
    next: bool,
    position: Option<(usize, usize)>,
    previous: bool,
    show: Show<'a>,
}

impl Frame<'_> {
    /// The picture's bytes, to copy or save.
    fn encoded(&self) -> Option<Arc<EncodedImage>> {
        match self.show {
            Show::Ready(drawn) => drawn.encoded.clone(),
            Show::Failed(_) | Show::Loading(_) => None,
        }
    }
}

/// The picture a chat shows large.
pub(crate) struct Viewer {
    closing: bool,
    /// Holds the keyboard while the picture shows, so typing never reaches
    /// the composer hidden behind it.
    focus: FocusHandle,
    /// Bumped for each picture opened, so a close timed for an earlier one
    /// never lets a later one go, and each plays its own motion.
    generation: u64,
    showing: Showing,
}

impl Viewer {
    /// What to draw; `None` when the conversation no longer has the picture.
    fn frame<'a>(&'a self, chat: &'a ChatPane) -> Option<Frame<'a>> {
        let picture = match &self.showing {
            Showing::Chat(picture) => *picture,
            Showing::Shared(gallery) => return Some(gallery.frame()),
            Showing::File(path, drawn) => {
                return Some(Frame {
                    caption: Some(assets::saved_name(path)),
                    next: false,
                    previous: false,
                    position: None,
                    show: Show::Ready(drawn),
                });
            }
        };
        let Shown::Ready(drawn) = chat.prepared.visuals.shown(picture.id) else {
            return None;
        };
        Some(Frame {
            caption: picture_caption(chat, picture),
            next: Self::neighbor(picture, chat, true).is_some(),
            position: Self::position(picture, chat),
            previous: Self::neighbor(picture, chat, false).is_some(),
            show: Show::Ready(drawn),
        })
    }

    /// Whether the viewer owns its picture independently of the transcript.
    pub(in crate::chat) fn owns_picture(&self) -> bool {
        !matches!(self.showing, Showing::Chat(_))
    }

    /// The textures only the viewer holds, and the library thumbnails it
    /// may have drawn, as it goes away.
    pub(in crate::chat) fn into_released(self) -> (Vec<Arc<RenderImage>>, Vec<shared::Thumb>) {
        match self.showing {
            Showing::Chat(_) => (Vec::new(), Vec::new()),
            Showing::File(_, drawn) => (vec![drawn.texture], Vec::new()),
            Showing::Shared(gallery) => gallery.into_released(),
        }
    }

    fn neighbor(picture: Picture, chat: &ChatPane, forward: bool) -> Option<Picture> {
        let pictures = &chat.prepared.pictures;
        let index = pictures.iter().position(|item| *item == picture)?;
        let ready =
            |item: &&Picture| matches!(chat.prepared.visuals.shown(item.id), Shown::Ready(_));
        if forward {
            pictures[index + 1..].iter().find(ready).copied()
        } else {
            pictures[..index].iter().rev().find(ready).copied()
        }
    }

    fn position(picture: Picture, chat: &ChatPane) -> Option<(usize, usize)> {
        let mut total = 0usize;
        let mut current = None;
        for item in &chat.prepared.pictures {
            if matches!(chat.prepared.visuals.shown(item.id), Shown::Ready(_)) {
                total += 1;
                if *item == picture {
                    current = Some(total);
                }
            }
        }
        (total > 1).then_some((current?, total))
    }

    /// The keyboard's handle while the picture is open, not once it leaves.
    pub(crate) fn open_focus(&self) -> Option<&FocusHandle> {
        (!self.closing).then_some(&self.focus)
    }

    pub(crate) fn focus(&self) -> &FocusHandle {
        &self.focus
    }
}

impl SheprdWindow {
    /// Whether the chat in `pane_id` shows a picture large and holds the
    /// keyboard for it.
    pub(crate) fn chat_viewer_open(&self, pane_id: &str) -> bool {
        self.chats
            .pane(pane_id)
            .and_then(|pane| pane.viewer.as_ref())
            .is_some_and(|viewer| viewer.open_focus().is_some())
    }

    /// Shows the selected picture large over the chat in `pane_id`, with the
    /// keyboard on it. The click that opened it never reached the chat, so
    /// the chat's pane is made the active one here, as a click on the chat
    /// would; otherwise the keyboard would go back to the active pane.
    pub(crate) fn open_chat_viewer(
        &mut self,
        pane_id: &str,
        picture: Picture,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_chat_viewer(pane_id, Showing::Chat(picture), window, cx);
    }

    pub(crate) fn open_attachment_image(
        &mut self,
        pane_id: &str,
        path: std::path::PathBuf,
        image: Drawn,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_chat_viewer(pane_id, Showing::File(path, image), window, cx);
    }

    fn open_picture_outside(&mut self, pane_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = self
            .chats
            .pane(pane_id)
            .and_then(|pane| pane.viewer.as_ref())
            .filter(|viewer| !viewer.closing)
        else {
            return;
        };
        match &viewer.showing {
            Showing::File(path, _) => self.open_in_system_app(path.clone(), cx),
            Showing::Shared(_) => self.open_shared_outside(pane_id, window, cx),
            Showing::Chat(_) => {
                if let Some((image, caption)) = self.open_chat_picture(pane_id) {
                    self.open_encoded_picture(image, caption, cx);
                }
            }
        }
    }

    fn show_chat_viewer(
        &mut self,
        pane_id: &str,
        showing: Showing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.chats.pane(pane_id).is_none() {
            return;
        }
        self.focus_chat(pane_id, window, cx);
        let focus = cx.focus_handle();
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        let generation = pane
            .viewer
            .as_ref()
            .map_or(0, |viewer| viewer.generation + 1);
        let old = pane.viewer.replace(Viewer {
            closing: false,
            focus: focus.clone(),
            generation,
            showing,
        });
        self.retire_chat_viewer(pane_id, old, cx);
        window.focus(&focus, cx);
        self.redraw_terminal(cx);
        cx.notify();
    }

    /// Frees what `viewer` decoded for itself.
    fn retire_chat_viewer(
        &mut self,
        pane_id: &str,
        viewer: Option<Viewer>,
        cx: &mut Context<Self>,
    ) {
        let Some(viewer) = viewer else {
            return;
        };
        self.cancel_shared_read(Some(pane_id));
        let (textures, thumbs) = viewer.into_released();
        self.forget_viewer_thumbs(thumbs, cx);
        if let Some(pane) = self.chats.pane_mut(pane_id) {
            pane.prepared.visuals.release(textures);
        }
    }

    /// Starts closing the picture shown large, letting it go once it has
    /// left, and gives the keyboard back to the chat. Whether one was open.
    pub(crate) fn close_chat_viewer(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return false;
        };
        let Some(viewer) = pane.viewer.as_mut().filter(|viewer| !viewer.closing) else {
            return false;
        };
        viewer.closing = true;
        let generation = viewer.generation;
        if let Some(focus) = pane.input_focus(cx) {
            window.focus(&focus, cx);
        }
        let pane_id = pane_id.to_owned();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(motion::duration(motion::LEAVE))
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(pane) = this.chats.pane_mut(&pane_id) else {
                    return;
                };
                if pane
                    .viewer
                    .as_ref()
                    .is_some_and(|viewer| viewer.closing && viewer.generation == generation)
                {
                    let viewer = pane.viewer.take();
                    this.retire_chat_viewer(&pane_id, viewer, cx);
                    this.redraw_terminal(cx);
                    cx.notify();
                }
            });
        })
        .detach();
        self.redraw_terminal(cx);
        cx.notify();
        true
    }

    pub(crate) fn step_chat_viewer(
        &mut self,
        pane_id: &str,
        forward: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.chats.pane_mut(pane_id) else {
            return;
        };
        let Some(viewer) = chat.viewer.as_mut().filter(|viewer| !viewer.closing) else {
            return;
        };
        let current = match &mut viewer.showing {
            Showing::Chat(picture) => *picture,
            Showing::File(..) => return,
            Showing::Shared(gallery) => {
                if gallery.step(forward) {
                    self.load_shared_picture(pane_id, cx);
                    cx.notify();
                }
                return;
            }
        };
        let target = Viewer::neighbor(current, chat, forward);
        if let (Some(viewer), Some(target)) = (&mut chat.viewer, target) {
            viewer.showing = Showing::Chat(target);
            cx.notify();
        }
    }

    /// Handles keyboard input while the picture viewer is open: Escape closes,
    /// Left/Right browse pictures, Cmd/Ctrl+C copies the image, Cmd/Ctrl+S
    /// downloads it.
    pub(crate) fn chat_viewer_key(
        &mut self,
        pane_id: &str,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !event.keystroke.modifiers.modified() {
            match event.keystroke.key.as_str() {
                "escape" => {
                    self.close_chat_viewer(pane_id, window, cx);
                }
                "left" => self.step_chat_viewer(pane_id, false, cx),
                "right" => self.step_chat_viewer(pane_id, true, cx),
                _ => {}
            }
            return;
        }
        if crate::actions::edit_modifiers(event.keystroke.modifiers) {
            match event.keystroke.key.as_str() {
                "c" => self.copy_open_chat_viewer(pane_id, cx),
                "s" => self.download_open_chat_viewer(pane_id, cx),
                _ => {}
            }
        }
    }

    /// The bytes and the caption of the picture open over `pane_id`.
    fn open_chat_picture(&self, pane_id: &str) -> Option<(Arc<EncodedImage>, Option<String>)> {
        let chat = self.chats.pane(pane_id)?;
        let viewer = chat.viewer.as_ref().filter(|viewer| !viewer.closing)?;
        let frame = viewer.frame(chat)?;
        Some((frame.encoded()?, frame.caption))
    }

    fn copy_open_chat_viewer(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some((encoded, _)) = self.open_chat_picture(pane_id) {
            self.copy_chat_image(encoded, cx);
        }
    }

    fn download_open_chat_viewer(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some((encoded, caption)) = self.open_chat_picture(pane_id) {
            self.download_chat_image(encoded, caption, cx);
        }
    }

    /// The picture shown large over a chat drawn in `bounds`, if one is.
    pub(super) fn render_chat_viewer(
        &self,
        chat: &ChatPane,
        bounds: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let viewer = chat.viewer.as_ref()?;
        let frame = viewer.frame(chat)?;
        let theme = &self.theme;
        let caption_parts = frame.caption.as_deref().and_then(assets::split_caption);

        let mut toolbar_items: Vec<AnyElement> = Vec::new();
        if frame.previous || frame.next {
            let nav_button = |name, label, forward, enabled: bool, cx: &mut Context<Self>| {
                let pane_id = chat.target.pane_id.clone();
                self.rich_button(name, label)
                    .when(!enabled, |button| button.opacity(0.45).cursor_default())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        if enabled {
                            this.step_chat_viewer(&pane_id, forward, cx);
                        }
                    }))
                    .into_any_element()
            };
            toolbar_items.push(nav_button(
                "chat-viewer-previous",
                fl!("chat-viewer-previous"),
                false,
                frame.previous,
                cx,
            ));
            if let Some((index, total)) = frame.position {
                toolbar_items.push(
                    div()
                        .debug_selector(|| "chat-viewer-position".into())
                        .px(px(4.))
                        .text_size(self.chat_small_text())
                        .text_color(rgb(theme.subtext()))
                        .child(fl!("chat-viewer-position", index = index, total = total))
                        .into_any_element(),
                );
            }
            toolbar_items.push(nav_button(
                "chat-viewer-next",
                fl!("chat-viewer-next"),
                true,
                frame.next,
                cx,
            ));
        }
        if matches!(frame.show, Show::Failed(_)) {
            let pane_id = chat.target.pane_id.clone();
            toolbar_items.push(
                self.rich_button("chat-viewer-open", fl!("chat-file-open"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_shared_outside(&pane_id, window, cx);
                    }))
                    .into_any_element(),
            );
        } else {
            // Dimmed until the picture is read, so nothing moves under the
            // pointer while browsing.
            let encoded = frame.encoded();
            let button = |name, icon, label| {
                self.viewer_icon_button(name, icon, label)
                    .when(encoded.is_none(), |button| {
                        button.opacity(0.45).cursor_default()
                    })
            };
            let pane_id = chat.target.pane_id.clone();
            let copy_button = button(
                "chat-viewer-copy",
                "icons/copy.svg",
                fl!("chat-viewer-copy"),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.copy_open_chat_viewer(&pane_id, cx);
            }));
            let pane_id = chat.target.pane_id.clone();
            let download_button = button(
                "chat-viewer-download",
                "icons/download.svg",
                fl!("chat-viewer-download"),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.download_open_chat_viewer(&pane_id, cx);
            }));
            toolbar_items.push(copy_button.into_any_element());
            toolbar_items.push(download_button.into_any_element());
            let pane_id = chat.target.pane_id.clone();
            toolbar_items.push(
                button(
                    "chat-viewer-external",
                    "icons/external.svg",
                    fl!("chat-file-outside"),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_picture_outside(&pane_id, window, cx);
                }))
                .into_any_element(),
            );
        }
        let controls = (!toolbar_items.is_empty()).then(|| {
            div()
                .id("chat-viewer-controls")
                .absolute()
                .bottom(px(10.))
                .flex()
                .items_center()
                .gap(px(8.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(|_, _, cx| cx.stop_propagation())
                .children(toolbar_items)
        });

        let top_space = match caption_parts {
            Some((_, Some(_))) => CAPTION_DETAIL_MARGIN,
            Some((_, None)) => CAPTION_MARGIN,
            None => MARGIN,
        };
        let bottom_space = if controls.is_some() {
            BOTTOM_MARGIN
        } else {
            MARGIN
        };
        let room_w = (f32::from(bounds.size.width) - 2. * MARGIN).max(1.);
        let room_h = (f32::from(bounds.size.height) - top_space - bottom_space).max(1.);
        let closing = viewer.closing;
        let phase = if closing { "out" } else { "in" };
        let animation = || {
            Animation::new(motion::duration(if closing {
                motion::LEAVE
            } else {
                motion::ENTER
            }))
            .with_easing(|k| 1. - (1. - k).powi(3))
        };
        // How much shows at `k` through this phase; tests see it in place.
        let shown = move |k: f32| {
            let k = if cfg!(test) { 1. } else { k };
            if closing { 1. - k } else { k }
        };
        let caption_el = caption_parts.map(|(title, detail)| {
            div()
                .id("chat-viewer-caption")
                .debug_selector(|| "chat-viewer-caption".into())
                .flex_none()
                .max_w(px(room_w.min(640.)))
                .px(px(14.))
                .py(px(7.))
                .rounded(px(corners::PANEL + corners::SMALL))
                .bg(rgb(theme.surface))
                .border_1()
                .border_color(rgb(theme.active))
                .shadow_md()
                .cursor_default()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(|_, _, cx| cx.stop_propagation())
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(self.chat_small_text())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(theme.foreground))
                        .child(title.to_owned()),
                )
                .when_some(detail, |card, detail| {
                    card.child(
                        div()
                            .text_size(px((self.chat_text_size() - 2.5).max(10.)))
                            .text_color(rgb(theme.subtext()))
                            .child(detail.to_owned()),
                    )
                })
        });
        let picture = match frame.show {
            Show::Ready(drawn) => {
                let scale = (room_w / drawn.width)
                    .min(room_h / drawn.height)
                    .min(MAX_ZOOM);
                let (width, height) = (drawn.width * scale, drawn.height * scale);
                img(drawn.texture.clone())
                    .debug_selector(|| "chat-viewer-picture".into())
                    .rounded(px(corners::CONTROL))
                    .shadow_lg()
                    .with_animation(
                        SharedString::from(format!(
                            "chat-viewer-picture-{}-{phase}",
                            viewer.generation
                        )),
                        animation(),
                        move |picture, k| {
                            let grown = FROM + (1. - FROM) * shown(k);
                            picture.w(px(width * grown)).h(px(height * grown))
                        },
                    )
                    .into_any_element()
            }
            Show::Loading(thumb) => div()
                .debug_selector(|| "chat-viewer-loading".into())
                .relative()
                .w(px(room_w))
                .h(px(room_h))
                .flex()
                .items_center()
                .justify_center()
                .children(thumb.map(|thumb| {
                    img(thumb.clone())
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Contain)
                }))
                .child(self.viewer_note(fl!("chat-visual-loading")))
                .into_any_element(),
            Show::Failed(error) => self
                .viewer_note(fl!("chat-visual-image-failed", error = error))
                .debug_selector(|| "chat-viewer-failed".into())
                .max_w(px(room_w.min(640.)))
                .into_any_element(),
        };
        let content = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .children(caption_el)
            .child(picture);
        let pane_id = chat.target.pane_id.clone();
        let backdrop = (self.theme.background << 8) | 0xec;
        Some(
            div()
                .id(SharedString::from(format!(
                    "chat-viewer-{}",
                    viewer.generation
                )))
                .debug_selector(|| "chat-viewer".into())
                .track_focus(viewer.focus())
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(backdrop))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.close_chat_viewer(&pane_id, window, cx);
                }))
                .child(content)
                .children(controls)
                .with_animation(
                    SharedString::from(format!("chat-viewer-{}-{phase}", viewer.generation)),
                    animation(),
                    move |overlay, k| overlay.opacity(shown(k)),
                )
                .into_any_element(),
        )
    }

    /// A line of words where the picture would be.
    fn viewer_note(&self, text: String) -> Div {
        div()
            .px(px(12.))
            .py(px(6.))
            .rounded(px(corners::CONTROL))
            .bg(rgb(self.theme.surface))
            .text_size(self.chat_small_text())
            .text_color(rgb(self.theme.subtext()))
            .child(text)
    }

    fn viewer_icon_button(
        &self,
        name: &'static str,
        icon: &'static str,
        label: String,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        div()
            .id(name)
            .debug_selector(move || name.into())
            .flex_none()
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(8.))
            .py(px(3.))
            .rounded(px(corners::SMALL))
            .bg(rgb(theme.surface))
            .border_1()
            .border_color(rgb(theme.active))
            .text_size(px((self.chat_text_size() - 2.).max(10.)))
            .text_color(rgb(theme.subtext()))
            .cursor_pointer()
            .hover(|button| {
                button
                    .bg(rgb(theme.active))
                    .text_color(rgb(theme.foreground))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(crate::icons::icon(icon, 11., theme.subtext()))
            .child(label)
    }
}
