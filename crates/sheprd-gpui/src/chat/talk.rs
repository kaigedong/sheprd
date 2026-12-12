//! Voice mode over a chat, as on the phone: the person talks, and when
//! they pause what they said is written down by their transcription
//! provider and sent to the agent as a spoken prompt; the answer is read
//! aloud while it streams in, then the microphone opens again. Every word
//! stays in the chat as text.
//!
//! [`conversation`] decides what happens; this module carries it out. The
//! microphone reports on its own thread into a bounded channel the window
//! drains each tick, transcription runs on the background executor, and
//! the answer is read by [`SpokenReply`]'s workers, so nothing here blocks
//! the UI thread.

mod conversation;
mod render;
mod turn;
mod waves;

use self::conversation::{Action, Conversation};
use crate::{
    SheprdWindow,
    i18n::{Localize, fl},
    voice::{
        listen::{Heard, Listener},
        reply::SpokenReply,
        transcribe::{self, TranscriptionAccount, Wav},
    },
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Command, MAX_PROMPT_SIZE};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        mpsc::{Receiver, TryRecvError, sync_channel},
    },
    time::{Duration, Instant},
};

/// Microphone reports waiting for the window; levels beyond it are dropped.
const HEARD: usize = 64;
/// How often voice mode looks for a transcription provider again while it
/// has none, so choosing one in Settings starts it.
const RECHECK: Duration = Duration::from_secs(2);

/// Who writes down what is said.
enum Setup {
    Loading,
    /// None chosen, or the choice could not be read (the reason).
    Unavailable(Option<String>),
    Ready(Arc<Ready>),
}

struct Ready {
    account: TranscriptionAccount,
    language: Option<String>,
}

/// Voice mode's state over one chat.
pub(crate) struct Talk {
    conversation: Conversation,
    setup: Setup,
    /// When the provider was last looked for.
    checked: Instant,
    listener: Option<Listener>,
    heard: Option<Receiver<Heard>>,
    reply: SpokenReply,
    /// Holds the keyboard, so typing never reaches the composer behind.
    focus: FocusHandle,
    /// When voice mode opened, for its clock and to tell it from a later one.
    opened: Instant,
    closing: bool,
    /// The transcript as last followed.
    seen: (u64, u64),
    /// What was drawn last, so a tick redraws only when it changed.
    drawn: u64,
    waves: waves::Waves,
}

impl Talk {
    fn new(conversation: Conversation, focus: FocusHandle) -> Self {
        Self {
            conversation,
            setup: Setup::Loading,
            checked: Instant::now(),
            listener: None,
            heard: None,
            reply: SpokenReply::default(),
            focus,
            opened: Instant::now(),
            closing: false,
            seen: (0, 0),
            drawn: 0,
            waves: waves::Waves::default(),
        }
    }

    /// The keyboard's handle while voice mode is open, not once it leaves.
    pub(crate) fn open_focus(&self) -> Option<&FocusHandle> {
        (!self.closing).then_some(&self.focus)
    }

    pub(crate) fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// Opens the microphone, closing the one before. Its reports from
    /// then on are the only ones read.
    fn listen(&mut self) -> std::io::Result<()> {
        self.stop_listening();
        let (sender, receiver) = sync_channel(HEARD);
        self.listener = Some(Listener::start(move |heard| match heard {
            // The waves can lose a level; nothing else may be lost.
            Heard::Level(_) => {
                let _ = sender.try_send(heard);
            }
            heard => {
                let _ = sender.send(heard);
            }
        })?);
        self.heard = Some(receiver);
        Ok(())
    }

    fn stop_listening(&mut self) {
        if let Some(listener) = self.listener.take() {
            listener.stop();
        }
        self.heard = None;
    }

