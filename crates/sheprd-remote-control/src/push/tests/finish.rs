//! The screen supplies the outcome, with the task as fallback.

use crate::push::{Chat, Kind, Moved, Notification, Privacy, SeenAgent, decide_terminal, recapped};
use sheprd_chat_protocol::naming::generated_workspace as generated;
use sheprd_client::protocol::AgentStatus;

fn finish(workspace: &'static str, tab: &'static str, privacy: Privacy) -> Notification {
    let agent = SeenAgent {
        chat: Chat {
            agent: "Antigravity",
            pane: "w1-p3",
            title: tab,
            workspace,
        },
        observable: false,
        status: AgentStatus::Done,
        task: Some("Fix the flaky socket test"),
    };
    let moved = Moved {
        pane: "w1-p3".to_owned(),
        from: AgentStatus::Working,
        to: Some(AgentStatus::Done),
        started_ms: None,
    };
    decide_terminal(&agent, &moved, privacy).unwrap()
}

const RECAP: &str =
    "Fixed it by waiting for the socket to accept before\nreading; all 214 tests pass.";

#[test]
fn recap_replaces_the_task_and_keeps_the_workspace() {
    let told = recapped(
        finish("herdr-gpui", "server", Privacy::Excerpt),
        "herdr-gpui",
        RECAP,
    );
    assert_eq!(
        told.title,
        "Fixed it by waiting for the socket to accept before reading; all 214 tests pass."
    );
    assert!(told.subtitle.is_empty());
    assert_eq!(told.body, "herdr-gpui · Done");
    assert_eq!(told.kind, Kind::TerminalDone);
}

#[test]
fn an_empty_recap_keeps_the_task_and_skips_generated_names() {
    let workspace = "worktree-green-forest-0c5b";
    let finished = finish(workspace, "fix-tabs", Privacy::Excerpt);
    assert_eq!(finished.title, "Fix the flaky socket test");
    assert_eq!(finished.body, "Done");
    assert_eq!(recapped(finished.clone(), workspace, " "), finished);
    let told = recapped(finished, workspace, "Fixed flaky tests. Details follow.");
    assert_eq!(told.title, "Fixed flaky tests.");
    assert_eq!(told.body, "Done");
}

#[test]
fn generic_privacy_says_only_where_and_done() {
    let finished = finish("herdr-gpui", "server", Privacy::Generic);
    assert_eq!(
        (
            finished.title.as_str(),
            finished.subtitle.as_str(),
            finished.body.as_str()
        ),
        ("herdr-gpui", "", "Done")
    );
}

#[test]
fn a_recap_never_rewrites_a_question() {
    let mut asking = finish("herdr-gpui", "server", Privacy::Excerpt);
    asking.kind = Kind::TerminalAsking;
    assert_eq!(recapped(asking.clone(), "herdr-gpui", RECAP), asking);
}

#[test]
fn generated_names_are_two_words_and_four_hex_digits() {
    for name in [
        "green-meadow-a5eb",
        "worktree-green-forest-0c5b",
        "sheprd/calm-river-0042",
    ] {
        assert!(generated(name), "{name}");
    }
    for name in [
        "herdr-gpui",
        "fix-tabs",
        "fix-tabs-v2",
        "Green-Meadow-a5eb",
        "a5eb",
    ] {
        assert!(!generated(name), "{name}");
    }
}
