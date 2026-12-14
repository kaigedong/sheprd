//! GUI-owned endpoint catalog and connection lifetimes. Each attempt has its own
//! inbox, so retired workers can never publish into a replacement connection.
// i18n: migrated
use super::{
    LiveState, SheprdWindow, WheelAccumulator, connection::ConnectionBridge,
    state::ConnectionStatus,
};
use crate::i18n::fl;
use gpui::Context;
use sheprd_client::{
    ClientHandle, ConnectOptions, ConnectTarget, SshFailure, TailscaleCheck, VersionMismatch,
};
#[cfg(test)]
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

mod catalog;
mod config_reload;
mod follow;
mod online;
mod order;
pub(crate) mod origin;
mod polling;
mod release;
pub(crate) mod routes;
mod selection;
mod status;
mod tailscale;
mod wake;

pub(super) use catalog::Catalog;
/// Direction along a navigation trail or MRU cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Back,
    Forward,
}
pub(super) use release::{Release, ReleasePhase};
use tailscale::PendingCheck;
pub(super) use wake::WakeClock;
pub(crate) use wake::watch_network;

pub(super) const LOCAL: &str = "local";
/// Saved SSH endpoints are keyed `ssh:<profile-id>`, so no catalog ID can
/// collide with `LOCAL`.
const SAVED_PREFIX: &str = "ssh:";
/// Saved WSL distributions are keyed `wsl:<distribution>`; a distribution is
/// saved at most once.
pub(crate) const WSL_PREFIX: &str = "wsl:";

/// The catalog profile ID behind a saved SSH endpoint's ID, which is what the
/// `herdr machine` commands and per-device credentials are keyed by.
pub(crate) fn saved_profile_id(endpoint_id: &str) -> Option<&str> {
    endpoint_id
        .strip_prefix(SAVED_PREFIX)
        .filter(|id| sheprd_client::valid_profile_id(id))
}
const ACTIVATION_TIMEOUT: Duration = Duration::from_secs(5);
const STABLE_CONNECTION_PERIOD: Duration = Duration::from_secs(60);
/// Upstream rechecks failed SSH machines every 30 seconds, so authentication
/// repaired outside the app (a new master, a loaded key) is picked up promptly.
const MAX_RETRY_DELAY: Duration = Duration::from_secs(30);

/// How much of the window an update changes. Ordered, so several updates
/// combine into the widest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Redraw {
    #[default]
    None,
    /// Only the terminal surface: the sidebar keeps its last layout.
    Terminal,
    Window,
}

pub(super) struct Endpoint {
    pub id: String,
    pub label: String,
    pub connection: ConnectionBridge,
    pub enabled: bool,
    /// The target the saved entry named when this endpoint was last reconciled
    /// against it. Its own session may have been picked in the sessions list
    /// since, so a catalog change can only be told from such a pick by
    /// remembering what the catalog said.
    saved: Option<ConnectTarget>,
    /// Multi-route transport state for SSH hosts (saved, merged, fleet relay,
    /// and auto-discovered LAN/Tailscale routes with latency readings).
    pub(crate) routes: Option<routes::HostRoutes>,
    pub collapsed: bool,
    pub collapsed_repos: HashSet<String>,
    pub live: LiveState,
    /// Each tab's last frame before `live` moved on, for Go To's preview.
    pub(crate) last_seen: crate::palette::LastSeen,
    pub generation: u64,
    pub(crate) toasts: crate::notifications::Toasts,
    /// Derived from `live.snapshot`; refreshed by `sync_live` whenever `live` changes.
    pub(crate) config_diagnostic: crate::config_diagnostic::ConfigDiagnostic,
    /// The last refused handshake's update advice. Unlike `live`, it survives
    /// the retries that reset the bridge, until a handshake is accepted.
    pub(crate) version_mismatch: Option<VersionMismatch>,
    retry_at: Instant,
    /// The Tailscale check this host is waiting on. A retry replaces the failure
    /// that carried it while the check is still pending, so the state alone
    /// cannot be the source of what to show.
    tailscale: PendingCheck,
    attempts: u32,
    /// A sleep or network change this endpoint has not yet recovered from;
    /// see [`Self::recover`].
    recovery: Option<wake::Trigger>,
    online_since: Option<Instant>,
    /// Why the last connection ended, from the drop until a replacement has a
    /// snapshot. Each retry replaces `live`, so the outage outlives it here.
    outage: Option<String>,
    detached: bool,
    initial_surface: bool,
    /// When each correlated request ahead of activation was first seen
    /// waiting; see [`polling::holds_activation`].
    answer_clocks: Vec<(String, Instant)>,
    /// A `server.reload_config` waiting for this connection's surface; see
    /// [`Self::reload_config`]. It outlives a reconnection, since a dropped
    /// link can come back to the same daemon process.
    config_reload_pending: bool,
    /// A focus asked for on this host since the window last looked; see
    /// [`SheprdWindow::follow_focus`].
    focus_requested: bool,
    /// When the window last stopped showing this host.
    left_at: Option<Instant>,
    sounds: crate::sound::Policy,
    /// What this host's own daemon last reported of its checkouts' pull
    /// requests, as copied into the store; `None` while none is shown and
    /// this computer looks them up itself.
    pub(crate) reported_prs: Option<crate::remote::host_pull_requests::apply::Shown>,
}

