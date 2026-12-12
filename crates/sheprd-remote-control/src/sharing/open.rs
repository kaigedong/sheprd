//! `share-open`: fetches a shared session's transcript for Sheprd, which
//! has no async runtime, from the link a guest opened in it. The same guest
//! protocol as the browser viewer's ([`sheprd_share_viewer::guest`]): a
//! static snapshot over HTTPS, or a live share through the relay over
//! WebSockets. It needs no daemon or state directory.

mod error;
mod history;
mod link;
mod live;

pub use error::Error;
pub use link::read as read_link;

use link::Link;
use serde::Serialize;
use sheprd_chat_protocol::{
    Transcript,
    sharing::{admission::MAX_LINK_BYTES, snapshot::MAX_STATIC_SNAPSHOT_BYTES},
};
use sheprd_relay::{Endpoint, wire::MAX_INVITATION};
use sheprd_share_viewer::guest::{self, Guest};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long opening a share may take in all.
pub const DEADLINE: Duration = Duration::from_secs(30);
/// The largest transcript printed, as JSON.
pub const MAX_TRANSCRIPT_BYTES: usize = 4 * 1024 * 1024;
/// The most the transcript itself may take, leaving room in
/// [`MAX_TRANSCRIPT_BYTES`] for the rest of [`Opened`]: the relay's URL,
/// no longer than a link, and the field names.
const TRANSCRIPT_ROOM: usize = MAX_TRANSCRIPT_BYTES - MAX_LINK_BYTES - 256;
/// The most entries printed: the live view and the older pages before it.
pub const MAX_ENTRIES: usize = 5_000;
/// What [`Opened`] says its shape is.
const OUTPUT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Live,
    Static,
}

/// What `share-open` prints: one JSON object.
#[derive(Debug, Serialize)]
pub struct Opened {
    version: u32,
    /// The relay's base URL, with a trailing slash.
    relay: String,
    mode: Mode,
    transcript: Transcript,
}

impl Opened {
    fn new(link: &Link, mode: Mode, transcript: Transcript) -> Result<Self, Error> {
        let opened = Self {
            version: OUTPUT_VERSION,
            relay: format!("{}/", link.base),
            mode,
            transcript,
        };
        let json = serde_json::to_vec(&opened).map_err(Error::Transcript)?;
        if json.len() > MAX_TRANSCRIPT_BYTES {
            return Err(Error::Limit);
        }
        Ok(opened)
    }

    #[must_use]
    pub fn mode(&self) -> Mode {
        self.mode
    }

    #[must_use]
    pub fn transcript(&self) -> &Transcript {
        &self.transcript
    }
}

/// Opens the share `text` links to. Blocking, for up to [`DEADLINE`].
pub fn run(text: &str) -> Result<Opened, Error> {
    let link = Link::parse(text)?;
    let net = link.relay.clone();
    fetch(&link, &net, Instant::now() + DEADLINE)
}

/// Opens `link`, reaching its relay at `net`: the link's own relay, or in
/// tests the same one over plain HTTP on loopback.
fn fetch(link: &Link, net: &Endpoint, deadline: Instant) -> Result<Opened, Error> {
    if let Some(id) = guest::static_id(&link.fragment) {
        let sealed = get(net, "snapshot", &id, MAX_STATIC_SNAPSHOT_BYTES, deadline)?;
        let snapshot =
            guest::open_static(&link.landing, &link.fragment, &sealed).map_err(Error::opening)?;
        if now_ms() >= snapshot.expires_ms {
            return Err(Error::Expired);
        }
        return Opened::new(link, Mode::Static, *snapshot.transcript);
    }
    let sealed = guest::invitation_id(&link.fragment)
        .map(|id| get(net, "invitation", &id, MAX_INVITATION, deadline))
        .transpose()?;
    let guest = Guest::new(&link.landing, &link.fragment, sealed).map_err(Error::opening)?;
    if now_ms() >= guest.expiry() {
        return Err(Error::Expired);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(Error::Runtime)?;
    let deadline = tokio::time::Instant::from_std(deadline);
    let transcript = runtime.block_on(live::read(guest, net, deadline))?;
    Opened::new(link, Mode::Live, transcript)
}

/// `GET {net}/v1/{kind}/{id}`: what the relay holds sealed under the
/// link's secret, which it never sees. Missing means the share is gone.
fn get(
    net: &Endpoint,
    kind: &str,
    id: &str,
    limit: usize,
    deadline: Instant,
) -> Result<Vec<u8>, Error> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(Error::Timeout);
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(remaining))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = agent
        .get(&format!("{net}/v1/{kind}/{id}"))
        .header("Cache-Control", "no-store")
        .call()
        .map_err(http)?;
    match response.status().as_u16() {
        200 => {}
        404 => return Err(Error::Gone),
        status => return Err(Error::Status(status)),
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(limit as u64)
        .read_to_vec()
        .map_err(http)?;
    if bytes.is_empty() {
        return Err(Error::Limit);
    }
    Ok(bytes)
}

fn http(error: ureq::Error) -> Error {
    match error {
        ureq::Error::BodyExceedsLimit(_) => Error::Limit,
        ureq::Error::Timeout(_) => Error::Timeout,
        error => Error::Http(Box::new(error)),
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
