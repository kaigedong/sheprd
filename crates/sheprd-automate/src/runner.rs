//! One run of one trigger, on its own thread with its own store connection
//! and a freshly loaded script. Before each step it checks the approved plan,
//! the wall time, a stop request and the caps; then it fills in the step's
//! tokens, runs it, and records it.

use crate::{
    Result,
    drive::Drive,
    fingerprint::WorktreeScripts,
    paths::Paths,
    settings::Settings,
    steps::{self, StepContext},
    store::{StepRow, Store, Switch},
};
pub(crate) use passes::candidate_repos;
use passes::{Pass, choose_passes, nothing_to_do};
use sheprd_automation::{
    BatchValues, CommitEvent, End, FileValues, IssueValues, Kind, Limits, PaneValues, Plan,
    PrValues, RepoValues, Schedule, Source, SpaceValues, Values, Verdict, Walker,
    report::{InputKind, RunInput, RunState, StepState},
};
use std::{
    cell::{Cell, RefCell},
    fmt,
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

/// A firing the daemon starts.
pub struct Job {
    pub run: i64,
    pub path: String,
    pub repo: Option<PathBuf>,
    pub source: Source,
    /// The worktree scripts read when the run started, which `run` steps
    /// use: the approved copy, never one changed during the run.
    pub worktree: Option<WorktreeScripts>,
    pub trigger: usize,
    /// `{date}` and `{time}` in the trigger's zone.
    pub date: String,
    pub time: String,
    /// What a person started a `for_each` run for: a chat's pane, whose PR
    /// is the only one it goes through, or the spaces it goes through.
    pub input: Option<RunInput>,
    /// The daemon started it on pull requests that `on_pr` recorded as fired:
    /// those the run never gets to are put back for a later one.
    pub on_pr: bool,
    pub stop: Arc<AtomicBool>,
}

/// Why the runner stopped a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    Stopped,
    WallTime,
    OffPlan,
    AgentsPerRun,
    HostAgents,
    ScriptTokens,
    HostTokens,
}

impl fmt::Display for Halt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Stopped => "stopped on request",
            Self::WallTime => "ran past its wall time cap",
            Self::OffPlan => "called a step its approved plan does not have next",
            Self::AgentsPerRun => "reached its agents-per-run cap",
            Self::HostAgents => "the host already runs as many automated agents as its cap allows",
            Self::ScriptTokens => "reached its daily token budget; the script is paused",
            Self::HostTokens => "the host reached its daily token budget",
        })
    }
}

/// Agents that passed the host's cap but are not recorded yet, across the
/// daemon's runs. Checking the cap counts them, so two runs starting agents
/// at once cannot both take the last slot.
#[derive(Debug, Default)]
pub struct Slots(Mutex<Reserved>);

#[derive(Debug, Default)]
struct Reserved {
    starting: usize,
    recoveries: usize,
}

impl Reserved {
    fn capacity(&self, store: &Store, settings: &Settings) -> usize {
        let live = store.agents(true).map_or(usize::MAX, |agents| agents.len());
        (settings.caps.max_agents as usize)
            .saturating_sub(live)
            .saturating_sub(self.starting)
    }
}

impl Slots {
    /// Serialize ticket releases with ordinary agent reservations. Recount the
    /// live ticket locks on every tick, including the first one after restart.
    pub(crate) fn recover(
        &self,
        store: &Store,
        settings: &Settings,
        dir: &std::path::Path,
        now_ms: u64,
        paused: bool,
    ) -> std::io::Result<usize> {
        let mut reserved = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let limit = if paused
            || !store.tokens_on(None, start_of_day()).is_ok_and(|tokens| {
                tokens.map_or(0, |t| t.total()) < settings.caps.max_tokens_per_day
            }) {
            0
        } else {
            reserved.capacity(store, settings)
        };
        // If a scan fails, even partially, no other start can assume a free slot.
        reserved.recoveries = usize::MAX;
        let released = sheprd_chat_protocol::inbox::release(dir, now_ms, limit)?;
        reserved.recoveries = released.held;
        Ok(released.granted)
    }
}

