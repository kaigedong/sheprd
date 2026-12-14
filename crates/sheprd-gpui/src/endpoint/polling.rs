//! The window's periodic endpoint work: draining each connection, activating
//! the selected surface, and probing sessions.
use super::{ACTIVATION_TIMEOUT, LOCAL, Redraw};
use crate::{
    SheprdWindow,
    avatars::Checkout,
    i18n::{Localize, fl},
    notification_mutes::{Daemon, Mutes},
    state::{Answer, DialogResponse},
};
use gpui::{ClipboardItem, Context};
use sheprd_client::{ConnectTarget, RemoteHost};
use std::time::Instant;

/// The correlated requests, such as a worktree being created or removed,
/// that still wait on the daemon's answer, by request ID.
fn waiting_requests(live: &crate::state::LiveState) -> impl Iterator<Item = &str> {
    [
        &live.dialog_response,
        &live.worktree_response,
        &live.script_response,
        &live.editor_response,
        &live.cleanup_response,
        &live.creation_response,
    ]
    .into_iter()
    .flatten()
    .filter(|(_, answer)| answer.is_none())
    .map(|(id, _)| id.as_str())
}

/// Whether a correlated request still waits on the daemon's answer.
#[cfg(all(test, unix))]
pub(super) fn awaits_answer(live: &crate::state::LiveState) -> bool {
    waiting_requests(live).next().is_some()
}

/// Whether the requests `waiting` hold activation back at `now`: each only as
/// long as the client itself waits for its answer, timed from when that
/// request was first seen. A slot that keeps reading as waiting, such as a
/// dialog's once its answer was delivered and nothing took it, must not keep
/// input blocked past that, and a new request always gets its own full time.
/// `clocks` holds one entry per waiting request, at most one per slot.
pub(super) fn holds_activation<'a>(
    clocks: &mut Vec<(String, Instant)>,
    waiting: impl IntoIterator<Item = &'a str>,
    now: Instant,
) -> bool {
    let waiting: Vec<&str> = waiting.into_iter().collect();
    clocks.retain(|(id, _)| waiting.contains(&id.as_str()));
    for id in waiting {
        if !clocks.iter().any(|(known, _)| known == id) {
            clocks.push((id.to_owned(), now));
        }
    }
    clocks
        .iter()
        .any(|(_, since)| now.duration_since(*since) < sheprd_client::COMMAND_TIMEOUT)
}

impl super::Endpoint {
    /// Whether this endpoint is allowed to connect: enabled, not detached by
    /// the user, and not suspended.
    pub(crate) fn active(&self) -> bool {
        self.enabled && !self.detached && !self.suspended()
    }
}

impl SheprdWindow {
    /// `request`'s answer in `answer`'s slot once it has arrived, cleared
    /// from the selected connection's mailbox too so later updates do not
    /// keep copying it.
    pub(crate) fn take_answer(&mut self, answer: Answer, request: &str) -> Option<DialogResponse> {
        let result = self.live.take_answer(answer, request)?;
        self.endpoints[self.selected_endpoint]
            .connection
            .retire_answer(answer, request);
        Some(result)
    }

    /// Writes OSC 52 payloads, forwarded by Herdr or read by a herdr-core
    /// terminal's emulator, to the pasteboard and reports
    /// the copy the way a local selection does. Returns whether anything was
    /// written, so the window repaints for the flash.
    pub(crate) fn apply_clipboard_writes(
        &mut self,
        writes: impl IntoIterator<Item = String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut writes = writes.into_iter().peekable();
        if writes.peek().is_none() {
            return false;
        }
        for text in writes {
            crate::window::clipboard::write::write_item(ClipboardItem::new_string(text), cx);
        }
        if self.config.clipboard_toast.enabled {
            self.show_flash(crate::window::Flash::success(fl!("endpoint-copied")), cx);
        }
        true
    }

