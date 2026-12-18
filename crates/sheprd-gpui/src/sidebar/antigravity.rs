//! DeepSeek-style Antigravity (`agy acp`) workspace & session sidebar view.
//!
//! Kept isolated under `sidebar::antigravity` so upstream `sheprd-labs/sheprd`
//! rebases stay nearly conflict-free. Reads Antigravity CLI's summary DB off
//! the UI thread — locally via read-only SQLite, or on any SSH/Cloud/WSL remote
//! host via Sheprd's `sheprd_client::Host` — and delegates resuming/starting
//! sessions to Sheprd's existing `start_resumed_chat` / `start_chat` pipeline.

mod actions;
mod remote;
mod render;
mod row;
pub(crate) mod store;
#[cfg(test)]
mod tests;
mod unread;

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use chrono::Utc;
use gpui::{AppContext as _, Context, Entity, ScrollHandle, Subscription, Task};
use sheprd_client::ConnectTarget;

use crate::{
    SheprdWindow,
    search_input::{Changed, SearchInput},
};

use self::remote::{load_remote_snapshot, save_remote_prefs, search_remote_fts};
use self::store::{
    AntigravitySession, SessionFilter, SidebarPrefs, WorkspaceGroupIdx, db_mtime, default_db_path,
    default_prefs_path, group_session_indices, home_dir, load_sessions, search_fts,
    workspace_from_cwd_with_home,
};
use self::unread::{LiveSessions, ReplyWatermark, SessionIndicator, UnreadTracker};

/// Whether a refresh should skip reading SQLite when the DB mtime is unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RefreshMode {
    IfChanged,
    Force,
}

/// Minimum interval between local stat checks on `conversation_summaries.db`.
const POLL_INTERVAL_SECS: u64 = 3;
/// Minimum interval between background polls against a remote SSH host.
const REMOTE_POLL_INTERVAL_SECS: u64 = 15;
/// Debounce delay before launching a local SQLite FTS5 query while typing.
const FTS_DEBOUNCE_MS: u64 = 120;
/// Slightly longer debounce for remote FTS5 queries to avoid SSH churn.
const REMOTE_FTS_DEBOUNCE_MS: u64 = 250;
/// Sentinel endpoint ID representing the local machine.
const LOCAL_ENDPOINT_ID: &str = "__local__";
/// Number of sessions shown per workspace before folding behind "展开更多".
pub(super) const INITIAL_VISIBLE_PER_WORKSPACE: usize = 5;
/// Incremental page size when expanding folded sessions inside a workspace.
pub(super) const EXPAND_PAGE_SIZE: usize = 20;

#[derive(Default, PartialEq, Eq)]
struct GroupCacheKey {
    sessions_rev: u64,
    prefs_rev: u64,
    fts_rev: u64,
    filter: SessionFilter,
    query: String,
    open_ids: Vec<String>,
}

#[derive(Default)]
struct CachedGroups {
    key: GroupCacheKey,
    valid: bool,
    groups: Vec<WorkspaceGroupIdx>,
}

/// Window-owned state for the Antigravity sessions sidebar view.
pub(crate) struct AntigravitySidebar {
    db_path: Option<PathBuf>,
    prefs_path: Option<PathBuf>,
    /// Local UI preference for whether the Antigravity view is active; kept
    /// independent of remote host preferences so switching endpoints never
    /// kicks the user out of the view.
    local_active_view: bool,
    pub(super) prefs: SidebarPrefs,
    pub(super) sessions: Vec<AntigravitySession>,
    /// Live newly created Antigravity sessions not yet persisted to SQLite.
    ephemeral_ids: HashSet<String>,
    ephemeral_sync_pending: Cell<bool>,
    sessions_rev: u64,
    prefs_rev: u64,
    fts_rev: u64,
    visible_count_cache: usize,
    cached_groups: RefCell<CachedGroups>,
    unread_tracker: RefCell<UnreadTracker>,

    /// Currently loaded endpoint (`__local__` or `endpoint.id`).
    active_endpoint_id: String,
    pub(super) active_endpoint_label: String,
    active_remote_target: Option<ConnectTarget>,
    pub(super) remote_home: Option<PathBuf>,

    pub(super) loading: bool,
    pub(super) error: Option<String>,
    last_mtime: Option<SystemTime>,
    last_checked: Cell<Option<Instant>>,
    load_task: Option<Task<()>>,
    load_cancel: Arc<AtomicBool>,

