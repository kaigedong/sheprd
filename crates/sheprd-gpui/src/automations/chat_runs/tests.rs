use super::*;
use crate::automations::Action;
use sheprd_automation::report::{
    Daemon, Reason, RunDetail, ScriptStatus, StepRecord, Terminals, TriggerStatus, Usage,
};

pub(crate) const PATH: &str = "/Users/me/code/app/.herdr/automations/pr-gate.luau";

pub(crate) fn trigger(
    index: usize,
    name: Option<&str>,
    for_each: Option<ForEach>,
) -> TriggerStatus {
    TriggerStatus {
        index,
        name: name.map(str::to_owned),
        schedule: "every 30m".to_owned(),
        zone: String::new(),
        next: None,
        for_each,
        ..TriggerStatus::default()
    }
}

pub(crate) fn script(
    path: &str,
    repo: Option<&str>,
    state: ScriptState,
    triggers: Vec<TriggerStatus>,
) -> ScriptStatus {
    ScriptStatus {
        path: path.to_owned(),
        name: path
            .rsplit('/')
            .next()
            .and_then(|file| file.strip_suffix(".luau"))
            .unwrap_or(path)
            .to_owned(),
        repo: repo.map(str::to_owned),
        hash: "hash".to_owned(),
        state,
        reason: None,
        caps: None,
        triggers,
        plan: None,
        last_run: None,
        running: None,
        tokens_today: None,
    }
}

/// A host with one chat automation in `/Users/me/code/app`.
pub(crate) fn status() -> Status {
    Status {
        protocol: 1,
        version: "1".to_owned(),
        daemon: Daemon {
            running: true,
            ..Daemon::default()
        },
        scripts: vec![script(
            PATH,
            Some("/Users/me/code/app"),
            ScriptState::Active,
            vec![trigger(0, Some("pr-gate"), Some(ForEach::Pr))],
        )],
        ..Status::default()
    }
}

pub(crate) fn step(
    position: u32,
    kind: &str,
    summary: &str,
    state: StepState,
    tail: &str,
) -> StepRecord {
    StepRecord {
        position,
        kind: kind.to_owned(),
        summary: summary.to_owned(),
        started_at: 100,
        finished_at: Some(110),
        state,
        exit: None,
        log_tail: tail.to_owned(),
        worktree: None,
        pane: None,
        terminals: Terminals::Herdr,
        usage: Usage::default(),
    }
}

pub(crate) fn detail(state: RunState, steps: Vec<StepRecord>) -> RunDetail {
    RunDetail {
        run: RunSummary {
            id: 7,
            script: PATH.to_owned(),
            name: "pr-gate".to_owned(),
            trigger: 0,
            trigger_name: Some("pr-gate".to_owned()),
            reason: Reason::Manual,
            scheduled: None,
            started_at: 100,
            finished_at: (state != RunState::Running).then_some(200),
            state,
            detail: None,
            steps: u32::try_from(steps.len()).unwrap_or(0),
            current_step: None,
            agents: 0,
            tokens: None,
            input: Some(RunInput::pr_pane("w1-p2")),
        },
        steps,
    }
}

/// The gate's three checks on #1862, Greptile below 5/5 and the agent told.
pub(crate) fn prompted() -> RunDetail {
    detail(
        RunState::Completed,
        vec![
            step(
                1,
                "pr_check",
                "#1862 · pr_check no_conflicts: no merge conflicts",
                StepState::Succeeded,
                "mergeable\n",
            ),
            step(
                2,
                "pr_check",
                "#1862 · pr_check ci_passed: CI passed, waits up to 30m while pending",
                StepState::Succeeded,
                "12 checks passed",
            ),
            step(
                3,
                "pr_check",
                "#1862 · pr_check greptile_5: Greptile 5/5",
                StepState::Failed,
                "Greptile 4/5\n\n",
            ),
            step(
                4,
                "prompt_agent",
                "#1862 · prompt_agent w1-p2, prompt 70 chars",
                StepState::Succeeded,
                "prompted",
            ),
        ],
    )
}

