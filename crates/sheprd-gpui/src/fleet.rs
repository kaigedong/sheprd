//! The fleet, Sheprd's side (`docs/relay-plan.md`, Fleet): this computer's
//! daemon keeps the signed log and acts on it; Sheprd shows it in
//! Settings > Fleet, asks the daemon for what a person here approved, and
//! carries the log over SSH to every machine it reaches that is in the
//! same fleet.
//!
//! - [`remote`]: the halves run on another machine over SSH.
//! - [`flows`]: syncing a machine, inviting a computer, sharing a host.
//! - [`pace`]: how often, and how many at once, machines are synced.
//! - [`join`]: while this computer is in no fleet, the fleets of the
//!   computers it reaches, and joining one of them.
//! - [`saved`]: each fleet host this computer may reach, kept as a saved
//!   device, `USER@r-ID.sheprd.invalid`.
//! - [`plain`] and [`agent`]: plain hosts, which run no Sheprd daemon:
//!   installing their relay agent and keeping its access file current.
//!
//! Syncing never hands this fleet's log to a machine outside it: a machine
//! is first asked, with a nonce and without naming the fleet, for what it
//! holds, and only one that answers for this fleet and signs the nonce
//! with the certificate authority of one of the fleet's computers or
//! Sheprd hosts goes on; any other is left alone.

pub(crate) mod agent;
pub(crate) mod bluetooth;
mod error;
pub(crate) mod flows;
pub(crate) mod join;
pub(crate) mod joins;
mod pace;
pub(crate) mod plain;
mod remote;
pub(crate) mod restart;
pub(crate) mod saved;

pub use error::Error;

use crate::device_tags::Daemon;
use crate::remote::Supervisor;
use gpui::{App, BorrowAppContext, EntityId, Global};
use sheprd_client::ConnectTarget;
use sheprd_remote_control::control::{
    Request, Response,
    fleet::{
        HostKind, View,
        sync::{Answer, Ask},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    time::{Duration, Instant},
};

/// How soon a machine that is in no fleet, or another, is asked again.
const OUTSIDE: Duration = Duration::from_secs(3600);
/// How often the view is read again while nothing asks for it.
const VIEW: Duration = Duration::from_secs(60);
/// How long a window's report counts.
const WINDOW_SILENCE: Duration = Duration::from_secs(30);
/// How long an explicit per-target merge approval (from Add Device or
/// Settings > Fleet) stays valid while waiting for the host to connect or
/// a pairing hold / relay startup to finish.
const MERGE_APPROVAL_TTL: Duration = Duration::from_secs(10 * 60);
/// Most pending per-target merge approvals kept at once.
const MAX_MERGE_APPROVALS: usize = 64;

/// A machine some window reaches: its target and the name it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Machine {
    pub(crate) target: ConnectTarget,
    pub(crate) label: String,
}

/// Where one machine stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Link {
    /// Its heads when it last answered, so the next sync carries only what
    /// it lacks.
    heads: Vec<String>,
    /// This computer's heads when it last synced the machine.
    synced: Vec<String>,
    last: Option<Instant>,
    running: bool,
    /// A pairing hold ended or relays arrived while a sync ran with auto-merge
    /// disabled: retry once it finishes if it settles to `Outside` or `NoDaemon`.
    retry_merge: bool,
    /// The host it last proved to be.
    host: Option<String>,
    /// `(proven_host, verified_frontier_heads)` saved when a paginated pull
    /// paused at `MAX_SYNC_ROUNDS` or hit a transient error mid-pull, so the
    /// next retry resumes past already-verified pages instead of restarting.
    pub(super) pull_resume: Option<(String, Vec<String>)>,
    pub(crate) standing: Standing,
    /// The fleet it is a member of, while this computer is in none.
    pub(crate) offer: Option<join::Offer>,
    /// Syncs in a row that could not ask it, which space its retries.
    failures: u32,
}

/// What a machine said about the fleet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Standing {
    #[default]
    Unknown,
    /// In this fleet.
    Member,
    /// In no fleet, or not proven to be in this one.
    Outside,
    /// In another fleet: neither invited nor shared.
    Elsewhere,
    /// Runs no Sheprd daemon, nor a relay agent of this fleet: it may be
    /// shared as a plain host.
    NoDaemon,
    /// A plain host of this fleet, whose relay agent is kept current.
    Agent,
    /// Its SSH host key is not checked: the fleet neither shares it as a
    /// plain host nor asks its agent anything.
    Unchecked,
    /// Could not be asked.
    Failed,
    /// A host the fleet removed that holds its removal, or forgot the
    /// fleet: not synced again.
    Removed,
}

