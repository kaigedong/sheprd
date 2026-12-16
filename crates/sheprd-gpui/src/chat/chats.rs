//! The chats a window attaches to: one per chat pane of its daemon, each
//! with its connection, retries, and the view state drawn from it.

mod cache_sync;
mod connect;
mod diagnostics;
#[cfg(feature = "diagram")]
mod diagrams;
mod history;
mod input;
mod launcher;
mod media;
mod menu;
mod origin_pull;
mod remeasure;
mod retry;
mod room;
mod schedule;
mod view_sync;

pub(crate) use connect::connect;
pub(in crate::chat) use history::HISTORY_PAGE_LIMIT;
pub(crate) use input::{ChatInput, SendButton};
pub(crate) use launcher::{LauncherDeck, Toward};
pub(crate) use menu::Menu;
pub(crate) use room::{RowPreview, Seen};
#[cfg(test)]
pub(in crate::chat) use schedule::{MAX_REMOTE_BG_CONNECTING, REMOTE_BG_PACE};

use super::{
    Error, MAX_FAILURES, Result, Target, link::Link, prepared::Prepared, session::Session,
};
use crate::i18n::Localize;
use crate::multiline_input::MultilineInput;
use crate::search_input::SearchInput;
use gpui::{App, Entity, FocusHandle, ListAlignment, ListState, Window, px};
use sheprd_chat_protocol::{ClientMessage, Command, Cursor, EntryId};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

/// Messages applied per pane per poll, so a burst cannot stall a frame.
const POLL_BUDGET: usize = 512;
/// How far past the viewport the entry list lays rows out.
const OVERDRAW: f32 = 400.;
/// Local `herdr-acp` chats normally deliver their first snapshot in a few
/// milliseconds; hold off showing the loading overlay briefly so instant local
/// attaches never flash.
pub(crate) const LOCAL_LOADING_GRACE: Duration = Duration::from_millis(100);

/// Starts a connection to `target`'s program; tests connect elsewhere.
pub(crate) type Connect<'a> =
    dyn FnMut(&Target, Option<Cursor>, Vec<ClientMessage>) -> Result<Link> + 'a;

