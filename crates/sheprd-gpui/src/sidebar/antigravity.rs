//! DeepSeek-style Antigravity (`agy acp`) workspace & session sidebar view.
//!
//! Kept isolated under `sidebar::antigravity` so upstream `sheprd-labs/sheprd`
//! rebases stay nearly conflict-free. Reads Antigravity CLI's local summary DB
//! off the UI thread and delegates resuming/starting sessions to Sheprd's
//! existing `start_resumed_chat` / `start_chat` pipeline.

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
    time::{Duration, Instant, SystemTime},
};

use chrono::Utc;
use gpui::{
    AppContext as _, ClipboardItem, Context, Entity, PathPromptOptions, ScrollHandle, Subscription,
    Task, Window,
};
use sheprd_chat_protocol::Agent;

use crate::{
    SheprdWindow,
    chat::resume::{Resume, Running},
    search_input::{Changed, SearchInput},
    window::Flash,
};

use self::store::{
    AddedWorkspace, AntigravitySession, DEFAULT_WORKSPACE_KEY, DEFAULT_WORKSPACE_NAME,
    SessionFilter, SidebarPrefs, WorkspaceGroupIdx, WorkspaceOverride, db_mtime, default_db_path,
    default_prefs_path, group_session_indices, home_dir, load_sessions, search_fts,
    workspace_from_cwd,
};

use self::unread::{LiveSessions, ReplyWatermark, SessionIndicator, UnreadTracker};

/// Whether a refresh should skip reading SQLite when the DB mtime is unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RefreshMode {
    IfChanged,
    Force,
}

