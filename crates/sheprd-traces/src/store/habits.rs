//! The reads behind [`crate::habits`]: the user messages of a span with
//! their sessions' fields, agent work by quarter hour and directory, and
//! the worktree directories first used in it. Folding happens in
//! [`crate::habits::fold`].

use crate::{
    Result, Store,
    habits::{self, PromptRow, Query, Span, Summary, WORK_GAP, WorkRow},
};
use rusqlite::{Connection, params};
use std::collections::HashMap;

impl Store {
    /// The person's prompts and their agents' work over `query`'s span,
    /// with the span before it for the change, and every machine with
    /// prompts in either span whichever one `query` chose.
    pub fn habits(&self, query: &Query) -> Result<Summary> {
        let tx = super::read_transaction(&self.connection)?;
        let current = span(&tx, query)?;
        let previous = span(&tx, &query.previous())?;
        let history_since = tx.query_row(
            "SELECT min(at) FROM events WHERE kind = 'user' AND at IS NOT NULL",
            [],
            |row| row.get(0),
        )?;
        // Every machine of both spans, whichever one `query` chose.
        let every = match query.host {
            Some(_) => {
                let all = Query {
                    host: None,
                    ..query.clone()
                };
                Some((prompts(&tx, &all)?, prompts(&tx, &all.previous())?))
            }
            None => None,
        };
        let labels = labels(&tx)?;
        drop(tx);
        let mut summary = habits::fold(query, &current, &previous, history_since);
        let (now, before) = match &every {
            Some((now, before)) => (now.as_slice(), before.as_slice()),
            None => (current.prompts.as_slice(), previous.prompts.as_slice()),
        };
        summary.hosts = habits::machines(query, now, before, &labels);
        Ok(summary)
    }
}

fn span(connection: &Connection, query: &Query) -> Result<Span> {
    Ok(Span {
        prompts: prompts(connection, query)?,
        work: work(connection, query)?,
        worktrees: worktrees(connection, query)?,
    })
}

fn prompts(connection: &Connection, query: &Query) -> Result<Vec<PromptRow>> {
    let mut statement = connection.prepare_cached(
        "SELECT e.at, e.seq, e.session_id, s.host_id, s.agent, s.model, e.text
         FROM events e JOIN sessions s USING (session_id)
         WHERE e.at >= ?1 AND e.at <= ?2 AND e.kind = 'user'
           AND (?3 IS NULL OR s.host_id = ?3)",
    )?;
    let rows = statement.query_map(params![query.since, query.until, query.host], |row| {
        Ok(PromptRow {
            at: row.get(0)?,
            seq: row.get(1)?,
            session: row.get(2)?,
            host: row.get(3)?,
            agent: row.get(4)?,
            model: row.get(5)?,
            text: row.get(6)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Every machine's label by host id.
fn labels(connection: &Connection) -> Result<HashMap<String, String>> {
    let mut statement = connection.prepare_cached("SELECT host_id, label FROM hosts")?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Each pause between a session's events, up to [`WORK_GAP`], counted for
/// the event that ends it, except a pause that ends at a prompt: that one
/// was the agent waiting. Events from just before the span seed the first
/// pause.
fn work(connection: &Connection, query: &Query) -> Result<Vec<WorkRow>> {
    let mut statement = connection.prepare_cached(
        "SELECT (at / 900000) * 900000 AS quarter, cwd, sum(gap) FROM (
            SELECT e.at, e.kind, s.cwd,
                   e.at - lag(e.at) OVER (PARTITION BY e.session_id ORDER BY e.at, e.seq) AS gap
            FROM events e JOIN sessions s USING (session_id)
            WHERE e.at >= ?1 - ?4 AND e.at <= ?2
              AND e.kind IN ('user', 'agent', 'thinking', 'tool_call', 'tool_result')
              AND (?3 IS NULL OR s.host_id = ?3)
         )
         WHERE kind != 'user' AND gap > 0 AND gap <= ?4 AND at >= ?1
         GROUP BY quarter, cwd",
    )?;
    let rows = statement.query_map(
        params![query.since, query.until, query.host, WORK_GAP],
        |row| {
            Ok(WorkRow {
                quarter: row.get(0)?,
                cwd: row.get(1)?,
                ms: row.get(2)?,
            })
        },
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Worktrees whose first indexed session started in the span. Sessions
/// in a worktree's subdirectory count for the worktree.
fn worktrees(connection: &Connection, query: &Query) -> Result<i64> {
    let mut statement = connection.prepare_cached(
        "SELECT cwd, min(started_at) FROM sessions
         WHERE (cwd LIKE '%/worktrees/%' OR cwd LIKE '%\\worktrees\\%')
           AND started_at IS NOT NULL AND (?1 IS NULL OR host_id = ?1)
         GROUP BY cwd",
    )?;
    let rows = statement.query_map(params![query.host], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    let mut first: HashMap<String, i64> = HashMap::new();
    for row in rows {
        let (cwd, started) = row?;
        let Some(root) = habits::worktree(&cwd) else {
            continue;
        };
        let entry = first.entry(root.to_owned()).or_insert(started);
        *entry = (*entry).min(started);
    }
    Ok(first
        .values()
        .filter(|started| (query.since..=query.until).contains(*started))
        .count() as i64)
}