#[test]
fn a_chat_is_offered_approved_for_each_triggers_of_its_repository() {
    let mut status = status();
    status.scripts.push(script(
        "/Users/me/code/app/.herdr/automations/nightly.luau",
        Some("/Users/me/code/app"),
        ScriptState::Active,
        vec![trigger(0, None, None)],
    ));
    status.scripts.push(script(
        "/Users/me/code/app/.herdr/automations/waiting.luau",
        Some("/Users/me/code/app"),
        ScriptState::AwaitingApproval,
        vec![trigger(0, None, Some(ForEach::Pr))],
    ));
    status.scripts.push(script(
        "/Users/me/code/other/.herdr/automations/gate.luau",
        Some("/Users/me/code/other"),
        ScriptState::Active,
        vec![trigger(0, None, Some(ForEach::Pr))],
    ));
    let names = |cwd: Option<&str>| {
        offered(&status, cwd)
            .into_iter()
            .map(|automation| automation.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(Some("/Users/me/code/app")), ["pr-gate"]);
    assert_eq!(names(Some("/Users/me/code/app/crates/ui")), ["pr-gate"]);
    // Herdr's worktrees of the repository.
    assert_eq!(
        names(Some("/Users/me/.herdr/worktrees/app/fix-ci")),
        ["pr-gate"]
    );
    assert_eq!(
        names(Some("/Users/me/.herdr/worktrees/application/x")),
        Vec::<String>::new()
    );
    assert_eq!(
        names(Some("/Users/me/code/application")),
        Vec::<String>::new()
    );
    // A chat that does not say where it runs sees every one.
    assert_eq!(names(None), ["pr-gate", "gate"]);
}

#[test]
fn a_chat_is_offered_pane_pr_space_and_repo_actions_including_personal() {
    let mut status = status();
    status.scripts.push(script(
        "/Users/me/.config/herdr-automate/automations/personal-pane.luau",
        None,
        ScriptState::Active,
        vec![trigger(0, Some("summarize"), Some(ForEach::Pane))],
    ));
    status.scripts.push(script(
        "/Users/me/.config/herdr-automate/automations/personal-space.luau",
        None,
        ScriptState::Active,
        vec![trigger(0, Some("audit"), Some(ForEach::Space))],
    ));
    status.scripts.push(script(
        "/Users/me/.config/herdr-automate/automations/files-only.luau",
        None,
        ScriptState::Active,
        vec![trigger(0, Some("fmt"), Some(ForEach::File))],
    ));
    let list = offered(&status, Some("/Users/me/code/app"));
    let summary: Vec<(&str, ForEach)> = list.iter().map(|a| (a.name.as_str(), a.kind)).collect();
    assert_eq!(
        summary,
        [
            ("personal-pane", ForEach::Pane),
            ("pr-gate", ForEach::Pr),
            ("personal-space", ForEach::Space),
        ]
    );
}

#[test]
fn a_trigger_is_named_for_run_now_by_name_or_number() {
    let mut status = status();
    status.scripts[0].triggers = vec![
        trigger(0, None, None),
        trigger(1, None, Some(ForEach::Pr)),
        trigger(2, Some("strict"), Some(ForEach::Pr)),
    ];
    status.scripts[0].running = Some(3);
    let offered = offered(&status, None);
    assert_eq!(
        offered
            .iter()
            .map(|automation| (automation.name.as_str(), automation.trigger.as_str()))
            .collect::<Vec<_>>(),
        [("pr-gate", "2"), ("pr-gate · strict", "strict")]
    );
    assert!(offered.iter().all(|automation| automation.running));
}

#[test]
fn run_now_names_the_trigger_and_the_chat_pane() {
    let action = Action::RunNow {
        path: PATH.to_owned(),
        trigger: Some("pr-gate".to_owned()),
        input: Some(RunInput::pr_pane("w1-p2")),
    };
    assert_eq!(
        action.args(),
        ["run-now", PATH, "--trigger", "pr-gate", "--pane", "w1-p2"]
    );
    let all = Action::RunNow {
        path: PATH.to_owned(),
        trigger: None,
        input: None,
    };
    assert_eq!(all.args(), ["run-now", PATH]);
    let spaces = Action::RunNow {
        path: PATH.to_owned(),
        trigger: Some("review".to_owned()),
        input: Some(RunInput::spaces(vec!["w4Y".to_owned(), "w5W".to_owned()])),
    };
    assert_eq!(
        spaces.args(),
        [
            "run-now",
            PATH,
            "--trigger",
            "review",
            "--space",
            "w4Y",
            "--space",
            "w5W"
        ]
    );
}

#[test]
fn the_run_a_click_started_is_the_newest_for_its_pane_since() {
    let automation = &offered(&status(), None)[0];
    let pane = |pane: &str| RunInput::pr_pane(pane);
    let run = ChatRun::new(Machine::Local, automation, Some(pane("w1-p2")), 1_000);
    let summary = |id: i64, started_at: i64, input: Option<&str>| RunSummary {
        id,
        started_at,
        input: input.map(pane),
        ..detail(RunState::Running, Vec::new()).run
    };
    let runs = [
        summary(9, 1_001, None),
        summary(8, 1_000, Some("w1-p2")),
        summary(7, 990, Some("w1-p2")),
        summary(6, 500, Some("w1-p2")),
    ];
    assert_eq!(run.find(&runs).map(|run| run.id), Some(8));
    let all = ChatRun::new(Machine::Local, automation, None, 1_000);
    assert_eq!(all.find(&runs).map(|run| run.id), Some(9));
}

#[test]
fn the_strip_shows_each_check_and_that_the_agent_was_prompted() {
    let run = ChatRun::read_for_test(Machine::Local, "pr-gate", prompted());
    let strip = strip(&run);
    assert_eq!(strip.outcome, Outcome::Prompted);
    assert_eq!(strip.pr.as_deref(), Some("#1862"));
    assert_eq!(
        strip
            .checks
            .iter()
            .map(|check| (check.label.as_str(), check.detail.as_str(), check.mark))
            .collect::<Vec<_>>(),
        [
            ("Conflicts", "mergeable", Mark::Pass),
            ("CI", "12 checks passed", Mark::Pass),
            ("Greptile", "Greptile 4/5", Mark::Fail),
        ]
    );
}

#[test]
fn a_run_over_many_prs_names_each_check_s_pr_and_passes_without_an_agent() {
    let detail = detail(
        RunState::Completed,
        vec![
            step(
                1,
                "pr_check",
                "#1 · pr_check ci_passed: CI passed",
                StepState::Succeeded,
                "",
            ),
            step(
                2,
                "pr_check",
                "#2 · pr_check approved: approved by a reviewer",
                StepState::Running,
                "",
            ),
            step(
                3,
                "notify",
                "#2 · notify \"green\"",
                StepState::Succeeded,
                "",
            ),
        ],
    );
    let run = ChatRun::read_for_test(Machine::Local, "pr-gate", detail);
    let strip = strip(&run);
    assert_eq!(strip.outcome, Outcome::Passed);
    assert_eq!(strip.pr, None);
    assert_eq!(
        strip
            .checks
            .iter()
            .map(|check| (check.label.as_str(), check.mark))
            .collect::<Vec<_>>(),
        [("CI", Mark::Pass), ("#2 Approved", Mark::Wait)]
    );
}

#[test]
fn the_strip_keeps_the_last_checks_and_says_why_a_run_failed() {
    let steps = (1..=20)
        .map(|position| {
            step(
                position,
                "pr_check",
                &format!("#{position} · pr_check ci_passed"),
                StepState::Succeeded,
                "",
            )
        })
        .collect();
    let mut detail = detail(RunState::Halted, steps);
    detail.run.detail = Some("halted before step 21: ran past its wall time cap".to_owned());
    let run = ChatRun::read_for_test(Machine::Local, "pr-gate", detail);
    let strip = strip(&run);
    assert_eq!(strip.outcome, Outcome::Failed);
    assert_eq!(strip.checks.len(), MAX_CHECKS);
    assert_eq!(strip.checks[0].label, "#9 CI");
    assert_eq!(
        strip.detail.as_deref(),
        Some("halted before step 21: ran past its wall time cap")
    );
}

#[test]
fn a_run_not_listed_yet_is_starting_and_one_never_found_failed() {
    let automation = &offered(&status(), None)[0];
    let mut run = ChatRun::new(Machine::Local, automation, None, 1_000);
    assert_eq!(strip(&run).outcome, Outcome::Starting);
    assert!(!run.finished());
    run.lost = true;
    assert!(run.finished());
    let lost = strip(&run);
    assert_eq!(lost.outcome, Outcome::Failed);
    assert!(lost.detail.is_some());
}

#[test]
fn a_rerun_follows_only_a_newer_run_of_the_same_trigger() {
    let mut automation = offered(&status(), None)[0].clone();
    automation.last_run = Some(8);
    let run = ChatRun::new(Machine::Local, &automation, None, 1_000);
    let summary = |id: i64, trigger: usize| RunSummary {
        id,
        started_at: 1_000,
        trigger,
        input: None,
        ..detail(RunState::Running, Vec::new()).run
    };
    // The previous run, still listed, is not the one the click asked for.
    assert_eq!(run.find(&[summary(8, automation.index)]), None);
    // Nor is a run of another trigger of the script.
    assert_eq!(run.find(&[summary(9, automation.index + 1)]), None);
    assert_eq!(
        run.find(&[summary(9, automation.index)]).map(|run| run.id),
        Some(9)
    );
}

#[test]
fn a_run_over_before_it_is_listed_still_has_its_steps_read() {
    let automation = &offered(&status(), None)[0];
    let mut run = ChatRun::new(Machine::Local, automation, None, 1_000);
    let over = prompted();
    run.run = Some(over.run.id);
    run.summary = Some(over.run.clone());
    assert!(!run.finished(), "its steps are still to read");
    assert!(run.due(Instant::now()));
    assert_eq!(strip(&run).outcome, Outcome::Running);
    run.detail = Some(Arc::new(over));
    assert!(run.finished());
    assert_eq!(strip(&run).outcome, Outcome::Prompted);
}

#[test]
fn a_pull_request_left_unmerged_does_not_read_as_passed() {
    let land = |state, log: &str| {
        let run = ChatRun::read_for_test(
            Machine::Local,
            "approve-and-merge",
            detail(
                RunState::Completed,
                vec![step(
                    1,
                    "pr_land",
                    "#1862 · pr_land: waits for no conflicts, CI, Greptile 5/5",
                    state,
                    log,
                )],
            ),
        );
        strip(&run)
    };
    let merged = land(
        StepState::Succeeded,
        "#1862: merged at abc, after no agent turn",
    );
    assert_eq!(merged.outcome, Outcome::Passed);
    assert_eq!(merged.checks[0].mark, Mark::Pass);
    let left = land(StepState::Failed, "#1862: not merged: it is a draft");
    assert_eq!(left.outcome, Outcome::Failed);
    assert_eq!(left.checks[0].detail, "#1862: not merged: it is a draft");
}
