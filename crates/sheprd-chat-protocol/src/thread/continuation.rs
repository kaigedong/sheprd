//! One-shot, private launch data. The shell and process list see only a
//! fresh UUID. Never load a parent's thread file into a child's MCP tools.
use super::{Error, ThreadId};
use crate::{Agent, EntryId};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const OPTION: &str = "--continuation";
pub const MAX_QUOTE: usize = 48 * 1024;

/// Only the reference survives the launch. Names and pane ids can change.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Parent {
    pub thread: ThreadId,
    pub through: EntryId,
}

/// The native session and turn behind a completed Sheprd response.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CodexPoint {
    pub through: EntryId,
    pub session: uuid::Uuid,
    pub turn: uuid::Uuid,
}

#[derive(Deserialize, Serialize)]
pub struct Launch {
    #[serde(default)]
    pub fork: Option<CodexPoint>,
    pub agent: Agent,
    pub cwd: PathBuf,
    pub parent: Option<Parent>,
    pub quote: String,
}

impl Launch {
    fn path(dir: &Path, id: ThreadId) -> PathBuf {
        dir.join(format!("{id}.continuation"))
    }

    pub fn write(&self, dir: &Path, id: ThreadId) -> Result<(), Error> {
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() as u64 > super::MAX_RECORD_SIZE || self.quote.len() > MAX_QUOTE {
            return Err(Error::Size);
        }
        crate::private::write(dir, &Self::path(dir, id), &bytes)?;
        Ok(())
    }

    pub fn take(dir: &Path, id: ThreadId) -> Result<Self, Error> {
        let path = Self::path(dir, id);
        let bytes = crate::private::read_up_to(&path, super::MAX_RECORD_SIZE)?;
        std::fs::remove_file(path)?;
        if bytes.len() as u64 > super::MAX_RECORD_SIZE {
            return Err(Error::Size);
        }
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn discard(dir: &Path, id: ThreadId) {
        let _ = std::fs::remove_file(Self::path(dir, id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launch_is_consumed_once() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let id = ThreadId::random();
        let start = Launch {
            fork: None,
            agent: Agent::Claude,
            cwd: dir.path().into(),
            parent: None,
            quote: "prior text".into(),
        };
        start.write(dir.path(), id)?;
        assert_eq!(Launch::take(dir.path(), id)?.quote, start.quote);
        assert!(Launch::take(dir.path(), id).is_err());
        Ok(())
    }
}
