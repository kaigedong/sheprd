//! The pictures a chat's rail lists under Shared here, shown large over the
//! chat as its own pictures are. They come from the library rather than the
//! transcript, which may hold only a chat's latest part: each shows its
//! thumbnail at once, and its full size once read off the UI thread.

use crate::chat::view::viewer::{Frame, Show, Showing};
use crate::{
    SheprdWindow,
    chat::visual::Drawn,
    i18n::Localize as _,
    library::{self, Act, model::Loaded},
};
use gpui::*;
use sheprd_library::Item;
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use uuid::Uuid;

/// Full-size pictures kept on each side of the one shown.
const KEPT: usize = 1;

/// A library item's thumbnail.
pub(in crate::chat) type Thumb = (Uuid, Arc<Image>);

/// The picture a window is reading for a viewer. One is read at a time, so
/// pictures stepped past never pile up blocking work.
pub(crate) struct Reading {
    cancelled: Arc<AtomicBool>,
    id: Uuid,
    /// None for the Library section itself.
    pane: Option<String>,
}

#[cfg(test)]
impl Reading {
    /// A read for another chat, holding the window's one slot.
    pub(crate) fn elsewhere() -> Self {
        Self {
            cancelled: Arc::default(),
            id: Uuid::nil(),
            pane: Some("elsewhere".into()),
        }
    }
}

/// The pictures browsed, in the rail's order: the newest first.
pub(super) struct Gallery {
    /// Full-size pictures read so far near the one shown, or why not.
    drawn: HashMap<Uuid, Result<Drawn, String>>,
    index: usize,
    /// Never empty.
    items: Vec<Item>,
    /// Reads the rest of the chat's pictures, past those the rail holds.
    list: Option<Task<()>>,
    thumbs: HashMap<Uuid, Arc<Image>>,
}

impl Gallery {
    /// The pictures of `loaded`, at `id`; `None` when that is not one.
    fn new(loaded: &Loaded, id: Uuid) -> Option<Self> {
        let items: Vec<Item> = loaded
            .listing
            .items
            .iter()
            .filter(|item| library::drawable(item))
            .cloned()
            .collect();
        Some(Self {
            drawn: HashMap::new(),
            index: items.iter().position(|item| item.id == id)?,
            items,
            list: None,
            thumbs: loaded.thumbs.clone(),
        })
    }

    fn current(&self) -> &Item {
        &self.items[self.index]
    }

    pub(super) fn frame(&self) -> Frame<'_> {
        let item = self.current();
        let name = item
            .title
            .as_deref()
            .or_else(|| Path::new(item.name.as_deref()?).file_stem()?.to_str());
        let caption = match (name, item.detail.as_deref()) {
            (Some(name), Some(detail)) => Some(format!("{name}\n{detail}")),
            (name, detail) => name.or(detail).map(ToOwned::to_owned),
        };
        Frame {
            caption,
            next: self.index + 1 < self.items.len(),
            position: (self.items.len() > 1).then_some((self.index + 1, self.items.len())),
            previous: self.index > 0,
            show: match self.drawn.get(&item.id) {
                Some(Ok(drawn)) => Show::Ready(drawn),
                Some(Err(error)) => Show::Failed(error),
                None => Show::Loading(self.thumbs.get(&item.id)),
            },
        }
    }

    /// Moves to the next picture, or the one before. Whether there was one.
    pub(super) fn step(&mut self, forward: bool) -> bool {
        let target = if forward {
            Some(self.index + 1).filter(|index| *index < self.items.len())
        } else {
            self.index.checked_sub(1)
        };
        if let Some(target) = target {
            self.index = target;
        }
        target.is_some()
    }

    /// Takes the chat's whole list, staying on the picture shown.
    fn extend(&mut self, loaded: &Loaded) {
        if let Some(all) = Self::new(loaded, self.current().id) {
            self.index = all.index;
            self.items = all.items;
            self.thumbs.extend(all.thumbs);
        }
    }

    /// Lets go of the full-size pictures far from the one shown, and gives
    /// back their textures.
    fn trim(&mut self) -> Vec<Arc<RenderImage>> {
        let first = self.index.saturating_sub(KEPT);
        let last = (self.index + KEPT).min(self.items.len() - 1);
        let near: Vec<Uuid> = self.items[first..=last]
            .iter()
            .map(|item| item.id)
            .collect();
        self.drawn
            .extract_if(|id, _| !near.contains(id))
            .filter_map(|(_, drawn)| Some(drawn.ok()?.texture))
            .collect()
    }

    /// Every full-size texture, and the thumbnails whose decoded copies
    /// the viewer may have made, for a viewer going away.
    pub(super) fn into_released(self) -> (Vec<Arc<RenderImage>>, Vec<Thumb>) {
        let textures = self
            .drawn
            .into_values()
            .filter_map(|drawn| Some(drawn.ok()?.texture))
            .collect();
        (textures, self.thumbs.into_iter().collect())
    }
}

