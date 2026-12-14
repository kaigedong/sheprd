//! Turns chat changes into push notifications for every device that asked
//! for them. It keeps its own copy of each transcript, stepped with the
//! shared reducer, so a trigger sees the state before each change. Agents
//! in plain terminals have no transcript: their settled status changes,
//! read from the layout every tick, alert instead. A
//! device the native app registered for alerts gets them sealed through
//! the push relay; any other, or one whose push failed, gets Web Push where
//! it subscribed (the native app never does), which is blocking HTTPS on
//! the blocking pool. A push service that says a token, handle, or subscription
//! is gone drops it from the device. While Sheprd marks a device near
//! (presence), its alerts are held and go out when the owner leaves. A
//! terminal agent's finish says what the agent did, read off its screen
//! away from this loop ([`recap`]).

use crate::{
    apns::{self, Recipient, Registration, Sent, alert::Sealed},
    control::DeviceId,
    hub::Event,
    hub::Layout,
    push::{
        Chat, Delivery, Hold, Kind, Notification, Outcome, Privacy, SeenAgent, Subscription,
        TerminalAgents, Throttle, TurnPull, decide, decide_terminal,
    },
    web::{State, now_ms},
};
use sheprd_chat_protocol::{Cursor, Transcript};
use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
    time::Duration,
};
use tokio::sync::{broadcast::error::RecvError, mpsc};

/// How often held-back notifications are checked.
const TICK: Duration = Duration::from_secs(1);

pub(super) async fn run(state: Arc<State>) {
    if state.push.is_none() && state.apns.is_off() {
        return;
    }
    let mut live = super::live::LiveActivities::default();
    let mut events = state.hub.subscribe_all();
    let mut transcripts: HashMap<String, Base> = HashMap::new();
    let mut throttles: HashMap<DeviceId, Throttle> = HashMap::new();
    let mut outbox = Outbox::default();
    let mut holds: HashMap<DeviceId, Hold> = HashMap::new();
    let mut needing = BTreeSet::new();
    let mut terminals = TerminalAgents::default();
    let (told, mut finishes) = mpsc::unbounded_channel::<Notification>();
    let mut ticker = tokio::time::interval(TICK);
    let mut pulls = state.pull_requests.subscribe();
    let mut ready = crate::push::ReadyPulls::default();
    ready.update(&pulls.borrow_and_update(), state.privacy);
    let mut signing = state.signing.notices();
    loop {
        tokio::select! {
            changed = pulls.changed() => {
                if changed.is_err() { return; }
                let alerts = ready.update(&pulls.borrow_and_update(), state.privacy);
                for alert in alerts {
                    offer(&state, &mut throttles, &mut holds, &mut outbox, alert);
                }
            }
            // Past the throttle and presence: a commit waits minutes only,
            // and the device is the one place to answer it.
            notice = signing.recv() => if let Ok(notice) = notice {
                for device in notice.devices {
                    outbox.send(&state, device, notice.notification.clone());
                }
            },
            event = events.recv() => match event {
                Ok((pane, Event::Reset { transcript, cursor })) => {
                    live.snapshot(&state, &pane, &transcript);
                    // A fresh copy of the same chat: its turn may go on.
                    let pull = transcripts
                        .remove(&pane)
                        .map(|base| base.pull.carried(&base.transcript, &transcript))
                        .unwrap_or_default();
                    transcripts.insert(pane, Base {
                        transcript: Transcript::clone(&transcript),
                        cursor: Some(cursor),
                        pull,
                    });
                }
                Ok((pane, Event::Change { change, cursor })) => {
                    if !transcripts.contains_key(&pane) {
                        let Some(link) = state.hub.chat(&pane) else {
                            continue;
                        };
                        let (transcript, cursor) = link.base();
                        live.snapshot(&state, &pane, &transcript);
                        transcripts.insert(pane.clone(), Base { transcript, cursor, pull: TurnPull::default() });
                    }
                    let Some(base) = transcripts.get_mut(&pane) else {
                        continue;
                    };
                    // The copy already holds this change.
                    if base.includes(cursor) {
                        continue;
                    }
                    let pr = base.pull.step(&change);
                    let before = &mut base.transcript;
                    let notification =
                        notification(&state, &pane, before, &change).map(|n| n.with_pr(pr));
                    live.change(&state, &pane, before, &change);
                    if before.apply(&change).is_err() {
                        // Rebuilt from the next Reset or change.
                        transcripts.remove(&pane);
                    } else {
                        base.cursor = Some(cursor);
                    }
                    if let Some(notification) = notification {
                        offer(&state, &mut throttles, &mut holds, &mut outbox, notification);
                    }
                }
                Ok((_, Event::Connection | Event::Summary)) => {}
                Err(RecvError::Lagged(_)) => transcripts.clear(),
                Err(RecvError::Closed) => return,
            },
            Some(finished) = finishes.recv() => {
                // Opened on a phone while Git was read: seen already.
                if state.attention().contains(&finished.pane) {
                    offer(&state, &mut throttles, &mut holds, &mut outbox, finished);
                }
            }
            _ = ticker.tick() => {
                live.tick(&state);
                let now = now_ms();
                for (notification, workspace) in terminal_changes(&state, &mut terminals, &mut live, now) {
                    match workspace {
                        Some(workspace) => recap::tell(&state, notification, workspace, told.clone()),
                        None => offer(&state, &mut throttles, &mut holds, &mut outbox, notification),
                    }
                }
                let due: Vec<(DeviceId, Notification)> = throttles
                    .iter_mut()
                    .flat_map(|(device, throttle)| {
                        throttle.due(now).into_iter().map(|n| (device.clone(), n)).collect::<Vec<_>>()
                    })
                    .collect();
                for (device, notification) in due {
                    dispatch(&state, &mut holds, &mut outbox, device, notification);
                }
                release(&state, &mut holds, &mut outbox, now);
                let was = std::mem::replace(&mut needing, state.attention());
                for notification in badge_changes(&was, &needing) {
                    offer(&state, &mut throttles, &mut holds, &mut outbox, notification);
                }
                // Forget chats that left the layout.
                let layout = state.hub.layout();
                transcripts.retain(|pane, _| layout.chat(pane).is_some());
            }
        }
    }
}

