use sheprd_chat_protocol::{MAX_PULL_REQUESTS, PullRequest, PullRequestAction};

use crate::session::tests::*;

fn pull_request_changes(receiver: &Receiver<ServerMessage>) -> Vec<PullRequest> {
    drain(receiver)
        .into_iter()
        .filter_map(|message| match message {
            ServerMessage::Change {
                change: Change::PullRequest { pull_request },
                ..
            } => Some(pull_request),
            _ => None,
        })
        .collect()
}

fn merge_call(harness: &mut Harness, update: &str, status: &str) {
    harness.update(json!({
        "sessionUpdate": update, "toolCallId": "merge",
        "title": "`gh pr merge 7 --squash --repo o/r`", "kind": "execute",
        "status": status,
        "content": [{"type": "content", "content": {"type": "text",
            "text": "✓ Squashed and merged pull request o/r#7 (Fix)"}}],
    }));
}

#[test]
fn a_finished_gh_call_lists_its_pull_request_once() {
    let mut harness = ready();
    let receiver = harness.subscribe(1, false, None);
    drain(&receiver);
    merge_call(&mut harness, "tool_call", "in_progress");
    assert!(
        harness.transcript().pull_requests.is_empty(),
        "not before it ends"
    );
    merge_call(&mut harness, "tool_call_update", "completed");
    merge_call(&mut harness, "tool_call_update", "completed");
    let changes = pull_request_changes(&receiver);
    assert_eq!(changes.len(), 1, "a repeated update adds nothing");
    assert_eq!(changes[0].url, "https://github.com/o/r/pull/7");
    assert_eq!(changes[0].actions, [PullRequestAction::Merged]);
    assert_eq!(harness.transcript().pull_requests, changes);
}

#[test]
fn the_agent_adds_a_pull_request_by_its_address() {
    let mut harness = ready();
    let receiver = harness.subscribe(1, false, None);
    drain(&receiver);
    let add = |url: &str| Command::AddPullRequest {
        url: url.to_owned(),
    };
    harness.command(1, add(" https://github.com/o/r/pull/7/files\n"));
    assert_eq!(harness.session.handled.back().unwrap().1, None);
    harness.command(1, add("https://github.com/O/R/pull/7"));
    assert_eq!(harness.session.handled.back().unwrap().1, None);
    assert_eq!(pull_request_changes(&receiver).len(), 1, "once");
    for refused in ["https://example.com/o/r/pull/7", "o/r#7", ""] {
        harness.command(1, add(refused));
        assert_eq!(
            harness.session.handled.back().unwrap().1,
            Some(Rejection::InvalidPullRequest),
            "{refused:?}"
        );
    }
    let pulls = &harness.transcript().pull_requests;
    assert_eq!(pulls.len(), 1);
    assert!(pulls[0].actions.is_empty());
}

#[test]
fn a_full_list_refuses_a_new_pull_request() {
    let mut harness = ready();
    for number in 1..=MAX_PULL_REQUESTS {
        harness.command(
            0,
            Command::AddPullRequest {
                url: format!("https://github.com/o/r/pull/{number}"),
            },
        );
    }
    harness.command(
        0,
        Command::AddPullRequest {
            url: "https://github.com/o/r/pull/999".to_owned(),
        },
    );
    assert_eq!(
        harness.session.handled.back().unwrap().1,
        Some(Rejection::TooManyPullRequests)
    );
    // What the agent does to one already listed is still recorded.
    merge_call(&mut harness, "tool_call", "completed");
    assert_eq!(
        harness.transcript().pull_requests[6].actions,
        [PullRequestAction::Merged]
    );
}

#[test]
fn switching_agents_keeps_the_listed_pull_requests() {
    let mut harness = harnesses::choosing();
    harness.command(
        1,
        Command::AddPullRequest {
            url: "https://github.com/o/r/pull/7".to_owned(),
        },
    );
    let client = harness.subscribe(2, false, None);
    drain(&client);
    harnesses::set_agent(&mut harness, Agent::Codex);
    let Some(ServerMessage::Snapshot { transcript, .. }) = drain(&client).into_iter().next() else {
        panic!("the client starts over from a snapshot");
    };
    assert_eq!(transcript.pull_requests.len(), 1);
    assert_eq!(harness.transcript().pull_requests, transcript.pull_requests);
}