impl SheprdWindow {
    /// Opens an item of the rail's Shared here section: a picture over the
    /// chat in `pane_id`, with the chat's others to either side, and
    /// anything else where it opens from the Library.
    pub(in crate::chat) fn open_chat_shared(
        &mut self,
        pane_id: &str,
        item: &Item,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.chats.pane(pane_id).and_then(|chat| {
            let loaded = self.chat_library(chat)?;
            let rest = loaded.listing.more.then(|| library::thread(chat)).flatten();
            Some((Gallery::new(loaded, item.id)?, rest))
        });
        let Some((gallery, rest)) = found else {
            self.act_on_library_item(item, Act::Open, window, cx);
            return;
        };
        self.show_chat_viewer(pane_id, Showing::Shared(Box::new(gallery)), window, cx);
        self.load_shared_picture(pane_id, cx);
        let Some(read) = rest.and_then(|thread| self.read_chat_pictures(thread, cx)) else {
            return;
        };
        let pane = pane_id.to_owned();
        let list = cx.spawn(async move |this, cx| {
            let loaded = read.await;
            let _ = this.update(cx, |this, cx| {
                let Some(gallery) = this.chat_gallery(&pane) else {
                    return;
                };
                match loaded {
                    Ok(loaded) => gallery.extend(&loaded),
                    // The rail's own pictures can still be browsed.
                    Err(error) => tracing::debug!(%error, "a chat's pictures were not read"),
                }
                this.redraw_terminal(cx);
                cx.notify();
            });
        });
        // Held by the gallery, so it ends with it.
        if let Some(gallery) = self.chat_gallery(pane_id) {
            gallery.list = Some(list);
        }
    }

    fn chat_gallery(&mut self, pane_id: &str) -> Option<&mut Gallery> {
        match &mut self.chats.pane_mut(pane_id)?.viewer.as_mut()?.showing {
            Showing::Shared(gallery) => Some(gallery),
            Showing::Chat(_) | Showing::File(..) => None,
        }
    }

    /// Reads the library picture now shown over `pane_id`, unless it is
    /// here. It may have to come from the machine it was made on. While
    /// another is read, the one shown waits its turn, and one stepped past
    /// is called off.
    pub(super) fn load_shared_picture(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(gallery) = self.chat_gallery(pane_id) else {
            return;
        };
        let item = gallery.current().clone();
        let known = gallery.drawn.contains_key(&item.id);
        let gone = gallery.trim();
        if let Some(pane) = self.chats.pane_mut(pane_id) {
            pane.prepared.visuals.release(gone);
        }
        if let Some(reading) = &self.library.picture {
            // A picture this viewer stepped past is called off; whatever
            // waits, here or over another chat, starts when the read ends.
            if !known && reading.pane.as_deref() == Some(pane_id) && reading.id != item.id {
                reading.cancelled.store(true, Ordering::Release);
            }
            return;
        }
        self.start_shared_read(Some(pane_id), cx);
    }