impl Endpoint {
    /// Whether connecting may start Herdr 1 on this computer. Choosing tmux
    /// only joins a running one, unless the app saved tabs here in Herdr 1's
    /// workspaces: they keep their backend, so a reboot must not hide them.
    pub(crate) fn starts_herdr(
        &self,
        backend: crate::config::TerminalBackend,
        cx: &gpui::App,
    ) -> bool {
        backend != crate::config::TerminalBackend::Tmux
            || cx
                .try_global::<crate::browser::Store>()
                .is_some_and(|store| store.holds_herdr_tabs(&crate::browser::scope(self)))
    }

    pub fn surface_requested(&self) -> bool {
        self.initial_surface
    }

    /// Test seam: marks the surface requested, as the handshake's reply does.
    #[cfg(test)]
    pub(crate) fn request_surface_for_test(&mut self) {
        self.initial_surface = true;
    }

    /// Trades this endpoint's connection, and its projection, for another
    /// client of the same daemon that said hello with an active surface, as
    /// an editor group's own connection does. The caller keeps the one this
    /// endpoint had.
    pub(crate) fn trade_connection(
        &mut self,
        connection: &mut ConnectionBridge,
        live: &mut LiveState,
    ) {
        std::mem::swap(&mut self.connection, connection);
        std::mem::swap(&mut self.live, live);
        self.sync_live();
        self.initial_surface = true;
    }

    /// Refreshes state derived from `live` after it is replaced.
    pub(crate) fn sync_live(&mut self) {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if let Some(warning) = self.live.local_peer_warning.take() {
            self.toasts.receive([warning.notice(Instant::now())]);
        }
        self.config_diagnostic.sync(
            self.live
                .snapshot
                .as_deref()
                .and_then(|snapshot| snapshot.config_diagnostic.as_deref()),
        );
    }
    pub fn new(id: String, label: String, target: ConnectTarget, enabled: bool) -> Self {
        let routes = match &target {
            ConnectTarget::Ssh { target, .. } => Some(routes::HostRoutes::new(target)),
            _ => None,
        };
        Self {
            id,
            label,
            connection: ConnectionBridge::new(target),
            enabled,
            saved: None,
            routes,
            collapsed: false,
            collapsed_repos: HashSet::new(),
            live: LiveState::default(),
            last_seen: Default::default(),
            generation: 0,
            toasts: Default::default(),
            config_diagnostic: Default::default(),
            version_mismatch: None,
            retry_at: Instant::now(),
            tailscale: PendingCheck::default(),
            attempts: 0,
            recovery: None,
            online_since: None,
            outage: None,
            detached: false,
            initial_surface: false,
            answer_clocks: Vec::new(),
            config_reload_pending: false,
            focus_requested: false,
            left_at: None,
            sounds: Default::default(),
            reported_prs: None,
        }
    }

    /// Keeps a test fixture's endpoint from dialing its made-up target, whose
    /// failure would otherwise drop the window back to Local at a moment that
    /// depends on the machine's speed.
    #[cfg(test)]
    pub(crate) fn never_connect(&mut self) {
        self.retry_at = Instant::now() + Duration::from_secs(3600);
    }

    fn stop(&mut self) {
        self.toasts.entries.clear();
        self.connection.detach(false);
        self.initial_surface = false;
        self.answer_clocks.clear();
        self.focus_requested = false;
        self.online_since = None;
        self.generation += 1;
        self.live = self.connection.take_update().unwrap_or_default();
        self.sync_live();
    }

    /// The SSH target and session this device was saved with. The sessions list
    /// may have pointed the live connection at another of the host's sessions,
    /// so whatever speaks for the saved device (duplicate checks, the device's
    /// own menu) reads this instead. One never reconciled against the catalog
    /// has only its live target to go on.
    pub(crate) fn saved_ssh(&self) -> Option<(&str, &str)> {
        match self.saved_target() {
            ConnectTarget::Ssh { target, session } => Some((target, session)),
            _ => None,
        }
    }

