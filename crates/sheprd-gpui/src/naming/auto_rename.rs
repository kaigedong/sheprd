//! `[chat] auto_rename_spaces`: automatically renames an unnamed space in the
//! background once an attached agent chat completes a round trip and has
//! enough context to choose a meaningful name.
//!
//! Naming runs through [`super::work::ask_for_space_name`] (the space's kind
//! of agent in a standalone background process reading a bounded
//! excerpt of the space's chat transcripts with the customizable
//! `space-name.md` prompt).
//! Nothing is ever sent to the user's ACP agent.
//!
//! If the first round trip does not yet hold enough context, the background
//! agent replies `NONE` ([`SpaceName::NotEnoughContext`]), and Sheprd waits
//! for the next completed round trip before trying again, up to
//! [`AUTO_RENAME_MAX_ROUND_TRIPS`] attempts total.
//!
//! A new worktree's space is named from its first prompt as that is sent
//! ([`SheprdWindow::note_prompt_name`]). That name only stands in until the
//! agent has answered, so such a space still counts as unnamed.
//!
//! Spaces that already have a custom name, spaces that already had completed
//! round trips when first observed, and spaces already settled are left alone.
//! Claims are shared across every window via [`AutoRenameClaims`] on
//! [`gpui::App`], so multiple windows watching the same space never start
//! duplicate requests, and a manual rename submitted in any window immediately
//! invalidates and cancels an in-flight background rename before the updated
//! daemon snapshot arrives.

use crate::naming::{Error, next_request, work};
use crate::{
    SheprdWindow,
    browser::{Scope, Store},
    chat::Surface,
    core_terminals::Host,
};
use gpui::{App, Context, Global};
use sheprd_chat_protocol::{
    excerpt,
    naming::{
        AUTO_RENAME_MAX_ROUND_TRIPS, AUTO_RENAME_MIN_ROUND_TRIPS, SpaceName, completed_round_trips,
    },
};
use sheprd_client::Method;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// Maximum chats read for a space's background naming excerpt.
const MAX_CHATS: usize = 4;

/// A space that automatic renaming tracks.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum SpaceKey {
    /// A Herdr 1 workspace on a specific daemon boot.
    Herdr {
        endpoint_id: String,
        boot_id: String,
        workspace_id: String,
    },
    /// A workspace the app keeps for Herdr 2 / tmux terminals.
    Kept { scope: Scope, workspace_id: String },
}

/// A space whose earlier naming attempt did not have enough context yet.
#[derive(Clone, Copy, Debug)]
struct Deferred {
    /// Wait until the space reaches at least this many completed round trips.
    next_round_trips: usize,
    /// Attempts completed so far (bounded by [`AUTO_RENAME_MAX_ROUND_TRIPS`]).
    attempts: usize,
}

/// Process-wide auto-rename claims shared across all windows in the app.
#[derive(Default)]
struct AutoRenameClaims {
    /// Active background jobs across all windows: `space -> (request, cancelled)`.
    active: HashMap<SpaceKey, (u64, Arc<AtomicBool>)>,
    /// Spaces waiting for another round trip after a `NONE` answer.
    deferred: HashMap<SpaceKey, Deferred>,
    /// Spaces finished across all windows (renamed, exhausted, errored, or manual).
    settled: HashSet<SpaceKey>,
    /// Spaces manually renamed in any window, even before Herdr 1's snapshot
    /// updates `custom_label`.
    manual: HashSet<SpaceKey>,
    /// Kept spaces Sheprd named from their first prompt, and that name. One
    /// still holding it may be renamed; any other name is the person's.
    from_prompt: HashMap<SpaceKey, String>,
}

impl Global for AutoRenameClaims {}

impl AutoRenameClaims {
    fn is_busy_or_settled(&self, key: &SpaceKey) -> bool {
        self.settled.contains(key) || self.manual.contains(key) || self.active.contains_key(key)
    }

    fn deferred_for(&self, key: &SpaceKey) -> Option<Deferred> {
        self.deferred.get(key).copied()
    }

    /// Claims `key` for `request`, returning `false` if another window already
    /// claimed, settled, or manually renamed it.
    fn try_claim(&mut self, key: SpaceKey, request: u64, cancelled: Arc<AtomicBool>) -> bool {
        if self.is_busy_or_settled(&key) {
            return false;
        }
        self.deferred.remove(&key);
        self.active.insert(key, (request, cancelled));
        true
    }

