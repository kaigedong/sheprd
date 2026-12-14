use super::*;
use crate::github::{GreptileReview, land::Security};

const DAY: u64 = 24 * 60 * 60;

fn pr(head: &str) -> PullRequest {
    PullRequest {
        number: 7,
        title: "feat: x".to_owned(),
        url: "https://github.com/org/app/pull/7".to_owned(),
        head_branch: "feat/x".to_owned(),
        base_branch: "main".to_owned(),
        head_sha: head.to_owned(),
        cross_repository: false,
        head_owner: Some("org".to_owned()),
        base_owner: Some("org".to_owned()),
        review_decision: None,
        merge_state: Some("BLOCKED".to_owned()),
        failed_checks: Vec::new(),
        pending_checks: Vec::new(),
        cancelled_checks: Vec::new(),
        ci_state: Some("SUCCESS".to_owned()),
        greptile_pending: false,
        greptile: Some(review(head, 5)),
    }
}

fn review(commit: &str, score: u8) -> GreptileReview {
    GreptileReview {
        score,
        fingerprint: format!("{commit}:{score}"),
        commit: Some(commit.to_owned()),
    }
}

fn standing(head: &str) -> Standing {
    Standing {
        state: State::Open,
        draft: false,
        head_sha: head.to_owned(),
        queued: false,
        workflows: vec![workflow(1, "SUCCESS")],
        conversations: Vec::new(),
        security: None,
        summary: None,
    }
}

fn workflow(run: u64, conclusion: &str) -> Workflow {
    Workflow {
        run,
        name: "CI".to_owned(),
        running: false,
        conclusion: Some(conclusion.to_owned()),
    }
}

fn conversation(id: &str, by_bot: bool) -> Conversation {
    Conversation {
        id: id.to_owned(),
        path: "src/lib.rs".to_owned(),
        line: Some(3),
        author: if by_bot { "greptile-apps" } else { "sam" }.to_owned(),
        by_bot,
        comment: 11,
        comments: 1,
        body: "a bug".to_owned(),
        people: Vec::new(),
    }
}

fn red(head: &str) -> (PullRequest, Standing) {
    (
        PullRequest {
            failed_checks: vec!["test".to_owned()],
            ci_state: Some("FAILURE".to_owned()),
            ..pr(head)
        },
        Standing {
            workflows: vec![workflow(1, "FAILURE")],
            ..standing(head)
        },
    )
}

fn memory() -> Memory {
    Memory::new(
        Goal {
            ci: true,
            greptile: true,
            rounds: 2,
            has_agent: true,
        },
        "a".to_owned(),
        0,
    )
}

fn stopped(next: Next) -> String {
    match next {
        Next::Stop(reason) => reason,
        other => panic!("expected a stop, got {other:?}"),
    }
}

fn work(next: Next) -> Work {
    match next {
        Next::Ask(work) => work,
        other => panic!("expected a prompt, got {other:?}"),
    }
}

fn waits(next: &Next) -> bool {
    matches!(next, Next::Wait(_))
}

#[test]
fn a_green_pull_request_merges_without_a_turn_after_a_second_look() {
    let mut memory = memory();
    assert!(waits(&memory.next(Some(&pr("a")), &standing("a"), 1)));
    assert!(waits(&memory.next(Some(&pr("a")), &standing("a"), 5)));
    assert_eq!(memory.next(Some(&pr("a")), &standing("a"), 31), Next::Merge);
    assert_eq!(memory.rounds(), 0);
}

#[test]
fn a_check_starting_between_the_two_looks_starts_the_wait_over() {
    let mut memory = memory();
    assert!(waits(&memory.next(Some(&pr("a")), &standing("a"), 1)));
    // Its checks all passed, but the workflow has jobs still to list.
    let mut going = standing("a");
    going.workflows[0].running = true;
    assert!(waits(&memory.next(Some(&pr("a")), &going, 31)));
}

