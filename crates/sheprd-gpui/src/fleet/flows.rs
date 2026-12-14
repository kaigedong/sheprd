//! What Sheprd does with another machine: syncs the log with it, invites
//! it to join, or shares it as a host. Each asks this computer's daemon
//! for its part and runs the machine's part over SSH on the background
//! executor.

mod actions;

#[cfg(test)]
pub(crate) use self::actions::bundle_removed_host;
pub(crate) use self::actions::{InviteCheck, invite, invite_all, scrub, share, should_auto_invite};
use self::actions::{InviteOutcome, invite_one};

use super::{Error, Fleet, Machine, Standing, remote};
use crate::remote::Supervisor;
use gpui::{App, BackgroundExecutor};
use sheprd_client::ConnectTarget;
use sheprd_remote_control::control::{
    Request, Response,
    fleet::{
        HostKind, saved,
        sync::{self, Answer, Applied, Apply, Ask},
    },
};
use std::{sync::atomic::AtomicBool, time::Instant};

/// Asks this computer's daemon `ask` and waits for its fleet answer.
pub(super) async fn daemon(
    client: &crate::remote::supervisor::Client,
    ask: Ask,
) -> Result<Answer, Error> {
    match client.request(Request::Fleet(Box::new(ask))).await {
        Ok(Response::Fleet(answer)) => Ok(*answer),
        Ok(Response::Error { message, .. }) => Err(Error::Daemon(message)),
        Ok(_) => Err(Error::Daemon(String::new())),
        // The control client turns a refusal into an error of its own:
        // the daemon's reason is what the person needs, not "could not
        // reach" a daemon that answered.
        Err(sheprd_remote_control::control::Error::Daemon { message, .. }) => {
            Err(Error::Daemon(message))
        }
        Err(error) => Err(Error::Request(error)),
    }
}

pub(super) async fn applied(
    client: &crate::remote::supervisor::Client,
    apply: Apply,
) -> Result<Applied, Error> {
    match daemon(client, Ask::Apply(apply)).await? {
        Answer::Applied(applied) => Ok(applied),
        _ => Err(Error::Daemon(String::new())),
    }
}

/// The most parts a log is carried in: the largest log a daemon keeps,
/// one answer at a time, and one more.
pub(super) const MAX_PARTS: usize = saved::MAX_SAVED.div_ceil(sync::MAX_ANSWER_BYTES) + 1;
/// The most paginated rounds one background `flows::sync` exchange takes in
/// each direction (32 * 256 KiB = 8 MiB per exchange), bounding work against
/// a hostile or stalled peer while letting larger catch-ups resume next tick.
const MAX_SYNC_ROUNDS: usize = 32;

/// What a probed machine answered when asked for its fleet with a nonce.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Asked {
    /// Answered for our fleet and proved with its CA to be one of our hosts
    /// (live or removed).
    Fleet(Box<Applied>, String),
    /// Answered with no fleet yet, and proved with its CA to be one of our
    /// live hosts (never a removed one): its initial handover never landed.
    MissingLog(String),
    /// Answered with no fleet, and proved with its CA to be one of our
    /// removed hosts: never handed the log and never auto-invited.
    Removed(String),
    /// Answered for our fleet without proving to be one of our hosts.
    Unproven,
}

/// Classifies a machine's `fleet apply` probe answer `theirs` against
/// `nonce`, our `fleet`, our `live_hosts`, `removed` hosts (for `hand_removal`),
/// and `removed_members` (tombstoned members' host ids, which are never
/// handed the log or auto-invited).
fn classify_answer(
    theirs: Applied,
    nonce: &str,
    fleet: &str,
    live_hosts: &[String],
    removed: &[String],
    removed_members: &[String],
) -> Result<Asked, Error> {
    classify_answer_with(
        theirs,
        nonce,
        fleet,
        live_hosts,
        removed,
        removed_members,
        sync::proven_host,
    )
}