    /// Releases the active claim for `(key, request)` if still held by it.
    fn finish_active(&mut self, key: &SpaceKey, request: u64) {
        if self
            .active
            .get(key)
            .is_some_and(|(active_req, _)| *active_req == request)
        {
            self.active.remove(key);
        }
    }

    /// Marks `key` as finished across all windows (unless already manual).
    fn settle(&mut self, key: SpaceKey) {
        self.deferred.remove(&key);
        self.settled.insert(key);
    }

    /// Defers `key` until `next_round_trips` after `attempts` returned `NONE`.
    fn defer(&mut self, key: SpaceKey, next_round_trips: usize, attempts: usize) {
        if !self.manual.contains(&key) && !self.settled.contains(&key) {
            self.deferred.insert(
                key,
                Deferred {
                    next_round_trips,
                    attempts,
                },
            );
        }
    }

    /// Marks `key` as manually renamed and cancels any active background job
    /// for it across all windows.
    fn note_manual(&mut self, key: SpaceKey) {
        if let Some((_, cancelled)) = self.active.remove(&key) {
            cancelled.store(true, Ordering::Release);
        }
        self.deferred.remove(&key);
        self.from_prompt.remove(&key);
        self.settled.insert(key.clone());
        self.manual.insert(key);
    }

    /// Releases one window's cancelled in-flight job when the setting is turned
    /// off, keeping manual renames recorded.
    fn cancel_window_job(&mut self, key: &SpaceKey, request: u64) {
        if self
            .active
            .get(key)
            .is_some_and(|(active_req, _)| *active_req == request)
        {
            self.active.remove(key);
            if !self.manual.contains(key) {
                self.settled.remove(key);
                self.deferred.remove(key);
            }
        }
    }

    /// Drops stale active entries whose owning window closed, and prunes spaces
    /// confirmed gone from the same daemon boot or kept store.
    fn prune(&mut self, keep: impl Fn(&SpaceKey) -> bool) {
        self.active
            .retain(|key, (_, cancelled)| !cancelled.load(Ordering::Acquire) && keep(key));
        self.deferred
            .retain(|key, _| self.active.contains_key(key) || keep(key));
        self.settled
            .retain(|key| self.active.contains_key(key) || keep(key));
        self.manual.retain(|key| keep(key));
        self.from_prompt.retain(|key, _| keep(key));
    }
}

/// One background rename currently running in this window. Dropping it stops
/// its worker.
#[derive(Debug)]
struct InFlight {
    space: SpaceKey,
    request: u64,
    cancelled: Arc<AtomicBool>,
}

impl Drop for InFlight {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

#[cfg(test)]
pub(crate) type Runner =
    Arc<dyn Fn(Vec<(String, String)>, Arc<AtomicBool>) -> Result<SpaceName, Error> + Send + Sync>;

/// Per-window tracker for automatic space renaming.
#[derive(Default)]
pub(crate) struct AutoRename {
    /// Spaces already seen with an attached chat while the setting was on.
    seen: HashSet<SpaceKey>,
    /// Spaces this window has finished with (already named, pre-existing
    /// conversation, or settled), cached so settled spaces skip transcript scans.
    settled: HashSet<SpaceKey>,
    /// The single background rename currently running in this window, if any.
    in_flight: Option<InFlight>,
    #[cfg(test)]
    runner: Option<Runner>,
}

impl AutoRename {
    /// Stops any in-flight job in this window and clears local history so
    /// re-enabling starts fresh.
    fn reset(&mut self, cx: &mut App) {
        let cancelled_job = self.in_flight.take();
        let prev_settled = std::mem::take(&mut self.settled);
        let prev_seen = std::mem::take(&mut self.seen);
        if (cancelled_job.is_some() || !prev_settled.is_empty() || !prev_seen.is_empty())
            && cx.has_global::<AutoRenameClaims>()
        {
            let claims = cx.global_mut::<AutoRenameClaims>();
            if let Some(job) = &cancelled_job {
                claims.cancel_window_job(&job.space, job.request);
            }
            for key in prev_settled {
                if !claims.active.contains_key(&key) && !claims.manual.contains(&key) {
                    claims.settled.remove(&key);
                }
            }
            for key in prev_seen {
                if !claims.active.contains_key(&key) && !claims.manual.contains(&key) {
                    claims.deferred.remove(&key);
                }
            }
        }
        drop(cancelled_job);
    }

    #[cfg(test)]
    pub(crate) fn set_runner_for_test(&mut self, runner: Runner) {
        self.runner = Some(runner);
    }

