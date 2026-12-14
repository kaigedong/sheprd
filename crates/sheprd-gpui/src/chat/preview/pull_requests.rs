//! The `pull-requests` and `pull-requests-before` cases: an agent that
//! pushed a branch, opened a pull request, and merged and commented on
//! others, with the rail open. The first lists them in the rail's Pull
//! requests section, above the file it changed; the second is the same chat without that list.
//! With the `mockup` feature, the app's pull request lookups know three of
//! them, so their rows show titles and badge colors; the fourth, reviewed
//! on an enterprise managed user's fork, shows as one no lookup knows.
//! `pull-requests-ci` runs the chat in a checkout of the default branch,
//! whose CI the rail shows above them: one check failed, one still runs.
//! `pull-requests-ready` is `pull-requests` with the branch's own pull
//! request green and clean, so the rail offers to merge it now.
//! `pull-requests-auto` has merge when ready on for its failing one, with
//! the failure already sent to the agent.

use sheprd_chat_protocol::{
    Entry, EntryId, EntryKind, PullRequest, PullRequestAction, Tool, ToolContent, ToolKind,
    ToolStatus, Transcript,
};

const REPO: &str = "sheprd-labs/sheprd"; // i18n: data
/// A fork owned by an enterprise managed user, whose name ends in a
/// `_shortcode`.
const FORK: &str = "mona_octocorp/sheprd"; // i18n: data

fn shell(id: u64, call: &str, title: &str, output: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: call.into(),
            content: vec![ToolContent::Text {
                text: output.into(),
            }],
            kind: ToolKind::Execute,
            locations: Vec::new(),
            parent: None,
            started_ms: None,
            status: ToolStatus::Completed,
            title: title.into(),
        }),
    }
}

/// The conversation, and except in `pull-requests-before` the pull requests
/// it worked on; `pull-requests-ci` runs it on the default branch.
pub(super) fn apply(transcript: &mut Transcript, case: &str) {
    let listed = case != "pull-requests-before";
    if case == "pull-requests-ci" {
        on_main(transcript);
    }
    transcript.entries = vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::User { guest: None,
                text: "Ship the rail section, merge the follow-up once CI passes, and answer the review on the docs PR.".into(), // i18n: data
                files: 0,
                note: None,
            },
        },
        shell(2, "push", "`git push -u origin feat/chat-rail-pull-requests`", "To github.com:sheprd-labs/sheprd.git\n * [new branch] feat/chat-rail-pull-requests"), // i18n: data
        shell(3, "create", "`gh pr create --fill`", "https://github.com/sheprd-labs/sheprd/pull/1455"), // i18n: data
        shell(4, "merge", "`gh pr merge 1452 --squash --repo sheprd-labs/sheprd`", "✓ Squashed and merged pull request sheprd-labs/sheprd#1452"), // i18n: data
        shell(5, "comment", "`gh pr comment 1440 --body-file reply.md`", "https://github.com/sheprd-labs/sheprd/pull/1440#issuecomment-1"), // i18n: data
        Entry {
            id: EntryId(6),
            kind: EntryKind::Tool(Tool {
                call_id: "edit".into(),
                content: vec![ToolContent::Diff {
                    path: "/work/crates/sheprd-gpui/src/chat/view/rail.rs".into(), // i18n: data
                    old: Some("work\nplan\nfiles\n".into()), // i18n: data
                    new: "pulls\nwork\nplan\nfiles\n".into(), // i18n: data
                }],
                kind: ToolKind::Edit,
                locations: Vec::new(),
                parent: None,
                started_ms: None,
                status: ToolStatus::Completed,
                title: "Edit rail.rs".into(), // i18n: data
            }),
        },
        Entry {
            id: EntryId(7),
            kind: EntryKind::Agent {
                text: "Opened #1455, merged #1452, and answered the review on #1440. The rail shows this branch's pull request, then the others this chat mentions.".into(), // i18n: data
            },
        },
    ];
    if !listed {
        return;
    }
    let pull =
        |number, actions: &[PullRequestAction]| PullRequest::new(REPO, number, actions.to_vec());
    transcript.pull_requests = [
        PullRequest::new(FORK, 1436, vec![PullRequestAction::Reviewed]),
        pull(1431, &[PullRequestAction::Viewed]),
        pull(1440, &[PullRequestAction::Commented]),
        pull(1452, &[PullRequestAction::Merged]),
        pull(
            1455,
            &[PullRequestAction::Pushed, PullRequestAction::Created],
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
}

/// What the app's lookups know of three of them: the branch's own, open
/// with failed CI and its jobs' steps, one merged, and one a draft; and for
/// `pull-requests-ci`, the default branch's CI.
#[cfg(feature = "mockup")]
pub(super) fn seed(view: &mut crate::SheprdWindow, pane: &str, case: &str) {
    if case == "pull-requests-ci" {
        seed_main_ci(&mut view.main_ci);
    }
    use crate::pull_request::{Input, State, ci_fixture, fixture};
    crate::chat::ci_steps::seed_fixture(&mut view.ci_steps);
    const OPEN: &str = "Chat rail: list the pull requests an agent works on"; // i18n: data
    const MERGED: &str = "Keep the composer's draft across reconnects"; // i18n: data
    const DRAFT: &str = "Document the Pull requests section"; // i18n: data
    let known = [
        (1455, OPEN, State::Open, false),
        (1452, MERGED, State::Merged, false),
        (1440, DRAFT, State::Open, true),
    ];
    let now = std::time::Instant::now();
    for (number, title, state, draft) in known {
        let pr = if number == 1455 && case == "pull-requests-ready" {
            crate::pull_request::green_fixture()
        } else if state == State::Open && !draft {
            ci_fixture()
        } else {
            fixture()
        };
        let Ok(mut pr) = pr else {
            return;
        };
        pr.number = number;
        pr.url = PullRequest::url_of(REPO, number);
        pr.title = title.into();
        pr.state = state;
        pr.is_draft = draft;
        if number == 1455 {
            if case == "pull-requests-auto" {
                view.rail_merge.seed_preview_auto(pane, &pr);
            }
            view.seed_chat_own_pull_request(pane, pr);
            continue;
        }
        let input = Input {
            checkout: None,
            repo_key: Some("/preview/.git".into()),
            branch: format!("preview-{number}"),
        };
        view.menu.pr_cache.seed(input, pr, now);
    }
}

/// The checkout `pull-requests-ci` runs in, on the default branch.
const MAIN_CHECKOUT: &str = "/projects/sheprd"; // i18n: data

/// Runs the chat in [`MAIN_CHECKOUT`].
fn on_main(transcript: &mut Transcript) {
    transcript.session = Some(sheprd_chat_protocol::SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: Some(MAIN_CHECKOUT.into()),
        id: "preview-main".into(), // i18n: data
        title: None,
    });
}

/// What the default branch's CI read found for [`MAIN_CHECKOUT`].
#[cfg(feature = "mockup")]
fn seed_main_ci(ci: &mut crate::chat::main_ci::MainCi) {
    use sheprd_github::pull_request::{Outcome, branch_fixture};
    let checks = branch_fixture(
        "main",
        &[
            ("Rust checks (macos-26)", Outcome::Passed), // i18n: data
            ("Rust checks (ubuntu-24.04)", Outcome::Failed), // i18n: data
            ("iOS build", Outcome::Pending),             // i18n: data
            ("Android tests and APK build", Outcome::Passed), // i18n: data
            ("Workflow Security", Outcome::Passed),      // i18n: data
        ],
    );
    ci.seed(MAIN_CHECKOUT, checks);
}