pub(super) fn classify_answer_with(
    theirs: Applied,
    nonce: &str,
    fleet: &str,
    live_hosts: &[String],
    removed: &[String],
    removed_members: &[String],
    prove: impl Fn(&Applied, &str, &[String]) -> Option<String>,
) -> Result<Asked, Error> {
    if theirs.fleet == fleet {
        let host = prove(&theirs, nonce, live_hosts).or_else(|| prove(&theirs, nonce, removed));
        return Ok(match host {
            Some(host) => Asked::Fleet(Box::new(theirs), host),
            None => Asked::Unproven,
        });
    }
    if theirs.fleet.is_empty() {
        if let Some(host) = prove(&theirs, nonce, live_hosts) {
            return Ok(Asked::MissingLog(host));
        }
        if let Some(host) =
            prove(&theirs, nonce, removed).or_else(|| prove(&theirs, nonce, removed_members))
        {
            return Ok(Asked::Removed(host));
        }
        return Err(Error::NotInFleet);
    }
    Err(Error::OtherFleet)
}

/// Asks `target` for what this computer lacks, from `heads`, naming no
/// fleet and with a fresh nonce: [`Asked::Fleet`] when it answers for
/// `fleet` and proves to be one of `live_hosts` or `removed`;
/// [`Asked::MissingLog`] when it holds no fleet yet and proves to be one of
/// `live_hosts`; [`Asked::Removed`] when it holds no fleet and proves to be
/// one of `removed` or `removed_members`; [`Asked::Unproven`] or
/// [`Error::NotInFleet`] otherwise, which learns nothing; and
/// [`Error::OtherFleet`] for another fleet.
async fn ask_proven(
    executor: &BackgroundExecutor,
    target: &ConnectTarget,
    heads: Vec<String>,
    fleet: &str,
    live_hosts: &[String],
    removed: &[String],
    removed_members: &[String],
) -> Result<Asked, Error> {
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let ask = Apply {
        fleet: None,
        heads,
        nonce: Some(nonce.clone()),
        ..Apply::default()
    };
    let target = target.clone();
    let theirs = executor
        .spawn(async move { remote::apply(&target, &ask, &AtomicBool::new(false)) })
        .await?;
    classify_answer(theirs, &nonce, fleet, live_hosts, removed, removed_members)
}

/// Hands this computer's whole log to `target`, which is in no fleet yet,
/// one answer at a time: the machine keeps the history as far as it
/// arrived, granting nothing, and answers its heads, from which this
/// computer's daemon says what comes next. It joins once the history
/// admits it, or shares it as a host, which the last part holds.
pub(super) async fn hand_over(
    client: &crate::remote::supervisor::Client,
    executor: &BackgroundExecutor,
    target: &ConnectTarget,
    fleet: &str,
    peer: Option<&str>,
) -> Result<(), Error> {
    hand_over_with(client, executor, target, fleet, peer, false)
        .await
        .map(|_| ())
}

/// Classifies a follow-up `ask_proven` result inside an already-authenticated
/// fleet sync (`proven` already proved its CA on the initial probe).
///
/// Transient remote failures (such as `Error::NoProgram`, which `remote::run`
/// returns when the remote CLI exits non-zero or times out with empty stdout)
/// stay `Err` (`Standing::Failed`, retried soon) rather than downgrading a
/// proven fleet member to `Standing::Outside`.
pub(super) fn follow_up_asked(
    result: Result<Asked, Error>,
    proven: &str,
) -> Result<Result<Applied, Standing>, Error> {
    match result {
        Ok(Asked::Fleet(next, again)) if again == proven => Ok(Ok(*next)),
        Ok(Asked::Fleet(_, _)) | Ok(Asked::MissingLog(_)) | Err(Error::NotInFleet) => {
            Ok(Err(Standing::Outside))
        }
        Ok(Asked::Removed(_)) => Ok(Err(Standing::Removed)),
        Err(Error::OtherFleet) => Ok(Err(Standing::Elsewhere)),
        Ok(Asked::Unproven) => Err(Error::Unexpected),
        Err(error) => Err(error),
    }
}

