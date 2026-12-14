//! The library, open: the schema, recording, and what other computers send.
mod copies;
mod pages;
mod query;
mod videos;

use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Row, Transaction, TransactionBehavior, params,
};
use sha2::{Digest as _, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

use crate::{
    Author, Content, Error, Host, Item, Kind, New, Result, Source,
    model::{MAX_FIELD, line},
    sync::{self, Page, Sent},
    thumb,
};

/// The newest schema this build reads and writes.
pub const SCHEMA_VERSION: i64 = 1;
/// The largest file the library copies; a larger one is referred to.
pub const MAX_COPY: u64 = 25 * 1024 * 1024;
/// The most the copies take in all; the oldest go first.
pub const MAX_COPIES: u64 = 2 * 1024 * 1024 * 1024;
/// The most the second copies made for other programs take; the ones opened
/// longest ago go first.
pub(crate) const MAX_OPENED: u64 = 256 * 1024 * 1024;
/// The most items kept; the oldest go first.
pub const MAX_ITEMS: u32 = 50_000;
/// The most items one listing returns.
pub const MAX_LIMIT: usize = 200;

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// `imported` is how far back the threads kept before the library were read:
/// null before the first, then the last one's time, and 0 when done.
///
/// `seq` orders every change here, which readers page by. `version` grows
/// each time the item's own host changes it, by that host's clock. `own` marks items
/// recorded here; `copied`, a copy in this library; `kept`, one on the
/// item's host. Thumbnails are apart, so listing never reads them.
const SCHEMA_V1: &str = "
CREATE TABLE IF NOT EXISTS clock (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    seq INTEGER NOT NULL,
    replica TEXT NOT NULL,
    imported INTEGER
);
CREATE TABLE IF NOT EXISTS items (
    id TEXT PRIMARY KEY NOT NULL,
    seq INTEGER NOT NULL UNIQUE,
    version INTEGER NOT NULL,
    own INTEGER NOT NULL,
    kind TEXT NOT NULL,
    author TEXT NOT NULL,
    at INTEGER NOT NULL,
    title TEXT,
    detail TEXT,
    url TEXT,
    name TEXT,
    mime TEXT,
    size INTEGER,
    path TEXT,
    modified INTEGER,
    sha TEXT,
    copied INTEGER NOT NULL,
    kept INTEGER NOT NULL,
    has_thumb INTEGER NOT NULL,
    host TEXT NOT NULL,
    host_label TEXT NOT NULL,
    agent TEXT NOT NULL,
    chat TEXT NOT NULL,
    session TEXT NOT NULL,
    entry INTEGER NOT NULL,
    pane TEXT,
    repository TEXT
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS items_at ON items(at);
CREATE INDEX IF NOT EXISTS items_sha ON items(sha) WHERE copied = 1;
CREATE TABLE IF NOT EXISTS thumbs (
    id TEXT PRIMARY KEY NOT NULL,
    jpeg BLOB NOT NULL
);
CREATE TRIGGER IF NOT EXISTS items_ad AFTER DELETE ON items BEGIN
    DELETE FROM thumbs WHERE id = old.id;
END;
CREATE TABLE IF NOT EXISTS peers (
    route TEXT PRIMARY KEY NOT NULL,
    replica TEXT NOT NULL,
    host TEXT,
    received INTEGER NOT NULL
);
";

const COLUMNS: &str = "id, kind, author, at, title, detail, url, name, mime, size, path, sha, \
     kept, has_thumb, host, host_label, agent, chat, session, entry, pane, repository, version";

/// The library of this host and user.
#[derive(Debug)]
pub struct Library {
    connection: Connection,
    copies: PathBuf,
    /// Copies made to be opened by name.
    named: PathBuf,
}

impl Library {
    /// Opens the library at `path`, creating it privately when missing.
    pub fn open(path: &Path) -> Result<Self> {
        sheprd_client::private_file::prepare(path)?;
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        let found = user_version(&connection)?;
        if found > SCHEMA_VERSION {
            return Err(Error::NewerSchema {
                found,
                known: SCHEMA_VERSION,
            });
        }
        enable_wal(&connection)?;
        if found < SCHEMA_VERSION {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            transaction.execute_batch(SCHEMA_V1)?;
            transaction.execute(
                "INSERT OR IGNORE INTO clock (id, seq, replica) VALUES (1, 0, ?1)",
                [Uuid::new_v4().to_string()],
            )?;
            transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            transaction.commit()?;
        }
        Ok(Self {
            connection,
            copies: copies::dir(path),
            named: path.with_file_name("opened"),
        })
    }

    /// Opens an existing library for reading, taking no write lock; `None`
    /// when there is none yet.
    pub fn open_read_only(path: &Path) -> Result<Option<Self>> {
        if !sheprd_client::private_file::check_existing(path)? {
            return Ok(None);
        }
        let connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        let found = user_version(&connection)?;
        if found > SCHEMA_VERSION {
            return Err(Error::NewerSchema {
                found,
                known: SCHEMA_VERSION,
            });
        }
        Ok((found == SCHEMA_VERSION).then(|| Self {
            connection,
            copies: copies::dir(path),
            named: path.with_file_name("opened"),
        }))
    }

    /// Changes whenever any item does, in this process or another.
    pub fn sequence(&self) -> Result<i64> {
        Ok(self
            .connection
            .query_row("SELECT seq FROM clock", [], |row| row.get(0))?)
    }

    /// Whether threads kept before the library wait to be imported.
    pub fn importing(&self) -> Result<bool> {
        Ok(self.import_from()?.is_some())
    }

    /// Threads last written before this are still to import; `None` when
    /// all were.
    pub(crate) fn import_from(&self) -> Result<Option<i64>> {
        let reached: Option<i64> =
            self.connection
                .query_row("SELECT imported FROM clock", [], |row| row.get(0))?;
        Ok(match reached {
            None => Some(i64::MAX),
            Some(0) => None,
            Some(reached) => Some(reached),
        })
    }

    /// Records that every thread written at `reached` or later was imported,
    /// or, with `None`, every one.
    pub(crate) fn imported(&mut self, reached: Option<i64>) -> Result<()> {
        self.connection.execute(
            "UPDATE clock SET imported = ?1",
            [reached.map_or(0, |reached| reached.max(1))],
        )?;
        Ok(())
    }

    /// Keeps `new`, sent on this computer. The same thing sent again in the
    /// same chat moves to its newest time.
    pub fn record(&mut self, host: &Host, new: New) -> Result<Uuid> {
        let content = self.take(&new)?;
        let id = identity(host, &new, &content);
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let known: Option<(i64, i64)> = transaction
            .query_row(
                "SELECT at, version FROM items WHERE id = ?1",
                [id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        videos::remember(&transaction, id, &new, content.path.as_deref())?;
        if known.is_some_and(|(at, _)| at >= new.at) {
            transaction.commit()?;
            return Ok(id);
        }
        // By the clock, so a library made again still counts as newer.
        let version = now_ms().max(known.map_or(0, |(_, version)| version.saturating_add(1)));
        let seq = next(&transaction)?;
        let field = |text: &str| cut(text, MAX_FIELD).to_owned();
        transaction.execute(
            "INSERT INTO items (id, seq, version, own, kind, author, at, title, detail, url, \
             name, mime, size, path, modified, sha, copied, kept, has_thumb, host, host_label, agent, \
             chat, session, entry, pane, repository) \
             VALUES (?1, ?2, ?25, 1, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 1, \
             ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24) \
             ON CONFLICT(id) DO UPDATE SET seq = excluded.seq, version = excluded.version, \
             own = 1, at = excluded.at, title = ifnull(excluded.title, title), \
             detail = ifnull(excluded.detail, detail), size = excluded.size, \
             modified = excluded.modified, copied = excluded.copied, kept = 1, \
             has_thumb = max(has_thumb, excluded.has_thumb), entry = excluded.entry, \
             pane = ifnull(excluded.pane, pane)",
            params![
                id.to_string(),
                seq,
                new.kind.name(),
                new.author.name(),
                new.at,
                new.title.as_deref().and_then(line),
                new.detail.as_deref().and_then(line),
                new.url,
                new.name.as_deref().map(|name| field(&plain_name(name))),
                new.mime,
                content.size.map(|size| i64::try_from(size).unwrap_or(i64::MAX)),
                content.path.as_deref().filter(|path| path.len() <= MAX_FIELD),
                content.modified,
                content.sha,
                content.copied,
                content.thumb.is_some(),
                field(&host.id),
                field(&host.label),
                field(&new.source.agent),
                field(&new.source.chat),
                field(&new.source.session),
                i64::try_from(new.source.entry).unwrap_or(i64::MAX),
                new.source.pane.as_deref().map(field),
                new.source.repository.as_deref().map(field),
                version,
            ],
        )?;
        keep_thumb(&transaction, id, content.thumb.as_deref())?;
        let dropped = bound(&transaction)?;
        transaction.commit()?;
        if dropped {
            self.sweep()?;
        }
        self.evict(MAX_COPIES)?;
        Ok(id)
    }

    /// Reads, measures, and copies what `new` is made of, before any lock.
    fn take(&self, new: &New) -> Result<Taken> {
        let mut taken = Taken::default();
        let bytes = match &new.content {
            Content::Address => return Ok(taken),
            Content::Bytes(bytes) => std::borrow::Cow::Borrowed(bytes.as_slice()),
            Content::File(path) => {
                let failed = |source| Error::Io {
                    path: path.clone(),
                    source,
                };
                let meta = fs::metadata(path).map_err(failed)?;
                taken.path = path.to_str().map(str::to_owned);
                taken.size = Some(meta.len());
                taken.modified = modified(&meta);
                if !meta.is_file() || meta.len() > MAX_COPY {
                    return Ok(taken);
                }
                let mut bytes = Vec::new();
                let file = fs::File::open(path).map_err(failed)?;
                std::io::Read::read_to_end(
                    &mut std::io::Read::take(file, MAX_COPY + 1),
                    &mut bytes,
                )
                .map_err(failed)?;
                if bytes.len() as u64 > MAX_COPY {
                    return Ok(taken);
                }
                std::borrow::Cow::Owned(bytes)
            }
        };
        let sha = hex(&Sha256::digest(&bytes));
        self.write_copy(&sha, &bytes)?;
        taken.size = Some(bytes.len() as u64);
        taken.sha = Some(sha);
        taken.copied = true;
        if new.kind == Kind::Media {
            taken.thumb = thumb::of(&bytes);
        }
        Ok(taken)
    }

    /// What changed after `after`, for a computer that last read `replica`.
    pub fn export(&self, replica: Option<Uuid>, after: i64) -> Result<Page> {
        let own: Uuid = self
            .connection
            .query_row("SELECT replica FROM clock", [], |row| uuid(row, 0))?;
        let after = if replica == Some(own) { after } else { 0 };
        let mut statement = self.connection.prepare(&format!(
            "SELECT {COLUMNS}, seq, \
             (SELECT jpeg FROM thumbs WHERE thumbs.id = items.id) FROM items WHERE seq > ?1 ORDER BY seq LIMIT ?2"
        ))?;
        let mut rows = statement.query(params![after, limit(sync::MAX_PAGE + 1)])?;
        let mut page = Page {
            replica: own,
            host: None,
            through: after,
            more: false,
            items: Vec::new(),
        };
        let mut bytes = 0;
        while let Some(row) = rows.next()? {
            if page.items.len() == sync::MAX_PAGE || bytes > sync::PAGE_BYTES {
                page.more = true;
                break;
            }
            let thumb: Option<Vec<u8>> = row.get(24)?;
            let thumb = thumb.map(|thumb| {
                use base64::Engine as _;
                base64::engine::general_purpose::STANDARD.encode(thumb)
            });
            bytes += thumb.as_ref().map_or(0, String::len) + 1024;
            page.through = row.get(23)?;
            page.items.push(Sent {
                item: item(row)?,
                thumb,
            });
        }
        Ok(page)
    }

    /// Where reading `route` got to.
    pub fn cursor(&self, route: &str) -> Result<(Option<Uuid>, i64)> {
        Ok(self
            .connection
            .query_row(
                "SELECT replica, received FROM peers WHERE route = ?1",
                [route],
                |row| Ok((Some(uuid(row, 0)?), row.get(1)?)),
            )
            .optional()?
            .unwrap_or((None, 0)))
    }

    /// The routes that have reached the computer `host`.
    pub fn routes_to(&self, host: &str) -> Result<Vec<String>> {
        let mut statement = self
            .connection
            .prepare("SELECT route FROM peers WHERE host = ?1 ORDER BY route")?;
        let rows = statement.query_map([host], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every route, with the computer it reached.
    pub fn routes(&self) -> Result<Vec<(String, String)>> {
        let mut statement = self
            .connection
            .prepare("SELECT route, host FROM peers WHERE host IS NOT NULL ORDER BY route")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Keeps a page read from `route` and moves its cursor in one step.
    pub fn import(&mut self, route: &str, page: Page) -> Result<()> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for sent in &page.items {
            let known: Option<(i64, bool)> = transaction
                .query_row(
                    "SELECT version, own FROM items WHERE id = ?1",
                    [sent.item.id.to_string()],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            if known.is_some_and(|(version, own)| own || version >= sent.item.version) {
                // A preview another computer took still fills a gap.
                pages::fill_thumb(&transaction, sent.item.id, sync::thumb(sent).as_deref())?;
                continue;
            }
            let seq = next(&transaction)?;
            let item = &sent.item;
            let thumb = sync::thumb(sent);
            transaction.execute(
                "INSERT INTO items (id, seq, version, own, kind, author, at, title, detail, url, \
                 name, mime, size, path, sha, copied, kept, has_thumb, host, host_label, agent, chat, \
                 session, entry, pane, repository) \
                 VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 0, ?15, \
                 ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24) \
                 ON CONFLICT(id) DO UPDATE SET seq = excluded.seq, version = excluded.version, \
                 at = excluded.at, title = excluded.title, detail = excluded.detail, \
                 size = excluded.size, kept = excluded.kept, \
                 has_thumb = max(has_thumb, excluded.has_thumb), entry = excluded.entry, \
                 pane = excluded.pane, host_label = excluded.host_label",
                params![
                    item.id.to_string(),
                    seq,
                    item.version,
                    item.kind.name(),
                    item.author.name(),
                    item.at,
                    item.title,
                    item.detail,
                    item.url,
                    item.name,
                    item.mime,
                    item.size.map(|size| i64::try_from(size).unwrap_or(i64::MAX)),
                    item.path,
                    item.sha,
                    item.kept,
                    thumb.is_some(),
                    item.host.id,
                    item.host.label,
                    item.source.agent,
                    item.source.chat,
                    item.source.session,
                    i64::try_from(item.source.entry).unwrap_or(i64::MAX),
                    item.source.pane,
                    item.source.repository,
                ],
            )?;
            keep_thumb(&transaction, item.id, thumb.as_deref())?;
        }
        transaction.execute(
            "INSERT INTO peers (route, replica, received, host) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(route) DO UPDATE SET replica = excluded.replica, \
             received = excluded.received, host = ifnull(excluded.host, host)",
            params![
                route,
                page.replica.to_string(),
                page.through,
                page.host.as_ref().map(|host| host.id.as_str()),
            ],
        )?;
        let dropped = bound(&transaction)?;
        transaction.commit()?;
        if dropped {
            self.sweep()?;
        }
        Ok(())
    }
}

/// What a new item's content is, once read.
#[derive(Default)]
struct Taken {
    copied: bool,
    modified: Option<i64>,
    path: Option<String>,
    sha: Option<String>,
    size: Option<u64>,
    thumb: Option<Vec<u8>>,
}

/// The same thing sent in the same chat is one item, on every computer.
fn identity(host: &Host, new: &New, content: &Taken) -> Uuid {
    let what = [&new.url, &content.sha, &content.path, &new.name]
        .into_iter()
        .flatten()
        .next()
        .map_or("", String::as_str);
    Uuid::new_v5(
        &Uuid::NAMESPACE_OID,
        [
            "sheprd-library",
            &host.id,
            &new.source.session,
            new.kind.name(),
            new.author.name(),
            what,
        ]
        .join("\0")
        .as_bytes(),
    )
}

fn keep_thumb(transaction: &Transaction<'_>, id: Uuid, jpeg: Option<&[u8]>) -> Result<()> {
    if let Some(jpeg) = jpeg {
        transaction.execute(
            "INSERT OR REPLACE INTO thumbs (id, jpeg) VALUES (?1, ?2)",
            params![id.to_string(), jpeg],
        )?;
    }
    Ok(())
}

/// `name` without the separators of any system, as a backslash is an
/// ordinary character in a Linux file's name and a folder in a Windows one's.
fn plain_name(name: &str) -> String {
    name.replace(['/', '\\', '\0'], "-")
}

/// The next place in the order of changes.
fn next(transaction: &Transaction<'_>) -> Result<i64> {
    Ok(
        transaction.query_row("UPDATE clock SET seq = seq + 1 RETURNING seq", [], |row| {
            row.get(0)
        })?,
    )
}

/// Drops the oldest items past [`MAX_ITEMS`]; whether any went, which may
/// leave copies no item uses.
fn bound(transaction: &Transaction<'_>) -> Result<bool> {
    let dropped = transaction.execute(
        "DELETE FROM items WHERE id IN \
         (SELECT id FROM items ORDER BY at DESC, id DESC LIMIT -1 OFFSET ?1)",
        [MAX_ITEMS],
    )?;
    Ok(dropped > 0)
}

fn item(row: &Row<'_>) -> rusqlite::Result<Item> {
    let unknown = |index, name: String| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            format!("unknown value {name:?}").into(),
        )
    };
    let kind: String = row.get(1)?;
    let author: String = row.get(2)?;
    Ok(Item {
        id: uuid(row, 0)?,
        kind: Kind::parse(&kind).ok_or_else(|| unknown(1, kind))?,
        author: Author::parse(&author).ok_or_else(|| unknown(2, author))?,
        at: row.get(3)?,
        title: row.get(4)?,
        detail: row.get(5)?,
        url: row.get(6)?,
        name: row.get(7)?,
        mime: row.get(8)?,
        size: row
            .get::<_, Option<i64>>(9)?
            .and_then(|size| u64::try_from(size).ok()),
        path: row.get(10)?,
        sha: row.get(11)?,
        kept: row.get(12)?,
        has_thumb: row.get(13)?,
        host: Host {
            id: row.get(14)?,
            label: row.get(15)?,
        },
        source: Source {
            agent: row.get(16)?,
            chat: row.get(17)?,
            session: row.get(18)?,
            entry: u64::try_from(row.get::<_, i64>(19)?).unwrap_or_default(),
            pane: row.get(20)?,
            repository: row.get(21)?,
        },
        version: row.get(22)?,
        shared: 1,
    })
}

fn uuid(row: &Row<'_>, index: usize) -> rusqlite::Result<Uuid> {
    let text: String = row.get(index)?;
    Uuid::parse_str(&text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

fn user_version(connection: &Connection) -> Result<i64> {
    Ok(connection.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

/// Turns the write-ahead log on. SQLite answers busy at once, whatever the
/// timeout, while another process does the same to a new file.
fn enable_wal(connection: &Connection) -> Result<()> {
    let deadline = Instant::now() + BUSY_TIMEOUT;
    loop {
        match connection.pragma_update(None, "journal_mode", "WAL") {
            Err(rusqlite::Error::SqliteFailure(error, _))
                if matches!(
                    error.code,
                    rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
                ) && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            result => return Ok(result?),
        }
    }
}

fn modified(meta: &fs::Metadata) -> Option<i64> {
    let since = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

fn limit(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

fn cut(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Now, in the unit items keep.
pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}