/// The notifier's copy of one chat's transcript and the stream position
/// it includes.
struct Base {
    transcript: Transcript,
    cursor: Option<Cursor>,
    /// The pull request the chat's running turn created or pushed to.
    pull: TurnPull,
}

impl Base {
    /// Whether the change that left the stream at `cursor` is in the copy.
    fn includes(&self, cursor: Cursor) -> bool {
        self.cursor
            .is_some_and(|base| base.epoch == cursor.epoch && cursor.seq <= base.seq)
    }
}

fn notification(
    state: &State,
    pane: &str,
    before: &Transcript,
    change: &sheprd_chat_protocol::Change,
) -> Option<Notification> {
    let layout = state.hub.layout();
    let (workspace, row) = layout.chat(pane)?;
    let agent = if before.agent.is_empty() {
        row.agent.as_deref().unwrap_or("The agent")
    } else {
        &before.agent
    };
    decide(
        &Chat {
            agent,
            pane,
            title: &row.title,
            workspace: &workspace.label,
        },
        before,
        change,
        state.privacy,
    )
    .map(|alert| alert.with_shortcuts(&state.shortcuts.current()))
}

/// Steps every terminal agent's status, starting, updating, or ending its
/// Live Activity, and returns the alerts the settled changes call for,
/// with the workspace when the finished screen should supply the headline.
fn terminal_changes(
    state: &Arc<State>,
    agents: &mut TerminalAgents,
    live: &mut super::live::LiveActivities,
    now: u64,
) -> Vec<(Notification, Option<String>)> {
    let layout = state.hub.layout();
    let names = agent_names(&layout);
    let seen = terminal_agents(&layout, &names);
    let moves = agents.step(seen.iter().copied(), now);
    if moves.is_empty() {
        return Vec::new();
    }
    let wanting = state.attention();
    let mut alerts = Vec::new();
    for moved in moves {
        let agent = seen.iter().find(|agent| agent.chat.pane == moved.pane);
        live.terminal(state, &moved, agent, now);
        // A finish a phone opened while it settled was seen: its clear
        // went out already, and nothing would close a later alert.
        if !wanting.contains(&moved.pane) {
            continue;
        }
        if let Some(agent) = agent
            && let Some(alert) = decide_terminal(agent, &moved, state.privacy)
        {
            let recap = alert.kind == Kind::TerminalDone && state.privacy == Privacy::Excerpt;
            alerts.push((alert, recap.then(|| agent.chat.workspace.to_owned())));
        }
    }
    alerts
}

/// Each terminal agent's display name, as `claude` shows as `Claude`.
pub(super) fn agent_names(layout: &Layout) -> HashMap<&str, String> {
    layout
        .workspaces
        .iter()
        .flat_map(|workspace| &workspace.terminals)
        .flat_map(|terminal| &terminal.agents)
        .map(|agent| {
            let name = agent.name.as_deref().map_or_else(
                || "The agent".to_owned(),
                |name| {
                    let mut chars = name.chars();
                    chars.next().map_or_else(String::new, |first| {
                        first.to_uppercase().chain(chars).collect()
                    })
                },
            );
            (agent.pane.as_str(), name)
        })
        .collect()
}

