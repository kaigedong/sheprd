//! Herdr 2 agents asking for the user. herdr-core sends no notifications,
//! only each program's status, so whoever lists the core hears the changes
//! itself: an agent that becomes blocked needs the user, one whose turn ends
//! finished. A change is news once, waits out a delay, and is dropped when
//! the status moved on meanwhile or when it is old news. The app plays and
//! posts it from whichever window heard it first; the daemon posts it while
//! no window runs.

use sheprd_backend::{AgentStatus, TerminalId};
use sheprd_client::herdr::AgentKind;
use sheprd_client::protocol::{SemanticNotificationKind, SemanticNotificationSound};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    hash::Hash,
    time::{Duration, Instant},
};

/// A change worth telling the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// The agent waits on the user: a permission, a question, an error.
    NeedsYou,
    /// The agent's turn ended.
    Finished,
}

impl News {
    /// What a change from `before` to `now` tells the user. A terminal heard
    /// of for the first time tells nothing, so opening the app is quiet.
    pub fn of(before: Option<AgentStatus>, now: AgentStatus) -> Option<Self> {
        match (before?, now) {
            (AgentStatus::Blocked, AgentStatus::Blocked) => None,
            (_, AgentStatus::Blocked) => Some(Self::NeedsYou),
            (AgentStatus::Working, AgentStatus::Done | AgentStatus::Idle) => Some(Self::Finished),
            _ => None,
        }
    }

    /// Whether `status` still says so once the delay is over.
    pub fn holds(self, status: AgentStatus) -> bool {
        match self {
            Self::NeedsYou => status == AgentStatus::Blocked,
            Self::Finished => matches!(status, AgentStatus::Done | AgentStatus::Idle),
        }
    }

    /// The notice it is, for the system notification it posts.
    pub fn kind(self) -> SemanticNotificationKind {
        match self {
            Self::NeedsYou => SemanticNotificationKind::NeedsAttention,
            Self::Finished => SemanticNotificationKind::Finished,
        }
    }

    pub fn sound(self) -> SemanticNotificationSound {
        match self {
            Self::NeedsYou => SemanticNotificationSound::Request,
            Self::Finished => SemanticNotificationSound::Done,
        }
    }
}

/// The most changes waiting out the delay; older ones give way.
const MAX_DUE: usize = 32;
/// How long past its delay a change may still play: one no listener could
/// play in time, as it lost the core, is old news.
const STALE: Duration = Duration::from_secs(5);

/// A change waiting out its delay: when it was heard, whose, and what.
type Waiting = (Instant, TerminalId, News);

/// What each herdr-core agent last reported, and the changes waiting out the
/// delay. `W` names who shows terminals to the user: the app's windows, or
/// nothing for the daemon.
#[derive(Debug)]
pub struct Heard<W> {
    agents: HashMap<TerminalId, Agent>,
    /// News waiting out the sound delay.
    due: VecDeque<Waiting>,
    /// The same news waiting out the notification delay, which the user
    /// may set apart from the sound's.
    posts: VecDeque<Waiting>,
    /// The terminals each window shows while it is the active one.
    front: HashMap<W, HashSet<TerminalId>>,
}

impl<W> Default for Heard<W> {
    fn default() -> Self {
        Self {
            agents: HashMap::new(),
            due: VecDeque::new(),
            posts: VecDeque::new(),
            front: HashMap::new(),
        }
    }
}

/// What a terminal's agent last reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Agent {
    /// When the list that said so was asked for. Windows read the core on
    /// their own, each its own terminals, so an older list can arrive after
    /// a newer one.
    read: Instant,
    status: AgentStatus,
    /// Which agent it is, kept with its news, so whoever plays it applies
    /// that agent's sound setting.
    kind: Option<AgentKind>,
}

/// A terminal one listing named: its status and agent.
pub type Listed<'a> = (&'a TerminalId, AgentStatus, Option<AgentKind>);

