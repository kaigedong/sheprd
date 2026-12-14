//! One window's native web views, one per browser tab it has shown. One per
//! side of a split is visible. On macOS each lies beneath the window's own
//! drawing; on Windows each lies above it, and the window hides the ones its
//! overlays reach. See [`super::page`].
use super::{
    Location, Tab, TabId, WebUrl, Zoom,
    location::PREVIEW_SCHEME,
    page::{Drawn, Page, PageElement},
    preview::{Folder, HostSource, PageLoads, Preview},
};
use crate::SheprdWindow;
use gpui::{Context, Window};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::sync::{Arc, Mutex, PoisonError};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::mpsc::{self, Receiver, SyncSender, TrySendError},
};
#[cfg(target_os = "macos")]
use wry::raw_window_handle::HasWindowHandle;

/// Enough for a burst of title and load reports between two window ticks;
/// later ones are dropped rather than queued without bound.
const EVENT_CAPACITY: usize = 64;

/// What a page reported, from the tab `P` names. Handlers run on the
/// platform's callbacks, so they only queue these for the window to apply on
/// its next tick.
#[derive(Debug)]
pub(crate) enum Event<P = TabId> {
    Title(P, String),
    Loaded(P, String),
    /// The page asked for a new window, which becomes a new, unrelated tab.
    /// macOS and Linux X11 ask for this only when they cannot build the popup
    /// themselves (or when the opener is a local preview page).
    NewWindow(P, String),
    /// The page opened a popup, already built and linked to it, which the
    /// window adopts as a new tab. Built on macOS and Linux X11/XWayland.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Opened(P, WebUrl, Source, super::popup::Popup),
    /// A popup's script closed it, which closes its tab.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Closed(P),
    /// A screenshot for a note, or `None` when WebKit had none. Taken on macOS
    /// and Linux X11/XWayland.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Captured(P, u64, Option<super::snapshot::Capture>),
    /// A message the annotation picker or the page bridge posted, and the
    /// frame that posted it. Any script in any frame can post one, so it is
    /// parsed as untrusted input.
    Posted(P, String, super::PostedFrom),
}

/// The page a report came from. A popup's page exists before its tab does,
/// so its reports name the popup until the window adopts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Source {
    Tab(TabId),
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Popup(u64),
}

/// Popups are numbered across windows, so a key never names two.
#[cfg(any(target_os = "macos", target_os = "linux"))]
static NEXT_POPUP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Event<Source> {
    /// The same report from the tab `tab` finds for its source, or `None`
    /// for a popup no tab adopted.
    fn resolve(self, tab: impl Fn(Source) -> Option<TabId>) -> Option<Event> {
        Some(match self {
            Self::Title(source, title) => Event::Title(tab(source)?, title),
            Self::Loaded(source, url) => Event::Loaded(tab(source)?, url),
            Self::NewWindow(source, url) => Event::NewWindow(tab(source)?, url),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Opened(source, url, popup, page) => Event::Opened(tab(source)?, url, popup, page),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Closed(source) => Event::Closed(tab(source)?),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Captured(source, capture, captured) => {
                Event::Captured(tab(source)?, capture, captured)
            }
            Self::Posted(source, body, from) => Event::Posted(tab(source)?, body, from),
        })
    }
}

/// Longer posts are dropped before they are queued.
const MAX_POST_BYTES: usize = 64 * 1024;

/// A page being built.
// Only Windows builds pages afterwards; elsewhere none is ever built.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) struct Build {
    number: u64,
    /// Where the page was asked to go while it was built.
    pub(super) location: Option<Location>,
}

