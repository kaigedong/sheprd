use super::*;
use sheprd_chat_protocol::{
    Change, ClientMessage, Cursor, Entry, EntryId, EntryKind, ServerMessage, Status, Transcript,
    VERSION, read_frame, write_frame,
};
use sheprd_client::private_endpoint::{Closer, Connection, Listener, Reader, Writer};
use std::{
    io::{Read, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

mod action_buttons;
mod activity;
mod agent_advice;
mod agent_picker;
mod agent_row_rescroll;
mod ask_agent;
mod attachments;
mod auto_accept_config;
mod auto_convert_typing;
mod auto_rename_spaces;
mod automations;
mod carry;
mod chats;
mod code;
mod code_options;
mod code_scroll_axis;
mod composer;
mod controls;
mod convert;
mod core_convert;
mod core_panes;
mod delta_sync;
#[cfg(feature = "diagram")]
mod diagrams;
mod discovery;
mod dispatch_brief;
mod drafts;
mod earlier;
mod effects;
mod embeds;
mod empty;
mod en_xa;
mod fast_attach;
mod feature;
mod file_links;
mod focus_landing;
mod glide;
mod guests;
mod handoffs;
mod history_pagination;
mod html_writing;
mod ia;
mod imessage;
mod jump;
mod kit;
mod layouts;
mod lazy_media;
mod link;
mod list;
mod loading;
mod luau;
mod machine_viewer;
mod menus;
mod next_steps;
mod notices;
mod observed_status;
mod observer_program;
mod opencode;
mod origin;
mod origin_pull;
mod outline;
mod overlay;
mod pane_menu;
mod pane_name;
mod pasted;
mod pending_drafts;
mod phases;
mod pinned;
mod prepared;
mod questions;
mod rail;
mod rail_checks;
mod rail_live_buttons;
mod rail_pull_requests;
mod rail_resize;
mod rail_shared;
mod recall;
mod relocale;
mod restore;
mod resume_picker;
mod running;
mod scrollbar;
mod selection;
mod sent_notes;
mod session;
mod shared_drafts;
mod shortcut_marks;
mod shortcuts;
mod sign_in;
mod space_title;
mod start;
mod start_background;
mod start_brief;
mod start_resume;
mod stop;
mod streaming;
mod subagents;
mod terminal_input;
mod timeline;
mod tool_glance;
mod tool_indent;
mod tool_pane;
mod tool_pane_groups;
mod tool_pane_live_fold;
mod tool_pane_narrow;
mod tool_previews;
mod top_gap;
mod turns;
mod typography;
mod uploads;
mod user_messages;
mod viewer;
mod visual;
mod voice;
mod widget_toggle;
mod widgets;
mod width;
mod working;
mod worktree_landing;
mod zoom;

/// How long a test waits on a worker or a socket before failing.
const WAIT: Duration = Duration::from_secs(5);

/// Where a prompt typed in a chat on this machine says it comes from.
/// The chat shows the agent's `::next` suggestions as chips, so it says so.
const TYPED_HERE: sheprd_chat_protocol::Origin = sheprd_chat_protocol::Origin {
    device: sheprd_chat_protocol::Device::Desktop,
    via: sheprd_chat_protocol::Via::Local,
    phone: None,
    guest: None,
    spoken: false,
    suggests: true,
    shortcuts: Vec::new(),
};

fn epoch(n: u128) -> uuid::Uuid {
    uuid::Uuid::from_u128(n)
}

fn cursor(n: u128, seq: u64) -> Cursor {
    Cursor {
        epoch: epoch(n),
        seq,
    }
}

fn welcome() -> ServerMessage {
    ServerMessage::Welcome {
        agent: "Claude".into(),
        pane: Some("p1".into()),
        version: VERSION,
    }
}

fn agent(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Agent { text: text.into() },
    }
}

fn snapshot(at: Cursor, entries: Vec<Entry>) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.entries = entries;
    transcript.status = Status::Idle;
    ServerMessage::Snapshot {
        cursor: at,
        transcript: Box::new(transcript),
    }
}

fn change(change: Change, at: Cursor) -> ServerMessage {
    ServerMessage::Change { change, cursor: at }
}

fn append(id: u64, text: &str) -> Change {
    Change::Append {
        id: EntryId(id),
        text: text.into(),
    }
}