/// The agents in `layout`'s terminal tabs, one per pane: a split's panes
/// each finish or ask on their own.
pub(super) fn terminal_agents<'a>(
    layout: &'a Layout,
    names: &'a HashMap<&str, String>,
) -> Vec<SeenAgent<'a>> {
    layout
        .workspaces
        .iter()
        .flat_map(|workspace| {
            workspace.terminals.iter().flat_map(move |terminal| {
                terminal.agents.iter().map(move |agent| SeenAgent {
                    chat: Chat {
                        agent: names
                            .get(agent.pane.as_str())
                            .map_or("The agent", String::as_str),
                        pane: &agent.pane,
                        title: &terminal.label,
                        workspace: &workspace.label,
                    },
                    observable: crate::hub::observable(&agent.pane, agent.name.as_deref()),
                    status: agent.status,
                    task: agent.title.as_deref().map(task),
                })
            })
        })
        .collect()
}

/// What a terminal's title says the agent works on, without the spinner
/// or status mark an agent puts before it, which changes as it works.
fn task(title: &str) -> &str {
    title.trim_start_matches(|c: char| !c.is_alphanumeric())
}

/// Offers `notification` to every subscribed device's throttle and sends
/// what passes now.
fn offer(
    state: &Arc<State>,
    throttles: &mut HashMap<DeviceId, Throttle>,
    holds: &mut HashMap<DeviceId, Hold>,
    outbox: &mut Outbox,
    notification: Notification,
) {
    let alerted = alert_devices(state);
    let subscribed: Vec<DeviceId> = state
        .auth()
        .devices()
        .list(|_| false)
        .into_iter()
        .filter(|device| device.push || alerted.contains_key(&device.id))
        .map(|device| device.id)
        .collect();
    throttles.retain(|device, _| subscribed.contains(device));
    outbox
        .queues
        .retain(|device, _| subscribed.contains(device));
    // Keep every subscriber's queue and budget, even when this alert
    // goes only to phones that opted in.
    let now = now_ms();
    for device in subscribed {
        if notification.kind == Kind::PrReady
            && !alerted
                .get(&device)
                .is_some_and(|registration| registration.pr_ready)
        {
            continue;
        }
        if let Some(passed) = throttles
            .entry(device.clone())
            .or_default()
            .offer(notification.clone(), now)
        {
            dispatch(state, holds, outbox, device, passed);
        }
    }
}

/// Sends `notification` to `device` now, or holds it while the device is
/// near.
fn dispatch(
    state: &Arc<State>,
    holds: &mut HashMap<DeviceId, Hold>,
    outbox: &mut Outbox,
    device: DeviceId,
    notification: Notification,
) {
    let passed = if state.near().is_near(&device, now_ms()) {
        holds.entry(device.clone()).or_default().hold(notification)
    } else {
        Some(notification)
    };
    if let Some(notification) = passed {
        outbox.send(state, device, notification);
    }
}

/// Sends what was held for devices no longer near, oldest first.
fn release(
    state: &Arc<State>,
    holds: &mut HashMap<DeviceId, Hold>,
    outbox: &mut Outbox,
    now_ms: u64,
) {
    let gone: Vec<DeviceId> = {
        let mut near = state.near();
        near.forget(now_ms);
        holds
            .keys()
            .filter(|device| !near.is_near(device, now_ms))
            .cloned()
            .collect()
    };
    for device in gone {
        let Some(mut hold) = holds.remove(&device) else {
            continue;
        };
        for notification in hold.release() {
            outbox.send(state, device.clone(), notification);
        }
    }
    holds.retain(|_, hold| !hold.is_empty());
}

/// Agents wanting the user, for the app badge.
pub(super) fn waiting(state: &State) -> u32 {
    u32::try_from(state.attention().len()).unwrap_or(u32::MAX)
}

/// What tells phones the badge moved. A pane that stopped counting closes
/// its notification, whoever dealt with it; a count that only grew may have
/// no alert of its own, as a terminal's agent has none.
fn badge_changes(was: &BTreeSet<String>, now: &BTreeSet<String>) -> Vec<Notification> {
    let left: Vec<Notification> = was
        .difference(now)
        .map(|pane| Notification::cleared(pane))
        .collect();
    if left.is_empty() && was != now {
        return vec![Notification::badge()];
    }
    left
}

/// Notifications queued per device before new ones are dropped.
const OUTBOX: usize = 32;

