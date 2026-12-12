//! What a run goes through: once, once per item of an input-taking action
//! (`space`, `pane`, `pr`, `issue`, `repo`, `file`), or one `batch = true`
//! pass carrying all resolved items, each pass on the same approved plan.

mod resolve;

pub(crate) use resolve::candidate_repos;

use super::Job;
use crate::{drive::Drive, pr_gate, pr_watch, settings::Settings, spaces, store::Store};
use sheprd_automation::{
    BatchValues, FileValues, IssueValues, PaneValues, PrValues, RepoValues, Schedule, SpaceValues,
    TriggerPlan,
    report::{InputKind, ItemRef, RunInput},
};
use sheprd_core_client::agent::Until;
use std::{path::PathBuf, time::Instant};

/// One pass of a run.
pub(super) enum Pass {
    /// A trigger without `accepts` / `for_each`.
    Once,
    Space(SpaceValues),
    Pane(PaneValues),
    Pr(PrValues),
    Issue(IssueValues),
    Repo(RepoValues),
    File(FileValues),
    Batch {
        values: BatchValues,
        /// Present only when every item in the batch shares one git repository.
        repo: Option<PathBuf>,
    },
}

impl Pass {
    /// What its steps' summaries start with: `#1862`, space name, etc.
    pub(super) fn label(&self) -> Option<String> {
        match self {
            Self::Once => None,
            Self::Space(space) => Some(space.name.clone()),
            Self::Pane(pane) => Some(pane.id.clone()),
            Self::Pr(pr) => Some(format!("#{}", pr.number)),
            Self::Issue(issue) => Some(format!("issue #{}", issue.number)),
            Self::Repo(repo) => Some(repo.name.clone()),
            Self::File(file) => Some(file.rel_path.clone()),
            Self::Batch { values, .. } => Some(format!(
                "batch ({} {})",
                values.count,
                plural_kind(&values.kind, values.count)
            )),
        }
    }

    /// Repository root derived from this pass's item so personal scripts can
    /// run repository steps against the item's own repository.
    pub(super) fn repo(&self) -> Option<PathBuf> {
        let non_empty = |text: &str| (!text.is_empty()).then(|| PathBuf::from(text));
        match self {
            Self::Once => None,
            Self::Space(space) => non_empty(&space.repo),
            Self::Pane(pane) => non_empty(&pane.repo),
            Self::Pr(pr) => non_empty(&pr.repo).filter(|p| p.is_dir()),
            Self::Issue(issue) => non_empty(&issue.repo).filter(|p| p.is_dir()),
            Self::Repo(repo) => non_empty(&repo.path),
            Self::File(file) => non_empty(&file.repo),
            Self::Batch { repo, .. } => repo.clone(),
        }
    }

    /// Worktree directory associated with this pass, used for worktree-scoped
    /// right-sidebar panels and automatic progress bars.
    pub(super) fn worktree_cwd(&self) -> Option<PathBuf> {
        let non_empty = |text: &str| (!text.is_empty()).then(|| PathBuf::from(text));
        match self {
            Self::Once | Self::Pr(_) => None,
            Self::Space(space) => non_empty(&space.path),
            Self::Pane(pane) => non_empty(&pane.cwd),
            Self::Issue(issue) => non_empty(&issue.repo).filter(|p| p.is_dir()),
            Self::Repo(repo) => non_empty(&repo.path),
            Self::File(file) => non_empty(&file.repo).or_else(|| non_empty(&file.dir)),
            Self::Batch { repo, .. } => repo.clone(),
        }
    }
}

fn plural_kind(kind: &str, count: usize) -> String {
    if count == 1 {
        kind.to_owned()
    } else {
        format!("{kind}s")
    }
}

/// The passes of a run, and notes for its detail.
pub(super) type Chosen = (Vec<Pass>, Vec<String>);

