//! Web pages shown inside a chat: an HTML fence the agent wrote, or an
//! HTML file one of its tool calls wrote. Where pages show in the window
//! (macOS and Windows), one opens live in the message, in place of its card,
//! and scrolls with it; elsewhere it opens in the system browser. Either is
//! copied first to a file of its own, in a folder only this user can read,
//! so the page's script can read nothing beside it: an HTML file's siblings
//! stay out of reach, at the cost of the stylesheets and scripts it loads
//! from them.
//!
//! A page starts [`PAGE_HEIGHT`] tall and then fits what it holds, between
//! [`MIN_HEIGHT`] and [`MAX_HEIGHT`], scrolling past that: a script the app
//! adds reports its height. What its `sheprd.send` gives waits on the page's
//! bar until the person adds it to the chat's message box (`posted`).
//!
//! A page in a message lies beneath the window's drawing on macOS, so the
//! list's clip crops it like any row; on Windows it lies above, so it shows
//! only while the whole of it is in view. Either way it shows only where
//! the last frame drew it, and a frame that moves it asks for one more.
//!
//! The page is the agent's, so it is untrusted: it loads because the user
//! asked, or because `[chat] render_html` says to load pages as they come,
//! and it gets what a local browser tab gets, no more.

mod error;
mod posted;
mod preview;

pub(crate) use error::Error;

use crate::{
    SheprdWindow,
    browser::TabId,
    i18n::{Localize, fl},
    notifications::safe_text,
};
use gpui::{AppContext as _, Context, Window};
use sheprd_chat_protocol::EntryId;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::Arc,
};

/// How tall a page draws in a message until it says how tall it is.
pub(crate) const PAGE_HEIGHT: f32 = 420.;
/// The least and most a page draws, whatever it says: a taller one scrolls.
pub(crate) const MIN_HEIGHT: f32 = 96.;
pub(crate) const MAX_HEIGHT: f32 = 900.;
/// Pages a chat keeps live; showing another closes the oldest.
const MAX_LIVE: usize = 4;

/// Where in the transcript a page shows: the part of an agent message that
/// holds the fence, or [`PageKey::TOOL`] under a tool call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PageKey {
    pub(crate) entry: EntryId,
    pub(crate) part: usize,
}

impl PageKey {
    /// The part a tool call's page takes.
    pub(crate) const TOOL: usize = usize::MAX;
}

/// A page live in a chat's message.
#[derive(Debug)]
pub(crate) struct ChatPage {
    pub(crate) key: PageKey,
    pub(crate) id: TabId,
    /// How tall it draws, from what it last reported.
    pub(crate) height: f32,
    /// The last result it sent with `sheprd.send`, as message-box text,
    /// until the person adds it.
    pub(crate) result: Option<String>,
    /// The copy it loads, whose bytes name it in the Library.
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "linux")),
        expect(dead_code, reason = "only macOS and Linux capture page previews")
    )]
    pub(crate) file: Option<PathBuf>,
    /// Whether it has said how tall it is, so it has laid out.
    pub(crate) sized: bool,
    /// Whether a picture of it for its Library preview was asked for.
    pub(crate) previewed: bool,
}

impl ChatPage {
    pub(crate) fn new(key: PageKey, id: TabId) -> Self {
        Self {
            key,
            id,
            height: PAGE_HEIGHT,
            result: None,
            file: None,
            sized: false,
            previewed: false,
        }
    }

    /// Fits the page to content `reported` tall, within the bounds; true
    /// when that changes how tall it draws.
    pub(crate) fn fit(&mut self, reported: f32) -> bool {
        let height = reported.ceil().clamp(MIN_HEIGHT, MAX_HEIGHT);
        let changed = (height - self.height).abs() >= 1.;
        if changed {
            self.height = height;
        }
        changed
    }

    /// A number for the element ids of the page's controls.
    pub(crate) fn id_number(&self) -> u64 {
        self.id.number()
    }
}

/// What to show.
#[derive(Clone, Debug)]
pub(crate) enum PageSource {
    /// An HTML fence's source.
    Html(Arc<str>),
    /// An HTML fence's source, loading by itself and so served with an offline
    /// `Content-Security-Policy` HTTP header.
    Offline(Arc<str>),
    /// An HTML file on the chat's machine.
    File(PathBuf),
}