    #[cfg(test)]
    pub(crate) fn is_running(&self) -> bool {
        self.in_flight.is_some()
    }
}

/// Pending unnamed, unsettled space gathered on the current tick before any
/// excerpt text is allocated.
struct PendingSpace {
    round_trips: usize,
    /// Minimum round trips needed before the next attempt, and attempts made so far.
    min_round_trips: usize,
    attempts: usize,
    /// Indices into `self.chats.panes()` for chats in this space.
    panes: Vec<usize>,
}

impl SheprdWindow {
    /// Records a manual Herdr 1 workspace rename as soon as its request is
    /// queued, before the daemon's updated snapshot arrives, so any in-flight
    /// automatic rename for that space is cancelled and cannot overwrite it.
    pub(crate) fn note_manual_herdr_rename(
        &mut self,
        endpoint_id: &str,
        boot_id: &str,
        workspace_id: &str,
        cx: &mut App,
    ) {
        self.note_manual_space_rename(
            SpaceKey::Herdr {
                endpoint_id: endpoint_id.to_owned(),
                boot_id: boot_id.to_owned(),
                workspace_id: workspace_id.to_owned(),
            },
            cx,
        );
    }

    /// Records a manual kept (Herdr 2 / tmux) workspace rename so any in-flight
    /// automatic rename for that space is cancelled immediately.
    pub(crate) fn note_manual_kept_rename(&mut self, scope: &Scope, id: &str, cx: &mut App) {
        self.note_manual_space_rename(
            SpaceKey::Kept {
                scope: scope.clone(),
                workspace_id: id.to_owned(),
            },
            cx,
        );
    }

    /// Records that a kept space was just named `label` from its first
    /// prompt, which automatic renaming may still replace.
    pub(crate) fn note_prompt_name(scope: &Scope, id: &str, label: &str, cx: &mut App) {
        cx.default_global::<AutoRenameClaims>().from_prompt.insert(
            SpaceKey::Kept {
                scope: scope.clone(),
                workspace_id: id.to_owned(),
            },
            label.to_owned(),
        );
    }

    fn note_manual_space_rename(&mut self, key: SpaceKey, cx: &mut App) {
        if self
            .auto_rename
            .in_flight
            .as_ref()
            .is_some_and(|job| job.space == key)
        {
            self.auto_rename.in_flight = None;
        }
        self.auto_rename.seen.insert(key.clone());
        self.auto_rename.settled.insert(key.clone());
        cx.default_global::<AutoRenameClaims>().note_manual(key);
    }