/// Hands this computer's whole log to `target` one answer at a time,
/// enforcing `peer` on every local export when named (so the daemon stops
/// exporting if that host is removed mid-handover), and setting `rejoin`
/// only for an explicit host share. Returns the remote's heads and this
/// computer's heads when handover finishes.
async fn hand_over_with(
    client: &crate::remote::supervisor::Client,
    executor: &BackgroundExecutor,
    target: &ConnectTarget,
    fleet: &str,
    peer: Option<&str>,
    rejoin: bool,
) -> Result<(Vec<String>, Vec<String>), Error> {
    let mut frontier = sync::Frontier::default();
    let mut theirs = Vec::new();
    for _ in 0..MAX_PARTS {
        let part = applied(
            client,
            Apply {
                fleet: Some(fleet.to_owned()),
                heads: frontier.heads(),
                peer: peer.map(str::to_owned),
                ..Apply::default()
            },
        )
        .await?;
        let ours = part.heads.clone();
        if part.ops.is_empty() && part.checkpoint.is_none() {
            return Ok((
                if theirs.is_empty() {
                    ours.clone()
                } else {
                    theirs
                },
                ours,
            ));
        }
        let more = part.more;
        let cp_progressed = sync::Frontier::summarize_checkpoint(part.checkpoint.as_deref())
            .is_some_and(|id| frontier.advance_checkpoint(id));
        let progressed = frontier.advance(&part.ops) || cp_progressed;
        let send = Apply {
            fleet: Some(fleet.to_owned()),
            heads: part.heads,
            ops: part.ops,
            checkpoint: part.checkpoint,
            rejoin,
            ..Apply::default()
        };
        let target = target.clone();
        theirs = executor
            .spawn(async move { remote::apply(&target, &send, &AtomicBool::new(false)) })
            .await?
            .heads;
        frontier.merge_hex(&theirs);
        if !more || !progressed {
            return Ok((theirs, ours));
        }
    }
    Err(Error::TooLarge)
}

/// Hands `host`, which the fleet removed and whose heads are `heads`, its
/// removal and that removal's ancestors it lacks, and nothing else: no
/// operation made after or beside it. Done once the host holds them
/// ([`Standing::Removed`]): it is not synced again.
async fn hand_removal(
    client: &crate::remote::supervisor::Client,
    executor: &BackgroundExecutor,
    target: &ConnectTarget,
    fleet: &str,
    host: &str,
    mut heads: Vec<String>,
) -> Result<Standing, Error> {
    let mut frontier = sync::Frontier::from_hex(&heads);
    let mut ask_heads = frontier.heads();
    let mut verifying = false;
    for _ in 0..MAX_PARTS {
        let ask = Ask::RemovalFor {
            host: host.to_owned(),
            heads: ask_heads,
        };
        let Answer::Applied(part) = daemon(client, ask).await? else {
            return Err(Error::Daemon(String::new()));
        };
        if part.ops.is_empty() {
            return Ok(Standing::Removed);
        }
        if verifying {
            // The host returned heads that still do not cover the removal
            // after receiving the final chunk.
            return Err(Error::TooLarge);
        }
        let more = part.more;
        let progressed = frontier.advance(&part.ops);
        // Cover both the host's prior heads and the page we are pushing so its
        // `sync::answer` does not echo the pushed page straight back.
        let send = Apply {
            fleet: Some(fleet.to_owned()),
            heads: frontier.heads(),
            ops: part.ops,
            ..Apply::default()
        };
        let target = target.clone();
        heads = executor
            .spawn(async move { remote::apply(&target, &send, &AtomicBool::new(false)) })
            .await?
            .heads;
        frontier.merge_hex(&heads);
        if more {
            if !progressed {
                return Err(Error::TooLarge);
            }
            ask_heads = frontier.heads();
        } else {
            // Confirm on the next check that the host's own returned heads
            // actually include the removal before marking it Removed.
            verifying = true;
            ask_heads = sync::bound_heads(&heads);
        }
    }
    Err(Error::TooLarge)
}

