use crate::Refusal;
use std::io;
use thiserror::Error;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Lost the connection to Sheprd Agent: {0}")]
    Io(#[source] io::Error),
    /// The bytes the guest sent are not the PNG it said they were. The
    /// guest is not trusted with what lands at the caller's path.
    #[error("Sheprd Agent sent a screenshot that is not a PNG")]
    NotPng,
    #[error("Sheprd Agent sent a screenshot this app cannot read")]
    Picture(#[source] base64::DecodeError),
    #[error("Sheprd Agent refused: {message}")]
    Refused { refusal: Refusal, message: String },
    #[error("Sheprd Agent sent a reply this app cannot read")]
    Reply(#[source] serde_json::Error),
    #[error("A message of {0} bytes is past the limit")]
    TooLarge(usize),
    #[error("Expected a JSON object from Sheprd Agent")]
    InvalidEnvelope,
}
