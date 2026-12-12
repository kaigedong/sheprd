/// Why a shared session's link, invitation, or message was refused. The
/// browser adapter shows only three outcomes: [`Error::Version`],
/// [`Error::Closed`], and everything else as invalid.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("a change does not fit the transcript shown")]
    Change(#[source] sheprd_chat_protocol::Error),
    #[error("the host closed the tunnel")]
    Closed,
    #[error("a link part or message field is not base64url")]
    Decode(#[from] base64::DecodeError),
    #[error("the link's relay is not a relay address")]
    Endpoint(#[from] sheprd_relay::endpoint::Error),
    #[error("the link or a message is not what this guest accepts")]
    Invalid,
    #[error("a message is not the JSON its type needs")]
    Json(#[from] serde_json::Error),
    #[error("a key in the invitation is not a P-256 key")]
    Key(#[source] p256::ecdsa::Error),
    #[error("could not draw random bytes")]
    Random(#[source] getrandom::Error),
    #[error("the end-to-end tunnel failed")]
    Tunnel(#[from] sheprd_tunnel::Error),
    #[error("the share uses a protocol version this guest does not speak")]
    Version,
    // keep-sorted end
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
