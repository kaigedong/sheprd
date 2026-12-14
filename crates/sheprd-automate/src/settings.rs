//! The host's own settings, from `config.toml` beside personal scripts:
//! caps for every script together, and which Herdr to drive.

use serde::Deserialize;
use sheprd_automation::report::{HostCaps, Terminals};
use std::{fs, io, path::Path};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", path.display())]
    Read {
        path: std::path::PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{}: {source}", path.display())]
    Write {
        path: std::path::PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{}: {source}", path.display())]
    Edit {
        path: std::path::PathBuf,
        #[source]
        source: Box<toml_edit::TomlError>,
    },
    #[error("{}: {source}", path.display())]
    Parse {
        path: std::path::PathBuf,
        #[source]
        source: toml::de::Error,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub caps: HostCaps,
    /// The Herdr session to drive; Herdr's default when `None`.
    pub herdr_session: Option<String>,
    /// The `herdr` binary; found on the usual paths when `None`.
    pub herdr: Option<std::path::PathBuf>,
    /// The `herdr-core` binary started when no core runs; found on the
    /// usual paths when `None`.
    pub herdr_core: Option<std::path::PathBuf>,
    /// The `gh` binary used for GitHub PR/issue queries; found on `PATH` when `None`.
    pub gh: Option<std::path::PathBuf>,
    /// The `sheprd` binary `pr_land` asks for Greptile reviews through; found
    /// beside this program or on `PATH` when `None`.
    pub sheprd: Option<std::path::PathBuf>,
    /// Which Herdr runs the agents; see `Drive::new` for the default.
    pub terminals: Option<Terminals>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    max_agents: Option<u32>,
    max_tokens_per_day: Option<u64>,
    herdr_session: Option<String>,
    herdr: Option<std::path::PathBuf>,
    herdr_core: Option<std::path::PathBuf>,
    gh: Option<std::path::PathBuf>,
    sheprd: Option<std::path::PathBuf>,
    terminals: Option<Terminals>,
}

impl Settings {
    /// Reads `path`; a missing file means the defaults.
    pub fn read(path: &Path) -> Result<Self, Error> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => {
                return Err(Error::Read {
                    path: path.to_owned(),
                    source,
                });
            }
        };
        let file = toml::from_str::<File>(&text).map_err(|source| Error::Parse {
            path: path.to_owned(),
            source,
        })?;
        let defaults = HostCaps::default();
        Ok(Self {
            caps: HostCaps {
                max_agents: file.max_agents.unwrap_or(defaults.max_agents),
                max_tokens_per_day: file
                    .max_tokens_per_day
                    .unwrap_or(defaults.max_tokens_per_day),
            },
            herdr_session: file.herdr_session.filter(|session| !session.is_empty()),
            herdr: file.herdr,
            herdr_core: file.herdr_core,
            gh: file.gh,
            sheprd: file.sheprd,
            terminals: file.terminals,
        })
    }
}

/// Sets `max_tokens_per_day` in the settings file at `path`, keeping every
/// other key and comment as written. The file is replaced whole, so the
/// daemon never reads half of it.
pub fn set_tokens_per_day(path: &Path, tokens: u64) -> Result<(), Error> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(Error::Read {
                path: path.to_owned(),
                source,
            });
        }
    };
    let mut document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|source| Error::Edit {
            path: path.to_owned(),
            source: Box::new(source),
        })?;
    // TOML integers are signed; a cap past i64::MAX is no cap at all.
    document["max_tokens_per_day"] = toml_edit::value(i64::try_from(tokens).unwrap_or(i64::MAX));
    let text = document.to_string();
    // Refuse to write what the daemon could not read back.
    toml::from_str::<File>(&text).map_err(|source| Error::Parse {
        path: path.to_owned(),
        source,
    })?;
    let write = |source| Error::Write {
        path: path.to_owned(),
        source,
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(write)?;
    }
    let tmp = path.with_extension(format!("toml.{}.tmp", std::process::id()));
    fs::write(&tmp, text).map_err(write)?;
    fs::rename(&tmp, path).map_err(write)
}

#[cfg(test)]
mod tests;