    pub(super) search_open: bool,
    pub(super) search_input: Entity<SearchInput>,
    pub(super) query: String,
    pub(super) fts_hits: Option<HashSet<String>>,
    fts_task: Option<Task<()>>,
    fts_cancel: Arc<AtomicBool>,
    _search_sub: Subscription,

    pub(super) filter_open: bool,
    pub(super) filter: SessionFilter,
    /// Inline path input shown when clicking "添加工作区" on a remote host.
    pub(super) adding_remote_ws: bool,
    pub(super) remote_ws_input: Entity<SearchInput>,
    /// Per-workspace visible row cap when the user clicks "展开更多".
    pub(super) expanded_limits: HashMap<String, usize>,
    /// Session whose `⋯` inline action drawer is currently expanded.
    pub(super) menu_session_id: Option<String>,
    /// Session whose inline workspace picker is currently expanded.
    pub(super) moving_session_id: Option<String>,
    /// Session currently being renamed inline.
    pub(super) renaming_session_id: Option<String>,
    pub(super) rename_input: Entity<SearchInput>,
    pub(super) scroll: ScrollHandle,
}

impl AntigravitySidebar {
    pub(crate) fn new(cx: &mut Context<SheprdWindow>) -> Self {
        let (db_path, prefs_path, prefs) = if cfg!(test) {
            (None, None, SidebarPrefs::default())
        } else {
            let db_path = default_db_path();
            let prefs_path = default_prefs_path();
            let prefs = prefs_path
                .as_deref()
                .map(SidebarPrefs::load)
                .unwrap_or_default();
            (db_path, prefs_path, prefs)
        };
        let local_active_view = prefs.active_view;

        let search_input = cx.new(|cx| {
            let mut input = SearchInput::new(cx);
            input.set_frameless(cx);
            input.set_placeholder("搜索标题或历史消息…", cx);
            input
        });
        let rename_input = cx.new(|cx| {
            let mut input = SearchInput::new(cx);
            input.set_frameless(cx);
            input.set_placeholder("输入新的会话名称", cx);
            input
        });
        let remote_ws_input = cx.new(|cx| {
            let mut input = SearchInput::new(cx);
            input.set_frameless(cx);
            input.set_placeholder("输入远程目录路径，如 /Users/bobo/project", cx);
            input
        });

        let search_sub = cx.subscribe(&search_input, |this, input, _: &Changed, cx| {
            let next_query = input.read(cx).text().to_owned();
            this.antigravity_sidebar.query = next_query.clone();
            this.schedule_antigravity_fts(next_query, cx);
            cx.notify();
        });

        Self {
            db_path,
            prefs_path,
            local_active_view,
            prefs,
            sessions: Vec::new(),
            ephemeral_ids: HashSet::new(),
            ephemeral_sync_pending: Cell::new(false),
            sessions_rev: 0,
            prefs_rev: 0,
            fts_rev: 0,
            visible_count_cache: 0,
            cached_groups: RefCell::new(CachedGroups::default()),
            unread_tracker: RefCell::new(UnreadTracker::default()),
            active_endpoint_id: LOCAL_ENDPOINT_ID.to_owned(),
            active_endpoint_label: String::new(),
            active_remote_target: None,
            remote_home: None,
            loading: false,
            error: None,
            last_mtime: None,
            last_checked: Cell::new(None),
            load_task: None,
            load_cancel: Arc::new(AtomicBool::new(false)),
            search_open: false,
            search_input,
            query: String::new(),
            fts_hits: None,
            fts_task: None,
            fts_cancel: Arc::new(AtomicBool::new(false)),
            _search_sub: search_sub,
            filter_open: false,
            filter: SessionFilter::All,
            adding_remote_ws: false,
            remote_ws_input,
            expanded_limits: HashMap::new(),
            menu_session_id: None,
            moving_session_id: None,
            renaming_session_id: None,
            rename_input,
            scroll: ScrollHandle::new(),
        }
    }

    /// Whether the user last chose the Antigravity Sessions sidebar view.
    #[must_use]
    pub(crate) fn is_active_view(&self) -> bool {
        self.local_active_view
    }

    /// Whether the sidebar is currently browsing a remote endpoint's sessions.
    #[must_use]
    pub(super) fn is_remote(&self) -> bool {
        self.active_remote_target.is_some()
    }