#[test]
fn it_waits_for_everything_before_spending_a_turn() {
    let mut memory = memory();
    let (mut failing, standing) = red("a");
    failing.pending_checks = vec!["windows".to_owned()];
    assert!(waits(&memory.next(Some(&failing), &standing, 1)));
    // CI is in; Greptile is not.
    failing.pending_checks.clear();
    failing.greptile = None;
    assert!(waits(&memory.next(Some(&failing), &standing, 2)));
    // Both are: one prompt has both.
    failing.greptile = Some(review("a", 3));
    let standing = Standing {
        conversations: vec![conversation("T1", true)],
        ..standing
    };
    let work = work(memory.next(Some(&failing), &standing, 3));
    assert_eq!(work.failed_checks, ["test"]);
    assert_eq!(work.failed_runs, [1]);
    assert_eq!(work.score, Some(3));
    assert_eq!(work.conversations.len(), 1);
    assert!(!work.only_ci());
}

#[test]
fn conflicts_go_to_the_agent_at_once() {
    let mut memory = memory();
    let conflicting = PullRequest {
        merge_state: Some("DIRTY".to_owned()),
        ci_state: None,
        greptile: None,
        ..pr("a")
    };
    let work = work(memory.next(Some(&conflicting), &standing("a"), 1));
    assert!(work.conflicts);
    assert!(work.failed_checks.is_empty());
}

#[test]
fn a_commit_nobody_asked_for_is_not_approved() {
    let mut memory = memory();
    let reason = stopped(memory.next(Some(&pr("b")), &standing("b"), 1));
    assert!(reason.contains("after you approved a"), "{reason}");
}

#[test]
fn the_agent_s_push_is_approved_but_no_later_one() {
    let mut memory = memory();
    let (failing, red) = red("a");
    let asked = work(memory.next(Some(&failing), &red, 1));
    memory.answered(&asked, 100, Some("b".to_owned()));
    // GitHub has not shown the push yet.
    assert!(waits(&memory.next(Some(&failing), &red, 101)));
    assert!(waits(&memory.next(Some(&pr("b")), &standing("b"), 130)));
    assert_eq!(
        memory.next(Some(&pr("b")), &standing("b"), 160),
        Next::Merge
    );
    stopped(memory.next(Some(&pr("c")), &standing("c"), 190));
}

#[test]
fn a_failure_the_agent_leaves_alone_runs_again_once() {
    let mut memory = memory();
    let (failing, red) = red("a");
    let asked = work(memory.next(Some(&failing), &red, 1));
    memory.answered(&asked, 100, None);
    assert_eq!(memory.next(Some(&failing), &red, 200), Next::Rerun(vec![1]));
    memory.reran(200);
    // GitHub still shows the old failure for a moment.
    assert!(waits(&memory.next(Some(&failing), &red, 205)));
    let reason = stopped(memory.next(Some(&failing), &red, 400));
    assert!(reason.contains("pushed no fix"), "{reason}");
}

#[test]
fn a_re_run_before_any_turn_still_leaves_the_agent_its_turn() {
    let mut memory = memory();
    let (failing, red) = red("a");
    memory.reran(10);
    assert!(work(memory.next(Some(&failing), &red, 200)).only_ci());
}

#[test]
fn cancelled_jobs_run_again_without_the_agent() {
    let mut memory = memory();
    let cancelled = PullRequest {
        cancelled_checks: vec!["test".to_owned()],
        ci_state: Some("FAILURE".to_owned()),
        ..pr("a")
    };
    let standing = Standing {
        workflows: vec![workflow(4, "CANCELLED")],
        ..standing("a")
    };
    assert_eq!(
        memory.next(Some(&cancelled), &standing, 1),
        Next::Rerun(vec![4])
    );
}

#[test]
fn a_superseded_run_is_not_run_again() {
    let mut memory = memory();
    let (failing, _) = red("a");
    let standing = Standing {
        workflows: vec![workflow(4, "CANCELLED"), workflow(9, "FAILURE")],
        ..standing("a")
    };
    assert_eq!(
        work(memory.next(Some(&failing), &standing, 1)).failed_runs,
        [9]
    );
}