impl SheprdWindow {
    /// Shows `source` in the message at `key` of the chat in `pane_id`, or
    /// in the system browser where pages cannot show in the window.
    pub(crate) fn show_chat_page(
        &mut self,
        pane_id: &str,
        key: PageKey,
        source: PageSource,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        let offline = matches!(source, PageSource::Offline(_));
        let copied = match source {
            PageSource::File(path) => {
                if let Some(host) = pane.target.route.remote_name() {
                    pane.error = Some(fl!("chat-page-remote", host = safe_text(host, 80)));
                    cx.notify();
                    return;
                }
                cx.background_spawn(async move {
                    let html = read_page(&path)?;
                    write_page(&html)
                })
            }
            PageSource::Html(html) | PageSource::Offline(html) => {
                let html = html.as_bytes().to_vec();
                cx.background_spawn(async move { write_page(&html) })
            }
        };
        let pane_id = pane_id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let copied = copied.await;
            let _ = this.update_in(cx, |this, window, cx| match copied {
                // Show code while the page was being copied wins over it.
                // Without embedding the page opens in the browser and the
                // code stays, so the choice cannot be overridden.
                Ok(_)
                    if crate::browser::embedded()
                        && this
                            .chats
                            .pane(&pane_id)
                            .is_some_and(|pane| pane.code.shows_code(key)) => {}
                Ok(path) => this.open_chat_file(&pane_id, key, path, offline, window, cx),
                Err(error) => this.chat_page_failed(&pane_id, error.localize(), cx),
            });
        })
        .detach();
    }

    /// Loads the pages `render_html = "always"` asked for while the chat
    /// drew, once the frame is done.
    pub(crate) fn load_queued_pages(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        let queued = pane.code.take_queued();
        if queued.is_empty() {
            return;
        }
        let pane_id = pane_id.to_owned();
        cx.defer_in(window, move |this, window, cx| {
            for (key, page) in queued {
                this.show_chat_page(&pane_id, key, PageSource::Offline(page), window, cx);
            }
        });
    }

    fn chat_page_failed(&mut self, pane_id: &str, error: String, cx: &mut Context<Self>) {
        if let Some(pane) = self.chats.pane_mut(pane_id) {
            pane.error = Some(fl!("chat-page-failed", error = error));
        }
        cx.notify();
    }

    fn open_chat_file(
        &mut self,
        pane_id: &str,
        key: PageKey,
        path: PathBuf,
        offline: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !crate::browser::embedded() {
            // Auto-loaded pages never open in the system browser, where
            // `file:` pages get no offline HTTP CSP header.
            if offline {
                return;
            }
            match url::Url::from_file_path(&path) {
                Ok(url) => {
                    cx.open_url(url.as_str());
                    self.show_flash(crate::window::Flash::success(fl!("chat-page-opened")), cx);
                }
                Err(()) => self.chat_page_failed(pane_id, Error::NotFile.localize(), cx),
            }
            return;
        }
        let home = crate::config::home().ok();
        let file = match crate::browser::LocalFile::new(&path, home.as_deref()) {
            Ok(file) => file,
            Err(error) => return self.chat_page_failed(pane_id, error.localize(), cx),
        };
        let open = self
            .chats
            .pane(pane_id)
            .is_some_and(|pane| pane.pages.iter().any(|page| page.key == key));
        if open {
            return;
        }
        self.chats.opened_pages += 1;
        let id = TabId::panel(self.chats.opened_pages);
        // A chat's page has no tab to show its title on.
        // i18n: data
        let title = "HTML page".to_owned();
        if let Err(error) = self.open_chat_page(id, file, title, offline, window, cx) {
            return self.chat_page_failed(pane_id, error.localize(), cx);
        }
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            self.close_chat_page(id);
            return;
        };
        pane.pages.push(ChatPage {
            file: Some(path),
            ..ChatPage::new(key, id)
        });
        pane.remeasure(key.entry);
        let oldest = (pane.pages.len() > MAX_LIVE).then(|| pane.pages.remove(0));
        if let Some(oldest) = oldest {
            pane.remeasure(oldest.key.entry);
            self.close_chat_page(oldest.id);
        }
        cx.notify();
    }

    /// Closes the page at `key` of the chat in `pane_id`, back to its card.
    pub(crate) fn hide_chat_page(&mut self, pane_id: &str, key: PageKey, cx: &mut Context<Self>) {
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        let Some(index) = pane.pages.iter().position(|page| page.key == key) else {
            return;
        };
        let page = pane.pages.remove(index);
        pane.remeasure(key.entry);
        self.close_chat_page(page.id);
        cx.notify();
    }

    #[cfg(any(test, not(target_os = "macos")))]
    pub(crate) fn chat_menu_covers_page(&self, id: TabId) -> bool {
        id.is_panel()
            && self
                .chats
                .panes()
                .any(|pane| pane.menu.is_some() && pane.pages.iter().any(|page| page.id == id))
    }

    /// The chat pages to show this frame: those of chats on screen that the
    /// last frame drew, and on Windows/Linux drew whole.
    pub(crate) fn shown_chat_pages(&self, cx: &gpui::App) -> Vec<TabId> {
        let drawn = self.browser.drawn_pages();
        let drawn = drawn.borrow();
        // Most frames have no inline pages. Avoid walking the groups then.
        if !drawn.keys().any(|id| id.is_panel()) {
            self.chats.presented.borrow_mut().clear();
            return Vec::new();
        }
        // Last frame's bounds can outlive a tab switch or a return to raw
        // mode. Use the same visible panes as other chat visuals on both backends.
        let shown: Vec<TabId> = self
            .visible_chat_panes(cx)
            .into_iter()
            .filter_map(|pane| self.chats.pane(&pane))
            .flat_map(|chat| &chat.pages)
            .filter(|page| {
                drawn
                    .get(&page.id)
                    .is_some_and(|bounds| crate::browser::chat_page_visible(*bounds, page.height))
            })
            .map(|page| page.id)
            .collect();
        self.chats.presented.replace(shown.clone());
        shown
    }
}