    /// The target this device was saved with, SSH or WSL alike; see
    /// [`Self::saved_ssh`].
    pub(crate) fn saved_target(&self) -> &ConnectTarget {
        self.saved.as_ref().unwrap_or(&self.connection.target)
    }

    /// Point this endpoint at another target, retiring the old transport. The
    /// endpoint keeps its identity, label, and sidebar state; nothing the old
    /// connection produced survives it.
    fn retarget(&mut self, target: ConnectTarget) {
        self.stop();
        self.outage = None;
        let notifier = self.connection.notifier();
        self.connection = ConnectionBridge::new(target);
        if let Some(notifier) = notifier {
            self.connection.set_notifier(notifier);
        }
        self.detached = false;
        self.attempts = 0;
        self.version_mismatch = None;
        // A check belongs to the connection that printed it, and the address
        // only authorises that one.
        self.tailscale.clear();
        // The replacement transport has produced no state of its own yet.
        self.live = LiveState::default();
        self.sync_live();
    }

    fn connect(&mut self, options: ConnectOptions, active: bool) {
        if self.suspended() {
            return;
        }
        self.stop();
        self.detached = false;
        self.initial_surface = active;
        self.attempts = self.attempts.saturating_add(1);
        self.connection.reconnect(options, false, active);
        self.live = self.connection.take_update().unwrap_or_default();
        self.sync_live();
        self.toasts.receive(self.live.notifications.drain(..));
        // Remember the check for as long as it is pending. A retry empties the
        // live error for a moment, and the typed failure never fills on the
        // transport path at all, so what the window shows would otherwise be
        // whatever the last attempt happened to hold.
        self.observe_tailscale();
        self.retry_at = Instant::now() + self.retry_delay();
    }

    fn poll(&mut self, now: Instant) -> Redraw {
        let mut changed = Redraw::None;
        if let Some(mut state) = self.connection.take_update() {
            changed = if self.live.only_surface_changed(&state) {
                Redraw::Terminal
            } else {
                Redraw::Window
            };
            if state.notifications_lost
                || !state.status.is_connected()
                || self
                    .live
                    .snapshot
                    .as_ref()
                    .zip(state.snapshot.as_ref())
                    .is_some_and(|(old, new)| old.boot_id != new.boot_id)
            {
                self.toasts.entries.clear();
            }
            self.toasts.receive(state.notifications.drain(..));
            if state.version_mismatch.is_some() {
                self.version_mismatch = state.version_mismatch.clone();
            } else if state.status.is_connected() {
                self.version_mismatch = None;
            }
            // The worker stops the handle before its disconnect state reaches
            // the inbox, so a drop already seen learns its reason here.
            if self.connection.handle.is_none()
                && self.outage.is_some()
                && !state.status.is_connected()
            {
                if let Some(error) = &state.error {
                    self.outage = Some(error.clone());
                }
                let needs_user = |live: &LiveState| {
                    live.ssh_failure
                        .as_ref()
                        .is_some_and(SshFailure::needs_user)
                };
                if needs_user(&state) && !needs_user(&self.live) {
                    self.retry_at = self.retry_at.max(now + MAX_RETRY_DELAY);
                }
            }
            self.last_seen.observe(
                (self.live.snapshot.as_deref(), self.live.surface.as_ref()),
                (state.snapshot.as_deref(), state.surface.as_ref()),
                crate::palette::unix_now(),
            );
            self.observe_focus(&state, now);
            if state.status.is_connected() {
                // A host that connected is no longer waiting on anything: the
                // address a check named has done its work.
                self.tailscale.clear();
            }
            // What Git found for its folders is the window's, not the
            // connection's, and lasts until the window asks again.
            state.folder_checkouts = std::mem::take(&mut self.live.folder_checkouts);
            self.live = state;
            self.sync_live();
            if !self.live.status.is_connected() {
                self.observe_tailscale();
            }
        }
        if self
            .connection
            .handle
            .as_ref()
            .is_some_and(ClientHandle::is_disconnected)
        {
            self.connection.handle = None;
            // A host that refused for a reason only the user can fix is not
            // redialled every few seconds meanwhile.
            let delay = if self
                .live
                .ssh_failure
                .as_ref()
                .is_some_and(SshFailure::needs_user)
            {
                MAX_RETRY_DELAY
            } else {
                self.retry_delay()
            };
            self.retry_at = now + delay;
            self.outage = Some(
                self.live
                    .error
                    .clone()
                    .unwrap_or_else(|| fl!("endpoint-connection-lost")),
            );
            self.handle_route_failure(now);
            changed = Redraw::Window;
        }
        if let Some(trigger) = self.recovery
            && self.recover(trigger, now)
        {
            self.recovery = None;
        }
        if self.connection.handle.is_some()
            && self.live.status.is_connected()
            && self.live.snapshot.is_some()
        {
            self.outage = None;
            let since = self.online_since.get_or_insert(now);
            if now.duration_since(*since) >= STABLE_CONNECTION_PERIOD {
                self.attempts = 0;
            }
        } else {
            self.online_since = None;
        }
        changed
    }

