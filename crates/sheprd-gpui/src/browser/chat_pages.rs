//! The pages a chat shows in its messages: local files, served from their
//! folders as a browser tab's local page is, but owned by the chat rather
//! than the store. They have no tab, so they are never saved, listed, or
//! put in a group; the chat creates one from a click, the window presents
//! it where the chat drew it, and the chat closes it when the user hides it
//! or the chat goes.

use super::{
    LocalFile, Location, Tab, TabId, Zoom,
    annotate::{Report, sent_text},
    page::PageElement,
    store::Place,
};
use crate::SheprdWindow;
use gpui::{Bounds, Context, IntoElement, Pixels, Styled as _, Window, canvas};
use serde::Deserialize;

/// Reports how tall a chat page's content is, so its message fits it.
pub(crate) const SIZE_SCRIPT: &str = include_str!("chat_size.js");

/// What a page in a chat message posted. The page is the agent's, so what
/// it posts is untrusted and checked here.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ChatPagePost {
    /// How tall its content is, in CSS pixels.
    Size(f32),
    /// A result `sheprd.send` gave, as the text it adds to the message box.
    Sent(String),
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum SizeMessage {
    Size { height: f64 },
}

impl ChatPagePost {
    /// Parses what the page posted; anything else, such as its icon, is
    /// `None`.
    pub(crate) fn parse(body: &str) -> Option<Self> {
        if let Ok(SizeMessage::Size { height }) = serde_json::from_str(body) {
            return (height.is_finite() && height > 0.)
                .then(|| Self::Size(height.min(f64::from(u16::MAX)) as f32));
        }
        match Report::parse(body)? {
            Report::Sent { summary, data } => Some(Self::Sent(sent_text(&summary, &data))),
            Report::Picked { .. } | Report::Cancelled => None,
        }
    }
}

impl SheprdWindow {
    /// Creates page `id` showing `file`; one this window has already does
    /// not change. When `offline` is set, the preview scheme serves it with
    /// an HTTP `Content-Security-Policy` header blocking web hosts. Runs from
    /// input, as creating a page starts the platform's web content processes.
    pub(crate) fn open_chat_page(
        &mut self,
        id: TabId,
        file: LocalFile,
        title: String,
        offline: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> crate::Result<()> {
        let file = if offline { file.into_offline() } else { file };
        let tab = Tab {
            id,
            scope: super::scope(&self.endpoints[self.selected_endpoint]),
            workspace_id: "chat".to_owned(),
            location: Some(Location::Local { file }),
            title,
            origin: None,
            place: Place::Group,
            space: None,
            zoom: Zoom::default(),
        };
        self.browser.pages.ensure(&tab, window, cx)
    }

    /// The element page `id` lays out in, once the window has the page; on
    /// Windows it arrives a moment after it is opened.
    pub(crate) fn chat_page_element(&self, id: TabId) -> Option<PageElement> {
        self.browser.pages.element(id)
    }

    pub(crate) fn close_chat_page(&mut self, id: TabId) {
        self.browser.pages.close(id);
    }

    /// Asks for another frame once this one drew the pages in `ids` other
    /// than the window presented them, as a scroll that brings one into
    /// view or takes it out does: pages are presented from where the last
    /// frame drew them. Paints nothing.
    /// Each page comes with how tall it draws.
    pub(crate) fn chat_pages_settle(
        &self,
        pages: Vec<(TabId, f32)>,
        presented: std::rc::Rc<std::cell::RefCell<Vec<TabId>>>,
    ) -> impl IntoElement {
        let drawn = self.browser.pages.drawn();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let drawn = drawn.borrow();
                let presented = presented.borrow();
                let moved = pages.iter().any(|(id, height)| {
                    let visible = drawn
                        .get(id)
                        .is_some_and(|bounds| chat_page_visible(*bounds, *height));
                    visible != presented.contains(id)
                });
                if moved {
                    window.request_animation_frame();
                }
            },
        )
        .absolute()
        .size_0()
    }
}

/// Whether a chat page that drew `drawn`, cropped to what showed, of a page
/// `height` tall, shows: any of it beneath the window's drawing on macOS,
/// which crops it; only the whole of it on Windows and Linux X11, where it lies
/// above.
pub(crate) fn chat_page_visible(drawn: Bounds<Pixels>, height: f32) -> bool {
    let shows = drawn.size.width > gpui::px(0.) && drawn.size.height > gpui::px(0.);
    if cfg!(not(target_os = "macos")) {
        shows && drawn.size.height >= gpui::px(height - 2.)
    } else {
        shows
    }
}

#[cfg(test)]
mod tests {
    use super::ChatPagePost;

    #[test]
    fn a_chat_page_reports_its_height_and_results_but_nothing_else() {
        assert_eq!(
            ChatPagePost::parse(r#"{"kind":"size","height":312.4}"#),
            Some(ChatPagePost::Size(312.4))
        );
        for bad in [
            r#"{"kind":"size","height":0}"#,
            r#"{"kind":"size","height":-5}"#,
            r#"{"kind":"size","height":"tall"}"#,
            r#"{"kind":"favicon","href":"x.png"}"#,
            r#"{"kind":"cancel"}"#,
            "{",
        ] {
            assert_eq!(ChatPagePost::parse(bad), None, "{bad}");
        }
        assert_eq!(
            ChatPagePost::parse(r#"{"kind":"size","height":1e300}"#),
            Some(ChatPagePost::Size(f32::from(u16::MAX)))
        );
        assert_eq!(
            ChatPagePost::parse(r#"{"kind":"send","summary":"Picked B","data":{"variant":"B"}}"#),
            Some(ChatPagePost::Sent(
                "The page sent a result: \"Picked B\"\n```json\n{\"variant\":\"B\"}\n```".into()
            ))
        );
        let Some(ChatPagePost::Sent(text)) =
            ChatPagePost::parse(r#"{"kind":"send","summary":"Dark\u001b[2J"}"#)
        else {
            panic!("a summary alone is a result");
        };
        assert!(!text.contains('\u{1b}'), "no terminal escapes: {text:?}");
    }
}