    pub(crate) fn poll_endpoints(&mut self, cx: &mut Context<Self>) {
        if self.recover_connections(
            Instant::now(),
            std::time::SystemTime::now(),
            super::wake::network_changes(),
        ) {
            self.refresh_routes_after_network_change(Instant::now());
        }
        // Record the focused target the user last saw before a newer snapshot
        // can replace it; input held across a gap may only go there.
        self.flush_pending_input(cx);
        if let Some(error) = self.catalog.poll_write() {
            crate::storage_warning::warn_storage_failure("Save host selection", &error); // i18n: data
            self.local_error = Some(fl!(
                "endpoint-save-selection-failed",
                error = error.localize()
            ));
            cx.notify();
        }
        if let Some(result) = self.catalog.poll() {
            match result {
                Ok(update) => {
                    self.catalog.accept(&update);
                    #[cfg(feature = "cloud")]
                    self.reconcile_devices(update.hosts, update.wsl, update.cloud, cx);
                    #[cfg(not(feature = "cloud"))]
                    self.reconcile_devices(update.hosts, update.wsl, cx);
                }
                Err(error) => {
                    self.local_error =
                        Some(fl!("endpoint-catalog-failed", error = error.localize()));
                    cx.notify();
                }
            }
        }
        let mut changed = if self.poll_host_routes(Instant::now(), cx) {
            Redraw::Window
        } else {
            Redraw::None
        };
        // Whether the selected endpoint itself moved on. Only then does the
        // window take its state: another endpoint changing, or this one's
        // inbox being busy for a poll, must not replace what the window has
        // stamped since, such as the split drag request it is waiting on.
        let mut selected_changed = false;
        // OSC 52 writes are drained per endpoint so they are written once and
        // never linger in a live state that a later poll would re-read.
        let mut clipboard_writes = std::collections::VecDeque::new();
        // A device removed from the catalog is never followed again, so its
        // avatar reads stop here rather than dialing a deleted host.
        if let Some(avatars) = &mut self.avatars {
            let endpoints = &self.endpoints;
            avatars.keep_links(|id| endpoints.iter().any(|endpoint| endpoint.id == id));
        }
        let quiet = self.config.notifications.quiet();
        for (index, endpoint) in self.endpoints.iter_mut().enumerate() {
            let updated = endpoint.poll(Instant::now());
            // Nothing to keep current, or to silence, while nothing is muted.
            let muted = Mutes::any(cx)
                .and(endpoint.live.latest_snapshot())
                .filter(|_| endpoint.live.status.is_connected())
                .cloned()
                .map(|snapshot| (Daemon::of(endpoint), snapshot));
            // Only a change touches the global, which every window observes.
            if updated == Redraw::Window
                && let Some((daemon, snapshot)) = &muted
            {
                let now = std::time::SystemTime::now();
                if Mutes::any(cx).is_some_and(|mutes| !mutes.current(daemon, snapshot, now)) {
                    Mutes::update(cx, |mutes| mutes.reconcile(daemon, snapshot, now));
                }
            }
            clipboard_writes.append(&mut endpoint.live.clipboard_writes);
            // Bells are a presentation effect: only the selected endpoint's
            // ring, as the TUI drops them from inactive endpoints.
            let bells = std::mem::take(&mut endpoint.live.bells);
            let host_muted = Mutes::any(cx).is_some_and(|mutes| mutes.host(&endpoint.id));
            if index == self.selected_endpoint && !quiet && !host_muted {
                self.bell.queue(bells);
            }
            selected_changed |= index == self.selected_endpoint && updated != Redraw::None;
            let silenced = Mutes::any(cx)
                .map(|mutes| match &muted {
                    Some((daemon, snapshot)) => mutes.silenced(daemon, snapshot),
                    None => mutes.silenced_offline(&endpoint.id),
                })
                .unwrap_or_default();
            self.sound.poll(
                &mut endpoint.sounds,
                &mut endpoint.live,
                index == self.selected_endpoint && self.active,
                Instant::now(),
                |event| {
                    quiet
                        || silenced.notice(
                            event.workspace_id.as_deref(),
                            event.tab_id.as_deref(),
                            event.pane_id.as_deref(),
                        )
                },
            );
            changed = changed.max(updated);
            // An SSH device's avatar reads follow its connection, before any
            // request below, so a reconnection's first snapshot asks again.
            if let (Some(avatars), ConnectTarget::Ssh { target, .. }) =
                (&mut self.avatars, &endpoint.connection.target)
            {
                avatars.follow(&endpoint.id, target, endpoint.online_since());
            }
            // Remote cwd strings must never be resolved against this machine's
            // Git repos; `Checkout::of` reads a saved SSH device's over SSH.
            // A failed read is asked again once due, even on an idle host that
            // sends no new snapshot.
            let now = Instant::now();
            if endpoint.online_since().is_some()
                && let (Some(avatars), Some(session)) = (&mut self.avatars, endpoint.live.session())
                && (updated == Redraw::Window
                    || matches!(&endpoint.connection.target,
                        ConnectTarget::Ssh { target, .. } if avatars.retry_due(target, now)))
            {
                let target = &endpoint.connection.target;
                for workspace in &session.workspaces {
                    if let Some(checkout) = Checkout::of(index == 0, target, workspace) {
                        avatars.request(checkout, now);
                    }
                }
                if let ConnectTarget::Ssh { target: host, .. } = target {
                    avatars.forget_unlisted(host, |dir| {
                        session.workspaces.iter().any(|workspace| {
                            matches!(
                                Checkout::of(index == 0, target, workspace),
                                Some(Checkout::Ssh { dir: listed, .. }) if listed == dir
                            )
                        })
                    });
                }
            }
            // A join-only probe cannot tell a stopped Herdr from an absent one.
            // Choosing Herdr again authorizes the normal local startup probe.
            // tmux keeps saved Herdr 1 tabs on their backend, which may
            // start it too, as after a reboot.
            let starts_herdr = endpoint.starts_herdr(self.config.terminal_backend, cx);
            let start_requested = !endpoint.connection.start_local_herdr
                && !endpoint.connection.target.is_remote()
                && (self.config.terminal_backend == crate::config::TerminalBackend::Herdr
                    || self.config.terminal_backend == crate::config::TerminalBackend::Tmux
                        && starts_herdr);
            if endpoint.enabled
                && !endpoint.detached
                && !endpoint.suspended()
                // The core fallback owns this host now. Retrying an absent
                // Herdr 1 resets the window and drops its working core view.
                // An explicit reconnect can probe a newly installed Herdr 1.
                && (!endpoint.live.missing_installation || start_requested)
                && endpoint.connection.handle.is_none()
                && Instant::now() >= endpoint.retry_at
            {
                endpoint.connection.start_local_herdr = starts_herdr;
                endpoint.connect(self.options, index == 0 && self.selected_endpoint == 0);
                selected_changed |= index == self.selected_endpoint;
                changed = Redraw::Window;
            }
            // Only a requested surface flushes, which in practice is the
            // selected endpoint's, so its error is the one the window shows.
            if let Err(error) = endpoint.flush_config_reload()
                && index == self.selected_endpoint
            {
                self.local_error = Some(fl!(
                    "endpoint-reload-config-failed",
                    error = error.localize()
                ));
            }
        }
        crate::palette::LastSeen::trim(
            self.endpoints
                .iter_mut()
                .map(|endpoint| &mut endpoint.last_seen),
        );
        if self.apply_clipboard_writes(clipboard_writes, cx) {
            changed = Redraw::Window;
        }
        self.restore_selection(cx);
        if self.tick_toasts(
            self.menu.page.is_some() || self.toasts_hidden,
            Instant::now(),
            cx,
        ) {
            changed = Redraw::Window;
        }
        let endpoint = &mut self.endpoints[self.selected_endpoint];
        if self.selected_generation != endpoint.generation {
            // Keep the install instructions or host/route menu open if a
            // background retry or route upgrade replaces the connection.
            let kept_page = matches!(
                self.menu.page,
                Some(
                    crate::menu::Page::Install
                        | crate::menu::Page::Host
                        | crate::menu::Page::DeviceRoute
                )
            )
            .then_some(self.menu.page)
            .flatten();
            let kept_host = matches!(
                kept_page,
                Some(crate::menu::Page::Host | crate::menu::Page::DeviceRoute)
            )
            .then(|| self.menu.host.take())
            .flatten();
            let kept_anchor = kept_host.as_ref().map(|_| self.menu.anchor);
            self.reset_selected(cx);
            if let Some(page) = kept_page {
                self.menu.page = Some(page);
            }
            if let Some(host) = kept_host {
                self.menu.host = Some(host);
            }
            if let Some(anchor) = kept_anchor {
                self.menu.anchor = anchor;
            }
        }
        let endpoint = &mut self.endpoints[self.selected_endpoint];
        if selected_changed {
            self.live = endpoint.live.clone();
            if !self.live.status.is_connected() {
                self.local_error = None;
            }
        }
        if endpoint.outage().is_some() {
            self.presentation.hold();
        } else {
            self.presentation.resume();
        }
        // Activation is timed from the snapshot it needs. An endpoint that is
        // down or still handshaking is retried in place, never given up for Local.
        // The handle stops before the disconnect state reaches the inbox, so
        // `live` can still hold the lost connection's snapshot for a poll; the
        // outage is recorded as soon as the stop is seen.
        // Herdr 1 grants one API command per connection, so an activation
        // queued behind `worktree.create` or `worktree.remove` cannot be
        // answered until Git finishes. Its clock starts once nothing correlated
        // is ahead, or once the client would have ended a request ahead of it.
        // A remote's own activation is held the same way until its surface is
        // ready: over a slow link the resize ahead of it, its answer, and the
        // first full frame after it can take longer than the activation's
        // time, and giving it up then dropped a healthy host for Local
        // (#1037). It still ends: a dead link is reported as an outage by its
        // health pings, an answer that refuses it fails it at once, and its
        // clock runs out with the client's own request time. Local keeps its
        // quick reconnect.
        let activating = (self.selected_endpoint != 0)
            .then_some(self.live.activation.as_ref())
            .flatten()
            .filter(|activation| !activation.failed && !activation.request.is_empty())
            .map(|activation| activation.request.as_str());
        let held = holds_activation(
            &mut endpoint.answer_clocks,
            waiting_requests(&self.live).chain(activating),
            Instant::now(),
        );
        if (self.live.snapshot.is_none() || endpoint.outage().is_some() || held)
            && let Some(deadline) = &mut self.activation_deadline
        {
            *deadline = Instant::now() + ACTIVATION_TIMEOUT;
        }
        self.pending_releases
            .retain_mut(|release| !release.resolved());
        if !endpoint.initial_surface
            && self.pending_releases.is_empty()
            && let (Some(handle), Some(snapshot)) =
                (&endpoint.connection.handle, &endpoint.live.snapshot)
            && let Ok(mut state) = endpoint.connection.inbox.try_lock()
        {
            let result = handle
                .resize(&snapshot.boot_id, self.options)
                .and_then(|()| handle.set_surface_active(&snapshot.boot_id, true));
            match result {
                Ok(request) => {
                    state.invalidate_surface();
                    state.activation = Some(crate::state::SurfaceActivation {
                        request,
                        boot: snapshot.boot_id.clone(),
                        revision: None,
                        failed: false,
                        focus: None,
                        active: true,
                    });
                    state.dirty = true;
                    endpoint.initial_surface = true;
                    self.live = state.clone();
                    self.live.folder_checkouts = endpoint.live.folder_checkouts.clone();
                    // take_update already moved this response out of the inbox.
                    // Installing an activation fence must not discard that delivery.
                    self.live.dialog_response = endpoint.live.dialog_response.clone();
                    self.live.worktree_response = endpoint.live.worktree_response.clone();
                    self.activation_deadline = Some(Instant::now() + ACTIVATION_TIMEOUT);
                    self.last_queued_options = Some(self.options);
                    self.sent_focus = None;
                }
                Err(error) => {
                    self.local_error =
                        Some(fl!("endpoint-activate-failed", error = error.localize()));
                    self.activation_deadline = Some(Instant::now());
                }
            }
            changed = Redraw::Window;
        }
        self.recent_activation_started();
        // Held input precedes any deferred navigation.
        self.flush_pending_input(cx);
        if self.navigation_ready() {
            self.activation_deadline = None;
            if let Some(id) = self.pending_toast {
                self.navigate_toast(id, cx);
            } else if let Some(target) = self.pending_navigation.take() {
                let queued = self.dispatch_navigation(target.as_deref(), cx);
                self.recent_navigation_dispatched(&target, queued);
            }
        } else if self
            .activation_deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
            || self.live.activation.as_ref().is_some_and(|a| a.failed)
        {
            let device = self.endpoints[self.selected_endpoint].label.clone();
            tracing::warn!(
                category = "surface_activation",
                local = self.selected_endpoint == 0,
                failed = self.live.activation.as_ref().is_some_and(|a| a.failed),
                "Surface activation unanswered; reconnecting"
            );
            let error = match &self.live.error {
                Some(reason) => fl!(
                    "endpoint-activation-failed-because",
                    device = device,
                    reason = reason.clone()
                ),
                None => fl!("endpoint-activation-failed", device = device),
            };
            if self.selected_endpoint != 0 {
                self.switch_endpoint(LOCAL, cx);
            } else {
                // Recover Local with a fresh active handshake, even if the
                // previous surface lane or its acknowledgement was unavailable.
                self.reconnect(cx);
            }
            self.local_error = Some(error);
            changed = Redraw::Window;
        }
        // Every snapshot, activation, or endpoint change redraws the window,
        // so the order only needs a look then, not every frame.
        if changed == Redraw::Window {
            self.observe_recent_panes(cx);
            self.observe_nav_history(None, cx);
        }
        self.sync_server_keymap(cx);
        match changed {
            Redraw::None => {}
            Redraw::Terminal => self.redraw_terminal(cx),
            Redraw::Window => cx.notify(),
        }
    }