    /// Runs every tick after [`Self::poll_chats`]: tracks round trips in
    /// unnamed spaces and kicks off a background space rename once one reaches
    /// its next round-trip threshold (starting at 1, and retrying up to 3 when
    /// the background agent replies `NONE` for insufficient context).
    pub(crate) fn poll_auto_rename_spaces(&mut self, cx: &mut Context<Self>) {
        if !self.config.features.acp_chats || !self.config.chat.auto_rename_spaces {
            self.auto_rename.reset(cx);
            return;
        }
        self.prune_auto_rename(cx);
        let mut order: Vec<SpaceKey> = Vec::new();
        let mut by_space: HashMap<SpaceKey, PendingSpace> = HashMap::new();
        let mut newly_named: Vec<SpaceKey> = Vec::new();
        {
            let claims = cx.try_global::<AutoRenameClaims>();
            for (index, pane) in self.chats.panes().enumerate() {
                if !pane.attached() {
                    continue;
                }
                let Some((key, unnamed)) = self.auto_rename_space_of(&pane.target, cx) else {
                    continue;
                };
                if !unnamed {
                    if !self.auto_rename.settled.contains(&key) {
                        newly_named.push(key);
                    }
                    continue;
                }
                if self.auto_rename.settled.contains(&key)
                    || claims.is_some_and(|claims| claims.is_busy_or_settled(&key))
                {
                    continue;
                }
                let deferred = claims.and_then(|claims| claims.deferred_for(&key));
                let trips = completed_round_trips(pane.session.transcript());
                let entry = by_space.entry(key.clone()).or_insert_with(|| {
                    order.push(key);
                    PendingSpace {
                        round_trips: 0,
                        min_round_trips: deferred
                            .map_or(AUTO_RENAME_MIN_ROUND_TRIPS, |d| d.next_round_trips),
                        attempts: deferred.map_or(0, |d| d.attempts),
                        panes: Vec::new(),
                    }
                });
                entry.round_trips = entry.round_trips.saturating_add(trips);
                entry.panes.push(index);
            }
        }
        for key in newly_named {
            self.auto_rename.seen.insert(key.clone());
            self.auto_rename.settled.insert(key);
        }
        let mut due: Option<(SpaceKey, usize, usize, Vec<usize>)> = None;
        for key in order {
            let Some(chats) = by_space.remove(&key) else {
                continue;
            };
            let first_sight = self.auto_rename.seen.insert(key.clone());
            if first_sight
                && chats.attempts == 0
                && chats.round_trips >= AUTO_RENAME_MIN_ROUND_TRIPS
            {
                // Pre-existing conversation already past its first round trip: leave it alone.
                self.auto_rename.settled.insert(key);
                continue;
            }
            if due.is_none()
                && self.auto_rename.in_flight.is_none()
                && chats.attempts < AUTO_RENAME_MAX_ROUND_TRIPS
                && chats.round_trips >= chats.min_round_trips
            {
                due = Some((key, chats.round_trips, chats.attempts + 1, chats.panes));
            }
        }
        let Some((key, round_trips, attempt, pane_indices)) = due else {
            return;
        };
        // Only build bounded excerpts when a rename is actually due to run now.
        let mut excerpts = Vec::new();
        for (index, pane) in self.chats.panes().enumerate() {
            if excerpts.len() >= MAX_CHATS {
                break;
            }
            if !pane_indices.contains(&index) {
                continue;
            }
            let transcript = pane.session.transcript();
            let text = excerpt::transcript(transcript);
            if !text.is_empty() {
                excerpts.push((transcript.agent.clone(), text));
            }
        }
        if excerpts.is_empty() {
            return;
        }
        let reading = work::Reading {
            chats: excerpts,
            terminals: Vec::new(),
        };
        self.start_auto_rename(key, round_trips, attempt, reading, cx);
    }

    fn prune_auto_rename(&mut self, cx: &mut App) {
        let has_claims = cx.try_global::<AutoRenameClaims>().is_some();
        if self.auto_rename.seen.is_empty() && self.auto_rename.settled.is_empty() && !has_claims {
            return;
        }
        let selected = self
            .endpoints
            .get(self.selected_endpoint)
            .zip(self.live.snapshot.as_deref())
            .filter(|_| self.live.status.is_connected());
        let selected_endpoint_id = selected.map(|(endpoint, _)| endpoint.id.as_str());
        let selected_boot_id = selected.map(|(_, snapshot)| snapshot.boot_id.as_str());
        let selected_workspaces: Option<HashSet<&str>> = selected.map(|(_, snapshot)| {
            snapshot
                .workspaces
                .iter()
                .map(|w| w.workspace_id.as_str())
                .collect()
        });
        let kept_workspaces: Option<HashSet<(String, String)>> =
            cx.try_global::<Store>().map(|store| {
                store
                    .kept_ids()
                    .map(|(scope, id)| (scope.to_owned(), id.to_owned()))
                    .collect()
            });
        let keep_local = |key: &SpaceKey| match key {
            SpaceKey::Herdr {
                endpoint_id,
                boot_id,
                workspace_id,
            } => match (selected_endpoint_id, selected_boot_id, &selected_workspaces) {
                (Some(sel_ep), Some(sel_boot), Some(workspaces)) if sel_ep == endpoint_id => {
                    sel_boot == boot_id && workspaces.contains(workspace_id.as_str())
                }
                _ => true,
            },
            SpaceKey::Kept {
                scope,
                workspace_id,
            } => kept_workspaces.as_ref().is_some_and(|kept| {
                kept.contains(&(scope.as_str().to_owned(), workspace_id.clone()))
            }),
        };
        // Shared claims only prune a Herdr workspace when it is confirmed gone
        // from the exact same daemon boot: another window may be connected to a
        // different session (same endpoint_id, different boot_id).
        let keep_shared = |key: &SpaceKey| match key {
            SpaceKey::Herdr {
                endpoint_id,
                boot_id,
                workspace_id,
            } => match (selected_endpoint_id, selected_boot_id, &selected_workspaces) {
                (Some(sel_ep), Some(sel_boot), Some(workspaces))
                    if sel_ep == endpoint_id && sel_boot == boot_id =>
                {
                    workspaces.contains(workspace_id.as_str())
                }
                _ => true,
            },
            SpaceKey::Kept {
                scope,
                workspace_id,
            } => kept_workspaces.as_ref().is_some_and(|kept| {
                kept.contains(&(scope.as_str().to_owned(), workspace_id.clone()))
            }),
        };
        self.auto_rename.seen.retain(&keep_local);
        self.auto_rename.settled.retain(&keep_local);
        if cx.has_global::<AutoRenameClaims>() {
            cx.global_mut::<AutoRenameClaims>().prune(keep_shared);
        }
    }

