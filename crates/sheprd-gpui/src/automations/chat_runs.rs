//! Automations a chat can start on its own pull request: the approved
//! scripts whose trigger runs `for_each = "pr"`, which `herdr-automate
//! run-now --pane PANE` runs once, for the PR of the agent in that pane.
//! Each chat keeps the run it started last, read every [`EVERY`] while it
//! goes, so the strip over its composer can follow the checks it makes.

mod window;

#[cfg(test)]
pub(crate) mod tests;

use super::{Error, Machine};
use crate::{
    chat::{Route, Surface, Target},
    i18n::{Localize, fl},
};
use gpui::Task;
use sheprd_automation::report::{
    ForEach, RunDetail, RunInput, RunState, RunSummary, ScriptState, ScriptStatus, Status,
    StepState,
};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

/// How often a chat's run is read while it goes.
const EVERY: Duration = Duration::from_secs(2);
/// How long the run a click asked for is looked for before the strip says
/// it did not start.
const FIND_FOR: Duration = Duration::from_secs(60);
/// How far before the click a run may have started and still be the one
/// it asked for: the host's clock may lag this machine's.
const SKEW: i64 = 30;
/// The most check rows a strip shows; a run over many PRs shows its last.
pub(crate) const MAX_CHECKS: usize = 12;

/// This machine's time in Unix seconds.
fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

/// What a chat's Run asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    /// The PR of the agent in this chat's pane.
    #[default]
    Pane,
    /// Every open PR with an opened agent, as the trigger's schedule does.
    All,
}

/// One trigger a chat can start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChatAutomation {
    pub(crate) path: String,
    /// The script's name (or trigger title), with the trigger's name when the script has several.
    pub(crate) name: String,
    /// What `run-now --trigger` takes: the trigger's name, else its number.
    pub(crate) trigger: String,
    /// The trigger's index, which the runs it starts report.
    pub(crate) index: usize,
    /// What input kind the trigger accepts (`Pane`, `Pr`, `Space`, or `Repo`).
    pub(crate) kind: ForEach,
    /// The newest run of the script the host has reported, so a click
    /// follows only a run after it.
    pub(crate) last_run: Option<i64>,
    /// The trigger's schedule as people read it, such as `every 30m`.
    pub(crate) schedule: String,
    /// Whether the script is running now, which `run-now` would skip.
    pub(crate) running: bool,
}

/// Priority order for input kinds offered in a chat composer.
fn chat_kind_rank(kind: ForEach) -> Option<u8> {
    match kind {
        ForEach::Pane => Some(0),
        ForEach::Pr => Some(1),
        ForEach::Space => Some(2),
        ForEach::Repo => Some(3),
        ForEach::Issue | ForEach::File => None,
    }
}

/// The approved triggers `status` lists for a chat whose checkout is `cwd`:
/// `pane`, `pr`, `space`, and `repo` triggers from personal scripts or scripts
/// of the chat's repository (or every one when the chat does not say where it runs).
pub(crate) fn offered(status: &Status, cwd: Option<&str>) -> Vec<ChatAutomation> {
    let mut offered = Vec::new();
    for script in &status.scripts {
        if script.state != ScriptState::Active {
            continue;
        }
        let repo_ok = match (cwd, script.repo.as_deref()) {
            (_, None) => true,
            (Some(cwd), Some(repo)) => belongs(repo, cwd),
            (None, Some(_)) => true,
        };
        if !repo_ok {
            continue;
        }
        let triggers: Vec<_> = script
            .triggers
            .iter()
            .filter(|trigger| trigger.for_each.and_then(chat_kind_rank).is_some())
            .collect();
        let several = triggers.len() > 1;
        for trigger in triggers {
            let Some(kind) = trigger.for_each else {
                continue;
            };
            let name = if let Some(title) = &trigger.title {
                title.clone()
            } else {
                match (&trigger.name, several) {
                    (Some(trigger), true) => format!("{} · {trigger}", script.name),
                    _ => script.name.clone(),
                }
            };
            offered.push(ChatAutomation {
                path: script.path.clone(),
                name,
                trigger: trigger
                    .name
                    .clone()
                    .unwrap_or_else(|| (trigger.index + 1).to_string()),
                index: trigger.index,
                kind,
                last_run: last_run(status, script),
                schedule: trigger.schedule.clone(),
                running: script.running.is_some(),
            });
        }
    }
    offered.sort_by_key(|a| chat_kind_rank(a.kind).unwrap_or(u8::MAX));
    offered
}

/// The newest run of `script` that `status` names anywhere.
pub(crate) fn last_run(status: &Status, script: &ScriptStatus) -> Option<i64> {
    status
        .runs
        .iter()
        .filter(|run| run.script == script.path)
        .map(|run| run.id)
        .chain(script.last_run.as_ref().map(|run| run.id))
        .chain(script.running)
        .max()
}