impl Link {
    /// Keeps what a sync found: the machine's `standing`, its `heads` and
    /// this computer's `synced` heads, and the host it proved to be, or
    /// whose agent it runs, when it said. A host is never forgotten for a
    /// sync that could not tell, so a removed host the fleet shares again
    /// is recognized ([`Fleet::forget_stale_links`]).
    pub(super) fn settle(
        &mut self,
        standing: Standing,
        heads: Vec<String>,
        synced: Vec<String>,
        host: Option<String>,
    ) {
        self.running = false;
        self.failures = 0;
        if host.is_some() {
            self.host = host;
        }
        let retry = std::mem::take(&mut self.retry_merge);
        if retry && matches!(standing, Standing::Outside | Standing::NoDaemon) {
            let host = self.host.take();
            self.restart();
            self.host = host;
            return;
        }
        self.standing = standing;
        self.heads = heads;
        self.synced = synced;
        self.pull_resume = None;
    }

    /// Starts over, as for a machine never asked; a sync running for it
    /// still finishes.
    pub(super) fn restart(&mut self) {
        *self = Self {
            running: self.running,
            ..Self::default()
        };
    }

    /// Keeps that a sync could not ask it: tried again after a wait that
    /// doubles with each failure in a row ([`pace::backoff`]).
    pub(super) fn fail(&mut self) {
        self.running = false;
        self.standing = Standing::Failed;
        self.failures = self.failures.saturating_add(1);
    }

    /// Whether this computer's daemon keeps this member's log current
    /// inside the relay tunnel (`tunneled`, its hosts) and Sheprd synced it
    /// over SSH within [`OUTSIDE`]: Sheprd then leaves it alone.
    fn left_to_daemon(&self, tunneled: &BTreeSet<&str>, now: Instant) -> bool {
        self.standing == Standing::Member
            && self
                .host
                .as_deref()
                .is_some_and(|host| tunneled.contains(host))
            && self
                .last
                .is_some_and(|last| now.duration_since(last) < OUTSIDE)
    }

    /// Whether `id`, this link's machine, is due given this computer's
    /// heads `mine`, and why.
    fn due(&self, id: &str, mine: &[String], now: Instant) -> Option<pace::Due> {
        if self.running {
            return None;
        }
        let since = |wait| {
            self.last
                .is_none_or(|last| now.duration_since(last) >= wait)
        };
        let refresh = |wait| since(wait).then_some(pace::Due::Refresh);
        match self.standing {
            Standing::Unknown => Some(pace::Due::Change),
            Standing::Member | Standing::Agent => refresh(pace::refresh(id))
                .or_else(|| (self.synced != mine).then_some(pace::Due::Change)),
            Standing::Outside | Standing::Elsewhere | Standing::NoDaemon | Standing::Unchecked => {
                refresh(OUTSIDE)
            }
            Standing::Failed => refresh(pace::backoff(id, self.failures)),
            Standing::Removed => None,
        }
    }
}

#[derive(Debug)]
struct Reached {
    machines: BTreeMap<String, Machine>,
    at: Instant,
}

