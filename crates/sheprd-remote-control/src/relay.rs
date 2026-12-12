//! Listening on relays, so a paired phone reaches this computer from any
//! network (`docs/relay-plan.md`, Clients). For each relay in `[remote]
//! relays`, and each one Sheprd on another computer shared with this one
//! (`control::relays`), the daemon keeps one QUIC connection and listens
//! on its route,
//! naming the dial keys of its paired devices. Each dial runs the
//! end-to-end tunnel (`sheprd-tunnel`), admitting only a paired device's
//! tunnel key, then serves the same API over it, over the same TLS as on
//! the network with the certificate this computer presents for
//! `127.0.0.1`: the phone reaches it through a loopback proxy at
//! `https://127.0.0.1:PORT`, so its pinning, sign-in, and bearer tokens
//! work unchanged, and TLS adds a layer inside the tunnel.
//!
//! A relay sees only the tunnel's ciphertext, and a device that is not
//! paired hears `offline` from the relay or, past it, nothing at all.
//!
//! Relays share nothing, so a phone always dials the relays this computer
//! listens on, never its own: two machines set up with different relays
//! still meet. To use the nearest, the daemon measures each relay's round
//! trip and `GET /api/relay` lists them nearest first, with those times,
//! and the phone adds its own leg to each before choosing (`nearest`).
//!
//! A relay is connected only while someone can dial in: a paired device
//! or fleet computer that gave its relay keys, or a pairing open on the
//! relays. Until then each one stands by, so an enabled relay
//! costs nothing on a computer no phone reaches through it.
//!
//! A private relay admits only computers holding its operator's listen
//! token: this computer's own (`app::relay_tokens`), or one the computer
//! that shared the relay sent with it. A listener whose token changes
//! reconnects with the new one.

mod error;
pub(crate) mod install;
pub(crate) mod keys;
mod listen;
mod nearest;
mod serve;
pub mod shared;

pub use error::Error;
pub(crate) use error::Result;

use crate::app::relay_tokens::{self, Tokens};
use crate::control;
pub(crate) use crate::control::RelayState as Status;
use crate::control::RelayStatus;
use crate::control::relays::ListenToken;
use crate::relay_label::RelayLabel;
use crate::server::Relay;
use sheprd_relay::Endpoint;
use sheprd_relay::wire::Key;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};
use tokio::{runtime::Handle, sync::watch};

/// How long a pairing dial stays open on the relays: the nearby token's
/// claim window, with room for the phone to find a relay.
const PAIRING: Duration = Duration::from_secs(120);
/// How often a running daemon reads the shared relays' file again.
const SHARED_RECHECK: Duration = Duration::from_secs(60);

/// A pairing dial the relays let through once: the key a nearby phone
/// derives from the token sealed to it, and that token, the tunnel's
/// pairing secret.
#[derive(Clone, Debug)]
struct Pairing {
    key: Key,
    secret: [u8; 32],
    until: Instant,
}

/// Lets the phone a nearby offer was just sealed to pair through the
/// relays from another network, when this computer listens on any.
pub(crate) fn open_pairing(state: &crate::web::State) {
    let Some(relay) = &state.relay else {
        return;
    };
    let secret = state.auth().take_relay_pairing();
    if let Some(secret) = secret {
        relay.offer_pairing(secret);
    }
}

/// Has nearby offers say what the relays measure now, nearest first, as
/// `GET /api/relay` does, rather than what they said at start, before any
/// listened: called before each offer is sealed.
pub(crate) fn refresh_offer(relays: Option<&Relays>, auth: &mut crate::auth::Auth) {
    if let Some(relays) = relays {
        auth.set_relay_offer(relays.offer());
    }
}