impl<W: Copy + Eq + Hash> Heard<W> {
    /// Takes the status of each `listed` terminal, from a list asked for at
    /// `read`, and returns what changed into news. Terminals the core no
    /// longer had then, by `known`, are forgotten. What a newer list already
    /// said of a terminal stands against an older one.
    pub fn hear<'a>(
        &mut self,
        read: Instant,
        listed: impl IntoIterator<Item = Listed<'a>>,
        known: impl Fn(&TerminalId) -> bool,
    ) -> Vec<(TerminalId, News)> {
        self.agents
            .retain(|terminal, agent| agent.read > read || known(terminal));
        listed
            .into_iter()
            .filter_map(|(terminal, status, kind)| {
                let before = self.agents.get(terminal);
                if before.is_some_and(|before| before.read > read) {
                    return None;
                }
                let news = News::of(before.map(|before| before.status), status);
                self.agents
                    .insert(terminal.clone(), Agent { read, status, kind });
                news.map(|news| (terminal.clone(), news))
            })
            .collect()
    }

    /// Queues `news` heard at `heard`, replacing what waited for the same
    /// terminal.
    pub fn push(&mut self, heard: Instant, terminal: TerminalId, news: News) {
        for queue in [&mut self.due, &mut self.posts] {
            queue.retain(|(_, waiting, _)| *waiting != terminal);
            if queue.len() == MAX_DUE {
                queue.pop_front();
            }
            queue.push_back((heard, terminal.clone(), news));
        }
    }

    /// Whether nothing waits to play or post.
    pub fn is_idle(&self) -> bool {
        self.due.is_empty() && self.posts.is_empty()
    }

    /// The terminals whose news waits to play or post.
    pub fn waiting(&self) -> impl Iterator<Item = &TerminalId> {
        self.due
            .iter()
            .chain(&self.posts)
            .map(|(_, terminal, _)| terminal)
    }

    /// Drops the news, sounds and posts alike, waiting for terminals
    /// `muted` names.
    pub fn forget_due(&mut self, muted: impl Fn(&TerminalId) -> bool) {
        self.due.retain(|(_, terminal, _)| !muted(terminal));
        self.posts.retain(|(_, terminal, _)| !muted(terminal));
    }

    /// Keep only sounds heard at the given times, leaving system notifications alone.
    pub fn retain_sounds(&mut self, audible: impl Fn(Instant) -> bool) {
        self.due.retain(|(heard, _, _)| audible(*heard));
    }

    /// Drops the system notifications waiting out their delay; their
    /// sounds still play.
    pub fn forget_posts(&mut self) {
        self.posts.clear();
    }

    /// Records the terminals `window` shows in front: none unless it is
    /// active. Windows no longer `open` are forgotten.
    pub fn show(&mut self, window: W, shown: HashSet<TerminalId>, open: impl Fn(W) -> bool) {
        self.front.retain(|id, _| open(*id));
        if shown.is_empty() {
            self.front.remove(&window);
        } else {
            self.front.insert(window, shown);
        }
    }

    /// Takes the news to play at `now`: past `delay`, still true of the
    /// latest status, and, for a finished turn, not in front of the user.
    /// What is still waiting stays; what went stale or untrue is dropped.
    pub fn take_due(
        &mut self,
        now: Instant,
        delay: Duration,
    ) -> Vec<(TerminalId, News, Option<AgentKind>)> {
        let mut due = std::mem::take(&mut self.due);
        let play = self.take(&mut due, now, delay);
        self.due = due;
        play
    }

    /// Takes the news to post as system notifications at `now`, as
    /// [`Self::take_due`] takes what to play, past the notification delay.
    pub fn take_posts(
        &mut self,
        now: Instant,
        delay: Duration,
    ) -> Vec<(TerminalId, News, Option<AgentKind>)> {
        let mut posts = std::mem::take(&mut self.posts);
        let post = self.take(&mut posts, now, delay);
        self.posts = posts;
        post
    }

    fn take(
        &self,
        queue: &mut VecDeque<Waiting>,
        now: Instant,
        delay: Duration,
    ) -> Vec<(TerminalId, News, Option<AgentKind>)> {
        let mut taken = Vec::new();
        for (heard, terminal, news) in std::mem::take(queue) {
            if now < heard + delay {
                queue.push_back((heard, terminal, news));
                continue;
            }
            let Some(agent) = self
                .agents
                .get(&terminal)
                .filter(|agent| news.holds(agent.status))
            else {
                continue;
            };
            let seen = news == News::Finished
                && self.front.values().any(|shown| shown.contains(&terminal));
            if !seen && now <= heard + delay + STALE {
                taken.push((terminal, news, agent.kind));
            }
        }
        taken
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