/// Minimum interval between stat checks on `conversation_summaries.db`.
const POLL_INTERVAL_SECS: u64 = 3;
/// Debounce delay before launching an SQLite FTS5 query while typing.
const FTS_DEBOUNCE_MS: u64 = 120;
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

    pub(super) loading: bool,
    pub(super) error: Option<String>,
    last_mtime: Option<SystemTime>,
    last_checked: Cell<Option<Instant>>,
    load_task: Option<Task<()>>,

    pub(super) search_open: bool,
    pub(super) search_input: Entity<SearchInput>,
    pub(super) query: String,
    pub(super) fts_hits: Option<HashSet<String>>,
    fts_task: Option<Task<()>>,
    _search_sub: Subscription,

    pub(super) filter_open: bool,
    pub(super) filter: SessionFilter,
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

        let search_sub = cx.subscribe(&search_input, |this, input, _: &Changed, cx| {
            let next_query = input.read(cx).text().to_owned();
            this.antigravity_sidebar.query = next_query.clone();
            this.schedule_antigravity_fts(next_query, cx);
            cx.notify();
        });

        Self {
            db_path,
            prefs_path,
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
            loading: false,
            error: None,
            last_mtime: None,
            last_checked: Cell::new(None),
            load_task: None,
            search_open: false,
            search_input,
            query: String::new(),
            fts_hits: None,
            fts_task: None,
            _search_sub: search_sub,
            filter_open: false,
            filter: SessionFilter::All,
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
        self.prefs.active_view
    }

    /// Cached count of non-archived local Antigravity sessions (O(1)).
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

    fn bump_prefs(&mut self, cx: &mut Context<SheprdWindow>) {
        self.prefs_rev = self.prefs_rev.wrapping_add(1);
        self.recompute_visible_count();
        self.save_prefs(cx);
    }

    fn save_prefs(&self, cx: &mut Context<SheprdWindow>) {
        let Some(path) = self.prefs_path.clone() else {
            return;
        };
        let prefs = self.prefs.clone();
        cx.background_executor()
            .spawn(async move {
                if let Err(err) = prefs.save(&path) {
                    tracing::warn!(%err, path = %path.display(), "failed to save antigravity sidebar preferences");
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
    /// Persists whether the user selected the Antigravity Sessions sidebar view.
    pub(crate) fn set_antigravity_sessions_view(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.antigravity_sidebar.prefs.active_view != active {
            self.antigravity_sidebar.prefs.active_view = active;
            self.antigravity_sidebar.bump_prefs(cx);
        }
        if active {
            self.refresh_antigravity_sessions(RefreshMode::Force, cx);
        }
        cx.notify();
    }

    /// Refreshes sessions from `conversation_summaries.db` off the UI thread.
    /// Both the `mtime` stat check and SQLite read execute on the background
    /// executor so the UI thread never blocks on disk I/O.
    pub(crate) fn refresh_antigravity_sessions(
        &mut self,
        mode: RefreshMode,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        if mode == RefreshMode::IfChanged
            && let Some(last) = self.antigravity_sidebar.last_checked.get()
            && now.duration_since(last).as_secs() < POLL_INTERVAL_SECS
        {
            return;
        }
        self.antigravity_sidebar.last_checked.set(Some(now));

        let Some(db_path) = self.antigravity_sidebar.db_path.clone() else {
            return;
        };
        let prev_mtime = self.antigravity_sidebar.last_mtime;
        let had_sessions = !self.antigravity_sidebar.sessions.is_empty();

        self.antigravity_sidebar.loading = !had_sessions;
        let bg = cx.background_executor().spawn(async move {
            let current_mtime = db_mtime(&db_path);
            if mode == RefreshMode::IfChanged
                && had_sessions
                && current_mtime.is_some()
                && current_mtime == prev_mtime
            {
                return None;
            }
            Some((current_mtime, load_sessions(&db_path)))
        });
        self.antigravity_sidebar.load_task = Some(cx.spawn(async move |this, cx| {
            let outcome = bg.await;
            let _ = this.update(cx, |this, cx| {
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

    /// Triggers a debounced background refresh from `&self` during render.
    pub(super) fn maybe_schedule_antigravity_refresh(&self, cx: &mut Context<Self>) {
        if self.antigravity_sidebar.load_task.is_some() {
            return;
        }
        let now = Instant::now();
        if let Some(last) = self.antigravity_sidebar.last_checked.get()
            && now.duration_since(last).as_secs() < POLL_INTERVAL_SECS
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

    /// Debounces FTS5 searches by 120ms so rapid typing never spawns a pile of
    /// concurrent SQLite connections on the background thread pool.
    fn schedule_antigravity_fts(&mut self, query: String, cx: &mut Context<Self>) {
        let trimmed = query.trim().to_owned();
        if trimmed.is_empty() {
            self.antigravity_sidebar.fts_hits = None;
            self.antigravity_sidebar.fts_rev = self.antigravity_sidebar.fts_rev.wrapping_add(1);
            self.antigravity_sidebar.fts_task = None;
            return;
        }
        let Some(db_path) = self.antigravity_sidebar.db_path.clone() else {
            return;
        };
        let timer = cx
            .background_executor()
            .timer(Duration::from_millis(FTS_DEBOUNCE_MS));
        let bg_exec = cx.background_executor().clone();
        self.antigravity_sidebar.fts_task = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let expected = trimmed.clone();
            let res = bg_exec
                .spawn(async move { search_fts(&db_path, &trimmed) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.antigravity_sidebar.query.trim() != expected {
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

        for pane in self.chats.panes() {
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
                    // Prefer Working > Unread > None if two panes observe the same session.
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

        let now = Utc::now().timestamp();
        for (id, title, cwd) in live_ag {
            if self.antigravity_sidebar.sessions.iter().any(|s| s.id == id) {
                continue;
            }
            let (ws_key, ws_name, ws_path) = workspace_from_cwd(cwd.as_deref());
            self.antigravity_sidebar.sessions.insert(
                0,
                AntigravitySession::new(id.clone(), title, ws_key, ws_name, ws_path, Some(now)),
            );
            self.antigravity_sidebar.ephemeral_ids.insert(id);
            changed = true;
        }
        changed
    }

    fn mark_antigravity_session_seen(&self, session_id: &str) {
        if let Some(pane) = self.chats.panes().find(|pane| {
            pane.session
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

    /// Opens or resumes an Antigravity session in Sheprd's native chat view.
    pub(super) fn open_or_resume_antigravity_session(
        &mut self,
        session_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.antigravity_sidebar.menu_session_id = None;
        self.antigravity_sidebar.renaming_session_id = None;

        let Some(session) = self.antigravity_sidebar.sessions.get(session_idx).cloned() else {
            return;
        };
        self.mark_antigravity_session_seen(&session.id);

        match self.chat_running_anywhere(&session.id, window, cx) {
            Some(Running {
                window: None,
                pane_id,
            }) => {
                self.focus_chat_pane_by_id(&pane_id, cx);
            }
            Some(Running {
                window: Some(other),
                pane_id,
            }) => {
                cx.defer(move |cx| {
                    let _ = other.update(cx, |view, window, cx| {
                        window.activate_window();
                        view.focus_chat_pane_by_id(&pane_id, cx);
                    });
                });
            }
            None => {
                let valid_ws = session.workspace_path.clone().filter(|path| path.is_dir());
                if session.workspace_path.is_some() && valid_ws.is_none() {
                    self.show_flash(Flash::hint("原工作区目录已不存在，将在主目录恢复会话"), cx);
                }
                let cwd = valid_ws
                    .or_else(home_dir)
                    .unwrap_or_else(|| PathBuf::from("."));
                let resume = Resume {
                    session: session.id,
                    cwd,
                };
                if let Err(error) =
                    self.start_resumed_chat(Agent::Antigravity, None, resume, true, cx)
                {
                    self.show_flash(Flash::hint(error.to_string()), cx);
                }
            }
        }
        cx.notify();
    }

    /// Opens the native system folder picker so the user can add a local
    /// directory as a workspace in the Antigravity sidebar (matching DSH).
    pub(super) fn prompt_add_antigravity_workspace(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择工作区目录".into()),
        });
        cx.spawn(async move |this, cx| {
            let folder = match chosen.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = folder else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.add_antigravity_workspace(path, cx);
            });
        })
        .detach();
    }

    /// Registers a local directory in `prefs.added_workspaces` so it appears in
    /// the workspace list even before any sessions exist inside it.
    pub(super) fn add_antigravity_workspace(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let (ws_key, ws_name, normalized) = workspace_from_cwd(path.to_str());
        if ws_key == DEFAULT_WORKSPACE_KEY || normalized.is_none() {
            self.antigravity_sidebar
                .prefs
                .collapsed_workspaces
                .remove(DEFAULT_WORKSPACE_KEY);
            self.antigravity_sidebar.filter = SessionFilter::All;
            self.antigravity_sidebar.bump_prefs(cx);
            self.show_flash(Flash::hint("已展开默认工作区"), cx);
            cx.notify();
            return;
        }
        let Some(norm_path) = normalized else {
            return;
        };
        let now = Utc::now().timestamp();
        if let Some(existing) = self
            .antigravity_sidebar
            .prefs
            .added_workspaces
            .iter_mut()
            .find(|ws| ws.path == norm_path)
        {
            existing.name = ws_name.clone();
            existing.added_at = now;
        } else {
            self.antigravity_sidebar
                .prefs
                .added_workspaces
                .push(AddedWorkspace {
                    name: ws_name.clone(),
                    path: norm_path,
                    added_at: now,
                });
        }
        self.antigravity_sidebar
            .prefs
            .collapsed_workspaces
            .remove(&ws_key);
        self.antigravity_sidebar.filter = SessionFilter::All;
        self.antigravity_sidebar.bump_prefs(cx);
        self.show_flash(Flash::hint(format!("已添加工作区「{ws_name}」")), cx);
        cx.notify();
    }

    /// Removes a manually added empty workspace from `prefs.added_workspaces`.
    pub(super) fn remove_added_antigravity_workspace(&mut self, key: &str, cx: &mut Context<Self>) {
        let before = self.antigravity_sidebar.prefs.added_workspaces.len();
        self.antigravity_sidebar
            .prefs
            .added_workspaces
            .retain(|ws| ws.path.to_string_lossy() != key);
        if self.antigravity_sidebar.prefs.added_workspaces.len() != before {
            self.antigravity_sidebar
                .prefs
                .collapsed_workspaces
                .remove(key);
            self.antigravity_sidebar.bump_prefs(cx);
            self.show_flash(Flash::hint("已移除该空工作区"), cx);
            cx.notify();
        }
    }

    /// Starts a brand-new Antigravity ACP chat in the chosen workspace folder.
    /// Automatically uncollapses the target workspace so the new `未命名` session
    /// is visible as soon as the ACP pane connects.
    pub(super) fn start_new_antigravity_chat_in(
        &mut self,
        ws_key: Option<&str>,
        cwd: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if let Some(key) = ws_key
            && self
                .antigravity_sidebar
                .prefs
                .collapsed_workspaces
                .remove(key)
        {
            self.antigravity_sidebar.bump_prefs(cx);
        }
        let target_cwd = match cwd {
            Some(path) if path.is_dir() => Some(path),
            Some(_) => {
                self.show_flash(Flash::hint("原工作区目录已不存在，将在主目录新建会话"), cx);
                home_dir()
            }
            None => home_dir(),
        };
        self.chats.start_cwd = target_cwd;
        self.start_chat_or_flash(Agent::Antigravity, cx);
        self.chats.start_cwd = None;
    }

    pub(super) fn toggle_pin_antigravity_session(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.antigravity_sidebar.prefs.pinned.remove(id) {
            self.antigravity_sidebar.prefs.pinned.insert(id.to_owned());
        }
        self.antigravity_sidebar.bump_prefs(cx);
        cx.notify();
    }

    pub(super) fn toggle_archive_antigravity_session(&mut self, id: &str, cx: &mut Context<Self>) {
        let archived = if self.antigravity_sidebar.prefs.archived.remove(id) {
            false
        } else {
            self.antigravity_sidebar
                .prefs
                .archived
                .insert(id.to_owned());
            true
        };
        if self.antigravity_sidebar.menu_session_id.as_deref() == Some(id) {
            self.antigravity_sidebar.menu_session_id = None;
        }
        self.antigravity_sidebar.bump_prefs(cx);
        let notice = if archived {
            "已归档会话（可在筛选 → 已归档中找回）"
        } else {
            "已恢复会话到工作区列表"
        };
        self.show_flash(Flash::hint(notice), cx);
        cx.notify();
    }

    pub(super) fn begin_rename_antigravity_session(
        &mut self,
        id: &str,
        current_title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.antigravity_sidebar.menu_session_id = None;
        self.antigravity_sidebar.renaming_session_id = Some(id.to_owned());
        let input = self.antigravity_sidebar.rename_input.clone();
        input.update(cx, |field, cx| {
            field.set_text_quiet(current_title, cx);
            field.select_all(cx);
        });
        let focus = input.read(cx).focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn commit_rename_antigravity_session(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.antigravity_sidebar.renaming_session_id.take() else {
            return;
        };
        let next = self
            .antigravity_sidebar
            .rename_input
            .read(cx)
            .text()
            .trim()
            .to_owned();
        if next.is_empty() {
            self.antigravity_sidebar.prefs.renamed.remove(&id);
        } else {
            self.antigravity_sidebar.prefs.renamed.insert(id, next);
        }
        self.antigravity_sidebar.bump_prefs(cx);
        cx.notify();
    }

    pub(super) fn cancel_rename_antigravity_session(&mut self, cx: &mut Context<Self>) {
        self.antigravity_sidebar.renaming_session_id = None;
        cx.notify();
    }

    pub(super) fn copy_antigravity_session_id(&mut self, id: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(id.to_owned()));
        self.antigravity_sidebar.menu_session_id = None;
        self.show_flash(Flash::hint(format!("已复制会话 ID: {id}")), cx);
        cx.notify();
    }

    pub(super) fn toggle_antigravity_workspace_fold(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self
            .antigravity_sidebar
            .prefs
            .collapsed_workspaces
            .remove(key)
        {
            self.antigravity_sidebar
                .prefs
                .collapsed_workspaces
                .insert(key.to_owned());
        }
        self.antigravity_sidebar.bump_prefs(cx);
        cx.notify();
    }

    /// Reassigns a session to another workspace group (or `None` to reset to original).
    pub(super) fn move_antigravity_session_workspace(
        &mut self,
        id: &str,
        target: Option<WorkspaceOverride>,
        cx: &mut Context<Self>,
    ) {
        let label = match target {
            Some(ov) => {
                let name = ov.name.clone();
                self.antigravity_sidebar
                    .prefs
                    .workspace_overrides
                    .insert(id.to_owned(), ov);
                format!("已移动到「{name}」")
            }
            None => {
                self.antigravity_sidebar
                    .prefs
                    .workspace_overrides
                    .remove(id);
                "已恢复原工作区归属".to_owned()
            }
        };
        self.antigravity_sidebar.menu_session_id = None;
        self.antigravity_sidebar.moving_session_id = None;
        self.antigravity_sidebar.bump_prefs(cx);
        self.show_flash(Flash::hint(label), cx);
        cx.notify();
    }

    /// Distinct workspace destinations available in the inline move picker.
    pub(super) fn antigravity_move_targets(&self) -> Vec<WorkspaceOverride> {
        let mut seen = HashSet::new();
        let mut targets = Vec::new();
        for ws in &self.antigravity_sidebar.prefs.added_workspaces {
            if ws.name != DEFAULT_WORKSPACE_NAME && seen.insert(ws.name.clone()) {
                targets.push(WorkspaceOverride {
                    name: ws.name.clone(),
                    path: Some(ws.path.clone()),
                });
            }
        }
        for ov in self.antigravity_sidebar.prefs.workspace_overrides.values() {
            if ov.name != DEFAULT_WORKSPACE_NAME && seen.insert(ov.name.clone()) {
                targets.push(ov.clone());
            }
        }
        for s in &self.antigravity_sidebar.sessions {
            if s.workspace_name != DEFAULT_WORKSPACE_NAME && seen.insert(s.workspace_name.clone()) {
                targets.push(WorkspaceOverride {
                    name: s.workspace_name.clone(),
                    path: s.workspace_path.clone(),
                });
            }
        }
        targets.sort_by(|a, b| a.name.cmp(&b.name));
        targets.push(WorkspaceOverride {
            name: DEFAULT_WORKSPACE_NAME.to_owned(),
            path: None,
        });
        targets
    }
}