#[cfg(all(test, unix))]
impl Slots {
    /// Holds `count` slots, as other runs starting agents do.
    pub(crate) fn hold_for_test(self: &Arc<Self>, count: u32) -> Vec<Reservation> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .starting += count as usize;
        (0..count).map(|_| Reservation(self.clone())).collect()
    }
}

/// A slot held for one agent until its row is recorded or its start fails.
#[must_use]
pub struct Reservation(Arc<Slots>);

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut reserved = self.0.0.lock().unwrap_or_else(PoisonError::into_inner);
        reserved.starting = reserved.starting.saturating_sub(1);
    }
}

/// How a run ended, for the store.
pub struct Ended {
    pub state: RunState,
    pub detail: Option<String>,
}

pub fn execute(
    paths: &Paths,
    settings: &Settings,
    drive: &Drive,
    slots: &Arc<Slots>,
    job: &Job,
) -> Result<Ended> {
    let store = Store::open(&paths.database())?;
    let plan = Plan::build(&job.source, Limits::default())?;
    let Some(trigger) = plan.triggers.get(job.trigger) else {
        return Ok(Ended {
            state: RunState::Failed,
            detail: Some(format!("the script has no trigger {}", job.trigger + 1)),
        });
    };
    let deadline = Instant::now() + plan.caps.wall_time;
    let reserved = Cell::new(None);
    let pr = RefCell::new(PrValues::default());
    let space = RefCell::new(SpaceValues::default());
    let pane = RefCell::new(PaneValues::default());
    let issue = RefCell::new(IssueValues::default());
    let repo_values = RefCell::new(RepoValues::default());
    let file = RefCell::new(FileValues::default());
    let batch_values = RefCell::new(BatchValues::default());
    let agents = Cell::new(0u32);
    // The cap that kept the pass going on from an agent, if any.
    let capped = Cell::new(None::<Halt>);
    let reserve_agent = || -> std::result::Result<Reservation, String> {
        let count = agents.get();
        let slot = agent_cap(&store, settings, slots, &plan, &job.path, count).map_err(|halt| {
            capped.set(Some(halt));
            halt.to_string()
        })?;
        agents.set(count + 1);
        Ok(slot)
    };
    let (passes, mut notes) = match choose_passes(&store, settings, drive, job, trigger, deadline) {
        Ok(Some(chosen)) => chosen,
        Ok(None) => {
            return Ok(Ended {
                state: RunState::Completed,
                detail: Some(nothing_to_do(job, trigger)),
            });
        }
        Err(detail) => {
            leftover::put_back_all(&store, job, &trigger.schedule);
            return Ok(Ended {
                state: RunState::Failed,
                detail: Some(detail),
            });
        }
    };
    // Every space pass knows its commit; an `on_commit` pass reviews the one
    // the daemon saw settle, from the last commit a run completed on there.
    let commit = job.input.as_ref().and_then(|input| input.commit.as_deref());
    // The checkout and commit each `on_commit` pass reviews, recorded as the
    // next review's start once the run completes.
    let mut reviews = Vec::new();
    let passes = passes
        .into_iter()
        .map(|pass| match pass {
            Pass::Space(mut space) => {
                if let Schedule::Commit { on, .. } = trigger.schedule {
                    let checkout = crate::commits::stamp_pass(
                        &store,
                        &job.path,
                        job.trigger,
                        on,
                        commit,
                        &mut space,
                    );
                    if let Some(checkout) = checkout {
                        reviews.push((checkout, space.head.clone()));
                    }
                } else {
                    crate::commits::fill(&mut space, CommitEvent::Commit);
                }
                Pass::Space(space)
            }
            other => other,
        })
        .collect::<Vec<_>>();
    let leftover = leftover::Leftover::new(&store, job, trigger, &passes);
    let mut position = 0u32;
    let mut stopped = Vec::new();
    for (index, pass) in passes.into_iter().enumerate() {
        // Each pass is a run of its own on the same approved plan: a fresh
        // script, its own walker, and its own `{log_tail:N}` numbering.
        let label = pass.label();
        let pass_repo = pass.repo();
        let pass_worktree_cwd = pass.worktree_cwd();
        // Repository-scoped scripts always run inside their own approved
        // repository (`job.repo`); only personal scripts (`job.repo == None`)
        // inherit the input item's repository.
        let effective_repo = job.repo.as_deref().or(pass_repo.as_deref());
        let effective_worktree_cwd = pass_worktree_cwd.as_deref().or(effective_repo);
        let progress_title = trigger
            .title
            .clone()
            .or_else(|| trigger.name.clone())
            .unwrap_or_else(|| job.source.name.clone());
        let mut progress = crate::rail_progress::PassProgress::new(
            paths.worktree_rail.clone(),
            job.run,
            progress_title,
            job.source.name.clone(),
            effective_worktree_cwd,
            now,
        );
        let (for_pr, for_space, for_pane, for_issue, for_repo, for_file, for_batch) = match pass {
            Pass::Once => (false, false, false, false, false, false, false),
            Pass::Pr(values) => {
                *pr.borrow_mut() = values;
                (true, false, false, false, false, false, false)
            }
            Pass::Space(values) => {
                *space.borrow_mut() = values;
                (false, true, false, false, false, false, false)
            }
            Pass::Pane(values) => {
                *pane.borrow_mut() = values;
                (false, false, true, false, false, false, false)
            }
            Pass::Issue(values) => {
                *issue.borrow_mut() = values;
                (false, false, false, true, false, false, false)
            }
            Pass::Repo(values) => {
                *repo_values.borrow_mut() = values;
                (false, false, false, false, true, false, false)
            }
            Pass::File(values) => {
                *file.borrow_mut() = values;
                (false, false, false, false, false, true, false)
            }
            Pass::Batch { values, .. } => {
                *batch_values.borrow_mut() = values;
                (false, false, false, false, false, false, true)
            }
        };
        // What the person picked: steps such as `pr_check` refresh the
        // pass's values as GitHub changes, which no push may approve.
        let picked_head = pr.borrow().head_sha.clone();
        let context = StepContext {
            paths,
            store: &store,
            drive,
            gh: settings.gh.as_deref(),
            sheprd: settings.sheprd.as_deref(),
            run: job.run,
            script_path: &job.path,
            source_hash: &job.source.hash,
            script_name: &job.source.name,
            repo: effective_repo,
            worktree_cwd: effective_worktree_cwd,
            worktree: job.worktree.as_ref(),
            stop: &job.stop,
            reserved: &reserved,
            reserve_agent: &reserve_agent,
            pr: (trigger.for_each == Some(InputKind::Pr) && !trigger.batch).then_some(&pr),
            picked: (job.input.is_some() && !job.on_pr && for_pr).then_some(picked_head.as_str()),
            now,
        };
        let agents_before = agents.get();
        capped.set(None);
        let mut walker = Walker::new(trigger);
        let mut pass_steps_done = 0usize;
        let mut log_tails = Vec::<Option<String>>::new();
        let mut run_ids = Vec::<Option<String>>::new();
        let mut failure = None::<String>;
        let end = job
            .source
            .load(Limits::default())?
            .run(job.trigger, |call| {
                position = position.saturating_add(1);
                if job.stop.load(Ordering::Relaxed) {
                    return Verdict::Halt(Halt::Stopped);
                }
                let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                    return Verdict::Halt(Halt::WallTime);
                };
                if !walker.expects(call) {
                    return Verdict::Halt(Halt::OffPlan);
                }
                if call.step.kind() == Kind::Agent {
                    let count = agents.get();
                    match agent_cap(&store, settings, slots, &plan, &job.path, count) {
                        Ok(slot) => reserved.set(Some(slot)),
                        Err(halt) => {
                            capped.set(Some(halt));
                            return Verdict::Halt(halt);
                        }
                    }
                    agents.set(count + 1);
                }
                let resolved = {
                    let (pr, space, pane, issue, repo_val, file, batch) = (
                        pr.borrow(),
                        space.borrow(),
                        pane.borrow(),
                        issue.borrow(),
                        repo_values.borrow(),
                        file.borrow(),
                        batch_values.borrow(),
                    );
                    call.resolve(&Values {
                        date: &job.date,
                        time: &job.time,
                        log_tails: &log_tails,
                        run_ids: &run_ids,
                        pr: for_pr.then_some(&*pr),
                        space: for_space.then_some(&*space),
                        pane: for_pane.then_some(&*pane),
                        issue: for_issue.then_some(&*issue),
                        repo: for_repo.then_some(&*repo_val),
                        file: for_file.then_some(&*file),
                        batch: for_batch.then_some(&*batch),
                    })
                };
                let summary = match &label {
                    Some(label) => format!("{label} · {}", resolved.call),
                    None => resolved.call.to_string(),
                };
                let kind = call.step.kind().name();
                let watching = matches!(&call.step, sheprd_automation::Step::ChatTask { task } if task.watch.is_some());
                if watching || matches!(call.step.kind(), Kind::RailPanel | Kind::PrLand) {
                    progress.suppress();
                } else {
                    let total_steps = pass_steps_done.saturating_add(walker.remaining().max(1));
                    progress.begin_step(
                        position,
                        &summary,
                        pass_steps_done,
                        total_steps,
                        effective_worktree_cwd,
                    );
                }
                let _ = store.start_step(job.run, position, kind, &summary, now());
                let timeout = call
                    .timeout
                    .map_or(remaining, |timeout| timeout.min(remaining));
                let result = steps::execute(&context, &resolved, position, timeout);
                if watching && result.ok {
                    notes.push(result.log_tail.clone());
                }
                progress.finish_step(
                    position,
                    result.ok,
                    result.worktree.as_deref().map(std::path::Path::new),
                );
                pass_steps_done = pass_steps_done.saturating_add(1);
                // These keep count of what they left themselves.
                if matches!(call.step.kind(), Kind::IssueAgents | Kind::PrAgents) {
                    capped.set(None);
                }
                // A start that failed before its row was recorded frees its slot.
                drop(reserved.take());
                let row = StepRow {
                    run: job.run,
                    position,
                    kind: kind.to_owned(),
                    summary,
                    started_at: 0,
                    finished_at: None,
                    state: if result.ok {
                        StepState::Succeeded
                    } else {
                        StepState::Failed
                    },
                    exit: result.exit,
                    log_tail: result.log_tail.clone(),
                    worktree: result.worktree.clone(),
                    pane: result.pane.clone(),
                    cpu_ms: result.cpu_ms,
                    peak_memory: result.peak_memory,
                    terminals: drive.terminals(),
                };
                let _ = store.finish_step(job.run, position, &row, now());
                if !result.ok && call.check {
                    failure = Some(format!("step {position} ({kind}) failed"));
                }
                log_tails.push(Some(result.log_tail));
                run_ids.push(result.run_id);
                walker.record(result.ok);
                // A stop that ended the step ends the run, whatever the step's
                // result would make the script do next.
                if job.stop.load(Ordering::Relaxed) {
                    return Verdict::Halt(Halt::Stopped);
                }
                if result.ok {
                    Verdict::Succeeded
                } else {
                    Verdict::Failed
                }
            });
        let prefix = label.map(|label| format!("{label}: ")).unwrap_or_default();
        // A cap that cut an `on_pr` pass short is no failure of the script:
        // what it did not get to fires again once there is room.
        if let Some(halt) = capped.take()
            && leftover.put_back_capped(index, halt, agents.get() > agents_before)
        {
            notes.push(format!("{prefix}{halt}; the rest waits for a later run"));
            break;
        }
        match end {
            // A pass that stopped leaves the other pull requests to go on.
            Ok(End::Completed) => {}
            Ok(End::Stopped { .. }) => {
                stopped.push(format!("{prefix}{}", failure.unwrap_or_default()));
            }
            Ok(End::Halted { halt, .. }) => {
                if halt == Halt::ScriptTokens {
                    let _ = store.set_switch(
                        &job.path,
                        &Switch {
                            paused: true,
                            disabled: false,
                            reason: Some("reached its daily token budget".to_owned()),
                        },
                    );
                }
                if halt != Halt::Stopped {
                    leftover.put_back(index + 1);
                }
                return Ok(Ended {
                    state: RunState::Halted,
                    detail: Some(format!("{prefix}halted before step {position}: {halt}")),
                });
            }
            Err(error) => {
                leftover.put_back(index + 1);
                return Ok(Ended {
                    state: RunState::Failed,
                    detail: Some(format!("{prefix}{error}")),
                });
            }
        }
    }
    let state = if stopped.is_empty() {
        RunState::Completed
    } else {
        RunState::Stopped
    };
    if state == RunState::Completed {
        for (checkout, head) in &reviews {
            let _ = store.record_reviewed_commit(&job.path, job.trigger, checkout, head, now());
        }
    }
    notes.extend(stopped);
    Ok(Ended {
        state,
        detail: (!notes.is_empty()).then(|| notes.join("; ")),
    })
}