pub(crate) struct Pages {
    pages: HashMap<TabId, Rc<Page>>,
    /// The pages being built, outside the App's borrow. Only Windows builds
    /// pages that way; see `super::building`.
    building: HashMap<TabId, Build>,
    /// Numbers each build, so a build's page is kept only while it is still
    /// its tab's latest build.
    #[cfg_attr(not(windows), allow(dead_code))]
    builds: u64,
    shown: Vec<TabId>,
    /// Where each page drew in the frame being drawn.
    drawn: Drawn,
    /// Tabs whose WebKitGTK webview has finished its first load so `lb-wry`'s
    /// `pending_scripts` queue has drained and `evaluate_script_with_callback`
    /// will actually invoke its callback instead of dropping it.
    #[cfg(target_os = "linux")]
    eval_ready: HashSet<TabId>,
    outbox: Outbox,
    events: Receiver<Event<Source>>,
    /// The tab each adopted popup became.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    adopted: HashMap<u64, TabId>,
    /// Disarms each adopted Linux popup's close/destroy signals when Sheprd
    /// itself closes or drops the tab.
    #[cfg(target_os = "linux")]
    close_guards: HashMap<TabId, super::popup::CloseGuard>,
    /// Each adopted popup's UI delegate, which its view holds only weakly.
    #[cfg(target_os = "macos")]
    delegates: HashMap<TabId, objc2::rc::Retained<super::popup::Closer>>,
    /// Where each hidden page was before it was moved out of the window.
    #[cfg(target_os = "macos")]
    parked: HashMap<TabId, super::parking::Parked>,
    /// What starts a new fetch budget for each host's page when it reloads.
    host_loads: HashMap<TabId, PageLoads>,
    offline: HashSet<TabId>,
    /// Reads local pages' files; started with the first page.
    preview: Option<Rc<Preview>>,
    /// The theme the kit serves local pages, and the colors it came from.
    theme: (super::kit::ThemeKey, String),
    /// Whether that theme is light, which every page reports as its color
    /// scheme; `None` until the window sets a theme.
    light: Option<bool>,
}

impl Default for Pages {
    fn default() -> Self {
        let (sender, events) = mpsc::sync_channel(EVENT_CAPACITY);
        Self {
            pages: HashMap::new(),
            building: HashMap::new(),
            builds: 0,
            shown: Vec::new(),
            drawn: Drawn::default(),
            #[cfg(target_os = "linux")]
            eval_ready: HashSet::new(),
            outbox: Outbox {
                sender,
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                closed: Arc::default(),
                #[cfg(target_os = "linux")]
                parent_xid: Arc::default(),
            },
            events,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            adopted: HashMap::new(),
            #[cfg(target_os = "linux")]
            close_guards: HashMap::new(),
            #[cfg(target_os = "macos")]
            delegates: HashMap::new(),
            #[cfg(target_os = "macos")]
            parked: HashMap::new(),
            host_loads: HashMap::new(),
            offline: HashSet::new(),
            preview: None,
            theme: Default::default(),
            light: None,
        }
    }
}

/// Where a page's handlers send what it reports.
#[derive(Clone)]
struct Outbox {
    sender: SyncSender<Event<Source>>,
    /// Popups whose script closed them. A close must not be dropped with
    /// the queue full, or its tab would stay, so these wait here instead:
    /// at most one entry per popup.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    closed: Arc<Mutex<HashSet<u64>>>,
    /// Owning GPUI window's X11 XID while this `Pages` is alive (`0` once
    /// dropped or before the first embedded page is created), so popup
    /// callbacks create child views in the same GPUI window and refuse to run
    /// after the window closes.
    #[cfg(target_os = "linux")]
    parent_xid: Arc<std::sync::atomic::AtomicU32>,
}

#[cfg(target_os = "linux")]
impl Outbox {
    fn set_parent_xid(&self, xid: u32) {
        self.parent_xid
            .store(xid, std::sync::atomic::Ordering::Release);
    }

    fn clear_parent_xid(&self) {
        self.parent_xid
            .store(0, std::sync::atomic::Ordering::Release);
    }

    fn parent_x11(&self) -> Option<super::linux::X11Parent> {
        let xid = self.parent_xid.load(std::sync::atomic::Ordering::Acquire);
        super::linux::X11Parent::from_xid(xid)
    }
}

fn report(sender: &SyncSender<Event<Source>>, event: Event<Source>) {
    if let Err(TrySendError::Full(event)) = sender.try_send(event) {
        tracing::debug!(?event, "Dropped a browser event");
    }
}

