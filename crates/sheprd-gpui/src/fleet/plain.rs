//! Plain hosts, Sheprd's side (`docs/relay-plan.md`, Fleet, Spreading a
//! host, step 3): sharing a machine with no Sheprd daemon by installing
//! its relay agent, and keeping each agent's access file current. The
//! daemon computes the file (`Ask::AgentAccess`), so the log never leaves
//! it; this app only carries the file over SSH.

use super::{Error, Fleet, Machine, Standing, agent};
use crate::{i18n::fl, remote::supervisor::Client, teleport::Host};
use gpui::{App, BackgroundExecutor};
use sheprd_client::ConnectTarget;
use sheprd_relay_agent::access::Access;
use sheprd_remote_control::control::fleet::{
    HostId, HostKind, View,
    sync::{self, Answer, Ask},
};
use std::sync::atomic::AtomicBool;

/// This computer's relays with its listen tokens for them, for the agent
/// to listen on. Blocking: the tokens are read from the daemon's file.
fn with_tokens(relays: &[String]) -> Vec<agent::Relay> {
    let mut tokens = crate::remote::relay_token::shared(relays);
    relays
        .iter()
        .map(|url| agent::Relay {
            url: url.clone(),
            token: tokens.remove(url),
        })
        .collect()
}

/// This computer's relays, from its own host record: the agent listens on
/// them, so a member that reaches this computer reaches the host.
pub(crate) fn relays(view: &View) -> Vec<String> {
    view.hosts
        .iter()
        .find(|host| host.kind == HostKind::Member && host.added_by == view.me)
        .map(|host| {
            host.relays
                .iter()
                .filter(|relay| agent::plain_relay(relay))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// The SSH target a plain host is reached by, when its sessions check the
/// host key strictly: the host keys they accept come from the known hosts
/// of that name. A target the user chose not to check
/// (`sheprd_client::HostKeys::Skip`) is refused, since nothing it reports
/// about itself was said over a session that proved who it is.
pub(crate) fn strict_target(target: &ConnectTarget) -> Result<String, Error> {
    let ConnectTarget::Ssh { target, .. } = target else {
        return Err(Error::Unsupported);
    };
    match sheprd_client::HostKeys::of(target) {
        sheprd_client::HostKeys::Verify => Ok(target.clone()),
        sheprd_client::HostKeys::Skip => Err(Error::Unchecked),
    }
}

pub(super) fn known_keys(target: &str) -> Result<Vec<String>, Error> {
    sheprd_client::known_host_keys(target).map_err(Error::Trust)
}

/// What [`share_one`] leaves on a host: its id in the fleet, and whether
/// the account has a systemd-homed home, whose agent stops at logout.
pub(super) struct Shared {
    /// The shared host's id.
    pub(super) host: String,
    /// Whether the account has a systemd-homed home.
    pub(super) homed: bool,
}

/// Shares `machine`, which runs no Sheprd daemon, as a plain host, leaving
/// out the computer members in `deny`: installs or updates its agent on
/// this computer's relays, checks the host key it reports against this
/// computer's known hosts, has the daemon add it, and hands it its first
/// access file. Returns what was shared on success: its id, and whether
/// the account has a systemd-homed home.
pub(super) async fn share_one(
    client: &Client,
    executor: &BackgroundExecutor,
    machine: &Machine,
    view: &View,
    deny: Vec<String>,
) -> Result<Shared, Error> {
    // Before anything runs on the machine.
    let target = strict_target(&machine.target)?;
    let relays = relays(view);
    if relays.is_empty() {
        return Err(Error::NoRelays);
    }
    let (connect, label) = (machine.target.clone(), machine.label.clone());
    let installing = relays.clone();
    let (report, user, known) = executor
        .spawn(async move {
            let host = Host::new(&connect).map_err(|_| Error::Unsupported)?;
            let cancelled = AtomicBool::new(false);
            let user = agent::user(&host, &cancelled)?;
            let report = agent::install(&host, &with_tokens(&installing), &cancelled)?;
            let known = known_keys(&target)?;
            // Every key the record carries must be one the host
            // negotiates in a strictly checked session, which also
            // honours the user's `RevokedHostKeys`, not only one
            // known_hosts lists and the host says it has.
            let mut confirmed = Vec::new();
            for key in agent::trusted_keys(&report.ssh_host_keys, &known) {
                if sheprd_client::confirm_host_key(&target, &key).map_err(Error::Trust)? {
                    confirmed.push(key);
                }
            }
            Ok::<_, Error>((report, user, confirmed))
        })
        .await?;
    let intro = agent::intro(&report, &known, &label, &user, &relays, now_ms())?;
    let host = intro.id().map_err(Error::Intro)?.to_string();
    let bytes = intro.to_bytes().map_err(Error::Intro)?;
    daemon(
        client,
        Ask::AddHost {
            intro: sync::text(&bytes),
            deny,
        },
    )
    .await?;
    keep(client, executor, machine, &host, &report).await?;
    Ok(Shared {
        host,
        homed: report.homed,
    })
}

/// Shares `machine`, which runs no Sheprd daemon, as a plain host, leaving
/// out the computer members in `deny` (a person here asked for it, after
/// being told the agent is installed): installs or updates its agent on
/// this computer's relays, checks the host key it reports against this
/// computer's known hosts, has the daemon add it, and hands it its first
/// access file. The fleet's notice records a systemd-homed account, whose
/// agent stops at logout; `done` carries the failure alone.
pub(crate) fn share(
    cx: &mut App,
    id: String,
    machine: Machine,
    deny: Vec<String>,
    done: impl FnOnce(Option<String>, &mut App) + 'static,
) {
    let (Some(client), Some(view)) = (
        crate::remote::Supervisor::client(cx),
        Fleet::view(cx).cloned(),
    ) else {
        done(Some(Error::NoDaemon.to_string()), cx);
        return;
    };
    Fleet::set_acting(cx, &id, true);
    let executor = cx.background_executor().clone();
    cx.spawn(async move |cx| {
        let outcome = share_one(&client, &executor, &machine, &view, deny).await;
        let notice = match &outcome {
            Ok(Shared { homed, .. }) => {
                homed.then(|| homed_notice(std::slice::from_ref(&machine.label)))
            }
            Err(_) => None,
        };
        cx.update(|cx| {
            Fleet::set_acting(cx, &id, false);
            if let Ok(Shared { host, .. }) = &outcome {
                let host = host.clone();
                Fleet::set_link(cx, &id, |link| {
                    link.standing = Standing::Agent;
                    link.host = Some(host);
                });
            }
            Fleet::set_notice(cx, notice);
            Fleet::refresh(cx);
            done(outcome.err().as_ref().map(shown), cx);
        });
    })
    .detach();
}

/// Returns the removed host id if any SSH host key in `keys` hashes to an entry
/// in `removed`.
pub(crate) fn removed_host_key(keys: &[String], removed: &[String]) -> Option<String> {
    keys.iter().find_map(|key| {
        let id = HostId::plain(key).to_string();
        removed.iter().any(|gone| gone == &id).then_some(id)
    })
}

/// Checks whether a machine selected by Settings > Fleet's one-click bulk-share
/// card matches a host or member already removed from the fleet, by either its
/// last proven host id (`was`) or its known SSH host keys (`known`).
pub(crate) fn bulk_share_removed(
    was: Option<&str>,
    known: &[String],
    removed: &[String],
) -> Option<String> {
    if let Some(host) = was.filter(|host| removed.iter().any(|gone| gone == host)) {
        return Some(host.to_owned());
    }
    removed_host_key(known, removed)
}

async fn removed_lists(client: &Client) -> Result<Vec<String>, Error> {
    let Answer::Hosts { mut hosts } = daemon(client, Ask::RemovedHosts).await? else {
        return Err(Error::Daemon(String::new()));
    };
    let Answer::Hosts { hosts: members } = daemon(client, Ask::RemovedMemberHosts).await? else {
        return Err(Error::Daemon(String::new()));
    };
    hosts.extend(members);
    Ok(hosts)
}

/// Shares each plain SSH machine in `machines` in turn, as [`share`] does one
/// (with no member denied), which a person here approved as one change. A
/// failure does not stop the others; `done` gets the first, naming its machine
/// when there were several. The fleet's notice records every machine whose
/// account has a systemd-homed home. Machines matching the fleet's removed
/// hosts or removed members are skipped and settled to [`Standing::Removed`]
/// so one-click bulk sharing never re-admits a removed host; fails closed if
/// the removed lists cannot be read.
pub(crate) fn share_all(
    cx: &mut App,
    machines: Vec<(String, Machine)>,
    done: impl FnOnce(Option<String>, &mut App) + 'static,
) {
    let (Some(client), Some(view)) = (
        crate::remote::Supervisor::client(cx),
        Fleet::view(cx).cloned(),
    ) else {
        done(Some(Error::NoDaemon.to_string()), cx);
        return;
    };
    if Fleet::busy(cx) {
        done(Some(Error::Busy.to_string()), cx);
        return;
    }
    let work: Vec<(String, Option<String>, Machine)> = machines
        .into_iter()
        .map(|(id, machine)| {
            let was = Fleet::link_host(cx, &id);
            (id, was, machine)
        })
        .collect();
    for (id, _, _) in &work {
        Fleet::set_acting(cx, id, true);
    }
    let executor = cx.background_executor().clone();
    let several = work.len() > 1;
    cx.spawn(async move |cx| {
        let removed_all = match removed_lists(&client).await {
            Ok(removed) => removed,
            Err(error) => {
                let message = shown(&error);
                cx.update(|cx| {
                    for (id, _, _) in &work {
                        Fleet::set_acting(cx, id, false);
                    }
                    Fleet::refresh(cx);
                    done(Some(message), cx);
                });
                return;
            }
        };
        let mut failure = None;
        let mut homed: Vec<String> = Vec::new();
        let record_failure = |failure: &mut Option<String>, label: &str, error: &Error| {
            tracing::debug!(%error, "Could not share a plain host with the fleet");
            let message = shown(error);
            failure.get_or_insert_with(|| {
                if several {
                    format!("{label}: {message}")
                } else {
                    message
                }
            });
        };
        for (id, was, machine) in work {
            let target = match strict_target(&machine.target) {
                Ok(target) => target,
                Err(error) => {
                    record_failure(&mut failure, &machine.label, &error);
                    cx.update(|cx| Fleet::set_acting(cx, &id, false));
                    continue;
                }
            };
            if let Some(removed_host) = bulk_share_removed(was.as_deref(), &[], &removed_all) {
                cx.update(|cx| {
                    Fleet::set_acting(cx, &id, false);
                    Fleet::set_link(cx, &id, |link| {
                        link.standing = Standing::Removed;
                        link.host = Some(removed_host);
                    });
                });
                continue;
            }
            let target_check = target.clone();
            let known = match executor
                .spawn(async move { known_keys(&target_check) })
                .await
            {
                Ok(known) => known,
                Err(error) => {
                    record_failure(&mut failure, &machine.label, &error);
                    cx.update(|cx| Fleet::set_acting(cx, &id, false));
                    continue;
                }
            };
            if let Some(removed_host) = bulk_share_removed(was.as_deref(), &known, &removed_all) {
                cx.update(|cx| {
                    Fleet::set_acting(cx, &id, false);
                    Fleet::set_link(cx, &id, |link| {
                        link.standing = Standing::Removed;
                        link.host = Some(removed_host);
                    });
                });
                continue;
            }
            let outcome = share_one(&client, &executor, &machine, &view, Vec::new()).await;
            if let Err(error) = &outcome {
                record_failure(&mut failure, &machine.label, error);
            } else if matches!(outcome, Ok(Shared { homed: true, .. })) {
                homed.push(machine.label.clone());
            }
            cx.update(|cx| {
                Fleet::set_acting(cx, &id, false);
                if let Ok(Shared { host, .. }) = &outcome {
                    let host = host.clone();
                    Fleet::set_link(cx, &id, |link| {
                        link.standing = Standing::Agent;
                        link.host = Some(host);
                    });
                }
            });
        }
        cx.update(|cx| {
            Fleet::set_notice(cx, (!homed.is_empty()).then(|| homed_notice(&homed)));
            Fleet::refresh(cx);
            done(failure, cx);
        });
    })
    .detach();
}

/// What a person reads when sharing fails: why no agent build could go to
/// the host in their language, the rest as the fleet words it.
pub(crate) fn shown(error: &Error) -> String {
    use crate::i18n::errors::Localize as _;
    match error {
        Error::AgentBuild(error) => error.localize(),
        Error::Build(error) => error.localize(),
        // A host script's failure keeps its stderr tail as a diagnostic;
        // a share that failed for a reason the host spelled out says so.
        Error::Run(source) => format!("{error}: {source}"),
        other => other.to_string(),
    }
}

/// What a person reads after sharing plain hosts whose accounts have
/// systemd-homed homes: the homes stay locked until their owners log in,
/// so linger is left off and the agents run only while those people are
/// logged in (systemd/systemd#34151). Each host name is sanitized and
/// bounded where it enters, so the assembled notice is safe to show whole:
/// no list length loses a name or the words that end it.
pub(super) fn homed_notice(hosts: &[String]) -> String {
    let names: Vec<String> = hosts
        .iter()
        .map(|host| crate::notifications::safe_text(host, 64))
        .collect();
    fl!(
        "settings-fleet-homed-notice-detail",
        count = names.len(),
        hosts = names.join(", ")
    )
}

/// What a plain-host sync decided for a machine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SyncOutcome {
    /// Sync finished with this standing.
    Settled(Standing),
    /// No relay agent is installed yet, and the machine is eligible to be
    /// merged into the fleet as a plain host automatically.
    AutoShare,
}

/// What a plain SSH machine with no relay agent installed should do when
/// automatic merging is considered.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum PlainCheck {
    /// Eligible to install `sheprd-relay-agent` and share with the fleet.
    Share,
    /// A known host key matches a host removed from this fleet: never
    /// auto-re-share it.
    Removed(String),
    /// Leave it unshared for now (not a live member, relay target, no relays,
    /// no known host keys, or already live in the fleet).
    Skip,
}

/// Decides whether a plain SSH machine without an installed relay agent
/// should be automatically shared into `view`'s fleet.
pub(crate) fn should_auto_share(
    view: &View,
    target: &str,
    known: &[String],
    removed: &[String],
) -> PlainCheck {
    if let Some(host) = known.iter().find_map(|key| {
        let id = HostId::plain(key).to_string();
        removed.iter().any(|gone| gone == &id).then_some(id)
    }) {
        return PlainCheck::Removed(host);
    }
    let is_member = view.members.iter().any(|member| member.id == view.me);
    if !is_member
        || sheprd_client::relay_host::is_relay_target(target)
        || relays(view).is_empty()
        || known.is_empty()
    {
        return PlainCheck::Skip;
    }
    let already_live = known.iter().any(|key| {
        let id = HostId::plain(key).to_string();
        view.hosts.iter().any(|host| host.id == id)
    });
    if already_live {
        return PlainCheck::Skip;
    }
    PlainCheck::Share
}

/// Where a machine with no Sheprd daemon stands: a plain host of this
/// fleet, kept current; one eligible to be automatically shared as a plain
/// host (when `auto_share` is set); or one left alone; and the host its
/// agent or known key names. Runs from the sync worker.
pub(super) async fn sync(
    client: &Client,
    executor: &BackgroundExecutor,
    machine: &Machine,
    view: &View,
    removed: &[String],
    auto_share: bool,
) -> Result<(SyncOutcome, Option<String>), Error> {
    // Nothing is asked of a machine whose key is not checked.
    let target = match strict_target(&machine.target) {
        Ok(target) => target,
        Err(Error::Unchecked) => return Ok((SyncOutcome::Settled(Standing::Unchecked), None)),
        Err(_) => return Ok((SyncOutcome::Settled(Standing::NoDaemon), None)),
    };
    let connect = machine.target.clone();
    let report = executor
        .spawn(async move {
            let host = Host::new(&connect).map_err(|_| Error::Unsupported)?;
            agent::status(&host, &AtomicBool::new(false))
        })
        .await?;
    let Some(report) = report else {
        if !auto_share {
            if !removed.is_empty() {
                let target_check = target.clone();
                if let Ok(known) = executor
                    .spawn(async move { known_keys(&target_check) })
                    .await
                    && let Some(host) = removed_host_key(&known, removed)
                {
                    return Ok((SyncOutcome::Settled(Standing::Removed), Some(host)));
                }
            }
            return Ok((SyncOutcome::Settled(Standing::NoDaemon), None));
        }
        let target_check = target.clone();
        let known = executor
            .spawn(async move { known_keys(&target_check) })
            .await?;
        return Ok(match should_auto_share(view, &target, &known, removed) {
            PlainCheck::Share => (SyncOutcome::AutoShare, None),
            PlainCheck::Removed(host) => (SyncOutcome::Settled(Standing::Removed), Some(host)),
            PlainCheck::Skip => (SyncOutcome::Settled(Standing::NoDaemon), None),
        });
    };
    if let Some(standing) = not_ours(report.fleet.as_ref(), &view.fleet) {
        if standing == Standing::NoDaemon && !removed.is_empty() {
            let target_check = target.clone();
            let known = executor
                .spawn(async move { known_keys(&target_check) })
                .await
                .unwrap_or_default();
            if let Some(host) = removed_host_key(&known, removed)
                .or_else(|| removed_host_key(&report.ssh_host_keys, removed))
            {
                return Ok((SyncOutcome::Settled(Standing::Removed), Some(host)));
            }
        }
        return Ok((SyncOutcome::Settled(standing), None));
    }
    let reported = report.ssh_host_keys.clone();
    let known = executor.spawn(async move { known_keys(&target) }).await?;
    let Some(host) = agent::host_id(&reported, &known) else {
        return Ok((SyncOutcome::Settled(Standing::NoDaemon), None));
    };
    let host = host.to_string();
    // A host removed everywhere is gone from the view, but its agent still
    // holds this fleet's access until it is told to forget it.
    let removed = if live(view, &host) {
        Vec::new()
    } else {
        match daemon(client, Ask::RemovedHosts).await? {
            Answer::Hosts { hosts } => hosts,
            _ => Vec::new(),
        }
    };
    let standing = match next(view, &host, &removed) {
        Next::Keep => {
            keep(client, executor, machine, &host, &report).await?;
            Standing::Agent
        }
        Next::Forget => {
            let connect = machine.target.clone();
            executor
                .spawn(async move {
                    let host = Host::new(&connect).map_err(|_| Error::Unsupported)?;
                    agent::scrub(&host, &AtomicBool::new(false))
                })
                .await?;
            Standing::Removed
        }
        Next::Leave => Standing::NoDaemon,
    };
    // The host, proved by its key, whatever came of it.
    Ok((SyncOutcome::Settled(standing), Some(host)))
}

/// What the sync does with an agent of this fleet on host `host`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Next {
    /// A plain host of the fleet: keep its access file current.
    Keep,
    /// A host the fleet removed: have its agent forget the fleet.
    Forget,
    /// Neither: left for a person.
    Leave,
}

