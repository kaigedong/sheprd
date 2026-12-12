//! A share link as a guest reads it: an HTTPS relay, the viewer path with
//! an optional card id after it, and a `#fragment` holding the secret.

use super::Error;
use sheprd_chat_protocol::sharing::admission::{MAX_LINK_BYTES, VIEWER_PATH};
use sheprd_relay::Endpoint;
use std::{fmt, io::Read};

/// Reads the link from `input`: UTF-8, trimmed, at most
/// [`MAX_LINK_BYTES`] bytes. Surrounding whitespace counts toward a small
/// allowance only, so an endless stream is not read.
pub fn read(input: impl Read) -> Result<String, Error> {
    let limit = MAX_LINK_BYTES + 1024;
    let mut bytes = Vec::with_capacity(1024);
    input
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(Error::Io)?;
    if bytes.len() > limit {
        return Err(Error::Link);
    }
    String::from_utf8(bytes).map_err(|_| Error::Link)
}

pub(super) struct Link {
    /// The relay's base URL, canonical, without a trailing slash.
    pub(super) base: String,
    /// `base` and the viewer path: what the browser calls the landing.
    pub(super) landing: String,
    pub(super) fragment: String,
    pub(super) relay: Endpoint,
}

impl Link {
    pub(super) fn parse(text: &str) -> Result<Self, Error> {
        let text = text.trim();
        if text.is_empty() || text.len() > MAX_LINK_BYTES {
            return Err(Error::Link);
        }
        let (page, fragment) = text.split_once('#').ok_or(Error::Link)?;
        if fragment.is_empty() || fragment.bytes().any(|byte| !byte.is_ascii_graphic()) {
            return Err(Error::Link);
        }
        // A short link may name its preview card after the viewer path,
        // which the viewer ignores as the browser's landing does.
        let (landing, card) = page.split_at(page.rfind('/').ok_or(Error::Link)? + 1);
        if !card
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        {
            return Err(Error::Link);
        }
        let base = landing.strip_suffix(VIEWER_PATH).ok_or(Error::Link)?;
        if !base.starts_with("https://") {
            return Err(Error::Link);
        }
        let relay = Endpoint::parse(base).map_err(Error::Address)?;
        if !relay.is_secure() || relay.to_string() != base {
            return Err(Error::Link);
        }
        Ok(Self {
            base: base.to_owned(),
            landing: landing.to_owned(),
            fragment: fragment.to_owned(),
            relay,
        })
    }
}

/// The fragment is the share's secret: never shown.
impl fmt::Debug for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Link")
            .field("landing", &self.landing)
            .finish_non_exhaustive()
    }
}
