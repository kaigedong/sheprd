//! `pr_land` end to end, against a GitHub that changes as it is acted on:
//! commit `a…` fails CI and has a finding, the agent's turn pushes `b…`,
//! whose review must be asked for, and then it is green.

use super::*;
use crate::{drive::Drive, herdr::Herdr, settings::Settings, testing::write_executable};
use sheprd_automation::report::RunInput;
use std::{fs, path::PathBuf};

const BEFORE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

const GH: &str = r#"#!/bin/sh
echo "gh $*" | tr '\n' ' ' >> '{dir}/calls.txt'; echo >> '{dir}/calls.txt'
sha=$(cat '{dir}/head'); state=$(cat '{dir}/state')
if [ "$sha" = '{before}' ]; then ci=FAILURE; score=3; else ci=SUCCESS; score=5; fi
reviewed=$(cat '{dir}/reviewed')
author='{"__typename":"Bot","login":"greptile-apps"}'
summary="{\"id\":\"g\",\"updatedAt\":\"$reviewed\",\"author\":$author,\"body\":\"Confidence Score: $score/5\\nLast reviewed commit: [x](https://github.com/org/app/commit/$reviewed)\"}"
case "$*" in
  *"comments(last: 100, before"*)
    printf '%s\n' '{"data":{"viewer":{"login":"me"},"repository":{"pullRequest":{"comments":{"pageInfo":{"hasPreviousPage":false},"nodes":[]}}}}}' ;;
  *resolveReviewThread*) touch '{dir}/resolved'; printf '%s\n' '{"data":{}}' ;;
  *reviewThreads*)
    if [ -e '{dir}/resolved' ]; then threads=; else
      threads="{\"id\":\"T1\",\"isResolved\":false,\"path\":\"src/lib.rs\",\"line\":3,\"comments\":{\"totalCount\":1,\"nodes\":[{\"databaseId\":11,\"author\":$author,\"body\":\"<b>Off by one</b>\"}]}}"; fi
    printf '%s\n' "{\"data\":{\"repository\":{\"pullRequest\":{\"state\":\"$state\",\"isDraft\":false,\"headRefOid\":\"$sha\",\"isInMergeQueue\":false,\"autoMergeRequest\":null,\"comments\":{\"nodes\":[]},\"reviewThreads\":{\"nodes\":[$threads]},\"commits\":{\"nodes\":[{\"commit\":{\"checkSuites\":{\"nodes\":[{\"status\":\"COMPLETED\",\"conclusion\":\"$ci\",\"workflowRun\":{\"databaseId\":5,\"workflow\":{\"name\":\"CI\"}}}]}}}]}}}}}" ;;
  *graphql*)
    pr="{\"state\":\"$state\",\"number\":12,\"title\":\"PR 12\",\"url\":\"https://github.com/org/app/pull/12\",\"headRefName\":\"feat/pr12\",\"baseRefName\":\"main\",\"headRefOid\":\"$sha\",\"isCrossRepository\":false,\"headRepositoryOwner\":{\"login\":\"org\"},\"baseRepository\":{\"owner\":{\"login\":\"org\"}},\"reviewDecision\":null,\"mergeStateStatus\":\"CLEAN\",\"commits\":{\"nodes\":[{\"commit\":{\"statusCheckRollup\":{\"state\":\"$ci\",\"contexts\":{\"nodes\":[{\"__typename\":\"CheckRun\",\"name\":\"test\",\"status\":\"COMPLETED\",\"conclusion\":\"$ci\"}]}}}}]},\"comments\":{\"nodes\":[$summary]},\"reviews\":{\"nodes\":[]}}"
    case "$*" in
      *number=12*) printf '%s\n' "{\"data\":{\"repository\":{\"pullRequest\":$pr}}}" ;;
      *) printf '%s\n' "{\"data\":{\"repository\":{\"pullRequests\":{\"pageInfo\":{\"hasNextPage\":false},\"nodes\":[$pr]}}}}" ;;
    esac ;;
  *actions/runs/5/jobs*) printf '%s\n' '{"jobs":[{"id":77,"name":"test","conclusion":"failure"},{"id":78,"name":"lint","conclusion":"success"}]}' ;;
  *"--job 77"*) printf 'test\tRun\t2026-12-11T07:20:40.26Z error: left != right\n' ;;
  *"pr merge"*) echo MERGED > '{dir}/state' ;;
  *) echo "not faked: $*" >&2; exit 1 ;;
esac
"#;

const HERDR: &str = r#"#!/bin/sh
case "$*" in
  *"status server"*) echo '{"status":"running","running":true}' ;;
  *"workspace list"*) echo '{"id":"1","result":{"workspaces":[]}}' ;;
  *"pane list"*) echo '{"id":"1","result":{"panes":[{"pane_id":"p12","cwd":"{worktree}","branch":"feat/pr12","agent":"claude","agent_status":"idle"}]}}' ;;
  *"agent prompt"*) echo "$*" >> '{dir}/prompts.txt'; [ -e '{dir}/no-push' ] || { git -C '{worktree}' -c user.name=t -c user.email=t@e.x -c commit.gpgsign=false commit -q --allow-empty -m fix; git -C '{worktree}' rev-parse HEAD > '{dir}/head'; }
    echo '{"id":"1","result":{"type":"agent_prompted"}}' ;;
  *) echo '{"id":"1","error":{"code":"unknown","message":"not faked"}}' >&2; exit 1 ;;
