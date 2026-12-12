//! The one registry of operations this host runs for a client's
//! `sheprd_client::link::Link`, whichever transport carried the call:
//! `sheprd-remote-control call NAME` over SSH, WSL, or this machine's shell,
//! and the phone's REST routes, which call the same handlers. Each operation
//! is written once, here, as Rust on the host.

pub(crate) mod checkpoints;

use serde::Serialize;
#[cfg(test)]
use serde::de::DeserializeOwned;
use sheprd_client::link::{
    Operation, Refusal, RefusalKind, Reply, ops::Capabilities, ops::Known, valid_name,
};

/// The largest request read: operations take names and paths, not files.
pub const MAX_REQUEST: u64 = 256 * 1024;

/// Every operation this host knows, as `capabilities` lists them.
const NAMES: &[&str] = &[
    Capabilities::NAME,
    sheprd_client::link::ops::CheckpointList::NAME,
    sheprd_client::link::ops::CheckpointRestore::NAME,
    sheprd_client::link::ops::CheckpointTake::NAME,
];

/// Runs the operation `name` with the JSON `request` and answers the reply
/// envelope's JSON: always an answer or a refusal, never nothing. Blocking.
pub fn call(name: &str, request: &[u8]) -> Vec<u8> {
    use sheprd_client::link::ops::{CheckpointList, CheckpointRestore, CheckpointTake};
    match name {
        Capabilities::NAME => run(request, |_: Capabilities| {
            Ok(Known {
                operations: NAMES.iter().map(|name| (*name).to_owned()).collect(),
            })
        }),
        CheckpointList::NAME => run(request, |op: CheckpointList| {
            checkpoints::list(&op.checkout.repo_key, &op.checkout.branch)
        }),
        CheckpointTake::NAME => run(request, |op: CheckpointTake| {
            checkpoints::take(|| checkpoints::find(&op.checkout), &op.label)
        }),
        CheckpointRestore::NAME => run(request, |op: CheckpointRestore| {
            checkpoints::restore(|| checkpoints::find(&op.checkout), &op.id)
        }),
        _ => {
            // Never echo a name that is not one: it reached us from a client.
            let shown = if valid_name(name) { name } else { "that" };
            encode::<()>(Reply::Refused(Refusal::new(
                RefusalKind::UnknownOperation,
                format!("this host does not know {shown}; update Sheprd here"),
            )))
        }
    }
}

/// Decodes `O`, runs `handle`, and encodes its reply.
fn run<O: Operation>(
    request: &[u8],
    handle: impl FnOnce(O) -> Result<O::Answer, Refusal>,
) -> Vec<u8> {
    let reply = match serde_json::from_slice::<O>(request) {
        Ok(op) => match handle(op) {
            Ok(answer) => Reply::Ok(answer),
            Err(refusal) => Reply::Refused(refusal),
        },
        Err(_) => Reply::Refused(Refusal::new(
            RefusalKind::BadRequest,
            format!("that is not a {} request", O::NAME),
        )),
    };
    encode(reply)
}

fn encode<T: Serialize>(reply: Reply<T>) -> Vec<u8> {
    serde_json::to_vec(&reply).unwrap_or_else(|_| {
        // An answer that cannot be written is the host's failure, said in
        // a reply that always can be.
        br#"{"refused":{"kind":"failed","message":"the answer could not be written"}}"#.to_vec()
    })
}

/// Decodes a reply, for the REST routes and tests that call [`call`].
#[cfg(test)]
pub(crate) fn decode<T: DeserializeOwned>(reply: &[u8]) -> Reply<T> {
    serde_json::from_slice(reply).unwrap_or_else(|error| panic!("a reply: {error}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
