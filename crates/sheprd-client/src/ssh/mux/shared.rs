//! The registry of this process's shared masters (see the parent module).
mod launch;
mod signin;
pub(super) use launch::channel_command;
use launch::{Process, StartError, elapsed_ms, launch_timed, socket_alive, user_master_alive};
#[cfg(test)]
use launch::{WATCHDOG, launch, master_args, socket_connect_alive};

use super::{
    BACKOFF, IDLE, Lane, MAX_BACKOFF, MAX_CHANNELS, MAX_RELAY_BACKOFF, MAX_STREAM_CHANNELS,
    READY_TIMEOUT, RELAY_BACKOFF,
    identity::{self, Key, RESOLVE_TIMEOUT, ResolveOutcome},
};
use crate::ssh::{HostKeys, SshFailure};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// How often a waiting command and a starting master look again once warm.
const POLL: Duration = Duration::from_millis(50);
/// Minimum interval between local Unix-socket connect probes against an
/// otherwise healthy master; avoids waking OpenSSH's mux loop on every command.
const SOCKET_VERIFY_INTERVAL: Duration = Duration::from_secs(5);

/// Outcome of asking the registry for a channel on a shared master.
#[derive(Debug)]
pub(crate) enum Open {
    /// Acquired a channel on a shared master owned by this process.
    Shared(Channel),
    /// The user's own `ControlMaster` is alive; a direct command rides it.
    UserMaster,
    /// Local OpenSSH cannot run a foreground master; caller connects directly.
    Direct,
    /// Master failed to connect or authenticate with a classified SSH error.
    Refused(SshFailure),
    /// Caller cancelled while waiting for the master or a free channel slot.
    Cancelled,
    /// Caller's deadline passed while waiting for the master or a free slot.
    Timeout,
}

/// Outcome of asking the registry for a port-forward lease on a shared master.
#[derive(Debug)]
pub(crate) enum OpenForward {
    Shared(ForwardLease),
    Direct,
    Refused(SshFailure),
    Cancelled,
    Timeout,
}

/// Whether a master is being started for an identity, riding a user master /
/// direct fallback, or backing off after a failed start.
#[derive(Debug, Default, Clone)]
enum Phase {
    #[default]
    Free,
    Starting,
    Direct {
        until: Instant,
    },
    Failed {
        until: Instant,
        failure: Option<SshFailure>,
    },
}

#[derive(Debug, Default)]
struct Host {
    phase: Phase,
    /// Failed starts in a row, which lengthen the backoff.
    failures: u32,
    /// The last start found a master of the user's own, which commands
    /// connecting directly ride without another login.
    user_master: bool,
    /// Bumped when the host's masters are retired, so a master that was
    /// starting at the time is not handed out once it is ready.
    generation: u64,
    /// Target spellings that resolved to this identity, so `retire(target)`
    /// and `bridge_connected(target)` find it without re-running `ssh -G`.
    targets: HashSet<String>,
    /// At most one non-retired master; retired ones only drain.
    masters: Vec<Master>,
    /// Its master is waiting for a turn to sign in (see [`signin`]).
    queued: bool,
}

#[derive(Debug)]
struct Master {
    id: u64,
    socket: PathBuf,
    channels: usize,
    /// Open `Lane::Stream` channels on this master, tracked separately so
    /// long-lived bridges and chats cannot consume the channels reserved for
    /// `Quick`/`Bulk` commands.
    stream_channels: usize,
    /// Dynamic port forwards (`-O forward -L`) active on this master. TCP
    /// forwards do not count against sshd's `MaxSessions` session limit, but
    /// keep the master alive across idle sweeps.
    forwards: usize,
    retired: bool,
    last_used: Instant,
    last_verified: Instant,
    process: Process,
}

impl Master {
    fn exited(&mut self) -> bool {
        !self
            .process
            .child
            .as_mut()
            .is_some_and(|child| matches!(child.try_wait(), Ok(None)))
    }