#[test]
fn a_stale_score_asks_for_a_review_and_never_merges() {
    let mut memory = memory();
    let stale = PullRequest {
        greptile: Some(review("old", 5)),
        ..pr("a")
    };
    assert!(waits(&memory.next(Some(&stale), &standing("a"), 10)));
    assert_eq!(
        memory.next(Some(&stale), &standing("a"), STARTS_AFTER_CI),
        Next::RequestReview
    );
    memory.requested(&stale, 200);
    assert!(waits(&memory.next(Some(&stale), &standing("a"), 230)));
    let reason = stopped(memory.next(Some(&stale), &standing("a"), 200 + REVIEW_TAKES));
    assert!(reason.contains("did not review"), "{reason}");
}

#[test]
fn a_security_review_must_be_of_this_commit_and_readable() {
    let security = |commit: &str, safe| Standing {
        security: Some(Security {
            commit: Some(commit.to_owned()),
            safe,
            body: String::new(),
        }),
        ..standing("a")
    };
    assert!(waits(&memory().next(
        Some(&pr("a")),
        &security("old", Some(true)),
        1
    )));
    stopped(memory().next(Some(&pr("a")), &security("a", None), 1));
    assert!(work(memory().next(Some(&pr("a")), &security("a", Some(false)), 1)).unsafe_to_merge);
}

#[test]
fn conversations_resolve_once_dealt_with() {
    let mut memory = memory();
    let open = Standing {
        conversations: vec![conversation("T1", true), conversation("T2", true)],
        ..standing("a")
    };
    // Greptile gave 5/5 and still left findings: they count.
    let asked = work(memory.next(Some(&pr("a")), &open, 1));
    memory.answered(&asked, 100, None);
    // It called T1 wrong and pushed nothing for T2.
    let mut replied = open.clone();
    replied.conversations[0].comments = 2;
    assert_eq!(
        memory.next(Some(&pr("a")), &replied, 200),
        Next::Resolve(vec!["T1".to_owned()])
    );
    replied.conversations.remove(0);
    stopped(memory.next(Some(&pr("a")), &replied, 210));
    // Had it pushed, both would be dealt with; a new one would not.
    let mut memory = self::memory();
    let asked = work(memory.next(Some(&pr("a")), &open, 1));
    memory.answered(&asked, 100, Some("b".to_owned()));
    let pushed = Standing {
        conversations: vec![conversation("T2", true), conversation("T3", true)],
        ..standing("b")
    };
    assert_eq!(
        memory.next(Some(&pr("b")), &pushed, 400),
        Next::Resolve(vec!["T2".to_owned()])
    );
}

#[test]
fn a_low_score_the_agent_disputes_gets_one_more_review() {
    let mut memory = memory();
    let low = PullRequest {
        greptile: Some(review("a", 4)),
        ..pr("a")
    };
    let asked = work(memory.next(Some(&low), &standing("a"), 1));
    memory.answered(&asked, 100, None);
    assert_eq!(
        memory.next(Some(&low), &standing("a"), 200),
        Next::RequestReview
    );
    memory.requested(&low, 200);
    // The same review is not the answer to the request.
    assert!(waits(&memory.next(Some(&low), &standing("a"), 300)));
    let mut again = low;
    again.greptile = Some(GreptileReview {
        fingerprint: "new".to_owned(),
        ..review("a", 4)
    });
    stopped(memory.next(Some(&again), &standing("a"), 400));
}

#[test]
fn people_and_drafts_stop_it() {
    let theirs = Standing {
        conversations: vec![conversation("T1", false)],
        ..standing("a")
    };
    assert!(stopped(memory().next(Some(&pr("a")), &theirs, 1)).contains("sam"));
    let changes = PullRequest {
        review_decision: Some("CHANGES_REQUESTED".to_owned()),
        ..pr("a")
    };
    stopped(memory().next(Some(&changes), &standing("a"), 1));
    let draft = Standing {
        draft: true,
        ..standing("a")
    };
    stopped(memory().next(Some(&pr("a")), &draft, 1));
}