/// The handlers every page has, its own or a popup's, reporting as `source`.
/// A web popup must never share a local tab's preview scheme handler.
/// `loads` hears when a host's page starts loading, at the top level or on
/// reload, which gives it a new fetch budget.
fn with_handlers<'a>(
    builder: wry::WebViewBuilder<'a>,
    source: Source,
    outbox: &Outbox,
    navigation: Navigation,
    loads: Option<PageLoads>,
) -> wry::WebViewBuilder<'a> {
    let (title, loaded, posted, popup) = (
        outbox.sender.clone(),
        outbox.sender.clone(),
        outbox.sender.clone(),
        outbox.clone(),
    );
    builder
        .with_devtools(cfg!(debug_assertions))
        .with_navigation_handler(move |url| navigation.allows(&url))
        .with_new_window_req_handler(move |url, features| {
            if navigation == Navigation::Confined {
                return wry::NewWindowResponse::Deny;
            }
            new_window(source, url, features, &popup, navigation == Navigation::Web)
        })
        // Nothing a page offers is saved to disk.
        .with_download_started_handler(|_, _| false)
        .with_document_title_changed_handler(move |text| {
            report(&title, Event::Title(source, text));
        })
        .with_on_page_load_handler(move |event, url| match event {
            wry::PageLoadEvent::Started => {
                if let Some(loads) = &loads {
                    loads.started();
                }
            }
            wry::PageLoadEvent::Finished => report(&loaded, Event::Loaded(source, url)),
        })
        .with_ipc_handler(move |request| {
            // wry names the frame that posted, not the page's main frame.
            let from = super::PostedFrom::of(&request.uri().to_string());
            let body = request.into_body();
            if body.len() <= MAX_POST_BYTES {
                report(&posted, Event::Posted(source, body, from));
            }
        })
}

