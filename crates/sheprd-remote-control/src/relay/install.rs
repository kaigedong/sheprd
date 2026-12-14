//! Install links: an iOS (`.ipa`) or Android (`.apk`) app shared with
//! `sheprd phone share`, installed over the air through a relay that
//! serves them (`sheprd_relay::install`).
//!
//! A paired phone asks for a shared app's link
//! (`GET /api/v2/files/{key}/install`). Its secret is derived from this
//! computer's route key and the file, so the same file always has the same
//! link and nothing is stored. Asking opens the link for [`WINDOW`]: this
//! computer names the link's dial key on its relays, and a relay dialing
//! with it is answered with the file in the clear, as an 8-byte length and
//! the bytes, not the end-to-end tunnel. Past the window the key goes, and
//! the relay reaches nothing with the link.

pub(crate) mod apk;
pub(crate) mod ipa;

use super::Relays;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hkdf::Hkdf;
use sha2::Sha256;
use sheprd_relay::{
    Endpoint, RouteId,
    install::{App, Platform},
    wire::Key,
};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::PoisonError,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

/// How long a link stays open after the phone asks for it: room to tap
/// Install, and for iOS to retry.
pub(crate) const WINDOW: Duration = Duration::from_secs(crate::control::INSTALL_LINK_SECS);
/// Links open at once; the oldest closes first.
const MAX_OPEN: usize = 4;
/// What the secret's derivation names, ahead of the file.
const INFO: &[u8] = b"sheprd-remote-control/install-link/v1\0";

/// The links open now, by their dial key: the shared file each serves,
/// and until when.
#[derive(Debug, Default)]
pub(super) struct Open(BTreeMap<Key, (String, Instant)>);

impl Open {
    fn prune(&mut self, now: Instant) {
        self.0.retain(|_, (_, until)| *until > now);
    }
}

pub(crate) use crate::control::InstallLink as Link;

/// The phone gets native presentation details alongside the stable link.
/// Keep icon bytes out of the desktop control protocol and the relay query.
#[derive(serde::Serialize)]
pub(crate) struct PhoneInstall {
    #[serde(flatten)]
    pub(crate) link: Link,
    #[serde(skip_serializing_if = "Option::is_none")]
    ios: Option<ipa::IpaDetails>,
}

/// Why a shared file has no install link.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Refusal {
    #[error("no shared file by that name, or it expired")]
    Gone,
    #[error("only an iOS (.ipa) or Android (.apk) app can be installed: {0}")]
    NotAnApp(String),
    #[error(
        "none of this computer's relays serves install links: turn them on (--install-links on) on a relay it listens on"
    )]
    NoRelay,
    #[error(
        "this computer's paired devices and fleet computers fill every dial key a relay takes, leaving none for an install link: revoke one to make room"
    )]
    Full,
}

/// Opens the install link of the shared file `key`. Blocking: it reads the
/// app's manifest (`Info.plist` for `.ipa`, `AndroidManifest.xml` for
/// `.apk`), and may wait for a relay to start listening.
pub(crate) fn open(state: &crate::web::State, key: &str) -> Result<PhoneInstall, Refusal> {
    let platform = package_platform(key)
        .ok_or_else(|| Refusal::NotAnApp("its name does not end in .ipa or .apk".into()))?;
    // Read once, not under the auth lock while waiting: a relay's
    // listener reads the devices to start.
    let state_dir = state.auth().state_dir().to_owned();
    let path = crate::app::shared_files::resolve(&state_dir, key).ok_or(Refusal::Gone)?;
    let meta = std::fs::metadata(&path).map_err(|_| Refusal::Gone)?;
    if !crate::app::shared_files::available(&meta) {
        return Err(Refusal::Gone);
    }
    let (app, ios) = match platform {
        Platform::Ios => ipa::app(&path).map(|(app, details)| (app, Some(details))),
        Platform::Android => {
            let filename = shared_filename(key);
            apk::app(&path, filename).map(|app| (app, None))
        }
    }
    .map_err(|error| Refusal::NotAnApp(error.to_string()))?;
    let room = super::listen::install_room(state);
    let link = state
        .relay
        .as_deref()
        .ok_or(Refusal::NoRelay)?
        .install_link(key, &app, room, LISTEN_WAIT)?;
    Ok(PhoneInstall { link, ios })
}

/// How long opening a link waits for a relay to serve it: a computer no
/// phone reached lately stands by, and starts listening when the link opens.
const LISTEN_WAIT: Duration = Duration::from_secs(15);