/// Whether a chat in `cwd` works on the repository at `repo`: inside its
/// checkout, or in one of the worktrees Herdr makes for it
/// (`~/.herdr/worktrees/REPO/BRANCH`). Reading Git on the host would say
/// for sure, but drawing may not wait on a host.
pub(crate) fn belongs(repo: &str, cwd: &str) -> bool {
    let repo = repo.trim_end_matches('/');
    let cwd = cwd.trim_end_matches('/');
    if repo.is_empty() {
        return false;
    }
    if cwd == repo || cwd.starts_with(&format!("{repo}/")) {
        return true;
    }
    repo.rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .is_some_and(|name| format!("{cwd}/").contains(&format!("/.herdr/worktrees/{name}/")))
}

/// The machine whose `herdr-automate` drives the chat's pane.
pub(crate) fn machine_of(route: &Route) -> Option<Machine> {
    match route {
        Route::Local => Some(Machine::Local),
        Route::Ssh(target) => Some(Machine::Ssh(target.clone())),
        Route::Remote(target) => Machine::of(target),
    }
}

/// The chat's pane as `herdr-automate` names agents: a Herdr pane's ID, or
/// a herdr-core terminal's address, which its agent discovery lists.
pub(crate) fn automate_pane(target: &Target) -> String {
    match &target.surface {
        Surface::Herdr => target.pane_id.clone(),
        Surface::Core(terminal) | Surface::RemoteCore { terminal, .. } => {
            terminal.as_str().to_owned()
        }
    }
}

/// The run a chat started, and what was read of it.
pub(crate) struct ChatRun {
    pub(crate) machine: Machine,
    pub(crate) path: String,
    pub(crate) name: String,
    /// The pane `run-now --pane` named; `None` for every open PR.
    pub(crate) input: Option<RunInput>,
    /// The host's time a little before the click: the run it asked for
    /// started after it.
    since: i64,
    /// The trigger asked for, and the newest run known before the click:
    /// the run it asked for has a larger id.
    trigger: usize,
    after: Option<i64>,
    asked: Instant,
    pub(crate) run: Option<i64>,
    pub(crate) summary: Option<RunSummary>,
    pub(crate) detail: Option<Arc<RunDetail>>,
    /// The last read failed, or no run started.
    pub(crate) error: Option<Arc<Error>>,
    pub(crate) lost: bool,
    last: Option<Instant>,
    task: Option<Task<()>>,
}

impl ChatRun {
    pub(crate) fn new(
        machine: Machine,
        automation: &ChatAutomation,
        input: Option<RunInput>,
        now: i64,
    ) -> Self {
        Self {
            machine,
            path: automation.path.clone(),
            name: automation.name.clone(),
            input,
            since: now - SKEW,
            trigger: automation.index,
            after: automation.last_run,
            asked: Instant::now(),
            run: None,
            summary: None,
            detail: None,
            error: None,
            lost: false,
            last: None,
            task: None,
        }
    }

    /// A run read to its end, for tests and preview fixtures without a host.
    #[cfg(any(test, feature = "integration-test"))]
    pub(crate) fn read_for_test(machine: Machine, name: &str, detail: RunDetail) -> Self {
        Self {
            machine,
            path: detail.run.script.clone(),
            name: name.to_owned(),
            input: detail.run.input.clone(),
            since: detail.run.started_at,
            trigger: detail.run.trigger,
            after: None,
            asked: Instant::now(),
            run: Some(detail.run.id),
            summary: Some(detail.run.clone()),
            detail: Some(Arc::new(detail)),
            error: None,
            lost: false,
            last: None,
            task: None,
        }
    }

    /// Whether the run is over and its steps were read, or it will not be
    /// found. A run already over when the list first shows it still has its
    /// steps read once.
    pub(crate) fn finished(&self) -> bool {
        self.lost
            || self
                .detail
                .as_ref()
                .is_some_and(|detail| detail.run.state != RunState::Running)
    }

    fn due(&self, now: Instant) -> bool {
        !self.finished() && self.task.is_none() && self.last.is_none_or(|last| now >= last + EVERY)
    }

    /// The newest of `runs` this chat's click started.
    fn find<'a>(&self, runs: &'a [RunSummary]) -> Option<&'a RunSummary> {
        runs.iter()
            .filter(|run| {
                run.started_at >= self.since
                    && run.input == self.input
                    && run.trigger == self.trigger
                    && self.after.is_none_or(|after| run.id > after)
            })
            .max_by_key(|run| run.id)
    }
}

/// Most dismissed run IDs remembered per chat pane so cleared cards stay hidden.
const MAX_DISMISSED: usize = 64;

/// Each chat's Run scope, last run, and dismissed run IDs, by the chat's key in the window.
#[derive(Default)]
pub(crate) struct ChatRuns {
    pub(crate) scope: HashMap<String, Scope>,
    pub(crate) runs: HashMap<String, ChatRun>,
    pub(crate) dismissed: HashMap<String, Vec<i64>>,
}

impl ChatRuns {
    pub(crate) fn scope(&self, pane: &str) -> Scope {
        self.scope.get(pane).copied().unwrap_or_default()
    }

