//! Why a call through a [`super::Link`] has no answer: the transport failed,
//! or the host refused.

use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("the host's answer was not understood")]
    Decode(#[source] serde_json::Error),
    #[error("the request could not be written")]
    Encode(#[source] serde_json::Error),
    #[error("that is not an operation name")]
    Name,
    #[error("Sheprd's remote control is not installed on this host")]
    NoRemoteControl,
    #[error("{0}")]
    Refused(Refusal),
    #[error("Sheprd's remote control on this host is too old for this; update Sheprd there")]
    TooOld,
    #[error(transparent)]
    Transport(#[from] crate::Error),
    // keep-sorted end
}

impl Error {
    /// Whether the host never ran the operation because it cannot: it
    /// does not know it, its `sheprd-remote-control` predates `call`, or it
    /// has none. Only then may a feature fall back to its old script: any
    /// other failure may have happened after a write began, so it is never
    /// retried another way.
    pub fn unsupported(&self) -> bool {
        matches!(
            self,
            Self::NoRemoteControl
                | Self::TooOld
                | Self::Refused(Refusal {
                    kind: RefusalKind::UnknownOperation,
                    ..
                })
        )
    }
}

/// The host's refusal, with words a person can read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct Refusal {
    pub kind: RefusalKind,
    pub message: String,
}

impl Refusal {
    pub fn new(kind: RefusalKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

/// What kind of refusal, so a client can react without reading words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusalKind {
    // keep-sorted start
    /// The request was malformed or out of bounds.
    BadRequest,
    /// Another change runs on the same target.
    Busy,
    /// The target's state does not allow it now.
    Conflict,
    /// It ran and failed.
    Failed,
    /// The target does not exist.
    NotFound,
    /// This host does not know the operation: it is older than the client.
    UnknownOperation,
    // keep-sorted end
}
