//! The share link a `sheprd://share` link carries: the page a guest watches a
//! shared session on, whose fragment is the secret that admits them. It is
//! checked here as strictly as the link around it, and never shown in a log:
//! its `Debug` leaves the fragment out.

use sheprd_chat_protocol::sharing::admission::{MAX_LINK_BYTES, VIEWER_PATH};
use url::Url;

/// An `https://…/share/#FRAGMENT` link, as the share's page gave it.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ShareLink {
    text: String,
    /// The relay's host, as the link names it.
    host: String,
}

impl ShareLink {
    /// The link, or `None` when it is not a share link: https only, no
    /// user or query, a path ending in `/share/`, and a fragment of
    /// base64url (with the dots a writer breaks long runs with), optionally
    /// after `s.` for a snapshot.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        if text.is_empty() || text.len() > MAX_LINK_BYTES || !text.is_ascii() {
            return None;
        }
        if text.chars().any(|c| c.is_ascii_control() || c == ' ') {
            return None;
        }
        let url = Url::parse(text).ok()?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || !url.path().ends_with(VIEWER_PATH)
        {
            return None;
        }
        let host = url.host_str().filter(|host| !host.is_empty())?.to_owned();
        let fragment = url.fragment()?;
        let encoded = fragment.strip_prefix("s.").unwrap_or(fragment);
        if encoded.is_empty()
            || !encoded
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            || !encoded.bytes().any(|b| b != b'.')
        {
            return None;
        }
        Some(Self {
            text: url.into(),
            host,
        })
    }

    /// The whole link, secret included: for the helper's standard input and
    /// the link that carries it, nothing else.
    pub(crate) fn expose(&self) -> &str {
        &self.text
    }

    /// The relay's host, which is not secret.
    pub(crate) fn host(&self) -> &str {
        &self.host
    }
}

impl std::fmt::Debug for ShareLink {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ShareLink")
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}