    /// The microphone's reports so far, at most [`HEARD`] a tick.
    fn drain(&mut self) -> Vec<Heard> {
        let Some(receiver) = &self.heard else {
            return Vec::new();
        };
        let mut heard = Vec::new();
        while heard.len() < HEARD {
            match receiver.try_recv() {
                Ok(report) => heard.push(report),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.heard = None;
                    break;
                }
            }
        }
        heard
    }

    /// What the view shows, apart from the waves, which ask for their own
    /// frames.
    fn look(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let conversation = &self.conversation;
        (
            conversation.phase(),
            conversation.heard(),
            conversation.doing(),
            conversation.notice(),
            conversation.can_send_now(),
        )
            .hash(&mut hasher);
        (
            self.reply.saying(),
            self.reply.said().len(),
            self.reply.problem(),
            self.opened.elapsed().as_secs(),
            matches!(self.setup, Setup::Ready(_)),
        )
            .hash(&mut hasher);
        hasher.finish()
    }
}

impl SheprdWindow {
    /// Whether voice mode is open over the chat in `pane_id` and holds the
    /// keyboard.
    pub(crate) fn chat_voice_open(&self, pane_id: &str) -> bool {
        self.chats
            .pane(pane_id)
            .and_then(|pane| pane.voice.as_ref())
            .is_some_and(|talk| !talk.closing)
    }