esac
"#;

const SHEPRD: &str = r#"#!/bin/sh
echo "sheprd $*" >> '{dir}/calls.txt'
cp '{dir}/head' '{dir}/reviewed'
echo '[]'
"#;

struct Host {
    fixture: Fixture,
    dir: PathBuf,
    repo: PathBuf,
    worktree: PathBuf,
    settings: Settings,
    drive: Drive,
}

impl Host {
    fn new() -> Self {
        let fixture = Fixture::new();
        let repo = fixture.repo();
        let dir = fixture.root().join("github");
        fs::create_dir_all(&dir).unwrap();
        git(
            &repo,
            &["remote", "add", "origin", "https://github.com/org/app.git"],
        );
        let worktree = dir.join("wt-12");
        let path = worktree.to_str().unwrap();
        git(&repo, &["worktree", "add", "-q", "-b", "feat/pr12", path]);
        let place = |name: &str, text: &str| {
            let program = dir.join(name);
            write_executable(
                &program,
                &text
                    .replace("{dir}", dir.to_str().unwrap())
                    .replace("{worktree}", path)
                    .replace("{before}", BEFORE),
            );
            program
        };
        for (name, text) in [("head", BEFORE), ("reviewed", BEFORE), ("state", "OPEN")] {
            fs::write(dir.join(name), format!("{text}\n")).unwrap();
        }
        let herdr = place("land-herdr", HERDR);
        let mut settings = fixture.settings();
        settings.gh = Some(place("land-gh", GH));
        settings.sheprd = Some(place("land-sheprd", SHEPRD));
        settings.herdr = Some(herdr.clone());
        Self {
            drive: Drive::Herdr(Herdr::new(Some(herdr), None)),
            fixture,
            dir,
            repo,
            worktree,
            settings,
        }
    }

    /// Runs the built-in sample, past the merge queue.
    fn run(&self, input: Option<RunInput>) -> (i64, Ended) {
        let sample = sheprd_automation::samples::find("approve-and-merge").unwrap();
        let text = sample
            .source
            .replace("bypass_queue = false", "bypass_queue = true")
            // This Herdr shows no notifications.
            .replace("notify(", "local _ = (");
        assert_ne!(text, sample.source);
        self.run_source(&text, input)
    }

    fn run_source(&self, text: &str, input: Option<RunInput>) -> (i64, Ended) {
        let script = self.repo.join(".herdr/automations/land.luau");
        fs::write(&script, text).unwrap();
        let source = Source::read(&script).unwrap();
        let path = script.to_string_lossy().into_owned();
        let run = self
            .fixture
            .store()
            .start_run(&NewRun {
                path: path.clone(),
                name: source.name.clone(),
                trigger: 0,
                trigger_name: None,
                reason: Reason::Manual,
                scheduled: None,
                hash: source.hash.clone(),
                started_at: now(),
                input: input.clone(),
            })
            .unwrap()
            .unwrap();
        let job = Job {
            on_pr: false,
            run,
            path,
            repo: Some(self.repo.clone()),
            source,
            worktree: None,
            trigger: 0,
            date: "2026-12-11".to_owned(),
            time: "09:00".to_owned(),
            input,
            stop: Arc::new(AtomicBool::new(false)),
        };
        let ended = execute(
            &self.fixture.paths,
            &self.settings,
            &self.drive,
            &Arc::default(),
            &job,
        )
        .unwrap();
        (run, ended)
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.dir.join(name)).unwrap_or_default()
    }

    fn step(&self, run: i64) -> (StepState, String) {
        let step = self.fixture.store().steps(run).unwrap().remove(0);
        (step.state, step.log_tail)
    }

    /// The badge of the one panel the worktree's chats are left with.
    fn badge(&self) -> String {
        let base = self.fixture.paths.worktree_rail.clone().unwrap();
        let root = sheprd_chat_protocol::worktree_rail::resolve_worktree_root(&self.worktree);
        let mut panels = sheprd_chat_protocol::worktree_rail::list_in(&base, &root).unwrap();
        assert_eq!(panels.len(), 1, "{panels:?}");
        panels.remove(0).panel.badge.unwrap().text
    }
}