/// A slot for one more agent, or the cap it would cross.
fn agent_cap(
    store: &Store,
    settings: &Settings,
    slots: &Arc<Slots>,
    plan: &Plan,
    path: &str,
    started: u32,
) -> std::result::Result<Reservation, Halt> {
    if started >= plan.caps.agents_per_run {
        return Err(Halt::AgentsPerRun);
    }
    let today = start_of_day();
    let used = |path: Option<&str>| {
        store
            .tokens_on(path, today)
            .ok()
            .flatten()
            .map(|tokens| tokens.total())
            .unwrap_or(0)
    };
    if used(Some(path)) >= plan.caps.tokens_per_day {
        return Err(Halt::ScriptTokens);
    }
    if used(None) >= settings.caps.max_tokens_per_day {
        return Err(Halt::HostTokens);
    }
    // Held while counting, so the count and the reservation are one step.
    let mut reserved = slots.0.lock().unwrap_or_else(PoisonError::into_inner);
    if reserved.capacity(store, settings) <= reserved.recoveries {
        return Err(Halt::HostAgents);
    }
    reserved.starting += 1;
    Ok(Reservation(slots.clone()))
}

/// How many agents the script at `path` may start or prompt now under the
/// host's caps and its own daily tokens.
pub(crate) fn room(
    store: &Store,
    settings: &Settings,
    slots: &Slots,
    plan: &Plan,
    path: &str,
) -> usize {
    let today = start_of_day();
    let used = |path: Option<&str>| {
        store
            .tokens_on(path, today)
            .ok()
            .flatten()
            .map_or(0, |tokens| tokens.total())
    };
    if used(Some(path)) >= plan.caps.tokens_per_day
        || used(None) >= settings.caps.max_tokens_per_day
    {
        return 0;
    }
    let reserved = slots.0.lock().unwrap_or_else(PoisonError::into_inner);
    reserved
        .capacity(store, settings)
        .saturating_sub(reserved.recoveries)
}

pub fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// Midnight today in the host's zone, as Unix seconds.
pub fn start_of_day() -> i64 {
    jiff::Zoned::now()
        .start_of_day()
        .map(|midnight| midnight.timestamp().as_second())
        .unwrap_or_else(|_| now() - 86_400)
}

mod leftover;
mod passes;

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests;
