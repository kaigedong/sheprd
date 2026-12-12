//! Why `share-open` could not show a share, and the exit code that says so.
//! No variant's message carries the link, its fragment, or a key.

use sheprd_relay::client_ws;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("the relay address in the link is not usable")]
    Address(#[source] sheprd_relay::endpoint::Error),
    #[error("the host closed the shared session")]
    Closed,
    #[error("the share has expired")]
    Expired,
    #[error("the share has ended")]
    Gone,
    #[error("could not reach the relay")]
    Http(#[source] Box<ureq::Error>),
    #[error("the share link is damaged or not one this version can open")]
    Invalid(#[source] sheprd_share_viewer::Error),
    #[error("the session stream failed")]
    Io(#[source] std::io::Error),
    #[error("the relay or host sent more than a share holds")]
    Limit,
    #[error("not a Sheprd share link")]
    Link,
    #[error("the shared session sent something this version does not accept")]
    Protocol(#[source] sheprd_share_viewer::Error),
    #[error("could not reach the shared session")]
    Relay(#[source] client_ws::Error),
    #[error("could not start the network runtime")]
    Runtime(#[source] std::io::Error),
    #[error("the relay answered HTTP {0}")]
    Status(u16),
    #[error("the relay or host did not answer in time")]
    Timeout,
    #[error("could not write the transcript")]
    Transcript(#[source] serde_json::Error),
    #[error("the share needs a newer Sheprd")]
    Version,
    // keep-sorted end
}

impl Error {
    /// The process exit code: 2 not a share link, 3 gone, 4 expired,
    /// 5 offline, 6 a newer protocol, 1 anything else.
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Address(_) | Self::Invalid(_) | Self::Link => 2,
            Self::Gone => 3,
            Self::Expired => 4,
            Self::Closed | Self::Http(_) | Self::Io(_) | Self::Status(_) | Self::Timeout => 5,
            Self::Relay(error) => match error {
                client_ws::Error::Malformed | client_ws::Error::Framing(_) => 1,
                _ => 5,
            },
            Self::Version => 6,
            Self::Limit | Self::Protocol(_) | Self::Runtime(_) | Self::Transcript(_) => 1,
        }
    }

    /// The guest refused the link or what the relay held for it.
    pub(super) fn opening(error: sheprd_share_viewer::Error) -> Self {
        match error {
            sheprd_share_viewer::Error::Version => Self::Version,
            error => Self::Invalid(error),
        }
    }

    /// The guest refused what the host sent once connected.
    pub(super) fn session(error: sheprd_share_viewer::Error) -> Self {
        match error {
            sheprd_share_viewer::Error::Version => Self::Version,
            sheprd_share_viewer::Error::Closed => Self::Closed,
            error => Self::Protocol(error),
        }
    }
}
