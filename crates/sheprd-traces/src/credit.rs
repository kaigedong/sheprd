//! The credit ledger: how full each plan's limit windows read over time, and
//! the model and thinking level each chat prompt ran with. Plans report only
//! a percentage per window, never a price per token; lining these reads up
//! with the token usage the index keeps is how Sheprd learns what each model
//! and thinking level costs in plan credit.
//!
//! It is its own private SQLite file beside the index (`credit.sqlite3`),
//! kept on this host only, so the index's schema and replication are left as
//! they are. Rows older than [`RETENTION_MS`] are dropped when it opens.
//! Every call blocks on disk I/O; callers keep it off the UI thread.

pub mod chat;
pub mod estimate;

use crate::{Error, Result};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub const FILE: &str = "credit.sqlite3";
/// The newest ledger schema this build reads and writes.
pub const SCHEMA_VERSION: i64 = 1;
/// How long rows are kept, in milliseconds: 60 days.
pub const RETENTION_MS: i64 = 60 * 24 * 60 * 60 * 1000;
/// The most rows one read returns.
pub const MAX_ROWS: usize = 10_000;
/// Writers are background telemetry: a busy ledger drops the write rather
/// than holding up the chat or the usage reader.
const BUSY_TIMEOUT: Duration = Duration::from_millis(500);
/// Strings come from agents and services; none is kept longer than this.
const MAX_TEXT: usize = 200;

const SCHEMA_V1: &str = "
CREATE TABLE IF NOT EXISTS plan_reads (
    at INTEGER NOT NULL,
    host TEXT NOT NULL,
    provider TEXT NOT NULL,
    account TEXT,
    window TEXT NOT NULL,
    used REAL NOT NULL,
    resets_at INTEGER,
    length_s INTEGER
);
CREATE INDEX IF NOT EXISTS plan_reads_at ON plan_reads(at);
CREATE TABLE IF NOT EXISTS turn_settings (
    at INTEGER NOT NULL,
    agent TEXT NOT NULL,
    session TEXT NOT NULL,
    model TEXT,
    effort TEXT
);
CREATE INDEX IF NOT EXISTS turn_settings_at ON turn_settings(at);
";

/// One limit window as a plan's service reported it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlanRead {
    /// Unix milliseconds when the answer came.
    pub at: i64,
    /// The machine whose sign-in was read, such as `local` or an SSH target.
    pub host: String,
    /// The provider's stable id, such as `claude`.
    pub provider: String,
    /// The signed-in account, when the service names it.
    pub account: Option<String>,
    /// The window, such as `session`, `weekly`, or a service's own name.
    pub window: String,
    /// Percent of the window used, 0 to 100.
    pub used: f64,
    /// Unix milliseconds when the window resets, when known.
    pub resets_at: Option<i64>,
    /// The window's length in seconds, when known.
    pub length_s: Option<i64>,
}

/// The settings one chat prompt was sent with.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TurnSetting {
    /// Unix milliseconds when the prompt went to the agent.
    pub at: i64,
    /// The agent's display name, such as `Claude`.
    pub agent: String,
    /// The agent's own session id, which the index keeps as `native_id`.
    pub session: String,
    /// The model choice's id, when the agent offers one.
    pub model: Option<String>,
    /// The thinking level choice's id, when the agent offers one.
    pub effort: Option<String>,
}

/// The ledger file, or `None` without a state directory.
pub fn path() -> Option<PathBuf> {
    Some(crate::path()?.with_file_name(FILE))
}

/// The ledger, open.
#[derive(Debug)]
pub struct Ledger {
    connection: Connection,
}

impl Ledger {
    /// Opens `path`, creating the private directory and file when missing,
    /// migrates it, and drops rows older than [`RETENTION_MS`] before `now`.
    pub fn open(path: &Path, now: i64) -> Result<Self> {
        sheprd_client::private_file::prepare(path)?;
        Self::with(Connection::open(path)?, now)
    }

    #[cfg(test)]
    pub(crate) fn in_memory(now: i64) -> Result<Self> {
        Self::with(Connection::open_in_memory()?, now)
    }

