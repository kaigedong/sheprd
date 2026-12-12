use super::*;
use sheprd_chat_protocol::{Entry, EntryKind, TurnEnd, TurnSummary};

fn entry(id: u64, kind: EntryKind) -> Entry {
    Entry {
        id: EntryId(id),
        kind,
    }
}

fn done(end: TurnEnd) -> Entry {
    entry(
        4,
        EntryKind::Turn(TurnSummary {
            duration_ms: 9,
            ended_ms: Some(123),
            end,
            tokens: None,
        }),
    )
}

#[test]
fn continuation_stops_at_exact_completed_boundary() {
    let mut entries = [
        entry(
            1,
            EntryKind::User {
                text: "question\n📎 private.file".into(),
                files: 1,
                guest: None,
                note: Some("system note".into()),
            },
        ),
        entry(
            2,
            EntryKind::Thought {
                text: "reasoning".into(),
            },
        ),
        entry(
            3,
            EntryKind::Agent {
                text: "answer".into(),
            },
        ),
        done(TurnEnd::Done),
        entry(
            5,
            EntryKind::Agent {
                text: "later".into(),
            },
        ),
    ];
    let ctx = context::prefix(&entries, EntryId(4), 123).unwrap();
    assert_eq!(ctx.text, "User · question\n\nAgent · answer\n\n");
    assert!(context::prefix(&entries, EntryId(4), 124).is_err());
    assert!(context::prefix(&entries, EntryId(5), 123).is_err());
    for end in [TurnEnd::Cancelled, TurnEnd::Failed, TurnEnd::Limit] {
        entries[3] = done(end);
        assert!(context::prefix(&entries, EntryId(4), 123).is_err());
    }
}

#[test]
fn continuation_bounds_the_preview_without_dropping_the_selected_reply() {
    let entries = [
        entry(
            3,
            EntryKind::Agent {
                text: format!("{}final", "🍀\n".repeat(9200)),
            },
        ),
        done(TurnEnd::Done),
    ];
    let ctx = context::prefix(&entries, EntryId(4), 123).unwrap();
    assert!(ctx.text.ends_with("final\n\n"));
    assert!(ctx.omitted > 0);
    assert!(context::quote(&ctx.text).unwrap().len() <= thread::continuation::MAX_QUOTE);
}

#[test]
fn continuation_only_consumes_a_preview_once_on_its_device() {
    let requests = Requests::default();
    let phone = DeviceId("phone".into());
    let plan = || Plan {
        workspace: "w".into(),
        folder: "/w".into(),
        source: None,
        parent: None,
        original: Agent::Claude,
        resume: Some(("session".into(), "/w".into())),
        context: context::Context::default(),
        agents: vec![Agent::Claude],
    };
    let ticket = || {
        serde_json::from_value(requests.remember(phone.clone(), plan()).unwrap()["ticket"].clone())
            .unwrap()
    };
    let id = ticket();
    let other = DeviceId("other".into());
    assert!(requests.status(&other, id).is_err());
    assert!(requests.begin(&other, id, Mode::Resume).is_err());
    assert!(requests.begin(&phone, id, Mode::Resume).unwrap().is_some());
    assert!(requests.begin(&phone, id, Mode::Resume).unwrap().is_none());
    assert!(requests.begin(&phone, ticket(), Mode::Resume).is_err());
    assert_eq!(requests.status(&phone, id).unwrap()["state"], "opening");
}