/// The relays this computer listens on, and what it listens with.
#[derive(Debug)]
pub(crate) struct Relays {
    /// Bumped whenever a device's relay keys change, so each listener
    /// names them again.
    changed: watch::Sender<u64>,
    /// The relays `[remote] relays` names, listened on first.
    configured: Vec<Endpoint>,
    keys: keys::Keys,
    /// What `[remote] relays` calls each relay, by endpoint; unlabelled
    /// relays are left out.
    labels: BTreeMap<String, RelayLabel>,
    /// Install links open now ([`install`]).
    installs: Mutex<install::Open>,
    /// The relays listened on that serve install links, by endpoint, together
    /// with the dial keys each relay has acknowledged (`None` when seeded
    /// directly in unit tests without a listener session).
    install_relays: Mutex<BTreeMap<String, Option<Vec<Key>>>>,
    /// The QUIC certificate pin `[remote] relays` gives a relay, by
    /// endpoint: its listener trusts only that certificate.
    pins: BTreeMap<String, [u8; 32]>,
    /// The open pairing dial, if any, and a revision listeners follow.
    pairing: Mutex<Option<Pairing>>,
    pairing_changed: watch::Sender<u64>,
    /// Each listening relay's round-trip time, keyed by endpoint.
    rtt: Mutex<BTreeMap<String, Duration>>,
    running: Mutex<Running>,
    /// What other computers shared, and the file that keeps it.
    shared: Mutex<control::relays::Shared>,
    shared_file: PathBuf,
    /// Each relay's state, for `sheprd remote status`.
    status: Mutex<BTreeMap<String, Status>>,
    /// Each relay's advertised static snapshot maximum lifetime (seconds) from
    /// `/v1/info`; `Some(None)` means probed and unsupported.
    static_max: Mutex<BTreeMap<String, Option<u32>>>,
    /// Tests about something else than standing by listen at once.
    #[cfg(test)]
    eager: std::sync::atomic::AtomicBool,
    /// This computer's own listen tokens, and the file that keeps them.
    tokens: Mutex<Tokens>,
    tokens_file: PathBuf,
    /// The web share, served through the first relay, when it is on.
    web: Option<Arc<crate::web_share::WebShare>>,
}

/// The listeners running, once [`Relays::start`] said what they serve.
#[derive(Debug, Default)]
struct Running {
    started: Option<Started>,
    /// Each listening relay's own stop, by endpoint.
    listeners: BTreeMap<String, watch::Sender<bool>>,
    /// The relay the web share was last started on: the first one.
    web_first: Option<String>,
}

#[derive(Debug)]
struct Started {
    runtime: Handle,
    served: Served,
    stopped: watch::Receiver<bool>,
}

/// What a paired phone needs to reach this computer through its relays.
pub(crate) use crate::control::host_relay::Info;

impl Relays {
    /// Loads or makes the relay keys in `state_dir`, and the relays other
    /// computers shared with it. Blocking.
    pub(crate) fn load(state_dir: &Path, relays: Vec<Relay>) -> Result<Self> {
        let shared_file = shared::file(state_dir);
        let tokens_file = relay_tokens::file(state_dir);
        let labels = relays
            .iter()
            .filter(|relay| !relay.label.is_empty())
            .map(|relay| (relay.endpoint.to_string(), relay.label.clone()))
            .collect();
        let pins = relays
            .iter()
            .filter_map(|relay| Some((relay.endpoint.to_string(), relay.pin?)))
            .collect();
        Ok(Self {
            changed: watch::Sender::new(0),
            configured: relays.into_iter().map(|relay| relay.endpoint).collect(),
            installs: Mutex::default(),
            install_relays: Mutex::default(),
            keys: keys::Keys::load_or_create(state_dir)?,
            labels,
            pins,
            pairing: Mutex::default(),
            pairing_changed: watch::Sender::new(0),
            rtt: Mutex::default(),
            running: Mutex::default(),
            shared: Mutex::new(shared::load(&shared_file)),
            shared_file,
            status: Mutex::default(),
            static_max: Mutex::default(),
            #[cfg(test)]
            eager: std::sync::atomic::AtomicBool::new(false),
            tokens: Mutex::new(relay_tokens::load(&tokens_file)),
            tokens_file,
            web: None,
        })
    }