/// Answers a page's request for a new window. On macOS and Linux X11/XWayland
/// the popup is built now, linked to its opener; elsewhere, or when that
/// fails, the address opens in a new, unrelated tab.
fn new_window(
    opener: Source,
    url: String,
    features: wry::NewWindowFeatures,
    outbox: &Outbox,
    allow_related_popup: bool,
) -> wry::NewWindowResponse {
    #[cfg(target_os = "macos")]
    if allow_related_popup
        && let (Some(mtm), Ok(address)) = (objc2::MainThreadMarker::new(), WebUrl::try_from(&*url))
        && !features.opener.webview.isHiddenOrHasHiddenAncestor()
        && objc2_app_kit::NSApplication::sharedApplication(mtm).isActive()
    {
        let key = NEXT_POPUP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let source = Source::Popup(key);
        let builder = with_handlers(
            wry::WebViewBuilder::new(),
            source,
            outbox,
            Navigation::Web,
            None,
        );
        let closed = outbox.closed.clone();
        let built = super::popup::build(
            builder,
            features.opener,
            move || {
                closed
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(key);
            },
            mtm,
        );
        match built {
            Ok(popup) => {
                let webview = popup.webview(mtm);
                // A popup the window never hears of would stay hidden.
                return match outbox
                    .sender
                    .try_send(Event::Opened(opener, address, source, popup))
                {
                    Ok(()) => wry::NewWindowResponse::Create { webview },
                    Err(_) => wry::NewWindowResponse::Deny,
                };
            }
            Err(error) => tracing::debug!(%error, "Cannot build a popup"),
        }
    }
    #[cfg(target_os = "linux")]
    if allow_related_popup
        && let (Ok(address), Some(parent)) = (WebUrl::try_from(&*url), outbox.parent_x11())
        && super::popup::opener_allows_popup(&features.opener.webview)
    {
        let key = NEXT_POPUP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let source = Source::Popup(key);
        let builder = with_handlers(
            wry::WebViewBuilder::new(),
            source,
            outbox,
            Navigation::Web,
            None,
        );
        let closed = outbox.closed.clone();
        let built = super::popup::build(builder, features.opener, &parent, move || {
            closed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key);
        });
        match built {
            Ok(popup) => {
                if let Some(webview) = popup.webview() {
                    // A popup the window never hears of would stay hidden.
                    return match outbox
                        .sender
                        .try_send(Event::Opened(opener, address, source, popup))
                    {
                        Ok(()) => wry::NewWindowResponse::Create { webview },
                        Err(_) => wry::NewWindowResponse::Deny,
                    };
                }
            }
            Err(error) => tracing::debug!(%error, "Cannot build a popup"),
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = (features, allow_related_popup);
    report(&outbox.sender, Event::NewWindow(opener, url));
    wry::NewWindowResponse::Deny
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Navigation {
    /// Chat panels and offline attachments cannot leave the preview or open popups.
    Confined,
    Local,
    Web,
}

impl Navigation {
    fn for_tab(id: TabId, offline: bool, has_folder: bool) -> Self {
        if id.is_panel() || offline {
            Self::Confined
        } else if has_folder {
            Self::Local
        } else {
            Self::Web
        }
    }

    fn allows(self, url: &str) -> bool {
        if url == "about:blank" || url.starts_with("about:srcdoc") {
            return true;
        }
        match self {
            Self::Confined => super::PostedFrom::of(url) == super::PostedFrom::Preview,
            Self::Local => {
                url.starts_with("herdr-preview://localhost/") || WebUrl::try_from(url).is_ok()
            }
            Self::Web => WebUrl::try_from(url).is_ok(),
        }
    }
}

impl Pages {
    /// The tabs this window has a page for, or is building one for.
    pub(crate) fn ids(&self) -> impl Iterator<Item = TabId> + '_ {
        self.pages.keys().chain(self.building.keys()).copied()
    }

    pub(crate) fn contains(&self, id: TabId) -> bool {
        self.pages.contains_key(&id)
    }

    /// Whether tab `id`'s WebKitGTK webview has committed/finished its first
    /// load and will invoke `evaluate_script_with_callback` callbacks.
    #[cfg(target_os = "linux")]
    pub(crate) fn eval_ready(&self, id: TabId) -> bool {
        self.eval_ready.contains(&id)
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn mark_eval_ready(&mut self, id: TabId) {
        self.eval_ready.insert(id);
    }

    /// Tab `id`'s page, for the control requests.
    pub(crate) fn page(&self, id: TabId) -> Option<&Rc<Page>> {
        self.pages.get(&id)
    }

    /// The element tab `id`'s page lays out in, if the window has the page.
    pub(crate) fn element(&self, id: TabId) -> Option<PageElement> {
        let page = self.pages.get(&id)?;
        Some(PageElement::new(id, page.clone(), self.drawn.clone()))
    }

    /// Where each page drew in the frame being drawn, filled as they lay out.
    pub(crate) fn drawn(&self) -> Drawn {
        self.drawn.clone()
    }

    /// Starts the next frame's record of where pages draw. The window calls
    /// it as it presents the pages, before they lay out.
    pub(crate) fn next_frame(&self) {
        self.drawn.borrow_mut().clear();
    }

    /// Whether tab `id`'s page is being built.
    pub(crate) fn is_building(&self, id: TabId) -> bool {
        self.building.contains_key(&id)
    }

    /// Whether tab `id`'s page is on screen, not hidden.
    #[cfg(target_os = "macos")]
    pub(crate) fn is_shown(&self, id: TabId) -> bool {
        self.shown.contains(&id)
    }

    /// Creates the page for `tab` if this window has not shown it yet and it
    /// has an address. Creating one starts the platform's web content
    /// processes, so this runs from input and ticks, never from render. On
    /// Windows the page is built afterwards, outside the App's borrow, and
    /// arrives when built; see `super::building`.
    pub(crate) fn ensure(
        &mut self,
        tab: &Tab,
        window: &mut Window,
        cx: &mut Context<SheprdWindow>,
    ) -> crate::Result<()> {
        // A machine's display takes a page's place, without a web view. The
        // machine runs on this computer, so a tab of another host's
        // workspace never gets it.
        #[cfg(target_os = "macos")]
        if let Some(Location::Machine { name }) = &tab.location {
            if !tab.scope.is_local() || self.pages.contains_key(&tab.id) {
                return Ok(());
            }
            let view = crate::machine::view(name, cx)?;
            super::page_keys::install();
            self.pages
                .insert(tab.id, Rc::new(Page::machine(view, window)?));
            return Ok(());
        }
        #[cfg(target_os = "linux")]
        if !super::linux::embedded() {
            return Ok(());
        }
        // A review tab is drawn by the app; only pages get a web view.
        let Some(location) = tab
            .location
            .as_ref()
            .filter(|location| location.is_page())
            .filter(|_| !self.pages.contains_key(&tab.id) && !self.is_building(tab.id))
        else {
            return Ok(());
        };
        // A host's page waits for a window to connect to its endpoint, which
        // it reads through, rather than load with nothing to read.
        if let Location::HostFile { file } = location
            && cx
                .try_global::<super::host_file::Hosts>()
                .and_then(|hosts| hosts.get(file.endpoint()))
                .is_none()
        {
            return Ok(());
        }
        let offline = matches!(location, Location::Local { file } if file.offline());
        let csp = offline.then_some(super::preview::OFFLINE_CSP);
        let id = tab.id;
        let preview = match &self.preview {
            Some(preview) => preview.clone(),
            None => {
                let preview = Rc::new(Preview::start()?);
                preview.set_theme(self.theme.1.clone());
                self.preview = Some(preview.clone());
                preview
            }
        };
        // The folder this page may read. A web page gets none, and a page
        // keeps the folder it was created with wherever it navigates.
        let root = match location {
            Location::Local { file } => Some(Folder::Local(file.root().to_owned())),
            // A host's page reads through the connection of the endpoint
            // it came from.
            Location::HostFile { file } => cx
                .try_global::<super::host_file::Hosts>()
                .and_then(|hosts| hosts.get(file.endpoint()))
                .map(|target| Folder::Host(HostSource::new(target.clone(), file))),
            Location::Web { .. }
            | Location::Review { .. }
            | Location::Code { .. }
            | Location::Orchestrator { .. }
            | Location::Devices
            | Location::DemoJournal
            | Location::CoreTerminal { .. }
            | Location::Machine { .. }
            | Location::RemoteMachine { .. } => None,
        };
        // Only a local page, which the agent wrote, gets `sheprd.send`.
        let bridge = if root.is_some() {
            super::annotate::BRIDGE
        } else {
            ""
        };
        let loads = match &root {
            Some(Folder::Host(page)) => Some(page.loads()),
            Some(Folder::Local(_)) | None => None,
        };
        if let Some(loads) = &loads {
            self.host_loads.insert(id, loads.clone());
        }
        if offline {
            self.offline.insert(id);
        }
        let builder = with_handlers(
            wry::WebViewBuilder::new(),
            Source::Tab(id),
            &self.outbox,
            Navigation::for_tab(id, offline, root.is_some()),
            loads,
        )
        .with_focused(false)
        .with_visible(false)
        .with_initialization_script(bridge)
        .with_initialization_script(if id.is_panel() {
            super::chat_pages::SIZE_SCRIPT
        } else {
            ""
        })
        .with_initialization_script(if offline {
            super::preview::OFFLINE_SCRIPT
        } else {
            ""
        })
        .with_url(location.page_url())
        .with_asynchronous_custom_protocol(
            PREVIEW_SCHEME.into(),
            move |_, request, responder| {
                preview.handle(root.as_ref(), csp, &request, responder);
            },
        );
        #[cfg(target_os = "macos")]
        {
            let _ = cx;
            // Window has an inherent `window_handle` of its own.
            let handle = HasWindowHandle::window_handle(window)?;
            let view = builder.build_as_child(&handle)?;
            super::page_keys::install();
            self.add(id, view, window)
        }
        #[cfg(target_os = "linux")]
        {
            let _ = cx;
            let parent = super::linux::X11Parent::from_window(window)?;
            if let Some(xid) = parent.xid() {
                self.outbox.set_parent_xid(xid);
            }
            let view = builder.build_as_child(&parent)?;
            self.add(id, view, window)
        }
        #[cfg(windows)]
        {
            self.builds += 1;
            let build = Build {
                number: self.builds,
                location: None,
            };
            self.building.insert(id, build);
            super::building::start(id, self.builds, builder, window, cx);
            Ok(())
        }
    }

    /// Makes `view` tab `id`'s page, hidden until the window presents it.
    pub(super) fn add(
        &mut self,
        id: TabId,
        view: wry::WebView,
        window: &Window,
    ) -> crate::Result<()> {
        let page = Rc::new(Page::new(view, window)?);
        if let Some(light) = self.light {
            page.set_light(light);
        }
        self.pages.insert(id, page);
        self.hide(id);
        Ok(())
    }

    /// Ends build `number` of tab `id`, returning it if its page is still
    /// wanted: a tab closed while its page was built wants none, and one
    /// built again since wants only the later page.
    #[cfg(windows)]
    pub(super) fn finish_building(&mut self, id: TabId, number: u64) -> Option<Build> {
        if self.building.get(&id)?.number != number {
            return None;
        }
        self.building.remove(&id)
    }

    /// Serves `theme` to local pages from now on: a page picks it up when it
    /// next loads. Every page reports its light or dark at once. Cheap when
    /// the colors did not change.
    pub(crate) fn set_theme(&mut self, theme: &crate::config::Theme) {
        let key = super::kit::theme_key(theme);
        if self.theme.0 == key && !self.theme.1.is_empty() {
            return;
        }
        self.theme = (key, super::kit::theme_css(theme));
        if let Some(preview) = &self.preview {
            preview.set_theme(self.theme.1.clone());
        }
        let light = super::kit::is_light(theme);
        if self.light != Some(light) {
            self.light = Some(light);
            for page in self.pages.values() {
                page.set_light(light);
            }
        }
    }

    /// Hides tab `id`'s page. On macOS it also leaves the window's area,
    /// where a hidden view still takes drags; see [`super::parking`].
    fn hide(&mut self, id: TabId) {
        let Some(page) = self.pages.get(&id) else {
            return;
        };
        page.hide();
        // A page already hidden keeps the place it left the first time.
        #[cfg(target_os = "macos")]
        self.parked
            .entry(id)
            .or_insert_with(|| super::parking::park(&page.native()));
    }

    /// Shows tab `id`'s page, back where it was.
    fn show(&mut self, id: TabId) {
        let Some(page) = self.pages.get(&id) else {
            return;
        };
        #[cfg(target_os = "macos")]
        if let Some(place) = self.parked.remove(&id) {
            super::parking::unpark(&page.native(), place);
        }
        page.show();
    }

    /// Refuses drops on every page, as while a menu or dialog covers the
    /// window, or takes them again.
    #[cfg(target_os = "macos")]
    pub(crate) fn refuse_drops(&self, refuse: bool) {
        for page in self.pages.values() {
            page.refuse_drops(refuse);
        }
    }

    /// Shows the pages in `ids` and hides every other one; an empty list
    /// hides them all.
    pub(crate) fn present(&mut self, ids: &[TabId]) {
        let ids: Vec<TabId> = ids
            .iter()
            .copied()
            .filter(|id| self.pages.contains_key(id))
            .collect();
        if self.shown == ids {
            return;
        }
        let shown = std::mem::take(&mut self.shown);
        for id in shown.iter().filter(|id| !ids.contains(id)) {
            self.hide(*id);
        }
        for id in ids.iter().filter(|id| !shown.contains(id)) {
            self.show(*id);
        }
        self.shown = ids;
    }

    /// Makes `popup` the page of tab `id`, the tab the window opened for it.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) fn adopt(
        &mut self,
        id: TabId,
        source: Source,
        popup: super::popup::Popup,
        window: &mut Window,
    ) -> crate::Result<()> {
        #[cfg(target_os = "macos")]
        let (view, delegate, place) = {
            let mtm = objc2::MainThreadMarker::new().ok_or(crate::Error::PageStack)?;
            popup.into_parts(mtm)
        };
        #[cfg(target_os = "linux")]
        let (view, close_guard) = popup.into_parts()?;
        // It was built hidden, and appears when the window presents it.
        let page = Rc::new(Page::new(view, window)?);
        if let Some(light) = self.light {
            page.set_light(light);
        }
        self.pages.insert(id, page);
        #[cfg(target_os = "macos")]
        {
            self.delegates.insert(id, delegate);
            self.parked.insert(id, place);
        }
        #[cfg(target_os = "linux")]
        {
            self.close_guards.insert(id, close_guard);
            self.hide(id);
        }
        if let Source::Popup(key) = source {
            self.adopted.insert(key, id);
        }
        Ok(())
    }

    pub(crate) fn close(&mut self, id: TabId) {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        self.adopted.retain(|_, tab| *tab != id);
        #[cfg(target_os = "macos")]
        {
            self.delegates.remove(&id);
            self.parked.remove(&id);
        }
        #[cfg(target_os = "linux")]
        {
            self.close_guards.remove(&id);
            self.eval_ready.remove(&id);
        }
        self.building.remove(&id);
        self.host_loads.remove(&id);
        self.offline.remove(&id);
        self.shown.retain(|shown| *shown != id);
        self.drawn.borrow_mut().remove(&id);
        // Dropping the page hides it; the platform releases its view with
        // the last handle.
        self.pages.remove(&id);
    }

    /// Drops the pages of tabs the app no longer has.
    pub(crate) fn retain(&mut self, mut live: impl FnMut(TabId) -> bool) {
        let gone: Vec<_> = self.ids().filter(|id| !live(*id)).collect();
        for id in gone {
            self.close(id);
        }
    }

    /// Loads `location` in tab `id`'s page. A page still being built loads
    /// the latest such location once built.
    pub(crate) fn load(&mut self, id: TabId, location: &Location) {
        // An explicit address change needs a fresh view without the
        // attachment's fixed navigation policy and private folder.
        if self.offline.contains(&id) && matches!(location, Location::Web { .. }) {
            self.close(id);
            return;
        }
        if let Some(build) = self.building.get_mut(&id) {
            build.location = Some(location.clone());
            return;
        }
        let url = location.page_url();
        if let Some(page) = self.pages.get(&id)
            && let Some(view) = page.web()
            && let Err(error) = view.load_url(&url)
        {
            tracing::debug!(%error, "Browser navigation failed");
        }
    }

    /// Runs one of the app's own scripts in the page. Never page-supplied
    /// text: data goes in as JSON.
    pub(crate) fn script(&self, id: TabId, script: &str) {
        if let Some(page) = self.pages.get(&id)
            && let Some(view) = page.web()
            && let Err(error) = view.evaluate_script(script)
        {
            tracing::debug!(%error, "Browser script failed");
        }
    }

    pub(crate) fn back(&self, id: TabId) {
        self.script(id, "history.back()");
    }

    pub(crate) fn forward(&self, id: TabId) {
        self.script(id, "history.forward()");
    }

    pub(crate) fn reload(&self, id: TabId) {
        // Before the page asks for its document again, so an exhausted
        // budget cannot refuse it.
        if let Some(loads) = self.host_loads.get(&id) {
            loads.started();
        }
        if let Some(page) = self.pages.get(&id)
            && let Some(view) = page.web()
            && let Err(error) = view.reload()
        {
            tracing::debug!(%error, "Browser reload failed");
        }
    }

    /// Captures `rect` of the page, reporting it as `Event::Captured` with
    /// `capture` to match it to its note. Returns whether one was asked for:
    /// macOS and Linux X11/XWayland take them.
    pub(crate) fn capture(&self, id: TabId, rect: super::annotate::Rect, capture: u64) -> bool {
        #[cfg(target_os = "macos")]
        if let Some(page) = self.pages.get(&id) {
            let sender = self.outbox.sender.clone();
            // The picker measures `rect` in CSS pixels, which a zoomed page
            // draws larger in the view.
            let rect = page.drawn_zoom().view_rect(rect);
            let Some(view) = page.web() else {
                return false;
            };
            super::snapshot::capture(view, rect, true, move |captured| {
                report(&sender, Event::Captured(Source::Tab(id), capture, captured));
            });
            return true;
        }
        #[cfg(target_os = "linux")]
        if super::linux::embedded()
            && let Some(page) = self.pages.get(&id)
        {
            let sender = self.outbox.sender.clone();
            // The picker measures `rect` in CSS pixels, which a zoomed page
            // draws larger in the view.
            let rect = page.drawn_zoom().view_rect(rect);
            let Some(view) = page.web() else {
                return false;
            };
            super::snapshot::capture(
                view,
                Some(rect),
                page.snapshot_cancellable(),
                move |captured| {
                    report(&sender, Event::Captured(Source::Tab(id), capture, captured));
                },
            );
            return true;
        }
        let _ = (id, rect, capture);
        false
    }

    /// The tab whose shown page holds the window's keyboard, if one does.
    pub(crate) fn keyboard_page(&self) -> Option<TabId> {
        self.shown
            .iter()
            .copied()
            .find(|id| self.pages.get(id).is_some_and(|page| page.holds_keyboard()))
    }

    /// Draws each page of `ids` at the zoom `zoom` gives its tab.
    pub(crate) fn follow_zoom(&self, ids: &[TabId], zoom: impl Fn(TabId) -> Option<Zoom>) {
        for id in ids {
            if let (Some(page), Some(zoom)) = (self.pages.get(id), zoom(*id)) {
                page.zoom(zoom);
            }
        }
    }

    /// Hands the keyboard back from the page to the window.
    pub(crate) fn blur(&self, id: TabId) {
        if let Some(page) = self.pages.get(&id) {
            page.blur();
        }
    }

    /// Moves keyboard input into the shown page.
    pub(crate) fn focus(&self, id: TabId) {
        if let Some(page) = self.pages.get(&id) {
            page.focus();
        }
    }

    /// The next thing the pages reported. One at a time, as the window
    /// adopts a popup between its report and the popup's own.
    pub(crate) fn next_event(&self) -> Option<Event> {
        while let Ok(event) = self.events.try_recv() {
            let resolved = event.resolve(|source| match source {
                Source::Tab(id) => Some(id),
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                Source::Popup(key) => self.adopted.get(&key).copied(),
            });
            if resolved.is_some() {
                return resolved;
            }
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        return self.next_close();
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        None
    }

    /// A popup that closed itself, once the queue is empty: its `Opened`
    /// report, queued before the popup ran any script, has been applied by
    /// then, so a popup no tab adopted is forgotten.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn next_close(&self) -> Option<Event> {
        let mut closed = self
            .outbox
            .closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        while let Some(key) = closed.iter().next().copied() {
            closed.remove(&key);
            if let Some(tab) = self.adopted.get(&key) {
                return Some(Event::Closed(*tab));
            }
        }
        None
    }

    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub(super) fn register_test_popup(&mut self, key: u64, tab: TabId) {
        self.adopted.insert(key, tab);
    }

    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub(super) fn report_test_popup_close(&self, key: u64) {
        self.outbox
            .closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key);
    }

    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub(super) fn report_test_new_window(&self, opener: TabId, url: &str) {
        report(
            &self.outbox.sender,
            Event::NewWindow(Source::Tab(opener), url.to_owned()),
        );
    }
}

#[cfg(target_os = "linux")]
impl Drop for Pages {
    fn drop(&mut self) {
        // Prevent any lingering GTK callback from creating a child popup
        // against a destroyed GPUI X11 window, and disarm close signals before
        // pages drop.
        self.outbox.clear_parent_xid();
        self.close_guards.clear();
        self.adopted.clear();
    }
}

#[cfg(test)]
mod tests;
