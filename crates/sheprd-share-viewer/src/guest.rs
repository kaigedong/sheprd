//! The guest's protocol state, without I/O: opening a link's invitation or
//! static snapshot, the relay hello, the Noise handshake and admission
//! frames, and applying the host's updates and pages. The browser worker and
//! Sheprd's native `share-open` drive it over their own sockets.

use crate::{Error, Result};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use serde::Deserialize;
use sheprd_chat_protocol::{
    Cursor, Entry, EntryId, Transcript,
    sharing::{
        MAX_RESPONSE_BYTES, Read, Update, VERSION,
        admission::{self, Envelope, MAX_LINK_BYTES, VIEWER_PATH},
        snapshot::{
            MAX_STATIC_SNAPSHOT_BYTES, STATIC_FRAGMENT_PREFIX, SnapshotError, StaticSnapshot,
        },
    },
};
use sheprd_relay::{
    Endpoint, RouteId,
    socket::{self, Hello, ToPeer},
};
use sheprd_tunnel::{Identity, Initiator, Keys, Transport, frame, record::Opened, sealed};
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::time::Instant;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
use web_time::Instant;

/// The largest admission reply (`registered` or `ready`) a guest reads.
pub const MAX_ADMISSION_BYTES: usize = 128;

fn signature(key: &SigningKey, bytes: &[u8]) -> [u8; 64] {
    let signed: Signature = key.sign(bytes);
    signed.to_bytes().into()
}

/// A short link's fragment is only a sealed invitation's secret.
fn secret(fragment: &str) -> Option<[u8; sealed::SECRET_LEN]> {
    let mut secret = [0; sealed::SECRET_LEN];
    (B64.decode_slice(fragment, &mut secret).ok() == Some(secret.len())).then_some(secret)
}

/// A static snapshot link's fragment is `s.` followed by the 32-byte secret.
fn static_secret(fragment: &str) -> Option<[u8; sealed::SECRET_LEN]> {
    fragment
        .strip_prefix(STATIC_FRAGMENT_PREFIX)
        .and_then(secret)
}

/// The id to fetch a short link's sealed invitation by, from the relay's
/// `/v1/invitation/{id}`, or nothing for a long link. The secret itself
/// never leaves the guest.
pub fn invitation_id(fragment: &str) -> Option<String> {
    secret(fragment).map(|secret| B64.encode(sealed::id(&secret)))
}

/// The id to fetch a static snapshot by, from the relay's `/v1/snapshot/{id}`,
/// or nothing when `fragment` is not a static snapshot link. The secret never
/// leaves the guest.
pub fn static_id(fragment: &str) -> Option<String> {
    static_secret(fragment).map(|secret| B64.encode(sealed::id(&secret)))
}

/// Opens and validates an encrypted static snapshot against `landing` (the
/// link up to and including the viewer path) and the secret in `fragment`.
pub fn open_static(landing: &str, fragment: &str, sealed_bytes: &[u8]) -> Result<StaticSnapshot> {
    if landing.len() + fragment.len() + 1 > MAX_LINK_BYTES
        || sealed_bytes.is_empty()
        || sealed_bytes.len() > MAX_STATIC_SNAPSHOT_BYTES
    {
        return Err(Error::Invalid);
    }
    let base = landing.strip_suffix(VIEWER_PATH).ok_or(Error::Invalid)?;
    let relay = Endpoint::parse(base)?;
    if !relay.is_secure() || relay.to_string() != base {
        return Err(Error::Invalid);
    }
    let secret = static_secret(fragment).ok_or(Error::Invalid)?;
    let json = sealed::open(&secret, sealed_bytes)?;
    let snapshot: StaticSnapshot = serde_json::from_slice(&json)?;
    snapshot.validate(base).map_err(|err| match err {
        SnapshotError::Version => Error::Version,
        SnapshotError::Invalid => Error::Invalid,
    })?;
    Ok(snapshot)
}

/// The host's answer to a join or a resume; its `version` is read apart.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Admission {
    // keep-sorted start
    Ready {
        #[serde(default)]
        pages: Option<bool>,
    },
    Registered {},
    // keep-sorted end
}

#[derive(Deserialize)]
struct Versioned {
    version: u32,
}

/// Checks the host's admission reply: `registered` after a join, `ready`
/// after a resume. Returns whether the host answers [`Guest::older`]; hosts
/// before paging leave `pages` out and refuse `before` requests.
pub fn admitted(reply: &[u8], enrollment: bool) -> Result<bool> {
    if reply.len() > MAX_ADMISSION_BYTES {
        return Err(Error::Invalid);
    }
    let Versioned { version } = serde_json::from_slice(reply)?;
    if version != 0 {
        return Err(Error::Version);
    }
    match (serde_json::from_slice(reply)?, enrollment) {
        (Admission::Registered {}, true) => Ok(false),
        (Admission::Ready { pages }, false) => Ok(pages == Some(true)),
        _ => Err(Error::Invalid),
    }
}

