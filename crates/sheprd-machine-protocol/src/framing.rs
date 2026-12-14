use crate::{Error, Request, Result};
use std::io::{Read, Write};

/// The vsock port the agent listens on.
pub const PORT: u32 = 7470;
/// The largest reply read: a screenshot of a large display, in base64.
pub const MAX_REPLY: usize = 64 << 20;

/// Sends `request` (with an optional authentication token for TCP transports)
/// and reads its reply.
pub fn exchange_with_auth(
    mut stream: impl Read + Write,
    request: &Request,
    auth: Option<&str>,
) -> Result<Vec<u8>> {
    let body = match auth {
        Some(token) => {
            let mut value = serde_json::to_value(request).map_err(Error::Reply)?;
            if let Some(map) = value.as_object_mut() {
                map.insert(
                    "auth".to_owned(),
                    serde_json::Value::String(token.to_owned()),
                );
            }
            serde_json::to_vec(&value).map_err(Error::Reply)?
        }
        None => serde_json::to_vec(request).map_err(Error::Reply)?,
    };
    let length = u32::try_from(body.len()).map_err(|_| Error::TooLarge(body.len()))?;
    stream.write_all(&length.to_be_bytes()).map_err(Error::Io)?;
    stream.write_all(&body).map_err(Error::Io)?;
    stream.flush().map_err(Error::Io)?;
    read_reply(stream)
}

/// Sends `request` and reads its reply.
pub fn exchange(stream: impl Read + Write, request: &Request) -> Result<Vec<u8>> {
    exchange_with_auth(stream, request, None)
}

/// Reads one length-prefixed body, rejecting oversized lengths before allocating.
pub fn read_reply(mut stream: impl Read) -> Result<Vec<u8>> {
    let mut prefix = [0; 4];
    stream.read_exact(&mut prefix).map_err(Error::Io)?;
    let length = u32::from_be_bytes(prefix) as usize;
    if length > MAX_REPLY {
        return Err(Error::TooLarge(length));
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body).map_err(Error::Io)?;
    Ok(body)
}