    fn with(connection: Connection, now: i64) -> Result<Self> {
        connection.busy_timeout(BUSY_TIMEOUT)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        let found: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if found > SCHEMA_VERSION {
            return Err(Error::NewerSchema {
                found,
                known: SCHEMA_VERSION,
            });
        }
        if found < SCHEMA_VERSION {
            connection.execute_batch(SCHEMA_V1)?;
            connection.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        let cutoff = now.saturating_sub(RETENTION_MS);
        connection.execute("DELETE FROM plan_reads WHERE at < ?1", [cutoff])?;
        connection.execute("DELETE FROM turn_settings WHERE at < ?1", [cutoff])?;
        Ok(Self { connection })
    }

    /// Keeps `reads` in one transaction.
    pub fn record_reads(&mut self, reads: &[PlanRead]) -> Result<()> {
        let tx = self.connection.transaction()?;
        {
            let mut insert = tx.prepare_cached(
                "INSERT INTO plan_reads (at, host, provider, account, window, used,
                    resets_at, length_s)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for read in reads {
                insert.execute(params![
                    read.at,
                    bounded(&read.host),
                    bounded(&read.provider),
                    read.account.as_deref().map(bounded),
                    bounded(&read.window),
                    read.used.clamp(0., 100.),
                    read.resets_at,
                    read.length_s,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Keeps the settings one prompt was sent with.
    pub fn record_turn(&self, turn: &TurnSetting) -> Result<()> {
        self.connection
            .prepare_cached(
                "INSERT INTO turn_settings (at, agent, session, model, effort)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?
            .execute(params![
                turn.at,
                bounded(&turn.agent),
                bounded(&turn.session),
                turn.model.as_deref().map(bounded),
                turn.effort.as_deref().map(bounded),
            ])?;
        Ok(())
    }

    /// Plan reads at or after `since`, oldest first, at most `limit` of the
    /// newest.
    pub fn reads(&self, since: i64, limit: usize) -> Result<Vec<PlanRead>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT at, host, provider, account, window, used, resets_at, length_s
             FROM (SELECT rowid AS id, * FROM plan_reads WHERE at >= ?1
                   ORDER BY at DESC, id DESC LIMIT ?2)
             ORDER BY at, id",
        )?;
        let rows = statement.query_map(params![since, limit.min(MAX_ROWS) as i64], |row| {
            Ok(PlanRead {
                at: row.get(0)?,
                host: row.get(1)?,
                provider: row.get(2)?,
                account: row.get(3)?,
                window: row.get(4)?,
                used: row.get(5)?,
                resets_at: row.get(6)?,
                length_s: row.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Prompt settings at or after `since`, oldest first, at most `limit` of
    /// the newest.
    pub fn turns(&self, since: i64, limit: usize) -> Result<Vec<TurnSetting>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT at, agent, session, model, effort
             FROM (SELECT rowid AS id, * FROM turn_settings WHERE at >= ?1
                   ORDER BY at DESC, id DESC LIMIT ?2)
             ORDER BY at, id",
        )?;
        let rows = statement.query_map(params![since, limit.min(MAX_ROWS) as i64], |row| {
            Ok(TurnSetting {
                at: row.get(0)?,
                agent: row.get(1)?,
                session: row.get(2)?,
                model: row.get(3)?,
                effort: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// Days of history the estimate learns from.
pub const LEARN_DAYS: i64 = 14;
/// The most replies the estimate reads.
const MAX_REPLIES: usize = 100_000;

/// Learns what credit each model and thinking level costs from `ledger` and
/// this computer's replies in `store`, over the last [`LEARN_DAYS`].
pub fn learn(store: &crate::Store, ledger: &Ledger, now: i64) -> Result<estimate::Estimate> {
    let since = now.saturating_sub(LEARN_DAYS * 24 * 60 * 60 * 1000);
    let reads = ledger.reads(since, MAX_ROWS)?;
    let turns = ledger.turns(since, MAX_ROWS)?;
    let replies = store.local_replies(since, MAX_REPLIES)?;
    Ok(estimate::estimate(&reads, &turns, &replies, now))
}

/// `text` cut to [`MAX_TEXT`] bytes on a character boundary.
fn bounded(text: &str) -> &str {
    if text.len() <= MAX_TEXT {
        return text;
    }
    let mut end = MAX_TEXT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests;
