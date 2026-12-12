use super::*;
use crate::{Host, Message, SNAPSHOT_SPACING, Usage};
use std::{collections::HashSet, time::Instant};

fn poll(usage: &mut Usage, now: Instant) -> bool {
    let config = UsageConfig {
        show: true,
        ..UsageConfig::default()
    };
    // In the background: a boundary read must not wait for focus.
    usage.poll(None, &config, &HashSet::new(), 0, false, now)
}

#[test]
fn answers_are_kept_for_the_ledger_until_taken() {
    let now = Instant::now();
    let claude = provider("claude");
    let mut usage = Usage::default();
    begin(&mut usage, &Host::Local, now);
    usage.apply(
        Message::Reading(Host::Local, claude, Ok(report(claude, 20.))),
        now,
    );
    usage.apply(
        Message::Reading(Host::Local, claude, Err(Error::RateLimited)),
        now,
    );
    let fresh = usage.take_fresh();
    assert_eq!(fresh.len(), 1, "only answers are kept, not failures");
    assert_eq!(fresh[0].host, Host::Local);
    assert_eq!(fresh[0].report, report(claude, 20.));
    assert!(usage.take_fresh().is_empty());

    for _ in 0..super::super::FRESH_LIMIT + 5 {
        usage.apply(
            Message::Reading(Host::Local, claude, Ok(report(claude, 1.))),
            now,
        );
    }
    assert_eq!(usage.take_fresh().len(), super::super::FRESH_LIMIT);

    begin(&mut usage, &Host::Demo, now);
    usage.apply(
        Message::Reading(Host::Demo, claude, Ok(report(claude, 1.))),
        now,
    );
    assert!(usage.take_fresh().is_empty(), "demo numbers are made up");
}

#[test]
fn a_boundary_read_waits_for_the_spacing_then_runs_in_the_background() {
    let now = Instant::now();
    let mut usage = Usage::default();
    begin(&mut usage, &Host::Demo, now);
    usage.apply(Message::Done(Host::Demo, Ok(())), now);
    usage.host = None;

    usage.snapshot(Host::Demo, now + Duration::from_secs(1));
    assert!(!poll(&mut usage, now + Duration::from_secs(2)));
    assert!(
        !usage.busy_host(&Host::Demo),
        "too soon after the last read"
    );

    let due = now + SNAPSHOT_SPACING;
    assert!(poll(&mut usage, due));
    assert!(usage.busy_host(&Host::Demo), "read while inactive");
    assert!(usage.snapshot.is_none());
}

#[test]
fn a_rate_limited_host_skips_the_boundary_read() {
    let now = Instant::now();
    let claude = provider("claude");
    let mut usage = Usage::default();
    begin(&mut usage, &Host::Demo, now);
    usage.apply(
        Message::Reading(Host::Demo, claude, Err(Error::RateLimited)),
        now,
    );
    usage.apply(Message::Done(Host::Demo, Ok(())), now);
    usage.host = None;

    usage.snapshot(Host::Demo, now);
    let later = now + SNAPSHOT_SPACING;
    assert!(!poll(&mut usage, later));
    assert!(!usage.busy_host(&Host::Demo));
    assert!(usage.snapshot.is_none(), "dropped, not retried at once");
}

#[test]
fn the_earliest_boundary_read_wins_and_hiding_usage_drops_it() {
    let now = Instant::now();
    let mut usage = Usage::default();
    usage.snapshot(Host::Local, now + Duration::from_secs(60));
    usage.snapshot(Host::Local, now);
    assert_eq!(usage.snapshot, Some((Host::Local, now)));
    usage.poll(
        None,
        &UsageConfig {
            show: false,
            ..UsageConfig::default()
        },
        &HashSet::new(),
        0,
        false,
        now,
    );
    assert!(usage.snapshot.is_none());
}

#[test]
fn a_boundary_read_runs_again_once_the_rate_limit_wait_is_over() {
    let now = Instant::now();
    let claude = provider("claude");
    let mut usage = Usage::default();
    begin(&mut usage, &Host::Demo, now);
    usage.apply(
        Message::Reading(Host::Demo, claude, Err(Error::RateLimited)),
        now,
    );
    usage.apply(Message::Done(Host::Demo, Ok(())), now);
    usage.host = None;

    let waited = now + super::super::RATE_LIMITED;
    usage.snapshot(Host::Demo, waited);
    assert!(
        poll(&mut usage, waited),
        "read while still in the background"
    );
    assert!(usage.busy_host(&Host::Demo));
}

#[test]
fn limits_sharing_a_message_keep_apart_by_their_arguments() {
    use crate::Text;
    let video = Text::message("usage-minimax-daily").arg("service", Text::service("video"));
    let speech = Text::message("usage-minimax-daily").arg("service", Text::service("speech"));
    assert_eq!(video.key(), "usage-minimax-daily(service=video)");
    assert_ne!(video.key(), speech.key());
    assert_eq!(
        Text::message("usage-abacus-credits").key(),
        "usage-abacus-credits"
    );
    assert_eq!(Text::service("Opus").key(), "Opus");
    let counted = Text::message("usage-aixy-budget-left")
        .arg("spent", Text::service("$3"))
        .arg("limit", 10.)
        .arg("left", 7.);
    assert_eq!(
        counted.key(),
        "usage-aixy-budget-left(left=7,limit=10,spent=$3)",
        "arguments in a stable order"
    );
}