    pub(crate) fn dismiss(&mut self, pane: &str, run_id: i64) {
        let list = self.dismissed.entry(pane.to_owned()).or_default();
        if !list.contains(&run_id) {
            if list.len() >= MAX_DISMISSED {
                list.remove(0);
            }
            list.push(run_id);
        }
    }

    pub(crate) fn dismissed(&self, pane: &str) -> &[i64] {
        self.dismissed.get(pane).map_or(&[], Vec::as_slice)
    }
}

/// How a check row ended, or that it is still being decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Pass,
    Fail,
    Wait,
}

/// One `pr_check` or `pr_land` step as the strip shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CheckRow {
    pub(crate) label: String,
    pub(crate) detail: String,
    pub(crate) mark: Mark,
}

/// Where the run is, for the strip's title and color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Asked for; the host has not listed it yet.
    Starting,
    Running,
    /// Ended with every check passing and no agent prompted.
    Passed,
    /// Ended having prompted an agent about a failing check.
    Prompted,
    /// Stopped, halted, failed, never started, or left its PR unmerged.
    Failed,
}

/// What the strip shows of a chat's run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Strip {
    pub(crate) outcome: Outcome,
    /// `#1862`, from the first step that names one.
    pub(crate) pr: Option<String>,
    pub(crate) checks: Vec<CheckRow>,
    /// Why it stopped, from the daemon or the read.
    pub(crate) detail: Option<String>,
}

/// The strip for `run`, from what was read of it alone.
pub(crate) fn strip(run: &ChatRun) -> Strip {
    let steps = run
        .detail
        .as_ref()
        .map_or(&[][..], |detail| &detail.steps[..]);
    let mut prompted = false;
    let mut not_merged = false;
    let mut prs: Vec<String> = Vec::new();
    let mut checks = Vec::new();
    for step in steps {
        let (pr, rest) = match step.summary.split_once(" · ") {
            Some((pr, rest)) if pr.starts_with('#') => (Some(pr.to_owned()), rest),
            _ => (None, step.summary.as_str()),
        };
        if let Some(pr) = &pr
            && !prs.contains(pr)
        {
            prs.push(pr.clone());
        }
        if step.kind == "prompt_agent" && step.state == StepState::Succeeded {
            prompted = true;
        }
        let mut label = match step.kind.as_str() {
            "pr_check" => check_label(
                rest.strip_prefix("pr_check ")
                    .and_then(|rest| rest.split([':', ' ', ',']).next())
                    .unwrap_or_default(),
            ),
            "pr_land" => {
                // The script goes on to tell the person, so the run completes.
                not_merged |= matches!(step.state, StepState::Failed | StepState::Halted);
                fl!("chat-automations-check-merged")
            }
            _ => continue,
        };
        if prs.len() > 1
            && let Some(pr) = &pr
        {
            label = format!("{pr} {label}");
        }
        checks.push(CheckRow {
            label,
            detail: step
                .log_tail
                .lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .unwrap_or_default()
                .trim()
                .to_owned(),
            mark: match step.state {
                StepState::Running => Mark::Wait,
                StepState::Succeeded => Mark::Pass,
                StepState::Failed | StepState::Halted => Mark::Fail,
            },
        });
    }
    let skip = checks.len().saturating_sub(MAX_CHECKS);
    checks.drain(..skip);
    let state = run.summary.as_ref().map(|summary| summary.state);
    let outcome = match state {
        _ if run.lost => Outcome::Failed,
        None => Outcome::Starting,
        // Over, but its steps are not read yet: whether it prompted an
        // agent is not known, so it reads as running until they are.
        Some(_) if !run.finished() => Outcome::Running,
        Some(RunState::Running) => Outcome::Running,
        Some(RunState::Completed) if not_merged => Outcome::Failed,
        Some(RunState::Completed) if prompted => Outcome::Prompted,
        Some(RunState::Completed) => Outcome::Passed,
        Some(RunState::Stopped | RunState::Halted | RunState::Failed | RunState::Interrupted) => {
            Outcome::Failed
        }
    };
    let detail = if run.lost {
        Some(fl!("chat-automations-not-started"))
    } else {
        run.summary
            .as_ref()
            .and_then(|summary| summary.detail.clone())
            .or_else(|| run.error.as_ref().map(|error| error.localize()))
    };
    Strip {
        outcome,
        pr: (prs.len() == 1).then(|| prs.remove(0)),
        checks,
        detail,
    }
}

/// What a `pr_check` requirement is called on its row.
fn check_label(requirement: &str) -> String {
    match requirement {
        "no_conflicts" => fl!("chat-automations-check-conflicts"),
        "ci_passed" => fl!("chat-automations-check-ci"),
        "greptile_5" => fl!("chat-automations-check-greptile"),
        "approved" => fl!("chat-automations-check-approved"),
        other => crate::notifications::safe_text(other, 40),
    }
}