    /// Fast hot-path liveness check: always verifies the child process and
    /// socket path exist, and runs a local `connect()` probe periodically so
    /// stale sockets are evicted without waking OpenSSH on every command.
    fn is_alive(&mut self, now: Instant) -> bool {
        if self.exited() || std::fs::symlink_metadata(&self.socket).is_err() {
            return false;
        }
        if now.duration_since(self.last_verified) < SOCKET_VERIFY_INTERVAL {
            return true;
        }
        if socket_alive(&self.socket) {
            self.last_verified = now;
            true
        } else {
            false
        }
    }

    /// Immediate liveness check including a local socket `connect()` probe.
    fn is_alive_strict(&mut self) -> bool {
        !self.exited() && socket_alive(&self.socket)
    }
}

/// The shared masters of this process, keyed by canonical SSH identity.
#[derive(Debug)]
pub(crate) struct Registry {
    hosts: Mutex<HashMap<Key, Host>>,
    identities: identity::Cache,
    /// Each target and session a bridge has connected to; bounded by the
    /// saved devices.
    bridges: Mutex<HashSet<(String, String)>>,
    changed: Condvar,
    /// How long a master may sit with no channels before it is stopped.
    idle: Duration,
    /// Whether the thread that stops idle masters is running.
    janitor: AtomicBool,
    /// Turns for masters to sign in; see [`signin`].
    sign_ins: signin::Gate,
    next: AtomicU64,
    /// `ssh`, or a stand-in under test.
    program: OsString,
}

pub(super) fn registry() -> &'static Arc<Registry> {
    static REGISTRY: OnceLock<Arc<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Registry::new("ssh", IDLE))
}

/// One open channel on a master. Keep it until the command's child is
/// reaped: dropping it frees the master's slot.
#[derive(Debug)]
pub(crate) struct Channel {
    registry: Arc<Registry>,
    key: Key,
    id: u64,
    stream: bool,
    pub(super) socket: PathBuf,
}

impl Drop for Channel {
    fn drop(&mut self) {
        let mut hosts = self.registry.lock();
        let now = Instant::now();
        if let Some(master) = hosts
            .get_mut(&self.key)
            .and_then(|host| host.masters.iter_mut().find(|m| m.id == self.id))
        {
            master.channels = master.channels.saturating_sub(1);
            if self.stream {
                master.stream_channels = master.stream_channels.saturating_sub(1);
            }
            master.last_used = now;
        }
        sweep(&mut hosts, now, self.registry.idle);
        self.registry.changed.notify_all();
    }
}

/// One active dynamic port forward on a shared master. Keeps the master alive
/// until dropped without consuming one of its `MaxSessions` channel slots.
#[derive(Debug)]
pub(crate) struct ForwardLease {
    registry: Arc<Registry>,
    key: Key,
    id: u64,
    pub(crate) socket: PathBuf,
}

impl ForwardLease {
    /// Whether the master backing this forward is still running and listening.
    pub(crate) fn master_alive(&self) -> bool {
        let mut hosts = self.registry.lock();
        hosts
            .get_mut(&self.key)
            .and_then(|host| host.masters.iter_mut().find(|m| m.id == self.id))
            .is_some_and(Master::is_alive_strict)
    }
}

impl Drop for ForwardLease {
    fn drop(&mut self) {
        let mut hosts = self.registry.lock();
        let now = Instant::now();
        if let Some(master) = hosts
            .get_mut(&self.key)
            .and_then(|host| host.masters.iter_mut().find(|m| m.id == self.id))
        {
            master.forwards = master.forwards.saturating_sub(1);
            master.last_used = now;
        }
        sweep(&mut hosts, now, self.registry.idle);
        self.registry.changed.notify_all();
    }
}

impl Registry {
    pub(crate) fn new(program: impl Into<OsString>, idle: Duration) -> Arc<Self> {
        Self::with_sign_ins(program, idle, signin::SIGN_INS)
    }

