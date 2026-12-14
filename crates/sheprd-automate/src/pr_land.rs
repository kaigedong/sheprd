//! The `pr_land` step: takes a pull request a person approved until it is
//! merged. Watching CI, Greptile and conflicts, re-running jobs, asking for
//! reviews, resolving conversations and merging are all done here, at no
//! cost in tokens; the pull request's agent gets a turn only when there is
//! something to fix, with all of it in one prompt.

mod brief;
mod decide;
mod panel;

use crate::{
    agents, chat,
    github::{self, PullRequest, land},
    pr_gate,
    steps::{Error, Outcome, StepContext, StepResult, note},
};
use brief::{Brief, JOBS_WITH_LOG};
use decide::{Goal, Memory, Next, Work, short};
use panel::Panel;
use serde_json::Value;
use sheprd_automation::MergeMethod;
use sheprd_core_client::agent::Until;
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// What the waits below and [`decide`] count in; a thousandth of it in
/// tests, which go through hours of them.
const SECOND: Duration = if cfg!(test) {
    Duration::from_millis(1)
} else {
    Duration::from_secs(1)
};
/// How often GitHub is asked while there is something to wait for.
const POLL: Duration = SECOND.saturating_mul(30);
/// How long GitHub gets to show what this just did.
const AFTER_ACTION: Duration = SECOND.saturating_mul(5);
/// How many reads may fail in a row, as they do while a laptop is offline.
const MAX_FAILED_READS: u32 = 20;

/// What the script asked of the step.
#[derive(Clone, Copy, Debug)]
pub struct Land {
    pub position: u32,
    pub method: MergeMethod,
    pub bypass_queue: bool,
    pub rounds: u32,
    pub ci: bool,
    pub greptile: bool,
}

/// How it ended, both of which are the step's line for the person.
enum Ending {
    Merged(String),
    Stopped(String),
}

pub fn execute(context: &StepContext<'_>, log: &Path, land: Land, until: Until<'_>) -> Outcome {
    let repo = context.repo.ok_or(Error::NoRepository)?;
    let current = context.pr.ok_or(Error::NoPullRequest)?;
    // Started for no pull request in particular, a run goes through every
    // open one: approving is picking one.
    let Some(picked) = context.picked else {
        return Err(Error::NoPickedPullRequest);
    };
    let approved = current.borrow().clone();
    let (owner, name) = github::repo_slug(repo)?;
    // Best effort: without it, no push can be told to be the agent's.
    let checkout = agents::discover_open_agents(context.drive, until)
        .ok()
        .and_then(|open| {
            open.into_iter()
                .find(|found| found.pane == approved.agent)?
                .cwd
        });
    let run = Run {
        checkout: checkout.as_deref(),
        context,
        log,
        land,
        until,
        repo,
        slug: format!("{owner}/{name}"),
        number: approved.number,
        agent: approved.agent.clone(),
        approved: picked.to_owned(),
    };
    let mut panel = Panel::new(context, checkout.as_deref(), approved.number);
    let ended = run.go(&mut panel);
    let (ok, line) = match ended {
        Ok(Ending::Merged(line)) => (true, line),
        Ok(Ending::Stopped(line)) => (false, line),
        // Such as a merge GitHub refused, or a closed chat.
        Err(error) => (false, format!("not merged: {error}")),
    };
    panel.finish(ok, &line);
    let line = format!("#{}: {line}", approved.number);
    note(log, &line);
    Ok(StepResult {
        ok,
        log_tail: line,
        ..StepResult::default()
    })
}

struct Run<'a> {
    context: &'a StepContext<'a>,
    log: &'a Path,
    land: Land,
    until: Until<'a>,
    repo: &'a Path,
    slug: String,
    number: u64,
    /// The pane of the pull request's agent; empty without one.
    agent: String,
    /// The commit the person approved.
    approved: String,
    /// Where the agent works.
    checkout: Option<&'a Path>,
}