#[test]
fn a_commit_without_checks_never_merges() {
    let mut memory = memory();
    let bare = PullRequest {
        ci_state: None,
        ..pr("a")
    };
    let none = Standing {
        workflows: Vec::new(),
        ..standing("a")
    };
    assert!(waits(&memory.next(Some(&bare), &none, 1)));
    assert!(stopped(memory.next(Some(&bare), &none, DAY)).contains("no check ran"));
}

#[test]
fn it_gives_up_after_its_rounds_and_without_an_agent() {
    let mut memory = memory();
    for (round, head) in ["a", "b"].into_iter().enumerate() {
        let (failing, red) = red(head);
        let at = round as u64 * 1_000;
        let asked = work(memory.next(Some(&failing), &red, at));
        memory.answered(&asked, at + 10, Some(["b", "c"][round].to_owned()));
    }
    let (failing, red) = red("c");
    let reason = stopped(memory.next(Some(&failing), &red, 3_000));
    assert!(reason.contains("after 2 agent turns"), "{reason}");
    let mut alone = Memory::new(
        Goal {
            ci: true,
            greptile: true,
            rounds: 2,
            has_agent: false,
        },
        "c".to_owned(),
        0,
    );
    assert!(stopped(alone.next(Some(&failing), &red, 1)).contains("no open agent"));
}

#[test]
fn a_queued_merge_waits_and_one_put_out_stops() {
    let mut memory = memory();
    memory.merging(100);
    let queued = Standing {
        queued: true,
        ..standing("a")
    };
    assert!(waits(&memory.next(Some(&pr("a")), &queued, DAY)));
    assert!(waits(&memory.next(Some(&pr("a")), &standing("a"), 110)));
    stopped(memory.next(Some(&pr("a")), &standing("a"), DAY));
    let merged = Standing {
        state: State::Merged,
        ..standing("a")
    };
    assert_eq!(memory.next(None, &merged, DAY), Next::Merged);
}

#[test]
fn only_the_agent_s_own_commit_is_approved_after_its_turn() {
    // It pushed nothing; someone else did while the run waited.
    let mut memory = memory();
    let (failing, red) = red("a");
    let asked = work(memory.next(Some(&failing), &red, 1));
    memory.answered(&asked, 100, None);
    let reason = stopped(memory.next(Some(&pr("x")), &standing("x"), 500));
    assert!(reason.contains("which the agent did not make"), "{reason}");
    // It pushed b; x came instead.
    let mut memory = self::memory();
    let asked = work(memory.next(Some(&failing), &red, 1));
    memory.answered(&asked, 100, Some("b".to_owned()));
    stopped(memory.next(Some(&pr("x")), &standing("x"), 120));
}

#[test]
fn anything_but_green_between_the_two_looks_starts_the_wait_over() {
    let mut memory = memory();
    assert!(waits(&memory.next(Some(&pr("a")), &standing("a"), 0)));
    let reviewing = PullRequest {
        greptile_pending: true,
        ..pr("a")
    };
    assert!(waits(&memory.next(Some(&reviewing), &standing("a"), 30)));
    // Green again: a first look, not the second.
    assert!(waits(&memory.next(Some(&pr("a")), &standing("a"), 60)));
    assert_eq!(memory.next(Some(&pr("a")), &standing("a"), 90), Next::Merge);
}

#[test]
fn a_person_s_reply_on_a_bot_finding_stops_it() {
    let mut found = conversation("T1", true);
    found.people = vec!["eve".to_owned()];
    let open = Standing {
        conversations: vec![found],
        ..standing("a")
    };
    assert!(stopped(memory().next(Some(&pr("a")), &open, 1)).contains("eve replied"));
}