/// The fleet as Sheprd last read it, and each machine's link.
#[derive(Default)]
pub(crate) struct Fleet {
    view: Option<View>,
    /// This computer's member id, hex, as the daemon reported it even when
    /// it is in no fleet yet.
    me: Option<String>,
    /// The daemon answered: `view` is `None` because this computer is in
    /// no fleet, not because nothing was asked yet.
    read: bool,
    asked: Option<Instant>,
    asking: bool,
    /// How many reads were asked for: only the newest one's answer is
    /// taken, so an older answer arriving late never replaces a newer view.
    reads: u64,
    /// The daemon answered a read, saying this computer's fleet or none.
    answered: bool,
    /// Orders the saved devices' updates ([`saved::keep`]).
    saving: saved::Saving,
    /// Fleet hosts the last update could not save as devices.
    unsaved: Option<saved::Unsaved>,
    error: Option<String>,
    /// Why the fleet's part of a Bluetooth pairing failed: kept apart from
    /// `error`, which the next good read clears, until a pairing's fleet
    /// step succeeds.
    pairing_error: Option<String>,
    /// The last plain-host share's notice: set when the share left linger
    /// off because the account has a systemd-homed home, whose agent stops
    /// at logout — the only notice today; the next plain-host share
    /// replaces or clears it.
    notice: Option<String>,
    windows: HashMap<EntityId, Reached>,
    links: HashMap<String, Link>,
    /// Machines an invitation or share runs for.
    acting: BTreeSet<String>,
    /// SSH targets a person here explicitly approved to merge into this fleet
    /// (via Add Device's "Add to your fleet" choice or Settings > Fleet),
    /// keyed by target -> `(fleet_id, approved_at)`. Consumed once the merge
    /// starts, never reused for unapproved SSH sessions.
    approved_merges: HashMap<String, (String, Instant)>,
    /// The Nearby pairing whose claim carries the fleet, by attempt, and
    /// since when: busy like `acting` until its fleet step ends, or
    /// [`join::PAIRING_HOLD`] after it began, should its page close first.
    pairing: Option<(u64, Instant)>,
    /// Phones approved at pairing with Also add to your fleet, by when.
    expected: joins::Expected,
    /// Joins waiting for a person.
    joins: Vec<sheprd_remote_control::control::fleet::sync::Join>,
    /// This computer's heads, and how many fleet computers were told of
    /// them at once ([`pace::PUSH_FANOUT`]).
    pushed: (Vec<String>, usize),
}

impl Global for Fleet {}

impl Fleet {
    pub(crate) fn install(cx: &mut App) {
        cx.set_global(Self::default());
    }

    /// The fleet as this computer's daemon last said.
    pub(crate) fn view(cx: &App) -> Option<&View> {
        cx.try_global::<Self>()?.view.as_ref()
    }

    /// This computer's member id, hex, when the daemon reported it.
    pub(crate) fn me(cx: &App) -> Option<String> {
        let fleet = cx.try_global::<Self>()?;
        fleet
            .me
            .clone()
            .or_else(|| fleet.view.as_ref().map(|view| view.me.clone()))
    }

    /// This computer's fleet, while it is a member.
    pub(crate) fn member_of(cx: &App) -> Option<String> {
        cx.try_global::<Self>()?.member_fleet().map(str::to_owned)
    }

    fn member_fleet(&self) -> Option<&str> {
        let view = self.view.as_ref()?;
        view.members
            .iter()
            .any(|member| member.id == view.me)
            .then_some(view.fleet.as_str())
    }

    /// Whether the daemon has answered at least once.
    pub(crate) fn read(cx: &App) -> bool {
        cx.try_global::<Self>().is_some_and(|fleet| fleet.read)
    }

    /// Fleet hosts that could not be saved as devices, if any.
    pub(crate) fn unsaved(cx: &App) -> Option<saved::Unsaved> {
        cx.try_global::<Self>()?.unsaved.clone()
    }

    /// Records which fleet hosts could not be saved as devices.
    pub(crate) fn set_unsaved(cx: &mut App, unsaved: Option<saved::Unsaved>) {
        cx.update_global::<Self, _>(|fleet, _| fleet.unsaved = unsaved);
        cx.refresh_windows();
    }

    /// The last failure to show, if any.
    pub(crate) fn error(cx: &App) -> Option<String> {
        let fleet = cx.try_global::<Self>()?;
        fleet.error.clone().or_else(|| fleet.pairing_error.clone())
    }

    /// The last plain-host share's notice to show, if any: a share that
    /// left linger off for a systemd-homed account, whose agent stops at
    /// logout.
    pub(crate) fn notice(cx: &App) -> Option<String> {
        cx.try_global::<Self>()?.notice.clone()
    }

    /// Records the last plain-host share's notice, `None` clearing it.
    pub(crate) fn set_notice(cx: &mut App, notice: Option<String>) {
        cx.update_global::<Self, _>(|fleet, _| fleet.notice = notice);
        cx.refresh_windows();
    }

    /// Every machine a window reaches now, by id.
    pub(crate) fn machines(cx: &App) -> BTreeMap<String, Machine> {
        cx.try_global::<Self>()
            .map(|fleet| fleet.reached(Instant::now()))
            .unwrap_or_default()
    }