pub(crate) struct ChatPane {
    /// Whether each prompt shows what was sent to the agent ahead of it.
    pub(crate) as_sent: bool,
    /// The sign-in method started from this window, until its page opens.
    pub(crate) sign_in: super::window::sign_in::Here,
    /// Files the next prompt carries, in the order they were added.
    pub(crate) attachments: Vec<std::path::PathBuf>,
    /// One-time disk cache lookup state before the initial dial.
    cache_lookup: cache_sync::CacheLookup,
    /// When the live transcript last became dirty relative to the disk cache.
    cache_dirty_since: Option<Instant>,
    /// Last `session.changes()` persisted to the disk transcript cache.
    cache_saved_change: (u64, u64),
    /// What this chat's buttons chose for its code blocks and HTML fences.
    pub(crate) code: super::code_choices::CodeChoices,
    /// Which slash-command completion is selected.
    pub(crate) completion: usize,
    pub(in crate::chat) palette: crate::chat::shortcuts::Palette,
    /// The agent message whose `::next` suggestions the person put away.
    pub(crate) next_dismissed: Option<EntryId>,
    pub(crate) hidden_hints: Vec<String>,
    pub(crate) composer: Option<Entity<MultilineInput>>,
    /// The composer grown into a long-form Markdown editor.
    pub(crate) long_form: super::long_form::LongForm,
    /// When the current connection was started, and the snapshots applied
    /// by then, until it is live: what the log times attaching by.
    dialed: Option<(Instant, u64)>,
    /// Closes the open menu once the person types in the composer, as a
    /// click outside it would.
    pub(super) composer_typed: Option<gpui::Subscription>,
    /// The version of the kept draft this composer restored or last wrote,
    /// the only one it may clear (`super::drafts`).
    pub(crate) draft_seen: super::drafts::Seen,
    /// The composer's share of the draft the chat's program keeps.
    pub(crate) shared_draft: super::drafts::shared::SharedDraft,
    /// The message effects met and playing.
    pub(crate) effects: super::effects::Effects,
    /// The last command this window could not send.
    pub(crate) error: Option<String>,
    /// Thoughts shown in full.
    pub(crate) expanded: HashSet<EntryId>,
    failures: u32,
    /// Prompts sent from this window, for Up and Down to recall.
    pub(crate) history: sheprd_chat_protocol::assist::History,
    /// Bumped for each connection, so nothing of an earlier one is applied.
    generation: u64,
    /// How the list follows a streaming reply.
    pub(crate) glide: super::glide::Glide,
    link: Option<(u64, Link)>,
    /// When the cold attach began, for the local loading grace threshold.
    loading_since: Option<Instant>,
    /// Last value of [`Self::loading_at`] observed during poll, so crossing
    /// the local grace threshold triggers a redraw.
    loading_shown: bool,
    pub(crate) list: ListState,
    list_history: super::session::HistoryState,
    list_keys: Vec<(EntryId, u64)>,
    /// The scrollbar's hold and the column its track runs down.
    pub(crate) thumb: super::view::scrollbar::Hold,
    list_snapshots: u64,
    pub(crate) menu: Option<Menu>,
    /// The search field over a long menu while one is open, with the
    /// subscription that redraws the menu as it changes.
    pub(crate) menu_search: Option<(Entity<SearchInput>, gpui::Subscription)>,
    /// The agent whose remembered mode this chat was last settled for.
    pub(crate) mode_settled: Option<String>,
    /// The web pages live in the chat's messages, oldest first.
    pub(crate) pages: Vec<super::page::ChatPage>,
    /// The agent picked while a turn ran, with that turn's start and the
    /// command scheduling it, which the chat switches to once the turn ends.
    pub(crate) pending_agent: Option<(
        sheprd_chat_protocol::Agent,
        u64,
        sheprd_chat_protocol::CommandId,
    )>,
    /// Trying again cannot help: the program speaks another version.
    permanent: bool,
    pub(crate) prepared: Prepared,
    #[cfg(feature = "integration-test")]
    preview: bool,
    /// Whether the rail shows beside the entries.
    pub(crate) rail: bool,
    /// Which of the rail's sections show.
    pub(crate) rail_folds: super::rail_folds::RailFolds,
    pub(crate) rail_state: super::rail_state::RailPanelState,
    /// Only a global launcher can choose a destination. Pane chats are already there.
    pub(super) place: Option<super::home::Place>,
    pub(super) home_sent: Option<Instant>,
    /// The `/resume` picker's project folders, found when it opens.
    pub(crate) resume: super::resume::Picker,
    /// A read-only overlay owns the keyboard without installing an input handler.
    pub(crate) read_only_focus: Option<FocusHandle>,
    retry_at: Option<Instant>,
    /// Whether the table of running sub-agents and shells is open.
    pub(crate) running: crate::motion::Toggle,
    /// The prompt the view is paging back to ([`Self::seek`]).
    seek: Option<EntryId>,
    pub(crate) selection: super::selection::Selection,
    /// What the composer's round button does; the poll keeps it current as
    /// the composer changes, since typing does not redraw the window.
    pub(crate) send: SendButton,
    pub(crate) session: Session,
    /// Whether the transcript changed while the chat was off screen, so its
    /// list and prepared text catch up once it shows.
    view_stale: bool,
    /// How much of the composer palette shows, as it opens and
    /// closes with [`Menu::Shortcuts`].
    pub(crate) shortcuts: crate::motion::Toggle,
    /// How much of the saved drafts popover shows, as it opens and closes with
    /// [`Menu::Drafts`].
    pub(crate) drafts_menu: crate::motion::Toggle,
    /// Shortcut IDs staged while the palette stays open, recorded
    /// once it closes so MostUsed ordering does not jump rows mid-selection.
    pub(crate) pending_shortcut_uses: Vec<String>,
    /// Whether the steps running now show in full under the working row.
    pub(crate) steps: crate::motion::Toggle,
    /// Multiplexed stream scheduling priority for this chat.
    stream_priority: sheprd_chat_protocol::mux::Priority,
    /// Showing a rested or disk-cached transcript while reconnecting live.
    syncing: bool,
    pub(super) tool_pane: super::tool_pane::ToolPane,
    pub(crate) target: Target,
    /// Expose more of an existing agent's original editor and dialogs inline.
    pub(crate) terminal_size: super::terminal::InputSize,
    pub(crate) text_drag: super::reader::Drag,
    pub(crate) text_focus: Option<FocusHandle>,
    pub(crate) text_geometry: super::view::selection::Geometry,
    /// Files being copied to the chat's SSH host to attach there.
    pub(crate) uploading: usize,
    /// The dropped files among them, with how far each has come.
    pub(crate) uploads: Vec<crate::upload_chips::Upload>,
    /// The picture shown large over the chat, while one is.
    pub(crate) viewer: Option<super::view::viewer::Viewer>,
    /// Voice mode over the chat, while it is open (`super::talk`).
    pub(crate) voice: Option<Box<super::talk::Talk>>,
    /// Interactive message state, scoped to this pane and transcript revision.
    pub(crate) widgets: super::widgets::State,
}

impl ChatPane {
    /// Whether files wait here for an unsent prompt, attached or still
    /// being copied: letting the pane go would lose them.
    pub(crate) fn holds_unsent_files(&self) -> bool {
        !self.attachments.is_empty() || self.uploading > 0 || !self.uploads.is_empty()
    }

