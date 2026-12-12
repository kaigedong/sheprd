//! The "Share this session" modal dialog: lets an owner configure read-only
//! sharing defaults (history boundary, tool opt-in, expiry, trusted relay),
//! inspect the exact host-side guest preview, mint a one-time HTTPS fragment
//! invitation link, and stop active shares.
//!
//! For remote hosts, the dialog first probes the remote host's own
//! `sheprd-remote-control` daemon over SSH (delegating the share to run on the
//! remote host), and automatically falls back to hosting the share through this
//! computer's daemon attached read-only to the remote chat when the remote host
//! cannot host it. All daemon and SSH calls run on the background executor.
// i18n: migrated

mod card;
mod expiry;
pub(crate) mod host;
mod mode;
#[cfg(feature = "integration-test")]
pub(crate) mod native;
pub(in crate::remote) mod render;

pub(crate) use host::pane_key;

use super::supervisor::{Client, Health, Lease, Supervisor};
use crate::{SheprdWindow, chat, menu::Page};
use gpui::{ClipboardItem, Context, KeyDownEvent, Modifiers, ScrollHandle, Task, Window};
use host::{Delegation, RemoteTarget};
use sheprd_chat_protocol::EndpointId;
use sheprd_client::ConnectTarget;
use sheprd_remote_control::control::{
    Request, Response,
    sharing::{
        HostRequest, HostResponse, ShareCard, ShareCreated, ShareHistory, ShareMode, SharePreview,
        ShareSource, ShareSummary, listening_relays as status_relays,
    },
};
use std::{
    collections::{BTreeMap, btree_map::Entry},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use uuid::Uuid;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum PreviewState {
    Loading,
    Ready(SharePreview),
    Failed(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum BusyState {
    Idle,
    Creating,
    Stopping,
}

/// Which daemon owns a specific entry in [`ShareDialog::active`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ShareOwner {
    Local,
    Delegated,
}

/// Which daemon hosts this share.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum ShareBackend {
    /// Local chat hosted by this machine's daemon.
    Local,
    /// Checking whether the remote host's own daemon can host the share.
    Probing { host_name: String },
    /// Delegated to the remote host's own daemon over SSH.
    Delegated {
        host_name: String,
        connect: ConnectTarget,
        remote_pane: String,
        endpoint: EndpointId,
    },
    /// Fallback: hosted by this machine's daemon attached read-only to the
    /// remote chat.
    Relayed {
        host_name: String,
        source: ShareSource,
    },
    /// Remote host could not host the share and local relay fallback does not
    /// support this transport.
    Unsupported { host_name: String },
}

/// State of the open Share this session dialog. Dropping it cancels any
/// in-flight probe, preview, or action tasks without touching active shares.
pub(crate) struct ShareDialog {
    pub(super) share_key: String,
    pub(super) agent: String,
    pub(super) backend: ShareBackend,
    pub(super) enabled: bool,
    pub(super) mode: ShareMode,
    pub(super) history: ShareHistory,
    pub(super) include_tools: bool,
    /// The link-preview card the owner picked; none by default.
    pub(super) card: ShareCard,
    /// The current preview's card, decoded once off the UI thread.
    pub(super) card_image: Option<Arc<gpui::Image>>,
    /// The card asked for when the shown link was created.
    pub(super) created_card: ShareCard,
    pub(super) lifetime_secs: u64,
    /// Whether the owner chose to set the length with the stepper.
    pub(super) custom_lifetime: bool,
    pub(super) relays: Vec<String>,
    pub(super) selected_relay: usize,
    /// Advertised static snapshot max duration (seconds) per relay URL.
    pub(super) relay_static_max: BTreeMap<String, Option<u32>>,
    pub(super) preview: PreviewState,
    pub(super) active: Vec<ShareSummary>,
    active_owners: BTreeMap<Uuid, ShareOwner>,
    pub(super) created: Option<ShareCreated>,
    pub(super) copied: bool,
    pub(super) busy: BusyState,
    pub(super) error: Option<String>,
    pub(super) preview_scroll: ScrollHandle,
    client: Option<Client>,
    host_run: host::Run,
    cancelled: Arc<AtomicBool>,
    _lease: Option<Lease>,
    _probe_task: Option<Task<()>>,
    _relay_info_task: Option<Task<()>>,
    _list_task: Option<Task<()>>,
    _preview_task: Option<Task<()>>,
    _action_task: Option<Task<()>>,
}

impl ShareDialog {
    fn can_create(&self) -> bool {
        let non_empty_snapshot = self.mode != ShareMode::Static
            || !matches!(&self.preview, PreviewState::Ready(preview) if preview.entries.is_empty());
        self.enabled
            && self.busy == BusyState::Idle
            && self.mode_ready()
            && non_empty_snapshot
            && self.card_ready()
            && !self.relays.is_empty()
            && !matches!(
                self.backend,
                ShareBackend::Probing { .. } | ShareBackend::Unsupported { .. }
            )
    }

    pub(super) fn selected_relay(&self) -> Option<&str> {
        self.relays.get(self.selected_relay).map(String::as_str)
    }

    pub(crate) fn close(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self._lease = None;
        self._probe_task = None;
        self._relay_info_task = None;
        self._list_task = None;
        self._preview_task = None;
        self._action_task = None;
    }
}

impl Drop for ShareDialog {
    fn drop(&mut self) {
        self.close();
    }
}

fn listening_relays(health: &Health) -> Vec<String> {
    let Health::Running(status) = health else {
        return Vec::new();
    };
    status_relays(status)
}

impl SheprdWindow {
    /// Opens the Share this session dialog for a local `pane_id`, unless
    /// another modal page already holds the window.
    pub(crate) fn open_share_session(
        &mut self,
        pane_id: String,
        agent: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.open_share_session_with(pane_id, agent, None, host::run, window, cx)
    }

    /// Opens the Share this session dialog for any attached chat `target`
    /// (local or on a connected remote host).
    pub(crate) fn open_share_session_for(
        &mut self,
        target: &chat::Target,
        agent: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let remote = self.remote_share_target(target);
        self.open_share_session_with(target.pane_id.clone(), agent, remote, host::run, window, cx)
    }

    pub(super) fn open_share_session_with(
        &mut self,
        pane_id: String,
        agent: String,
        remote: Option<RemoteTarget>,
        host_run: host::Run,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.menu.page.is_some() || !self.open_menu(window, cx) {
            return false;
        }
        let client = Supervisor::client(cx);
        let cancelled = Arc::new(AtomicBool::new(false));
        let health = Supervisor::health(cx);
        let (share_key, backend, enabled, relays, relay_static_max) = match &remote {
            Some(remote) => (
                remote.share_key.clone(),
                ShareBackend::Probing {
                    host_name: remote.host_name.clone(),
                },
                true,
                Vec::new(),
                BTreeMap::new(),
            ),
            None => (
                pane_id.clone(),
                ShareBackend::Local,
                self.config.remote.enabled,
                listening_relays(&health),
                mode::seed_static_max(&health),
            ),
        };
        self.menu.remote_share = Some(ShareDialog {
            share_key,
            agent,
            backend,
            enabled,
            mode: ShareMode::Live,
            // D5 deliberate defaults: FromNow, tool text excluded, 1 hour,
            // and the transcript card: a link always asks for an image.
            history: ShareHistory::FromNow,
            include_tools: false,
            card: ShareCard::Transcript,
            card_image: None,
            created_card: ShareCard::None,
            lifetime_secs: 60 * 60,
            custom_lifetime: false,
            relays,
            selected_relay: 0,
            relay_static_max,
            preview: PreviewState::Loading,
            active: Vec::new(),
            active_owners: BTreeMap::new(),
            created: None,
            copied: false,
            busy: BusyState::Idle,
            error: None,
            preview_scroll: ScrollHandle::new(),
            client,
            host_run,
            cancelled,
            _lease: Supervisor::lease(cx),
            _probe_task: None,
            _relay_info_task: None,
            _list_task: None,
            _preview_task: None,
            _action_task: None,
        });
        self.menu.page = Some(Page::ShareSession);
        if let Some(remote) = remote {
            self.probe_remote_share(remote, cx);
        } else if enabled {
            self.refresh_share_list(cx);
            self.refresh_share_preview(cx);
            self.probe_selected_relay_static_max(cx);
        }
        cx.notify();
        true
    }

    fn probe_remote_share(&mut self, remote: RemoteTarget, cx: &mut Context<Self>) {
        let local_enabled = self.config.remote.enabled;
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        let host_run = dialog.host_run;
        let local_client = local_enabled.then(|| dialog.client.clone()).flatten();
        let cancelled = Arc::clone(&dialog.cancelled);
        let history = dialog.history;
        let include_tools = dialog.include_tools;
        let connect = remote.connect.clone();
        let request = HostRequest::Probe {
            pane: remote.remote_pane.clone(),
            endpoint: Some(remote.endpoint.clone()),
            history,
            include_tools,
        };
        let executor = cx.background_executor().clone();
        dialog._probe_task = Some(cx.spawn(async move |this, cx| {
            let answer = executor
                .spawn(async move { host_run(&connect, &request, &cancelled) })
                .await;
            let local_shares = match local_client {
                Some(client) => match client.request(Request::ShareList).await {
                    Ok(Response::Shares { shares }) => shares
                        .into_iter()
                        .filter(|share| share.pane == remote.share_key)
                        .collect(),
                    _ => Vec::new(),
                },
                None => Vec::new(),
            };
            let decision = host::decide(answer);
            let _ = this.update(cx, |view, cx| {
                let fallback_enabled = view.config.remote.enabled;
                let fallback_health = Supervisor::health(cx);
                let fallback_relays = listening_relays(&fallback_health);
                let Some(dialog) = view.menu.remote_share.as_mut() else {
                    return;
                };
                if dialog.share_key != remote.share_key {
                    return;
                }
                match decision {
                    Delegation::UseHost {
                        relays,
                        relay_static_max,
                        active,
                        preview,
                    } => {
                        dialog.backend = ShareBackend::Delegated {
                            host_name: remote.host_name,
                            connect: remote.connect,
                            remote_pane: remote.remote_pane,
                            endpoint: remote.endpoint,
                        };
                        dialog.enabled = true;
                        dialog.relay_static_max =
                            mode::delegated_static_max(&relays, relay_static_max);
                        dialog.relays = relays;
                        dialog.selected_relay = 0;
                        dialog.clamp_lifetime();
                        dialog.active.clear();
                        dialog.active_owners.clear();
                        for share in active {
                            dialog
                                .active_owners
                                .insert(share.share, ShareOwner::Delegated);
                            dialog.active.push(share);
                        }
                        for share in local_shares {
                            if let Entry::Vacant(slot) = dialog.active_owners.entry(share.share) {
                                slot.insert(ShareOwner::Local);
                                dialog.active.push(share);
                            }
                        }
                        let shared = !dialog.active.is_empty();
                        dialog.preview = preview;
                        dialog.card_image = None;
                        Supervisor::set_pane_shared(cx, &remote.share_key, shared);
                    }
                    Delegation::Fallback => match remote.fallback {
                        Some(source) => {
                            dialog.backend = ShareBackend::Relayed {
                                host_name: remote.host_name,
                                source,
                            };
                            dialog.enabled = fallback_enabled;
                            dialog.relays = fallback_relays;
                            dialog.relay_static_max = mode::seed_static_max(&fallback_health);
                            dialog.selected_relay = 0;
                            if fallback_enabled {
                                view.refresh_share_list(cx);
                                view.refresh_share_preview(cx);
                                view.probe_selected_relay_static_max(cx);
                            }
                        }
                        None => {
                            dialog.backend = ShareBackend::Unsupported {
                                host_name: remote.host_name.clone(),
                            };
                            dialog.enabled = true;
                            dialog.relays.clear();
                            dialog.preview = PreviewState::Failed(crate::i18n::fl!(
                                "remote-share-host-unsupported",
                                host = remote.host_name
                            ));
                        }
                    },
                }
                cx.notify();
            });
        }));
    }

    pub(crate) fn share_session_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.prevent_default();
        if event.keystroke.modifiers != Modifiers::default() {
            return;
        }
        let Some(dialog) = &self.menu.remote_share else {
            return;
        };
        match event.keystroke.key.as_str() {
            "escape" => self.dismiss_menu(window, cx),
            "enter"
                if matches!(
                    dialog.backend,
                    ShareBackend::Probing { .. } | ShareBackend::Unsupported { .. }
                ) =>
            {
                self.dismiss_menu(window, cx)
            }
            "enter" if !dialog.enabled => self.open_remote_dialog_settings(window, cx),
            "enter" if !self.menu.opened_without_user_gesture => self.create_share_link(cx),
            _ => {}
        }
    }

    pub(super) fn set_share_history(&mut self, history: ShareHistory, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        if dialog.history == history {
            return;
        }
        dialog.history = history;
        dialog.error = None;
        self.refresh_share_preview(cx);
        cx.notify();
    }

    pub(super) fn set_share_tools(&mut self, include_tools: bool, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        if dialog.include_tools == include_tools {
            return;
        }
        dialog.include_tools = include_tools;
        dialog.error = None;
        self.refresh_share_preview(cx);
        cx.notify();
    }

    pub(super) fn cycle_share_relay(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        if dialog.relays.len() > 1 {
            dialog.selected_relay = (dialog.selected_relay + 1) % dialog.relays.len();
            let redraw_card = dialog.clamp_lifetime() && dialog.card != ShareCard::None;
            self.probe_selected_relay_static_max(cx);
            if redraw_card {
                self.refresh_share_preview(cx);
            }
            cx.notify();
        }
    }

    pub(super) fn refresh_share_list(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        if !matches!(
            dialog.backend,
            ShareBackend::Local | ShareBackend::Relayed { .. }
        ) {
            return;
        }
        let Some(client) = dialog.client.clone() else {
            return;
        };
        let share_key = dialog.share_key.clone();
        dialog._list_task = Some(cx.spawn(async move |this, cx| {
            let result = client.request(Request::ShareList).await;
            let _ = this.update(cx, |view, cx| {
                let Some(dialog) = view.menu.remote_share.as_mut() else {
                    return;
                };
                if dialog.share_key != share_key {
                    return;
                }
                if let Ok(Response::Shares { shares }) = result {
                    dialog.active.retain(|entry| {
                        dialog.active_owners.get(&entry.share) == Some(&ShareOwner::Delegated)
                    });
                    dialog
                        .active_owners
                        .retain(|_, owner| *owner == ShareOwner::Delegated);
                    for share in shares.into_iter().filter(|share| share.pane == share_key) {
                        if let Entry::Vacant(slot) = dialog.active_owners.entry(share.share) {
                            slot.insert(ShareOwner::Local);
                            dialog.active.push(share);
                        }
                    }
                    let active = !dialog.active.is_empty();
                    let need_probe = if dialog.relays.is_empty() {
                        let health = Supervisor::health(cx);
                        dialog.relays = listening_relays(&health);
                        dialog
                            .relay_static_max
                            .extend(mode::seed_static_max(&health));
                        !dialog.relays.is_empty()
                    } else {
                        false
                    };
                    Supervisor::set_pane_shared(cx, &share_key, active);
                    if need_probe {
                        view.probe_selected_relay_static_max(cx);
                    }
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn refresh_share_preview(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        let share_key = dialog.share_key.clone();
        let mode = dialog.mode;
        let history = dialog.history;
        let include_tools = dialog.include_tools;
        let card = dialog.card;
        // A card says when the link expires; only then does the lifetime
        // change the preview.
        let lifetime_secs = (card != ShareCard::None).then_some(dialog.lifetime_secs);
        let executor = cx.background_executor().clone();
        match &dialog.backend {
            ShareBackend::Probing { .. } | ShareBackend::Unsupported { .. } => return,
            ShareBackend::Delegated {
                connect,
                remote_pane,
                endpoint,
                ..
            } => {
                let connect = connect.clone();
                let host_run = dialog.host_run;
                let cancelled = Arc::clone(&dialog.cancelled);
                let request = HostRequest::Preview {
                    pane: remote_pane.clone(),
                    endpoint: Some(endpoint.clone()),
                    mode,
                    history,
                    include_tools,
                    card,
                    lifetime_secs,
                };
                dialog.preview = PreviewState::Loading;
                dialog.card_image = None;
                dialog._preview_task = Some(cx.spawn(async move |this, cx| {
                    let (result, image) = executor
                        .spawn(async move {
                            let result = host_run(&connect, &request, &cancelled);
                            let image = match &result {
                                Ok(Some(HostResponse::Preview(preview))) => card::decode(preview),
                                _ => None,
                            };
                            (result, image)
                        })
                        .await;
                    let _ = this.update(cx, |view, cx| {
                        let Some(dialog) = view.menu.remote_share.as_mut() else {
                            return;
                        };
                        if dialog.share_key != share_key
                            || dialog.mode != mode
                            || dialog.history != history
                            || dialog.include_tools != include_tools
                            || dialog.card != card
                            || (card != ShareCard::None
                                && Some(dialog.lifetime_secs) != lifetime_secs)
                        {
                            return;
                        }
                        dialog.card_image = image;
                        dialog.preview = match result {
                            Ok(Some(HostResponse::Preview(preview))) => {
                                PreviewState::Ready(preview)
                            }
                            Ok(Some(HostResponse::Error(error))) => {
                                PreviewState::Failed(error.message)
                            }
                            Ok(None) => {
                                PreviewState::Failed(crate::i18n::fl!("remote-share-unavailable"))
                            }
                            Ok(_) => {
                                PreviewState::Failed(crate::remote::Error::Unexpected.to_string())
                            }
                            Err(error) => PreviewState::Failed(error.to_string()),
                        };
                        cx.notify();
                    });
                }));
                return;
            }
            ShareBackend::Local | ShareBackend::Relayed { .. } => {}
        }
        let Some(client) = dialog.client.clone() else {
            dialog.preview = PreviewState::Failed(crate::i18n::fl!("remote-share-unavailable"));
            return;
        };
        let source = match &dialog.backend {
            ShareBackend::Relayed { source, .. } => Some(source.clone()),
            _ => None,
        };
        dialog.preview = PreviewState::Loading;
        dialog.card_image = None;
        dialog._preview_task = Some(cx.spawn(async move |this, cx| {
            let result = client
                .request(Request::SharePreview {
                    pane: share_key.clone(),
                    mode,
                    history,
                    include_tools,
                    card,
                    lifetime_secs,
                    endpoint: None,
                    source,
                })
                .await;
            let (result, image) = executor
                .spawn(async move {
                    let image = match &result {
                        Ok(Response::SharePreview(preview)) => card::decode(preview),
                        _ => None,
                    };
                    (result, image)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                let Some(dialog) = view.menu.remote_share.as_mut() else {
                    return;
                };
                if dialog.share_key != share_key
                    || dialog.mode != mode
                    || dialog.history != history
                    || dialog.include_tools != include_tools
                    || dialog.card != card
                    || (card != ShareCard::None && Some(dialog.lifetime_secs) != lifetime_secs)
                {
                    return;
                }
                dialog.card_image = image;
                dialog.preview = match result {
                    Ok(Response::SharePreview(preview)) => PreviewState::Ready(preview),
                    Ok(_) => PreviewState::Failed(crate::remote::Error::Unexpected.to_string()),
                    Err(error) => PreviewState::Failed(error.to_string()),
                };
                cx.notify();
            });
        }));
    }

    pub(super) fn create_share_link(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        if !dialog.can_create() {
            return;
        }
        let share_key = dialog.share_key.clone();
        let mode = dialog.mode;
        let history = dialog.history;
        let include_tools = dialog.include_tools;
        let card = dialog.card;
        // The host publishes exactly the card it previewed, named here.
        let card_token = match &dialog.preview {
            PreviewState::Ready(preview) => preview
                .card
                .as_ref()
                .map(|card| card.token.clone())
                .filter(|token| !token.is_empty()),
            _ => None,
        };
        // What was asked of the host: a card only with its previewed image.
        let sent_card = if card_token.is_some() {
            card
        } else {
            ShareCard::None
        };
        let lifetime_secs = dialog.lifetime_secs;
        let relay = dialog.selected_relay().map(str::to_owned);
        match &dialog.backend {
            ShareBackend::Probing { .. } | ShareBackend::Unsupported { .. } => return,
            ShareBackend::Delegated {
                connect,
                remote_pane,
                endpoint,
                ..
            } => {
                let connect = connect.clone();
                let host_run = dialog.host_run;
                let cancelled = Arc::clone(&dialog.cancelled);
                let request = HostRequest::Create {
                    pane: remote_pane.clone(),
                    endpoint: Some(endpoint.clone()),
                    mode,
                    history,
                    include_tools,
                    card,
                    card_token,
                    lifetime_secs,
                    relay,
                };
                let executor = cx.background_executor().clone();
                dialog.busy = BusyState::Creating;
                dialog.error = None;
                dialog.copied = false;
                dialog._action_task = Some(cx.spawn(async move |this, cx| {
                    let result = executor
                        .spawn(async move { host_run(&connect, &request, &cancelled) })
                        .await;
                    let _ = this.update(cx, |view, cx| {
                        let Some(dialog) = view.menu.remote_share.as_mut() else {
                            return;
                        };
                        if dialog.share_key != share_key {
                            return;
                        }
                        dialog.busy = BusyState::Idle;
                        match result {
                            Ok(Some(HostResponse::Created(created))) => {
                                dialog
                                    .active_owners
                                    .insert(created.share.share, ShareOwner::Delegated);
                                dialog.active.push(created.share.clone());
                                dialog.created = Some(created);
                                dialog.created_card = sent_card;
                                Supervisor::set_pane_shared(cx, &share_key, true);
                            }
                            Ok(Some(HostResponse::Error(error))) => {
                                dialog.error = Some(error.message);
                            }
                            Ok(None) => {
                                dialog.error = Some(crate::i18n::fl!("remote-share-unavailable"));
                            }
                            Ok(_) => {
                                dialog.error = Some(crate::remote::Error::Unexpected.to_string());
                            }
                            Err(error) => {
                                dialog.error = Some(error.to_string());
                            }
                        }
                        cx.notify();
                    });
                }));
                cx.notify();
                return;
            }
            ShareBackend::Local | ShareBackend::Relayed { .. } => {}
        }
        let Some(client) = dialog.client.clone() else {
            dialog.error = Some(crate::i18n::fl!("remote-share-unavailable"));
            cx.notify();
            return;
        };
        let source = match &dialog.backend {
            ShareBackend::Relayed { source, .. } => Some(source.clone()),
            _ => None,
        };
        dialog.busy = BusyState::Creating;
        dialog.error = None;
        dialog.copied = false;
        dialog._action_task = Some(cx.spawn(async move |this, cx| {
            let result = client
                .request(Request::ShareCreate {
                    pane: share_key.clone(),
                    mode,
                    history,
                    include_tools,
                    card,
                    card_token,
                    lifetime_secs,
                    relay,
                    endpoint: None,
                    source,
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                let Some(dialog) = view.menu.remote_share.as_mut() else {
                    return;
                };
                if dialog.share_key != share_key {
                    return;
                }
                dialog.busy = BusyState::Idle;
                match result {
                    Ok(Response::ShareCreated(created)) => {
                        dialog
                            .active_owners
                            .insert(created.share.share, ShareOwner::Local);
                        dialog.active.push(created.share.clone());
                        dialog.created = Some(created);
                        dialog.created_card = sent_card;
                        Supervisor::set_pane_shared(cx, &share_key, true);
                    }
                    Ok(_) => {
                        dialog.error = Some(crate::remote::Error::Unexpected.to_string());
                    }
                    Err(error) => {
                        dialog.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn copy_share_link(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        if let Some(created) = &dialog.created {
            crate::window::clipboard::write::write_item(
                ClipboardItem::new_string(created.link.expose().to_owned()),
                cx,
            );
            dialog.copied = true;
            cx.notify();
        }
    }

    pub(super) fn stop_share(&mut self, share: Uuid, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        if dialog.busy != BusyState::Idle {
            return;
        }
        let share_key = dialog.share_key.clone();
        let owner = dialog.active_owners.get(&share).copied().unwrap_or(
            if matches!(dialog.backend, ShareBackend::Delegated { .. }) {
                ShareOwner::Delegated
            } else {
                ShareOwner::Local
            },
        );
        if owner == ShareOwner::Delegated
            && let ShareBackend::Delegated { connect, .. } = &dialog.backend
        {
            let connect = connect.clone();
            let host_run = dialog.host_run;
            let cancelled = Arc::clone(&dialog.cancelled);
            let request = HostRequest::Revoke { share, grant: None };
            let executor = cx.background_executor().clone();
            dialog.busy = BusyState::Stopping;
            dialog.error = None;
            dialog._action_task = Some(cx.spawn(async move |this, cx| {
                let result = executor
                    .spawn(async move { host_run(&connect, &request, &cancelled) })
                    .await;
                let _ = this.update(cx, |view, cx| {
                    let Some(dialog) = view.menu.remote_share.as_mut() else {
                        return;
                    };
                    if dialog.share_key != share_key {
                        return;
                    }
                    dialog.busy = BusyState::Idle;
                    match result {
                        Ok(Some(HostResponse::Done)) => {
                            finish_stop(dialog, share, cx);
                        }
                        Ok(Some(HostResponse::Error(error))) => {
                            dialog.error = Some(error.message);
                        }
                        Ok(None) => {
                            dialog.error = Some(crate::i18n::fl!("remote-share-unavailable"));
                        }
                        Ok(_) => {
                            dialog.error = Some(crate::remote::Error::Unexpected.to_string());
                        }
                        Err(error) => {
                            dialog.error = Some(error.to_string());
                        }
                    }
                    cx.notify();
                });
            }));
            cx.notify();
            return;
        }
        let Some(client) = dialog.client.clone() else {
            return;
        };
        dialog.busy = BusyState::Stopping;
        dialog.error = None;
        dialog._action_task = Some(cx.spawn(async move |this, cx| {
            let result = client
                .request(Request::ShareRevoke { share, grant: None })
                .await;
            let _ = this.update(cx, |view, cx| {
                let Some(dialog) = view.menu.remote_share.as_mut() else {
                    return;
                };
                if dialog.share_key != share_key {
                    return;
                }
                dialog.busy = BusyState::Idle;
                match result {
                    Ok(Response::Done) => {
                        finish_stop(dialog, share, cx);
                    }
                    Ok(_) => {
                        dialog.error = Some(crate::remote::Error::Unexpected.to_string());
                    }
                    Err(error) => {
                        dialog.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}

fn finish_stop(dialog: &mut ShareDialog, share: Uuid, cx: &mut Context<SheprdWindow>) {
    dialog.active.retain(|entry| entry.share != share);
    dialog.active_owners.remove(&share);
    let share_key = dialog.share_key.clone();
    let still_active = !dialog.active.is_empty();
    if dialog
        .created
        .as_ref()
        .is_some_and(|created| created.share.share == share)
    {
        dialog.created = None;
        dialog.copied = false;
    }
    Supervisor::set_pane_shared(cx, &share_key, still_active);
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod static_tests;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