#[test]
fn an_approved_pr_is_fixed_in_one_turn_and_merged() {
    let host = Host::new();
    let (run, ended) = host.run(Some(RunInput::pr_pane("p12")));
    assert_eq!(ended.state, RunState::Completed, "{:?}", ended.detail);
    let (state, line) = host.step(run);
    assert_eq!(state, StepState::Succeeded, "{line}");
    // The agent's own commit, made in its turn.
    let after = host.read("head").trim().to_owned();
    assert_eq!(
        line,
        format!("#12: merged at {}, after 1 agent turn", &after[..9])
    );

    // One turn, with the log and the finding already in it.
    let prompts = host.read("prompts.txt");
    assert_eq!(prompts.matches("I approved PR #12").count(), 1, "{prompts}");
    assert!(prompts.contains("error: left != right"), "{prompts}");
    assert!(
        prompts.contains("src/lib.rs:3 (ID 11)\nOff by one"),
        "{prompts}"
    );
    assert!(prompts.contains("Greptile 3/5"), "{prompts}");

    let calls = host.read("calls.txt");
    assert!(
        calls.contains("sheprd pr greptile https://github.com/org/app/pull/12 --branch main"),
        "{calls}"
    );
    assert!(calls.contains("thread=T1"), "{calls}");
    let merge =
        format!("gh pr merge 12 --repo org/app --merge --match-head-commit {after} --admin");
    assert_eq!(calls.matches(&merge).count(), 1, "{calls}");
    assert!(!calls.contains("run rerun"), "{calls}");
    assert_eq!(host.badge(), "merged");
}

#[test]
fn it_merges_nothing_unless_a_pr_was_picked() {
    let host = Host::new();
    let (run, _) = host.run(None);
    let (state, line) = host.step(run);
    assert_eq!(state, StepState::Failed);
    assert!(line.contains("only a pull request you picked"), "{line}");
    assert!(!host.read("calls.txt").contains("pr merge"));
    assert!(host.read("prompts.txt").is_empty());
}

#[test]
fn an_agent_that_pushes_nothing_gives_it_back_to_the_person() {
    let host = Host::new();
    // Its reruns fail the same way, so the failure is the pull request's.
    fs::write(host.dir.join("no-push"), "").unwrap();
    let gh = host.settings.gh.clone().unwrap();
    let text = fs::read_to_string(&gh).unwrap().replace(
        "*\"pr merge\"*)",
        "*\"run rerun 5 --failed\"*) ;;\n  *\"pr merge\"*)",
    );
    write_executable(&gh, &text);
    let (run, ended) = host.run(Some(RunInput::pr_pane("p12")));
    // The script handles it: handing a PR back is no failure that pauses it.
    assert_eq!(ended.state, RunState::Completed, "{:?}", ended.detail);
    let (state, line) = host.step(run);
    assert_eq!(state, StepState::Failed);
    assert!(line.contains("the agent pushed no fix"), "{line}");
    let calls = host.read("calls.txt");
    assert_eq!(calls.matches("run rerun 5 --failed").count(), 1, "{calls}");
    assert!(!calls.contains("pr merge"), "{calls}");
    assert_eq!(host.badge(), "needs you");
}

#[test]
fn a_push_by_anyone_but_the_agent_is_never_merged() {
    let host = Host::new();
    // The agent's turn makes no commit; someone pushes meanwhile.
    let herdr = host.settings.herdr.clone().unwrap();
    let text = fs::read_to_string(&herdr).unwrap().replace(
        "[ -e",
        &format!(
            "echo {} > '{}/head'; [ -e",
            "c".repeat(40),
            host.dir.display()
        ),
    );
    fs::write(host.dir.join("no-push"), "").unwrap();
    write_executable(&herdr, &text);
    let (run, _) = host.run(Some(RunInput::pr_pane("p12")));
    let (state, line) = host.step(run);
    assert_eq!(state, StepState::Failed);
    assert!(line.contains("which the agent did not make"), "{line}");
    assert!(!host.read("calls.txt").contains("pr merge"));
}

#[test]
fn a_push_while_an_earlier_step_waits_is_not_approved() {
    let host = Host::new();
    let sample = sheprd_automation::samples::find("approve-and-merge").unwrap();
    // A check before it refreshes the pass's values; someone pushes then,
    // after the run picked the pull request (the first read).
    let gh = host.settings.gh.clone().unwrap();
    let text = fs::read_to_string(&gh).unwrap().replace(
        "  *graphql*)",
        &format!(
            "  *graphql*)\n    echo >> '{dir}/reads'; [ \"$(wc -l < '{dir}/reads')\" -eq 2 ] && {{ echo {c} > '{dir}/head'; sha={c}; ci=SUCCESS; }}",
            dir = host.dir.display(),
            c = "c".repeat(40),
        ),
    );
    write_executable(&gh, &text);
    let source = sample
        .source
        .replace(
            "local landed = pr_land",
            "pr_check(\"no_conflicts\")\n  local landed = pr_land",
        )
        .replace("notify(", "local _ = (");
    let (run, _) = host.run_source(&source, Some(RunInput::pr_pane("p12")));
    let steps = host.fixture.store().steps(run).unwrap();
    let land = steps.last().unwrap();
    assert_eq!(land.state, StepState::Failed, "{}", land.log_tail);
    assert!(
        land.log_tail.contains("which the agent did not make"),
        "{}",
        land.log_tail
    );
    assert!(!host.read("calls.txt").contains("pr merge"));
}
