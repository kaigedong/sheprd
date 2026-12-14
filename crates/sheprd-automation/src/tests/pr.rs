//! `sheprd.on_pr`: a pull request reaching a state on GitHub fires the
//! handler for it.
use super::*;
use crate::{PrEvent, PrScope, report::ForEach};

#[test]
fn on_pr_is_a_pr_trigger_on_failed_ci_by_default() {
    let script = load("sheprd.on_pr(function(fire) notify(fire.pr.url) end)").unwrap();
    let trigger = &script.triggers()[0];
    assert_eq!(trigger.for_each, Some(ForEach::Pr));
    assert_eq!(
        trigger.schedule,
        Schedule::PullRequest {
            on: PrEvent::CiFailed,
            prs: PrScope::WithAgent,
        }
    );
    let text = plan("sheprd.on_pr(function(fire) notify(fire.pr.url) end)").to_string();
    assert!(text.contains("when CI fails on a PR"), "{text}");
    assert!(text.contains("that have an opened agent"), "{text}");
}

#[test]
fn on_pr_takes_each_state_and_every_pull_request() {
    for on in [
        PrEvent::Approved,
        PrEvent::ChangesRequested,
        PrEvent::CheckFailed,
        PrEvent::CiFailed,
        PrEvent::CiPassed,
        PrEvent::Conflicts,
    ] {
        let body = format!(
            r#"sheprd.on_pr({{ on = "{}", prs = "all" }}, function(fire) end)"#,
            on.name()
        );
        assert_eq!(
            load(&body).unwrap().triggers()[0].schedule,
            Schedule::PullRequest {
                on,
                prs: PrScope::All,
            }
        );
        assert!(plan(&body).to_string().contains("every open PR"));
    }
}

#[test]
fn on_pr_binds_a_pr_action_and_may_batch() {
    let script = load(
        r#"
local fix = sheprd.action({ name = "fix", accepts = "pr" }, function(fire) end)
sheprd.on_pr { action = fix, on = "ci_failed" }
sheprd.on_pr { action = fix, on = "conflicts", name = "rebase" }
sheprd.on_pr({ batch = true, name = "digest" }, function(fire) notify("{batch_count}") end)
"#,
    )
    .unwrap();
    let triggers = script.triggers();
    assert_eq!(triggers.len(), 3);
    assert!(
        triggers
            .iter()
            .all(|trigger| trigger.for_each == Some(ForEach::Pr)
                && matches!(trigger.schedule, Schedule::PullRequest { .. }))
    );
    assert!(triggers[2].batch);
}

#[test]
fn on_pr_refuses_other_inputs_and_bad_options() {
    for body in [
        r#"sheprd.on_pr({ accepts = "space" }, function(fire) end)"#,
        r#"sheprd.on_pr({ on = "merged" }, function(fire) end)"#,
        r#"sheprd.on_pr({ prs = "forks" }, function(fire) end)"#,
        r#"sheprd.on_pr({ debounce = "30s" }, function(fire) end)"#,
        r#"sheprd.on_pr({ on = "ci_failed" })"#,
        r#"sheprd.action({ name = "s", accepts = "space" }, function(fire) end)
sheprd.on_pr { action = "s" }"#,
    ] {
        assert!(
            matches!(
                refusal(load(body)),
                Refusal::Invalid {
                    function: "sheprd.on_pr",
                    ..
                }
            ),
            "{body}"
        );
    }
}

#[test]
fn pr_land_shows_that_it_merges_and_how() {
    let body = |options: &str| {
        format!(
            r#"sheprd.action({{ name = "land", accepts = "pr" }}, function() pr_land {{ {options} }} end)"#
        )
    };
    let text = plan(&body("")).to_string();
    assert!(
        text.contains("pr_land: waits for no conflicts, CI, Greptile 5/5, prompts the PR's agent up to 6 times to fix it, then MERGES the PR (merge)"),
        "{text}"
    );
    let text = plan(&body(
        r#"method = "squash", bypass_queue = true, rounds = 0, greptile = false"#,
    ))
    .to_string();
    assert!(
        text.contains("waits for no conflicts, CI, prompts no agent, then MERGES the PR (squash, as admin past the merge queue and branch rules)"),
        "{text}"
    );
    for options in [
        r#"method = "octopus""#,
        "rounds = 17",
        "ci = 1",
        "force = true",
    ] {
        assert!(
            matches!(
                refusal(Plan::build(&source(&body(options)), Limits::default())),
                Refusal::Invalid {
                    function: "pr_land",
                    ..
                }
            ),
            "{options}"
        );
    }
}

#[test]
fn pr_land_never_runs_on_a_schedule_or_without_one_pr() {
    let land = "function() pr_land {} end";
    for body in [
        format!(r#"sheprd.every("30m", {{ for_each = "pr" }}, {land})"#),
        format!(r#"sheprd.on_pr({{ on = "ci_passed" }}, {land})"#),
        format!(r#"sheprd.manual({land})"#),
        format!(r#"sheprd.manual({{ for_each = "pr", batch = true }}, {land})"#),
        format!(
            r#"local go = sheprd.action({{ name = "land", accepts = "pr" }}, {land})
sheprd.every("1h", {{ action = go }})"#
        ),
    ] {
        assert!(
            matches!(
                refusal(Plan::build(&source(&body), Limits::default())),
                Refusal::StepNeedsPickedPr("pr_land")
            ),
            "{body}"
        );
    }
}
