//! The sessions a chat can continue, read from the index itself rather than
//! the newest [`MAX_LIMIT`] of every project: one host's sessions under some
//! folders, or one session by the agent's own id.
use super::{COLUMNS, MAX_LIMIT, Store, event, session};
use crate::{Event, Result, Session};
use rusqlite::params_from_iter;

/// The most folders [`Store::sessions_under`] matches at once.
pub const MAX_FOLDERS: usize = 64;

impl Store {
    /// The latest conversation messages, oldest first, and whether earlier
    /// messages were omitted. Tool activity must not displace the last reply.
    pub fn recent_messages(&self, session_id: &str) -> Result<(Vec<Event>, bool)> {
        let mut statement = self.connection.prepare_cached(
            "SELECT seq, at, kind, tool, text FROM events
             WHERE session_id = ?1 AND kind IN ('user', 'agent')
             ORDER BY seq DESC LIMIT ?2",
        )?;
        let rows =
            statement.query_map(rusqlite::params![session_id, (MAX_LIMIT + 1) as i64], event)?;
        let mut messages = Vec::new();
        for row in rows {
            messages.extend(row?);
        }
        let omitted = messages.len() > MAX_LIMIT;
        messages.truncate(MAX_LIMIT);
        messages.reverse();
        Ok((messages, omitted))
    }

    /// The sessions of `host_id` whose folder is one of `folders` or inside
    /// one, most recently updated first, at most `limit`. Only the first
    /// [`MAX_FOLDERS`] folders count; a folder's trailing separator is
    /// ignored. `\` and `/` match each other, as Windows takes both and
    /// Git and the agents may each write either.
    pub fn sessions_under(
        &self,
        host_id: &str,
        folders: &[&str],
        limit: usize,
    ) -> Result<Vec<Session>> {
        let folders: Vec<String> = folders
            .iter()
            .take(MAX_FOLDERS)
            .map(|folder| folder.replace('\\', "/").trim_end_matches('/').to_owned())
            .filter(|folder| !folder.is_empty())
            .collect();
        if folders.is_empty() {
            return Ok(Vec::new());
        }
        // `substr` rather than `LIKE`, so `%` and `_` in a folder are
        // matched as themselves; `char(92)` is `\`.
        const CWD: &str = "replace(s.cwd, char(92), '/')";
        let matches: Vec<String> = (0..folders.len())
            .map(|index| {
                let at = index + 2;
                format!("{CWD} = ?{at} OR substr({CWD}, 1, length(?{at}) + 1) = ?{at} || '/'")
            })
            .collect();
        let mut statement = self.connection.prepare(&format!(
            "SELECT {COLUMNS} FROM sessions s JOIN hosts h USING (host_id)
             WHERE s.host_id = ?1 AND ({})
             ORDER BY s.updated_at DESC NULLS LAST LIMIT {}",
            matches.join(" OR "),
            limit.min(MAX_LIMIT)
        ))?;
        let params = std::iter::once(host_id).chain(folders.iter().map(String::as_str));
        let rows = statement.query_map(params_from_iter(params), session)?;
        let mut sessions = Vec::new();
        for row in rows {
            sessions.extend(row?);
        }
        Ok(sessions)
    }

    /// The sessions of `host_id` whose agent calls them `native_id`, most
    /// recently updated first.
    pub fn sessions_named(&self, host_id: &str, native_id: &str) -> Result<Vec<Session>> {
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM sessions s JOIN hosts h USING (host_id)
             WHERE s.host_id = ?1 AND s.native_id = ?2
             ORDER BY s.updated_at DESC NULLS LAST LIMIT 8"
        ))?;
        let rows = statement.query_map([host_id, native_id], session)?;
        let mut sessions = Vec::new();
        for row in rows {
            sessions.extend(row?);
        }
        Ok(sessions)
    }
}
