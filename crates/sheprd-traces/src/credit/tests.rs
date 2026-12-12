#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

const DAY: i64 = 24 * 60 * 60 * 1000;

fn read(at: i64, used: f64) -> PlanRead {
    PlanRead {
        at,
        host: "local".into(),
        provider: "claude".into(),
        account: Some("me@example.com".into()),
        window: "session".into(),
        used,
        resets_at: Some(at + 3_600_000),
        length_s: Some(5 * 3600),
    }
}

fn turn(at: i64, effort: &str) -> TurnSetting {
    TurnSetting {
        at,
        agent: "Claude".into(),
        session: "abc".into(),
        model: Some("opus".into()),
        effort: Some(effort.into()),
    }
}

#[test]
fn keeps_reads_and_turns_oldest_first() {
    let now = 100 * DAY;
    let mut ledger = Ledger::in_memory(now).unwrap();
    ledger
        .record_reads(&[read(now + 2, 12.), read(now + 1, 10.)])
        .unwrap();
    ledger.record_turn(&turn(now + 3, "high")).unwrap();
    ledger.record_turn(&turn(now + 4, "low")).unwrap();

    let reads = ledger.reads(now, 10).unwrap();
    assert_eq!(
        reads.iter().map(|read| read.used).collect::<Vec<_>>(),
        [10., 12.]
    );
    assert_eq!(reads[0], read(now + 1, 10.));
    let turns = ledger.turns(now + 4, 10).unwrap();
    assert_eq!(turns, [turn(now + 4, "low")]);
}

#[test]
fn a_limit_keeps_the_newest_rows() {
    let now = 100 * DAY;
    let mut ledger = Ledger::in_memory(now).unwrap();
    let reads: Vec<_> = (0..5).map(|i| read(now + i, i as f64)).collect();
    ledger.record_reads(&reads).unwrap();
    let kept = ledger.reads(0, 2).unwrap();
    assert_eq!(
        kept.iter().map(|read| read.used).collect::<Vec<_>>(),
        [3., 4.]
    );
}

#[test]
fn used_is_clamped_and_text_is_bounded() {
    let mut ledger = Ledger::in_memory(0).unwrap();
    let mut long = read(1, 140.);
    long.window = "é".repeat(150);
    ledger.record_reads(&[long]).unwrap();
    let kept = &ledger.reads(0, 1).unwrap()[0];
    assert_eq!(kept.used, 100.);
    assert!(kept.window.len() <= MAX_TEXT);
    assert!(kept.window.chars().all(|c| c == 'é'));
}

#[test]
fn old_rows_are_dropped_when_opened() {
    let dir = tempfile::Builder::new()
        .prefix("credit-")
        .tempdir()
        .unwrap();
    let path = dir.path().join("traces").join(FILE);
    let start = 100 * DAY;
    {
        let mut ledger = Ledger::open(&path, start).unwrap();
        ledger.record_reads(&[read(start, 1.)]).unwrap();
        ledger.record_turn(&turn(start, "high")).unwrap();
    }
    let ledger = Ledger::open(&path, start + RETENTION_MS + 1).unwrap();
    assert!(ledger.reads(0, 10).unwrap().is_empty());
    assert!(ledger.turns(0, 10).unwrap().is_empty());
}

#[test]
fn a_newer_ledger_is_refused() {
    let dir = tempfile::Builder::new()
        .prefix("credit-")
        .tempdir()
        .unwrap();
    let path = dir.path().join("traces").join(FILE);
    sheprd_client::private_file::prepare(&path).unwrap();
    Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    assert!(matches!(
        Ledger::open(&path, 0),
        Err(Error::NewerSchema { .. })
    ));
}