    /// Serves `web` through the first relay.
    #[must_use]
    pub(crate) fn with_web_share(mut self, web: Option<Arc<crate::web_share::WebShare>>) -> Self {
        self.web = web;
        self
    }

    /// The route this computer listens on, on every relay.
    #[cfg(test)]
    pub(crate) fn route(&self) -> sheprd_relay::RouteId {
        self.keys.route()
    }

    /// The web share, when it is on.
    pub(crate) fn web_share(&self) -> Option<&Arc<crate::web_share::WebShare>> {
        self.web.as_ref()
    }

    /// Whether `endpoint` serves the web share: the first relay listened on.
    pub(crate) fn serves_web_share(&self, endpoint: &Endpoint) -> bool {
        self.web.is_some() && self.endpoints().first() == Some(endpoint)
    }

    /// Every relay to listen on: the configured ones, then the shared ones
    /// they do not already name.
    pub(crate) fn endpoints(&self) -> Vec<Endpoint> {
        let mut all = self.configured.clone();
        let shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        for endpoint in shared.endpoints() {
            if !all.contains(&endpoint) {
                all.push(endpoint);
            }
        }
        all
    }

    /// The listen token to present on `endpoint`: this computer's own, else
    /// one a sharing computer sent; `None` on an open relay.
    pub(crate) fn token_for(&self, endpoint: &Endpoint) -> Option<ListenToken> {
        self.token(endpoint)
    }

    /// Signs a [`control::desktop::DesktopEnrolled`] response with this
    /// computer's P-256 route key, binding its route, tunnel identity, user,
    /// relays, and SSH host keys to the enrolling desktop's `dial` and
    /// `tunnel` keys.
    pub(crate) fn attest_desktop_enroll(
        &self,
        enrolled: &control::desktop::DesktopEnrolled,
        dial: &str,
        tunnel: &str,
    ) -> Option<control::desktop::DesktopAttestation> {
        sheprd_relay_agent::attestation::sign(
            &self.keys.route,
            &enrolled.route,
            &enrolled.identity,
            &enrolled.user,
            dial,
            tunnel,
            &enrolled.relays,
            &enrolled.host_keys,
        )
    }

    /// Trusted session-sharing destinations, preferring listening relays
    /// while preserving configuration order within each group.
    pub(crate) fn share_relays(&self) -> Vec<Endpoint> {
        let mut endpoints = self.endpoints();
        endpoints.retain(Endpoint::is_secure);
        let status = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        endpoints.sort_by_cached_key(|endpoint| {
            !matches!(
                status.get(&endpoint.to_string()),
                Some(Status::Listening { .. })
            )
        });
        endpoints
    }

    /// A requested relay must match a configured or shared endpoint. Never
    /// connect to an arbitrary caller URL or silently substitute the default.
    pub(crate) fn share_relay(&self, requested: Option<&str>) -> Option<Endpoint> {
        let mut endpoints = self.share_relays().into_iter();
        match requested {
            Some(requested) => {
                let parsed = Endpoint::parse(requested).ok()?;
                endpoints.find(|endpoint| *endpoint == parsed)
            }
            None => endpoints.next(),
        }
    }

    /// The listen token to present on `endpoint`: this computer's own, else
    /// one a sharing computer sent; `None` on an open relay.
    pub(crate) fn token(&self, endpoint: &Endpoint) -> Option<ListenToken> {
        let own = self.tokens.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(token) = own.get(endpoint) {
            return Some(token.clone());
        }
        drop(own);
        let shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        shared.token(endpoint).cloned()
    }

    /// The QUIC certificate pin `endpoint`'s listener must find, when
    /// `[remote] relays` gives one.
    pub(crate) fn pin(&self, endpoint: &Endpoint) -> Option<[u8; 32]> {
        self.pins.get(&endpoint.to_string()).copied()
    }