/// Whether a shared file's name is an iOS app's.
pub(crate) fn is_ipa(key: &str) -> bool {
    has_ascii_suffix(key, b".ipa")
}

/// Whether a shared file's name is an Android app's.
pub(crate) fn is_apk(key: &str) -> bool {
    has_ascii_suffix(key, b".apk")
}

/// The platform implied by a shared file's suffix, if it is an installable
/// mobile app.
pub(crate) fn package_platform(key: &str) -> Option<Platform> {
    if is_ipa(key) {
        Some(Platform::Ios)
    } else if is_apk(key) {
        Some(Platform::Android)
    } else {
        None
    }
}

fn has_ascii_suffix(key: &str, suffix: &[u8]) -> bool {
    let key = key.as_bytes();
    key.len() > suffix.len() && key[key.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

/// The original filename portion after the 36-byte UUID prefix and hyphen.
fn shared_filename(key: &str) -> Option<&str> {
    (key.len() > 37 && key.as_bytes().get(36) == Some(&b'-'))
        .then(|| key.get(37..))
        .flatten()
}

impl Relays {
    /// The link secret for the shared file `key`: HKDF-SHA256 of this
    /// computer's route key, so only it can make links to its own route.
    fn install_secret(&self, key: &str) -> [u8; 32] {
        let route_key = self.keys.route.to_bytes();
        let mut secret = [0; 32];
        // 32 bytes is far within what HKDF-SHA256 expands to.
        let _ = Hkdf::<Sha256>::new(None, &route_key)
            .expand_multi_info(&[INFO, key.as_bytes()], &mut secret);
        secret
    }

    /// Opens the link of the shared file `key` for [`WINDOW`] within `limit`
    /// open links (at most [`MAX_OPEN`], closing the oldest first), and names
    /// its dial key on every relay. Returns `None` when `limit` is zero.
    fn open_install_within(&self, key: &str, limit: usize) -> Option<(RouteId, [u8; 32], Key)> {
        let cap = MAX_OPEN.min(limit);
        if cap == 0 {
            return None;
        }
        let secret = self.install_secret(key);
        let dial = sheprd_relay::client::public(&sheprd_relay::route::install_dial_key(&secret));
        let now = Instant::now();
        {
            let mut open = self.installs.lock().unwrap_or_else(PoisonError::into_inner);
            open.prune(now);
            open.0.insert(dial, (key.to_owned(), now + WINDOW));
            while open.0.len() > cap {
                let oldest = open
                    .0
                    .iter()
                    .filter(|(k, _)| **k != dial)
                    .min_by_key(|(_, (_, until))| *until)
                    .map(|(k, _)| *k);
                match oldest {
                    Some(oldest) => {
                        open.0.remove(&oldest);
                    }
                    None => break,
                }
            }
        }
        self.devices_changed();
        Some((self.keys.route(), secret, dial))
    }

    /// Opens the link of the shared file `key` for [`WINDOW`], and names
    /// its dial key on every relay. Returns the route and the secret.
    #[cfg(test)]
    fn open_install(&self, key: &str) -> (RouteId, [u8; 32]) {
        self.open_install_within(key, MAX_OPEN)
            .map(|(route, secret, _)| (route, secret))
            .unwrap_or_else(|| (self.keys.route(), self.install_secret(key)))
    }

    /// The dial keys of the links open now, newest first.
    pub(super) fn install_keys(&self) -> Vec<Key> {
        let mut open = self.installs.lock().unwrap_or_else(PoisonError::into_inner);
        open.prune(Instant::now());
        let mut entries: Vec<(Key, Instant)> = open
            .0
            .iter()
            .map(|(key, (_, until))| (*key, *until))
            .collect();
        entries.sort_by_key(|(_, until)| std::cmp::Reverse(*until));
        entries.into_iter().map(|(key, _)| key).collect()
    }

    /// The shared file an open link with dial key `key` serves.
    pub(super) fn install_file(&self, key: &Key) -> Option<String> {
        let open = self.installs.lock().unwrap_or_else(PoisonError::into_inner);
        open.0
            .get(key)
            .filter(|(_, until)| *until > Instant::now())
            .map(|(file, _)| file.clone())
    }

    /// Records whether `endpoint`, now listened on, serves install links;
    /// `None` when it is no longer listened on.
    pub(super) fn set_install_links(&self, endpoint: &Endpoint, serves: Option<bool>) {
        let mut serving = self
            .install_relays
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let key = endpoint.to_string();
        if serves == Some(true) {
            serving.insert(key, None);
        } else {
            serving.remove(&key);
        }
    }

    /// Records the dial keys an install-serving `endpoint` has acknowledged,
    /// so [`Self::install_link`] never hands out a link before the relay will
    /// accept its dial key.
    pub(super) fn set_install_keys(&self, endpoint: &Endpoint, keys: Vec<Key>) {
        let mut serving = self
            .install_relays
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        serving.insert(endpoint.to_string(), Some(keys));
    }

    /// The relay to give links on: of those listened on that serve them,
    /// the nearest.
    #[cfg(test)]
    pub(crate) fn install_relay(&self) -> Option<Endpoint> {
        self.pick_install_relay(None)
    }

    fn install_relay_for(&self, dial: &Key) -> Option<Endpoint> {
        self.pick_install_relay(Some(dial))
    }

    fn pick_install_relay(&self, dial: Option<&Key>) -> Option<Endpoint> {
        let serving = self
            .install_relays
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let rtt = self.rtt.lock().unwrap_or_else(PoisonError::into_inner);
        serving
            .iter()
            .filter(|(_, keys)| {
                dial.is_none_or(|dial| keys.as_ref().is_none_or(|keys| keys.contains(dial)))
            })
            .min_by_key(|(endpoint, _)| rtt.get(*endpoint).copied().unwrap_or(Duration::MAX))
            .and_then(|(endpoint, _)| Endpoint::parse(endpoint).ok())
    }

    /// Opens the link of the shared file `key`, holding `app`, on the
    /// nearest relay that serves links, waiting up to `wait` for one: the
    /// open link is what makes relays that stood by listen. Returns
    /// [`Refusal::NoRelay`] when none serves them by then, closing the link
    /// again, or [`Refusal::Full`] when `room` is zero.
    ///
    /// `room` is how many links fit beside the devices' dial keys on a
    /// relay: when fewer than [`MAX_OPEN`] slots remain, older open links
    /// close so the new link's key is never left off the relay's key list.
    pub(crate) fn install_link(
        &self,
        key: &str,
        app: &App,
        room: usize,
        wait: Duration,
    ) -> Result<Link, Refusal> {
        let (route, secret, dial) = self.open_install_within(key, room).ok_or(Refusal::Full)?;
        // The deadline the relay enforces starts now, before waiting for a
        // relay to listen, so the link never claims to last longer.
        let expires = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
            .saturating_add(WINDOW.as_secs());
        let until = Instant::now() + wait;
        let relay = loop {
            if let Some(relay) = self.install_relay_for(&dial) {
                break relay;
            }
            if Instant::now() >= until {
                self.close_install(key);
                return Err(Refusal::NoRelay);
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let secret = URL_SAFE_NO_PAD.encode(secret);
        let query = app.query();
        let install = match app.platform {
            Platform::Ios => {
                let manifest = relay.install_manifest(&route, &secret, &query);
                sheprd_relay::install::itms_services(manifest.as_str())
            }
            Platform::Android => relay.install_apk(&route, &secret).to_string(),
        };
        Ok(Link {
            page: relay.install(&route, &secret, &query).to_string(),
            install,
            title: app.title.clone(),
            version: app.version.clone(),
            expires: Some(expires),
        })
    }

    /// Closes the link of the shared file `key`, if open.
    fn close_install(&self, key: &str) {
        let closed = {
            let mut open = self.installs.lock().unwrap_or_else(PoisonError::into_inner);
            let before = open.0.len();
            open.0.retain(|_, (file, _)| file != key);
            open.0.len() != before
        };
        if closed {
            self.devices_changed();
        }
    }
}

/// Answers a relay's fetch for an open link: the shared file's length as
/// 8 bytes, big-endian, then its bytes; a length of zero when it is gone.
pub(super) async fn send(
    state_dir: &Path,
    file: &str,
    mut send: impl tokio::io::AsyncWrite + Unpin,
) -> std::io::Result<()> {
    let opened = match crate::app::shared_files::resolve(state_dir, file) {
        Some(path) => tokio::fs::File::open(path).await.ok(),
        None => None,
    };
    let Some(opened) = opened else {
        send.write_all(&0u64.to_be_bytes()).await?;
        return send.shutdown().await;
    };
    let meta = opened.metadata().await?;
    if !crate::app::shared_files::available(&meta) {
        send.write_all(&0u64.to_be_bytes()).await?;
        return send.shutdown().await;
    }
    send.write_all(&meta.len().to_be_bytes()).await?;
    let copied = tokio::io::copy(&mut opened.take(meta.len()), &mut send).await?;
    if copied != meta.len() {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    send.shutdown().await
}

#[cfg(test)]
mod tests;