    /// Whether a callback made for `target` at `cursor` still applies: the
    /// same binding and the same transcript epoch, not a replacement session.
    pub(crate) fn is_current(&self, target: &Target, cursor: Option<Cursor>) -> bool {
        self.target == *target
            && self.session.since().map(|cursor| cursor.epoch) == cursor.map(|cursor| cursor.epoch)
    }

    /// The handle that takes the chat's typing, voice mode's while it is
    /// open; its original terminal takes it instead for an observed agent.
    pub(crate) fn input_focus(&self, cx: &App) -> Option<FocusHandle> {
        if let Some(focus) = self.voice.as_ref().and_then(|talk| talk.open_focus()) {
            return Some(focus.clone());
        }
        match self.input() {
            ChatInput::Composer => self
                .composer
                .as_ref()
                .map(|input| input.read(cx).focus.clone()),
            ChatInput::ReadOnly => self.read_only_focus.clone(),
            ChatInput::Terminal => None,
        }
    }

    /// Every handle through which the chat holds the keyboard: its composer,
    /// its inert mirror focus, its selectable text, and a picture shown large.
    pub(crate) fn focus_handles<'a>(
        &'a self,
        cx: &'a App,
    ) -> impl Iterator<Item = FocusHandle> + 'a {
        self.composer
            .iter()
            .map(|input| input.read(cx).focus.clone())
            .chain(self.read_only_focus.iter().cloned())
            .chain(self.text_focus.iter().cloned())
            .chain(self.long_form.preview_focus.iter().cloned())
            .chain(self.viewer.iter().map(|viewer| viewer.focus().clone()))
            .chain(self.voice.iter().map(|talk| talk.focus().clone()))
    }

    /// The reader or a keyboard control in one of its rows.
    pub(super) fn reader_focus(&self, window: &Window, cx: &App) -> Option<FocusHandle> {
        let focused = window.focused(cx)?;
        self.text_focus
            .as_ref()?
            .contains(&focused, window)
            .then_some(focused)
    }

    pub(super) fn focused_handle(&self, window: &Window, cx: &App) -> Option<FocusHandle> {
        self.reader_focus(window, cx).or_else(|| {
            self.focus_handles(cx)
                .find(|focus| focus.is_focused(window))
        })
    }

    /// Whether the user is reading, with the keyboard on the chat's text.
    pub(crate) fn reading(&self, window: &Window) -> bool {
        self.text_focus
            .as_ref()
            .is_some_and(|focus| focus.is_focused(window))
    }

    fn new(target: Target) -> Self {
        // `glide` follows the end rather than the list's own tail mode,
        // which jumps there with each chunk.
        let list = ListState::new(0, ListAlignment::Top, px(OVERDRAW));
        let glide = super::glide::Glide::new(&list);
        let mut prepared = Prepared::default();
        prepared.set_remote_links(!target.is_local());
        // Until the window's poll applies `[chat]`, as the default config would.
        prepared.set_long_message(crate::config::chat::ChatConfig::default().long_message());
        Self {
            as_sent: false,
            sign_in: Default::default(),
            attachments: Vec::new(),
            cache_lookup: cache_sync::CacheLookup::None,
            cache_dirty_since: None,
            cache_saved_change: (0, 0),
            code: Default::default(),
            completion: 0,
            palette: Default::default(),
            next_dismissed: None,
            hidden_hints: Vec::new(),
            composer: None,
            long_form: Default::default(),
            composer_typed: None,
            dialed: None,
            draft_seen: None,
            shared_draft: Default::default(),
            effects: Default::default(),
            error: None,
            expanded: HashSet::new(),
            failures: 0,
            thumb: Default::default(),
            generation: 0,
            glide,
            history: Default::default(),
            link: None,
            loading_since: None,
            loading_shown: false,
            list,
            list_history: Default::default(),
            list_keys: Vec::new(),
            list_snapshots: 0,
            menu: None,
            menu_search: None,
            mode_settled: None,
            pages: Vec::new(),
            pending_agent: None,
            permanent: false,
            prepared,
            #[cfg(feature = "integration-test")]
            preview: false,
            rail: true,
            place: None,
            home_sent: None,
            resume: Default::default(),
            rail_folds: Default::default(),
            rail_state: Default::default(),
            read_only_focus: None,
            retry_at: None,
            running: Default::default(),
            seek: None,
            selection: Default::default(),
            send: SendButton::Off,
            session: Session::default(),
            view_stale: false,
            shortcuts: Default::default(),
            drafts_menu: Default::default(),
            pending_shortcut_uses: Vec::new(),
            steps: Default::default(),
            stream_priority: sheprd_chat_protocol::mux::Priority::Background,
            syncing: false,
            tool_pane: Default::default(),
            target,
            terminal_size: Default::default(),
            text_drag: Default::default(),
            text_focus: None,
            text_geometry: Default::default(),
            uploading: 0,
            uploads: Vec::new(),
            viewer: None,
            voice: None,
            widgets: Default::default(),
        }
    }

    /// Whether the view can stand in for the pane's terminal: it has a
    /// transcript, and its program is reachable or only briefly away.
    pub(crate) fn available(&self) -> bool {
        self.session.synced() && !self.permanent && self.failures < MAX_FAILURES
    }

    /// Whether this chat's first transcript is still on its way.
    /// Visual only: input stays with the original pane until `available`.
    /// Local `herdr-acp` chats wait out [`LOCAL_LOADING_GRACE`] so instant
    /// local attaches never flash; remote chats and observed agents show
    /// immediately.
    pub(crate) fn loading_at(&self, now: Instant) -> bool {
        if self.session.synced() || self.permanent || self.failures > 0 {
            return false;
        }
        // The helper lookup leaves no link yet, but no failed attempt either.
        let connected = self.link.is_some()
            || self.cache_pending()
            || (self.generation > 0 && self.retry_at.is_none());
        #[cfg(feature = "integration-test")]
        let connected = connected || self.preview;
        if !connected {
            return false;
        }
        if self.target.existing.is_some() || !self.target.is_local() {
            return true;
        }
        self.loading_since
            .is_some_and(|since| now.saturating_duration_since(since) >= LOCAL_LOADING_GRACE)
    }

    pub(crate) fn loading(&self) -> bool {
        self.loading_at(Instant::now())
    }

    /// Whether this chat is rendering a rested or disk-cached transcript while
    /// its live link finishes reconnecting cleanly (no connection error yet).
    pub(crate) fn syncing(&self) -> bool {
        self.available() && !self.attached() && self.syncing && self.failures == 0
    }

    pub(crate) fn attached(&self) -> bool {
        #[cfg(feature = "integration-test")]
        if self.preview {
            return self.session.live();
        }
        self.link.is_some() && self.session.live()
    }

    #[cfg(test)]
    pub(crate) fn has_link(&self) -> bool {
        self.link.is_some()
    }

    #[cfg(test)]
    pub(crate) fn stream_priority(&self) -> sheprd_chat_protocol::mux::Priority {
        self.link
            .as_ref()
            .map_or(self.stream_priority, |(_, link)| link.priority())
    }

    /// Updates this pane's multiplexed stream priority, forwarding immediately
    /// to any open link.
    pub(crate) fn set_stream_priority(&mut self, priority: sheprd_chat_protocol::mux::Priority) {
        if self.stream_priority == priority {
            return;
        }
        self.stream_priority = priority;
        if let Some((_, link)) = &self.link {
            link.set_priority(priority);
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// Queues `command` for the program and returns its correlation id. It
    /// waits for its acknowledgement either way, so a command sent while
    /// reconnecting goes out with the next connection.
    pub(crate) fn send(&mut self, command: Command) -> Result<sheprd_chat_protocol::CommandId> {
        let message = self.session.submit(command)?;
        let ClientMessage::Command { id, .. } = &message else {
            return Err(Error::NotAttached);
        };
        let id = *id;
        let Some((_, link)) = &self.link else {
            return Ok(id);
        };
        match link.send(message) {
            Err(Error::NotAttached) | Ok(()) => Ok(id),
            Err(error) => Err(error),
        }
    }

    pub(super) fn start(
        &mut self,
        now: Instant,
        order: usize,
        total: usize,
        connect: &mut Connect<'_>,
    ) {
        self.retry_at = None;
        self.generation += 1;
        self.session.begin();
        if !self.session.synced() {
            self.loading_since.get_or_insert(now);
        }
        let resend = self.session.resend();
        let since = self.session.since();
        self.dialed = Some((Instant::now(), self.session.snapshots()));
        diagnostics::connecting(self, since.is_some(), order, total);
        match connect(&self.target, since, resend) {
            Ok(link) => {
                link.set_priority(self.stream_priority);
                self.link = Some((self.generation, link));
            }
            // The lookup has not returned yet: try again next poll. This is
            // not a failure of the observer or its transport.
            Err(Error::Start(super::StartError::ProgramUnknown)) => {}
            Err(error) => self.fail(&error, now),
        }
        self.loading_shown = self.loading_at(now);
    }

    fn fail(&mut self, error: &Error, now: Instant) {
        let before_live_ms = self.dialed.take().map(|(at, _)| super::millis_since(at));
        diagnostics::ended(self, error, before_live_ms);
        self.link = None;
        self.syncing = false;
        self.loading_since = None;
        self.loading_shown = false;
        self.session.lost(error);
        self.menu = None;
        self.menu_search = None;
        self.shortcuts.set(false, crate::motion::now(), false);
        self.drafts_menu.set(false, crate::motion::now(), false);
        if error.permanent()
            || (self.target.existing.is_some()
                && matches!(error, Error::Bye(sheprd_chat_protocol::ByeReason::Exiting)))
        {
            self.permanent = true;
            return;
        }
        // A stream that stopped fitting is fetched again at once, as a
        // snapshot; anything else backs off.
        let delay = if error.desynced() {
            Duration::ZERO
        } else {
            self.failures = self.failures.saturating_add(1);
            retry::delay(&self.target.route, self.failures)
        };
        self.retry_at = Some(now + delay);
    }

    /// Applies what the link read, returning whether anything shown changed.
    /// Off screen (`shown` false) only the transcript follows: the list and
    /// prepared text, the costly part, catch up at once when it shows.
    fn poll(&mut self, now: Instant, shown: bool) -> bool {
        self.set_stream_priority(if shown {
            sheprd_chat_protocol::mux::Priority::High
        } else {
            sheprd_chat_protocol::mux::Priority::Background
        });
        self.check_seek();
        let caught_up = shown && std::mem::take(&mut self.view_stale);
        if caught_up {
            self.sync_view();
            // What arrived meanwhile shows at once, not scrolled through.
            if !self.glide.stopped() {
                self.glide.reset(&self.list);
            }
        }
        let Some((generation, link)) = &self.link else {
            let now_loading = self.loading_at(now);
            let loading_changed = self.loading_shown != now_loading;
            self.loading_shown = now_loading;
            return caught_up || loading_changed;
        };
        if *generation != self.generation {
            self.link = None;
            return caught_up;
        }
        let polled = link.poll(POLL_BUDGET);
        let mut changed = false;
        let mut end = None;
        // Text streamed into a hidden list changes no visible pixels. Keep
        // its reducer current and defer drawing until sync_view catches up.
        let mut hidden_text_only = !shown;
        for message in polled.messages {
            hidden_text_only &= matches!(
                &message,
                sheprd_chat_protocol::ServerMessage::Change {
                    change: sheprd_chat_protocol::Change::Append { .. },
                    ..
                }
            );
            match self.session.receive(message) {
                Ok(shown) => changed |= shown,
                Err(error) => {
                    end = Some(error);
                    break;
                }
            }
        }
        if self.session.live() {
            self.failures = 0;
            self.syncing = false;
            self.loading_since = None;
            if let Some((at, snapshots)) = self.dialed.take() {
                diagnostics::live(
                    self,
                    super::millis_since(at),
                    self.session.snapshots() > snapshots,
                    shown,
                );
            }
        }
        if let Some(error) = end.or(polled.end) {
            self.fail(&error, now);
            hidden_text_only = false;
            changed = true;
        }
        if changed && !shown {
            self.view_stale = true;
        } else if changed {
            self.sync_view();
        }
        if changed {
            let transcript = self.session.transcript();
            self.rail_state
                .retain_panels(&transcript.rail_panels, &transcript.worktree_rail_panels);
        }
        changed &= !hidden_text_only;
        changed |= self.apply_received_media();
        self.flush_media_requests();
        if shown {
            self.load_outline();
            if changed || caught_up {
                self.continue_seek();
            }
            if self.should_auto_load_history() {
                changed |= self.load_earlier_history(HISTORY_PAGE_LIMIT);
            }
        }
        let now_loading = self.loading_at(now);
        let loading_changed = self.loading_shown != now_loading;
        self.loading_shown = now_loading;
        changed || caught_up || loading_changed
    }

    /// What takes the user's typing for this chat.
    pub(crate) fn input(&self) -> ChatInput {
        if self.target.existing.is_some() {
            ChatInput::Terminal
        } else if self.session.transcript().read_only {
            ChatInput::ReadOnly
        } else {
            ChatInput::Composer
        }
    }
}

/// Which endpoint route owns `Surface::Herdr` lookups in [`Chats`].
#[derive(Default)]
enum SelectedRoute {
    /// No window route filter set (unit tests exercising `Chats` directly).
    #[default]
    Any,
    /// Only the selected endpoint's route is foreground; other hosts'
    /// `Surface::Herdr` chats sync in the background without colliding on
    /// `pane_id`.
    Only(Option<super::Route>),
}

/// Every chat pane of the window's daemon, in its snapshot's order.
#[derive(Default)]
pub(crate) struct Chats {
    pub(super) home: super::home::Cache,
    pub(crate) audio: Option<crate::chat::audio::Playback>,
    pub(crate) opening_file: Option<crate::window::FileLink>,
    /// Visual workers running, including those of panes since hidden or gone.
    pub(crate) active_visual_jobs: usize,
    /// The agents installed on each host new chats may start on.
    pub(crate) agents: super::harnesses::Harnesses,
    /// Stream epochs already offered the opt-in policy. Kept across detach
    /// and reconnect so a later manual toggle wins for that session.
    auto_accepted: HashSet<uuid::Uuid>,
    /// Stream epochs already asked to list their checkout's pull request.
    origin_pulls: HashSet<uuid::Uuid>,
    /// New terminal agents `[chat] auto_convert` moves into chats.
    pub(crate) auto_convert: super::auto_convert::Tracker,
    /// The brief of the chat being started by the call in progress; set
    /// only around one start, which hands it to the program it launches.
    pub(crate) brief: Option<super::brief::Brief>,
    /// Whether the app's local disk transcript cache is active.
    cache_enabled: bool,
    /// New chats start with their right-hand pane closed (`[chat]
    /// rail_starts_open = false`).
    rail_starts_closed: bool,
    /// Snapshots queued for the disk cache when panes are rested.
    pending_cache_writes: Vec<(Target, super::cache::CachedTranscript)>,
    /// Per-route pacing for background remote dials.
    remote_dial: schedule::RemoteDialGate,
    /// The terminal agent moving into a chat, one at a time.
    pub(crate) converting: Option<super::convert::Job>,
    /// The session the chat being started by the call in progress
    /// continues; set only around one start, as `brief` is.
    pub(crate) resume: Option<super::resume::Resume>,
    /// Extra CLI flags (such as `--mcp-server` or `--load`) for the single
    /// local chat start in progress; cleared immediately after launch.
    pub(crate) extra_args: Vec<String>,
    /// Optional working directory override for starting a new chat from the
    /// Antigravity workspace sidebar.
    pub(crate) start_cwd: Option<std::path::PathBuf>,
    /// The herdr-core agent moving into a chat, one at a time with the above.
    pub(crate) converting_core: Option<super::convert::CoreJob>,
    /// Last attachment decision logged for the daemon's focused pane.
    diagnostic: Option<diagnostics::Decision>,
    /// Exact CLI sessions already running in this connected daemon's panes.
    pub(crate) existing: super::existing::Existing,
    /// The agent a chat was last started with, which the strips' one-button
    /// launcher offers first.
    pub(crate) last_started: Option<sheprd_chat_protocol::Agent>,
    /// The strip whose launcher shows its hidden agents under the pointer.
    pub(crate) launcher_open: Option<crate::browser::GroupId>,
    /// The strip whose "+" deals its agents out, and how far it has.
    pub(crate) launcher_deck: Option<LauncherDeck>,
    /// The layout the lists' rows were last measured in.
    measured: crate::config::ChatLayoutMode,
    /// The `[chat]` code defaults that change a row's height, as the lists'
    /// rows were last measured with: wrapping, line numbers, HTML fences.
    measured_code: (
        bool,
        bool,
        crate::config::HtmlRender,
        crate::config::ComponentLook,
    ),
    /// The locale the panes' prepared text was last drawn in.
    measured_locale: Option<sheprd_i18n::Locale>,
    measured_width: (u16, bool),
    /// Chat pages opened so far, which numbers the next one.
    pub(crate) opened_pages: u64,
    /// Pages of panes no longer attached, for the window to close.
    closed_pages: Vec<crate::browser::TabId>,
    /// Shortcut uses deferred by popovers on panes that were detached or rested,
    /// ready for the window to record in `text_shortcuts::Store`.
    flushed_shortcut_uses: Vec<String>,
    /// The chat pages the window presented this frame, for the check that
    /// asks for a frame when they moved.
    pub(crate) presented: std::rc::Rc<std::cell::RefCell<Vec<crate::browser::TabId>>>,
    panes: Vec<ChatPane>,
    /// Chats let go only for room, kept to show again at once.
    resting: room::Resting,
    /// The panes on screen, most recently seen first, which the bound
    /// keeps attached ahead of the others.
    pub(crate) seen: Seen,
    /// The selected endpoint's route, isolating foreground `Surface::Herdr`
    /// lookups from background SSH host chats that share the same `pane_id`.
    selected_route: SelectedRoute,
    /// The `herdr-acp` new chats run.
    pub(crate) program: super::Program,
    /// Whether that program lets a new chat switch agents.
    pub(crate) program_choice: super::start::AgentChoice,
    /// Whether that program takes a brief (`--brief-file`).
    pub(crate) program_briefs: bool,
    /// Whether that program looks for a search (`--find-file`).
    pub(crate) program_finds: bool,
    /// Exact pane/process/host targets the user turned back to their terminal.
    /// Two panes may legitimately observe the same session endpoint.
    raw: HashSet<Target>,
    /// Files attached to the unsent prompt of a chat the bound let go,
    /// given back when it attaches again.
    parked: HashMap<Target, Vec<std::path::PathBuf>>,
    /// Textures of panes no longer attached, for the window to drop.
    released: room::Released,
    /// Chats being continued in the panes Herdr restored.
    pub(super) restore: super::restore::Restore,
    pub(super) age_clock: super::text::AgeClock,
    /// The second a running turn's timer last redrew at.
    pub(crate) ticked: u64,
    /// What the sidebar and tabs last showed of the chats
    /// (`SheprdWindow::chat_marks_stamp`), times included, which move on
    /// with no change from any chat.
    pub(crate) marks: u64,
    /// A new chat whose tab is being made.
    pub(crate) starting: Option<super::start::Starting>,
    /// The visible pane offered a worker next, so busy splits take turns.
    pub(crate) visual_cursor: usize,
}

impl Chats {
    /// A native fixture with the normal reducer, prepared bodies, and list;
    /// no connection, daemon, agent process, or personal settings.
    #[cfg(feature = "integration-test")]
    pub(super) fn preview(
        &mut self,
        target: Target,
        transcript: sheprd_chat_protocol::Transcript,
    ) -> Result<()> {
        let mut pane = ChatPane::new(target);
        pane.preview = true;
        pane.set_stream_priority(sheprd_chat_protocol::mux::Priority::High);
        pane.session.begin();
        pane.session
            .receive(sheprd_chat_protocol::ServerMessage::Welcome {
                agent: transcript.agent.clone(),
                pane: Some(pane.target.pane_id.clone()),
                version: sheprd_chat_protocol::VERSION,
            })?;
        pane.session
            .receive(sheprd_chat_protocol::ServerMessage::Snapshot {
                cursor: Cursor::new_epoch(),
                transcript: Box::new(transcript),
            })?;
        pane.sync_view();
        pane.list.set_follow_mode(gpui::FollowMode::Normal);
        pane.list.scroll_to(gpui::ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
        pane.rail = false;
        self.panes = vec![pane];
        Ok(())
    }

    /// Attaches to `targets` and detaches from every other pane, then
    /// starts the connections that are due.
    #[cfg(test)]
    pub(crate) fn reconcile(
        &mut self,
        targets: Vec<Target>,
        now: Instant,
        connect: &mut Connect<'_>,
    ) -> bool {
        let known = targets.clone();
        self.reconcile_within(targets, &known, now, connect)
    }

    /// [`Self::reconcile`] for `targets` chosen among `known`, the chats
    /// still running. One let go only for room keeps what the user chose
    /// for it, its terminal and its unsent files, until it attaches again.
    #[cfg(test)]
    pub(crate) fn reconcile_within(
        &mut self,
        targets: Vec<Target>,
        known: &[Target],
        now: Instant,
        connect: &mut Connect<'_>,
    ) -> bool {
        self.reconcile_prioritized(targets, known, now, |_| true, connect)
    }

    /// [`Self::reconcile_within`], prioritizing panes for which `shown` returns
    /// true both for multiplexed stream priority and remote dial scheduling.
    pub(crate) fn reconcile_prioritized(
        &mut self,
        targets: Vec<Target>,
        known: &[Target],
        now: Instant,
        shown: impl Fn(&Target) -> bool,
        connect: &mut Connect<'_>,
    ) -> bool {
        let mut changed = self.detach_unmatched(&targets, known, now);
        let mut panes = Vec::with_capacity(targets.len());
        for target in targets {
            let index = self.panes.iter().position(|pane| pane.target == target);
            panes.push(match index {
                Some(index) => self.panes.swap_remove(index),
                None => {
                    changed = true;
                    self.revive(target, now)
                }
            });
        }
        self.panes = panes;
        self.resting.retain(known);
        self.raw.retain(|target| known.contains(target));
        self.parked.retain(|target, _| known.contains(target));
        for pane in &mut self.panes {
            let priority = if shown(&pane.target) {
                sheprd_chat_protocol::mux::Priority::High
            } else {
                sheprd_chat_protocol::mux::Priority::Background
            };
            pane.set_stream_priority(priority);
        }
        let active_panes = &self.panes;
        self.remote_dial
            .retain(|route| active_panes.iter().any(|pane| pane.target.route == *route));
        changed |= self.dial_due(now, shown, connect);
        changed
    }

    /// Applies what every link read; whether anything shown changed.
    /// `shown` says which panes are on screen.
    #[cfg(test)]
    pub(crate) fn poll(&mut self, now: Instant, shown: impl Fn(&str) -> bool) -> bool {
        self.poll_targets(now, |target| shown(&target.pane_id))
    }

    /// Applies what every link read and keeps each pane's multiplexed stream
    /// priority aligned with whether it is shown on screen.
    pub(crate) fn poll_targets(&mut self, now: Instant, shown: impl Fn(&Target) -> bool) -> bool {
        self.panes.iter_mut().fold(false, |changed, pane| {
            let on_screen = shown(&pane.target);
            pane.poll(now, on_screen) | changed
        })
    }

    /// Applies the opt-in policy once the first live transcript arrives.
    /// The wire epoch identifies a session even before ACP supplies its ID,
    /// and changes on reload, but not on reconnect or ordinary updates.
    pub(crate) fn auto_accept(&mut self, enabled: bool) -> bool {
        if !enabled {
            return false;
        }
        let mut changed = false;
        for pane in &mut self.panes {
            if !pane.attached() || pane.session.transcript().read_only {
                continue;
            }
            let Some(cursor) = pane.session.since() else {
                continue;
            };
            if !self.auto_accepted.insert(cursor.epoch)
                || pane.session.transcript().auto_accept
                || self.home.carrying(&pane.target.endpoint)
            {
                continue;
            }
            pane.error = pane
                .send(Command::SetAutoAccept { on: true })
                .err()
                .map(|error| error.localize());
            changed = true;
        }
        changed
    }

    /// Chat pages whose panes went away.
    pub(crate) fn take_closed_pages(&mut self) -> Vec<crate::browser::TabId> {
        std::mem::take(&mut self.closed_pages)
    }

    /// Shortcut uses deferred by popovers that closed via detach, rest, or
    /// connection loss, ready for the window to record in `text_shortcuts::Store`.
    pub(crate) fn take_flushed_shortcut_uses(&mut self) -> Vec<String> {
        let mut used = std::mem::take(&mut self.flushed_shortcut_uses);
        for pane in &mut self.panes {
            if pane.menu != Some(Menu::Shortcuts) && !pane.pending_shortcut_uses.is_empty() {
                used.append(&mut pane.pending_shortcut_uses);
            }
        }
        used
    }

    pub(crate) fn take_released(&mut self) -> room::Released {
        std::mem::take(&mut self.released)
    }

    /// Sets the selected endpoint's route so `Surface::Herdr` lookups,
    /// rendering, and focus never match a background host's chat that shares
    /// the same `pane_id`.
    pub(crate) fn set_selected_route(&mut self, route: Option<super::Route>) {
        self.selected_route = SelectedRoute::Only(route);
    }

    pub(in crate::chat) fn is_foreground_target(&self, target: &Target) -> bool {
        target.surface != super::Surface::Herdr
            || match &self.selected_route {
                SelectedRoute::Any => true,
                SelectedRoute::Only(selected) => selected.as_ref() == Some(&target.route),
            }
    }

    fn is_foreground(&self, pane: &ChatPane) -> bool {
        self.is_foreground_target(&pane.target)
    }

    pub(in crate::chat) fn all_panes(&self) -> impl Iterator<Item = &ChatPane> {
        self.panes.iter()
    }

    pub(in crate::chat) fn all_panes_mut(&mut self) -> impl Iterator<Item = &mut ChatPane> {
        self.panes.iter_mut()
    }

    pub(crate) fn panes(&self) -> impl Iterator<Item = &ChatPane> {
        self.panes.iter().filter(|pane| self.is_foreground(pane))
    }

    pub(crate) fn panes_mut(&mut self) -> impl Iterator<Item = &mut ChatPane> {
        let selected = &self.selected_route;
        self.panes.iter_mut().filter(move |pane| {
            pane.target.surface != super::Surface::Herdr
                || match selected {
                    SelectedRoute::Any => true,
                    SelectedRoute::Only(route) => route.as_ref() == Some(&pane.target.route),
                }
        })
    }

    pub(crate) fn pane(&self, pane_id: &str) -> Option<&ChatPane> {
        self.panes().find(|pane| pane.target.pane_id == pane_id)
    }

    /// Whether `pane_id` is currently kept resting after being set aside for room.
    pub(crate) fn has_resting(&self, pane_id: &str) -> bool {
        self.resting.contains(pane_id)
    }

    pub(crate) fn pane_mut(&mut self, pane_id: &str) -> Option<&mut ChatPane> {
        self.panes_mut().find(|pane| pane.target.pane_id == pane_id)
    }

    /// Whether `pane_id` shows the chat view rather than its terminal.
    pub(crate) fn shown(&self, pane_id: &str) -> bool {
        self.pane(pane_id)
            .is_some_and(|pane| pane.available() && !self.raw.contains(&pane.target))
    }

    /// Whether the user turned `pane_id` back to its terminal.
    pub(crate) fn raw(&self, pane_id: &str) -> bool {
        self.pane(pane_id)
            .is_some_and(|pane| self.raw.contains(&pane.target))
    }

    /// Shows the chat view over `pane_id`, or its terminal; `false` when the
    /// pane has no chat to show.
    pub(crate) fn set_raw(&mut self, pane_id: &str, raw: bool) -> bool {
        let Some(target) = self.pane(pane_id).map(|pane| pane.target.clone()) else {
            return false;
        };
        if raw {
            self.raw.insert(target);
        } else {
            self.raw.remove(&target);
        }
        true
    }
}
