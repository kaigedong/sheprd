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
            patch: Some("private patch".into()),
            tokens: None,
        }),
    )
}

#[test]
fn continuation_stops_at_exact_completed_boundary() -> Result<(), ApiError> {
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
    let ctx = context::prefix(&entries, EntryId(4), 123)?;
    assert_eq!(ctx.text, "User · question\n\nAgent · answer\n\n");
    assert!(context::prefix(&entries, EntryId(4), 124).is_err());
    assert!(context::prefix(&entries, EntryId(5), 123).is_err());
    for end in [TurnEnd::Cancelled, TurnEnd::Failed, TurnEnd::Limit] {
        entries[3] = done(end);
        assert!(context::prefix(&entries, EntryId(4), 123).is_err());
    }
    Ok(())
}

#[test]
fn continuation_bounds_the_preview_without_dropping_the_selected_reply() -> Result<(), ApiError> {
    let entries = [
        entry(
            3,
            EntryKind::Agent {
                text: format!("{}final", "🍀\n".repeat(9200)),
            },
        ),
        done(TurnEnd::Done),
    ];
    let ctx = context::prefix(&entries, EntryId(4), 123)?;
    assert!(ctx.text.ends_with("final\n\n"));
    assert!(ctx.omitted > 0);
    assert!(context::quote(&ctx.text)?.len() <= thread::continuation::MAX_QUOTE);
    Ok(())
}

#[test]
fn continuation_only_consumes_a_preview_once_on_its_device()
-> Result<(), Box<dyn std::error::Error>> {
    let requests = Requests::default();
    let phone = DeviceId("phone".into());
    let plan = || Plan {
        workspace: "w".into(),
        folder: "/w".into(),
        source: None,
        parent: None,
        fork: None,
        original: Agent::Claude,
        resume: Some(("session".into(), "/w".into())),
        context: context::Context::default(),
        agents: vec![Agent::Claude],
    };
    let ticket = || -> Result<Uuid, Box<dyn std::error::Error>> {
        let reply = requests.remember(phone.clone(), plan())?;
        Ok(serde_json::from_value(reply["ticket"].clone())?)
    };
    let id = ticket()?;
    let other = DeviceId("other".into());
    assert!(requests.status(&other, id).is_err());
    assert!(requests.begin(&other, id, Mode::Resume).is_err());
    assert!(requests.begin(&phone, id, Mode::Resume)?.is_some());
    assert!(requests.begin(&phone, id, Mode::Resume)?.is_none());
    assert!(requests.begin(&phone, ticket()?, Mode::Resume).is_err());
    assert_eq!(requests.status(&phone, id)?["state"], "opening");
    Ok(())
}

#[test]
fn continuation_native_fork_requires_the_current_idle_session() {
    let mut thread = thread::Thread::new(ThreadId::random(), Agent::Codex);
    let point = CodexPoint {
        through: EntryId(9),
        session: Uuid::new_v4(),
        turn: Uuid::new_v4(),
    };
    let session = point.session.to_string();
    thread.opened(&session);
    thread.codex_points.push(point);
    assert_eq!(
        provider_point(&thread, Status::Idle, &session, point.through),
        Some(point)
    );
    assert_eq!(
        provider_point(&thread, Status::Working, &session, point.through),
        None
    );
    assert_eq!(
        provider_point(&thread, Status::Idle, &session, EntryId(8)),
        None
    );
    thread.switch(Agent::Claude, Some(EntryId(10)));
    assert_eq!(
        provider_point(&thread, Status::Idle, &session, point.through),
        None
    );
}

#[test]
fn continuation_marks_only_the_latest_reply_when_shortened() -> Result<(), ApiError> {
    let agent = |id, text| entry(id, EntryKind::Agent { text });
    let exact = "🌴".repeat(2000 - "Agent · ".chars().count());
    let preview = |entries: &[Entry]| context::prefix(entries, EntryId(4), 123);
    let full = preview(&[agent(1, exact.clone()), done(TurnEnd::Done)])?;
    assert!(!full.latest_truncated);
    let long = agent(1, format!("{exact}more"));
    let shortened = preview(&[long.clone(), done(TurnEnd::Done)])?;
    assert!(shortened.latest_truncated);
    assert_eq!(shortened.latest, full.latest);
    assert!(shortened.text.contains("more"));
    let next = preview(&[long, agent(2, "short".into()), done(TurnEnd::Done)])?;
    assert!(!next.latest_truncated);
    assert_eq!(next.latest, "Agent · short");
    Ok(())
}

#[test]
fn continuation_history_only_opens_the_current_session_after_a_switch() {
    use sheprd_chat_protocol::{SessionInfo, Transcript, thread::Thread};

    let mut thread = Thread::new(ThreadId::random(), Agent::Claude);
    thread.opened("old");
    thread.switch(Agent::Codex, Some(EntryId(3)));
    thread.opened("new");
    let mut transcript = Transcript {
        thread: Some(thread),
        session: Some(SessionInfo {
            restored_entries: Default::default(),
            id: "new".into(),
            can_steer: false,
            continued: None,
            cwd: None,
            title: None,
        }),
        ..Default::default()
    };
    assert!(!history::is_current(&transcript, "old"));
    assert!(history::is_current(&transcript, "new"));
    transcript.session = None;
    assert!(!history::is_current(&transcript, "new"));
}
