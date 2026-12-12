//! The `usage` table: one row per model reply, written with the reply's
//! session, and the reads that fold a range of it into a summary.

use crate::{
    Result, Store,
    usage::{
        Speed, Tokens, Usage,
        summary::{self, Machine, Query, Row, Summary},
    },
};
use rusqlite::{Connection, Transaction, params};

/// Schema 4: per-reply usage, and whether a file's cursor has counted it
/// from the file's start. Cursors written before it re-read their file's
/// usage once.
const SCHEMA_V4: &str = "
CREATE TABLE IF NOT EXISTS usage (
    session_id TEXT NOT NULL REFERENCES sessions(session_id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    at INTEGER NOT NULL,
    model TEXT NOT NULL,
    speed TEXT NOT NULL,
    input INTEGER NOT NULL,
    cache_write_5m INTEGER NOT NULL,
    cache_write_1h INTEGER NOT NULL,
    cache_read INTEGER NOT NULL,
    output INTEGER NOT NULL,
    reasoning INTEGER NOT NULL,
    PRIMARY KEY (session_id, seq)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS usage_at ON usage(at);
";

pub(crate) fn migrate(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(SCHEMA_V4)?;
    let counted: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('file_cursors') WHERE name = 'counted')",
        [],
        |row| row.get(0),
    )?;
    if !counted {
        tx.execute_batch(
            "ALTER TABLE file_cursors ADD COLUMN counted INTEGER NOT NULL DEFAULT 0;",
        )?;
    }
    Ok(())
}

/// Adds `rows` to `session_id`; a row already kept is left as it is.
pub(crate) fn insert(tx: &Transaction<'_>, session_id: &str, rows: &[Usage]) -> Result<()> {
    let mut insert = tx.prepare_cached(
        "INSERT OR IGNORE INTO usage (session_id, seq, at, model, speed, input,
            cache_write_5m, cache_write_1h, cache_read, output, reasoning)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
    )?;
    for row in rows {
        let t = &row.tokens;
        insert.execute(params![
            session_id,
            row.seq,
            row.at,
            row.model,
            row.speed.as_str(),
            t.input,
            t.cache_write_5m,
            t.cache_write_1h,
            t.cache_read,
            t.output,
            t.reasoning,
        ])?;
    }
    Ok(())
}

pub(crate) fn delete(tx: &Transaction<'_>, session_id: &str) -> Result<()> {
    tx.execute("DELETE FROM usage WHERE session_id = ?1", [session_id])?;
    Ok(())
}