    /// A registry letting `sign_ins` masters sign in at once.
    pub(crate) fn with_sign_ins(
        program: impl Into<OsString>,
        idle: Duration,
        sign_ins: usize,
    ) -> Arc<Self> {
        Arc::new(Self {
            hosts: Mutex::default(),
            identities: identity::Cache::default(),
            bridges: Mutex::default(),
            changed: Condvar::new(),
            idle,
            janitor: AtomicBool::new(false),
            sign_ins: signin::Gate::new(sign_ins),
            next: AtomicU64::new(1),
            program: program.into(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<Key, Host>> {
        self.hosts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn resolve_key(
        &self,
        target: &str,
        host_keys: HostKeys,
        deadline: Instant,
        cancelled: impl Fn() -> bool,
    ) -> ResolveOutcome {
        self.identities
            .get_or_resolve(&self.program, target, host_keys, deadline, cancelled)
    }

    /// A channel on `target`'s shared master under its saved [`HostKeys`].
    #[cfg(test)]
    pub(crate) fn open(
        self: &Arc<Self>,
        target: &str,
        lane: Lane,
        deadline: Instant,
        cancelled: impl Fn() -> bool,
    ) -> Open {
        self.open_with_keys(target, HostKeys::of(target), lane, deadline, cancelled)
    }

    /// A channel on the canonical master for `(target, host_keys)`, starting
    /// one if none is up and waiting for a free channel when the master is
    /// momentarily busy rather than opening an extra un-multiplexed login.
    pub(crate) fn open_with_keys(
        self: &Arc<Self>,
        target: &str,
        host_keys: HostKeys,
        lane: Lane,
        wait: impl Into<super::Wait>,
        cancelled: impl Fn() -> bool,
    ) -> Open {
        let wait = wait.into();
        let mut budget = signin::Budget::new(wait);
        let asked = Instant::now();
        let mut waited = false;
        if cancelled() {
            return Open::Cancelled;
        }
        let relay = crate::relay_host::is_relay_target(target);
        let key = match self.resolve_key(target, host_keys, wait.until, &cancelled) {
            ResolveOutcome::Key(key) => key,
            ResolveOutcome::Cancelled => return Open::Cancelled,
            ResolveOutcome::Timeout => return Open::Timeout,
        };
        let resolve_ms = elapsed_ms(asked);
        let stream = lane == Lane::Stream;
        let mut hosts = self.lock();
        loop {
            if cancelled() {
                tracing::debug!(
                    category = "ssh_mux",
                    ?lane,
                    reason = "cancelled",
                    wait_ms = elapsed_ms(asked),
                    resolve_ms,
                    waited,
                    "SSH shared channel wait ended"
                );
                return Open::Cancelled;
            }
            let now = Instant::now();
            sweep(&mut hosts, now, self.idle);
            let host = hosts.entry(key.clone()).or_default();
            host.targets.insert(target.to_owned());
            let until = budget.deadline(now, host.queued);
            let live = host.masters.iter().filter(|m| !m.retired).count();
            if let Some(master) = host.masters.iter_mut().find(|m| {
                !m.retired
                    && m.channels < MAX_CHANNELS
                    && (!stream || m.stream_channels < MAX_STREAM_CHANNELS)
            }) {
                master.channels += 1;
                if stream {
                    master.stream_channels += 1;
                }
                master.last_used = now;
                tracing::debug!(
                    category = "ssh_mux",
                    ?lane,
                    wait_ms = elapsed_ms(asked),
                    resolve_ms,
                    waited,
                    channels = master.channels,
                    masters = live,
                    "SSH shared channel opened"
                );
                return Open::Shared(Channel {
                    registry: self.clone(),
                    id: master.id,
                    stream,
                    socket: master.socket.clone(),
                    key,
                });
            }
            let has_live = live > 0;
            if !has_live {
                match &host.phase {
                    Phase::Direct { until } if now < *until => {
                        tracing::debug!(
                            category = "ssh_mux",
                            ?lane,
                            reason = "backoff",
                            wait_ms = elapsed_ms(asked),
                            resolve_ms,
                            waited,
                            user_master = host.user_master,
                            "SSH shared channel unavailable; connecting directly"
                        );
                        return if host.user_master {
                            Open::UserMaster
                        } else {
                            Open::Direct
                        };
                    }
                    Phase::Failed { until, failure } if now < *until => {
                        tracing::debug!(
                            category = "ssh_mux",
                            ?lane,
                            reason = "failed_backoff",
                            wait_ms = elapsed_ms(asked),
                            resolve_ms,
                            waited,
                            "SSH shared channel unavailable; master in failure backoff"
                        );
                        return match failure {
                            Some(failure) => Open::Refused(failure.clone()),
                            None => Open::Timeout,
                        };
                    }
                    Phase::Starting => {}
                    Phase::Free | Phase::Direct { .. } | Phase::Failed { .. } => {
                        host.phase = Phase::Starting;
                        if !self.start(key.clone(), target.to_owned(), host_keys, host.generation) {
                            host.phase = Phase::Direct {
                                until: now + if relay { RELAY_BACKOFF } else { BACKOFF },
                            };
                            tracing::debug!(
                                category = "ssh_mux",
                                ?lane,
                                reason = "spawn_failed",
                                wait_ms = elapsed_ms(asked),
                                resolve_ms,
                                "SSH shared channel unavailable; connecting directly"
                            );
                            return Open::Direct;
                        }
                    }
                }
            }
            if cancelled() {
                tracing::debug!(
                    category = "ssh_mux",
                    ?lane,
                    reason = "cancelled",
                    wait_ms = elapsed_ms(asked),
                    resolve_ms,
                    waited,
                    "SSH shared channel wait ended"
                );
                return Open::Cancelled;
            }
            let Some(left) = until.checked_duration_since(now) else {
                tracing::info!(
                    category = "ssh_mux",
                    ?lane,
                    reason = "timeout",
                    wait_ms = elapsed_ms(asked),
                    resolve_ms,
                    waited,
                    "SSH shared channel timed out waiting for master"
                );
                return Open::Timeout;
            };
            waited = true;
            hosts = self
                .changed
                .wait_timeout(hosts, left.min(POLL))
                .map_or_else(|error| error.into_inner().0, |(hosts, _)| hosts);
        }
    }

    /// A forward lease on `target`'s shared master, starting one if none is up.
    /// Does not consume one of the master's `MaxSessions` session channel slots.
    pub(crate) fn open_forward(
        self: &Arc<Self>,
        target: &str,
        deadline: Instant,
        cancelled: impl Fn() -> bool,
    ) -> OpenForward {
        if cancelled() {
            return OpenForward::Cancelled;
        }
        let relay = crate::relay_host::is_relay_target(target);
        let host_keys = HostKeys::of(target);
        let key = match self.resolve_key(target, host_keys, deadline, &cancelled) {
            ResolveOutcome::Key(key) => key,
            ResolveOutcome::Cancelled => return OpenForward::Cancelled,
            ResolveOutcome::Timeout => return OpenForward::Timeout,
        };
        let mut hosts = self.lock();
        loop {
            if cancelled() {
                return OpenForward::Cancelled;
            }
            let now = Instant::now();
            sweep(&mut hosts, now, self.idle);
            let host = hosts.entry(key.clone()).or_default();
            host.targets.insert(target.to_owned());
            if let Some(master) = host.masters.iter_mut().find(|m| !m.retired) {
                master.forwards += 1;
                master.last_used = now;
                return OpenForward::Shared(ForwardLease {
                    registry: self.clone(),
                    id: master.id,
                    socket: master.socket.clone(),
                    key,
                });
            }
            match &host.phase {
                Phase::Direct { until } if now < *until => return OpenForward::Direct,
                Phase::Failed { until, failure } if now < *until => {
                    return match failure {
                        Some(failure) => OpenForward::Refused(failure.clone()),
                        None => OpenForward::Timeout,
                    };
                }
                Phase::Starting => {}
                Phase::Free | Phase::Direct { .. } | Phase::Failed { .. } => {
                    host.phase = Phase::Starting;
                    if !self.start(key.clone(), target.to_owned(), host_keys, host.generation) {
                        host.phase = Phase::Direct {
                            until: now + if relay { RELAY_BACKOFF } else { BACKOFF },
                        };
                        return OpenForward::Direct;
                    }
                }
            }
            if cancelled() {
                return OpenForward::Cancelled;
            }
            let Some(left) = deadline.checked_duration_since(now) else {
                return OpenForward::Timeout;
            };
            hosts = self
                .changed
                .wait_timeout(hosts, left.min(POLL))
                .map_or_else(|error| error.into_inner().0, |(hosts, _)| hosts);
        }
    }

    /// Whether `target`'s commands ride a master of the user's own: the last
    /// attempt to start one of this process's found one, and it still answers.
    /// One that has since closed is forgotten. Asks `ssh`, locally: call off
    /// the UI thread.
    pub(crate) fn rides_user_master(&self, target: &str, _lane: Lane) -> bool {
        let host_keys = HostKeys::of(target);
        let ResolveOutcome::Key(key) =
            self.resolve_key(target, host_keys, Instant::now() + RESOLVE_TIMEOUT, || {
                false
            })
        else {
            return false;
        };
        let found = self.lock().get(&key).is_some_and(|host| host.user_master);
        if !found || user_master_alive(&self.program, target, host_keys) {
            return found;
        }
        if let Some(host) = self.lock().get_mut(&key) {
            host.user_master = false;
        }
        false
    }

    /// See `super::bridge_connecting`. True when it is a reconnect, which
    /// retired the host's masters. Clears failure backoff so the explicit
    /// connect tries at once.
    pub(crate) fn bridge_connecting(&self, target: &str, session: &str) -> bool {
        let first = self
            .bridges
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((target.to_owned(), session.to_owned()));
        if !first {
            self.retire(target);
        }
        self.clear_failure_for_target(target);
        !first
    }

    /// A bridge to `target` authenticated and connected, proving SSH works
    /// now. Clear any start backoff (unless the user's own master was found).
    pub(crate) fn bridge_connected(&self, target: &str) {
        self.clear_failure_for_target(target);
    }

    /// Clears failure backoff for `(target, host_keys)` ahead of an explicit
    /// probe, leaving any live master intact.
    pub(crate) fn clear_failure(&self, target: &str, host_keys: HostKeys) {
        let ResolveOutcome::Key(key) =
            self.resolve_key(target, host_keys, Instant::now() + RESOLVE_TIMEOUT, || {
                false
            })
        else {
            return;
        };
        let mut hosts = self.lock();
        if let Some(host) = hosts.get_mut(&key)
            && !host.user_master
            && matches!(host.phase, Phase::Failed { .. } | Phase::Direct { .. })
        {
            host.phase = Phase::Free;
            host.failures = 0;
            self.changed.notify_all();
        }
    }

    fn clear_failure_for_target(&self, target: &str) {
        let mut hosts = self.lock();
        let mut woke = false;
        for (key, host) in hosts.iter_mut() {
            if matches_target(key, host, target)
                && !host.user_master
                && matches!(host.phase, Phase::Failed { .. } | Phase::Direct { .. })
            {
                host.phase = Phase::Free;
                host.failures = 0;
                woke = true;
            }
        }
        if woke {
            self.changed.notify_all();
        }
    }

    /// Retire `target`'s masters: no new channels, and each stops once its
    /// last channel closes. One still starting is stopped as soon as it is
    /// ready.
    pub(crate) fn retire(&self, target: &str) {
        self.identities.invalidate(target);
        let mut hosts = self.lock();
        for (key, host) in hosts.iter_mut() {
            if matches_target(key, host, target) {
                host.masters.iter_mut().for_each(|m| m.retired = true);
                host.generation = host.generation.wrapping_add(1);
            }
        }
        sweep(&mut hosts, Instant::now(), self.idle);
        self.changed.notify_all();
    }

    /// Waits for `key`'s turn to sign in, marking the host queued meanwhile
    /// so commands excused from it wait on.
    fn take_turn(&self, key: &Key) -> signin::Turn<'_> {
        self.set_queued(key, true);
        let turn = self.sign_ins.enter();
        self.set_queued(key, false);
        turn
    }

    fn set_queued(&self, key: &Key, queued: bool) {
        if let Some(host) = self.lock().get_mut(key) {
            host.queued = queued;
        }
        self.changed.notify_all();
    }

    /// Starts `key`'s master on a thread of its own, so a waiting command can
    /// give up at its own deadline. False when no thread could be started.
    /// The master is dropped when the host was retired since `generation`.
    fn start(
        self: &Arc<Self>,
        key: Key,
        target: String,
        host_keys: HostKeys,
        generation: u64,
    ) -> bool {
        let registry = self.clone();
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let check_user_master = key.has_user_control_path() != Some(false);
        thread::Builder::new()
            .name("herdr-ssh-mux".into())
            .spawn(move || {
                let turn = (!crate::relay_host::is_relay_target(&target))
                    .then(|| registry.take_turn(&key));
                let (started, timing) =
                    launch_timed(&registry.program, &target, host_keys, check_user_master, id);
                drop(turn);
                let mut hosts = registry.lock();
                let host = hosts.entry(key.clone()).or_default();
                host.targets.insert(target.clone());
                match started {
                    Ok(stale) if host.generation != generation => {
                        tracing::info!(
                            category = "ssh_mux",
                            total_ms = timing.total_ms,
                            check_ms = timing.check_ms,
                            socket_ms = timing.socket_ms,
                            "SSH master retired while starting"
                        );
                        drop(stale);
                        host.phase = Phase::Free;
                    }
                    Ok(master) => {
                        host.masters.push(master);
                        let masters = host.masters.iter().filter(|m| !m.retired).count();
                        tracing::info!(
                            category = "ssh_mux",
                            total_ms = timing.total_ms,
                            check_ms = timing.check_ms,
                            socket_ms = timing.socket_ms,
                            masters,
                            "SSH master ready"
                        );
                        host.phase = Phase::Free;
                        host.failures = 0;
                        host.user_master = false;
                        registry.watch_idle();
                    }
                    Err(StartError::UserMaster) => {
                        tracing::info!(
                            category = "ssh_mux",
                            total_ms = timing.total_ms,
                            check_ms = timing.check_ms,
                            socket_ms = timing.socket_ms,
                            "SSH host has a user master; riding it directly"
                        );
                        host.user_master = true;
                        host.phase = Phase::Direct {
                            until: Instant::now() + BACKOFF,
                        };
                    }
                    Err(
                        error @ (StartError::Unsupported
                        | StartError::Directory(_)
                        | StartError::Spawn(_)),
                    ) => {
                        host.user_master = false;
                        host.failures = host.failures.saturating_add(1);
                        tracing::info!(
                            category = "ssh_mux",
                            %error,
                            total_ms = timing.total_ms,
                            check_ms = timing.check_ms,
                            socket_ms = timing.socket_ms,
                            failures = host.failures,
                            "SSH master unsupported locally; connecting directly"
                        );
                        host.phase = Phase::Direct {
                            until: Instant::now() + backoff_for(&target, host.failures),
                        };
                    }
                    Err(StartError::Refused(failure)) => {
                        host.user_master = false;
                        host.failures = host.failures.saturating_add(1);
                        tracing::info!(
                            category = "ssh_mux",
                            ?failure,
                            total_ms = timing.total_ms,
                            check_ms = timing.check_ms,
                            socket_ms = timing.socket_ms,
                            failures = host.failures,
                            "SSH master refused; backing off"
                        );
                        host.phase = Phase::Failed {
                            until: Instant::now() + backoff_for(&target, host.failures),
                            failure: Some(failure),
                        };
                    }
                    Err(StartError::Timeout) => {
                        host.user_master = false;
                        host.failures = host.failures.saturating_add(1);
                        tracing::info!(
                            category = "ssh_mux",
                            total_ms = timing.total_ms,
                            check_ms = timing.check_ms,
                            socket_ms = timing.socket_ms,
                            failures = host.failures,
                            "SSH master timed out waiting to connect; backing off"
                        );
                        host.phase = Phase::Failed {
                            until: Instant::now() + backoff_for(&target, host.failures),
                            failure: None,
                        };
                    }
                }
                registry.changed.notify_all();
            })
            .is_ok()
    }

    /// Starts the thread that stops idle masters unless it is running. The
    /// caller holds the registry lock, which orders this against the thread
    /// deciding to end.
    fn watch_idle(self: &Arc<Self>) {
        if self.janitor.swap(true, Ordering::AcqRel) {
            return;
        }
        let registry = Arc::downgrade(self);
        if let Err(error) = thread::Builder::new()
            .name("herdr-ssh-mux-idle".into())
            .spawn(move || stop_idle(&registry))
        {
            self.janitor.store(false, Ordering::Release);
            tracing::warn!(category = "ssh_mux", %error, "Cannot watch SSH masters for idleness");
        }
    }
}

fn matches_target(key: &Key, host: &Host, target: &str) -> bool {
    host.targets.contains(target)
        || matches!(key, Key::Literal { target: lit, .. } if lit == target)
}

/// Sweeps whenever the next master could have been idle long enough, until
/// none is left. Holds the registry only while sweeping, so dropping it is
/// never delayed by the wait.
fn stop_idle(registry: &Weak<Registry>) {
    loop {
        let Some(registry) = registry.upgrade() else {
            return;
        };
        let wait = {
            let mut hosts = registry.lock();
            let now = Instant::now();
            sweep(&mut hosts, now, registry.idle);
            let masters = || hosts.values().flat_map(|host| &host.masters);
            if masters().next().is_none() {
                registry.janitor.store(false, Ordering::Release);
                return;
            }
            // A master that goes idle later expires no sooner than `idle`
            // from now.
            masters()
                .filter(|master| master.channels == 0 && master.forwards == 0)
                .map(|master| (master.last_used + registry.idle).saturating_duration_since(now))
                .min()
                .unwrap_or(registry.idle)
                .min(registry.idle)
                .max(POLL)
        };
        drop(registry);
        thread::sleep(wait);
    }
}

/// Stops masters that exited or lost their control socket, and ones with no
/// channels or forwards that are retired or have been unused for `idle`.
/// Forgets hosts with nothing left to remember.
fn sweep(hosts: &mut HashMap<Key, Host>, now: Instant, idle: Duration) {
    for host in hosts.values_mut() {
        host.masters.retain_mut(|master| {
            if !master.is_alive(now) {
                tracing::info!(
                    category = "ssh_mux",
                    "SSH master ended or control socket stale"
                );
                return false;
            }
            master.channels > 0
                || master.forwards > 0
                || !(master.retired || now.duration_since(master.last_used) >= idle)
        });
    }
    hosts.retain(|_, host| !host.masters.is_empty() || !matches!(host.phase, Phase::Free));
}

/// `BACKOFF` doubled for each failure after the first, up to `MAX_BACKOFF`.
fn backoff(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    BACKOFF.saturating_mul(1 << doublings).min(MAX_BACKOFF)
}

/// [`backoff`] for a relay target, capped at [`MAX_RELAY_BACKOFF`].
fn relay_backoff(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    RELAY_BACKOFF
        .saturating_mul(1 << doublings)
        .min(MAX_RELAY_BACKOFF)
}

fn backoff_for(target: &str, failures: u32) -> Duration {
    if crate::relay_host::is_relay_target(target) {
        relay_backoff(failures)
    } else {
        backoff(failures)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
