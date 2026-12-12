//! Working-tree status and Git write operations for local checkouts.
//!
//! One worker thread owns every child process, so the UI thread only queues a
//! request and reads the result on a later tick. The focused checkout gets line
//! counts plus a porcelain dirty bit. Every other listed workspace gets a
//! cheaper dirty probe, round-robin and rate limited, so the sidebar can mark
//! uncommitted work without a process per row per frame. When the sidebar shows
//! local change counts, the probe counts lines instead, on the same schedule.
//! Commit, push, and pull request creation are explicit user actions and are
//! never retried or replayed automatically.
mod ahead;
pub mod auto_pull;
mod cache;
pub mod claim;
mod create_pr;
mod error;
mod identity;
pub mod restack;
pub mod upstream;

pub use ahead::Ahead;
pub use auto_pull::{AutoPull, Checkout as AutoPullCheckout, Pulled};
pub use error::Error;
pub use identity::{Identity, identity};
use sheprd_github::{
    Tokens,
    pull_request::{Input, clean, local_checkout, run, run_bytes},
};
use std::{
    collections::VecDeque,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// Status refreshes touch the disk, so they are slow-polled and only for the
/// checkout the chrome is actually showing.
const REFRESH: Duration = Duration::from_secs(5);
const ERROR_BACKOFF: Duration = Duration::from_secs(60);
/// Rows the user is not working in change rarely and cost a process each, so
/// they refresh slowly and a failure waits longer still.
const PROBE_REFRESH: Duration = Duration::from_secs(30);
const PROBE_BACKOFF: Duration = Duration::from_secs(300);
/// One scan per second at most, and a bounded cache: a daemon listing hundreds
/// of workspaces cannot turn into hundreds of queued probes.
const SCAN_INTERVAL: Duration = Duration::from_secs(1);
const CACHE_LIMIT: usize = 128;
const STATUS_TIMEOUT: Duration = Duration::from_secs(15);
/// Signing a commit or authenticating a push can wait on a hardware key.
const OPERATION_TIMEOUT: Duration = Duration::from_secs(180);
/// How long a desktop write waits for a phone's change to the same
/// checkout to finish before it reports the checkout busy.
const CLAIM_WAIT: Duration = Duration::from_secs(30);
const API_TIMEOUT: Duration = Duration::from_secs(30);
const MESSAGE_LIMIT: usize = 4096;
const TITLE_LIMIT: usize = 256;

const REPOSITORY_QUERY: &str = r#"query($owner: String!, $repo: String!) {
  repository(owner: $owner, name: $repo) { id defaultBranchRef { name } }
}"#;
const CREATE_MUTATION: &str = r#"mutation($repository: ID!, $base: String!, $head: String!, $title: String!, $body: String!) {
  createPullRequest(input: {repositoryId: $repository, baseRefName: $base, headRefName: $head, title: $title, body: $body}) {
    pullRequest { number url }
  }
}"#;

/// Tracked line changes against HEAD plus the untracked entries `git add -A`
/// would also stage, so the chrome never understates what a commit includes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub additions: u64,
    pub deletions: u64,
    pub untracked: u64,
}

impl Status {
    pub fn dirty(&self) -> bool {
        self.additions > 0 || self.deletions > 0 || self.untracked > 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Commit(String),
    Push,
    CreatePullRequest,
    /// Replay the branch's own commits, after `below` (a merged layer's head
    /// commit), onto `base` as its remote has it now. Never pushes.
    Restack {
        below: String,
        base: String,
    },
}

impl Action {
    pub fn running_label(&self) -> &'static str {
        match self {
            Self::Commit(_) => "Committing...",
            Self::Push => "Pushing...",
            Self::CreatePullRequest => "Creating pull request...",
            Self::Restack { .. } => "Restacking...",
        }
    }
}

/// What an action achieved, in the user's terms. `url` is offered as a link
/// rather than opened by the worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub message: String,
    pub url: Option<String>,
    /// What a restack did, for the chrome to say in the user's language.
    pub restacked: Option<restack::Restacked>,
}

enum Job {
    Status,
    /// Is there anything to commit? Cheaper than counting lines, and all a
    /// sidebar row needs to show its dot.
    Dirty,
    /// A listed checkout's line counts, for a sidebar that shows them.
    Counts,
    /// A checkout's commits beyond its default branch.
    Ahead,
    Run(Action, Option<Tokens>),
}

