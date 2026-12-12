//! Older entries gathered before a live share's current view, merged as the
//! browser viewer merges them: pages go before the oldest entry held,
//! entries that slide out of the live window stay before it, and a new
//! epoch, which numbers entries afresh, drops everything gathered.

use sheprd_chat_protocol::{Entry, Transcript};
use sheprd_share_viewer::guest::Page;
use uuid::Uuid;

/// An entry and its size in the transcript's JSON, with its separator.
struct Held {
    entry: Entry,
    bytes: usize,
}

impl Held {
    fn new(entry: Entry) -> Self {
        let bytes = serde_json::to_vec(&entry).map_or(0, |json| json.len()) + 1;
        Self { entry, bytes }
    }
}

pub(super) struct History {
    /// Every entry kept, the live view's too, at most.
    max_entries: usize,
    /// The whole transcript's JSON, at most.
    max_bytes: usize,
    epoch: Option<Uuid>,
    /// Entries before the live window, oldest first.
    older: Vec<Held>,
    older_bytes: usize,
    /// The live window as last shown, and its transcript's JSON size.
    live: Vec<Entry>,
    live_bytes: usize,
    /// Whether the host may hold older entries still.
    more: bool,
    /// Whether a cap stopped gathering.
    full: bool,
}

impl History {
    pub(super) fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries,
            max_bytes,
            epoch: None,
            older: Vec::new(),
            older_bytes: 0,
            live: Vec::new(),
            live_bytes: 0,
            more: true,
            full: false,
        }
    }

    /// Whether to ask for another page.
    pub(super) fn wants_more(&self) -> bool {
        self.more && !self.full
    }

    /// Takes the view `transcript` shows in `epoch`.
    pub(super) fn shown(&mut self, epoch: Uuid, transcript: &Transcript) {
        if self.epoch != Some(epoch) {
            self.older.clear();
            self.older_bytes = 0;
            self.live.clear();
            self.more = true;
            self.full = false;
            self.epoch = Some(epoch);
        }
        let first_live = transcript.entries.first().map(|entry| entry.id);
        let below = |entry: &Entry| first_live.is_none_or(|first| entry.id < first);
        let slid: Vec<Held> = std::mem::take(&mut self.live)
            .into_iter()
            .filter(|entry| below(entry))
            .map(Held::new)
            .collect();
        self.older.extend(slid);
        self.older.retain(|held| below(&held.entry));
        self.older_bytes = self.older.iter().map(|held| held.bytes).sum();
        self.live = transcript.entries.clone();
        self.live_bytes = serde_json::to_vec(transcript).map_or(self.max_bytes, |json| json.len());
        // Keep the newest of what slid out when it no longer fits.
        let mut drop = 0;
        while drop < self.older.len()
            && (self.older.len() - drop + self.live.len() > self.max_entries
                || self.live_bytes + self.older_bytes > self.max_bytes)
        {
            self.older_bytes -= self.older[drop].bytes;
            drop += 1;
        }
        if drop > 0 {
            self.older.drain(..drop);
            self.full = true;
        }
    }

    /// Puts `page`, received in `epoch`, before the oldest entry held. A
    /// page of another epoch is ignored.
    pub(super) fn page(&mut self, epoch: Uuid, page: Page) {
        if self.epoch != Some(epoch) {
            return;
        }
        self.more = page.more;
        let first = self
            .older
            .first()
            .map(|held| &held.entry)
            .or(self.live.first())
            .map(|entry| entry.id);
        let mut added: Vec<Held> = page
            .entries
            .into_iter()
            .filter(|entry| first.is_none_or(|first| entry.id < first))
            .map(Held::new)
            .collect();
        // The newest of the page that fits, as it ends where the held begin.
        let mut room = self
            .max_entries
            .saturating_sub(self.older.len() + self.live.len());
        let mut bytes = self
            .max_bytes
            .saturating_sub(self.live_bytes + self.older_bytes);
        let mut keep = added.len();
        for (index, held) in added.iter().enumerate().rev() {
            if room == 0 || held.bytes > bytes {
                keep = added.len() - index - 1;
                self.full = true;
                break;
            }
            room -= 1;
            bytes -= held.bytes;
        }
        let start = added.len() - keep;
        added.drain(..start);
        self.older_bytes += added.iter().map(|held| held.bytes).sum::<usize>();
        added.append(&mut self.older);
        self.older = added;
    }

    /// `transcript`, the view last shown, with the older entries before its
    /// own. It is no longer truncated once every older entry is in it.
    pub(super) fn finish(self, mut transcript: Transcript) -> Transcript {
        let first_live = transcript.entries.first().map(|entry| entry.id);
        let mut entries: Vec<Entry> = self
            .older
            .into_iter()
            .map(|held| held.entry)
            .filter(|entry| first_live.is_none_or(|first| entry.id < first))
            .collect();
        entries.append(&mut transcript.entries);
        transcript.entries = entries;
        if !self.more && !self.full {
            transcript.truncated = false;
        }
        transcript
    }
}
