//! One shared connection to a chat program, however many phones watch it.
//! A reader thread connects to the program's private endpoint, keeps the
//! transcript with the protocol's own reducer, and broadcasts each step; it
//! reconnects from its cursor when the connection drops, until the pane
//! leaves the layout. Phones read the transcript and subscribe; nothing on
//! the async side touches the socket. An observed terminal agent's chat is
//! the same, read from a `sheprd-acp observe` child instead (`observed`).

use crate::hub::{Error, Result};
use sheprd_chat_protocol::{
    ClientKind, ClientMessage, Command, CommandId, Cursor, EntryId, Rejection, ServerMessage,
    Transcript, VERSION, read_frame, thread::HistoryPage, write_frame,
};
use sheprd_client::private_endpoint::{Closer, Connection};
use std::{
    collections::HashMap,
    io::{BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    process::{self, Child, Stdio},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread,
    time::Duration,
};
use tokio::sync::{broadcast, oneshot};

mod continuation;

/// Revision 8 adds private history replies. Keep projecting guest names
/// and handoffs for phones that still read revision 4.
const PHONE_REVISION: u32 = 8;

enum Reply {
    Ack(Option<Rejection>),
    History(HistoryPage),
}

/// How long connecting waits for a free pipe instance on Windows.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// The longest wait between reconnects.
const MAX_RETRY: Duration = Duration::from_secs(10);
/// Steps queued per subscriber before it lags and reloads.
const SUBSCRIBERS_QUEUE: usize = 1024;
/// Commands waiting for the writer.
const MAX_COMMANDS: usize = 64;
/// How long a command waits for the program's `Ack`.
const ACK_TIMEOUT: Duration = Duration::from_secs(10);

/// One step a subscriber applies.
#[derive(Clone, Debug)]
pub(crate) enum Event {
    /// The transcript was replaced (a new connection or a new run): reload.
    /// It carries the snapshot, so a subscriber that rebuilds from it does
    /// not pick up changes queued after it.
    Reset {
        transcript: Arc<Transcript>,
        cursor: Cursor,
    },
    /// One change to the transcript, and where it leaves the stream.
    Change {
        change: Arc<sheprd_chat_protocol::Change>,
        cursor: Cursor,
    },
    /// The program became reachable, or stopped being.
    Connection,
    /// The row's summary started, arrived, or failed; only lists redraw.
    Summary,
}

/// What a subscriber starts from.
#[derive(Clone, Debug)]
pub(crate) struct View {
    pub(crate) transcript: Transcript,
    pub(crate) connected: bool,
}

/// A chat as a list row shows it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Summary {
    /// Only the writer that confirmed a cursor can accept a targeted prompt.
    pub(crate) epoch: Option<uuid::Uuid>,
    /// Stable across pane changes, including a restored Library item's chat.
    pub(crate) thread_id: Option<sheprd_chat_protocol::thread::ThreadId>,
    pub(crate) inbox: Option<sheprd_chat_protocol::inbox::State>,
    pub(crate) connected: bool,
    pub(crate) status: sheprd_chat_protocol::Status,
    /// Where the chat stands, which says what `status` cannot: that it asks,
    /// or needs the person to sign in.
    pub(crate) standing: sheprd_chat_protocol::Standing,
    /// The oldest question waiting for an answer.
    pub(crate) question: Option<sheprd_chat_protocol::Permission>,
    pub(crate) questions: usize,
    /// The start of the agent's latest answer, on one line.
    pub(crate) last_text: Option<String>,
    /// The start of the first prompt sent, on one line: what a row calls a
    /// chat its agent has not titled.
    pub(crate) first_prompt: Option<String>,
    /// What the chat's agent last said of where it stands, when asked.
    pub(crate) row_summary: Option<crate::hub::RowSummary>,
    pub(crate) turn_started_ms: Option<u64>,
    /// When the latest turn ended, for "5m ago" on an idle row.
    pub(crate) last_turn_ended_ms: Option<u64>,
    pub(crate) agent: String,
    pub(crate) usage_percent: Option<u8>,
    /// Work the agent started that runs on past its turn, such as a
    /// background shell ([`Transcript::still_running`]): a row keeps its
    /// working mark until it ends.
    pub(crate) running: usize,
}

