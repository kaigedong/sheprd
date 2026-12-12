//! The guest of a read-only shared session: [`guest`] holds the protocol
//! without I/O, on every target, for Sheprd's native `share-open`; the
//! browser adapter wraps it for the viewer's dedicated worker. No Tokio or
//! host services.
mod error;
pub mod guest;
pub mod rich;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod browser;

pub use error::{Error, Result};