    /// What `machine` said about the fleet.
    pub(crate) fn standing(cx: &App, machine: &str) -> Standing {
        cx.try_global::<Self>()
            .and_then(|fleet| fleet.links.get(machine))
            .map_or(Standing::Unknown, |link| link.standing)
    }

    /// The fleet host ID `machine` last proved to be, if known.
    pub(crate) fn host_id(cx: &App, machine: &str) -> Option<String> {
        cx.try_global::<Self>()
            .and_then(|fleet| fleet.links.get(machine))
            .and_then(|link| link.host.clone())
    }

    /// Whether an invitation or share runs for `machine`.
    pub(crate) fn acting(cx: &App, machine: &str) -> bool {
        cx.try_global::<Self>()
            .is_some_and(|fleet| fleet.acting.contains(machine))
    }

    /// Tells which devices `window` reaches, as `relay_sharing` hears it,
    /// and the names Devices shows them by (`names`, by id); this
    /// computer's own daemon is asked directly, not over SSH.
    pub(crate) fn reach(
        cx: &mut App,
        window: EntityId,
        reachable: &BTreeMap<String, Daemon>,
        names: &BTreeMap<String, String>,
    ) {
        if !cx.has_global::<Self>() {
            return;
        }
        let machines = reachable
            .iter()
            .filter_map(|(id, daemon)| match daemon {
                Daemon::Local => None,
                Daemon::Remote(target) => Some((
                    id.clone(),
                    Machine {
                        target: target.clone(),
                        label: named(id, target, names),
                    },
                )),
            })
            .collect();
        let now = Instant::now();
        cx.update_global::<Self, _>(|this, _| {
            this.windows.insert(window, Reached { machines, at: now });
            this.windows
                .retain(|_, reached| now.duration_since(reached.at) < WINDOW_SILENCE);
            let reached = this.reached(now);
            this.links
                .retain(|id, link| link.running || reached.contains_key(id));
        });
        Self::tick(cx);
    }

    fn reached(&self, now: Instant) -> BTreeMap<String, Machine> {
        self.windows
            .values()
            .filter(|reached| now.duration_since(reached.at) < WINDOW_SILENCE)
            .flat_map(|reached| reached.machines.clone())
            .collect()
    }

    /// Reads the view when it is stale, then syncs the machines that are
    /// due.
    pub(crate) fn tick(cx: &mut App) {
        let Some(this) = cx.try_global::<Self>() else {
            return;
        };
        let now = Instant::now();
        if !this.asking
            && this
                .asked
                .is_none_or(|asked| now.duration_since(asked) >= this.pace())
        {
            Self::refresh(cx);
        }
        let Some(this) = cx.try_global::<Self>() else {
            return;
        };
        let Some(view) = &this.view else {
            if this.read && this.error.is_none() {
                Self::discover_due(cx, now);
            }
            return;
        };
        let mine = view.heads.clone();
        let fleet = view.fleet.clone();
        // Fleet computers, whose Sheprd passes a change on.
        let spreading: BTreeSet<&str> = view
            .hosts
            .iter()
            .filter(|host| host.kind == HostKind::Member)
            .map(|host| host.id.as_str())
            .collect();
        // Members this computer's daemon syncs inside the relay tunnel: left
        // to it, but for an hourly check over SSH.
        let tunneled: BTreeSet<&str> = view.tunneled.iter().map(String::as_str).collect();
        let holding = this.holding(now);
        let running = this.links.values().filter(|link| link.running).count();
        let candidates: Vec<pace::Candidate<(String, Machine, bool)>> = this
            .reached(now)
            .into_iter()
            .filter(|(id, _)| !this.acting.contains(id))
            .filter_map(|(id, machine)| {
                let link = this.links.get(&id);
                if link.is_some_and(|link| link.left_to_daemon(&tunneled, now)) {
                    return None;
                }
                let due = link.map_or(Some(pace::Due::Change), |link| link.due(&id, &mine, now))?;
                let spreads = link
                    .and_then(|link| link.host.as_deref())
                    .is_some_and(|host| spreading.contains(host));
                let approved = !holding && this.merge_approved(&machine.target, &fleet, now);
                Some(pace::Candidate {
                    item: (id, machine, approved),
                    due,
                    last: link.and_then(|link| link.last),
                    spreads,
                })
            })
            .collect();
        let due = cx.update_global::<Self, _>(|this, _| {
            if this.pushed.0 != mine {
                this.pushed = (mine, 0);
            }
            pace::pick(candidates, running, &mut this.pushed.1)
        });
        for (id, machine, auto_merge) in due {
            flows::sync(cx, id, machine, fleet.clone(), auto_merge);
        }
    }