impl Run<'_> {
    fn go(&self, panel: &mut Panel<'_>) -> Result<Ending, Error> {
        let started = Instant::now();
        let seconds = || {
            u64::try_from(started.elapsed().as_millis() / SECOND.as_millis()).unwrap_or(u64::MAX)
        };
        let mut memory = Memory::new(
            Goal {
                ci: self.land.ci,
                greptile: self.land.greptile,
                rounds: self.land.rounds,
                has_agent: !self.agent.is_empty(),
            },
            self.approved.clone(),
            seconds(),
        );
        let mut failed_reads = 0;
        let mut said = String::new();
        loop {
            let (pr, standing) = match self.read() {
                Ok(Some(read)) => {
                    failed_reads = 0;
                    read
                }
                Ok(None) => return Ok(Ending::Stopped("it no longer exists".to_owned())),
                Err(error @ (github::Error::Stopped | github::Error::TimedOut)) => {
                    return Err(error.into());
                }
                Err(error) => {
                    failed_reads += 1;
                    note(self.log, &format!("could not read it: {error}"));
                    if failed_reads >= MAX_FAILED_READS {
                        return Err(error.into());
                    }
                    pr_gate::nap(POLL, self.until)?;
                    continue;
                }
            };
            let next = memory.next(pr.as_ref(), &standing, seconds());
            let mut say = |line: String| {
                if line != said {
                    note(self.log, &line);
                    if let Some(pr) = &pr {
                        panel.show(&memory.rows(pr, &standing), memory.rounds(), &line);
                    }
                    said = line;
                }
            };
            match (next, &pr) {
                (Next::Merged, _) => {
                    return Ok(Ending::Merged(format!(
                        "merged at {}, after {}",
                        short(&standing.head_sha),
                        match memory.rounds() {
                            0 => "no agent turn".to_owned(),
                            1 => "1 agent turn".to_owned(),
                            rounds => format!("{rounds} agent turns"),
                        }
                    )));
                }
                (Next::Stop(reason), _) => {
                    return Ok(Ending::Stopped(format!("not merged: {reason}")));
                }
                (Next::Wait(line), _) => {
                    say(line);
                    pr_gate::nap(POLL, self.until)?;
                    continue;
                }
                // Nothing below is decided without it.
                (_, None) => {}
                (Next::Resolve(threads), Some(_)) => {
                    say(format!("resolving {} conversation(s)", threads.len()));
                    for thread in &threads {
                        land::resolve(self.repo, self.context.gh, thread, self.until)?;
                    }
                }
                (Next::Rerun(runs), Some(_)) => {
                    say("running the failed jobs again".to_owned());
                    self.rerun(&runs)?;
                    memory.reran(seconds());
                }
                (Next::RequestReview, Some(pr)) => {
                    say("asking Greptile for a review".to_owned());
                    if let Err(reason) = self.request_review(pr) {
                        return Ok(Ending::Stopped(format!(
                            "not merged: could not ask Greptile for a review: {reason}"
                        )));
                    }
                    memory.requested(pr, seconds());
                }
                (Next::Ask(work), Some(pr)) => {
                    let jobs = self.failed_jobs(&work)?;
                    if work.only_ci() && memory.can_rerun() && brief::not_the_code(&jobs) {
                        say(
                            "CI failed on its network or runner, not the code; running it again"
                                .to_owned(),
                        );
                        self.rerun(&work.failed_runs)?;
                        memory.reran(seconds());
                    } else {
                        say(format!("the agent is fixing: {}", work.summary()));
                        self.ask(pr, &standing, &work, &jobs, memory.rounds())?;
                        memory.answered(&work, seconds(), self.local_head());
                    }
                }
                (Next::Merge, Some(pr)) => {
                    say(format!("merging {}", short(&pr.head_sha)));
                    land::merge(
                        self.repo,
                        self.context.gh,
                        self.number,
                        &pr.head_sha,
                        self.land.method,
                        self.land.bypass_queue,
                        self.until,
                    )?;
                    memory.merging(seconds());
                }
            }
            pr_gate::nap(AFTER_ACTION, self.until)?;
        }
    }

    /// Where the pull request stands; its checks and score are `None` once
    /// it is no longer open.
    fn read(&self) -> github::Result<Option<(Option<PullRequest>, land::Standing)>> {
        let gh = self.context.gh;
        let Some(standing) = land::standing(self.repo, gh, self.number, self.until)? else {
            return Ok(None);
        };
        let pr = match standing.state {
            land::State::Open => github::fetch_pr(self.repo, gh, self.number, self.until)?,
            land::State::Merged | land::State::Closed => None,
        };
        Ok(Some((pr, standing)))
    }

    /// The commit the agent's checkout is on, which a push it made in its
    /// turn is.
    fn local_head(&self) -> Option<String> {
        let output = sheprd_client::new_command("git")
            .arg("-C")
            .arg(self.checkout?)
            .args(["rev-parse", "HEAD"])
            .output()
            .ok()?;
        let head = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        (output.status.success() && head.len() == 40).then_some(head)
    }

    fn rerun(&self, runs: &[u64]) -> Result<(), Error> {
        for run in runs {
            land::rerun_failed(self.repo, self.context.gh, *run, self.until)?;
        }
        Ok(())
    }

    fn failed_jobs(&self, work: &Work) -> Result<Vec<land::FailedJob>, Error> {
        let mut jobs = Vec::new();
        for run in &work.failed_runs {
            let left = JOBS_WITH_LOG.saturating_sub(jobs.len());
            jobs.extend(land::failed_jobs(
                self.repo,
                self.context.gh,
                *run,
                left,
                self.until,
            )?);
        }
        Ok(jobs)
    }

    /// One turn of the agent, until it is done.
    fn ask(
        &self,
        pr: &PullRequest,
        standing: &land::Standing,
        work: &Work,
        jobs: &[land::FailedJob],
        round: u32,
    ) -> Result<(), Error> {
        let prompt = Brief {
            pr,
            slug: &self.slug,
            approved: &self.approved,
            work,
            jobs,
            summary: standing.summary.as_deref(),
            security: standing
                .security
                .as_ref()
                .map(|security| security.body.as_str()),
        }
        .text();
        agents::execute_prompt_agent(
            self.context,
            self.log,
            agents::synthetic_position(self.land.position, round),
            &self.agent,
            &prompt,
            false,
            Some(
                self.until
                    .deadline
                    .saturating_duration_since(Instant::now()),
            ),
            self.until,
        )
        .map(drop)
    }

    /// Asks through the `sheprd` command, which holds the person's Greptile
    /// sign-in: on macOS another program reading it would have to ask them.
    fn request_review(&self, pr: &PullRequest) -> Result<(), String> {
        let program = self
            .context
            .sheprd
            .map(Path::to_owned)
            .or_else(|| chat::find_beside(&["sheprd"]))
            .ok_or("the sheprd command is not on this host")?;
        let args = [
            "pr".to_owned(),
            "greptile".to_owned(),
            pr.url.clone(),
            "--branch".to_owned(),
            pr.base_branch.clone(),
            "--json".to_owned(),
        ];
        github::run(
            &program,
            self.repo,
            "pr greptile",
            &args,
            github::Keep::Start,
            self.until,
        )
        .map(drop)
        .map_err(|error| match error {
            github::Error::Command { message, .. } => refused(&message),
            error => error.to_string(),
        })
    }
}

/// The reason in what `sheprd pr greptile --json` printed when it failed.
fn refused(printed: &str) -> String {
    let said = serde_json::from_str::<Value>(printed).ok();
    said.as_ref()
        .and_then(|said| {
            ["/0/message", "/error/message", "/message", "/error"]
                .iter()
                .find_map(|path| said.pointer(path)?.as_str())
        })
        .unwrap_or(printed)
        .to_owned()
}