/// Line counts for the focused checkout, and whether porcelain has anything to
/// commit. The bit stays off [`Status`]: a binary, mode-only, empty, or
/// pure-rename change is dirty without a countable line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Focused {
    lines: Status,
    dirty: bool,
}

enum Completion {
    Status(crate::Result<Focused>),
    Dirty(crate::Result<bool>),
    Counts(crate::Result<Counted>),
    Ahead(crate::Result<Option<Ahead>>),
    Action(crate::Result<Outcome>),
}

/// A listed checkout's line counts against HEAD, and whether it has anything
/// to commit at all. The two are kept apart because a binary, mode-only, or
/// submodule change is dirty without changing a countable line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counted {
    pub lines: Status,
    pub dirty: bool,
}

/// What a listed checkout's probe found: only whether it is dirty, or that
/// and its line counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Dirty(bool),
    Counted(Counted),
}

impl Answer {
    fn dirty(self) -> bool {
        match self {
            Self::Dirty(dirty) | Self::Counted(Counted { dirty, .. }) => dirty,
        }
    }
}

/// One listed checkout's probe. A failure is remembered as "unknown" rather
/// than "clean", so a broken repository shows no dot instead of a wrong one.
struct Probe {
    input: Input,
    answer: Option<Answer>,
    due: Instant,
    used: Instant,
}

struct Worker {
    requests: mpsc::SyncSender<(u64, Input, Job)>,
    results: mpsc::Receiver<(Input, Completion)>,
}

/// Client-local Git state for the focused checkout. Dropping it retires every
/// in-flight request; no result of an old checkout can reach a new one.
#[derive(Default)]
pub struct Git {
    worker: Option<Worker>,
    generation: Arc<AtomicU64>,
    busy: bool,
    waiting: Option<(Input, Job)>,
    input: Option<Input>,
    status: Option<Status>,
    uncommitted: Option<bool>,
    due: Option<Instant>,
    running: Option<Action>,
    error: Option<Arc<crate::Error>>,
    outcome: Option<Outcome>,
    probes: Vec<Probe>,
    /// Listed checkouts are counted rather than only probed for dirt.
    counted: bool,
    queue: VecDeque<Input>,
    next_scan: Option<Instant>,
    ahead: ahead::Cache,
    /// Commits ahead are worth reading: only a pull request lookup uses them.
    read_ahead: bool,
}

impl Drop for Git {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }
}

impl Git {
    /// Chrome fixture: a tracked checkout and its status, with no worker and
    /// therefore no scheduled Git work.
    #[cfg(any(test, feature = "test-support"))]
    pub fn fixture(input: Input, status: Status) -> Self {
        let mut git = Self::default();
        git.input = Some(input);
        git.status = Some(status);
        git.uncommitted = Some(status.dirty());
        git
    }

    /// Chrome fixture: the focused checkout's porcelain bit on its own, for a
    /// change numstat counts no line of (binary, mode-only, pure rename).
    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_uncommitted(&mut self, uncommitted: bool) {
        self.uncommitted = Some(uncommitted);
    }

    /// Chrome fixture: a probe answer for a listed checkout, with no worker
    /// and therefore no scheduled Git work.
    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_probe(&mut self, input: Input, dirty: bool, now: Instant) {
        self.record_probe(input, Some(Answer::Dirty(dirty)), now);
    }

    /// Chrome fixture: a checkout's commits beyond its default branch.
    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_ahead(&mut self, input: Input, ahead: Ahead, now: Instant) {
        self.ahead.record(input, Some(ahead), now + PROBE_REFRESH);
    }

    /// Chrome fixture: a counted answer for a listed checkout.
    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_counts(&mut self, input: Input, counted: Counted, now: Instant) {
        self.record_probe(input, Some(Answer::Counted(counted)), now);
    }

    pub fn tracked(&self) -> Option<&Input> {
        self.input.as_ref()
    }

    pub fn status(&self) -> Option<Status> {
        self.status
    }

    /// Whether the focused checkout has anything to commit. `None` before the
    /// first successful refresh, so the chrome does not call that tree clean.
    pub fn uncommitted(&self) -> Option<bool> {
        self.uncommitted
    }

    pub fn running(&self) -> Option<&Action> {
        self.running.as_ref()
    }

    pub fn error(&self) -> Option<&crate::Error> {
        self.error.as_deref()
    }