    /// Home directory of the currently viewed machine (remote or local).
    pub(super) fn active_home(&self) -> Option<PathBuf> {
        if self.is_remote() {
            self.remote_home.clone()
        } else {
            home_dir()
        }
    }

    /// Cached count of non-archived Antigravity sessions (O(1)).
    #[must_use]
    pub(crate) fn visible_count(&self) -> usize {
        self.visible_count_cache
    }

    fn recompute_visible_count(&mut self) {
        self.visible_count_cache = self
            .sessions
            .iter()
            .filter(|s| !self.prefs.archived.contains(&s.id))
            .count();
    }

    pub(super) fn bump_prefs(&mut self, cx: &mut Context<SheprdWindow>) {
        self.prefs_rev = self.prefs_rev.wrapping_add(1);
        self.recompute_visible_count();
        self.save_prefs(cx);
    }

    fn save_prefs(&self, cx: &mut Context<SheprdWindow>) {
        let mut prefs = self.prefs.clone();
        prefs.active_view = self.local_active_view;
        if let Some(target) = self.active_remote_target.clone() {
            cx.background_executor()
                .spawn(async move {
                    if let Err(err) = save_remote_prefs(&target, &prefs) {
                        tracing::warn!(%err, "failed to save remote antigravity sidebar preferences");
                    }
                })
                .detach();
            return;
        }
        let Some(path) = self.prefs_path.clone() else {
            return;
        };
        cx.background_executor()
            .spawn(async move {
                if let Err(err) = prefs.save(&path) {
                    tracing::warn!(%err, path = %path.display(), "failed to save antigravity sidebar preferences");
                }
            })
            .detach();
    }

    fn save_local_active_view(&self, cx: &mut Context<SheprdWindow>) {
        let Some(path) = self.prefs_path.clone() else {
            return;
        };
        let active = self.local_active_view;
        cx.background_executor()
            .spawn(async move {
                let mut local = SidebarPrefs::load(&path);
                local.active_view = active;
                if let Err(err) = local.save(&path) {
                    tracing::warn!(%err, path = %path.display(), "failed to save local active_view preference");
                }
            })
            .detach();
    }

    /// Runs `f` with the memoized workspace groups, recomputing only when
    /// sessions, prefs, filter, query, FTS hits, or open tabs changed.
    pub(super) fn with_grouped_indices<R>(
        &self,
        open_ids: &HashSet<&str>,
        f: impl FnOnce(&[WorkspaceGroupIdx]) -> R,
    ) -> R {
        let mut sorted_open: Vec<&str> = open_ids.iter().copied().collect();
        sorted_open.sort_unstable();

        let mut cache = self.cached_groups.borrow_mut();
        let cache_hit = cache.valid
            && cache.key.sessions_rev == self.sessions_rev
            && cache.key.prefs_rev == self.prefs_rev
            && cache.key.fts_rev == self.fts_rev
            && cache.key.filter == self.filter
            && cache.key.query == self.query
            && cache.key.open_ids.len() == sorted_open.len()
            && cache
                .key
                .open_ids
                .iter()
                .map(String::as_str)
                .eq(sorted_open.iter().copied());

        if !cache_hit {
            cache.groups = group_session_indices(
                &self.sessions,
                &self.prefs,
                open_ids,
                self.filter,
                &self.query,
                self.fts_hits.as_ref(),
            );
            cache.key = GroupCacheKey {
                sessions_rev: self.sessions_rev,
                prefs_rev: self.prefs_rev,
                fts_rev: self.fts_rev,
                filter: self.filter,
                query: self.query.clone(),
                open_ids: sorted_open.into_iter().map(str::to_owned).collect(),
            };
            cache.valid = true;
        }
        f(&cache.groups)
    }
}

impl SheprdWindow {
    /// Resolves the active endpoint's ID, display label, and optional remote
    /// target (`None` for the local computer).
    fn selected_antigravity_endpoint(&self) -> (String, String, Option<ConnectTarget>) {
        if let Some(ep) = self.endpoints.get(self.selected_endpoint)
            && ep.connection.target.is_remote()
        {
            return (
                ep.id.clone(),
                ep.label.clone(),
                Some(ep.connection.target.clone()),
            );
        }
        (LOCAL_ENDPOINT_ID.to_owned(), String::new(), None)
    }

