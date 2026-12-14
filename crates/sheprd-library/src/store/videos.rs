//! A chat can send one Library item in multiple replies, or under multiple
//! names. Keep those local references separate from the replicated item.
use crate::{
    Author, Error, Item, Kind, Library, New, Result,
    model::MAX_FIELD,
    store::{COLUMNS, MAX_ITEMS, item},
};
use rusqlite::{Transaction, params};
use uuid::Uuid;

pub(super) fn remember(
    tx: &Transaction<'_>,
    id: Uuid,
    new: &New,
    path: Option<&str>,
) -> Result<()> {
    let (Some(path), Ok(entry)) = (path, i64::try_from(new.source.entry)) else {
        return Ok(());
    };
    if new.author != Author::Agent
        || new.kind != Kind::Media
        || !new.mime.as_deref().is_some_and(|m| m.starts_with("video/"))
        || path.len() > MAX_FIELD
        || new.source.session.len() > MAX_FIELD
    {
        return Ok(());
    }
    // Optional on v1 stores. Older readers and writers can still use items.
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS video_cards (
            seq INTEGER PRIMARY KEY,
            item TEXT NOT NULL,
            entry INTEGER NOT NULL,
            path TEXT NOT NULL,
            UNIQUE(item, entry, path)
        );
        CREATE INDEX IF NOT EXISTS video_reply ON video_cards(entry, path);
        CREATE TRIGGER IF NOT EXISTS video_cards_ad AFTER DELETE ON items BEGIN
            DELETE FROM video_cards WHERE item = old.id;
        END;",
    )?;
    let id = id.to_string();
    // Preserve the original card before recording a repeat on upgrade.
    tx.execute(
        "INSERT OR IGNORE INTO video_cards(item, entry, path)
         SELECT id, entry, path FROM items WHERE id = ?1 AND own = 1 AND path IS NOT NULL
         AND NOT EXISTS (SELECT 1 FROM video_cards WHERE item = ?1)",
        [&id],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO video_cards(item, entry, path) VALUES (?1, ?2, ?3)",
        params![id, entry, path],
    )?;
    tx.execute(
        "DELETE FROM video_cards WHERE seq <= (SELECT max(seq) FROM video_cards) - ?1",
        [MAX_ITEMS],
    )?;
    Ok(())
}

impl Library {
    /// Resolve a card only against videos recorded here in this conversation.
    /// The supplied path is metadata and never reaches the filesystem.
    pub fn chat_video(&self, session: &str, entry: u64, path: &str) -> Result<Item> {
        let entry = i64::try_from(entry).map_err(|_| Error::NotFound)?;
        let indexed: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='video_cards')",
            [],
            |row| row.get(0),
        )?;
        // Before the index existed, only the latest entry was retained.
        let card = if indexed {
            "id IN (SELECT item FROM video_cards WHERE entry = ?2 AND path = ?3)
             OR (entry = ?2 AND path = ?3 AND NOT EXISTS
                 (SELECT 1 FROM video_cards WHERE item = items.id))"
        } else {
            "entry = ?2 AND path = ?3"
        };
        let mut statement = self.connection.prepare(&format!(
            "SELECT {COLUMNS} FROM items WHERE own = 1 AND session = ?1
             AND author = 'agent' AND kind = 'media' AND mime LIKE 'video/%'
             AND ({card}) LIMIT 2"
        ))?;
        let mut matches = statement.query_map(params![session, entry, path], item)?;
        let found = matches.next().transpose()?.ok_or(Error::NotFound)?;
        if matches.next().transpose()?.is_some() {
            return Err(Error::NotFound);
        }
        Ok(found)
    }
}