    /// After a sleep or a network change, once this poll has taken what the
    /// worker reported. A live link is asked to prove itself, which a healthy
    /// one does in a round trip; a changed path does nothing more, since such
    /// reports also come for changes no connection minds.
    ///
    /// After a sleep or a network coming back, failures before it, often from
    /// dark wakes with no network, say nothing about the network now, so the
    /// backoff starts over. A remote attempt still dialing was started with
    /// no usable path and may hang until its timeout, so it is abandoned and
    /// dialed again, unless the worker has reported it up since the update
    /// was taken. A dropped endpoint is dialed at once, except one refused
    /// for a reason only the user can fix. Detached and disabled endpoints
    /// stay as they are.
    ///
    /// Returns false, to be called again next poll, when the worker's report
    /// cannot be read without blocking.
    fn recover(&mut self, trigger: wake::Trigger, now: Instant) -> bool {
        let thorough = trigger >= wake::Trigger::NetworkRestored;
        let networked = self.connection.target.is_remote()
            && !matches!(self.connection.target, ConnectTarget::Wsl { .. });
        if thorough
            && networked
            && self.connection.handle.is_some()
            && !self.live.status.is_connected()
        {
            match self.connection.reports_connected() {
                None => return false,
                Some(true) => {}
                Some(false) => {
                    if let Some(handle) = self.connection.handle.take() {
                        handle.disconnect();
                    }
                }
            }
        }
        if thorough {
            self.attempts = 0;
        }
        match &self.connection.handle {
            Some(handle) => handle.check_liveness(trigger.suspicion()),
            None if thorough
                && !self
                    .live
                    .ssh_failure
                    .as_ref()
                    .is_some_and(SshFailure::needs_user) =>
            {
                self.retry_at = self.retry_at.min(now);
            }
            None => {}
        }
        true
    }

    /// When the current connection came up with a snapshot, while it is up.
    /// Each reconnection gives a new instant.
    pub(crate) fn online_since(&self) -> Option<Instant> {
        self.online_since
    }

    /// Why the endpoint is reconnecting, while it is.
    pub(crate) fn outage(&self) -> Option<&str> {
        self.outage.as_deref()
    }

    /// The Tailscale check this host is waiting on, and the address that
    /// answers it. Every surface that offers the address reads this, so the
    /// status bar, the prompt, and the dialog agree on what is pending.
    pub(crate) fn tailscale_check(&self) -> Option<&TailscaleCheck> {
        self.tailscale.pending(&self.live)
    }

    /// Keep the remembered check up to date with what the last attempt said.
    pub(crate) fn observe_tailscale(&mut self) {
        self.tailscale.observe(&self.live, self.outage.as_deref());
    }

    /// Doubles from half a second to [`MAX_RETRY_DELAY`].
    fn base_retry_delay(&self) -> Duration {
        Duration::from_millis(500u64 << self.attempts.min(8)).min(MAX_RETRY_DELAY)
    }

    /// After the first attempt each host takes up to a quarter off the base
    /// delay, so hosts that dropped together do not all dial on one frame.
    fn retry_delay(&self) -> Duration {
        let delay = self.base_retry_delay();
        let share = (self.attempts > 0).then(|| crate::stagger::share(&(&self.id, self.attempts)));
        delay - delay.mul_f32(share.unwrap_or(0.) / 4.)
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.stop();
    }
}