/// Entries before the oldest one shown, oldest first, and whether older
/// shared entries remain.
#[derive(Debug, Eq, PartialEq)]
pub struct Page {
    pub entries: Vec<Entry>,
    pub more: bool,
}

pub struct Guest {
    envelope: Envelope,
    relay: Endpoint,
    route: RouteId,
    host: Identity,
    keys: Keys,
    viewer: SigningKey,
    bootstrap: SigningKey,
    capability: [u8; 32],
    handshake: Option<Initiator>,
    transport: Option<Transport>,
    cursor: Option<Cursor>,
    transcript: Transcript,
    /// The oldest entry this epoch has shown, where the next page ends.
    oldest: Option<EntryId>,
    /// The last page received, until the driver takes it.
    page: Option<Page>,
}

impl Guest {
    /// `landing` is the link up to and including the viewer path; `sealed`
    /// is what the relay holds for a short link's fragment.
    pub fn new(landing: &str, fragment: &str, sealed: Option<Vec<u8>>) -> Result<Self> {
        if landing.len() + fragment.len() + 1 > MAX_LINK_BYTES {
            return Err(Error::Invalid);
        }
        let base = landing.strip_suffix(VIEWER_PATH).ok_or(Error::Invalid)?;
        let relay = Endpoint::parse(base)?;
        let json = match (secret(fragment), sealed) {
            (Some(secret), Some(sealed)) => sealed::open(&secret, &sealed)?,
            (Some(_), None) => return Err(Error::Invalid),
            (None, _) => B64.decode(admission::join_fragment(fragment))?,
        };
        let env: Envelope = serde_json::from_slice(&json)?;
        if !relay.is_secure()
            || relay.to_string() != base
            || env.relay != base
            || env.share.0.is_nil()
            || env.grant.0.is_nil()
        {
            return Err(Error::Invalid);
        }
        if env.version != VERSION {
            return Err(Error::Version);
        }
        let mut seed = [0; 32];
        getrandom::fill(&mut seed).map_err(Error::Random)?;
        Ok(Self {
            relay,
            route: RouteId::parse(&env.route).ok_or(Error::Invalid)?,
            host: Identity::from_bytes(&B64.decode(&env.identity)?)?,
            bootstrap: SigningKey::from_slice(&B64.decode(&env.bootstrap)?).map_err(Error::Key)?,
            capability: B64
                .decode(&env.capability)?
                .try_into()
                .map_err(|_| Error::Invalid)?,
            keys: Keys::generate()?,
            viewer: SigningKey::from_slice(&seed).map_err(Error::Key)?,
            envelope: env,
            handshake: None,
            transport: None,
            cursor: None,
            transcript: Transcript::default(),
            oldest: None,
            page: None,
        })
    }

    /// When the invitation ends, in Unix milliseconds.
    pub fn expiry(&self) -> u64 {
        self.envelope.expires_ms
    }

    /// The relay the invitation names.
    pub fn relay(&self) -> &Endpoint {
        &self.relay
    }

    /// The host's sharing route on that relay.
    pub fn route(&self) -> &RouteId {
        &self.route
    }

    /// The key a dial proves to the relay: the invitation's bootstrap key to
    /// enroll, then this guest's own viewer key to resume.
    pub fn dial_key(&self, enrollment: bool) -> &SigningKey {
        if enrollment {
            &self.bootstrap
        } else {
            &self.viewer
        }
    }

    /// The relay hello answering `challenge`, signed with [`Self::dial_key`].
    pub fn hello(&self, challenge: &str, enrollment: bool) -> Result<String> {
        let ToPeer::Challenge { nonce, version } = serde_json::from_str(challenge)? else {
            return Err(Error::Invalid);
        };
        if version != sheprd_relay::endpoint::PROTOCOL {
            return Err(Error::Version);
        }
        let nonce = B64.decode(nonce)?.try_into().map_err(|_| Error::Invalid)?;
        let key = self.dial_key(enrollment);
        let bytes = socket::dial_signed(&self.relay.proof_name(), &nonce, &self.route);
        Ok(serde_json::to_string(&Hello {
            key: B64.encode(key.verifying_key().to_sec1_point(true).as_bytes()),
            signature: B64.encode(signature(key, &bytes)),
            token: None,
        })?)
    }