/// Syncs `machine` with this computer's fleet `fleet`:
///
/// 1. asks the machine for what this computer lacks, naming no fleet,
///    sending only this computer's heads and a nonce it must sign with
///    its certificate authority: a machine that is not one of the fleet's
///    hosts learns nothing and gets nothing;
/// 2. hands what it answered to this computer's daemon, which says what
///    the machine lacks, asking again while the machine has more;
/// 3. sends the machine that, one answer at a time.
///
/// When `auto_merge` is set and this computer is a live member, a newly
/// reached SSH machine in no fleet that was not removed from this fleet
/// merges automatically: a machine running Sheprd is invited as a member,
/// and a plain SSH machine without a relay agent is shared as a plain host.
pub(super) fn sync(cx: &mut App, id: String, machine: Machine, fleet: String, auto_merge: bool) {
    let Some(client) = Supervisor::client(cx) else {
        return;
    };
    // The host this machine last proved to be, if any: one the fleet
    // removed that now answers as an outsider has forgotten the fleet.
    let mut was = None;
    let mut resume: Option<(String, Vec<String>)> = None;
    Fleet::set_link(cx, &id, |link| {
        link.running = true;
        link.last = Some(Instant::now());
        was = link.host.clone();
        resume = link.pull_resume.clone();
    });
    let executor = cx.background_executor().clone();
    cx.spawn(async move |cx| {
        let mut proven_as = None;
        let mut next_resume: Option<(String, Vec<String>)> = None;
        let mut pull_done = false;
        let outcome = async {
            let view = match daemon(&client, Ask::Status).await? {
                Answer::Status {
                    view: Some(view), ..
                } if view.fleet == fleet => view,
                _ => return Ok((Standing::Outside, Vec::new(), Vec::new())),
            };
            // Hosts that sign with a certificate authority: computers in
            // the fleet and Sheprd hosts. Only one of them may prove it is
            // the machine answering.
            let live_hosts: Vec<String> = view
                .hosts
                .iter()
                .filter(|host| host.kind != HostKind::Agent)
                .map(|host| host.id.clone())
                .collect();
            // A host the fleet removed still proves itself, so it is
            // handed its removal, and nothing else. Auto-merge runs only
            // when both removed lists (removed hosts and removed members'
            // own hosts) were read cleanly, so a removed host or member is
            // never brought back on a transient failure or older daemon.
            let (removed, known_removed) = match daemon(&client, Ask::RemovedHosts).await {
                Ok(Answer::Hosts { hosts }) => (hosts, true),
                _ => (Vec::new(), false),
            };
            let (removed_members, known_removed_members) =
                match daemon(&client, Ask::RemovedMemberHosts).await {
                    Ok(Answer::Hosts { hosts }) => (hosts, true),
                    _ => (Vec::new(), false),
                };
            let auto_merge = auto_merge && known_removed && known_removed_members;
            let removed_all: Vec<String> = removed
                .iter()
                .chain(removed_members.iter())
                .cloned()
                .collect();
            let is_member = view.members.iter().any(|member| member.id == view.me);
            let target = &machine.target;
            let mut pull_frontier = sync::Frontier::from_hex(&view.heads);
            if let Some((_, ref resume_heads)) = resume {
                pull_frontier.merge_hex(resume_heads);
            }
            let (mut theirs, proven) = match ask_proven(
                &executor,
                target,
                pull_frontier.heads(),
                &fleet,
                &live_hosts,
                &removed,
                &removed_members,
            )
            .await
            {
                // No Sheprd daemon: perhaps a plain host of this fleet, or
                // a plain SSH machine to merge automatically.
                Err(Error::NoProgram) => {
                    let can_auto_share = auto_merge
                        && is_member
                        && was.as_ref().is_none_or(|host| !removed_all.contains(host));
                    let (plain_outcome, host) = super::plain::sync(
                        &client,
                        &executor,
                        &machine,
                        &view,
                        &removed_all,
                        can_auto_share,
                    )
                    .await?;
                    match plain_outcome {
                        super::plain::SyncOutcome::Settled(standing) => {
                            // The host its agent serves: what a removal and a
                            // later share again are recognized by.
                            proven_as = host;
                            return Ok((standing, Vec::new(), view.heads.clone()));
                        }
                        super::plain::SyncOutcome::AutoShare => {
                            if !cx.update(|cx| Fleet::begin_auto_merge(cx, &id, target, &fleet)) {
                                return Ok((Standing::NoDaemon, Vec::new(), Vec::new()));
                            }
                            let shared = super::plain::share_one(
                                &client,
                                &executor,
                                &machine,
                                &view,
                                Vec::new(),
                            )
                            .await;
                            cx.update(|cx| Fleet::set_acting(cx, &id, false));
                            match shared {
                                Ok(super::plain::Shared { host, homed }) => {
                                    let notice = homed.then(|| {
                                        super::plain::homed_notice(std::slice::from_ref(&machine.label))
                                    });
                                    cx.update(|cx| Fleet::set_notice(cx, notice));
                                    proven_as = Some(host);
                                    let synced = match daemon(&client, Ask::Status).await {
                                        Ok(Answer::Status {
                                            view: Some(updated),
                                            ..
                                        }) => updated.heads,
                                        _ => view.heads.clone(),
                                    };
                                    return Ok((Standing::Agent, Vec::new(), synced));
                                }
                                Err(error) => {
                                    tracing::warn!(
                                        %error,
                                        machine = %machine.label,
                                        "Could not automatically share plain host with the fleet"
                                    );
                                    return Ok((Standing::NoDaemon, Vec::new(), Vec::new()));
                                }
                            }
                        }
                    }
                }
                // Live host of our fleet that holds no log yet (e.g. its
                // initial Bluetooth or SSH handover was cut off): hand the
                // log over now, naming `proven` as `peer` on every local
                // export so removal mid-handover stops exporting at once.
                // A host that explicitly scrubbed the fleet refuses the
                // handover and falls through as Outside.
                Ok(Asked::MissingLog(proven)) => {
                    match hand_over_with(&client, &executor, target, &fleet, Some(&proven), false)
                        .await
                    {
                        Ok(_) => {
                            if let Ok(Asked::Fleet(after, again)) = ask_proven(
                                &executor,
                                target,
                                view.heads.clone(),
                                &fleet,
                                &live_hosts,
                                &removed,
                                &removed_members,
                            )
                            .await
                                && again == proven
                            {
                                proven_as = Some(proven);
                                return Ok((Standing::Member, after.heads, view.heads.clone()));
                            }
                        }
                        Err(Error::NoProgram) => {}
                        Err(error) => return Err(error),
                    }
                    let (plain_outcome, host) = super::plain::sync(
                        &client,
                        &executor,
                        &machine,
                        &view,
                        &removed_all,
                        false,
                    )
                    .await?;
                    let super::plain::SyncOutcome::Settled(standing) = plain_outcome else {
                        return Ok((Standing::Outside, Vec::new(), view.heads.clone()));
                    };
                    proven_as = host;
                    return Ok((beside_daemon(standing), Vec::new(), view.heads.clone()));
                }
                // Removed host or member that already forgot the fleet: never
                // handed the log and never auto-invited.
                Ok(Asked::Removed(proven)) => {
                    proven_as = Some(proven);
                    return Ok((Standing::Removed, Vec::new(), Vec::new()));
                }
                // Sheprd in no fleet: keep its plain-host agent if it is
                // already one of ours; otherwise automatically invite it
                // as a member when eligible.
                Err(Error::NotInFleet) => {
                    let (plain_outcome, host) = super::plain::sync(
                        &client,
                        &executor,
                        &machine,
                        &view,
                        &removed_all,
                        false,
                    )
                    .await?;
                    let standing = match plain_outcome {
                        super::plain::SyncOutcome::Settled(standing) => beside_daemon(standing),
                        super::plain::SyncOutcome::AutoShare => Standing::Outside,
                    };
                    if matches!(standing, Standing::Agent | Standing::Removed) {
                        proven_as = host;
                        return Ok((standing, Vec::new(), view.heads.clone()));
                    }
                    if let Some(removed_host) = was
                        .as_deref()
                        .filter(|host| removed_all.iter().any(|gone| gone == host))
                    {
                        proven_as = Some(removed_host.to_owned());
                        return Ok((Standing::Removed, Vec::new(), Vec::new()));
                    }
                    if auto_merge {
                        let known = match super::plain::strict_target(target) {
                            Ok(ssh_target) => executor
                                .spawn(async move { super::plain::known_keys(&ssh_target) })
                                .await
                                .inspect_err(|error| {
                                    tracing::debug!(
                                        %error,
                                        machine = %machine.label,
                                        "Skipping automatic invite because known host keys could not be read"
                                    );
                                })
                                .ok(),
                            Err(_) => None,
                        };
                        if let Some(known) = known {
                            match should_auto_invite(
                                &view,
                                auto_merge,
                                target,
                                was.as_deref(),
                                &known,
                                &removed_all,
                            ) {
                                InviteCheck::Removed(removed_host) => {
                                    proven_as = Some(removed_host);
                                    return Ok((Standing::Removed, Vec::new(), Vec::new()));
                                }
                                InviteCheck::Invite => {
                                    if cx.update(|cx| {
                                        Fleet::begin_auto_merge(cx, &id, target, &fleet)
                                    }) {
                                        let invited = invite_one(
                                            &client,
                                            &executor,
                                            &machine,
                                            &fleet,
                                            true,
                                            &removed_all,
                                        )
                                        .await;
                                        cx.update(|cx| Fleet::set_acting(cx, &id, false));
                                        match invited {
                                            Ok(InviteOutcome::Invited {
                                                peer,
                                                theirs: theirs_heads,
                                                ours: ours_heads,
                                            }) => {
                                                proven_as = peer;
                                                return Ok((
                                                    Standing::Member,
                                                    theirs_heads,
                                                    ours_heads,
                                                ));
                                            }
                                            Ok(InviteOutcome::Removed(removed_host)) => {
                                                proven_as = Some(removed_host);
                                                return Ok((
                                                    Standing::Removed,
                                                    Vec::new(),
                                                    Vec::new(),
                                                ));
                                            }
                                            Err(error) => {
                                                tracing::warn!(
                                                    %error,
                                                    machine = %machine.label,
                                                    "Could not automatically invite computer to the fleet"
                                                );
                                                return Ok((
                                                    Standing::Outside,
                                                    Vec::new(),
                                                    Vec::new(),
                                                ));
                                            }
                                        }
                                    }
                                }
                                InviteCheck::Skip => {}
                            }
                        }
                    }
                    proven_as = host;
                    return Ok((standing, Vec::new(), view.heads.clone()));
                }
                // A host or member the fleet removed that is in another fleet
                // now has forgotten this one.
                Err(Error::OtherFleet) => {
                    let standing = if was.as_ref().is_some_and(|host| removed_all.contains(host)) {
                        Standing::Removed
                    } else {
                        Standing::Elsewhere
                    };
                    return Ok((standing, Vec::new(), Vec::new()));
                }
                Ok(Asked::Unproven) => {
                    let standing = if was.as_ref().is_some_and(|host| removed_all.contains(host)) {
                        Standing::Removed
                    } else {
                        Standing::Outside
                    };
                    return Ok((standing, Vec::new(), Vec::new()));
                }
                Ok(Asked::Fleet(theirs, proven)) => (*theirs, proven),
                Err(error) => return Err(error),
            };
            proven_as = Some(proven.clone());
            if removed.contains(&proven) {
                let standing =
                    hand_removal(&client, &executor, target, &fleet, &proven, theirs.heads).await?;
                return Ok((standing, Vec::new(), Vec::new()));
            }
            if resume.as_ref().is_some_and(|(host, _)| host != &proven) {
                pull_frontier = sync::Frontier::from_hex(&view.heads);
                let fresh = match follow_up_asked(
                    ask_proven(
                        &executor,
                        target,
                        pull_frontier.heads(),
                        &fleet,
                        &live_hosts,
                        &removed,
                        &removed_members,
                    )
                    .await,
                    &proven,
                )? {
                    Ok(fresh) => fresh,
                    Err(standing) => return Ok((standing, Vec::new(), Vec::new())),
                };
                theirs = fresh;
            }
            let mut ours;
            let mut parts = 1;
            loop {
                let page = sync::Frontier::summarize(&theirs.ops);
                let cp_id = sync::Frontier::summarize_checkpoint(theirs.checkpoint.as_deref());
                let more = theirs.more;
                let final_round = !more || parts >= MAX_SYNC_ROUNDS;
                // Only ask our daemon to export what the peer lacks on the
                // final pull round; intermediate rounds pass our bounded
                // verified frontier so the daemon does not serialize 256 KiB
                // of ops we discard.
                let export_for = if final_round {
                    sync::bound_heads(&theirs.heads)
                } else {
                    pull_frontier.heads()
                };
                // Named, so the daemon exports nothing should the host be
                // removed meanwhile.
                ours = applied(
                    &client,
                    Apply {
                        fleet: Some(fleet.clone()),
                        heads: export_for,
                        ops: std::mem::take(&mut theirs.ops),
                        checkpoint: theirs.checkpoint.take(),
                        peer: Some(proven.clone()),
                        ..Apply::default()
                    },
                )
                .await?;
                // Only advance the frontier when every refusal was a verified
                // capacity refusal (`Error::Full` on a full log): forged or
                // invalid ops must neither add heads nor count as progress,
                // while a full log still advances to receive later removals.
                if ours.unverified_refused() > 0 {
                    if more {
                        return Err(Error::Unexpected);
                    }
                    pull_done = true;
                    break;
                }
                let cp_progressed = cp_id.is_some_and(|id| pull_frontier.advance_checkpoint(id));
                let progressed = pull_frontier.advance_summary(&page) || cp_progressed;
                pull_frontier.merge_hex(&ours.heads);
                if !more {
                    pull_done = true;
                    break;
                }
                if !progressed {
                    return Err(Error::Unexpected);
                }
                next_resume = Some((proven.clone(), pull_frontier.heads()));
                if parts >= MAX_SYNC_ROUNDS {
                    return Err(Error::TooLarge);
                }
                parts += 1;
                let next = match follow_up_asked(
                    ask_proven(
                        &executor,
                        target,
                        pull_frontier.heads(),
                        &fleet,
                        &live_hosts,
                        &removed,
                        &removed_members,
                    )
                    .await,
                    &proven,
                )? {
                    Ok(next) => next,
                    Err(standing) => return Ok((standing, Vec::new(), Vec::new())),
                };
                theirs = next;
            }
            let mut heads = theirs.heads;
            let mut push_frontier = sync::Frontier::from_hex(&heads);
            for round in 0..MAX_SYNC_ROUNDS {
                if ours.ops.is_empty() && ours.checkpoint.is_none() {
                    break;
                }
                let more = ours.more;
                let cp_progressed = sync::Frontier::summarize_checkpoint(ours.checkpoint.as_deref())
                    .is_some_and(|id| push_frontier.advance_checkpoint(id));
                let progressed = push_frontier.advance(&ours.ops) || cp_progressed;
                // Cover both the peer's prior heads and the page we are
                // pushing so the peer's `sync::answer` does not echo the
                // pushed page straight back.
                let send = Apply {
                    fleet: Some(fleet.clone()),
                    heads: push_frontier.heads(),
                    ops: ours.ops,
                    checkpoint: ours.checkpoint,
                    ..Apply::default()
                };
                let target = target.clone();
                heads = executor
                    .spawn(async move { remote::apply(&target, &send, &AtomicBool::new(false)) })
                    .await?
                    .heads;
                push_frontier.merge_hex(&heads);
                if !more || !progressed {
                    break;
                }
                if round + 1 >= MAX_SYNC_ROUNDS {
                    return Err(Error::TooLarge);
                }
                ours = applied(
                    &client,
                    Apply {
                        fleet: Some(fleet.clone()),
                        heads: push_frontier.heads(),
                        peer: Some(proven.clone()),
                        ..Apply::default()
                    },
                )
                .await?;
            }
            // A shared Sheprd host is no member and cannot publish its own
            // record when its relays move: this computer carries it.
            let shared = view
                .hosts
                .iter()
                .any(|host| host.id == proven && host.kind == HostKind::Sheprd);
            if shared {
                let target = target.clone();
                let seen = executor
                    .spawn(async move { remote::intro(&target, &AtomicBool::new(false)) })
                    .await;
                let carried = match seen {
                    Ok(intro) => daemon(&client, Ask::Seen { intro }).await.map(drop),
                    Err(error) => Err(error),
                };
                // The log itself synced: a record not carried now is
                // tried again on the next sync.
                if let Err(error) = carried {
                    tracing::debug!(%error, "Could not carry a shared host's record");
                }
            }
            Ok::<_, Error>((Standing::Member, heads, ours.heads))
        }
        .await;
        cx.update(|cx| {
            match outcome {
                Ok((standing, heads, synced)) => {
                    if matches!(
                        standing,
                        Standing::Member
                            | Standing::Agent
                            | Standing::Elsewhere
                            | Standing::Removed
                            | Standing::Unchecked
                    ) {
                        Fleet::clear_merge_approval(cx, &machine.target);
                    }
                    Fleet::set_link(cx, &id, |link| {
                        link.settle(standing, heads, synced, proven_as);
                    });
                }
                Err(error) => {
                    tracing::debug!(%error, "Could not sync the fleet with a machine");
                    Fleet::set_link(cx, &id, |link| {
                        link.fail();
                        link.retry_merge = false;
                        if pull_done || matches!(error, Error::Unexpected) {
                            link.pull_resume = None;
                        } else if let Some(resume_state) = next_resume {
                            link.pull_resume = Some(resume_state);
                        }
                    });
                }
            }
            Fleet::refresh(cx);
            // A slot freed (`pace::MAX_RUNNING`), or a machine whose merge
            // was retried is due again.
            Fleet::tick(cx);
        });
    })
    .detach();
}

/// Where a machine whose Sheprd is in no fleet stands, given what the
/// plain host sync found of its relay agent: a plain host of this fleet,
/// or one the fleet removed, stays one; any other is a computer to invite.
pub(crate) fn beside_daemon(plain: Standing) -> Standing {
    match plain {
        Standing::Agent | Standing::Removed => plain,
        _ => Standing::Outside,
    }
}
