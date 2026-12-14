//! What `pr_land` does next, from what GitHub answered last and what the run
//! did so far. It reads no clock and runs nothing, so each rule is tested
//! on its own.
//!
//! An agent turn is the expensive part. One is asked for only once every
//! check and review of the commit is in, with all there is to fix at once:
//! a turn per failing check would also cost a CI run and a review each.

use crate::github::{
    PrGate, PullRequest, gate,
    land::{Conversation, Standing, State, Workflow},
};
use sheprd_automation::PrCheck;
use std::collections::{HashMap, HashSet};

/// How long a new commit waits for a review nobody asked for, and for its
/// first check, in seconds.
const STARTS: u64 = 10 * 60;
/// The same once CI is done: a review that comes by itself started by then.
const STARTS_AFTER_CI: u64 = 3 * 60;
/// How long Greptile gets for a review it was asked for.
const REVIEW_TAKES: u64 = 40 * 60;
/// How long GitHub gets to show a push, a re-run or a merge.
const SETTLES: u64 = 90;
/// How far apart the two reads are that must both find everything passed.
const CONFIRMS: u64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Goal {
    pub ci: bool,
    pub greptile: bool,
    pub rounds: u32,
    pub has_agent: bool,
}

/// What there is to fix, all of it for one prompt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Work {
    pub conflicts: bool,
    pub failed_checks: Vec<String>,
    /// The workflow runs the failed checks are in.
    pub failed_runs: Vec<u64>,
    /// Greptile's score, when below 5.
    pub score: Option<u8>,
    /// Greptile's security review says not to merge.
    pub unsafe_to_merge: bool,
    pub conversations: Vec<Conversation>,
}

impl Work {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Whether failed checks are all there is.
    pub fn only_ci(&self) -> bool {
        !self.failed_checks.is_empty()
            && *self
                == Self {
                    failed_checks: self.failed_checks.clone(),
                    failed_runs: self.failed_runs.clone(),
                    ..Self::default()
                }
    }