/// The start of the first prompt in `transcript` that says anything, on
/// one line.
pub(crate) fn first_prompt(transcript: &Transcript) -> Option<String> {
    transcript
        .entries
        .iter()
        .find_map(|entry| match &entry.kind {
            sheprd_chat_protocol::EntryKind::User { text, .. } => {
                Some(excerpt(text, 80)).filter(|line| !line.is_empty())
            }
            _ => None,
        })
}

/// The first `limit` characters of `text` on one line.
pub(crate) use sheprd_chat_protocol::excerpt::one_line as excerpt;

#[derive(Default)]
struct State {
    thread: Option<sheprd_chat_protocol::thread::Thread>,
    cursor: Option<Cursor>,
    transcript: Transcript,
    connected: bool,
    // The cached cursor survives a disconnect for replay. Welcome carries
    // no epoch, so only a cursor received on this writer can guard a send.
    writer: Option<SyncSender<ClientMessage>>,
    cursor_confirmed: bool,
}

impl State {
    fn set_writer(&mut self, writer: Option<SyncSender<ClientMessage>>) {
        self.writer = writer;
        self.cursor_confirmed = false;
    }

    fn confirm(&mut self, cursor: Cursor) {
        self.cursor = Some(cursor);
        self.cursor_confirmed = true;
    }

    fn connected_cursor(&self) -> Option<Cursor> {
        self.cursor
            .filter(|_| self.connected && self.writer.is_some() && self.cursor_confirmed)
    }
}

pub(crate) struct Chat {
    pub(crate) pane: String,
    state: Mutex<State>,
    events: broadcast::Sender<Event>,
    replies: Mutex<HashMap<CommandId, oneshot::Sender<Reply>>>,
    closed: AtomicBool,
    closer: Mutex<Option<Link>>,
    /// Every chat's steps, for lists to redraw when the summary changes.
    all: broadcast::Sender<(String, Event)>,
    row_summary: Mutex<Option<crate::hub::RowSummary>>,
}

/// What ends a connection, from any thread: a socket's, or the observer
/// child that is the other end of one.
enum Link {
    Socket(Closer),
    Child(Arc<Mutex<Child>>),
}

impl Link {
    fn close(&self) {
        match self {
            Self::Socket(closer) => closer.close(),
            // Only a signal; the reader reaps the child.
            Self::Child(child) => {
                let _ = lock(child).kill();
            }
        }
    }