impl SheprdWindow {
    /// Move every matching live target in this window away from a session that
    /// the user confirmed for deletion. This retires transports without I/O on
    /// the UI thread. The caller reconnects the selected endpoint if it moved.
    pub(super) fn retarget_session_for_deletion(&mut self, target: &ConnectTarget) -> bool {
        let mut selected_changed = false;
        for (index, endpoint) in self.endpoints.iter_mut().enumerate() {
            let replacement = match target {
                ConnectTarget::Session {
                    name,
                    development: false,
                } if name != "default"
                    && index == 0
                    && target.socket_path().ok().is_some_and(|path| {
                        endpoint.connection.target.socket_path().ok() == Some(path)
                    }) =>
                {
                    Some(ConnectTarget::Session {
                        name: "default".into(),
                        development: false,
                    })
                }
                _ if target
                    .remote_session()
                    .is_some_and(|session| session != "default")
                    && endpoint.connection.target == *target =>
                {
                    target.remote_host().map(|host| host.target("default"))
                }
                _ => None,
            };
            if let Some(replacement) = replacement {
                endpoint.retarget(replacement);
                selected_changed |= index == self.selected_endpoint;
            }
        }
        selected_changed
    }

    pub(super) fn reconnect(&mut self, cx: &mut Context<Self>) {
        let index = self.selected_endpoint;
        if !self.endpoints[index].enabled {
            return;
        }
        self.install_warning_shown = false;
        self.version_notice_shown = false;
        #[cfg(feature = "container")]
        crate::container::lifecycle::resume(&self.endpoints[index].connection.target);
        self.endpoints[index].attempts = 0;
        self.endpoints[index].connection.start_local_herdr =
            self.endpoints[index].starts_herdr(self.config.terminal_backend, cx);
        self.endpoints[index].connect(self.options, index == 0);
        // The host's herdr-core is asked again too: one found missing is
        // otherwise never dialed until an install from this app, so a core
        // the user installed there another way would stay unseen.
        if self.endpoints[index].connection.target.is_remote() {
            let host =
                crate::core_terminals::Host::of(&crate::browser::scope(&self.endpoints[index]));
            self.core_installed(&host);
        }
        self.reset_selected(cx);
    }

    /// The user says the check they were asked to answer in a browser is done.
    /// Its address is retired first: the retry below reads back the sentence this
    /// endpoint still holds, and a spent address coming back is a prompt nobody
    /// can close. Dialling now, rather than at the end of the delay a refusal only
    /// the user can answer waits for, is the other half.
    pub(super) fn finish_tailscale(&mut self, cx: &mut Context<Self>) {
        let endpoint = &mut self.endpoints[self.selected_endpoint];
        endpoint.tailscale.retire(&endpoint.live);
        self.reconnect(cx);
    }

    pub(super) fn detach_endpoint(&mut self, cx: &mut Context<Self>) {
        let endpoint = &mut self.endpoints[self.selected_endpoint];
        endpoint.stop();
        endpoint.outage = None;
        endpoint.detached = true;
        // Retries stop here, so no connection will ever finish this check.
        endpoint.tailscale.clear();
        endpoint.live.status = ConnectionStatus::Detached;
        if let Ok(mut state) = endpoint.connection.inbox.lock() {
            *state = endpoint.live.clone();
        }
        self.reset_selected(cx);
    }

    pub(super) fn reset_selected(&mut self, cx: &mut Context<Self>) {
        self.cancel_recent_navigation();
        if let Some(transfer) = &self.file_transfer {
            transfer.cancel();
        }
        for image in &self.pending_images {
            image.cancel();
        }
        self.clear_pending_input();
        self.menu.close_standalone_worktree();
        self.menu.reset();
        self.selection_epoch += 1;
        self.discard_composition(cx);
        let endpoint = &self.endpoints[self.selected_endpoint];
        self.selected_generation = endpoint.generation;
        self.live = endpoint.live.clone();
        if !endpoint.initial_surface {
            self.live.invalidate_surface();
        }
        // Another connection's picture is not this one's, so a detach or a
        // retarget starts from an empty terminal area. A reconnect after a drop
        // keeps the last picture, dimmed, until the new connection's arrives.
        if endpoint.outage.is_none() {
            self.presentation.clear();
        }
        self.selection = None;
        self.terminal_mouse = None;
        self.pressed_terminal_link = None;
        self.flash = None;
        self.local_error = None;
        self.last_queued_options = None;
        self.sent_focus = None;
        self.wheel = WheelAccumulator::default();
        self.activation_deadline = (self.selected_endpoint != 0 && !endpoint.detached)
            .then(|| Instant::now() + ACTIVATION_TIMEOUT);
        self.pending_navigation = None;
        self.pending_toast = None;
    }
}

// The fixtures drive the real client over bound Unix sockets and POSIX processes.
#[cfg(all(test, unix))]
mod lifecycle_tests;

#[cfg(test)]
mod tests;
