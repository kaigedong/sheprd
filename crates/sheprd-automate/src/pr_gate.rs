//! `for_each = "pr"` runs: which pull requests a run goes through, and the
//! `pr_check` step, which asks GitHub where the current one stands and
//! waits, when asked to, while GitHub has not decided yet.

use crate::{
    agents,
    drive::Drive,
    github::{self, PrGate, PullRequest},
    steps::{Error, Outcome, StepContext, StepResult, note},
};
use sheprd_automation::{PrCheck, PrValues};
use sheprd_core_client::agent::Until;
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

/// The most pull requests one run goes through.
pub const MAX_PASSES: usize = 16;
/// How often a waiting `pr_check` asks GitHub again.
const POLL: Duration = Duration::from_secs(30);
/// How often a waiting `pr_check` looks for a stop request between polls.
const NAP: Duration = Duration::from_millis(250);

/// The open pull requests a run goes through, each with the agent working
/// on it: only `pane`'s when a chat started the run, else every open pull
/// request of the repository that has an opened agent, at most
/// [`MAX_PASSES`]. Fork pull requests are never matched to an agent.
pub fn passes(
    repo: &Path,
    gh: Option<&Path>,
    drive: &Drive,
    pane: Option<&str>,
    until: Until<'_>,
) -> Result<Vec<PrValues>, Error> {
    let repo_common = agents::git_common_dir(repo);
    let (slug, prs) = github::list_open_prs(repo, gh, until)?;
    let open = agents::discover_open_agents(drive, until)?
        .into_iter()
        .filter(|agent| pane.is_none_or(|pane| agent.pane == pane))
        .collect::<Vec<_>>();
    let repo_text = repo.to_string_lossy().into_owned();
    Ok(prs
        .iter()
        .filter_map(|pr| {
            let agent = agents::find_agent_for_pr(&open, pr, &slug, repo_common.as_deref())?;
            Some(values_in(pr, &agent.pane, &repo_text))
        })
        .take(MAX_PASSES)
        .collect())
}

/// What the `{pr_…}` tokens of a pass fill in with.
#[cfg(test)]
pub fn values(pr: &PullRequest, agent: &str) -> PrValues {
    values_in(pr, agent, "")
}

/// What the `{pr_…}` tokens of a pass fill in with, including the owning repo.
pub fn values_in(pr: &PullRequest, agent: &str, repo: &str) -> PrValues {
    PrValues {
        number: pr.number,
        title: pr.title.clone(),
        url: pr.url.clone(),
        branch: pr.head_branch.clone(),
        base: pr.base_branch.clone(),
        head_sha: pr.head_sha.clone(),
        repo: repo.to_owned(),
        agent: agent.to_owned(),
        failed_checks: if pr.failed_checks.is_empty() {
            "none".to_owned()
        } else {
            pr.failed_checks.join(", ")
        },
        greptile_score: pr.greptile.as_ref().map_or_else(
            || "unknown".to_owned(),
            |review| format!("{}/5", review.score),
        ),
    }
}

/// Checks `requires` of the pass's pull request, asking again every
/// [`POLL`] for up to `wait` while it is pending. The pass's token values
/// follow what GitHub answered last, so a prompt after a failed check
/// names the checks that failed.
pub fn execute(
    context: &StepContext<'_>,
    log: &Path,
    requires: PrCheck,
    wait: Option<Duration>,
    until: Until<'_>,
) -> Outcome {
    let repo = context.repo.ok_or(Error::NoRepository)?;
    let current = context.pr.ok_or(Error::NoPullRequest)?;
    let number = current.borrow().number;
    let give_up = wait.map(|wait| Instant::now() + wait);
    loop {
        let Some(pr) = github::fetch_pr(repo, context.gh, number, until)? else {
            let line = format!("#{number} is no longer open");
            note(log, &line);
            return Ok(failed(line));
        };
        {
            let mut current = current.borrow_mut();
            let agent = std::mem::take(&mut current.agent);
            let repo_val = std::mem::take(&mut current.repo);
            *current = values_in(&pr, &agent, &repo_val);
        }
        let (ok, line) = match github::gate(&pr, requires) {
            PrGate::Passed(line) => (true, line),
            PrGate::Failed(line) => (false, line),
            PrGate::Pending(line) => {
                note(log, &format!("#{number}: {line}"));
                match next_nap(give_up, Instant::now()) {
                    Some(length) => {
                        nap(length, until)?;
                        continue;
                    }
                    None => (false, format!("still pending: {line}")),
                }
            }
        };
        let line = format!("#{number}: {line}");
        note(log, &line);
        return Ok(StepResult {
            ok,
            log_tail: line,
            ..StepResult::default()
        });
    }
}

/// How long a pending check sleeps before asking again: a poll, or what is
/// left of its wait when less, so the last answer comes at its end; `None`
/// once the wait is over, or with no wait.
fn next_nap(give_up: Option<Instant>, now: Instant) -> Option<Duration> {
    let left = give_up?.saturating_duration_since(now);
    (!left.is_zero()).then(|| POLL.min(left))
}

fn failed(line: String) -> StepResult {
    StepResult {
        ok: false,
        log_tail: line,
        ..StepResult::default()
    }
}

/// Sleeps `length`, ending early with the step on a stop or its deadline.
pub(crate) fn nap(length: Duration, until: Until<'_>) -> Result<(), Error> {
    let end = Instant::now() + length;
    while Instant::now() < end {
        match until.check() {
            Ok(()) => {}
            Err(sheprd_core_client::Error::Stopped) => return Err(github::Error::Stopped.into()),
            Err(_) => return Err(github::Error::TimedOut.into()),
        }
        thread::sleep(NAP.min(end.saturating_duration_since(Instant::now())));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