    /// In a few words, for the log and the person.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.conflicts {
            parts.push("merge conflicts".to_owned());
        }
        if !self.failed_checks.is_empty() {
            parts.push(format!("CI failed ({})", self.failed_checks.join(", ")));
        }
        if let Some(score) = self.score {
            parts.push(format!("Greptile {score}/5"));
        }
        if self.unsafe_to_merge {
            parts.push("Greptile's security review says not to merge".to_owned());
        }
        match self.conversations.len() {
            0 => {}
            1 => parts.push("1 open conversation".to_owned()),
            count => parts.push(format!("{count} open conversations")),
        }
        parts.join(", ")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    Wait(String),
    /// Prompt the agent with all of it.
    Ask(Work),
    /// Run the failed jobs of these workflow runs again.
    Rerun(Vec<u64>),
    RequestReview,
    /// Resolve these conversations, which the agent dealt with.
    Resolve(Vec<String>),
    Merge,
    Merged,
    /// Give it back to the person, saying why.
    Stop(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Request {
    at: u64,
    /// The review there was then, which is not the answer.
    before: Option<String>,
}

/// What the run knows of one commit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Commit {
    seen_at: u64,
    /// When the agent finished a turn on it.
    answered_at: Option<u64>,
    /// The commit the agent's checkout was on after that turn, when it
    /// moved: the only push that turn may bring.
    pushed: Option<String>,
    rerun_at: Option<u64>,
    requested: Option<Request>,
    /// Greptile was asked again after the agent answered without a push.
    reviewed_again: bool,
    green_at: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct Memory {
    goal: Goal,
    head: String,
    commit: Commit,
    rounds: u32,
    merged_at: Option<u64>,
    /// The conversations the agent was given, with the comments each had.
    handed: HashMap<String, u64>,
    /// Those of them a later push dealt with.
    settled: HashSet<String>,
}

enum Ci {
    Running(String),
    Passed,
    Cancelled(Vec<u64>),
    Failed(Vec<u64>),
    /// GitHub lists no check for the commit.
    Missing,
}

enum Review {
    NotYet,
    Done { score: u8, safe: bool },
    Unreadable,
}

impl Memory {
    /// Starts from `head`, the commit the person approved.
    pub fn new(goal: Goal, head: String, now: u64) -> Self {
        Self {
            goal,
            head,
            commit: Commit {
                seen_at: now,
                ..Commit::default()
            },
            rounds: 0,
            merged_at: None,
            handed: HashMap::new(),
            settled: HashSet::new(),
        }
    }

    pub fn rounds(&self) -> u32 {
        self.rounds
    }

    pub fn can_rerun(&self) -> bool {
        self.commit.rerun_at.is_none()
    }

    /// The agent finished the turn it was asked for `work`, its checkout
    /// then on `local`, when that could be read.
    pub fn answered(&mut self, work: &Work, now: u64, local: Option<String>) {
        self.rounds += 1;
        self.commit.answered_at = Some(now);
        self.commit.pushed = local.filter(|local| *local != self.head);
        self.handed.extend(
            work.conversations
                .iter()
                .map(|conversation| (conversation.id.clone(), conversation.comments)),
        );
    }

    pub fn reran(&mut self, now: u64) {
        self.commit.rerun_at = Some(now);
        self.commit.green_at = None;
    }

    pub fn requested(&mut self, pr: &PullRequest, now: u64) {
        self.commit.reviewed_again = self.commit.answered_at.is_some();
        self.commit.requested = Some(Request {
            at: now,
            before: pr
                .greptile
                .as_ref()
                .map(|review| review.fingerprint.clone()),
        });
    }

    pub fn merging(&mut self, now: u64) {
        self.merged_at = Some(now);
    }

    pub fn next(&mut self, pr: Option<&PullRequest>, standing: &Standing, now: u64) -> Next {
        // Everything must pass on two reads in a row, with nothing between.
        let green_at = self.commit.green_at.take();
        match standing.state {
            State::Merged => return Next::Merged,
            State::Closed => return Next::Stop("it was closed".to_owned()),
            State::Open => {}
        }
        let Some(pr) = pr.filter(|pr| pr.head_sha == standing.head_sha) else {
            return Next::Wait("GitHub is updating the pull request".to_owned());
        };
        if pr.head_sha != self.head {
            // Only the commit the agent's own checkout made in a turn this
            // run asked for may move what was approved, not anyone's push.
            if self.commit.pushed.as_deref() != Some(pr.head_sha.as_str()) {
                return Next::Stop(format!(
                    "it got the commit {}, which the agent did not make, after you approved {}; \
                     run this again to approve it",
                    short(&pr.head_sha),
                    short(&self.head)
                ));
            }
            self.head.clone_from(&pr.head_sha);
            self.commit = Commit {
                seen_at: now,
                ..Commit::default()
            };
            self.settled.extend(self.handed.keys().cloned());
        }
        if let Some(at) = self.merged_at {
            return if standing.queued {
                Next::Wait("it is in the merge queue".to_owned())
            } else if now.saturating_sub(at) < SETTLES {
                Next::Wait("GitHub is merging it".to_owned())
            } else {
                Next::Stop("GitHub took it out of the merge queue".to_owned())
            };
        }
        if standing.draft {
            return Next::Stop("it is a draft".to_owned());
        }
        if pr.review_decision.as_deref() == Some("CHANGES_REQUESTED") {
            return Next::Stop("a reviewer requested changes".to_owned());
        }
        if let Some(theirs) = standing.conversations.iter().find(|found| !found.by_bot) {
            return Next::Stop(format!(
                "{}'s conversation on {} is open; a person's review is yours to settle",
                theirs.author, theirs.path
            ));
        }
        if let Some((found, person)) = standing
            .conversations
            .iter()
            .find_map(|found| found.people.first().map(|person| (found, person)))
        {
            return Next::Stop(format!(
                "{person} replied on the conversation on {}; a person's review is yours to settle",
                found.path
            ));
        }
        let dealt_with = standing
            .conversations
            .iter()
            .filter(|found| {
                self.settled.contains(&found.id)
                    || self
                        .handed
                        .get(&found.id)
                        .is_some_and(|comments| found.comments > *comments)
            })
            .map(|found| found.id.clone())
            .collect::<Vec<_>>();
        if !dealt_with.is_empty() {
            return Next::Resolve(dealt_with);
        }
        self.on_this_commit(pr, standing, now, green_at)
    }

    fn on_this_commit(
        &mut self,
        pr: &PullRequest,
        standing: &Standing,
        now: u64,
        green_at: Option<u64>,
    ) -> Next {
        let age = now.saturating_sub(self.commit.seen_at);
        let answered = self.commit.answered_at;
        if self.commit.pushed.is_some()
            && answered.is_some_and(|at| now.saturating_sub(at) < SETTLES)
        {
            return Next::Wait("waiting for the agent's push".to_owned());
        }
        if let Some(stuck) = latest(&standing.workflows).find(|run| {
            matches!(
                run.conclusion.as_deref(),
                Some("ACTION_REQUIRED" | "STARTUP_FAILURE")
            )
        }) && self.goal.ci
        {
            return Next::Stop(format!(
                "GitHub did not start the workflow {}; it needs you there",
                stuck.name
            ));
        }
        let conflicts = match gate(pr, PrCheck::NoConflicts) {
            PrGate::Failed(_) => true,
            PrGate::Passed(_) => false,
            PrGate::Pending(line) => return Next::Wait(line),
        };
        let ci = self.ci(pr, standing);
        let review = self.review(pr, standing);
        // With conflicts GitHub does not even start CI: nothing to wait for.
        if !conflicts {
            if self
                .commit
                .rerun_at
                .is_some_and(|at| now.saturating_sub(at) < SETTLES)
            {
                return Next::Wait("the failed jobs run again".to_owned());
            }
            let running = matches!(ci, Ci::Running(_));
            if matches!(review, Review::NotYet) {
                match &self.commit.requested {
                    None if age >= STARTS || (!running && age >= STARTS_AFTER_CI) => {
                        return Next::RequestReview;
                    }
                    Some(request) if now.saturating_sub(request.at) >= REVIEW_TAKES => {
                        return Next::Stop(format!(
                            "Greptile did not review {} within {} minutes",
                            short(&self.head),
                            REVIEW_TAKES / 60
                        ));
                    }
                    _ => {}
                }
            }
            match (&ci, &review) {
                (Ci::Missing, _) if age < STARTS => {
                    return Next::Wait("no check has started yet".to_owned());
                }
                (Ci::Missing, _) => {
                    return Next::Stop(format!("no check ran on {}", short(&self.head)));
                }
                (Ci::Running(line), _) => return Next::Wait(line.clone()),
                (_, Review::NotYet) => {
                    return Next::Wait(format!(
                        "waiting for Greptile to review {}",
                        short(&self.head)
                    ));
                }
                (_, Review::Unreadable) => {
                    return Next::Stop(
                        "Greptile's security review has a verdict this cannot read".to_owned(),
                    );
                }
                (Ci::Cancelled(runs), _) if self.can_rerun() && !runs.is_empty() => {
                    return Next::Rerun(runs.clone());
                }
                _ => {}
            }
        }
        let mut work = Work {
            conflicts,
            conversations: standing.conversations.clone(),
            ..Work::default()
        };
        if let Ci::Failed(runs) | Ci::Cancelled(runs) = ci {
            work.failed_runs = runs;
            work.failed_checks = pr.failed_checks.clone();
            work.failed_checks.extend(pr.cancelled_checks.clone());
            work.failed_checks.dedup();
            if work.failed_checks.is_empty() {
                work.failed_checks
                    .push("a check GitHub did not name".to_owned());
            }
        }
        if let Review::Done { score, safe } = review {
            work.score = (score < 5).then_some(score);
            work.unsafe_to_merge = !safe;
        }
        if work.is_empty() {
            // GitHub lists checks and reviews as they come in, so one read
            // can look finished a moment before something else starts.
            let first = *self.commit.green_at.insert(green_at.unwrap_or(now));
            return if now.saturating_sub(first) < CONFIRMS {
                Next::Wait("everything passed; looking once more before merging".to_owned())
            } else {
                Next::Merge
            };
        }
        if answered.is_some() {
            return self.after_no_push(&work);
        }
        if !self.goal.has_agent {
            return Next::Stop(format!("{}, and it has no open agent", work.summary()));
        }
        if self.rounds >= self.goal.rounds {
            return Next::Stop(match self.rounds {
                0 => work.summary(),
                rounds => format!("{} after {rounds} agent turns", work.summary()),
            });
        }
        Next::Ask(work)
    }

    /// The agent answered and pushed nothing: it took a failure for one the
    /// commit did not cause, or a finding for wrong, or needs the person.
    /// Each gets one more look that costs no turn.
    fn after_no_push(&self, work: &Work) -> Next {
        if !work.conflicts {
            if !work.failed_runs.is_empty() && self.can_rerun() {
                return Next::Rerun(work.failed_runs.clone());
            }
            let review_only = work.failed_checks.is_empty() && work.conversations.is_empty();
            if review_only && !self.commit.reviewed_again {
                return Next::RequestReview;
            }
        }
        Next::Stop(format!(
            "{}, and the agent pushed no fix; its answer says why",
            work.summary()
        ))
    }

    fn ci(&self, pr: &PullRequest, standing: &Standing) -> Ci {
        if !self.goal.ci {
            return Ci::Passed;
        }
        let going = standing
            .workflows
            .iter()
            .filter(|run| run.running)
            .map(|run| run.name.as_str())
            .collect::<Vec<_>>();
        if !pr.pending_checks.is_empty() {
            return Ci::Running(format!("CI: {} check(s) to go", pr.pending_checks.len()));
        }
        if !going.is_empty() {
            return Ci::Running(format!("CI: {} is running", going.join(", ")));
        }
        if pr.ci_state.is_none() {
            return Ci::Missing;
        }
        let runs = || {
            latest(&standing.workflows)
                .filter(|run| {
                    matches!(
                        run.conclusion.as_deref(),
                        Some("FAILURE" | "TIMED_OUT" | "CANCELLED")
                    )
                })
                .map(|run| run.run)
                .collect()
        };
        match gate(pr, PrCheck::CiPassed) {
            PrGate::Passed(_) => Ci::Passed,
            PrGate::Pending(line) => Ci::Running(line),
            PrGate::Failed(_) if pr.failed_checks.is_empty() && !pr.cancelled_checks.is_empty() => {
                Ci::Cancelled(runs())
            }
            PrGate::Failed(_) => Ci::Failed(runs()),
        }
    }

    fn review(&self, pr: &PullRequest, standing: &Standing) -> Review {
        if !self.goal.greptile {
            return Review::Done {
                score: 5,
                safe: true,
            };
        }
        let of_head = |commit: &Option<String>| commit.as_deref() == Some(pr.head_sha.as_str());
        let before = self
            .commit
            .requested
            .as_ref()
            .and_then(|request| request.before.as_deref());
        let Some(review) = pr.greptile.as_ref().filter(|review| {
            of_head(&review.commit)
                && !pr.greptile_pending
                && before != Some(review.fingerprint.as_str())
        }) else {
            return Review::NotYet;
        };
        // Its security review is a comment of its own, where it is turned on.
        let safe = match &standing.security {
            None => true,
            Some(security) if !of_head(&security.commit) => return Review::NotYet,
            Some(security) => match security.safe {
                Some(safe) => safe,
                None => return Review::Unreadable,
            },
        };
        Review::Done {
            score: review.score,
            safe,
        }
    }

    /// Where each requirement stands, for the panel in the chat.
    pub fn rows(&self, pr: &PullRequest, standing: &Standing) -> Vec<Row> {
        let mut rows = vec![match gate(pr, PrCheck::NoConflicts) {
            PrGate::Passed(_) => Row::new("No merge conflicts", Mark::Done, None),
            PrGate::Failed(line) => Row::new("No merge conflicts", Mark::Failed, Some(line)),
            PrGate::Pending(line) => Row::new("No merge conflicts", Mark::Waiting, Some(line)),
        }];
        if self.goal.ci {
            let (mark, detail) = match self.ci(pr, standing) {
                Ci::Passed => (Mark::Done, None),
                Ci::Running(line) => (Mark::Waiting, Some(line)),
                Ci::Missing => (Mark::Waiting, None),
                Ci::Cancelled(_) => (Mark::Failed, Some(pr.cancelled_checks.join(", "))),
                Ci::Failed(_) => (Mark::Failed, Some(pr.failed_checks.join(", "))),
            };
            rows.push(Row::new("CI", mark, detail));
        }
        if self.goal.greptile {
            let (mark, detail) = match self.review(pr, standing) {
                Review::Done {
                    score: 5..,
                    safe: true,
                } => (Mark::Done, None),
                Review::Done { score, safe: true } => (Mark::Failed, Some(format!("{score}/5"))),
                Review::Done { .. } => (Mark::Failed, Some("security".to_owned())),
                Review::NotYet | Review::Unreadable => (Mark::Waiting, None),
            };
            rows.push(Row::new("Greptile 5/5", mark, detail));
        }
        rows.push(match standing.conversations.len() {
            0 => Row::new("Conversations resolved", Mark::Done, None),
            open => Row::new(
                "Conversations resolved",
                Mark::Failed,
                Some(format!("{open} open")),
            ),
        });
        rows
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Done,
    Waiting,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub label: &'static str,
    pub mark: Mark,
    pub detail: Option<String>,
}

impl Row {
    fn new(label: &'static str, mark: Mark, detail: Option<String>) -> Self {
        Self {
            label,
            mark,
            detail: detail.filter(|detail| !detail.is_empty()),
        }
    }
}

/// The newest run of each workflow: a commit keeps the ones a label or an
/// edit of the pull request superseded.
fn latest(workflows: &[Workflow]) -> impl Iterator<Item = &Workflow> {
    workflows.iter().filter(|run| {
        !workflows
            .iter()
            .any(|other| other.name == run.name && other.run > run.run)
    })
}

pub fn short(sha: &str) -> &str {
    sha.get(..9).unwrap_or(sha)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "decide/tests.rs"]
mod tests;