    /// The token each relay listened on is presented, by endpoint, to tell
    /// which listeners a change of tokens must reconnect.
    fn presented(&self) -> BTreeMap<String, Option<ListenToken>> {
        self.endpoints()
            .into_iter()
            .map(|endpoint| {
                let token = self.token(&endpoint);
                (endpoint.to_string(), token)
            })
            .collect()
    }

    /// Reconnects the listeners whose token differs from `before`.
    fn reconnect_changed(self: &Arc<Self>, before: &BTreeMap<String, Option<ListenToken>>) {
        let changed: Vec<String> = self
            .presented()
            .into_iter()
            .filter(|(endpoint, token)| before.get(endpoint).is_some_and(|before| before != token))
            .map(|(endpoint, _)| endpoint)
            .collect();
        if changed.is_empty() {
            return;
        }
        {
            let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
            for endpoint in &changed {
                if let Some(stop) = running.listeners.remove(endpoint) {
                    let _ = stop.send(true);
                }
            }
        }
        self.follow();
    }

    /// Reads this computer's tokens again and reconnects the relays whose
    /// token changed. Blocking: it reads the file.
    pub(crate) fn reload_tokens(self: &Arc<Self>) {
        let before = self.presented();
        let saved = relay_tokens::load(&self.tokens_file);
        *self.tokens.lock().unwrap_or_else(PoisonError::into_inner) = saved;
        self.reconnect_changed(&before);
    }

    /// What nearby offers carry: [`Self::info`] without labels, as their
    /// sealed bytes cross Bluetooth and match shared vectors; the phone
    /// learns the labels from `GET /api/relay` once paired.
    pub(crate) fn offer(&self) -> Option<Info> {
        self.info().map(Info::without_labels)
    }

    /// What `GET /api/relay` answers, while this computer listens on any
    /// relay.
    pub(crate) fn info(&self) -> Option<Info> {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        let endpoints = self.endpoints();
        if endpoints.is_empty() {
            return None;
        }
        let rtt = self.rtt.lock().unwrap_or_else(PoisonError::into_inner);
        Some(Info {
            identity: URL_SAFE_NO_PAD.encode(self.keys.tunnel.identity().to_bytes()),
            labels: self.labels.clone(),
            pins: self
                .pins
                .iter()
                .map(|(endpoint, pin)| (endpoint.clone(), sheprd_relay::endpoint::encode_pin(pin)))
                .collect(),
            relays: nearest::first(&endpoints, &rtt),
            route: self.keys.route().to_string(),
            rtt_ms: nearest::millis(&rtt),
        })
    }

    /// Takes the relays another computer shares, keeps them, and listens on
    /// them at once; returns every relay listened on now. Blocking: it
    /// writes the file.
    pub(crate) fn share(
        self: &Arc<Self>,
        offer: control::relays::Offer,
    ) -> std::result::Result<Vec<String>, shared::Error> {
        self.share_if(offer, || true)
    }

    /// Recheck a phone's pairing under the same lock that serializes
    /// withdrawals, so an already-authenticated PUT cannot undo revocation.
    pub(crate) fn share_if(
        self: &Arc<Self>,
        offer: control::relays::Offer,
        allowed: impl FnOnce() -> bool,
    ) -> std::result::Result<Vec<String>, shared::Error> {
        let before = self.presented();
        {
            // The file is what stands, not this copy: a command that could
            // not reach this daemon (a busy pipe looks the same as none)
            // wrote its offer there, and it is built on, never written over.
            let _file = shared::lock(&self.shared_file)?;
            if !allowed() {
                return Err(shared::Error::Revoked);
            }
            let mut next = shared::load(&self.shared_file);
            if next.offer(offer)? {
                shared::save(&self.shared_file, &next)?;
            }
            *self.shared.lock().unwrap_or_else(PoisonError::into_inner) = next;
        }
        self.reconnect_changed(&before);
        self.follow();
        Ok(self.endpoints().iter().map(ToString::to_string).collect())
    }