    /// Persists whether the user selected the Antigravity Sessions sidebar view.
    pub(crate) fn set_antigravity_sessions_view(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.antigravity_sidebar.local_active_view != active {
            self.antigravity_sidebar.local_active_view = active;
            self.antigravity_sidebar.prefs.active_view = active;
            self.antigravity_sidebar.save_local_active_view(cx);
        }
        if active {
            self.refresh_antigravity_sessions(RefreshMode::Force, cx);
        }
        cx.notify();
    }

    /// Refreshes sessions from either local SQLite or the selected remote
    /// endpoint over `sheprd_client::Host`, off the UI thread.
    pub(crate) fn refresh_antigravity_sessions(
        &mut self,
        mode: RefreshMode,
        cx: &mut Context<Self>,
    ) {
        let (endpoint_id, endpoint_label, remote_target) = self.selected_antigravity_endpoint();
        let endpoint_changed = self.antigravity_sidebar.active_endpoint_id != endpoint_id
            || self.antigravity_sidebar.active_remote_target != remote_target;

        if endpoint_changed {
            self.antigravity_sidebar
                .load_cancel
                .store(true, Ordering::Relaxed);
            self.antigravity_sidebar
                .fts_cancel
                .store(true, Ordering::Relaxed);
            self.antigravity_sidebar.load_task = None;
            self.antigravity_sidebar.fts_task = None;
            self.antigravity_sidebar.active_endpoint_id = endpoint_id.clone();
            self.antigravity_sidebar.active_endpoint_label = endpoint_label;
            self.antigravity_sidebar.active_remote_target = remote_target.clone();
            self.antigravity_sidebar.remote_home = None;
            self.antigravity_sidebar.sessions.clear();
            self.antigravity_sidebar.ephemeral_ids.clear();
            self.antigravity_sidebar.fts_hits = None;
            self.antigravity_sidebar.error = None;
            self.antigravity_sidebar.last_mtime = None;
            self.antigravity_sidebar.last_checked.set(None);
            self.antigravity_sidebar.adding_remote_ws = false;
            self.antigravity_sidebar.menu_session_id = None;
            self.antigravity_sidebar.moving_session_id = None;
            self.antigravity_sidebar.renaming_session_id = None;
            self.antigravity_sidebar.prefs = if remote_target.is_none() {
                let mut loaded = self
                    .antigravity_sidebar
                    .prefs_path
                    .as_deref()
                    .map(SidebarPrefs::load)
                    .unwrap_or_default();
                loaded.active_view = self.antigravity_sidebar.local_active_view;
                loaded
            } else {
                SidebarPrefs {
                    active_view: self.antigravity_sidebar.local_active_view,
                    ..SidebarPrefs::default()
                }
            };
            self.antigravity_sidebar.sessions_rev =
                self.antigravity_sidebar.sessions_rev.wrapping_add(1);
            self.antigravity_sidebar.prefs_rev = self.antigravity_sidebar.prefs_rev.wrapping_add(1);
            self.antigravity_sidebar.recompute_visible_count();
        }

        let effective_mode = if endpoint_changed {
            RefreshMode::Force
        } else {
            mode
        };
        let poll_secs = if remote_target.is_some() {
            REMOTE_POLL_INTERVAL_SECS
        } else {
            POLL_INTERVAL_SECS
        };
        let now = Instant::now();
        if effective_mode == RefreshMode::IfChanged
            && let Some(last) = self.antigravity_sidebar.last_checked.get()
            && now.duration_since(last).as_secs() < poll_secs
        {
            return;
        }
        self.antigravity_sidebar.last_checked.set(Some(now));

        if let Some(target) = remote_target {
            self.refresh_remote_antigravity_sessions(endpoint_id, target, cx);
            return;
        }

        let Some(db_path) = self.antigravity_sidebar.db_path.clone() else {
            return;
        };
        let prev_mtime = self.antigravity_sidebar.last_mtime;
        let had_sessions = !self.antigravity_sidebar.sessions.is_empty();

        self.antigravity_sidebar.loading = !had_sessions;
        let bg = cx.background_executor().spawn(async move {
            let current_mtime = db_mtime(&db_path);
            if effective_mode == RefreshMode::IfChanged
                && had_sessions
                && current_mtime.is_some()
                && current_mtime == prev_mtime
            {
                return None;
            }
            Some((current_mtime, load_sessions(&db_path)))
        });
        let expected_endpoint = endpoint_id;
        self.antigravity_sidebar.load_task = Some(cx.spawn(async move |this, cx| {
            let outcome = bg.await;
            let _ = this.update(cx, |this, cx| {
                if this.antigravity_sidebar.active_endpoint_id != expected_endpoint {
                    return;
                }
                this.antigravity_sidebar.load_task = None;
                let Some((mtime, loaded)) = outcome else {
                    this.antigravity_sidebar.loading = false;
                    return;
                };
                this.antigravity_sidebar.loading = false;
                this.antigravity_sidebar.last_mtime = mtime;
                match loaded {
                    Ok(sessions) => {
                        this.antigravity_sidebar.sessions = sessions;
                        this.antigravity_sidebar.ephemeral_ids.clear();
                        this.merge_live_ephemeral_sessions();
                        this.antigravity_sidebar.sessions_rev =
                            this.antigravity_sidebar.sessions_rev.wrapping_add(1);
                        this.antigravity_sidebar.recompute_visible_count();
                        this.antigravity_sidebar.error = None;
                    }
                    Err(err) => {
                        this.antigravity_sidebar.error = Some(err);
                    }
                }
                cx.notify();
            });
        }));
    }