/// Bytes of an HTML file shown; a larger one is refused.
const MAX_FILE: u64 = 4 * 1024 * 1024;

/// The HTML file at `path`, when it is a bounded regular file.
fn read_page(path: &Path) -> Result<Vec<u8>, Error> {
    use std::io::Read as _;
    let mut html = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_FILE + 1)
        .read_to_end(&mut html)?;
    if html.len() as u64 > MAX_FILE {
        return Err(Error::TooLarge);
    }
    Ok(html)
}

/// Writes a page to `index.html` in a folder of its own, named by what it
/// holds, and returns the file. Blocks, so it runs off the UI thread.
fn write_page(html: &[u8]) -> Result<PathBuf, Error> {
    write_preview(html, "index.html")
}

/// Give an attachment the same isolation as an inline page. Its original
/// directory can contain unrelated files, including other agents’ output.
pub(crate) fn attachment_preview(path: &Path, len: u64) -> Result<PathBuf, Error> {
    use std::io::Read as _;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(Error::NotFile)?;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(len.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != len {
        return Err(Error::TooLarge);
    }
    write_preview(&bytes, name)
}

pub(super) fn write_preview(bytes: &[u8], name: &str) -> Result<PathBuf, Error> {
    let root = private_folder("pages").ok_or(Error::Folder)?;
    let mut hasher = DefaultHasher::new();
    if name != "index.html" {
        name.hash(&mut hasher);
    }
    bytes.hash(&mut hasher);
    let folder = root.join(format!("{:016x}", hasher.finish()));
    private_dir(&root)?;
    private_dir(&folder)?;
    let file = folder.join(name);
    std::fs::write(&file, bytes)?;
    Ok(file)
}

/// The per-user folder for chat files of one `kind`, such as pages. A local
/// page may not be served from a folder with a hidden name in its path, so
/// on macOS and Windows it is the user's own temporary folder.
#[cfg(any(target_os = "macos", windows))]
pub(super) fn private_folder(kind: &str) -> Option<PathBuf> {
    Some(std::env::temp_dir().join(format!("herdr-chat-{kind}")))
}

/// Elsewhere `/tmp` is shared with other users, so the page goes in the
/// user's runtime or cache folder.
#[cfg(not(any(target_os = "macos", windows)))]
pub(super) fn private_folder(kind: &str) -> Option<PathBuf> {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .or_else(|| std::env::var_os("XDG_CACHE_HOME"))
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    base.is_absolute()
        .then(|| base.join(format!("herdr-gpui-chat-{kind}")))
}

/// Creates `path`, readable by this user alone where the platform says so.
pub(super) fn private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

#[cfg(test)]
mod tests;