    /// Opens a pairing dial for the phone holding `secret`, on every relay.
    pub(crate) fn offer_pairing(&self, secret: [u8; 32]) {
        let key = sheprd_relay::client::public(&sheprd_relay::route::pairing_dial_key(&secret));
        *self.pairing.lock().unwrap_or_else(PoisonError::into_inner) = Some(Pairing {
            key,
            secret,
            until: Instant::now() + PAIRING,
        });
        self.pairing_changed.send_modify(|revision| *revision += 1);
    }

    /// The open pairing dial's key, and how many seconds it has left.
    fn pairing_key(&self) -> Option<(Key, u16)> {
        let pairing = self.pairing.lock().unwrap_or_else(PoisonError::into_inner);
        let pairing = pairing.as_ref()?;
        let left = pairing.until.checked_duration_since(Instant::now())?;
        Some((
            pairing.key,
            u16::try_from(left.as_secs()).unwrap_or(u16::MAX).max(1),
        ))
    }

    /// The pairing secret, when `key` is the open pairing dial's.
    fn pairing_secret(&self, key: &Key) -> Option<[u8; 32]> {
        let pairing = self.pairing.lock().unwrap_or_else(PoisonError::into_inner);
        pairing
            .as_ref()
            .filter(|pairing| pairing.key == *key && pairing.until > Instant::now())
            .map(|pairing| pairing.secret)
    }

    /// A device's relay keys changed: every listener names them again.
    pub(crate) fn devices_changed(&self) {
        self.changed.send_modify(|revision| *revision += 1);
    }

