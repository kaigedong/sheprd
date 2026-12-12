//! One seam for every remote connection (`docs/hosts-without-ssh-plan.md`,
//! One connection seam): a feature reaches a host through its [`Link`] and
//! never names a transport. SSH, WSL, and this machine share one shell
//! implementation ([`ShellLink`]); the relay API without SSH is another, and
//! a future transport is one more implementation of the same trait.
//!
//! Operations are typed ([`Operation`]), defined once here and shared by
//! this client and the host's daemon, whose one registry runs them whichever
//! transport carried the request.

mod error;
pub mod ops;
mod shell;

pub use error::{Error, Refusal, RefusalKind};
pub use shell::ShellLink;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::time::Duration;

/// How a host is reached, for the sidebar and for logs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Via {
    /// This machine.
    Local,
    /// A validated `[user@]host` SSH target.
    Ssh(String),
    /// A WSL distribution on this Windows machine.
    Wsl(String),
}

/// Bounds for one operation's run on the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallLimits {
    /// The most answer bytes accepted.
    pub output: u64,
    /// The longest time the host may stay silent.
    pub idle: Duration,
}

/// One host as this client reaches it. Sheprd keeps one per saved host;
/// every feature goes through it. Object-safe: hold `Arc<dyn Link>`.
pub trait Link: Send + Sync {
    /// How the host is reached.
    fn via(&self) -> Via;

    /// Runs the operation called `name` on the host: its request's JSON in,
    /// the host's reply envelope's JSON out, within `limits`. Blocking:
    /// never call it on the UI thread. Prefer [`LinkExt::call`].
    fn call_raw(&self, name: &str, request: &[u8], limits: CallLimits) -> Result<Vec<u8>, Error>;
}

/// One typed operation: its request is the implementing type.
pub trait Operation: Serialize + DeserializeOwned {
    /// The name every transport sends, such as `checkpoint.list`.
    const NAME: &'static str;
    const LIMITS: CallLimits;
    type Answer: Serialize + DeserializeOwned;
}

/// What the host sends back for one call, whatever carried it: the answer,
/// or why it refused.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply<T> {
    Ok(T),
    Refused(Refusal),
}

/// Typed calls for any [`Link`].
pub trait LinkExt: Link {
    /// Runs `operation` on the host and reads its answer. Blocking.
    fn call<O: Operation>(&self, operation: &O) -> Result<O::Answer, Error> {
        let request = serde_json::to_vec(operation).map_err(Error::Encode)?;
        let reply = self.call_raw(O::NAME, &request, O::LIMITS)?;
        match serde_json::from_slice(&reply).map_err(Error::Decode)? {
            Reply::Ok(answer) => Ok(answer),
            Reply::Refused(refusal) => Err(Error::Refused(refusal)),
        }
    }
}

impl<L: Link + ?Sized> LinkExt for L {}

/// A name an operation may have: short, lowercase, dotted words. Checked
/// before a name reaches a host's command line or a route.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
        })
        && !name.starts_with(['.', '-'])
}

/// Host scripts need a POSIX client, as `run_script` does.
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
