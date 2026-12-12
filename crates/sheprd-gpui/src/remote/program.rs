//! Finding a machine's `sheprd-remote-control` over SSH, without installing
//! it, for every script Sheprd runs against another machine's daemon.

/// The `/bin/sh` lines that set `program` to the machine's daemon program,
/// defined once beside the connection seam (`sheprd_client::link`).
pub(crate) use sheprd_client::find_remote_control as find_program;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