    fn refresh_remote_antigravity_sessions(
        &mut self,
        expected_endpoint: String,
        target: ConnectTarget,
        cx: &mut Context<Self>,
    ) {
        self.antigravity_sidebar
            .load_cancel
            .store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.antigravity_sidebar.load_cancel = cancel.clone();
        self.antigravity_sidebar.loading = self.antigravity_sidebar.sessions.is_empty();

        let bg = cx
            .background_executor()
            .spawn(async move { load_remote_snapshot(&target, &cancel) });
        self.antigravity_sidebar.load_task = Some(cx.spawn(async move |this, cx| {
            let outcome = bg.await;
            let _ = this.update(cx, |this, cx| {
                if this.antigravity_sidebar.active_endpoint_id != expected_endpoint {
                    return;
                }
                this.antigravity_sidebar.load_task = None;
                this.antigravity_sidebar.loading = false;
                match outcome {
                    Ok(snapshot) => {
                        this.antigravity_sidebar.remote_home = snapshot.home;
                        if let Some(mut remote_prefs) = snapshot.prefs {
                            remote_prefs.active_view = this.antigravity_sidebar.local_active_view;
                            this.antigravity_sidebar.prefs = remote_prefs;
                            this.antigravity_sidebar.prefs_rev =
                                this.antigravity_sidebar.prefs_rev.wrapping_add(1);
                        }
                        this.antigravity_sidebar.sessions = snapshot.sessions;
                        this.antigravity_sidebar.ephemeral_ids.clear();
                        this.merge_live_ephemeral_sessions();
                        this.antigravity_sidebar.sessions_rev =
                            this.antigravity_sidebar.sessions_rev.wrapping_add(1);
                        this.antigravity_sidebar.recompute_visible_count();
                        this.antigravity_sidebar.error = None;
                    }
                    Err(err) => {
                        this.antigravity_sidebar.error = Some(err);
                    }
                }
                cx.notify();
            });
        }));
    }