    pub fn outcome(&self) -> Option<&Outcome> {
        self.outcome.as_ref()
    }

    /// Follow the focused checkout and schedule the next read-only refresh.
    /// `refresh` is false while the window is inactive: the last known status
    /// stays on screen instead of polling Git behind the user's back.
    pub fn track(&mut self, input: Option<Input>, refresh: bool, now: Instant) -> bool {
        let mut changed = false;
        if self.input != input {
            self.keep_focused_status(now);
            // A running action keeps running: its result still belongs to the
            // checkout it was started for and is reported against that input.
            self.input = input;
            self.status = None;
            self.uncommitted = None;
            self.error = None;
            self.outcome = None;
            self.due = Some(now);
            changed = true;
        }
        let Some(input) = self.input.clone() else {
            return changed;
        };
        if refresh && self.waiting.is_none() && !self.busy && self.due.is_some_and(|due| now >= due)
        {
            self.due = None;
            self.waiting = Some((input, Job::Status));
        }
        changed
    }

    /// Does this checkout have anything to commit? `None` while unknown, so a
    /// row shows nothing rather than claiming a clean tree. Pure cache read:
    /// rendering never schedules Git work.
    pub fn dirty(&self, repo_key: &str, branch: &str) -> Option<bool> {
        if self.input.as_ref().is_some_and(|input| {
            input.repo_key.as_deref() == Some(repo_key) && input.branch == branch
        }) && let Some(uncommitted) = self.uncommitted
        {
            return Some(uncommitted);
        }
        self.probes
            .iter()
            .find(|probe| {
                probe.input.repo_key.as_deref() == Some(repo_key) && probe.input.branch == branch
            })
            .and_then(|probe| probe.answer)
            .map(Answer::dirty)
    }

    /// This checkout's line counts against HEAD, if the focused refresh or a
    /// counted probe has them. Pure cache read, like [`Self::dirty`].
    pub fn counts(&self, repo_key: &str, branch: &str) -> Option<Status> {
        if self.input.as_ref().is_some_and(|input| {
            input.repo_key.as_deref() == Some(repo_key) && input.branch == branch
        }) && let Some(status) = self.status
        {
            return Some(status);
        }
        self.probes
            .iter()
            .find(|probe| {
                probe.input.repo_key.as_deref() == Some(repo_key) && probe.input.branch == branch
            })
            .and_then(|probe| match probe.answer {
                Some(Answer::Counted(counted)) => Some(counted.lines),
                _ => None,
            })
    }

    /// Count listed checkouts' lines, or only probe whether they are dirty.
    /// Turning counting on re-probes, on the usual schedule, every checkout
    /// whose answer has no counts yet.
    pub fn set_counted(&mut self, counted: bool) {
        self.counted = counted;
    }

    /// Read commits ahead of the default branch, for an app that can look up
    /// the pull requests they would be compared with.
    pub fn set_read_ahead(&mut self, read: bool) {
        self.read_ahead = read;
    }

    /// Follow the listed checkouts: drop probes for workspaces that are gone
    /// and queue the ones whose answer is missing or stale.
    pub fn track_listed(
        &mut self,
        inputs: impl IntoIterator<Item = Input>,
        refresh: bool,
        now: Instant,
    ) {
        let mut listed = Vec::new();
        for input in inputs.into_iter().take(CACHE_LIMIT) {
            if !listed.contains(&input) {
                listed.push(input);
            }
        }
        self.probes.retain(|probe| listed.contains(&probe.input));
        self.queue.retain(|input| listed.contains(input));
        let scan = refresh && self.next_scan.is_none_or(|next| now >= next);
        // Unlike the status above, the focused checkout has no refresh of its
        // own here, and may not be listed at all.
        let mut tracked = listed.clone();
        if let Some(input) = self.input.as_ref().filter(|input| !listed.contains(input)) {
            tracked.push(input.clone());
        }
        self.ahead.schedule(&tracked, scan && self.read_ahead, now);
        if !scan {
            return;
        }
        self.next_scan = Some(now + SCAN_INTERVAL);
        for input in listed {
            // The focused checkout is counted by its own status refresh.
            if self.input.as_ref() == Some(&input) || self.queue.contains(&input) {
                continue;
            }
            // A dirty-only answer is stale once counts are wanted; a failure
            // still waits out its backoff.
            if self
                .probes
                .iter()
                .find(|probe| probe.input == input)
                .is_none_or(|probe| {
                    now >= probe.due
                        || self.counted && matches!(probe.answer, Some(Answer::Dirty(_)))
                })
            {
                self.queue.push_back(input);
            }
        }
    }