    /// Asks the daemon for the view now.
    pub(crate) fn refresh(cx: &mut App) {
        let Some(client) = Supervisor::client(cx) else {
            return;
        };
        let read = cx.update_global::<Self, _>(|this, _| {
            this.asking = true;
            this.asked = Some(Instant::now());
            this.reads = this.reads.wrapping_add(1);
            this.reads
        });
        let task = client.request(Request::Fleet(Box::new(Ask::Status)));
        cx.spawn(async move |cx| {
            let answer = task.await;
            cx.update(|cx| {
                let status = match answer {
                    Ok(Response::Fleet(answer)) => match *answer {
                        Answer::Status { view, me } => Ok((view.map(|view| *view), me)),
                        _ => Err(None),
                    },
                    Ok(Response::Error { message, .. }) => Err(Some(message)),
                    Ok(_) => Err(None),
                    Err(error) => Err(Some(error.to_string())),
                };
                let member = matches!(&status, Ok((Some(view), _)) if view.members.iter().any(|member| member.id == view.me));
                let changed = cx.update_global::<Self, _>(|this, _| this.answered_status(read, status));
                if member {
                    Self::read_joins(cx);
                }
                if changed {
                    saved::keep(cx);
                    Self::tick(cx);
                }
                cx.refresh_windows();
            });
        })
        .detach();
    }

    /// Takes the answer to the `read`th status read, keeping `me` even when
    /// this computer is in no fleet.
    fn answered_status(
        &mut self,
        read: u64,
        status: Result<(Option<View>, Option<String>), Option<String>>,
    ) -> bool {
        if read != self.reads {
            return false;
        }
        let view = match status {
            Ok((view, me)) => {
                if let Some(me) = me.or_else(|| view.as_ref().map(|view| view.me.clone())) {
                    self.me = Some(me);
                }
                Ok(view)
            }
            Err(error) => Err(error),
        };
        self.answered(read, view)
    }

    /// Takes the answer to the `read`th read: whether the view changed. An
    /// answer to an older read is dropped, as a newer one is on its way.
    fn answered(&mut self, read: u64, view: Result<Option<View>, Option<String>>) -> bool {
        if read != self.reads {
            return false;
        }
        self.asking = false;
        self.read = true;
        match view {
            // The first answer counts as a change even when it says no
            // fleet: devices of a fleet left while Sheprd was closed go.
            Ok(view) => {
                // The daemon answered: an earlier failure no longer holds.
                self.error = None;
                let changed = !self.answered || self.view != view;
                self.answered = true;
                self.forget_stale_links(view.as_ref());
                self.view = view;
                changed
            }
            // An older daemon, or none: the page says so.
            Err(message) => {
                self.error = message;
                false
            }
        }
    }

    /// Forgets what machines said when it no longer holds under `view`:
    /// every link once this computer is in another fleet or none, approved
    /// plain hosts waiting for this computer to have relays, and the stop on
    /// a removed host the fleet shares again.
    fn forget_stale_links(&mut self, view: Option<&View>) {
        let fleet = |view: Option<&View>| view.map(|view| view.fleet.clone());
        let other = fleet(self.view.as_ref()) != fleet(view);
        if other {
            self.approved_merges.clear();
        }
        let gained_relays = self
            .view
            .as_ref()
            .is_some_and(|old| plain::relays(old).is_empty())
            && view.is_some_and(|new| !plain::relays(new).is_empty());
        let now = Instant::now();
        let reached = if gained_relays {
            self.reached(now)
        } else {
            BTreeMap::new()
        };
        let new_fleet = view.map(|view| view.fleet.as_str());
        for (id, link) in &mut self.links {
            let shared_again = link.standing == Standing::Removed
                && view.is_some_and(|view| {
                    view.hosts
                        .iter()
                        .any(|host| Some(&host.id) == link.host.as_ref())
                });
            let approved_for_plain = gained_relays
                && new_fleet.is_some_and(|fleet| {
                    reached.get(id).is_some_and(|machine| {
                        self.approved_merges
                            .get(match &machine.target {
                                ConnectTarget::Ssh { target, .. } => target.as_str(),
                                _ => "",
                            })
                            .is_some_and(|(f, at)| {
                                f == fleet && now.duration_since(*at) < MERGE_APPROVAL_TTL
                            })
                    })
                });
            let ready_for_plain = approved_for_plain && link.standing == Standing::NoDaemon;
            if other || shared_again || ready_for_plain {
                link.restart();
            } else if approved_for_plain && link.running {
                link.retry_merge = true;
            }
        }
    }