#[test]
fn a_command_of_several_lines_is_read_from_the_calls_input() {
    for field in ["command", "CommandLine", "cmd"] {
        let mut harness = ready();
        let command = "cd repo\ngit status\ngh pr merge 7 --repo o/r";
        harness.update(json!({
            "sessionUpdate": "tool_call", "toolCallId": "merge",
            "title": crate::harness::out::command_title(command), "kind": "execute",
            "status": "in_progress", "rawInput": {(field): command},
        }));
        harness.update(json!({
            "sessionUpdate": "tool_call_update", "toolCallId": "merge", "status": "completed",
        }));
        let pulls = &harness.transcript().pull_requests;
        assert_eq!(pulls.len(), 1, "the title shows only `cd repo`");
        assert_eq!(pulls[0].actions, [PullRequestAction::Merged]);
    }
}

fn push_call(harness: &mut Harness, call: &str) {
    harness.update(json!({
        "sessionUpdate": "tool_call", "toolCallId": call,
        "title": "`git push origin feat`", "kind": "execute",
        "rawInput": {"command": "git push origin feat"},
        "status": "completed",
        "content": [{"type": "content", "content": {"type": "text",
            "text": "remote: View pull request for 'feat':\nremote:   https://github.com/o/r/pull/7"}}],
    }));
}

#[test]
fn each_turn_lists_a_pull_request_it_pushed_to_again() {
    let mut harness = ready();
    let receiver = harness.subscribe(1, false, None);
    drain(&receiver);
    let turn = prompt(&mut harness, 1, "push it");
    push_call(&mut harness, "one");
    push_call(&mut harness, "one");
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    let first = pull_request_changes(&receiver);
    assert_eq!(
        first.len(),
        1,
        "a repeated update of one call lists it once"
    );
    assert_eq!(first[0].actions, [PullRequestAction::Pushed]);
    let turn = prompt(&mut harness, 1, "push again");
    push_call(&mut harness, "three");
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    let again = pull_request_changes(&receiver);
    assert_eq!(again.len(), 1, "a new turn lists it again");
    assert_eq!(harness.transcript().pull_requests.len(), 1);
    assert_eq!(
        harness.transcript().pull_requests[0].actions,
        [PullRequestAction::Pushed],
        "the transcript keeps it once"
    );
    // A merge in a later turn is no push: listed only for its new action.
    prompt(&mut harness, 1, "merge");
    merge_call(&mut harness, "tool_call", "completed");
    merge_call(&mut harness, "tool_call_update", "completed");
    assert_eq!(pull_request_changes(&receiver).len(), 1);
}

fn pushed_to(harness: &mut Harness, call: &str, number: u64) {
    harness.update(json!({
        "sessionUpdate": "tool_call", "toolCallId": call,
        "title": "`git push origin feat`", "kind": "execute",
        "rawInput": {"command": "git push origin feat"},
        "status": "completed",
        "content": [{"type": "content", "content": {"type": "text",
            "text": format!("remote: View pull request for 'feat':\nremote:   https://github.com/o/r/pull/{number}")}}],
    }));
}

#[test]
fn a_later_push_in_the_turn_lists_its_pull_request_last() {
    let mut harness = ready();
    let receiver = harness.subscribe(1, false, None);
    drain(&receiver);
    prompt(&mut harness, 1, "push both");
    pushed_to(&mut harness, "a", 7);
    pushed_to(&mut harness, "b", 8);
    pushed_to(&mut harness, "c", 7);
    let numbers: Vec<u64> = pull_request_changes(&receiver)
        .iter()
        .map(|pull| pull.number)
        .collect();
    assert_eq!(numbers, [7, 8, 7], "the last one touched comes last");
}