    /// Resolves `target` to the space it belongs to and whether that space is
    /// still unnamed (neither manually named nor already auto-renamed).
    fn auto_rename_space_of(
        &self,
        target: &crate::chat::Target,
        cx: &App,
    ) -> Option<(SpaceKey, bool)> {
        match &target.surface {
            Surface::Herdr => {
                if !self.live.status.is_connected() {
                    return None;
                }
                let snapshot = self.live.snapshot.as_deref()?;
                let endpoint = self.endpoints.get(self.selected_endpoint)?;
                let pane = snapshot
                    .panes
                    .iter()
                    .find(|pane| pane.pane_id == target.pane_id)?;
                let workspace = snapshot
                    .workspaces
                    .iter()
                    .find(|workspace| workspace.workspace_id == pane.workspace_id)?;
                Some((
                    SpaceKey::Herdr {
                        endpoint_id: endpoint.id.clone(),
                        boot_id: snapshot.boot_id.clone(),
                        workspace_id: workspace.workspace_id.clone(),
                    },
                    !workspace.custom_label,
                ))
            }
            Surface::Core(terminal) => self.core_auto_rename_space(&Host::Local, terminal, cx),
            Surface::RemoteCore { host, terminal } => {
                self.core_auto_rename_space(host, terminal, cx)
            }
        }
    }

    fn core_auto_rename_space(
        &self,
        host: &Host,
        terminal: &sheprd_backend::TerminalId,
        cx: &App,
    ) -> Option<(SpaceKey, bool)> {
        let tab_id = self.core_terminals.tab_of_on(host, terminal)?;
        let store = cx.try_global::<Store>()?;
        let tab = store.get(tab_id)?;
        if let Some(kept) = store.kept_workspace(&tab.scope, &tab.workspace_id) {
            if crate::browser::is_herdr_app(&kept.id) {
                return None;
            }
            let key = SpaceKey::Kept {
                scope: tab.scope.clone(),
                workspace_id: kept.id.clone(),
            };
            let unnamed = !kept.custom || named_from_prompt(&key, &kept.label, cx);
            return Some((key, unnamed));
        }
        // Core tab sitting inside a Herdr 1 workspace on the selected host.
        if !self.live.status.is_connected() {
            return None;
        }
        let endpoint = self.endpoints.get(self.selected_endpoint)?;
        if crate::browser::scope(endpoint) != tab.scope {
            return None;
        }
        let snapshot = self.live.snapshot.as_deref()?;
        let workspace = snapshot
            .workspaces
            .iter()
            .find(|workspace| workspace.workspace_id == tab.workspace_id)?;
        Some((
            SpaceKey::Herdr {
                endpoint_id: endpoint.id.clone(),
                boot_id: snapshot.boot_id.clone(),
                workspace_id: workspace.workspace_id.clone(),
            },
            !workspace.custom_label,
        ))
    }