/// Polls until `done` holds, at most [`WAIT`].
fn wait_until(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// An address nothing listens at, unique to the test.
fn address(name: &str) -> (Option<tempfile::TempDir>, PathBuf) {
    #[cfg(unix)]
    {
        // macOS's default temporary directory can exceed sockaddr_un's bound.
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let path = dir.path().join(format!("{name}.sock"));
        (Some(dir), path)
    }
    #[cfg(windows)]
    {
        let unique = uuid::Uuid::new_v4().simple();
        (
            None,
            PathBuf::from(format!(r"\\.\pipe\herdr-gui-test-{name}-{unique}")),
        )
    }
}

/// A stand-in for `herdr-acp`: a private endpoint whose connections a thread
/// accepts, since a pipe listener cannot be polled.
struct Program {
    _dir: Option<tempfile::TempDir>,
    accepted: mpsc::Receiver<Connection>,
    /// The accepting thread, until [`Program::stop`].
    listening: Option<std::thread::JoinHandle<()>>,
    path: PathBuf,
    stopping: Arc<AtomicBool>,
}

impl Program {
    fn new() -> Self {
        let (dir, path) = address("chat");
        let listener = Listener::bind(&path).unwrap();
        let (sender, accepted) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&stopping);
        // Blocks in `accept` until the test process ends or `stop` wakes it.
        let listening = std::thread::spawn(move || {
            while let Ok(connection) = listener.accept() {
                if stop.load(Ordering::Acquire) || sender.send(connection).is_err() {
                    return;
                }
            }
        });
        Self {
            _dir: dir,
            accepted,
            listening: Some(listening),
            path,
            stopping,
        }
    }

    /// Stops listening, as a program that went away does: on Windows its
    /// pipe is gone, on Unix nothing answers at its socket.
    fn stop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        // Wakes the blocked `accept`.
        let _ = Connection::connect(&self.path, WAIT);
        if let Some(listening) = self.listening.take() {
            listening.join().unwrap();
        }
    }

    /// Accepts the next client and reads its greeting.
    fn accept(&self) -> (Peer, ClientMessage) {
        let connection = self
            .accepted
            .recv_timeout(WAIT)
            .expect("no client connected");
        let (mut reader, writer, closer) = connection.split().unwrap();
        reader.set_timeout(Some(WAIT)).unwrap();
        let mut peer = Peer {
            _closer: closer,
            reader,
            writer,
        };
        let hello = read(&mut peer).expect("a greeting");
        (peer, hello)
    }
}

/// The program's end of one connection.
struct Peer {
    _closer: Closer,
    reader: Reader,
    writer: Writer,
}

impl Read for Peer {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reader.read(buf)
    }
}

impl Write for Peer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writer.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

fn read(stream: &mut Peer) -> Option<ClientMessage> {
    read_frame(stream).unwrap()
}

fn send(stream: &mut Peer, message: &ServerMessage) {
    write_frame(stream, message).unwrap();
}

fn hello(since: Option<Cursor>) -> ClientMessage {
    ClientMessage::Hello {
        client: sheprd_chat_protocol::ClientKind::Gui,
        revision: sheprd_chat_protocol::REVISION,
        since,
        version: VERSION,
        drafts: false,
        auth: false,
        initial_tail: super::link::INITIAL_TAIL,
        lazy_media: true,
        viewed: false,
    }
}

pub(crate) struct AttachedGuard {
    _program: Program,
    _stream: Peer,
}

impl Chats {
    /// Attaches a stand-in live chat pane for `target` (such as a T3 Code thread)
    /// and returns a guard keeping the stand-in program alive.
    pub(crate) fn attach_for_test(
        &mut self,
        target: Target,
        service: Option<sheprd_chat_protocol::ChatService>,
    ) -> AttachedGuard {
        let program = Program::new();
        let pane_id = target.pane_id.clone();
        let path = program.path.clone();
        let now = Instant::now();
        self.reconcile(vec![target], now, &mut |_, since, resend| {
            super::link::Link::start(path.clone(), since, resend)
        });
        let (mut stream, _) = program.accept();
        send(
            &mut stream,
            &ServerMessage::Welcome {
                agent: "T3 Code".into(),
                pane: Some(pane_id.clone()),
                version: VERSION,
            },
        );
        let mut transcript = Transcript::new("T3 Code");
        transcript.service = service;
        transcript.status = Status::Idle;
        send(
            &mut stream,
            &ServerMessage::Snapshot {
                cursor: cursor(1, 0),
                transcript: Box::new(transcript),
            },
        );
        wait_until(|| {
            self.poll(now, |_| true);
            self.pane(&pane_id)
                .is_some_and(super::chats::ChatPane::attached)
        });
        AttachedGuard {
            _program: program,
            _stream: stream,
        }
    }
}