    /// What became of the fleet's part of a Bluetooth pairing: a failure
    /// stays in Settings > Fleet until a later one succeeds, whatever the
    /// daemon's reads say meanwhile.
    pub(crate) fn pairing_done(cx: &mut App, failure: Option<String>) {
        if cx.has_global::<Self>() {
            cx.update_global::<Self, _>(|this, _| this.pairing_error = failure);
        }
    }

    /// Asks the daemon `ask`, which a person here approved, then reads the
    /// view again. `done` gets a failure to show.
    pub(crate) fn act(
        cx: &mut App,
        ask: Ask,
        done: impl FnOnce(Option<String>, &mut App) + 'static,
    ) {
        Self::act_all(cx, vec![ask], done);
    }

    /// Asks the daemon each of `asks` in order, which a person here
    /// approved as one change, stopping at the first failure, then reads
    /// the view again. `done` gets a failure to show.
    pub(crate) fn act_all(
        cx: &mut App,
        asks: Vec<Ask>,
        done: impl FnOnce(Option<String>, &mut App) + 'static,
    ) {
        let Some(client) = Supervisor::client(cx) else {
            done(Some(Error::NoDaemon.to_string()), cx);
            return;
        };
        cx.spawn(async move |cx| {
            let mut failure = None;
            for ask in asks {
                failure = match client.request(Request::Fleet(Box::new(ask))).await {
                    Ok(Response::Fleet(_)) => None,
                    Ok(Response::Error { message, .. }) => Some(message),
                    Ok(_) => Some(Error::Daemon(String::new()).to_string()),
                    Err(error) => Some(error.to_string()),
                };
                if failure.is_some() {
                    break;
                }
            }
            cx.update(|cx| {
                Self::refresh(cx);
                done(failure, cx);
            });
        })
        .detach();
    }

    /// Sets what `machine` said, as a sync that just ran would, so it is
    /// not due again.
    #[cfg(test)]
    pub(crate) fn set_standing(cx: &mut App, machine: &str, standing: Standing) {
        let heads = Self::view(cx)
            .map(|view| view.heads.clone())
            .unwrap_or_default();
        Self::set_link(cx, machine, |link| {
            link.standing = standing;
            link.synced = heads;
            link.last = Some(Instant::now());
        });
    }

    #[cfg(test)]
    pub(crate) fn has_merge_approval(cx: &App, target: &str) -> bool {
        let Some(fleet) = Self::member_of(cx) else {
            return false;
        };
        let target = ConnectTarget::Ssh {
            target: target.to_owned(),
            session: "default".into(),
        };
        cx.try_global::<Self>()
            .is_some_and(|this| this.merge_approved(&target, &fleet, Instant::now()))
    }

    fn set_link(cx: &mut App, id: &str, change: impl FnOnce(&mut Link)) {
        cx.update_global::<Self, _>(|this, _| change(this.links.entry(id.to_owned()).or_default()));
    }

    pub(super) fn link_host(cx: &App, id: &str) -> Option<String> {
        cx.try_global::<Self>()
            .and_then(|this| this.links.get(id)?.host.clone())
    }

    #[cfg(test)]
    pub(crate) fn set_link_host(cx: &mut App, machine: &str, host: Option<String>) {
        Self::set_link(cx, machine, |link| link.host = host);
    }