    /// The first Noise handshake message, framed.
    pub fn begin(&mut self) -> Result<Vec<u8>> {
        self.transport = None;
        let (handshake, first) = Initiator::session(&self.keys, &self.host, self.route.as_bytes())?;
        self.handshake = Some(handshake);
        Ok(frame::encode(&first)?)
    }

    /// Finishes the handshake with the host's `answer` and returns the join
    /// (enrollment) or resume request, framed.
    pub fn admit(&mut self, answer: &[u8], enrollment: bool) -> Result<Vec<u8>> {
        let (transport, hash) = self
            .handshake
            .take()
            .ok_or(Error::Invalid)?
            .finish(answer)?;
        self.transport = Some(transport);
        let env = &self.envelope;
        let sign = |msg: &[u8]| signature(&self.viewer, msg);
        let body = if enrollment {
            admission::join(
                env.share,
                env.grant,
                &self.capability,
                self.viewer.verifying_key().to_sec1_point(true).as_bytes(),
                sign,
                &hash,
            )
        } else {
            admission::resume(env.share, env.grant, sign, &hash)
        }?;
        self.request(&body)
    }

    /// A read of the current view, or of what changed since the last one.
    pub fn read(&mut self) -> Result<Vec<u8>> {
        self.request(&serde_json::to_vec(&Read {
            version: VERSION,
            cursor: self.cursor,
            before: None,
        })?)
    }

    /// A request for the entries before the oldest one shown, or nothing
    /// before the first view or when it holds no entries.
    pub fn older(&mut self) -> Result<Option<Vec<u8>>> {
        let (Some(cursor), Some(before)) = (self.cursor, self.oldest) else {
            return Ok(None);
        };
        let body = serde_json::to_vec(&Read {
            version: VERSION,
            cursor: Some(cursor),
            before: Some(before),
        })?;
        self.request(&body).map(Some)
    }

    /// The position of the view shown. A new epoch replaces every entry shown.
    pub fn cursor(&self) -> Option<Cursor> {
        self.cursor
    }

    /// The current view, as the last update left it.
    pub fn transcript(&self) -> &Transcript {
        &self.transcript
    }

    /// The last page received, once.
    pub fn take_page(&mut self) -> Option<Page> {
        self.page.take()
    }

    /// Decrypts one record (without its `u16` frame prefix).
    pub fn open(&mut self, bytes: &[u8]) -> Result<Vec<u8>> {
        match self.transport.as_mut().ok_or(Error::Invalid)?.open(bytes)? {
            Opened::Data(data) => Ok(data),
            Opened::Closed => Err(Error::Closed),
        }
    }

    /// Applies one response body. Returns whether the transcript changed; a
    /// page is kept for [`Self::take_page`] instead.
    pub fn update(&mut self, bytes: &[u8]) -> Result<bool> {
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err(Error::Invalid);
        }
        let update = serde_json::from_slice(bytes)?;
        if let Update::Snapshot { cursor, .. } | Update::Changes { cursor, .. } = &update
            && self.cursor.is_none_or(|old| old.epoch != cursor.epoch)
        {
            self.oldest = None;
        }
        self.cursor = Some(match update {
            Update::Page {
                cursor,
                entries,
                more,
            } => {
                // A host only pages the view this guest already holds.
                if self.cursor != Some(cursor)
                    || entries.windows(2).any(|pair| pair[0].id >= pair[1].id)
                    || self
                        .oldest
                        .zip(entries.last())
                        .is_some_and(|(oldest, last)| last.id >= oldest)
                {
                    return Err(Error::Invalid);
                }
                if let Some(first) = entries.first() {
                    self.oldest = Some(first.id);
                }
                self.page = Some(Page { entries, more });
                return Ok(false);
            }
            Update::Snapshot { cursor, transcript } => {
                self.transcript = *transcript;
                cursor
            }
            Update::Changes { cursor, changes } => {
                for change in changes {
                    self.transcript.apply(&change).map_err(Error::Change)?;
                }
                cursor
            }
            Update::Unchanged { .. } => return Ok(false),
        });
        if let Some(first) = self.transcript.entries.first() {
            self.oldest = Some(self.oldest.map_or(first.id, |oldest| oldest.min(first.id)));
        }
        Ok(true)
    }

    /// `body` behind its `u32` length, sealed into one record, framed.
    fn request(&mut self, body: &[u8]) -> Result<Vec<u8>> {
        let len = u32::try_from(body.len()).map_err(|_| Error::Invalid)?;
        let plain = [&len.to_be_bytes()[..], body].concat();
        let record = self
            .transport
            .as_mut()
            .ok_or(Error::Invalid)?
            .seal(&plain, Instant::now())?;
        Ok(frame::encode(&record)?)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