    fn try_clone(&self) -> std::io::Result<Self> {
        Ok(match self {
            Self::Socket(closer) => Self::Socket(closer.try_clone()?),
            Self::Child(child) => Self::Child(child.clone()),
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Chat {
    /// Starts the reader for the program at `address`. `all` receives every
    /// step of every chat, tagged with its pane, for push notifications.
    pub(crate) fn start(
        pane: String,
        address: PathBuf,
        all: broadcast::Sender<(String, Event)>,
    ) -> std::io::Result<Arc<Self>> {
        let chat = Self::new(pane, all.clone());
        let reader = chat.clone();
        thread::Builder::new()
            .name("herdr-remote-chat".into())
            .spawn(move || reader.run(&address, &all))?;
        Ok(chat)
    }

    /// Starts `observer`, a `sheprd-acp observe` command, and reads the
    /// terminal agent's conversation from it once: it is not restarted, and
    /// the chat closes when it ends. Its steps reach only its own
    /// subscribers, never notifications: the agent's terminal has its own.
    pub(crate) fn observe(
        pane: String,
        mut observer: process::Command,
    ) -> std::io::Result<Arc<Self>> {
        let mut child = observer
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (Some(writer), Some(reader)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::ErrorKind::BrokenPipe.into());
        };
        // Its own channel, so its steps reach no notifications.
        let (all, _) = broadcast::channel(1);
        let chat = Self::new(pane, all.clone());
        let child = Arc::new(Mutex::new(child));
        let observed = chat.clone();
        let spawned = thread::Builder::new()
            .name("herdr-remote-observer".into())
            .spawn({
                let child = child.clone();
                move || {
                    observed.connected(reader, writer, Link::Child(child.clone()), None, &all);
                    observed.closed.store(true, Ordering::SeqCst);
                    // Said even when it never connected, so whoever waits
                    // for its first transcript learns at once.
                    lock(&observed.state).connected = false;
                    observed.publish(Event::Connection, &all);
                    let _ = lock(&child).wait();
                }
            });
        if let Err(error) = spawned {
            let mut child = lock(&child);
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok(chat)
    }

    fn new(pane: String, all: broadcast::Sender<(String, Event)>) -> Arc<Self> {
        let (events, _) = broadcast::channel(SUBSCRIBERS_QUEUE);
        Arc::new(Self {
            pane,
            state: Mutex::new(State::default()),
            events,
            replies: Mutex::new(HashMap::new()),
            closed: AtomicBool::new(false),
            closer: Mutex::new(None),
            all,
            row_summary: Mutex::new(None),
        })
    }

    /// Whether it ended for good: closed, or an observer that finished.
    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) fn dummy_for_test(pane: &str) -> Arc<Self> {
        let (all, _) = broadcast::channel(1);
        Self::new(pane.to_owned(), all)
    }

    /// Whether the first transcript arrives within `within`: false when
    /// the connection ends first, as an observer that cannot read the
    /// conversation does, or nothing comes in time.
    pub(crate) async fn opened(&self, within: Duration) -> bool {
        let mut events = self.events.subscribe();
        let deadline = tokio::time::sleep(within);
        tokio::pin!(deadline);
        loop {
            if lock(&self.state).cursor.is_some() {
                return true;
            }
            if self.is_closed() {
                return false;
            }
            tokio::select! {
                () = &mut deadline => return false,
                event = events.recv() => {
                    if matches!(event, Err(broadcast::error::RecvError::Closed)) {
                        return false;
                    }
                }
            }
        }
    }

    /// How many phones follow it now.
    pub(crate) fn followers(&self) -> usize {
        self.events.receiver_count()
    }

    /// The transcript now and a subscription to every step after it. The
    /// subscription is taken first, so a step between the two is seen
    /// twice at worst, which only renders the same view again.
    pub(crate) fn subscribe(&self) -> (View, broadcast::Receiver<Event>) {
        let receiver = self.events.subscribe();
        (self.view(), receiver)
    }

    /// The new-chat workflow may send its first prompt after the private
    /// transport is connected and the provider has answered session/open.
    pub(super) fn ready_to_open(&self) -> bool {
        let state = lock(&self.state);
        state.connected
            && state.cursor.is_some()
            && state.transcript.status != sheprd_chat_protocol::Status::Starting
    }

    pub(crate) fn view(&self) -> View {
        let state = lock(&self.state);
        View {
            transcript: state.transcript.clone(),
            connected: state.connected,
        }
    }

    /// The transcript now and the stream position it includes, for a
    /// subscriber that must skip the queued changes already in it.
    pub(crate) fn base(&self) -> (Transcript, Option<Cursor>) {
        let state = lock(&self.state);
        (state.transcript.clone(), state.cursor)
    }

    /// A phone can check a reference without downloading another chat's transcript.
    pub(crate) fn connected_cursor(&self) -> Option<Cursor> {
        let state = lock(&self.state);
        if self.is_closed() {
            return None;
        }
        state.connected_cursor()
    }

    /// Reads the transcript in place, for work that must not copy it.
    pub(crate) fn read<R>(&self, read: impl FnOnce(&Transcript) -> R) -> R {
        read(&lock(&self.state).transcript)
    }

    /// What a list row shows, without copying the transcript.
    pub(crate) fn summary(&self) -> Summary {
        let state = lock(&self.state);
        let transcript = &state.transcript;
        Summary {
            epoch: state.connected_cursor().map(|cursor| cursor.epoch),
            connected: state.connected,
            thread_id: state.thread.as_ref().map(|thread| thread.id),
            inbox: transcript.inbox,
            standing: transcript.standing(),
            status: transcript.status.clone(),
            question: transcript.permissions.first().cloned(),
            questions: transcript.permissions.len(),
            last_text: transcript
                .entries
                .iter()
                .rev()
                .find_map(|entry| match &entry.kind {
                    sheprd_chat_protocol::EntryKind::Agent { text } => Some(excerpt(
                        &crate::push::directives::without_next_steps(text),
                        140,
                    )),
                    _ => None,
                }),
            first_prompt: first_prompt(transcript),
            row_summary: lock(&self.row_summary).clone(),
            turn_started_ms: transcript.turn.map(|turn| turn.started_ms),
            last_turn_ended_ms: transcript.last_turn_ended_ms(),
            agent: transcript.agent.clone(),
            usage_percent: transcript
                .usage
                .as_ref()
                .map(sheprd_chat_protocol::Usage::percent),
            running: transcript.still_running(),
        }
    }

    /// Sends `command` and waits for the program's answer: `None` when it
    /// accepted it.
    pub(crate) async fn command(&self, command: Command) -> Result<Option<Rejection>> {
        self.command_for_epoch(command, None).await
    }

    /// Bind a mobile context prompt to the writer of the checked chat.
    pub(crate) async fn command_for_epoch(
        &self,
        command: Command,
        epoch: Option<&str>,
    ) -> Result<Option<Rejection>> {
        if relays_guest(&command) {
            return Ok(Some(Rejection::Unsupported));
        }
        self.command_with_id(CommandId::random(), command, epoch)
            .await
    }

    pub(crate) async fn command_with_id(
        &self,
        id: CommandId,
        command: Command,
        epoch: Option<&str>,
    ) -> Result<Option<Rejection>> {
        match self.request(id, command, epoch).await? {
            Reply::Ack(rejected) => Ok(rejected),
            Reply::History(_) => Err(Error::ChatUnavailable),
        }
    }

    pub(crate) async fn history(&self, epoch: uuid::Uuid, before: EntryId) -> Result<HistoryPage> {
        let command = Command::LoadHistory { before, limit: 100 };
        let reply = self
            .request(CommandId::random(), command, Some(&epoch.to_string()))
            .await?;
        let Reply::History(page) = reply else {
            return Err(Error::ChatUnavailable);
        };
        if self
            .connected_cursor()
            .is_none_or(|cursor| cursor.epoch != epoch)
        {
            return Err(Error::ChatUnavailable);
        }
        Ok(page)
    }

    async fn request(&self, id: CommandId, command: Command, epoch: Option<&str>) -> Result<Reply> {
        let (sender, receiver) = oneshot::channel();
        {
            // Keep the writer and its confirmed cursor under the same lock
            // until enqueue, even if another snapshot resets the epoch.
            let state = lock(&self.state);
            let writer = state.writer.as_ref().ok_or(Error::ChatUnavailable)?;
            if let Some(expected) = epoch
                && (self.is_closed()
                    || state
                        .connected_cursor()
                        .is_none_or(|c| c.epoch.to_string() != expected))
            {
                return Err(Error::ChatUnavailable);
            }
            let mut replies = lock(&self.replies);
            replies.retain(|_, sender| !sender.is_closed());
            if replies.len() >= MAX_COMMANDS || replies.contains_key(&id) {
                return Err(Error::Busy);
            }
            writer
                .try_send(ClientMessage::Command { command, id })
                .map_err(|error| match error {
                    TrySendError::Full(_) => Error::Busy,
                    TrySendError::Disconnected(_) => Error::ChatUnavailable,
                })?;
            replies.insert(id, sender);
        }
        let answer = tokio::time::timeout(ACK_TIMEOUT, receiver).await;
        if answer.is_err() {
            lock(&self.replies).remove(&id);
        }
        answer
            .map_err(|_| Error::Timeout)?
            .map_err(|_| Error::ChatUnavailable)
    }

    /// Ends the connection for good, without waiting.
    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        if let Ok(closer) = self.closer.try_lock()
            && let Some(closer) = closer.as_ref()
        {
            closer.close();
        }
    }

    fn run(&self, address: &Path, all: &broadcast::Sender<(String, Event)>) {
        let mut retry = Duration::from_millis(500);
        while !self.closed.load(Ordering::SeqCst) {
            let since = lock(&self.state).cursor;
            if let Ok(connection) = Connection::connect(address, CONNECT_TIMEOUT)
                && let Ok((reader, writer, closer)) = connection.split()
            {
                retry = Duration::from_millis(500);
                self.connected(reader, writer, Link::Socket(closer), since, all);
            }
            self.set_connected(false, all);
            thread::sleep(retry);
            retry = (retry * 2).min(MAX_RETRY);
        }
    }

    fn connected(
        &self,
        reader: impl Read,
        writer: impl Write + Send + 'static,
        closer: Link,
        since: Option<Cursor>,
        all: &broadcast::Sender<(String, Event)>,
    ) {
        let Ok(writer_closer) = closer.try_clone() else {
            return;
        };
        if let Ok(clone) = closer.try_clone() {
            *lock(&self.closer) = Some(clone);
        }
        // A close that came while connecting is seen here.
        if self.closed.load(Ordering::SeqCst) {
            closer.close();
            *lock(&self.closer) = None;
            return;
        }
        let (sender, queued) = mpsc::sync_channel(MAX_COMMANDS);
        let hello = ClientMessage::Hello {
            client: ClientKind::RemoteInbox,
            revision: PHONE_REVISION,
            since,
            version: VERSION,
            drafts: true,
            auth: true,
            initial_tail: 0,
            lazy_media: false,
            viewed: true,
        };
        if thread::Builder::new()
            .name("herdr-remote-chat-writer".into())
            .spawn(move || write(writer, &writer_closer, hello, &queued))
            .is_err()
        {
            closer.close();
            *lock(&self.closer) = None;
            return;
        }
        lock(&self.state).set_writer(Some(sender));
        let mut reader = BufReader::new(reader);
        while let Ok(Some(message)) = read_frame::<_, ServerMessage>(&mut reader) {
            if !self.receive(message, all) {
                break;
            }
        }
        lock(&self.state).set_writer(None);
        closer.close();
        *lock(&self.closer) = None;
        // Commands in flight end with the connection.
        lock(&self.replies).clear();
    }

    /// Applies one message; false ends the connection.
    fn receive(&self, message: ServerMessage, all: &broadcast::Sender<(String, Event)>) -> bool {
        match message {
            ServerMessage::Welcome { .. } => {
                self.set_connected(true, all);
                true
            }
            ServerMessage::Snapshot {
                cursor,
                mut transcript,
            } => {
                let transcript = {
                    let mut state = lock(&self.state);
                    state.phone_snapshot(&mut transcript);
                    state.confirm(cursor);
                    state.transcript = Transcript::clone(&transcript);
                    Arc::new(*transcript)
                };
                self.publish(Event::Reset { transcript, cursor }, all);
                true
            }
            ServerMessage::DeltaSnapshot(delta) => {
                let transcript = {
                    let mut state = lock(&self.state);
                    let valid = state.cursor.is_some_and(|known| {
                        known.epoch == delta.cursor.epoch
                            && known.seq == delta.base_seq
                            && delta.cursor.seq >= delta.base_seq
                    });
                    if !valid || state.transcript.apply_delta(&delta, false).is_err() {
                        state.cursor = None;
                        return false;
                    }
                    state.confirm(delta.cursor);
                    Arc::new(state.transcript.clone())
                };
                self.publish(
                    Event::Reset {
                        transcript,
                        cursor: delta.cursor,
                    },
                    all,
                );
                true
            }
            ServerMessage::Change { change, cursor } => {
                let change = {
                    let mut state = lock(&self.state);
                    if state.cursor.is_none_or(|known| known.epoch != cursor.epoch) {
                        state.cursor = None;
                        return false;
                    }
                    let change = state.phone_change(change);
                    if state.transcript.apply(&change).is_err() {
                        // Start over from a snapshot.
                        state.cursor = None;
                        return false;
                    }
                    state.confirm(cursor);
                    Arc::new(change)
                };
                self.publish(Event::Change { change, cursor }, all);
                true
            }
            // History precedes its Ack. Only the requesting phone gets the
            // page, and the subsequent Ack (or a late reply) has no waiter.
            ServerMessage::History {
                id,
                mut entries,
                has_more,
                trimmed,
            } => {
                if let Some(sender) = lock(&self.replies).remove(&id) {
                    entries.iter_mut().for_each(continuation::for_phone);
                    let _ = sender.send(Reply::History(HistoryPage {
                        entries,
                        has_more,
                        trimmed,
                    }));
                }
                true
            }
            ServerMessage::Media { .. } | ServerMessage::Outline { .. } => false,
            ServerMessage::Ack { id, rejected } => {
                if let Some(sender) = lock(&self.replies).remove(&id) {
                    let _ = sender.send(Reply::Ack(rejected));
                }
                true
            }
            ServerMessage::Bye { .. } => false,
        }
    }

    fn set_connected(&self, connected: bool, all: &broadcast::Sender<(String, Event)>) {
        let changed = {
            let mut state = lock(&self.state);
            std::mem::replace(&mut state.connected, connected) != connected
        };
        if changed {
            self.publish(Event::Connection, all);
        }
    }

    /// Marks a summary running from `now_ms`, unless one already is.
    pub(crate) fn begin_summary(&self, now_ms: u64) -> bool {
        let mut summary = lock(&self.row_summary);
        if matches!(*summary, Some(crate::hub::RowSummary::Pending { .. })) {
            return false;
        }
        *summary = Some(crate::hub::RowSummary::Pending { since_ms: now_ms });
        drop(summary);
        self.publish(Event::Summary, &self.all);
        true
    }

    /// Keeps the summary, or why there is none, and redraws the lists.
    pub(crate) fn finish_summary(&self, summary: crate::hub::RowSummary) {
        *lock(&self.row_summary) = Some(summary);
        self.publish(Event::Summary, &self.all);
    }

    fn publish(&self, event: Event, all: &broadcast::Sender<(String, Event)>) {
        let _ = all.send((self.pane.clone(), event.clone()));
        let _ = self.events.send(event);
    }
}

/// The writer thread: the greeting, then each queued command in order,
/// until the connection ends or a write fails.
fn write(
    writer: impl Write,
    closer: &Link,
    hello: ClientMessage,
    queued: &Receiver<ClientMessage>,
) {
    let mut writer = BufWriter::new(writer);
    if write_frame(&mut writer, &hello).is_ok() {
        while let Ok(message) = queued.recv() {
            if write_frame(&mut writer, &message).is_err() {
                break;
            }
        }
    }
    closer.close();
}

/// Whether `command` relays a guest's words. Phones speak for the person,
/// and every phone shares this one connection, which the chat program
/// would keep to guest prompts from then on: none go through it.
pub(crate) fn relays_guest(command: &Command) -> bool {
    match command {
        Command::GuestPrompt { .. } => true,
        Command::Prompt { origin, .. } => {
            origin.as_ref().is_some_and(|origin| origin.guest.is_some())
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::hub::chat::*;

    #[tokio::test]
    async fn history_is_private_correlated_and_bound_to_one_epoch()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        use sheprd_chat_protocol::{Entry, EntryKind, Guest};
        let chat = Chat::dummy_for_test("pane");
        let (writer, commands) = mpsc::sync_channel(MAX_COMMANDS);
        let cursor = Cursor::new_epoch();
        {
            let mut state = lock(&chat.state);
            state.set_writer(Some(writer));
            state.connected = true;
            state.confirm(cursor);
        }
        let (_, mut events) = chat.subscribe();
        let request = chat.history(cursor.epoch, EntryId(42));
        tokio::pin!(request);
        tokio::select! {
            biased;
            _ = &mut request => panic!("page returned before its command"),
            () = tokio::task::yield_now() => {}
        }
        let ClientMessage::Command {
            id,
            command:
                Command::LoadHistory {
                    before: EntryId(42),
                    limit: 100,
                },
        } = commands.try_recv()?
        else {
            panic!("missing history request");
        };
        let page = |id, entries| ServerMessage::History {
            id,
            entries,
            has_more: true,
            trimmed: false,
        };
        assert!(chat.receive(page(CommandId::random(), vec![]), &chat.all));
        let entry = Entry {
            id: EntryId(41),
            kind: EntryKind::User {
                text: "hello".into(),
                files: 0,
                note: None,
                guest: Some(Guest::new("Bob", "web")),
            },
        };
        assert!(chat.receive(page(id, vec![entry]), &chat.all));
        assert!(chat.receive(ServerMessage::Ack { id, rejected: None }, &chat.all));
        let answer = request.await?;
        assert!(answer.has_more);
        assert!(
            matches!(&answer.entries[0].kind, EntryKind::User { guest: None, text, .. } if text == "Bob via web: hello")
        );
        assert!(chat.base().0.entries.is_empty());
        assert!(events.try_recv().is_err());
        assert!(matches!(
            chat.history(Cursor::new_epoch().epoch, EntryId(41)).await,
            Err(Error::ChatUnavailable)
        ));
        assert!(commands.try_recv().is_err());
        Ok(())
    }

    #[tokio::test]
    async fn context_writer_waits_for_its_own_cursor_on_reconnect() {
        let chat = Chat::dummy_for_test("pane");
        let attach = || {
            let (sender, queued) = mpsc::sync_channel(MAX_COMMANDS);
            lock(&chat.state).set_writer(Some(sender));
            assert!(chat.receive(
                ServerMessage::Welcome {
                    agent: "Agent".into(),
                    pane: None,
                    version: VERSION,
                },
                &chat.all
            ));
            queued
        };
        let snapshot = |cursor| {
            assert!(chat.receive(
                ServerMessage::Snapshot {
                    cursor,
                    transcript: Box::new(Transcript::new("Agent")),
                },
                &chat.all
            ));
        };
        let original = Cursor::new_epoch();
        let old = original.epoch.to_string();
        let _first = attach();
        snapshot(original);
        assert_eq!(chat.connected_cursor(), Some(original));
        assert_eq!(chat.summary().epoch, Some(original.epoch));

        lock(&chat.state).set_writer(None);
        chat.set_connected(false, &chat.all);
        let second = attach();
        assert_eq!(chat.base().1, Some(original));
        assert_eq!(chat.connected_cursor(), None);
        assert_eq!(chat.summary().epoch, None);
        let reject_old = || chat.command_for_epoch(Command::Cancel, Some(&old));
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(1), reject_old()).await,
            Ok(Err(Error::ChatUnavailable))
        ));
        let replacement = Cursor::new_epoch();
        snapshot(replacement);
        assert_eq!(chat.connected_cursor(), Some(replacement));
        assert_eq!(chat.summary().epoch, Some(replacement.epoch));
        assert!(matches!(reject_old().await, Err(Error::ChatUnavailable)));
        assert!(matches!(second.try_recv(), Err(mpsc::TryRecvError::Empty)));

        // A resumed stream can send a change instead of a snapshot.
        let _third = attach();
        assert_eq!(chat.connected_cursor(), None);
        let next = Cursor {
            seq: 1,
            ..replacement
        };
        assert!(chat.receive(
            ServerMessage::Change {
                cursor: next,
                change: sheprd_chat_protocol::Change::Clients { count: 1 },
            },
            &chat.all
        ));
        assert_eq!(chat.connected_cursor(), Some(next));
        chat.close();
        assert_eq!(chat.connected_cursor(), None);
    }
}