/// One queue per device, sent in order by its own task: a question and the
/// clear that follows it share a topic, so the clear must not overtake it.
#[derive(Default)]
struct Outbox {
    queues: HashMap<DeviceId, mpsc::Sender<Notification>>,
}

impl Outbox {
    fn send(&mut self, state: &Arc<State>, device: DeviceId, notification: Notification) {
        let queue = self
            .queues
            .entry(device.clone())
            .or_insert_with(|| deliver(state.clone(), device.clone()));
        if let Err(mpsc::error::TrySendError::Closed(notification)) = queue.try_send(notification) {
            let queue = deliver(state.clone(), device.clone());
            let _ = queue.try_send(notification);
            self.queues.insert(device, queue);
        }
    }
}

/// Devices that get sealed alerts through APNs: those that registered a
/// notify key and an alert token, or handle, that this daemon's delivery
/// reaches.
fn alert_devices(state: &State) -> HashMap<DeviceId, Registration> {
    if state.apns.is_off() {
        return HashMap::new();
    }
    crate::server::live::registrations(state)
        .into_iter()
        .filter(|(_, registration)| {
            registration
                .alerts()
                .is_some_and(|(recipient, _)| state.apns.reaches(recipient))
        })
        .collect()
}

/// Starts the task that sends `device`'s notifications one at a time.
fn deliver(state: Arc<State>, device: DeviceId) -> mpsc::Sender<Notification> {
    let (queue, mut pending) = mpsc::channel(OUTBOX);
    tokio::spawn(async move {
        while let Some(notification) = pending.recv().await {
            if send_alert(&state, &device, &notification).await
                || notification.kind == Kind::PrReady
            {
                continue;
            }
            let state = state.clone();
            let device = device.clone();
            let _ = tokio::task::spawn_blocking(move || send(&state, &device, &notification)).await;
        }
    });
    queue
}

/// Sends `notification` sealed through APNs when `device` registered for
/// alerts; `false` when it did not or the push failed, so Web Push carries
/// it instead where the device subscribed. During a relay outage that is at
/// once, so the device's queue does not wait on the relay.
async fn send_alert(state: &Arc<State>, device: &DeviceId, notification: &Notification) -> bool {
    if state.apns.is_off() {
        return false;
    }
    let registration = Registration::from_stored(
        state
            .auth()
            .devices()
            .get(device)
            .and_then(|record| record.apns.as_ref()),
    );
    // The phone may have opted out or the PR merged during a desk hold.
    if notification.kind == Kind::PrReady
        && (!registration.pr_ready
            || !crate::push::ReadyPulls::current(
                &state.pull_requests.borrow(),
                &state.hub.layout(),
                notification,
            ))
    {
        return false;
    }
    let Some((recipient, key)) = registration
        .alerts()
        .filter(|(recipient, _)| state.apns.reaches(recipient))
    else {
        return false;
    };
    let (recipient, key) = (recipient.clone(), *key);
    let sealed = Sealed::new(
        notification,
        apns::computer_id(&state.fingerprint),
        waiting(state),
    );
    let sent = state
        .apns
        .alert(&recipient, &key, sealed, &notification.tag, now_ms())
        .await;
    state.pushes.record(apns::Kind::Alert, &sent, now_ms());
    if sent == Sent::Gone {
        let state = state.clone();
        let device = device.clone();
        let _ = tokio::task::spawn_blocking(move || forget(&state, &device, &recipient)).await;
    }
    sent == Sent::Delivered
}

/// Drops `token` from `device`'s registration after APNs or the relay
/// called it gone. Blocking.
pub(crate) fn forget(state: &State, device: &DeviceId, token: &Recipient) {
    let mut auth = state.auth();
    let devices = auth.devices_mut();
    let mut registration =
        Registration::from_stored(devices.get(device).and_then(|record| record.apns.as_ref()));
    if registration.forget(token)
        && let Ok(value) = registration.to_stored()
    {
        let _ = devices.set_apns(device, value);
    }
}

/// Sends one notification. Blocking.
fn send(state: &State, device: &DeviceId, notification: &Notification) {
    let Some(sender) = &state.push else {
        return;
    };
    let subscription = state
        .auth()
        .devices()
        .get(device)
        .and_then(|record| record.push.clone())
        .and_then(|value| serde_json::from_value::<Subscription>(value).ok());
    let Some(subscription) = subscription else {
        return;
    };
    let message = notification.message(waiting(state));
    let delivery = Delivery::for_notification(notification, &apns::computer_id(&state.fingerprint));
    if let Ok(Outcome::Gone) = sender.send(&subscription, &message, &delivery) {
        let _ = state.auth().devices_mut().set_push(device, None);
    }
}

mod recap;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