    /// Each relay's state, with the latest round trip of those listening,
    /// and its label.
    pub(crate) fn status(&self) -> BTreeMap<String, RelayStatus> {
        let rtt = nearest::millis(&self.rtt.lock().unwrap_or_else(PoisonError::into_inner));
        let static_max = self
            .static_max
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(endpoint, state)| {
                let mut state = state.clone();
                if let Status::Listening { rtt_ms } = &mut state {
                    *rtt_ms = rtt.get(endpoint).copied();
                }
                let token = Endpoint::parse(endpoint)
                    .ok()
                    .is_some_and(|endpoint| self.token(&endpoint).is_some());
                let status = RelayStatus {
                    label: self.labels.get(endpoint).cloned().unwrap_or_default(),
                    state,
                    token,
                    static_share_max_secs: static_max.get(endpoint).copied().flatten(),
                };
                (endpoint.clone(), status)
            })
            .collect()
    }

    /// Records `endpoint`'s advertised static snapshot maximum lifetime from
    /// `/v1/info`.
    pub(crate) fn set_static_max(&self, endpoint: &Endpoint, max_secs: Option<u32>) {
        self.static_max
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(endpoint.to_string(), max_secs.filter(|&secs| secs > 0));
    }

    /// Returns `endpoint`'s cached static snapshot maximum lifetime, or fetches
    /// `/v1/info` once to discover it.
    pub(crate) async fn fetch_static_max(&self, endpoint: &Endpoint) -> Option<u32> {
        let key = endpoint.to_string();
        if let Some(cached) = self
            .static_max
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .copied()
        {
            return cached;
        }
        let Ok(info) = sheprd_relay::client::fetch_info(endpoint).await else {
            return None;
        };
        let max_secs = info
            .static_share_max_secs
            .filter(|&secs| secs > 0 && info.share_viewer && info.websocket && info.quic.is_some());
        self.set_static_max(endpoint, max_secs);
        max_secs
    }

    /// Records `endpoint`'s round trip while it listens; `None` forgets it,
    /// so a relay that dropped this computer is not offered as nearest.
    fn set_rtt(&self, endpoint: &Endpoint, rtt: Option<Duration>) {
        let mut times = self.rtt.lock().unwrap_or_else(PoisonError::into_inner);
        match rtt {
            Some(rtt) => times.insert(endpoint.to_string(), rtt),
            None => times.remove(&endpoint.to_string()),
        };
    }

    /// Records a listener's state, unless it was stopped meanwhile: a
    /// relay no longer listened on is not shown.
    fn set_status(&self, endpoint: &Endpoint, status: Status) {
        let running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        let key = endpoint.to_string();
        if !running.listeners.contains_key(&key) {
            return;
        }
        self.status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, status);
    }

    /// Whether anyone can dial in: a device or fleet computer that gave its
    /// relay keys, an open pairing, an open install link, or the web share.
    fn needed(&self, served: &Served) -> bool {
        #[cfg(test)]
        if self.eager.load(std::sync::atomic::Ordering::Relaxed) {
            return true;
        }
        self.web.is_some()
            || self.pairing_key().is_some()
            || listen::any_dial_key(&served.state)
            || !self.install_keys().is_empty()
    }

    /// Listens whether or not anyone can dial in, for tests about
    /// something else than standing by.
    #[cfg(test)]
    pub(crate) fn listen_without_devices(self: &Arc<Self>) {
        self.eager.store(true, std::sync::atomic::Ordering::Relaxed);
        self.follow();
    }

    /// Starts a listener for each relay, serving `router` over each
    /// session, until `stopped`; relays shared later start as they come.
    /// Each relay stands by while no one can dial in ([`Self::needed`]),
    /// checked again whenever devices' keys, revocations, or the pairing
    /// dial change, and when a pairing dial lapses.
    ///
    /// The control socket answers by now, so this reads the shared relays
    /// again: an offer written to the file while it did not, after
    /// [`Self::load`] read it, is kept. Then it reads the file every
    /// [`SHARED_RECHECK`], for an offer a command wrote there while this
    /// daemon ran but did not answer.
    pub(crate) fn start(self: &Arc<Self>, served: Served, stopped: watch::Receiver<bool>) {
        let runtime = Handle::current();
        let mut until = stopped.clone();
        let mut changed = self.changed.subscribe();
        let mut pairing = self.pairing_changed.subscribe();
        let state = served.state.clone();
        let mut revoked = state.auth().watch_revocations();
        self.reload(&state);
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .started = Some(Started {
            runtime: runtime.clone(),
            served,
            stopped,
        });
        self.follow();
        let this = Arc::clone(self);
        runtime.spawn(async move {
            let mut recheck = tokio::time::interval(SHARED_RECHECK);
            recheck.tick().await;
            // When the open pairing dial lapses, so a relay listened on for
            // it alone stands by again.
            let mut lapse: Option<tokio::time::Instant> = None;
            loop {
                tokio::select! {
                    changed = until.changed() => {
                        if changed.is_err() || *until.borrow() {
                            break;
                        }
                    }
                    Ok(()) = changed.changed() => this.follow(),
                    Ok(()) = revoked.changed() => {
                        let (relay, state) = (Arc::clone(&this), state.clone());
                        let _ = tokio::task::spawn_blocking(move || {
                            let before = relay.presented();
                            relay.reload(&state);
                            relay.reconnect_changed(&before);
                            relay.follow();
                        }).await;
                    }
                    Ok(()) = pairing.changed() => {
                        lapse = Some(tokio::time::Instant::now() + PAIRING + Duration::from_secs(1));
                        this.follow();
                    }
                    () = async {
                        match lapse {
                            Some(at) => tokio::time::sleep_until(at).await,
                            None => std::future::pending().await,
                        }
                    } => {
                        lapse = None;
                        this.follow();
                    }
                    _ = recheck.tick() => {
                        let (this, state) = (Arc::clone(&this), state.clone());
                        let _ = tokio::task::spawn_blocking(move || {
                            let before = this.presented();
                            if this.reload(&state) {
                                this.reconnect_changed(&before);
                                this.follow();
                            }
                            this.reload_tokens();
                        })
                        .await;
                    }
                }
            }
            this.follow();
        });
    }

    /// Takes the shared relays as the file has them. Returns whether they
    /// changed. The file's lock is held until the copy in memory is
    /// replaced, as [`Self::share`] holds it, so an offer saved meanwhile is
    /// never undone by the older file read before it. Blocking.
    fn reload(&self, state: &crate::web::State) -> bool {
        let _file = match shared::lock(&self.shared_file) {
            Ok(file) => file,
            Err(error) => {
                tracing::warn!(%error, "could not read the shared relays");
                return false;
            }
        };
        let mut saved = shared::load(&self.shared_file);
        // Read pairings under the file lock also used to admit a phone offer.
        // A delayed offer and a revocation therefore cannot undo each other.
        let pruned = {
            let auth = state.auth();
            saved.retain_sources(|source| {
                source
                    .strip_prefix(control::relays::PHONE_SOURCE)
                    .is_none_or(|id| {
                        auth.devices()
                            .get(&control::DeviceId(id.to_owned()))
                            .is_some()
                    })
            })
        };
        if pruned && let Err(error) = shared::save(&self.shared_file, &saved) {
            tracing::warn!(%error, "Could not persist revoked relay removal; retrying on reload");
        }
        let mut shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        if *shared == saved {
            return false;
        }
        *shared = saved;
        true
    }

    /// Brings the running listeners in line with [`Self::endpoints`]:
    /// starts the new ones and stops the ones left out, or every one once
    /// the daemon stops or while no one can dial in, when the configured
    /// ones show as standing by. Also tells nearby offers whether to name
    /// relays.
    ///
    /// The relays wanted are read under the lock that orders these updates,
    /// so an update that read an older list can never finish after a newer
    /// one and start a relay since withdrawn.
    fn follow(self: &Arc<Self>) {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        let mut wanted = self.endpoints();
        let Some(started) = &running.started else {
            return;
        };
        let stopping = *started.stopped.borrow();
        let (runtime, served) = (started.runtime.clone(), started.served.clone());
        let standby: Vec<Endpoint> = match (stopping, self.needed(&served)) {
            (true, _) => {
                wanted.clear();
                Vec::new()
            }
            (false, true) => Vec::new(),
            (false, false) => std::mem::take(&mut wanted),
        };
        // The web share lives on the first relay. When another becomes
        // first, both it and the one before reconnect: the new one turns
        // web shares on as it starts, and the old one starts without them.
        let first = wanted.first().map(ToString::to_string);
        if self.web.is_some() && running.web_first != first {
            for key in [running.web_first.take(), first.clone()]
                .into_iter()
                .flatten()
            {
                if let Some(stop) = running.listeners.remove(&key) {
                    let _ = stop.send(true);
                }
            }
            running.web_first = first;
        }
        let mut status = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        running.listeners.retain(|key, stop| {
            let keep = wanted.iter().any(|endpoint| endpoint.to_string() == *key);
            if !keep {
                let _ = stop.send(true);
                status.remove(key);
            }
            keep
        });
        for endpoint in &standby {
            status.insert(endpoint.to_string(), Status::Standby);
        }
        for endpoint in wanted {
            let key = endpoint.to_string();
            if running.listeners.contains_key(&key) {
                continue;
            }
            let (stop, stopped) = watch::channel(false);
            running.listeners.insert(key.clone(), stop);
            status.insert(key, Status::Connecting);
            runtime.spawn(listen::run(
                Arc::clone(self),
                endpoint,
                served.clone(),
                stopped,
            ));
        }
        // A relay withdrawn while it stood by, or while it was restarted for
        // the web share, left the loop above before it could forget its standing.
        status.retain(|key, _| {
            running.listeners.contains_key(key)
                || standby.iter().any(|endpoint| endpoint.to_string() == *key)
        });
        drop(status);
        drop(running);
        if !stopping {
            served.state.auth().set_relay_offer(self.info());
        }
    }
}

/// What each relay session serves: the daemon's state and router, behind
/// the TLS the phone pins.
#[derive(Clone)]
pub(crate) struct Served {
    pub(crate) router: axum::Router,
    pub(crate) state: crate::web::Shared,
    pub(crate) tls: Arc<rustls::ServerConfig>,
}

impl std::fmt::Debug for Served {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Served").finish_non_exhaustive()
    }
}

#[cfg(test)]
pub(crate) mod tests;