    /// Whether the checkout's answer changed, or is its first.
    fn record_probe(&mut self, input: Input, answer: Option<Answer>, now: Instant) -> bool {
        let due = now
            + if answer.is_some() {
                PROBE_REFRESH
            } else {
                PROBE_BACKOFF
            };
        if let Some(probe) = self.probes.iter_mut().find(|probe| probe.input == input) {
            let changed = probe.answer != answer;
            probe.answer = answer;
            probe.due = due;
            probe.used = now;
            return changed;
        }
        if self.probes.len() == CACHE_LIMIT
            && let Some((index, _)) = self
                .probes
                .iter()
                .enumerate()
                .min_by_key(|(_, probe)| probe.used)
        {
            self.probes.remove(index);
        }
        self.probes.push(Probe {
            input,
            answer,
            due,
            used: now,
        });
        true
    }

    /// Commits this listed checkout holds beyond its default branch, if a
    /// probe found any. Pure cache read, like [`Self::dirty`].
    pub fn ahead(&self, repo_key: &str, branch: &str) -> Option<&Ahead> {
        self.ahead.listed(repo_key, branch)
    }

    /// [`Self::ahead`] for the focused checkout, which daemon metadata may
    /// not name: it is then known only by its directory.
    pub fn focused_ahead(&self) -> Option<&Ahead> {
        self.ahead.get(self.input.as_ref()?)
    }

    /// Expire cached status and ahead counts after an external update (such as
    /// background auto-pull) moved branches in a repository.
    pub fn expire_all(&mut self, now: Instant) {
        if self.input.is_some() {
            self.due = Some(now);
        }
        for probe in &mut self.probes {
            probe.due = now;
        }
        if let Some(input) = self.input.clone() {
            self.ahead.expire(&input, now);
        }
        for probe in &self.probes {
            self.ahead.expire(&probe.input, now);
        }
    }

    /// Queue an explicit user action against the tracked checkout.
    pub fn start(&mut self, action: Action, token: Option<Tokens>) -> crate::Result<()> {
        if self.running.is_some() {
            return Err(Error::Busy.into());
        }
        let input = self.input.clone().ok_or(Error::NoCheckout)?;
        if let Action::Commit(message) = &action
            && (message.trim().is_empty() || message.len() > MESSAGE_LIMIT)
        {
            return Err(Error::CommitMessage.into());
        }
        if matches!(action, Action::CreatePullRequest) && token.is_none() {
            return Err(sheprd_github::Error::Authentication.into());
        }
        self.error = None;
        self.outcome = None;
        self.running = Some(action.clone());
        self.waiting = Some((input, Job::Run(action, token)));
        Ok(())
    }