    /// Triggers a debounced background refresh (or immediate endpoint switch)
    /// from `&self` during render.
    pub(super) fn maybe_schedule_antigravity_refresh(&self, cx: &mut Context<Self>) {
        let (endpoint_id, _, remote_target) = self.selected_antigravity_endpoint();
        let endpoint_changed = self.antigravity_sidebar.active_endpoint_id != endpoint_id
            || self.antigravity_sidebar.active_remote_target != remote_target;

        if endpoint_changed {
            cx.spawn(async move |this, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.refresh_antigravity_sessions(RefreshMode::Force, cx);
                });
            })
            .detach();
            return;
        }

        if self.antigravity_sidebar.load_task.is_some() {
            return;
        }
        let poll_secs = if self.antigravity_sidebar.is_remote() {
            REMOTE_POLL_INTERVAL_SECS
        } else {
            POLL_INTERVAL_SECS
        };
        let now = Instant::now();
        if let Some(last) = self.antigravity_sidebar.last_checked.get()
            && now.duration_since(last).as_secs() < poll_secs
        {
            return;
        }
        self.antigravity_sidebar.last_checked.set(Some(now));
        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |this, cx| {
                this.antigravity_sidebar.last_checked.set(None);
                this.refresh_antigravity_sessions(RefreshMode::IfChanged, cx);
            });
        })
        .detach();
    }

    /// Debounces FTS5 searches so rapid typing never spawns a pile of
    /// concurrent SQLite/SSH queries.
    fn schedule_antigravity_fts(&mut self, query: String, cx: &mut Context<Self>) {
        self.antigravity_sidebar
            .fts_cancel
            .store(true, Ordering::Relaxed);
        let trimmed = query.trim().to_owned();
        if trimmed.is_empty() {
            self.antigravity_sidebar.fts_hits = None;
            self.antigravity_sidebar.fts_rev = self.antigravity_sidebar.fts_rev.wrapping_add(1);
            self.antigravity_sidebar.fts_task = None;
            return;
        }
        let remote_target = self.antigravity_sidebar.active_remote_target.clone();
        let db_path = self.antigravity_sidebar.db_path.clone();
        if remote_target.is_none() && db_path.is_none() {
            return;
        }
        let debounce_ms = if remote_target.is_some() {
            REMOTE_FTS_DEBOUNCE_MS
        } else {
            FTS_DEBOUNCE_MS
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.antigravity_sidebar.fts_cancel = cancel.clone();
        let expected_endpoint = self.antigravity_sidebar.active_endpoint_id.clone();
        let timer = cx
            .background_executor()
            .timer(Duration::from_millis(debounce_ms));
        let bg_exec = cx.background_executor().clone();
        self.antigravity_sidebar.fts_task = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let expected = trimmed.clone();
            let res = bg_exec
                .spawn(async move {
                    if let Some(target) = remote_target {
                        search_remote_fts(&target, &trimmed, &cancel)
                    } else if let Some(path) = db_path {
                        search_fts(&path, &trimmed)
                    } else {
                        Ok(HashSet::new())
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.antigravity_sidebar.active_endpoint_id != expected_endpoint
                    || this.antigravity_sidebar.query.trim() != expected
                {
                    return;
                }
                if let Ok(hits) = res {
                    this.antigravity_sidebar.fts_hits = Some(hits);
                    this.antigravity_sidebar.fts_rev =
                        this.antigravity_sidebar.fts_rev.wrapping_add(1);
                }
                this.antigravity_sidebar.fts_task = None;
                cx.notify();
            });
        }));
    }

    /// Returns whether `pane` belongs to the currently selected endpoint
    /// (local machine vs the active remote SSH/Cloud/WSL host), preventing
    /// local tabs from leaking into a remote host's sidebar and vice versa.
    pub(super) fn pane_matches_active_antigravity_endpoint(
        &self,
        pane: &crate::chat::chats::ChatPane,
    ) -> bool {
        match self.antigravity_sidebar.active_remote_target.as_ref() {
            None => pane.target.route == crate::chat::Route::Local,
            Some(target) => {
                if let crate::chat::Surface::RemoteCore {
                    host: crate::core_terminals::Host::Remote(scope),
                    ..
                } = &pane.target.surface
                {
                    return scope.as_str() == self.antigravity_sidebar.active_endpoint_id;
                }
                match (&pane.target.route, target) {
                    (crate::chat::Route::Ssh(a), ConnectTarget::Ssh { target: b, .. }) => a == b,
                    (crate::chat::Route::Remote(a), b) => a == b,
                    _ => false,
                }
            }
        }
    }

    /// Collects open session IDs and computes each open session's DeepSeek-style
    /// indicator (`Working`, `Unread`, or `None`) while updating read watermarks.
    /// Also detects brand-new open Antigravity tabs not yet indexed in SQLite and
    /// schedules a lightweight sync so they appear immediately as `未命名`.
    fn live_antigravity_sessions<'a>(
        &'a self,
        focused_id: Option<&'a str>,
        cx: &mut Context<Self>,
    ) -> LiveSessions<'a> {
        let mut open_ids = HashSet::new();
        let mut indicators = HashMap::new();
        let mut tracker = self.antigravity_sidebar.unread_tracker.borrow_mut();
        let mut needs_ephemeral_sync = false;

        for pane in self
            .chats
            .panes()
            .filter(|pane| self.pane_matches_active_antigravity_endpoint(pane))
        {
            let transcript = pane.session.transcript();
            let Some(info) = transcript.session.as_ref() else {
                continue;
            };
            let id = info.id.as_str();
            open_ids.insert(id);
            let is_focused = focused_id == Some(id);
            let watermark = ReplyWatermark::from_transcript(transcript);
            let next = tracker.observe(id, &transcript.status, watermark, is_focused);
            indicators
                .entry(id)
                .and_modify(|cur| {
                    if matches!(next, SessionIndicator::Working)
                        || (matches!(next, SessionIndicator::Unread)
                            && matches!(cur, SessionIndicator::None))
                    {
                        *cur = next;
                    }
                })
                .or_insert(next);

            if !needs_ephemeral_sync
                && transcript.agent.eq_ignore_ascii_case("antigravity")
                && !self.antigravity_sidebar.sessions.iter().any(|s| s.id == id)
            {
                needs_ephemeral_sync = true;
            }
        }

        if !needs_ephemeral_sync
            && self
                .antigravity_sidebar
                .ephemeral_ids
                .iter()
                .any(|id| !open_ids.contains(id.as_str()))
        {
            needs_ephemeral_sync = true;
        }

        if needs_ephemeral_sync && !self.antigravity_sidebar.ephemeral_sync_pending.get() {
            self.antigravity_sidebar.ephemeral_sync_pending.set(true);
            cx.spawn(async move |this, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.antigravity_sidebar.ephemeral_sync_pending.set(false);
                    if this.merge_live_ephemeral_sessions() {
                        this.antigravity_sidebar.sessions_rev =
                            this.antigravity_sidebar.sessions_rev.wrapping_add(1);
                        this.antigravity_sidebar.recompute_visible_count();
                        cx.notify();
                    }
                });
            })
            .detach();
        }

        tracker.retain_open(&open_ids);
        LiveSessions {
            open_ids,
            indicators,
            focused_id,
        }
    }

    /// Reconciles live newly created Antigravity tabs (not yet in SQLite) into
    /// `self.antigravity_sidebar.sessions`, returning `true` when modified.
    fn merge_live_ephemeral_sessions(&mut self) -> bool {
        let live_ag: Vec<(String, String, Option<String>)> = self
            .chats
            .panes()
            .filter(|pane| self.pane_matches_active_antigravity_endpoint(pane))
            .filter_map(|pane| {
                let transcript = pane.session.transcript();
                if !transcript.agent.eq_ignore_ascii_case("antigravity") {
                    return None;
                }
                let info = transcript.session.as_ref()?;
                if info.id.trim().is_empty() {
                    return None;
                }
                Some((
                    info.id.clone(),
                    info.title.clone().unwrap_or_default(),
                    info.cwd.clone(),
                ))
            })
            .collect();

        let live_id_set: HashSet<&str> = live_ag.iter().map(|(id, _, _)| id.as_str()).collect();
        let before_len = self.antigravity_sidebar.sessions.len();
        self.antigravity_sidebar.sessions.retain(|s| {
            !self.antigravity_sidebar.ephemeral_ids.contains(&s.id)
                || live_id_set.contains(s.id.as_str())
        });
        self.antigravity_sidebar
            .ephemeral_ids
            .retain(|id| live_id_set.contains(id.as_str()));
        let mut changed = self.antigravity_sidebar.sessions.len() != before_len;

        let active_home = self.antigravity_sidebar.active_home();
        let now = Utc::now().timestamp();
        for (id, title, cwd) in live_ag {
            if self.antigravity_sidebar.sessions.iter().any(|s| s.id == id) {
                continue;
            }
            let (ws_key, ws_name, ws_path) =
                workspace_from_cwd_with_home(cwd.as_deref(), active_home.as_deref());
            self.antigravity_sidebar.sessions.insert(
                0,
                AntigravitySession::new(id.clone(), title, ws_key, ws_name, ws_path, Some(now)),
            );
            self.antigravity_sidebar.ephemeral_ids.insert(id);
            changed = true;
        }
        changed
    }

    pub(super) fn mark_antigravity_session_seen(&self, session_id: &str) {
        if let Some(pane) = self.chats.panes().find(|pane| {
            self.pane_matches_active_antigravity_endpoint(pane)
                && pane
                    .session
                    .transcript()
                    .session
                    .as_ref()
                    .is_some_and(|info| info.id == session_id)
        }) {
            let watermark = ReplyWatermark::from_transcript(pane.session.transcript());
            self.antigravity_sidebar
                .unread_tracker
                .borrow_mut()
                .mark_seen(session_id, watermark);
        }
    }
}