    /// Scan local sessions while the popup asks for them, and ask the saved
    /// devices for their own sessions on their own slower interval. Probing is
    /// I/O to the disk and to each host, so both run on workers and only this
    /// page starts one; results are cached between opens.
    pub(crate) fn poll_sessions(&mut self, cx: &mut Context<Self>) {
        let development = self.local_development();
        let open = self.menu.page == Some(crate::menu::Page::Devices)
            && self.menu.unfolded_device.is_some();
        let now = Instant::now();
        let targets = self.probe_targets();
        self.sessions.devices.forget_replaced(&targets);
        // Hold the catalog steady through the mutation and its successful exit
        // animation. Workers stay bounded; finished answers wait in their inbox.
        if self.sessions.mutation.is_some() {
            if open && self.sessions.departure.is_some() {
                cx.notify();
            }
            return;
        }
        // New answers add or take away rows under the unfolded device; the
        // keys stay on the row they were on, not on its old place.
        // Only the unfolded device shows its sessions, so only it is asked.
        let unfolded = self.menu.unfolded_device.clone().filter(|_| open);
        let local = unfolded.as_deref() == Some(self.endpoints[0].id.as_str());
        let changed = self.keep_picker_selection(|this| {
            let scanned = this.sessions.poll(development, local, now);
            let wanted = unfolded.as_deref().filter(|_| !local);
            this.sessions.devices.poll(&targets, wanted, now) || scanned
        });
        if changed {
            cx.notify();
        }
    }

    /// The devices this window may ask for their sessions: every enabled saved
    /// device on an SSH host or in a WSL distribution. One the user disabled is
    /// never dialled, and the local endpoint has no host to ask.
    pub(crate) fn probe_targets(&self) -> Vec<(String, RemoteHost)> {
        self.endpoints
            .iter()
            .skip(1)
            .filter(|endpoint| endpoint.enabled)
            .filter_map(|endpoint| {
                Some((
                    endpoint.id.clone(),
                    endpoint.connection.target.remote_host()?,
                ))
            })
            .collect()
    }
}