    fn start_auto_rename(
        &mut self,
        key: SpaceKey,
        attempted_trips: usize,
        attempt: usize,
        reading: work::Reading,
        cx: &mut Context<Self>,
    ) {
        let request = next_request();
        let cancelled = Arc::new(AtomicBool::new(false));
        let claimed = cx.default_global::<AutoRenameClaims>().try_claim(
            key.clone(),
            request,
            cancelled.clone(),
        );
        if !claimed {
            return;
        }
        self.auto_rename.in_flight = Some(InFlight {
            space: key.clone(),
            request,
            cancelled: cancelled.clone(),
        });
        let agent = reading
            .chats
            .first()
            .and_then(|(agent, _)| sheprd_client::one_shot::naming_agent(agent));
        #[cfg(test)]
        let runner = self.auto_rename.runner.clone();
        let work = cx.background_executor().spawn(async move {
            #[cfg(test)]
            if let Some(runner) = runner {
                return runner(reading.chats, cancelled);
            }
            work::ask_for_space_name(agent.ok_or(Error::Gone)?, reading, &cancelled)
        });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                this.finish_auto_rename(request, key, attempted_trips, attempt, answer, cx);
            });
        })
        .detach();
    }

    fn finish_auto_rename(
        &mut self,
        request: u64,
        key: SpaceKey,
        attempted_trips: usize,
        attempt: usize,
        answer: Result<SpaceName, Error>,
        cx: &mut Context<Self>,
    ) {
        let manually_renamed = if cx.has_global::<AutoRenameClaims>() {
            let claims = cx.global_mut::<AutoRenameClaims>();
            claims.finish_active(&key, request);
            claims.manual.contains(&key)
        } else {
            false
        };
        let current = self
            .auto_rename
            .in_flight
            .as_ref()
            .is_some_and(|job| job.request == request);
        if !current {
            return;
        }
        self.auto_rename.in_flight = None;
        if manually_renamed
            || !self.config.features.acp_chats
            || !self.config.chat.auto_rename_spaces
        {
            return;
        }
        let name = match answer {
            Ok(SpaceName::Name(name)) => name,
            Ok(SpaceName::NotEnoughContext) => {
                if attempt < AUTO_RENAME_MAX_ROUND_TRIPS {
                    let next = attempted_trips.saturating_add(1);
                    tracing::debug!(
                        attempt,
                        next_round_trips = next,
                        "Not enough context yet for automatic space rename; waiting for next turn"
                    );
                    cx.default_global::<AutoRenameClaims>()
                        .defer(key, next, attempt);
                } else {
                    tracing::info!(
                        attempts = attempt,
                        "Automatic space rename settled without enough context"
                    );
                    self.auto_rename.settled.insert(key.clone());
                    cx.default_global::<AutoRenameClaims>().settle(key);
                }
                return;
            }
            Ok(SpaceName::Empty) => {
                self.auto_rename.settled.insert(key.clone());
                cx.default_global::<AutoRenameClaims>().settle(key);
                return;
            }
            Err(error) => {
                tracing::info!(%error, "Automatic space rename skipped");
                self.auto_rename.settled.insert(key.clone());
                cx.default_global::<AutoRenameClaims>().settle(key);
                return;
            }
        };
        self.auto_rename.settled.insert(key.clone());
        cx.default_global::<AutoRenameClaims>().settle(key.clone());
        let label = name.trim();
        if label.is_empty() {
            return;
        }
        match &key {
            SpaceKey::Kept {
                scope,
                workspace_id,
            } => {
                let unnamed = cx.try_global::<Store>().is_some_and(|store| {
                    store.kept_workspace(scope, workspace_id).is_some_and(|w| {
                        (!w.custom || named_from_prompt(&key, &w.label, cx))
                            && !crate::browser::is_herdr_app(&w.id)
                    })
                });
                if !unnamed {
                    return;
                }
                if Store::update(cx, |store| store.rename_kept(scope, workspace_id, label)) {
                    self.refresh_core_session(cx);
                    cx.notify();
                }
            }
            SpaceKey::Herdr {
                endpoint_id,
                boot_id,
                workspace_id,
            } => {
                let Some(index) = self
                    .endpoints
                    .iter()
                    .position(|endpoint| endpoint.id == *endpoint_id)
                else {
                    return;
                };
                let live = if index == self.selected_endpoint {
                    &self.live
                } else {
                    &self.endpoints[index].live
                };
                if !live.status.is_connected() {
                    return;
                }
                let unnamed = live.snapshot.as_deref().is_some_and(|snapshot| {
                    snapshot.boot_id == *boot_id
                        && snapshot
                            .workspaces
                            .iter()
                            .any(|w| w.workspace_id == *workspace_id && !w.custom_label)
                });
                if !unnamed {
                    return;
                }
                let Some(handle) = self.endpoints[index].connection.handle.as_ref() else {
                    return;
                };
                let params = serde_json::json!({
                    "workspace_id": workspace_id,
                    "label": label,
                });
                if let Err(error) = handle.request(boot_id, Method::WorkspaceRename, params) {
                    tracing::info!(%error, "Automatic space rename request failed");
                }
            }
        }
    }
}

/// Whether kept space `key`, now called `label`, still holds the name Sheprd
/// gave it from its first prompt.
fn named_from_prompt(key: &SpaceKey, label: &str, cx: &App) -> bool {
    cx.try_global::<AutoRenameClaims>()
        .and_then(|claims| claims.from_prompt.get(key))
        .is_some_and(|given| given == label)
}