    /// The Library and all the rails share the window's one read slot.
    pub(crate) fn start_shared_read(
        &mut self,
        pane_id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.library.picture.is_some() {
            return false;
        }
        let pending = match pane_id {
            Some(pane) => self.chat_gallery(pane).and_then(|gallery| {
                let item = gallery.current();
                (!gallery.drawn.contains_key(&item.id)).then_some(item)
            }),
            None => self.pending_library_picture(),
        };
        let Some(item) = pending.cloned() else {
            return false;
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let Some(read) = self.read_library_picture(&item, cancelled.clone(), cx) else {
            return false;
        };
        self.library.picture = Some(Reading {
            cancelled: cancelled.clone(),
            id: item.id,
            pane: pane_id.map(str::to_owned),
        });
        let pane = pane_id.map(str::to_owned);
        // Runs to its end, so the next read starts only once this one's
        // blocking work is over.
        cx.spawn(async move |this, cx| {
            let drawn = read.await;
            let _ = this.update(cx, |this, cx| {
                this.library.picture = None;
                // A read can finish decoding after cancellation or after its
                // viewer disappears. Retire any texture that has no owner.
                if cancelled.load(Ordering::Acquire) {
                    if let Ok(unused) = drawn {
                        library::release_picture(unused, cx);
                    }
                } else if let Some(pane) = &pane {
                    if let Some(gallery) = this.chat_gallery(pane) {
                        let result = match drawn {
                            Err(library::Error::Picture(error)) => Err(error.localize()),
                            Err(error) => Err(error.to_string()),
                            Ok(drawn) => Ok(drawn),
                        };
                        if let Some(Ok(old)) = gallery.drawn.insert(item.id, result) {
                            library::release_picture(old, cx);
                        }
                    } else if let Ok(unused) = drawn {
                        library::release_picture(unused, cx);
                    }
                } else {
                    this.finish_library_picture(item.id, drawn, cx);
                }
                this.start_waiting_read(pane.as_deref(), cx);
                this.redraw_terminal(cx);
                cx.notify();
            });
        })
        .detach();
        true
    }

    /// Prefer the visible Library, then the chat that just finished reading.
    pub(in crate::chat) fn start_waiting_read(
        &mut self,
        pane_id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if self.start_shared_read(None, cx) {
            return;
        }
        let shown: Vec<String> = self
            .chats
            .panes()
            .filter(|chat| {
                chat.viewer
                    .as_ref()
                    .is_some_and(|viewer| matches!(viewer.showing, Showing::Shared(_)))
            })
            .map(|chat| chat.target.pane_id.clone())
            .filter(|pane| Some(pane.as_str()) != pane_id)
            .collect();
        let _started = pane_id
            .into_iter()
            .map(str::to_owned)
            .chain(shown)
            .any(|pane| self.start_shared_read(Some(&pane), cx));
    }

    /// Calls off a read when its viewer closes or changes pictures.
    pub(crate) fn cancel_shared_read(&mut self, pane_id: Option<&str>) {
        if let Some(reading) = self
            .library
            .picture
            .as_ref()
            .filter(|reading| reading.pane.as_deref() == pane_id)
        {
            reading.cancelled.store(true, Ordering::Release);
        }
    }

    /// Lets go of thumbnails a viewer drew, except those the rail draws.
    pub(in crate::chat) fn forget_viewer_thumbs(&self, thumbs: Vec<Thumb>, cx: &mut App) {
        for (id, thumb) in thumbs {
            if !self.library.rail.draws(id) {
                thumb.remove_asset(cx);
            }
        }
    }

    /// Opens the library picture shown in its own program, as for one the
    /// viewer could not draw.
    pub(super) fn open_shared_outside(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(item) = self.chat_gallery(pane_id).map(|it| it.current().clone()) {
            self.act_on_library_item(&item, Act::Open, window, cx);
        }
    }
}
