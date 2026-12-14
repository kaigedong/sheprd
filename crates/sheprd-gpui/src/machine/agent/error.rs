use crate::machine::Name;
use std::{io, path::PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Lost the connection to Sheprd Agent: {0}")]
    Io(#[source] io::Error),
    #[error(transparent)]
    Protocol(#[from] sheprd_machine_protocol::Error),
    #[error("{0} is not running")]
    NotRunning(Name),
    /// What Virtualization said, as its message: an `NSError` cannot leave
    /// the main thread.
    #[error("Sheprd Agent does not answer in {name}: {reason}")]
    Unreachable { name: Name, reason: String },
    #[error("{}: {source}", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}