    /// Records that a person here explicitly approved merging the SSH host
    /// `target` into this computer's fleet (from Add Device or Settings >
    /// Fleet), and kicks off a sync if the host is already connected.
    pub(crate) fn approve_merge(cx: &mut App, target: String) {
        if !cx.has_global::<Self>() {
            return;
        }
        let now = Instant::now();
        let recorded = cx.update_global::<Self, _>(|this, _| {
            let Some(fleet) = this.member_fleet().map(str::to_owned) else {
                return false;
            };
            this.approved_merges.retain(|_, (approved_fleet, at)| {
                approved_fleet == &fleet && now.duration_since(*at) < MERGE_APPROVAL_TTL
            });
            if !this.approved_merges.contains_key(&target)
                && this.approved_merges.len() >= MAX_MERGE_APPROVALS
                && let Some(oldest) = this
                    .approved_merges
                    .iter()
                    .min_by_key(|(_, (_, at))| *at)
                    .map(|(key, _)| key.clone())
            {
                this.approved_merges.remove(&oldest);
            }
            this.approved_merges.insert(target.clone(), (fleet, now));
            let reached = this.reached(now);
            for (id, machine) in reached {
                if matches!(&machine.target, ConnectTarget::Ssh { target: t, .. } if t == &target)
                    && let Some(link) = this.links.get_mut(&id)
                {
                    if link.running {
                        link.retry_merge = true;
                    } else if matches!(link.standing, Standing::Outside | Standing::NoDaemon) {
                        link.restart();
                    }
                }
            }
            true
        });
        if recorded {
            Self::tick(cx);
            cx.refresh_windows();
        }
    }

    pub(super) fn merge_approved(&self, target: &ConnectTarget, fleet: &str, now: Instant) -> bool {
        let ConnectTarget::Ssh { target, .. } = target else {
            return false;
        };
        self.approved_merges
            .get(target)
            .is_some_and(|(approved_fleet, at)| {
                approved_fleet == fleet && now.duration_since(*at) < MERGE_APPROVAL_TTL
            })
    }

    /// Drops any pending merge approval for `target` once its standing is
    /// settled (already in a fleet, removed, unchecked, etc.).
    pub(super) fn clear_merge_approval(cx: &mut App, target: &ConnectTarget) {
        let ConnectTarget::Ssh { target, .. } = target else {
            return;
        };
        if cx.has_global::<Self>() {
            cx.update_global::<Self, _>(|this, _| {
                this.approved_merges.remove(target);
            });
        }
    }

    /// Atomically consumes an explicit merge approval for `target` and marks
    /// `id` as acting in `fleet`, unless this computer is no longer a live
    /// member of `fleet`, a pairing holds the fleet, no valid approval exists,
    /// or `id` is already acting.
    fn begin_auto_merge(cx: &mut App, id: &str, target: &ConnectTarget, fleet: &str) -> bool {
        if !cx.has_global::<Self>() {
            return false;
        }
        let ConnectTarget::Ssh { target: ssh, .. } = target else {
            return false;
        };
        let now = Instant::now();
        let started = cx.update_global::<Self, _>(|this, _| {
            if this.member_fleet() != Some(fleet)
                || this.holding(now)
                || !this.merge_approved(target, fleet, now)
                || this.acting.contains(id)
            {
                return false;
            }
            this.approved_merges.remove(ssh);
            this.acting.insert(id.to_owned());
            true
        });
        if started {
            cx.refresh_windows();
        }
        started
    }

    pub(super) fn set_acting(cx: &mut App, id: &str, acting: bool) {
        cx.update_global::<Self, _>(|this, _| {
            if acting {
                this.acting.insert(id.to_owned());
            } else {
                this.acting.remove(id);
            }
        });
        cx.refresh_windows();
    }

    pub(super) fn resync_machine(cx: &mut App, id: &str) {
        if !cx.has_global::<Self>() {
            return;
        }
        Self::set_link(cx, id, |link| link.restart());
        Self::tick(cx);
    }
}

/// The name a machine shows: its SSH target, or a cloud machine's name.
/// The name Devices gives `id`, else its target: a computer paired nearby
/// is reached through a relay address nobody would recognise.
fn named(id: &str, target: &ConnectTarget, names: &BTreeMap<String, String>) -> String {
    names
        .get(id)
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .map_or_else(|| label(id, target), str::to_owned)
}

fn label(id: &str, target: &ConnectTarget) -> String {
    match target {
        ConnectTarget::Ssh { target, .. } => target.clone(),
        #[cfg(feature = "cloud")]
        ConnectTarget::Cloud { machine, .. } => machine.clone(),
        ConnectTarget::Wsl { distro, .. } => distro.clone(),
        _ => id.to_owned(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