#[test]
fn clipping_an_old_push_lists_no_pull_request_again() {
    let mut harness = ready();
    let receiver = harness.subscribe(1, false, None);
    drain(&receiver);
    let turn = prompt(&mut harness, 1, "push it");
    harness.update(json!({
        "sessionUpdate": "tool_call", "toolCallId": "push",
        "title": "`git push origin feat`", "kind": "execute",
        "rawInput": {"command": "git push origin feat"},
        "status": "completed",
        "content": [{"type": "content", "content": {"type": "text",
            "text": format!("remote: View pull request for 'feat':\nremote:   https://github.com/o/r/pull/7\n{}", "x".repeat(64 * 1024))}}],
    }));
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    assert_eq!(pull_request_changes(&receiver).len(), 1);
    // A later turn's bulky output clips the push's, which still names the
    // pull request: that is no work of this turn.
    prompt(&mut harness, 1, "build");
    // Read as it goes, so the connection keeps up and is not dropped.
    let mut listed = Vec::new();
    for index in 0..80 {
        harness.update(json!({"sessionUpdate": "tool_call", "toolCallId": format!("b{index}"),
            "title": "cargo build", "kind": "execute", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": "y".repeat(32 * 1024)}}]}));
        listed.extend(pull_request_changes(&receiver));
    }
    let clipped = harness.transcript().entries.iter().any(|entry| {
        matches!(
            &entry.kind,
            EntryKind::Tool(tool) if tool.call_id == "push"
                && entry_size(entry) < 8 * 1024
        )
    });
    assert!(clipped, "the push's output was clipped");
    listed.extend(pull_request_changes(&receiver));
    assert!(listed.is_empty(), "{listed:?}");
}

/// A chat in a checkout whose `origin` is github.com/o/r.
fn in_checkout() -> (tempfile::TempDir, Harness) {
    let dir = tempfile::tempdir().unwrap();
    checkout(dir.path(), "o/r");
    let mut harness = harness_with(Config {
        cwd: dir.path().to_owned(),
        ..config()
    });
    harness.session.start();
    let initialize = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(
        initialize,
        json!({"protocolVersion": 1, "agentCapabilities": {}}),
    );
    let new = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.respond(new, json!({"sessionId": "s1"}));
    (dir, harness)
}

fn checkout(dir: &std::path::Path, repo: &str) {
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(
        dir.join(".git/config"),
        format!("[remote \"origin\"]\n\turl = git@github.com:{repo}.git\n"),
    )
    .unwrap();
}

fn ran(harness: &mut Harness, call: &str, input: Value, output: &str) {
    harness.update(json!({
        "sessionUpdate": "tool_call", "toolCallId": call, "title": "bash", "kind": "execute",
        "rawInput": input, "status": "completed",
        "content": [{"type": "content", "content": {"type": "text", "text": output}}],
    }));
}

fn viewed(harness: &Harness) -> Vec<(String, u64)> {
    harness
        .transcript()
        .pull_requests
        .iter()
        .filter(|pull| pull.only_viewed())
        .map(|pull| (pull.repo.clone(), pull.number))
        .collect()
}

#[test]
fn a_bare_number_read_in_a_checkout_lists_its_pull_request_once() {
    let (_dir, mut harness) = in_checkout();
    let receiver = harness.subscribe(1, false, None);
    drain(&receiver);
    let command = "gh pr diff 2882 --name-only; gh pr diff 2882 | wc -l";
    for call in 0..10 {
        ran(
            &mut harness,
            &format!("call-{call}"),
            json!({"command": command}),
            "src/lib.rs\n12",
        );
    }
    let changes = pull_request_changes(&receiver);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].url, "https://github.com/o/r/pull/2882");
    assert_eq!(changes[0].actions, [PullRequestAction::Viewed]);
    assert_eq!(harness.transcript().pull_requests, changes);
}

#[test]
fn a_calls_own_folder_says_whose_number_it_is() {
    let (dir, mut harness) = in_checkout();
    let other = tempfile::tempdir().unwrap();
    checkout(other.path(), "x/y");
    checkout(&dir.path().join("nested"), "n/n");
    let run = "gh pr diff 5";
    ran(
        &mut harness,
        "absolute",
        json!({"command": run, "workdir": other.path()}),
        "",
    );
    ran(
        &mut harness,
        "relative",
        json!({"command": run, "workdir": "nested"}),
        "",
    );
    ran(
        &mut harness,
        "cd",
        json!({"command": "cd nested && gh pr diff 6"}),
        "",
    );
    assert_eq!(
        viewed(&harness),
        [
            ("x/y".to_owned(), 5),
            ("n/n".to_owned(), 5),
            ("n/n".to_owned(), 6)
        ]
    );
}

#[test]
fn a_read_adds_nothing_to_a_pull_request_already_listed() {
    let (_dir, mut harness) = in_checkout();
    push_call(&mut harness, "push");
    harness.command(
        0,
        Command::AddPullRequest {
            url: "https://github.com/o/r/pull/8".to_owned(),
        },
    );
    let before = harness.transcript().pull_requests.clone();
    let receiver = harness.subscribe(1, false, None);
    drain(&receiver);
    prompt(&mut harness, 1, "look again");
    ran(
        &mut harness,
        "read",
        json!({"command": "gh pr view 7; gh pr checks 8"}),
        "",
    );
    assert_eq!(pull_request_changes(&receiver), []);
    assert_eq!(harness.transcript().pull_requests, before);
}

#[test]
fn a_pull_request_read_first_still_takes_what_is_done_to_it() {
    let (_dir, mut harness) = in_checkout();
    ran(
        &mut harness,
        "read",
        json!({"command": "gh pr view 7; gh pr view 8"}),
        "",
    );
    assert_eq!(viewed(&harness).len(), 2);
    merge_call(&mut harness, "tool_call", "completed");
    // Changed another way, as the agent says.
    harness.command(
        0,
        Command::AddPullRequest {
            url: "https://github.com/o/r/pull/8".to_owned(),
        },
    );
    assert_eq!(viewed(&harness), []);
    assert_eq!(
        harness.transcript().pull_requests[0].actions,
        [PullRequestAction::Viewed, PullRequestAction::Merged]
    );
}

#[test]
fn reads_leave_room_for_pull_requests_worked_on() {
    let (_dir, mut harness) = in_checkout();
    for number in 1..=MAX_PULL_REQUESTS {
        ran(
            &mut harness,
            &format!("read-{number}"),
            json!({"command": format!("gh pr view {}", number + 100)}),
            "",
        );
    }
    assert_eq!(
        harness.transcript().pull_requests.len(),
        MAX_PULL_REQUESTS / 2
    );
    push_call(&mut harness, "push");
    assert_eq!(harness.transcript().pull_requests.last().unwrap().number, 7);
}

#[test]
fn merge_request_lists_the_target_for_phones_without_claiming_a_merge() {
    let mut harness = ready();
    let receiver = harness.subscribe(1, false, None);
    drain(&receiver);
    let offer = |url: &str| Command::UpsertRailPanel {
        panel: serde_json::from_value(json!({
            "id": "merge", "title": "Merge",
            "body": [{"type": "actions", "buttons": [
                {"label": "Merge", "action": {"kind": "merge_pull_request", "url": url}}
            ]}]
        }))
        .unwrap(),
    };
    harness.command(1, offer("https://example.org/o/r/pull/7"));
    assert_eq!(
        harness.session.handled.back().unwrap().1,
        Some(Rejection::InvalidRailPanel)
    );
    assert!(harness.transcript().pull_requests.is_empty());
    harness.command(1, offer("https://github.com/o/r/pull/7"));
    harness.command(1, offer("https://github.com/O/R/pull/7"));
    let changes = pull_request_changes(&receiver);
    assert_eq!(changes, [PullRequest::new("o/r", 7, vec![]).unwrap()]);
    assert_eq!(harness.transcript().pull_requests, changes);
    assert_eq!(harness.transcript().rail_panels.len(), 1);
}

#[test]
fn merge_request_rejects_overflow_without_partially_listing_targets() {
    let mut harness = ready();
    for number in 1..MAX_PULL_REQUESTS {
        harness.command(
            0,
            Command::AddPullRequest {
                url: format!("https://github.com/o/r/pull/{number}"),
            },
        );
    }
    let button = |number| {
        json!({
            "label": "Merge",
            "action": {"kind": "merge_pull_request", "url": format!("https://github.com/o/r/pull/{number}")}
        })
    };
    let panel = serde_json::from_value(json!({
        "id": "merge", "title": "Merge",
        "body": [{"type": "actions", "buttons": [button(301), button(302)]}]
    }))
    .unwrap();
    harness.command(0, Command::UpsertRailPanel { panel });
    assert_eq!(
        harness.session.handled.back().unwrap().1,
        Some(Rejection::TooManyPullRequests)
    );
    assert_eq!(
        harness.transcript().pull_requests.len(),
        MAX_PULL_REQUESTS - 1
    );
    assert!(harness.transcript().rail_panels.is_empty());
}
