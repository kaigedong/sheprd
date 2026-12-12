//! `sheprd://` links (and installed `herdr-gpui://` links): what the shell hands the app when the user
//! picks a jump list entry, clicks a notification, or follows a link from a
//! browser or another app.
//!
//! A link is untrusted input. Any web page can link one, and any local
//! process can send one, so this is the only parser and it accepts exactly:
//!
//! - `sheprd://open?path=PATH`: a local checkout or worktree to show;
//! - `sheprd://device?id=ID`: a device (host) to switch to;
//! - `sheprd://notification?tag=TAG`: the notification that was clicked;
//! - `sheprd://relay?endpoint=ENDPOINT&token=TOKEN`: a private relay and its
//!   listen token, from sheprd.org/relay once it deployed one, offered in
//!   Settings for the user to add;
//! - `sheprd://share?link=LINK`: a session someone shared, from its page's
//!   Continue in Sheprd button. `LINK` is the page's `https://…/share/#…`
//!   link, whose fragment is the secret that admits a guest, so it is never
//!   logged or shown. Following it opens a sheet that reads the session and
//!   asks before starting a chat; nothing is sent to an agent until the user
//!   sends the draft the chat opens with.
//!
//! Nothing else: no other parts, no unknown or repeated parameters, bounded
//! lengths, and no control characters. A link names something to show; it
//! never carries a command, and the app never runs one because of it. A
//! relay is only added once the user clicks Add.

pub(crate) mod follow;
#[cfg(any(test, windows, target_os = "linux"))]
pub(crate) mod handoff;
mod share;
#[cfg(test)]
mod tests;

pub(crate) use share::ShareLink;

use crate::remote::relay_token::ListenToken;
use std::path::{Path, PathBuf};
use url::Url;

