//! Keeping the chat's thread on disk (`sheprd_chat_protocol::thread`): its
//! record, once a prompt reached an agent, and every entry in the thread's
//! transcript file.
//!
//! Entries change as they stream, so the session marks each one it pushes,
//! appends to, or replaces, and writes the marked ones at their latest when
//! a turn ends, the agent changes, the chat ends, enough of them wait, or
//! the transcript is about to drop them. A failure to write is said once in
//! the chat, and the thread is no longer kept.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use sheprd_chat_protocol::{
    Change, Entry, EntryId, EntryKind, OptionCategory, OptionKind, ToolContent, Transcript,
    thread::{self, Record, Thread, ThreadId, file},
};

use crate::session::{Session, Update, now_ms};

/// Entries marked before they are written without waiting for the turn.
const MARKED: usize = 64;

/// The thread a chat starts with, `--thread`'s or a new one, and what is
/// already kept of it.
#[derive(Debug)]
pub(crate) struct Start {
    pub(super) dir: PathBuf,
    pub(super) id: ThreadId,
    /// The newest entry id the thread's file knows, kept or trimmed.
    last: Option<EntryId>,
    saved: Vec<Entry>,
    lock: thread::Lock,
    record: Option<Record>,
    writer: file::Writer,
}

impl Start {
    /// Reads what thread `id` in `dir` keeps: nothing for a thread not kept
    /// yet. Anything kept that cannot be read is an error, so a thread is
    /// never written over with less than it held.
    pub(crate) fn read(dir: PathBuf, id: ThreadId) -> Result<Self, thread::Error> {
        let lock = thread::Lock::acquire(&dir, &id)?;
        let record = match Record::read(&thread::record_path(&dir, &id)) {
            Ok(record) => Some(record),
            Err(thread::Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let writer = file::Writer::open(&dir, &id)?;
        let contents = file::Contents::read(writer.path())?;
        let last = contents.last_id();
        Ok(Self {
            dir,
            id,
            last,
            saved: contents.entries,
            lock,
            record,
            writer,
        })
    }
}

/// What the session keeps of its thread on disk.
#[derive(Debug)]
pub(super) struct Keep {
    /// Entries the transcript holds with their output clipped, written
    /// whole before they were: each is written with the saved output.
    clipped: BTreeSet<EntryId>,
    /// When the conversation started, once it has: only then is the thread
    /// kept.
    created_ms: Option<u64>,
    cwd: PathBuf,
    pub(super) dir: PathBuf,
    marked: BTreeSet<EntryId>,
    /// Saved entries still available to match during initial recovery.
    recovery: Vec<Entry>,
    /// Display IDs stay in replay order; writes retain the saved identity.
    recovered: BTreeMap<EntryId, Entry>,
    _lock: thread::Lock,
    title: String,
    /// Whether the record is on disk.
    written: bool,
    writer: file::Writer,
}

/// The thread a chat continues or starts, with what is kept of it.
pub(super) struct Opened {
    pub has_earlier: bool,
    pub keep: Keep,
    /// The newest entry id the thread's file knows, which new entries
    /// must come after.
    pub last: Option<EntryId>,
    pub thread: Thread,
}

impl Keep {
    /// Opens the thread of `start` for `agent`, continuing its record when
    /// there is one. `load` is the session the chat continues: a thread
    /// whose last segment is that session goes on in it; otherwise `agent`
    /// takes over after the saved entries. Recovered entries are matched
    /// to saved content because agent logs use independent IDs. Missing
    /// entries are kept, even when a record survived an interrupted turn.
    pub(super) fn open(
        start: Start,
        agent: sheprd_chat_protocol::Agent,
        load: Option<&str>,
        entries: &mut [Entry],
        cwd: PathBuf,
    ) -> Opened {
        let Start {
            dir,
            id,
            last,
            saved,
            lock,
            record,
            writer,
        } = start;
        // Agent logs have their own IDs. Match content within this session's
        // segment, then allocate missing history beyond every saved ID.
        let segment = record
            .as_ref()
            .and_then(|record| record.thread.current())
            .filter(|segment| {
                load.is_some() && segment.agent == agent && segment.session.as_deref() == load
            });
        let in_segment = |entry: &Entry| {
            segment.is_some_and(|segment| segment.after.is_none_or(|after| entry.id > after))
        };
        let has_earlier_segment = record.is_some() && saved.iter().any(|entry| !in_segment(entry));
        let mut recovery: Vec<_> = saved.into_iter().filter(in_segment).collect();
        let mut recovered = BTreeMap::new();
        let mut next = last.map_or(0, |id| id.0);
        if record.is_some() {
            for entry in entries.iter_mut() {
                next = next.saturating_add(1);
                entry.id = EntryId(next);
                if let Some(at) = recovery.iter().position(|saved| same_entry(saved, entry)) {
                    let saved = recovery.remove(at);
                    recovered.insert(entry.id, saved);
                }
            }
        }
        let min_recovered = recovered.values().map(|saved| saved.id).min();
        let has_earlier = has_earlier_segment
            || (record.is_some()
                && !entries.is_empty()
                && recovery
                    .iter()
                    .any(|saved| min_recovered.is_none_or(|min| saved.id < min)));
        let mut keep = Self {
            clipped: BTreeSet::new(),
            created_ms: None,
            cwd,
            dir,
            marked: entries.iter().map(|entry| entry.id).collect(),
            recovered,
            recovery: if load.is_some() { recovery } else { Vec::new() },
            _lock: lock,
            title: String::new(),
            written: record.is_some(),
            writer,
        };
        let thread = match record {
            Some(record) => {
                let mut thread = record.thread;
                let same = thread.current().is_some_and(|current| {
                    current.agent == agent && load.is_some() && current.session.as_deref() == load
                });
                if !same {
                    thread.switch(agent, last);
                }
                keep.created_ms = Some(record.created_ms);
                keep.title = record.title;
                thread
            }
            None => {
                keep.marked.extend(entries.iter().map(|entry| entry.id));
                if let Some(prompt) = entries.iter().find_map(|entry| match &entry.kind {
                    EntryKind::User { text, .. } => Some(text),
                    _ => None,
                }) {
                    keep.created_ms = Some(now_ms());
                    keep.title = thread::title(prompt);
                }
                Thread::new(id, agent)
            }
        };
        Opened {
            has_earlier,
            keep,
            last,
            thread,
        }
    }

    /// Whether the record is on disk, or will be from now on.
    pub(super) fn kept(&self) -> bool {
        self.created_ms.is_some()
    }

    /// Reads the specific saved entries from the kept thread file when kept.
    pub(super) fn read_saved_entries(&mut self, ids: &[EntryId]) -> Option<Vec<Entry>> {
        if !self.kept() {
            return None;
        }
        self.writer.read_entries(ids).ok()
    }

    pub(super) fn saved_id(&self, display_id: EntryId) -> EntryId {
        self.recovered
            .get(&display_id)
            .map_or(display_id, |saved| saved.id)
    }

    fn write_record(&mut self, thread: &Thread) -> Result<(), thread::Error> {
        let Some(created_ms) = self.created_ms else {
            return Ok(());
        };
        Record {
            created_ms,
            cwd: self.cwd.clone(),
            thread: thread.clone(),
            title: self.title.clone(),
            updated_ms: now_ms(),
        }
        .write(&self.dir)?;
        self.written = true;
        Ok(())
    }

    /// Writes the marked entries the transcript still holds.
    fn flush(&mut self, transcript: &Transcript) -> Result<(), thread::Error> {
        if self.marked.is_empty() || !self.kept() {
            return Ok(());
        }
        // A transcript file is never left without the record naming it.
        if !self.written
            && let Some(thread) = &transcript.thread
        {
            self.write_record(thread)?;
        }
        let marked = std::mem::take(&mut self.marked);
        let entries: Vec<_> = marked
            .iter()
            .filter_map(|id| transcript.entry(*id))
            .collect();
        let whole = match self.whole_outputs(&entries) {
            Ok(whole) => whole,
            Err(error) => {
                // Written clipped, they would lose what the file holds.
                self.marked = marked;
                return Err(error);
            }
        };
        let entries: Vec<_> = entries
            .into_iter()
            .map(|entry| {
                if !self.recovered.contains_key(&entry.id)
                    && let Some(at) = self
                        .recovery
                        .iter()
                        .position(|saved| same_entry(saved, entry))
                {
                    let saved = self.recovery.remove(at);
                    self.recovered.insert(entry.id, saved);
                }
                let output = whole.get(&entry.id);
                let mut entry = entry.clone();
                if let Some(saved) = self.recovered.get(&entry.id) {
                    merge_recovered(saved, &mut entry);
                }
                if let (Some(content), EntryKind::Tool(tool)) = (output, &mut entry.kind) {
                    tool.content.clone_from(content);
                }
                entry
            })
            .collect();
        self.writer.append(&entries.iter().collect::<Vec<_>>())
    }

    /// The saved output of the clipped calls among `entries`, by their id
    /// in the transcript, read from the file only when there are some. A
    /// call matched in recovery is saved under the id it had there.
    fn whole_outputs(
        &mut self,
        entries: &[&Entry],
    ) -> Result<BTreeMap<EntryId, Vec<ToolContent>>, thread::Error> {
        let clipped: BTreeMap<EntryId, EntryId> = entries
            .iter()
            .map(|entry| entry.id)
            .filter(|id| self.clipped.contains(id))
            .map(|id| (self.recovered.get(&id).map_or(id, |saved| saved.id), id))
            .collect();
        if clipped.is_empty() {
            return Ok(BTreeMap::new());
        }
        let ids: Vec<EntryId> = clipped.keys().copied().collect();
        let saved = self.writer.read_entries(&ids)?;
        Ok(saved
            .into_iter()
            .filter_map(|entry| match entry.kind {
                EntryKind::Tool(tool) => Some((*clipped.get(&entry.id)?, tool.content)),
                _ => None,
            })
            .collect())
    }
}

/// A call's identity survives history readers omitting live timing and
/// progress metadata. Other entries have no source identity.
fn same_entry(saved: &Entry, recovered: &Entry) -> bool {
    match (&saved.kind, &recovered.kind) {
        (EntryKind::Tool(saved), EntryKind::Tool(recovered)) => saved.call_id == recovered.call_id,
        _ => saved.kind == recovered.kind,
    }
}

/// Native logs can reconstruct less than the live tool carried. Retain
/// its rich previews and metadata, adding only new content and progress.
fn merge_recovered(saved: &Entry, entry: &mut Entry) {
    use sheprd_chat_protocol::{ToolKind, ToolStatus};
    entry.id = saved.id;
    let (EntryKind::Tool(saved), EntryKind::Tool(recovered)) = (&saved.kind, &mut entry.kind)
    else {
        return;
    };
    let mut merged = saved.clone();
    for content in &recovered.content {
        if !merged.content.contains(content) {
            merged.content.push(content.clone());
        }
    }
    for location in &recovered.locations {
        if !merged.locations.contains(location) {
            merged.locations.push(location.clone());
        }
    }
    merged.started_ms = merged.started_ms.or(recovered.started_ms);
    merged.parent = merged.parent.or_else(|| recovered.parent.clone());
    if merged.kind == ToolKind::Other {
        merged.kind = recovered.kind;
    }
    if merged.title.is_empty() {
        merged.title.clone_from(&recovered.title);
    }
    if matches!(merged.status, ToolStatus::Pending)
        || (merged.status == ToolStatus::InProgress
            && matches!(recovered.status, ToolStatus::Completed | ToolStatus::Failed))
    {
        merged.status = recovered.status;
    }
    *recovered = merged;
}

/// The current value of the transcript's model setting.
fn model(transcript: &Transcript) -> Option<&str> {
    match &transcript.option(OptionCategory::Model)?.kind {
        OptionKind::Select { current, .. } => Some(current),
        OptionKind::Toggle { .. } => None,
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// Marks the entry `change` made or changed, right after it applied and
    /// before the transcript may drop it for room.
    pub(super) fn keep_mark(&mut self, change: &Change) {
        let Some(keep) = self.keep.as_mut() else {
            return;
        };
        match change {
            Change::Push { entry } | Change::Replace { entry } => {
                keep.marked.insert(entry.id);
            }
            Change::Append { id, .. } => {
                keep.marked.insert(*id);
            }
            _ => {}
        }
    }

    /// What `change` did to the thread once every client has it: entries
    /// written when enough wait, the model the agent now runs, and a
    /// failure to keep the thread said.
    pub(super) fn keep_after(&mut self, change: &Change) {
        if self
            .keep
            .as_ref()
            .is_some_and(|keep| keep.marked.len() >= MARKED)
        {
            self.keep_entries();
        }
        if matches!(change, Change::Options { .. }) {
            let ran = model(&self.transcript)
                .map(str::to_owned)
                .zip(self.transcript.thread.as_mut())
                .is_some_and(|(model, thread)| thread.ran(&model));
            if ran {
                self.thread_changed();
            }
        }
        self.say_keep_failure();
    }

    /// Writes entries the transcript is about to drop before `before`. A
    /// failure is said once the change that drops them is out.
    pub(super) fn keep_before_truncate(&mut self, before: EntryId) {
        let Some(keep) = &mut self.keep else {
            return;
        };
        if keep.marked.first().is_some_and(|id| *id < before)
            && let Err(error) = keep.flush(&self.transcript)
        {
            self.keep_failed(&error);
        }
    }

    /// `change`, about to apply, clips an old call's output (`clipping`),
    /// which the kept thread already holds whole, or updates one clipped
    /// before: new output makes it whole again, and anything else is
    /// written with the saved output. Dropped entries are forgotten.
    pub(super) fn keep_clipping(&mut self, change: &Change, clipping: bool) {
        let Some(keep) = &mut self.keep else {
            return;
        };
        let entry = match change {
            Change::Replace { entry } => entry,
            Change::Truncate { before } => {
                keep.clipped = keep.clipped.split_off(before);
                keep.recovered = keep.recovered.split_off(before);
                return;
            }
            _ => return,
        };
        if clipping {
            keep.clipped.insert(entry.id);
            return;
        }
        fn content(entry: &Entry) -> Option<&Vec<ToolContent>> {
            match &entry.kind {
                EntryKind::Tool(tool) => Some(&tool.content),
                _ => None,
            }
        }
        let same = self
            .transcript
            .entry(entry.id)
            .is_some_and(|old| content(old) == content(entry));
        if !same {
            keep.clipped.remove(&entry.id);
        }
    }

    /// Writes every marked entry now.
    pub(super) fn keep_entries(&mut self) {
        let Some(keep) = &mut self.keep else {
            return;
        };
        if let Err(error) = keep.flush(&self.transcript) {
            self.keep_failed(&error);
            self.say_keep_failure();
        }
    }

    /// The conversation as the thread's file keeps it, every marked entry
    /// written first; `None` when the thread is not kept or does not read.
    pub(super) fn kept_conversation(&mut self) -> Option<file::Contents> {
        self.keep_entries();
        let keep = self.keep.as_ref().filter(|keep| keep.kept())?;
        file::Contents::read(keep.writer.path()).ok()
    }

    /// Where entries older than `before`, which a client holds, lie in the
    /// thread's file, and the ids there to leave out: those the transcript
    /// shows, recovered ones under the id they were saved with.
    fn older_on_disk(&self, before: EntryId) -> (EntryId, BTreeSet<EntryId>) {
        let live_ids: BTreeSet<EntryId> = self
            .transcript
            .entries
            .iter()
            .map(|entry| entry.id)
            .collect();
        let mut start = before;
        let mut exclude = live_ids.clone();
        for (display, saved) in self.keep.iter().flat_map(|keep| &keep.recovered) {
            if live_ids.contains(display) {
                exclude.insert(saved.id);
                if *display >= before {
                    start = start.min(saved.id);
                }
            }
        }
        (start, exclude)
    }

    /// Serves one page of older entries strictly before `before` from both the
    /// in-memory transcript (for slim-tail clients) and the kept thread file,
    /// directly to `conn`.
    pub(super) fn load_history(
        &mut self,
        conn: super::ConnId,
        id: sheprd_chat_protocol::CommandId,
        before: EntryId,
        limit: u32,
    ) {
        let lazy_media = self.subscriber_lazy_media(conn);
        let cap = if limit == 0 {
            thread::MAX_HISTORY_PAGE_ENTRIES
        } else {
            (limit as usize).min(thread::MAX_HISTORY_PAGE_ENTRIES)
        };
        let mem = super::media::page_memory(&self.transcript.entries, before, limit, lazy_media);
        let mut entries = mem.entries;
        let mut has_more = mem.has_more;
        let mut trimmed = false;
        let mut disk_entries = Vec::new();

        if !has_more {
            self.keep_entries();
            let disk_before = entries.first().map_or(before, |entry| entry.id);
            let remaining_cap = cap.saturating_sub(entries.len());
            let remaining_text = thread::MAX_HISTORY_PAGE_BYTES.saturating_sub(mem.text_bytes);
            let remaining_media = thread::MAX_HISTORY_PAGE_MEDIA.saturating_sub(mem.media_bytes);
            let (start, exclude) = self.older_on_disk(disk_before);
            let query_limit = if remaining_cap == 0 { 1 } else { remaining_cap };

            let disk_page = match self.keep.as_mut().filter(|keep| keep.kept()) {
                Some(keep) => keep
                    .writer
                    .page_before(start, query_limit, &exclude)
                    .unwrap_or_else(|_| thread::HistoryPage {
                        entries: Vec::new(),
                        has_more: false,
                        trimmed: true,
                    }),
                None => thread::HistoryPage {
                    entries: Vec::new(),
                    has_more: false,
                    trimmed: self.transcript.truncated,
                },
            };

            if remaining_cap == 0 {
                has_more = !disk_page.entries.is_empty() || disk_page.has_more;
                trimmed = !has_more && disk_page.trimmed;
            } else if entries.is_empty() {
                disk_entries = disk_page.entries;
                has_more = disk_page.has_more;
                trimmed = disk_page.trimmed;
            } else {
                let mut taken_disk = Vec::new();
                let mut used_text = 0usize;
                let mut used_media = 0usize;
                let mut disk_overflow = false;
                for entry in disk_page.entries.into_iter().rev() {
                    let entry_text = super::entry_size(&entry);
                    let entry_media = if lazy_media {
                        0
                    } else {
                        super::entry_media(&entry)
                    };
                    if used_text.saturating_add(entry_text) > remaining_text
                        || used_media.saturating_add(entry_media) > remaining_media
                    {
                        disk_overflow = true;
                        break;
                    }
                    used_text = used_text.saturating_add(entry_text);
                    used_media = used_media.saturating_add(entry_media);
                    taken_disk.push(entry);
                }
                taken_disk.reverse();
                disk_entries = taken_disk;
                has_more = disk_overflow || disk_page.has_more;
                trimmed = !has_more && disk_page.trimmed;
            }
        }

        if lazy_media {
            for entry in &mut disk_entries {
                let disk_id = entry.id;
                self.media.strip_entry(entry, Some(disk_id));
            }
            for entry in &mut entries {
                self.media.strip_entry(entry, None);
            }
        }
        if !disk_entries.is_empty() {
            disk_entries.append(&mut entries);
            entries = disk_entries;
        }
        self.advance_subscriber_floor(conn, entries.first().map(|entry| entry.id), has_more);
        self.send_to(
            conn,
            sheprd_chat_protocol::ServerMessage::History {
                id,
                entries,
                has_more,
                trimmed,
            },
        );
    }

    /// Names every prompt strictly before `before` in the kept thread file,
    /// directly to `conn`: none for a thread not kept or that does not read.
    pub(super) fn load_outline(
        &mut self,
        conn: super::ConnId,
        id: sheprd_chat_protocol::CommandId,
        before: EntryId,
    ) {
        self.keep_entries();
        let (start, exclude) = self.older_on_disk(before);
        let (turns, gap) = self
            .keep
            .as_mut()
            .filter(|keep| keep.kept())
            .and_then(|keep| keep.writer.outline_before(start, &exclude).ok())
            .unwrap_or_default();
        self.send_to(
            conn,
            sheprd_chat_protocol::ServerMessage::Outline { id, turns, gap },
        );
    }

    /// Drop only the acknowledged move after flushing the completed turn.
    pub(super) fn finish_arrival(&mut self, job: uuid::Uuid) {
        use sheprd_chat_protocol::continuation::{self, Fence};
        if let (Some(keep), Some(thread)) = (&self.keep, &self.transcript.thread)
            && let Err(error) = continuation::read(&keep.dir, thread.id).and_then(|fence| {
                if matches!(fence, Some(Fence::Arrived { job: pending, .. }) if pending == job) {
                    continuation::store(&keep.dir, thread.id, None)?;
                }
                Ok(())
            })
        {
            self.keep_failed(&error);
            self.say_keep_failure();
        }
    }

    /// The first prompt, `shown`, reached the agent: the thread is kept from
    /// now on, titled by it.
    pub(super) fn keep_started(&mut self, shown: &str) {
        let Some(keep) = &mut self.keep else {
            return;
        };
        if keep.kept() {
            return;
        }
        keep.created_ms = Some(now_ms());
        keep.title = thread::title(shown);
        self.thread_changed();
    }

    /// Called after keep_opened flushes the last entries of the replay.
    pub(super) fn restored_entries(&self) -> BTreeMap<EntryId, EntryId> {
        self.keep
            .iter()
            .flat_map(|keep| &keep.recovered)
            .filter(|(display, saved)| **display != saved.id)
            .map(|(display, saved)| (saved.id, *display))
            .collect()
    }

    /// The session continued or opened: entries from now on are new.
    pub(super) fn keep_opened(&mut self, session: &str) {
        self.keep_entries();
        if let Some(keep) = &mut self.keep {
            keep.recovery.clear();
        }
        if let Some(thread) = &mut self.transcript.thread {
            thread.opened(session);
            self.thread_changed();
        }
    }

    /// `agent` takes over the thread after the transcript's newest entry.
    pub(super) fn keep_switched(&mut self, agent: sheprd_chat_protocol::Agent) {
        self.keep_entries();
        let last = self.transcript.last_entry_id();
        if let Some(thread) = &mut self.transcript.thread {
            thread.switch(agent, last);
        }
        if let Some(keep) = &mut self.keep {
            keep.recovery.clear();
        }
    }

    /// The thread's segments changed: clients and the record hear of it.
    pub(super) fn thread_changed(&mut self) {
        let Some(thread) = self.transcript.thread.clone() else {
            return;
        };
        if let Some(keep) = &mut self.keep
            && let Err(error) = keep.write_record(&thread)
        {
            self.keep_failed(&error);
        }
        self.emit(Change::Thread { thread });
    }

    /// Keeping failed: nothing more is kept, and the chat says so once.
    fn keep_failed(&mut self, error: &thread::Error) {
        if self.keep.take().is_some() {
            self.keep_failure = Some(format!(
                "This conversation can no longer be kept as a thread: {error}"
            ));
        }
    }

    fn say_keep_failure(&mut self) {
        if let Some(text) = self.keep_failure.take() {
            self.notice(sheprd_chat_protocol::NoticeLevel::Warning, text);
        }
    }
}