fn live(view: &View, host: &str) -> bool {
    view.hosts
        .iter()
        .any(|entry| entry.id == host && entry.kind == HostKind::Agent)
}

/// What to do with an agent of this fleet on `host`, given the hosts the
/// fleet removed (`removed`, hex).
pub(crate) fn next(view: &View, host: &str, removed: &[String]) -> Next {
    if live(view, host) {
        Next::Keep
    } else if removed.iter().any(|gone| gone == host) {
        Next::Forget
    } else {
        Next::Leave
    }
}

/// Whether the agent holding `held` needs nothing from `file`, whose
/// digest is `digest`: it holds that file, has nothing to settle, and no
/// member's new keys wait for room on the relays, which may have freed
/// with the digest unchanged, and it did not refuse the last file it was
/// handed, which shuts the fleet out until a good one arrives.
pub(crate) fn current(
    held: Option<&sheprd_relay_agent::fleet::Report>,
    digest: &str,
    file: &Access,
) -> bool {
    held.is_some_and(|held| held.digest == digest && held.crowded.is_empty() && !held.refused)
        && file.settled.is_empty()
}

/// Hands the agent on `machine` the access file the daemon computes for
/// `host`, settling what it reported suspending, unless it holds that file
/// already and has nothing to settle.
async fn keep(
    client: &Client,
    executor: &BackgroundExecutor,
    machine: &Machine,
    host: &str,
    report: &sheprd_relay_agent::status::Report,
) -> Result<(), Error> {
    let held = report.fleet.as_ref();
    let suspended = held.map(|held| held.suspended.clone()).unwrap_or_default();
    let access = match daemon(
        client,
        Ask::AgentAccess {
            host: host.to_owned(),
            suspended,
        },
    )
    .await?
    {
        Answer::AgentAccess { access } => access,
        _ => return Err(Error::Daemon(String::new())),
    };
    let file = Access::parse(access.as_bytes())?;
    let digest = file.digest().map_err(sheprd_relay_agent::Error::from)?;
    if current(held, &digest, &file) {
        return Ok(());
    }
    let connect = machine.target.clone();
    executor
        .spawn(async move {
            let host = Host::new(&connect).map_err(|_| Error::Unsupported)?;
            agent::apply(&host, &access, &AtomicBool::new(false))
        })
        .await?;
    Ok(())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Where an agent holding `held` stands when it is not this fleet's to
/// keep current: one in no fleet, such as one whose fleet access was
/// removed (`fleet scrub`), is shared again only when a person asks; one
/// in another fleet is outside. `None` for an agent of `fleet`.
pub(crate) fn not_ours(
    held: Option<&sheprd_relay_agent::fleet::Report>,
    fleet: &str,
) -> Option<Standing> {
    match held {
        None => Some(Standing::NoDaemon),
        Some(held) if held.fleet.0 != fleet_bytes(fleet) => Some(Standing::Outside),
        Some(_) => None,
    }
}

/// A fleet id's bytes from its hex; zeros for one that is not.
fn fleet_bytes(fleet: &str) -> [u8; 32] {
    sync::fleet(fleet).map(|id| id.0).unwrap_or_default()
}

async fn daemon(client: &Client, ask: Ask) -> Result<Answer, Error> {
    super::flows::daemon(client, ask).await
}
