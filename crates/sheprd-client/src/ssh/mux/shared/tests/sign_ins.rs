use super::*;
use crate::ssh::mux::{
    Wait,
    shared::signin::{Budget, SIGN_INS},
};

#[test]
fn many_hosts_sign_in_a_few_at_a_time() {
    // Each login marks itself signing in, notes how many were at once, and
    // takes a moment, as a key waiting for a touch does.
    let (registry, fixture) = fake(
        "sign-ins",
        r#"mark="$(dirname "$pid")/signing.$$"
: > "$mark"
ls "$(dirname "$pid")" | grep -c '^signing\.' >> "$(dirname "$pid")/peaks"
sleep 0.3
rm -f "$mark"
echo $$ > "$pid"; : > "$socket"; exec sleep 30"#,
    );
    let hosts = 10;
    let channels: Vec<Channel> = thread::scope(|scope| {
        let handles: Vec<_> = (0..hosts)
            .map(|index| {
                let registry = &registry;
                scope.spawn(move || {
                    match registry.open(
                        &format!("build-{index:02}"),
                        Lane::Quick,
                        Instant::now() + WAIT,
                        || false,
                    ) {
                        Open::Shared(channel) => channel,
                        other => panic!("expected a shared channel, got {other:?}"),
                    }
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(channels.len(), hosts);
    assert_eq!(fixture.starts(), hosts);
    let peaks = fs::read_to_string(fixture.dir.join("peaks")).unwrap();
    let peak = peaks
        .lines()
        .map(|line| line.trim().parse::<usize>().unwrap())
        .max()
        .unwrap();
    assert!(peak <= SIGN_INS, "{peak} signed in at once");
    assert!(peak > 1, "hosts still sign in side by side");
}

#[test]
fn a_login_is_queued_only_while_waiting_for_a_sign_in_slot() {
    let (_, fixture) = fake("turns", READY);
    let registry = Registry::with_sign_ins(fixture.dir.join("ssh"), IDLE, 1);
    thread::scope(|scope| {
        let turn = registry.sign_ins.enter();
        let login = scope.spawn(|| open_shared(&registry, Lane::Quick));
        wait_until(|| registry.lock().values().any(|host| host.queued));
        assert_eq!(fixture.starts(), 0);
        drop(turn);
        let channel = login.join().unwrap();
        assert!(!registry.lock()[&channel.key].queued);
    });
}

#[test]
fn a_login_waiting_for_its_turn_does_not_use_up_the_usual_wait() {
    // Drive the same queue transitions as the registry without depending
    // on three ssh processes starting within a one-second window.
    let wait = Wait::usual();
    let mut usual = Budget::new(wait);
    let mut strict = Budget::new(wait.until.into());
    let remaining = Duration::from_secs(1);
    let queued = wait.until - remaining;
    let later = wait.until + WAIT;
    let admitted = later + WAIT;

    for (now, waiting) in [(queued, true), (later, true), (admitted, false)] {
        assert_eq!(strict.deadline(now, waiting), wait.until);
        assert_eq!(usual.deadline(now, waiting), now + remaining);
    }
    // Once admitted, the clock must run again.
    let expired = admitted + remaining + POLL;
    assert_eq!(usual.deadline(expired, false), admitted + remaining);
}