/// The passes, with notes for the run's detail; `None` when an input-taking
/// trigger has nothing to go through; the reason when it cannot tell.
pub(super) fn choose_passes(
    store: &Store,
    settings: &Settings,
    drive: &Drive,
    job: &Job,
    trigger: &TriggerPlan,
    deadline: Instant,
) -> Result<Option<Chosen>, String> {
    let Some(kind) = trigger.for_each else {
        return Ok(Some((vec![Pass::Once], Vec::new())));
    };
    let until = Until {
        deadline,
        stop: &job.stop,
    };
    // Bounded as a step's drive is, so a Herdr that does not answer while
    // the items are listed still ends with a stop or the wall time.
    let drive = &drive.bounded(job.stop.clone(), deadline);
    let mut wanted: Option<Vec<ItemRef>> =
        job.input.as_ref().map(|input| normalize_items(kind, input));
    // Started by hand with nothing selected, an `on_pr` trigger goes through
    // the pull requests that are in its state now, not through every one.
    if wanted.is_none()
        && let Schedule::PullRequest { on, prs } = trigger.schedule
    {
        let repos = candidate_repos(store, job.repo.as_deref());
        wanted = Some(
            pr_watch::matching(&repos, settings.gh.as_deref(), drive, on, prs, until)
                .map_err(|error| format!("could not list the pull requests: {error}"))?,
        );
    }
    let wanted_slice = wanted.as_deref();
    let (passes, notes) = match kind {
        InputKind::Space => {
            let registered = candidate_repos(store, None);
            let chosen = spaces::passes(drive, job.repo.as_deref(), wanted_slice, &registered)
                .map_err(|error| format!("could not list the spaces: {error}"))?;
            let mut notes = Vec::new();
            if !chosen.missing.is_empty() {
                notes.push(format!(
                    "no longer open, skipped: {}",
                    chosen.missing.join(", ")
                ));
            }
            if !chosen.over_limit.is_empty() {
                notes.push(format!(
                    "a run goes through at most {} spaces; not run: {}",
                    pr_gate::MAX_PASSES,
                    chosen.over_limit.join(", ")
                ));
            }
            (chosen.passes.into_iter().map(Pass::Space).collect(), notes)
        }
        InputKind::Pane => resolve::resolve_panes(drive, job.repo.as_deref(), wanted_slice, until)?,
        InputKind::Pr => resolve::resolve_prs(
            store,
            settings,
            drive,
            job.repo.as_deref(),
            wanted_slice,
            until,
        )?,
        InputKind::Issue => {
            resolve::resolve_issues(store, settings, job.repo.as_deref(), wanted_slice, until)?
        }
        InputKind::Repo => resolve::resolve_repos(store, job.repo.as_deref(), wanted_slice)?,
        InputKind::File => resolve::resolve_files(job.repo.as_deref(), wanted_slice)?,
    };
    if passes.is_empty() {
        return Ok(None);
    }
    if trigger.batch {
        return Ok(Some((vec![resolve::fold_batch(kind, passes)], notes)));
    }
    Ok(Some((passes, notes)))
}

/// Adapts a single `--pane` input when targeting a `pr` trigger (legacy chat
/// button & `--pane` flag) and otherwise returns the input's items directly.
fn normalize_items(kind: InputKind, input: &RunInput) -> Vec<ItemRef> {
    if kind == InputKind::Pr
        && let Some(pane) = input.single_pane_id()
    {
        return vec![ItemRef::Pr {
            repo: None,
            number: None,
            pane: Some(pane.to_owned()),
        }];
    }
    input.items.clone()
}

/// Why an input-taking run went through nothing.
pub(super) fn nothing_to_do(job: &Job, trigger: &TriggerPlan) -> String {
    if job.input.is_none()
        && let Schedule::PullRequest { on, .. } = trigger.schedule
    {
        return format!("no watched pull request is in the state {} now", on.name());
    }
    match (&job.input, trigger.for_each) {
        (Some(input), Some(InputKind::Pr)) if input.single_pane_id().is_some() => {
            let pane = input.single_pane_id().unwrap_or_default();
            format!("no open pull request has the agent in pane {pane}")
        }
        (Some(input), Some(InputKind::Space)) => {
            let names = input
                .items
                .iter()
                .filter_map(|item| match item {
                    ItemRef::Space { id, path, .. } => id.as_deref().or(path.as_deref()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            format!("none of the spaces is open: {}", names.join(", "))
        }
        (Some(_), Some(InputKind::Pr)) => "none of the pull requests is open".to_owned(),
        (Some(_), Some(InputKind::Issue)) => "none of the issues is open".to_owned(),
        (Some(_), Some(InputKind::Repo)) => "none of the repositories exists".to_owned(),
        (Some(_), Some(InputKind::File)) => "none of the files exists".to_owned(),
        (Some(_), Some(InputKind::Pane)) => "none of the panes was found".to_owned(),
        (None, Some(InputKind::Space)) => "no open space belongs to the repository".to_owned(),
        (None, Some(InputKind::Pane)) => "no open agent pane was found".to_owned(),
        (None, Some(InputKind::Issue)) => "no open issue belongs to the repository".to_owned(),
        (None, Some(InputKind::Repo)) => "no repository is registered".to_owned(),
        (None, Some(InputKind::File)) => {
            "file automations require --file or a dropped/selected file".to_owned()
        }
        (_, _) => "no open pull request has an opened agent".to_owned(),
    }
}

#[cfg(all(test, unix))]
pub(crate) fn fold_batch_for_test(kind: InputKind, passes: Vec<Pass>) -> Pass {
    resolve::fold_batch(kind, passes)
}