    pub fn poll(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if let Some(worker) = &self.worker {
            match worker.results.try_recv() {
                Ok((input, completion)) => {
                    self.busy = false;
                    // Only a result that differs from what is shown counts:
                    // every change redraws the whole window, and probes of
                    // unchanged checkouts finish several times a second.
                    changed = match completion {
                        // A status of a checkout the chrome no longer shows is
                        // dropped rather than painted over the current one.
                        Completion::Status(_) if self.input.as_ref() != Some(&input) => false,
                        Completion::Status(Ok(focused)) => {
                            let changed = self.status != Some(focused.lines)
                                || self.uncommitted != Some(focused.dirty)
                                || self.error.is_some();
                            self.status = Some(focused.lines);
                            self.uncommitted = Some(focused.dirty);
                            self.error = None;
                            self.due = Some(now + REFRESH);
                            changed
                        }
                        Completion::Status(Err(error)) => {
                            // The same failure again shows nothing new.
                            let changed = self.status.is_some()
                                || self.uncommitted.is_some()
                                || self.running.is_none() && self.error.is_none();
                            self.status = None;
                            self.uncommitted = None;
                            if self.running.is_none() {
                                self.error = Some(Arc::new(error));
                            }
                            self.due = Some(now + ERROR_BACKOFF);
                            changed
                        }
                        Completion::Dirty(result) => {
                            self.record_probe(input, result.ok().map(Answer::Dirty), now)
                        }
                        Completion::Counts(result) => {
                            self.record_probe(input, result.ok().map(Answer::Counted), now)
                        }
                        Completion::Ahead(result) => {
                            let wait = match &result {
                                Err(_) => PROBE_BACKOFF,
                                // A commit made in a terminal should show as
                                // soon as the status beside it does.
                                Ok(_) if self.input.as_ref() == Some(&input) => REFRESH,
                                Ok(_) => PROBE_REFRESH,
                            };
                            self.ahead.record(input, result.ok().flatten(), now + wait)
                        }
                        Completion::Action(result) => {
                            self.running = None;
                            match result {
                                Ok(outcome) => self.outcome = Some(outcome),
                                Err(error) => self.error = Some(Arc::new(error)),
                            }
                            // A commit or push changed the tree it reported on.
                            if self.input.as_ref() == Some(&input) {
                                self.due = Some(now);
                            }
                            self.ahead.expire(&input, now);
                            true
                        }
                    };
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.busy = false;
                    self.waiting = None;
                    self.worker = None;
                    self.running = None;
                    self.error = Some(Arc::new(Error::Worker.into()));
                    self.due = Some(now + ERROR_BACKOFF);
                    return true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if !self.busy
            && self.waiting.is_none()
            && let Some(input) = self.queue.pop_front()
        {
            let job = if self.counted {
                Job::Counts
            } else {
                Job::Dirty
            };
            self.waiting = Some((input, job));
        }
        if !self.busy
            && self.waiting.is_none()
            && let Some(input) = self.ahead.next()
        {
            self.waiting = Some((input, Job::Ahead));
        }
        if !self.busy
            && let Some((input, job)) = self.waiting.take()
        {
            if self.worker.is_none() {
                let (requests, incoming) = mpsc::sync_channel::<(u64, Input, Job)>(1);
                let (outgoing, results) = mpsc::sync_channel(1);
                let current = self.generation.clone();
                match thread::Builder::new()
                    .name("herdr-git".into())
                    .spawn(move || {
                        for (generation, input, job) in incoming {
                            let cancelled = || current.load(Ordering::Relaxed) != generation;
                            let completion = execute(&input, job, &cancelled);
                            if outgoing.send((input, completion)).is_err() {
                                break;
                            }
                        }
                    }) {
                    Ok(_) => self.worker = Some(Worker { requests, results }),
                    Err(source) => {
                        self.running = None;
                        self.error = Some(Arc::new(
                            Error::Process {
                                operation: "start the Git worker",
                                source,
                            }
                            .into(),
                        ));
                        self.due = Some(now + ERROR_BACKOFF);
                        return true;
                    }
                }
            }
            if let Some(worker) = &self.worker {
                let generation = self.generation.load(Ordering::Relaxed);
                match worker.requests.try_send((generation, input, job)) {
                    Ok(()) => self.busy = true,
                    Err(mpsc::TrySendError::Full((_, input, job))) => {
                        self.waiting = Some((input, job))
                    }
                    Err(mpsc::TrySendError::Disconnected(_)) => {
                        self.worker = None;
                        self.running = None;
                        self.error = Some(Arc::new(Error::Worker.into()));
                        self.due = Some(now + ERROR_BACKOFF);
                        changed = true;
                    }
                }
            }
        }
        changed
    }
}

fn execute(input: &Input, job: Job, cancelled: &impl Fn() -> bool) -> Completion {
    match job {
        Job::Status => {
            Completion::Status(status(input, Instant::now() + STATUS_TIMEOUT, cancelled))
        }
        Job::Dirty => Completion::Dirty(dirty(input, Instant::now() + STATUS_TIMEOUT, cancelled)),
        Job::Counts => {
            Completion::Counts(counted(input, Instant::now() + STATUS_TIMEOUT, cancelled))
        }
        Job::Ahead => Completion::Ahead(ahead::read(input, STATUS_TIMEOUT, cancelled)),
        // Writes are never cancelled: killing `git commit` or `git push`
        // halfway through can leave an index lock or a half-written ref behind,
        // so only their own deadline ends them.
        Job::Run(action, token) => Completion::Action(perform_claimed(input, action, token)),
    }
}

/// The desktop's own write, after any change the host's remote control is
/// making in the same checkout for a phone (`claim`), never during it.
fn perform_claimed(input: &Input, action: Action, token: Option<Tokens>) -> crate::Result<Outcome> {
    let checkout = local_checkout(input, Instant::now() + STATUS_TIMEOUT, &|| false)?;
    let _claim = claim::wait(&checkout, Instant::now() + CLAIM_WAIT)?;
    perform(input, action, token, &|| false)
}

fn status(
    input: &Input,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<Focused> {
    let checkout = local_checkout(input, deadline, cancelled)?;
    let lines = checkout_status(&checkout, deadline, cancelled)?;
    let dirty = checkout_dirty(&checkout, deadline, cancelled)?;
    Ok(Focused { lines, dirty })
}

/// Porcelain output is machine readable and collapses untracked directories,
/// so an unignored build directory stays one entry rather than thousands.
fn dirty(input: &Input, deadline: Instant, cancelled: &impl Fn() -> bool) -> crate::Result<bool> {
    let checkout = local_checkout(input, deadline, cancelled)?;
    checkout_dirty(&checkout, deadline, cancelled)
}

/// The dirty probe plus the line counts. Porcelain keeps the mark on changes
/// numstat cannot count, as the focused refresh does. A repository without a
/// commit has no HEAD to count against; it keeps its mark and shows no counts
/// rather than losing both.
fn counted(
    input: &Input,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<Counted> {
    let checkout = local_checkout(input, deadline, cancelled)?;
    let dirty = checkout_dirty(&checkout, deadline, cancelled)?;
    let lines = match git(
        &checkout,
        &["diff", "--numstat", "HEAD"],
        "read working tree changes",
        deadline,
        cancelled,
    ) {
        Ok(numstat) => parse_numstat(&numstat),
        Err(crate::Error::Git(Error::Failed { .. })) => Status::default(),
        Err(error) => return Err(error),
    };
    Ok(Counted { lines, dirty })
}

fn checkout_dirty(
    checkout: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<bool> {
    // `-z` names paths as raw bytes. The text reader rejects a non-UTF-8
    // name, which would hide a real change and refuse the commit.
    let status = git_bytes(
        checkout,
        &["status", "--porcelain", "--untracked-files=normal", "-z"],
        "read working tree state",
        deadline,
        cancelled,
        2 * 1024 * 1024,
    )?;
    Ok(!status.is_empty())
}

fn checkout_status(
    checkout: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<Status> {
    let numstat = git(
        checkout,
        &["diff", "--numstat", "HEAD"],
        "read working tree changes",
        deadline,
        cancelled,
    )?;
    // Untracked directories collapse to one entry, so an unignored build
    // directory cannot push the listing past the worker's output limit.
    let untracked = git(
        checkout,
        &[
            "ls-files",
            "--others",
            "--exclude-standard",
            "--directory",
            "--no-empty-directory",
            "-z",
        ],
        "list untracked files",
        deadline,
        cancelled,
    )?;
    let mut status = parse_numstat(&numstat);
    status.untracked = untracked
        .split('\0')
        .filter(|entry| !entry.is_empty())
        .count() as u64;
    Ok(status)
}

/// `--numstat` is machine readable in any locale; binary files report `-` and
/// contribute no line counts.
pub fn parse_numstat(text: &str) -> Status {
    let mut status = Status::default();
    for line in text.lines() {
        let mut fields = line.split('\t');
        let additions = fields.next().and_then(|field| field.parse::<u64>().ok());
        let deletions = fields.next().and_then(|field| field.parse::<u64>().ok());
        status.additions = status.additions.saturating_add(additions.unwrap_or(0));
        status.deletions = status.deletions.saturating_add(deletions.unwrap_or(0));
    }
    status
}

/// Runs `action` against `input`'s checkout now, on the caller's thread,
/// with the same checks and deadline the worker uses: for a caller that is
/// itself off the UI thread, such as the host's remote control daemon
/// answering a phone. Blocking.
pub fn perform_now(input: &Input, action: Action, token: Option<Tokens>) -> crate::Result<Outcome> {
    if let Action::Commit(message) = &action
        && (message.trim().is_empty() || message.len() > MESSAGE_LIMIT)
    {
        return Err(Error::CommitMessage.into());
    }
    if matches!(action, Action::CreatePullRequest) && token.is_none() {
        return Err(sheprd_github::Error::Authentication.into());
    }
    perform(input, action, token, &|| false)
}

fn perform(
    input: &Input,
    action: Action,
    token: Option<Tokens>,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<Outcome> {
    let deadline = Instant::now() + OPERATION_TIMEOUT;
    let checkout = local_checkout(input, deadline, cancelled)?;
    match action {
        Action::Commit(message) => commit(&checkout, &message, deadline, cancelled),
        Action::Push => push(&checkout, &input.branch, deadline, cancelled),
        Action::CreatePullRequest => {
            let token = token.ok_or(sheprd_github::Error::Authentication)?;
            create_pr::create_pull_request(&checkout, &input.branch, &token, deadline, cancelled)
        }
        Action::Restack { below, base } => {
            restack::restack(&checkout, &input.branch, &below, &base, deadline, cancelled)
        }
    }
}

fn commit(
    checkout: &str,
    message: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<Outcome> {
    if !checkout_dirty(checkout, deadline, cancelled)? {
        return Err(Error::NothingToCommit.into());
    }
    git(
        checkout,
        &["add", "-A"],
        "stage changes",
        deadline,
        cancelled,
    )?;
    git(
        checkout,
        &["commit", "-m", message],
        "commit",
        deadline,
        cancelled,
    )?;
    let head = git(
        checkout,
        &["log", "-1", "--pretty=format:%h %s"],
        "read the new commit",
        deadline,
        cancelled,
    )?;
    Ok(Outcome {
        message: format!("Committed {}", clean(&head)),
        url: None,
        restacked: None,
    })
}

fn push(
    checkout: &str,
    branch: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<Outcome> {
    git(
        checkout,
        &["push", "--set-upstream", "origin", branch],
        "push",
        deadline,
        cancelled,
    )?;
    Ok(Outcome {
        message: format!("Pushed {branch} to origin"),
        url: None,
        restacked: None,
    })
}

/// Every Git child runs through the shared process policy: no shell, no
/// terminal prompts, bounded output, and a deadline the caller owns.
pub fn git(
    checkout: &str,
    args: &[&str],
    operation: &'static str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<String> {
    let (ok, output) = run(&mut command(checkout, args), deadline, cancelled)?;
    if ok {
        Ok(output.trim_end_matches(['\r', '\n']).to_owned())
    } else {
        Err(Error::Failed {
            operation,
            details: clean(output.trim()),
        }
        .into())
    }
}

/// [`git`] for output that may be large or not text: up to `limit` bytes,
/// as Git wrote them.
pub fn git_bytes(
    checkout: &str,
    args: &[&str],
    operation: &'static str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
    limit: usize,
) -> crate::Result<Vec<u8>> {
    let (ok, output) = run_bytes(&mut command(checkout, args), deadline, cancelled, limit)?;
    if ok {
        Ok(output)
    } else {
        Err(Error::Failed {
            operation,
            details: clean(String::from_utf8_lossy(&output).trim()),
        }
        .into())
    }
}

/// Git in `checkout`, read-only and without the file monitor.
fn command(checkout: &str, args: &[&str]) -> Command {
    let mut command = sheprd_client::new_command("git");
    command
        .args([
            "-c",
            "core.fsmonitor=false",
            "--no-optional-locks",
            "-C",
            checkout,
        ])
        .args(args);
    command
}

/// Fresh close-time probe, including metadata-only and submodule changes that
/// line counts cannot represent. Remote-tracking refs are the local evidence of
/// a push; this read-only check never contacts a remote.
pub fn close_status(
    input: &Input,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<(bool, bool)> {
    let checkout = local_checkout(input, deadline, cancelled)?;
    let dirty = !git(
        &checkout,
        &[
            "status",
            "--porcelain=v1",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ],
        "check uncommitted files",
        deadline,
        cancelled,
    )?
    .is_empty();
    // A branch with no commit yet has nothing to publish, and its dirty
    // result must survive: only a missing HEAD is tolerated here.
    let unpushed = match git(
        &checkout,
        &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
        "check for a first commit",
        deadline,
        cancelled,
    ) {
        Ok(_) => !git(
            &checkout,
            &["rev-list", "--max-count=1", "HEAD", "--not", "--remotes"],
            "check unpushed commits",
            deadline,
            cancelled,
        )?
        .is_empty(),
        Err(crate::Error::Git(Error::Failed { .. })) => false,
        Err(error) => return Err(error),
    };
    Ok((dirty, unpushed))
}

#[cfg(test)]
mod tests;