    /// Opens voice mode over the chat in `pane_id`, ending it over any
    /// other chat: there is one microphone. Whether it opened.
    pub(crate) fn open_chat_voice(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self
            .chats
            .pane(pane_id)
            .is_some_and(|pane| pane.available() && pane.input() == super::ChatInput::Composer)
        {
            return false;
        }
        if self.chat_voice_open(pane_id) {
            return true;
        }
        let others: Vec<String> = self
            .chats
            .panes()
            .filter(|pane| pane.voice.is_some() && pane.target.pane_id != pane_id)
            .map(|pane| pane.target.pane_id.clone())
            .collect();
        for other in others {
            self.close_chat_voice(&other, window, cx);
        }
        self.focus_chat(pane_id, window, cx);
        let focus = cx.focus_handle();
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return false;
        };
        let mut talk = Talk::new(Conversation::new(pane.session.transcript()), focus.clone());
        talk.seen = pane.session.changes();
        pane.voice = Some(Box::new(talk));
        window.focus(&focus, cx);
        self.load_chat_voice_account(pane_id, cx);
        self.redraw_terminal(cx);
        cx.notify();
        true
    }

    /// Ends voice mode over `pane_id`, letting the view go once it has
    /// faded, and gives the keyboard back to the composer. Whether it was
    /// open.
    pub(crate) fn close_chat_voice(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(talk) = self
            .chats
            .pane_mut(pane_id)
            .and_then(|pane| pane.voice.as_deref_mut())
            .filter(|talk| !talk.closing)
        else {
            return false;
        };
        let actions = talk.conversation.end();
        talk.closing = true;
        let opened = talk.opened;
        self.run_chat_voice(pane_id, actions, cx);
        if let Some(focus) = self
            .chats
            .pane(pane_id)
            .and_then(|pane| pane.input_focus(cx))
        {
            window.focus(&focus, cx);
        }
        let pane_id = pane_id.to_owned();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(crate::motion::duration(crate::motion::LEAVE))
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(pane) = this.chats.pane_mut(&pane_id) else {
                    return;
                };
                if pane
                    .voice
                    .as_ref()
                    .is_some_and(|talk| talk.closing && talk.opened == opened)
                {
                    pane.voice = None;
                    this.redraw_terminal(cx);
                    cx.notify();
                }
            });
        })
        .detach();
        self.redraw_terminal(cx);
        cx.notify();
        true
    }

    /// Looks for the transcription provider off the UI thread; it reads
    /// the saved accounts from disk.
    fn load_chat_voice_account(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(talk) = self
            .chats
            .pane_mut(pane_id)
            .and_then(|pane| pane.voice.as_deref_mut())
        else {
            return;
        };
        talk.checked = Instant::now();
        // Tests set what was found themselves; none reads this user's files.
        if cfg!(test) {
            return;
        }
        let opened = talk.opened;
        let pane_id = pane_id.to_owned();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    transcribe::account().map(|account| {
                        account.map(|account| {
                            let language = transcribe::language(account.provider);
                            Ready { account, language }
                        })
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.chat_voice_account(&pane_id, opened, found, cx);
            });
        })
        .detach();
    }

    /// What looking for the provider found: with one, the microphone opens.
    fn chat_voice_account(
        &mut self,
        pane_id: &str,
        opened: Instant,
        found: Result<Option<Ready>, crate::voice::Error>,
        cx: &mut Context<Self>,
    ) {
        let Some(talk) = self
            .chats
            .pane_mut(pane_id)
            .and_then(|pane| pane.voice.as_deref_mut())
            .filter(|talk| talk.opened == opened && !talk.closing)
        else {
            return;
        };
        if matches!(talk.setup, Setup::Ready(_)) {
            return;
        }
        talk.setup = match found {
            Ok(Some(ready)) => Setup::Ready(Arc::new(ready)),
            Ok(None) => Setup::Unavailable(None),
            Err(error) => Setup::Unavailable(Some(error.to_string())),
        };
        if matches!(talk.setup, Setup::Ready(_)) {
            let actions = talk.conversation.listen();
            self.run_chat_voice(pane_id, actions, cx);
        }
        self.redraw_terminal(cx);
        cx.notify();
    }

    /// Runs one of the conversation's steps from a control.
    fn chat_voice_step(
        &mut self,
        pane_id: &str,
        step: impl FnOnce(&mut Conversation) -> Vec<Action>,
        cx: &mut Context<Self>,
    ) {
        let Some(talk) = self
            .chats
            .pane_mut(pane_id)
            .and_then(|pane| pane.voice.as_deref_mut())
            .filter(|talk| !talk.closing)
        else {
            return;
        };
        let actions = step(&mut talk.conversation);
        self.run_chat_voice(pane_id, actions, cx);
        self.redraw_terminal(cx);
        cx.notify();
    }

    /// Carries out what the conversation asked for, and what that leads to.
    fn run_chat_voice(&mut self, pane_id: &str, actions: Vec<Action>, cx: &mut Context<Self>) {
        let mut queue = VecDeque::from(actions);
        while let Some(action) = queue.pop_front() {
            let Some(pane) = self.chats.pane_mut(pane_id) else {
                return;
            };
            let Some(talk) = pane.voice.as_deref_mut() else {
                return;
            };
            match action {
                Action::Listen => {
                    if let Err(error) = talk.listen() {
                        queue.extend(talk.conversation.hear(Heard::Failed(error.to_string())));
                    }
                }
                Action::StopListening => talk.stop_listening(),
                Action::SendNow => {
                    if let Some(listener) = &talk.listener {
                        listener.send_now();
                    }
                }
                Action::Transcribe { ask, audio } => match &talk.setup {
                    Setup::Ready(ready) => {
                        let ready = ready.clone();
                        self.transcribe_chat_voice(pane_id, ask, audio, ready, cx);
                    }
                    _ => queue.extend(
                        talk.conversation
                            .transcribed(ask, Err(crate::voice::Error::TranscriptionInvalid)),
                    ),
                },
                Action::Prompt(text) => {
                    if text.len() > MAX_PROMPT_SIZE {
                        talk.conversation.send_failed(fl!("chat-prompt-too-long"));
                        continue;
                    }
                    let mut origin = pane.target.origin(cx);
                    origin.spoken = true;
                    let sent = pane.send(Command::Prompt {
                        attachments: Vec::new(),
                        origin: Some(origin),
                        text,
                    });
                    if let Err(error) = sent {
                        let problem = error.localize();
                        if let Some(talk) = pane.voice.as_deref_mut() {
                            talk.conversation.send_failed(problem);
                        }
                    }
                }
                Action::Cancel => {
                    pane.error = pane
                        .send(Command::Cancel)
                        .err()
                        .map(|error| error.localize());
                }
                Action::BeginReply => talk.reply.begin(),
                Action::FeedReply(answer) => talk.reply.feed(&answer),
                Action::FinishReply(answer) => talk.reply.finish(&answer),
                Action::StopReply => talk.reply.stop(),
            }
        }
    }

    /// Writes down `audio` on the background executor.
    fn transcribe_chat_voice(
        &mut self,
        pane_id: &str,
        ask: u64,
        audio: Wav,
        ready: Arc<Ready>,
        cx: &mut Context<Self>,
    ) {
        let pane_id = pane_id.to_owned();
        cx.spawn(async move |this, cx| {
            let words = cx
                .background_executor()
                .spawn(async move {
                    transcribe::transcribe(&ready.account, &audio, ready.language.as_deref())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.chat_voice_step(&pane_id, |talk| talk.transcribed(ask, words), cx);
            });
        })
        .detach();
    }

    /// Runs every tick: ends voice mode over a chat no longer on screen,
    /// passes on what the microphone heard, follows the answer in the
    /// transcript, and listens again once it has been read. Whether the
    /// view changed.
    pub(super) fn poll_chat_voice(
        &mut self,
        shown: impl Fn(&str) -> bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pane_id) = self
            .chats
            .panes()
            .find(|pane| pane.voice.as_ref().is_some_and(|talk| !talk.closing))
            .map(|pane| pane.target.pane_id.clone())
        else {
            return false;
        };
        if !shown(&pane_id) || !self.chats.shown(&pane_id) {
            return self.close_chat_voice(&pane_id, window, cx);
        }
        let Some(pane) = self.chats.pane_mut(&pane_id) else {
            return false;
        };
        let changes = pane.session.changes();
        let Some(talk) = pane.voice.as_deref_mut() else {
            return false;
        };
        let mut actions = Vec::new();
        for heard in talk.drain() {
            actions.extend(talk.conversation.hear(heard));
        }
        if talk.seen != changes {
            talk.seen = changes;
            actions.extend(talk.conversation.update(pane.session.transcript()));
        }
        let recheck =
            matches!(talk.setup, Setup::Unavailable(_)) && talk.checked.elapsed() > RECHECK;
        self.run_chat_voice(&pane_id, actions, cx);
        if recheck {
            self.load_chat_voice_account(&pane_id, cx);
        }
        let Some(talk) = self
            .chats
            .pane_mut(&pane_id)
            .and_then(|pane| pane.voice.as_deref_mut())
        else {
            return true;
        };
        // Read after the answer's own steps ran, so a reply just begun is
        // never taken for the one read before it.
        let actions = talk
            .conversation
            .reply(talk.reply.speaking(), talk.reply.done());
        self.run_chat_voice(&pane_id, actions, cx);
        let Some(talk) = self
            .chats
            .pane_mut(&pane_id)
            .and_then(|pane| pane.voice.as_deref_mut())
        else {
            return true;
        };
        let look = talk.look();
        let changed = look != talk.drawn;
        talk.drawn = look;
        changed
    }

    /// Opens Settings at Voice, where a transcription provider is chosen.
    fn open_voice_settings(&mut self, cx: &mut Context<Self>) {
        crate::settings_window::open_voice(cx.entity().downgrade(), cx);
    }

    /// As if looking for the transcription provider found none, for tests,
    /// which never read this user's accounts.
    #[cfg(test)]
    pub(in crate::chat) fn find_no_chat_voice_provider(
        &mut self,
        pane_id: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(opened) = self
            .chats
            .pane(pane_id)
            .and_then(|pane| pane.voice.as_ref())
            .map(|talk| talk.opened)
        else {
            return;
        };
        self.chat_voice_account(pane_id, opened, Ok(None), cx);
    }
}