/// `session_id`'s rows from `seq` on, oldest first.
pub(crate) fn usage_on(
    connection: &Connection,
    session_id: &str,
    from: i64,
    limit: usize,
) -> Result<Vec<Usage>> {
    let mut statement = connection.prepare_cached(
        "SELECT seq, at, model, speed, input, cache_write_5m, cache_write_1h, cache_read,
                output, reasoning
         FROM usage WHERE session_id = ?1 AND seq >= ?2 ORDER BY seq LIMIT ?3",
    )?;
    let rows = statement.query_map(params![session_id, from, limit as i64], |row| {
        let speed: String = row.get(3)?;
        Ok(Usage {
            seq: row.get(0)?,
            at: row.get(1)?,
            model: row.get(2)?,
            speed: Speed::parse(&speed),
            tokens: tokens(row, 4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn tokens(row: &rusqlite::Row<'_>, from: usize) -> rusqlite::Result<Tokens> {
    Ok(Tokens {
        input: row.get(from)?,
        cache_write_5m: row.get(from + 1)?,
        cache_write_1h: row.get(from + 2)?,
        cache_read: row.get(from + 3)?,
        output: row.get(from + 4)?,
        reasoning: row.get(from + 5)?,
    })
}

impl Store {
    /// Token usage over `query`'s span, with the span before it for the
    /// change, folded for the Usage screens.
    pub fn usage_summary(&self, query: &Query) -> Result<Summary> {
        let tx = super::read_transaction(&self.connection)?;
        let current = rows(&tx, query)?;
        let previous = rows(&tx, &query.previous())?;
        let machines = machines(&tx, query)?;
        drop(tx);
        Ok(summary::fold(
            query,
            &current,
            summary::totals(&previous),
            machines,
        ))
    }
}

/// Aggregate replies before joining session metadata. The same groups
/// feed the chart, session counts, and ranking, so even a long session's
/// title and directory stay out of the per-reply sort.
fn rows(connection: &Connection, query: &Query) -> Result<Vec<Row>> {
    let mut statement = connection.prepare_cached(
        "WITH buckets AS (
            SELECT session_id, (?4 + ((at - ?4) / ?5) * ?5) AS bucket, model, speed,
                   sum(input) AS input, sum(cache_write_5m) AS write_5m,
                   sum(cache_write_1h) AS write_1h, sum(cache_read) AS cache_read,
                   sum(output) AS output, sum(reasoning) AS reasoning
            FROM usage WHERE at >= ?1 AND at <= ?2
              AND (?3 IS NULL OR session_id IN (SELECT session_id FROM sessions WHERE host_id = ?3))
            GROUP BY session_id, bucket, model, speed
         )
         SELECT b.bucket, s.host_id, h.label, s.agent, b.model, b.speed, s.cwd,
                b.input, b.write_5m, b.write_1h, b.cache_read, b.output, b.reasoning,
                s.session_id, s.title, s.started_at, s.updated_at
         FROM buckets b JOIN sessions s USING (session_id) JOIN hosts h USING (host_id)
         ORDER BY b.bucket, s.host_id, s.agent, b.model, b.speed, s.cwd, b.session_id",
    )?;
    // The first boundary is at or before every reply, so integer division
    // rounds down even for negative UTC offsets.
    let first = query.bucket_of(query.since);
    let step = query.range.bucket().millis();
    let rows = statement.query_map(
        params![query.since, query.until, query.host, first, step],
        |row| {
            let speed: String = row.get(5)?;
            Ok(Row {
                bucket: row.get(0)?,
                host_id: row.get(1)?,
                host: row.get(2)?,
                agent: row.get(3)?,
                model: row.get(4)?,
                speed: Speed::parse(&speed),
                cwd: row.get(6)?,
                tokens: tokens(row, 7)?,
                id: row.get(13)?,
                title: row.get(14)?,
                started_at: row.get(15)?,
                updated_at: row.get(16)?,
            })
        },
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Every machine with usage in the span, whichever one `query` chose.
fn machines(connection: &Connection, query: &Query) -> Result<Vec<Machine>> {
    let mut statement = connection.prepare_cached(
        "SELECT h.host_id, h.label FROM hosts h
         WHERE h.host_id IN (
            SELECT host_id FROM sessions WHERE session_id IN (
                SELECT session_id FROM usage WHERE at >= ?1 AND at <= ?2
            )
         )
         ORDER BY h.kind != 'local', h.label",
    )?;
    let rows = statement.query_map(params![query.since, query.until], |row| {
        Ok(Machine {
            id: row.get(0)?,
            label: row.get(1)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

impl Store {
    /// This computer's model replies at or after `since`, oldest first, at
    /// most `limit` of the newest, each with its agent session's own id, for
    /// the credit estimate.
    pub fn local_replies(
        &self,
        since: i64,
        limit: usize,
    ) -> Result<Vec<crate::credit::estimate::Reply>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT at, native_id, model, speed, input, cache_write_5m, cache_write_1h,
                    cache_read, output, reasoning
             FROM (SELECT u.at, s.native_id, u.model, u.speed, u.input, u.cache_write_5m,
                          u.cache_write_1h, u.cache_read, u.output, u.reasoning,
                          u.session_id, u.seq
                   FROM usage u JOIN sessions s USING (session_id) JOIN hosts h USING (host_id)
                   WHERE u.at >= ?1 AND h.kind = 'local'
                   ORDER BY u.at DESC, u.session_id, u.seq DESC LIMIT ?2)
             ORDER BY at, session_id, seq",
        )?;
        let rows = statement.query_map(params![since, limit as i64], |row| {
            let speed: String = row.get(3)?;
            Ok(crate::credit::estimate::Reply {
                at: row.get(0)?,
                session: row.get(1)?,
                model: row.get(2)?,
                speed: Speed::parse(&speed),
                tokens: tokens(row, 4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
