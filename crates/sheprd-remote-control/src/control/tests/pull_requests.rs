use super::*;
use crate::control::pull_requests::{
    AbsentPullRequest, Details, MAX_PULL_REQUESTS, PullRequests, Tone, UncommittedCheckout,
    UnopenedBranch, WorkspacePullRequest,
};

fn snapshot() -> PullRequests {
    PullRequests {
        boot_id: "boot".into(),
        entries: vec![WorkspacePullRequest {
            workspace_id: "w1".into(),
            cwd: "/code/app".into(),
            branch: "topic".into(),
            number: 850,
            url: "https://github.com/sheprd-labs/sheprd/pull/850".into(),
            tone: Tone::Held,
            title: String::new(),
            state: Default::default(),
            details: None,
            head_oid: String::new(),
        }],
        unopened: Vec::new(),
        uncommitted: Vec::new(),
        recap_seen: None,
        absent: Vec::new(),
    }
}

#[test]
fn pr_presentation_round_trips_and_unknown_tones_are_muted() {
    let request = Request::PullRequests {
        snapshot: snapshot(),
    };
    let encoded = serde_json::to_string(&request).unwrap();
    assert_eq!(serde_json::from_str::<Request>(&encoded).unwrap(), request);
    assert_eq!(
        serde_json::from_str::<Tone>("\"future\"").unwrap(),
        Tone::Muted
    );
}

#[test]
fn badges_are_bounded_and_links_cannot_execute_script_or_carry_credentials() {
    let mut value = snapshot();
    assert!(value.valid());
    for url in [
        "javascript:alert(1)",
        "https://user:secret@example.com/pr/1",
        "file:///secret",
    ] {
        value.entries[0].url = url.into();
        assert!(!value.valid());
    }
    value = snapshot();
    value.entries.push(value.entries[0].clone());
    assert!(!value.valid(), "duplicate workspace identity");
    value.entries = (0..=MAX_PULL_REQUESTS)
        .map(|n| {
            let mut entry = snapshot().entries.remove(0);
            entry.workspace_id = format!("w{n}");
            entry
        })
        .collect();
    assert!(!value.valid());
}

fn unopened(id: &str) -> UnopenedBranch {
    UnopenedBranch {
        workspace_id: id.into(),
        cwd: "/code/app".into(),
        branch: "topic".into(),
        commits: 3,
    }
}

#[test]
fn branches_waiting_for_a_pull_request_are_bounded() {
    let mut value = snapshot();
    value.unopened.push(unopened("w2"));
    assert!(value.valid());
    value.unopened.push(unopened("w2"));
    assert!(!value.valid(), "duplicate workspace identity");
    value.unopened = vec![UnopenedBranch {
        commits: 0,
        ..unopened("w2")
    }];
    assert!(!value.valid(), "nothing waiting");
    value.unopened = (0..=MAX_PULL_REQUESTS)
        .map(|n| unopened(&format!("w{n}")))
        .collect();
    assert!(!value.valid());
}

#[test]
fn an_older_app_sends_no_waiting_branches() {
    let value: PullRequests = serde_json::from_str(r#"{"boot_id":"boot","entries":[]}"#).unwrap();
    assert!(value.unopened.is_empty());
    assert!(value.uncommitted.is_empty());
    assert!(value.valid());
}

fn uncommitted(id: &str) -> UncommittedCheckout {
    UncommittedCheckout {
        workspace_id: id.into(),
        cwd: "/code/app".into(),
        branch: "topic".into(),
    }
}

#[test]
fn checkouts_with_uncommitted_changes_are_bounded() {
    let mut value = snapshot();
    value.uncommitted.push(uncommitted("w1"));
    assert!(value.valid());
    value.uncommitted.push(uncommitted("w1"));
    assert!(!value.valid(), "duplicate workspace identity");
    value.uncommitted = vec![UncommittedCheckout {
        cwd: String::new(),
        ..uncommitted("w1")
    }];
    assert!(!value.valid(), "no checkout");
    value.uncommitted = (0..=MAX_PULL_REQUESTS)
        .map(|n| uncommitted(&format!("w{n}")))
        .collect();
    assert!(!value.valid());
}

#[test]
fn workspaces_without_a_pull_request_are_bounded_and_optional() {
    let absent = |id: &str| AbsentPullRequest {
        workspace_id: id.into(),
        cwd: "/code/app".into(),
        branch: "topic".into(),
    };
    let mut value = snapshot();
    value.absent.push(absent("w2"));
    assert!(value.valid());
    value.absent.push(absent("w2"));
    assert!(!value.valid(), "duplicate workspace identity");
    value.absent = (0..=MAX_PULL_REQUESTS)
        .map(|n| absent(&format!("w{n}")))
        .collect();
    assert!(!value.valid());
    value.absent = vec![AbsentPullRequest {
        branch: String::new(),
        ..absent("w2")
    }];
    assert!(!value.valid());
    // An older app or daemon sends none.
    let older: PullRequests = serde_json::from_str(r#"{"boot_id":"boot","entries":[]}"#).unwrap();
    assert!(older.absent.is_empty() && older.valid());
}

#[test]
fn a_badges_head_and_details_are_checked_and_optional() {
    let mut value = snapshot();
    value.entries[0].head_oid = "0123456789abcdef0123456789abcdef01234567".into();
    value.entries[0].details = Some(Details {
        base: "main".into(),
        additions: 1,
        deletions: 2,
        changed_files: 3,
    });
    assert!(value.valid());
    for oid in [
        "0123",
        "0123456789ABCDEF0123456789ABCDEF01234567",
        "../../etc/passwd",
    ] {
        let mut bad = value.clone();
        bad.entries[0].head_oid = oid.into();
        assert!(!bad.valid(), "{oid}");
    }
    for base in ["", "main\u{1b}[2J"] {
        let mut bad = value.clone();
        bad.entries[0].details.as_mut().unwrap().base = base.into();
        assert!(!bad.valid(), "{base:?}");
    }
    // An older app or daemon sends neither.
    let older: PullRequests = serde_json::from_str(
        r#"{"boot_id":"boot","entries":[{"workspace_id":"w1","cwd":"/code/app","branch":"topic","number":1,"url":"https://github.com/a/b/pull/1","tone":"ready"}]}"#,
    )
    .unwrap();
    assert!(older.valid());
    assert!(older.entries[0].details.is_none() && older.entries[0].head_oid.is_empty());
}