pub(crate) const SCHEME: &str = "sheprd";
const SCHEMES: &[&str] = &[SCHEME, "herdr-gpui"];
/// Bytes in a whole link. Browsers allow far more; nothing here needs it.
const MAX_LINK: usize = 4096;
/// Bytes in a whole `share` link: a share link of up to
/// [`MAX_LINK_BYTES`](sheprd_chat_protocol::sharing::admission::MAX_LINK_BYTES)
/// carries its sealed envelope in the fragment, and percent-encoding can
/// triple it.
const MAX_SHARE: usize = 3 * sheprd_chat_protocol::sharing::admission::MAX_LINK_BYTES + 64;
const MAX_PATH: usize = 1024;
const MAX_DEVICE: usize = 256;
const MAX_TAG: usize = 512;
const MAX_ENDPOINT: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Link {
    Open {
        path: PathBuf,
    },
    Device {
        id: String,
    },
    Notification {
        tag: String,
    },
    /// `relay` as `[remote] relays` would keep it.
    Relay {
        relay: String,
        token: ListenToken,
    },
    /// A shared session's page, to continue it in a new chat.
    Share {
        link: ShareLink,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Error {
    #[error("the link is longer than {MAX_LINK} bytes")]
    TooLong,
    #[error("not a {SCHEME}:// link")]
    Scheme,
    #[error("the link is malformed")]
    Malformed(#[source] url::ParseError),
    #[error("the link has a part {SCHEME}:// links never have")]
    UnexpectedPart,
    #[error("unknown link action {0:?}")]
    UnknownAction(String),
    #[error("unknown link parameter {0:?}")]
    UnknownParameter(String),
    #[error("the link repeats {0}")]
    DuplicateParameter(&'static str),
    #[error("the link needs {0}")]
    MissingParameter(&'static str),
    #[error("the link's path is not an absolute local path")]
    Path,
    #[error("the link's device is not a device ID")]
    Device,
    #[error("the link's notification is not one this app posts")]
    Tag,
    #[error("the link's relay is not a relay address")]
    Relay,
    #[error("the link's listen token is not one")]
    Token,
    #[error("the link's shared session link is not one")]
    Share,
}

/// Whether a command-line argument is a link rather than an option, so a
/// malformed one is reported as a link instead of an unknown option.
pub(crate) fn is_link(argument: &std::ffi::OsStr) -> bool {
    let bytes = argument.as_encoded_bytes();
    SCHEMES.iter().any(|scheme| {
        bytes.len() > scheme.len()
            && bytes[..scheme.len()].eq_ignore_ascii_case(scheme.as_bytes())
            && bytes[scheme.len()] == b':'
    })
}

impl Link {
    pub(crate) fn parse(text: &str) -> Result<Self, Error> {
        if text.len() > MAX_SHARE {
            return Err(Error::TooLong);
        }
        let url = Url::parse(text).map_err(Error::Malformed)?;
        if !SCHEMES.contains(&url.scheme()) {
            return Err(Error::Scheme);
        }
        // Only a share link carries a sealed envelope; the others stay short.
        if text.len() > MAX_LINK && url.host_str() != Some("share") {
            return Err(Error::TooLong);
        }
        if !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || url.fragment().is_some()
            || !matches!(url.path(), "" | "/")
        {
            return Err(Error::UnexpectedPart);
        }
        let action = url.host_str().unwrap_or_default();
        if !matches!(
            action,
            "open" | "device" | "notification" | "relay" | "share"
        ) {
            return Err(Error::UnknownAction(crate::notifications::safe_text(
                action, 64,
            )));
        }
        let mut parameters = Parameters::default();
        for (key, value) in url.query_pairs() {
            parameters.add(&key, value.into_owned())?;
        }
        match action {
            "open" => {
                parameters.only(&["path"])?;
                Ok(Self::Open {
                    path: local_path(&parameters.take("path")?)?,
                })
            }
            "device" => {
                parameters.only(&["id"])?;
                let id = parameters.take("id")?;
                if id.len() > MAX_DEVICE || !id.chars().all(|c| c.is_ascii_graphic()) {
                    return Err(Error::Device);
                }
                Ok(Self::Device { id })
            }
            "notification" => {
                parameters.only(&["tag"])?;
                let tag = parameters.take("tag")?;
                // `herdr:` for daemon notices, `herdr-preview:` for the QA one.
                if tag.len() > MAX_TAG
                    || !tag.starts_with("herdr")
                    || tag.chars().any(crate::notifications::unsafe_char)
                {
                    return Err(Error::Tag);
                }
                Ok(Self::Notification { tag })
            }
            "relay" => {
                parameters.only(&["endpoint", "token"])?;
                let endpoint = parameters.take("endpoint")?;
                if endpoint.len() > MAX_ENDPOINT {
                    return Err(Error::Relay);
                }
                let relay =
                    crate::config::remote::relay_address(&endpoint).map_err(|_| Error::Relay)?;
                let token =
                    ListenToken::parse(&parameters.take("token")?).map_err(|_| Error::Token)?;
                Ok(Self::Relay { relay, token })
            }
            "share" => {
                parameters.only(&["link"])?;
                let link = ShareLink::parse(&parameters.take("link")?).ok_or(Error::Share)?;
                Ok(Self::Share { link })
            }
            other => Err(Error::UnknownAction(crate::notifications::safe_text(
                other, 64,
            ))),
        }
    }

    /// The link as text, which [`Link::parse`] reads back to the same link.
    pub(crate) fn to_url(&self) -> String {
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        let action = match self {
            Self::Open { path } => {
                query.append_pair("path", &path.to_string_lossy());
                "open"
            }
            Self::Device { id } => {
                query.append_pair("id", id);
                "device"
            }
            Self::Notification { tag } => {
                query.append_pair("tag", tag);
                "notification"
            }
            Self::Relay { relay, token } => {
                query.append_pair("endpoint", relay);
                query.append_pair("token", token.expose());
                "relay"
            }
            Self::Share { link } => {
                query.append_pair("link", link.expose());
                "share"
            }
        };
        let query = query.finish();
        format!("{SCHEME}://{action}?{query}")
    }
}

/// The query, each key at most once.
#[derive(Default)]
struct Parameters(Vec<(&'static str, String)>);

const KEYS: &[&str] = &["endpoint", "id", "link", "path", "tag", "token"];

impl Parameters {
    fn add(&mut self, key: &str, value: String) -> Result<(), Error> {
        let Some(key) = KEYS.iter().copied().find(|known| *known == key) else {
            return Err(Error::UnknownParameter(crate::notifications::safe_text(
                key, 64,
            )));
        };
        if self.0.iter().any(|(seen, _)| *seen == key) {
            return Err(Error::DuplicateParameter(key));
        }
        self.0.push((key, value));
        Ok(())
    }

    /// Refuses a key this action does not take.
    fn only(&self, allowed: &[&str]) -> Result<(), Error> {
        match self.0.iter().find(|(key, _)| !allowed.contains(key)) {
            Some((key, _)) => Err(Error::UnknownParameter((*key).to_owned())),
            None => Ok(()),
        }
    }

    fn take(&mut self, key: &'static str) -> Result<String, Error> {
        let at = self
            .0
            .iter()
            .position(|(seen, _)| *seen == key)
            .ok_or(Error::MissingParameter(key))?;
        Ok(self.0.swap_remove(at).1)
    }
}

/// An absolute path on this machine, refusing anything that would reach
/// another one or a device: on Windows, a drive path only, never a UNC or
/// `\\?\` path, since merely looking at `\\server\share` sends the user's
/// credentials to that server. No `..`, so what is shown is what is opened.
fn local_path(text: &str) -> Result<PathBuf, Error> {
    if text.is_empty() || text.len() > MAX_PATH || text.chars().any(char::is_control) {
        return Err(Error::Path);
    }
    if !platform_path(text) {
        return Err(Error::Path);
    }
    let path = Path::new(text);
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
    {
        return Err(Error::Path);
    }
    Ok(path.to_owned())
}

#[cfg(windows)]
fn platform_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
        // A second colon names an alternate data stream; the others are
        // never in a Windows file name.
        && !text[2..].contains([':', '<', '>', '"', '|', '?', '*'])
}

#[cfg(not(windows))]
fn platform_path(text: &str) -> bool {
    text.starts_with('/') && !text.starts_with("//")
}
