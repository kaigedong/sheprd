//! Open-agent discovery, native chat / terminal agent launching, multi-turn
//! prompting, and the `prompt_agent`, `pr_agents`, and `issue_agents` steps.

pub(crate) mod bound;
mod discovery;
mod read_only;
mod reuse;
mod space;

pub use discovery::{discover_open_agents, expand_issue_prompt, expand_pr_prompt};
pub(crate) use discovery::{find_agent_for_pr, git_branch, git_common_dir, git_default_branch};

use crate::{
    chat,
    drive::Drive,
    github::{self, Issue},
    herdr_core::{AgentStart, HerdrCore},
    process,
    runner::start_of_day,
    steps::{Error, Outcome, StepContext, StepResult, note},
    store::AgentRow,
    usage,
};
use discovery::{active_issue_branches, is_herdr_idle, prompt_open_agent, unique_issue_branch};
use sha2::{Digest, Sha256};
use sheprd_automation::{AgentMode, Dedupe, IssueSort, PrCondition, report::Tokens};
use sheprd_chat_protocol::EndpointId;
use sheprd_core_client::agent::Until;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// One currently opened agent tab/pane/terminal discovered on this host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenAgent {
    pub pane: String,
    pub space_id: Option<String>,
    pub cwd: Option<PathBuf>,
    pub branch: Option<String>,
    pub agent: Option<String>,
    pub idle: bool,
    pub chat_endpoint: Option<EndpointId>,
    /// `(owner/repo, pr_number)` pairs tracked in the chat's PR rail.
    pub pull_requests: Vec<(String, u64)>,
}

/// Parameters for starting a new agent (terminal or native chat) in a new worktree.
pub struct LaunchAgent<'a> {
    pub position: u32,
    pub harness: &'a str,
    pub mode: AgentMode,
    pub prompt: &'a str,
    pub follow_ups: &'a [String],
    pub worktree: Option<&'a str>,
    pub base: Option<&'a str>,
    /// A space to open a new tab in instead of a new worktree.
    pub space: Option<&'a str>,
    /// An existing directory to start the agent in instead of a new worktree.
    pub cwd: Option<&'a str>,
    pub wait: Option<Duration>,
    /// Prompt the agent this script started there before, if still open.
    pub reuse: bool,
    /// Start the chat unable to change anything; see [`read_only`].
    pub read_only: bool,
}

/// Parameters for `pr_agents`.
pub struct PrAgentsStep<'a> {
    pub position: u32,
    pub when: PrCondition,
    pub prompt: &'a str,
    pub limit: u32,
    pub idle_only: bool,
    pub once_per: Dedupe,
    pub wait: Option<Duration>,
}

/// Parameters for `issue_agents`.
pub struct IssueAgentsStep<'a> {
    pub position: u32,
    pub harness: &'a str,
    pub mode: AgentMode,
    pub prompt: &'a str,
    pub follow_ups: &'a [String],
    pub base: Option<&'a str>,
    pub sort: IssueSort,
    pub labels: &'a [String],
    pub exclude_labels: &'a [String],
    pub limit: u32,
    pub once_per: Dedupe,
    pub wait: Option<Duration>,
}

/// Starts a single agent (terminal or native chat) in a new worktree, records
/// it in the store, sends the initial prompt, and runs any chained follow-up
/// prompts turn-by-turn.
pub fn execute_agent(
    context: &StepContext<'_>,
    log: &Path,
    step: &LaunchAgent<'_>,
    until: Until<'_>,
) -> Outcome {
    if step.reuse
        && let Some(reused) = reuse::prompt_reused(context, log, step, until)
    {
        return reused;
    }
    let space = step.space.filter(|space| !space.is_empty());
    let cwd = step.cwd.filter(|cwd| !cwd.is_empty());
    let agent_args = if step.read_only {
        read_only::chat_args(step.harness, cwd.map(Path::new))?
    } else {
        Vec::new()
    };
    let launched = match (space, cwd) {
        (Some(_), _) | (None, Some(_)) => space::launch_in_space(
            context,
            space,
            cwd,
            step.harness,
            &agent_args,
            step.mode,
            step.position,
            until,
        )?,
        (None, None) => {
            let repo = context.repo.ok_or(Error::NoRepository)?;
            let branch = step.worktree.map(str::to_owned).unwrap_or_else(|| {
                format!(
                    "automate/{}-{}-{}",
                    context.script_name, context.run, step.position
                )
            });
            launch_one(
                context,
                repo,
                &branch,
                step.base,
                step.harness,
                step.mode,
                step.position,
                until,
            )?
        }
    };
    if let Err(error) = deliver_turns(
        context.drive,
        &launched.pane,
        launched.chat_endpoint.as_ref(),
        step.prompt,
        step.follow_ups,
        step.wait,
        until,
    ) {
        let reason = error.to_string();
        note(log, &reason);
        return Ok(StepResult {
            log_tail: process::tail(log, process::TAIL_BYTES)
                .map(|(text, _)| text)
                .unwrap_or(reason),
            worktree: Some(launched.cwd),
            pane: Some(launched.pane.clone()),
            run_id: Some(launched.pane),
            ..StepResult::default()
        });
    }
    if step.read_only {
        read_only::remember(
            context.store,
            context.script_path,
            &launched.pane,
            (context.now)(),
        );
    }
    let kind_word = match step.mode {
        AgentMode::Chat => "chat",
        AgentMode::Terminal => "agent",
    };
    let turns = 1 + step.follow_ups.len();
    let waited = if step.wait.is_some() {
        ", and it finished"
    } else {
        ""
    };
    let summary = format!(
        "started {} {kind_word} in pane {} at {} and sent {} prompt(s){waited}",
        step.harness, launched.pane, launched.cwd, turns
    );
    note(log, &summary);
    Ok(StepResult {
        ok: true,
        log_tail: summary,
        worktree: Some(launched.cwd),
        pane: Some(launched.pane.clone()),
        run_id: Some(launched.pane),
        ..StepResult::default()
    })
}

/// Sends a prompt to an already-opened agent or native chat pane/terminal,
/// enforcing script and host agent/token caps and recording usage tracking.
#[allow(clippy::too_many_arguments)]
pub fn execute_prompt_agent(
    context: &StepContext<'_>,
    log: &Path,
    position: u32,
    target: &str,
    prompt: &str,
    idle_only: bool,
    wait: Option<Duration>,
    until: Until<'_>,
) -> Outcome {
    let reservation = (context.reserve_agent)().map_err(Error::Budget)?;
    context.reserved.set(Some(reservation));

    let agents = discover_open_agents(context.drive, until)?;
    let found = agents.into_iter().find(|agent| agent.pane == target);
    let prompt_at = (context.now)();
    let (pane, harness, cwd, baseline) = match found {
        Some(agent) => {
            let cwd = agent
                .cwd
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let harness = agent.agent.clone().unwrap_or_else(|| "agent".to_owned());
            let baseline =
                snapshot_pane_tokens(context.drive, &harness, &agent.pane, &cwd, prompt_at);
            prompt_open_agent(context.drive, &agent, prompt, idle_only, wait, until)?;
            (agent.pane, harness, cwd, baseline)
        }
        None => {
            let (harness, baseline) = match context.drive {
                Drive::Herdr(herdr) => {
                    herdr.ensure_server()?;
                    let info = herdr.pane_agent(target)?;
                    if idle_only && !is_herdr_idle(info.agent_status.as_deref()) {
                        return Err(Error::AgentBusy {
                            pane: target.to_owned(),
                        });
                    }
                    let harness = info.agent.unwrap_or_else(|| "agent".to_owned());
                    let baseline = usage::tokens(
                        &harness,
                        "",
                        usage::existing_window(prompt_at),
                        info.agent_session.as_ref(),
                        &usage::home_dir(),
                    );
                    herdr.prompt(target, prompt, wait)?;
                    (harness, baseline)
                }
                Drive::HerdrCore(core) => {
                    core.prompt_existing(target, prompt, idle_only, wait.is_some(), until)?;
                    ("agent".to_owned(), None)
                }
                // A tmux chat would have been found above.
                Drive::Tmux(_) => {
                    return Err(crate::tmux::Error::NotChat(target.to_owned()).into());
                }
            };
            (target.to_owned(), harness, String::new(), baseline)
        }
    };
    record_existing_agent(
        context, position, &harness, &pane, &cwd, prompt_at, baseline,
    )?;
    let line = format!("prompted opened agent {pane}");
    note(log, &line);
    Ok(StepResult {
        ok: true,
        log_tail: line,
        pane: Some(pane.clone()),
        run_id: Some(pane),
        ..StepResult::default()
    })
}

/// Checks open GitHub PRs that have an opened agent in the SAME repository and
/// prompts every matching agent (respecting budgets, `limit`, `idle_only`, and
/// per-step `once_per` deduplication).
pub fn execute_pr_agents(
    context: &StepContext<'_>,
    log: &Path,
    step: &PrAgentsStep<'_>,
    until: Until<'_>,
) -> Outcome {
    let repo = context.repo.ok_or(Error::NoRepository)?;
    let repo_common = git_common_dir(repo);
    let (repo_slug, prs) = github::list_open_prs(repo, context.gh, until)?;
    let open = discover_open_agents(context.drive, until)?;
    let dispatch_kind = format!(
        "pr_agents:{}:{}:{}",
        step.position,
        step.when.name(),
        prompt_tag(step.prompt)
    );
    let mut prompted = 0u32;
    let mut skipped_busy = 0u32;
    let mut skipped_dedupe = 0u32;
    let mut last_pane: Option<String> = None;
    let mut notes = Vec::new();

    for pr in &prs {
        if prompted >= step.limit {
            break;
        }
        let Some(review_fp) = github::matches_pr_condition(pr, step.when) else {
            continue;
        };
        let Some(agent) = find_agent_for_pr(&open, pr, &repo_slug, repo_common.as_deref()) else {
            continue;
        };
        let item_key = format!("pr:{}", pr.number);
        let dedupe_fp = match step.once_per {
            Dedupe::Commit => Some(pr.head_sha.clone()),
            Dedupe::Review => Some(review_fp),
            Dedupe::None | Dedupe::Issue => None,
        };
        if let Some(fp) = dedupe_fp.as_deref()
            && context
                .store
                .has_dispatch(context.script_path, &dispatch_kind, &item_key, fp)?
        {
            skipped_dedupe += 1;
            continue;
        }
        if step.idle_only && !agent.idle {
            skipped_busy += 1;
            notes.push(format!(
                "skipped PR #{} ({}): agent {} is busy",
                pr.number, pr.head_branch, agent.pane
            ));
            continue;
        }
        let reservation = match (context.reserve_agent)() {
            Ok(slot) => slot,
            Err(reason) => {
                if prompted == 0 {
                    return Err(Error::Budget(reason));
                }
                notes.push(format!(
                    "stopped prompting further PR agents before #{}: {reason}",
                    pr.number
                ));
                break;
            }
        };
        context.reserved.set(Some(reservation));

        let rendered = expand_pr_prompt(step.prompt, pr);
        let harness = agent.agent.as_deref().unwrap_or("agent");
        let cwd = agent
            .cwd
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let prompt_at = (context.now)();
        let baseline = snapshot_pane_tokens(context.drive, harness, &agent.pane, &cwd, prompt_at);
        match prompt_open_agent(
            context.drive,
            agent,
            &rendered,
            step.idle_only,
            step.wait,
            until,
        ) {
            Ok(()) => {
                let agent_pos = synthetic_position(step.position, prompted);
                record_existing_agent(
                    context,
                    agent_pos,
                    harness,
                    &agent.pane,
                    &cwd,
                    prompt_at,
                    baseline,
                )?;
                prompted += 1;
                last_pane = Some(agent.pane.clone());
                if let Some(fp) = dedupe_fp.as_deref() {
                    context.store.record_dispatch(
                        context.script_path,
                        &dispatch_kind,
                        &item_key,
                        fp,
                        Some(&agent.pane),
                        (context.now)(),
                    )?;
                }
                notes.push(format!(
                    "prompted agent {} for PR #{} ({})",
                    agent.pane, pr.number, pr.head_branch
                ));
            }
            Err(Error::Chat(chat::Error::Busy)) | Err(Error::AgentBusy { .. }) => {
                drop(context.reserved.take());
                skipped_busy += 1;
                notes.push(format!(
                    "skipped PR #{}: agent {} became busy",
                    pr.number, agent.pane
                ));
            }
            Err(error) => {
                drop(context.reserved.take());
                return Err(error);
            }
        }
    }

    let summary = format!(
        "checked {} open PR(s) against {} opened agent(s): prompted {prompted}, skipped {skipped_busy} busy, {skipped_dedupe} already handled",
        prs.len(),
        open.len()
    );
    note(log, &summary);
    for line in &notes {
        note(log, line);
    }
    let tail = if notes.is_empty() {
        summary
    } else {
        format!("{summary}\n{}", notes.join("\n"))
    };
    Ok(StepResult {
        ok: true,
        log_tail: tail,
        pane: last_pane.clone(),
        run_id: last_pane,
        ..StepResult::default()
    })
}

/// Pulls open GitHub issues, sorts them, skips already-worked issues, launches
/// up to `limit` new workspaces/worktrees with native chats or terminal agents,
/// delivers multi-turn prompts concurrently across all launched issues, and
/// records each issue as dispatched only after its initial prompt succeeds.
pub fn execute_issue_agents(
    context: &StepContext<'_>,
    log: &Path,
    step: &IssueAgentsStep<'_>,
    until: Until<'_>,
) -> Outcome {
    let repo = context.repo.ok_or(Error::NoRepository)?;
    let fetched = github::list_open_issues(repo, context.gh, step.sort, until)?;
    let mut issues = fetched.issues;
    github::filter_and_sort_issues(&mut issues, step.labels, step.exclude_labels, step.sort);
    let repo_common = git_common_dir(repo);
    let active_issue_numbers =
        active_issue_branches(repo, context.drive, repo_common.as_deref(), until);
    let dispatch_kind = format!("issue_agents:{}:{}", step.position, prompt_tag(step.prompt));

    let mut launched_runs: Vec<(Issue, Launched)> = Vec::new();
    let mut skipped = 0u32;
    let mut notes = Vec::new();

    for issue in issues {
        if launched_runs.len() >= step.limit as usize {
            break;
        }
        if fetched.linked_to_pr.contains(&issue.number)
            || active_issue_numbers.contains(&issue.number)
        {
            skipped += 1;
            continue;
        }
        let item_key = format!("issue:{}", issue.number);
        if step.once_per == Dedupe::Issue
            && context.store.has_dispatch(
                context.script_path,
                &dispatch_kind,
                &item_key,
                "dispatched",
            )?
        {
            skipped += 1;
            continue;
        }
        let reservation = match (context.reserve_agent)() {
            Ok(slot) => slot,
            Err(reason) => {
                if launched_runs.is_empty() {
                    return Err(Error::Budget(reason));
                }
                notes.push(format!(
                    "stopped launching further issue agents before #{}: {reason}",
                    issue.number
                ));
                break;
            }
        };
        context.reserved.set(Some(reservation));
        let branch = unique_issue_branch(repo, &issue);
        let agent_pos = synthetic_position(
            step.position,
            u32::try_from(launched_runs.len()).unwrap_or(99),
        );
        let launched = launch_one(
            context,
            repo,
            &branch,
            step.base,
            step.harness,
            step.mode,
            agent_pos,
            until,
        )?;
        notes.push(format!(
            "started {} {} for issue #{} ({}) in {} (pane {})",
            step.harness, step.mode, issue.number, issue.title, launched.cwd, launched.pane
        ));
        launched_runs.push((issue, launched));
    }

    // Deliver initial + chained follow-up prompts concurrently across all
    // launched issues so issue #2 starts immediately without waiting on #1.
    let outcomes: Vec<(&Issue, &Launched, Result<bool, Error>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = launched_runs
            .iter()
            .map(|(issue, launched)| {
                let first = expand_issue_prompt(step.prompt, issue);
                let follow_ups: Vec<String> = step
                    .follow_ups
                    .iter()
                    .map(|text| expand_issue_prompt(text, issue))
                    .collect();
                let drive = context.drive;
                let wait = step.wait;
                scope.spawn(move || {
                    deliver_turns_tracking_first(
                        drive,
                        &launched.pane,
                        launched.chat_endpoint.as_ref(),
                        &first,
                        &follow_ups,
                        wait,
                        until,
                    )
                })
            })
            .collect();
        launched_runs
            .iter()
            .zip(handles)
            .map(|((issue, launched), handle)| {
                let outcome = match handle.join() {
                    Ok(res) => res,
                    Err(_) => Err(Error::DeliveryPanicked {
                        issue: issue.number,
                    }),
                };
                (issue, launched, outcome)
            })
            .collect()
    });

    let mut delivered = 0u32;
    let mut first_error: Option<Error> = None;
    let mut last_pane = None;
    let mut last_worktree = None;
    for (issue, launched, outcome) in outcomes {
        last_pane = Some(launched.pane.clone());
        last_worktree = Some(launched.cwd.clone());
        match outcome {
            Ok(true) => {
                delivered += 1;
                if step.once_per == Dedupe::Issue {
                    let item_key = format!("issue:{}", issue.number);
                    context.store.record_dispatch(
                        context.script_path,
                        &dispatch_kind,
                        &item_key,
                        "dispatched",
                        Some(&launched.pane),
                        (context.now)(),
                    )?;
                }
            }
            Ok(false) => {}
            Err(error) => {
                notes.push(format!(
                    "failed to deliver prompts for issue #{} (pane {}): {error}",
                    issue.number, launched.pane
                ));
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
    }

    let summary = format!(
        "launched {} issue agent(s), delivered prompts to {delivered} (skipped {skipped} already handled or linked to PRs)",
        launched_runs.len()
    );
    note(log, &summary);
    for line in &notes {
        note(log, line);
    }
    let tail = if notes.is_empty() {
        summary
    } else {
        format!("{summary}\n{}", notes.join("\n"))
    };
    if let Some(error) = first_error {
        note(log, &error.to_string());
        return Ok(StepResult {
            ok: false,
            log_tail: tail,
            worktree: last_worktree,
            pane: last_pane.clone(),
            run_id: last_pane,
            ..StepResult::default()
        });
    }
    Ok(StepResult {
        ok: true,
        log_tail: tail,
        worktree: last_worktree,
        pane: last_pane.clone(),
        run_id: last_pane,
        ..StepResult::default()
    })
}

struct Launched {
    pane: String,
    cwd: String,
    chat_endpoint: Option<EndpointId>,
}

pub(crate) fn synthetic_position(step_position: u32, index: u32) -> u32 {
    if index == 0 {
        step_position
    } else {
        10_000 + step_position * 100 + index.min(99)
    }
}

fn prompt_tag(prompt: &str) -> String {
    let digest = Sha256::digest(prompt.as_bytes());
    let mut hex = String::with_capacity(12);
    for byte in &digest[..6] {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

fn snapshot_pane_tokens(
    drive: &Drive,
    harness: &str,
    pane: &str,
    cwd: &str,
    now: i64,
) -> Option<Tokens> {
    let session = match drive {
        Drive::Herdr(herdr) => herdr.pane_agent(pane).ok().and_then(|a| a.agent_session),
        Drive::HerdrCore(_) | Drive::Tmux(_) => None,
    };
    usage::tokens(
        harness,
        cwd,
        usage::existing_window(now),
        session.as_ref(),
        &usage::home_dir(),
    )
}

fn record_tracked_agent(
    context: &StepContext<'_>,
    agent_position: u32,
    harness: &str,
    pane: &str,
    cwd: &str,
) -> Result<(), Error> {
    let row = AgentRow {
        run: context.run,
        position: agent_position,
        path: context.script_path.to_owned(),
        harness: harness.to_owned(),
        pane: pane.to_owned(),
        cwd: cwd.to_owned(),
        started_at: (context.now)(),
        terminals: context.drive.terminals(),
        ..AgentRow::default()
    };
    context.store.add_agent(&row)?;
    drop(context.reserved.take());
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn record_existing_agent(
    context: &StepContext<'_>,
    agent_position: u32,
    harness: &str,
    pane: &str,
    cwd: &str,
    started_at: i64,
    baseline: Option<Tokens>,
) -> Result<(), Error> {
    let row = AgentRow {
        run: context.run,
        position: agent_position,
        path: context.script_path.to_owned(),
        harness: harness.to_owned(),
        pane: pane.to_owned(),
        cwd: cwd.to_owned(),
        started_at,
        terminals: context.drive.terminals(),
        existing: true,
        base_tokens: baseline.unwrap_or_default(),
        ..AgentRow::default()
    };
    context
        .store
        .track_existing_agent(&row, baseline, start_of_day())?;
    drop(context.reserved.take());
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn launch_one(
    context: &StepContext<'_>,
    repo: &Path,
    branch: &str,
    base: Option<&str>,
    harness: &str,
    mode: AgentMode,
    agent_position: u32,
    until: Until<'_>,
) -> Result<Launched, Error> {
    let label = format!("{}-{}", context.script_name, context.run);
    let (pane, cwd, chat_endpoint) = match mode {
        AgentMode::Terminal => match context.drive {
            Drive::Herdr(herdr) => {
                herdr.ensure_server()?;
                let created = herdr.create_worktree(repo, branch, base)?;
                herdr.start_agent(&label, harness, &created.pane)?;
                (created.pane, created.path, None)
            }
            Drive::HerdrCore(core) => {
                let started = core.start_agent(
                    &AgentStart {
                        repo,
                        branch,
                        base,
                        harness,
                        label: &label,
                    },
                    until,
                )?;
                (
                    started.terminal,
                    started.checkout.to_string_lossy().into_owned(),
                    None,
                )
            }
            // Refused before a checkout is made for an agent that cannot
            // be prompted.
            Drive::Tmux(_) => return Err(crate::tmux::Error::TerminalAgent.into()),
        },
        AgentMode::Chat => {
            let acp = chat::find_program().ok_or(Error::Chat(chat::Error::ProgramMissing))?;
            let endpoint = EndpointId::random();
            match context.drive {
                Drive::Herdr(herdr) => {
                    herdr.ensure_server()?;
                    let created = herdr.create_worktree(repo, branch, base)?;
                    herdr.start_chat_in_pane(&created.pane, &acp, harness, &[], &endpoint)?;
                    (created.pane, created.path, Some(endpoint))
                }
                Drive::HerdrCore(core) => {
                    let started = core.start_chat(
                        &AgentStart {
                            repo,
                            branch,
                            base,
                            harness,
                            label: &label,
                        },
                        &acp,
                        &endpoint,
                        until,
                    )?;
                    (
                        started.terminal,
                        started.checkout.to_string_lossy().into_owned(),
                        Some(endpoint),
                    )
                }
                Drive::Tmux(tmux) => {
                    let checkout = HerdrCore::create_worktree(repo, branch, base, until)?;
                    let terminal = tmux.start_chat_in_dir(
                        &checkout,
                        harness,
                        &[],
                        &label,
                        None,
                        &acp,
                        &endpoint,
                    )?;
                    (
                        terminal,
                        checkout.to_string_lossy().into_owned(),
                        Some(endpoint),
                    )
                }
            }
        }
    };
    record_tracked_agent(context, agent_position, harness, &pane, &cwd)?;
    Ok(Launched {
        pane,
        cwd,
        chat_endpoint,
    })
}

fn deliver_turns(
    drive: &Drive,
    pane: &str,
    chat_endpoint: Option<&EndpointId>,
    first: &str,
    follow_ups: &[String],
    wait_last: Option<Duration>,
    until: Until<'_>,
) -> Result<(), Error> {
    deliver_turns_tracking_first(
        drive,
        pane,
        chat_endpoint,
        first,
        follow_ups,
        wait_last,
        until,
    )
    .map(drop)
}

/// Sends `first` and any `follow_ups` in sequence, returning `Ok(true)` once
/// all turns succeed, or `Err` if any turn fails.
fn deliver_turns_tracking_first(
    drive: &Drive,
    pane: &str,
    chat_endpoint: Option<&EndpointId>,
    first: &str,
    follow_ups: &[String],
    wait_last: Option<Duration>,
    until: Until<'_>,
) -> Result<bool, Error> {
    if let Some(endpoint) = chat_endpoint {
        chat::wait_ready(endpoint, until)?;
        let total = 1 + follow_ups.len();
        for (index, prompt) in std::iter::once(first)
            .chain(follow_ups.iter().map(String::as_str))
            .enumerate()
        {
            let is_last = index + 1 == total;
            let wait = !is_last || wait_last.is_some();
            chat::send_prompt(endpoint, prompt, false, wait, until)?;
        }
        return Ok(true);
    }
    let total = 1 + follow_ups.len();
    for (index, prompt) in std::iter::once(first)
        .chain(follow_ups.iter().map(String::as_str))
        .enumerate()
    {
        let is_last = index + 1 == total;
        let wait_duration = if !is_last {
            Some(
                until
                    .deadline
                    .saturating_duration_since(std::time::Instant::now()),
            )
        } else {
            wait_last
        };
        match drive {
            Drive::Herdr(herdr) => herdr.prompt(pane, prompt, wait_duration)?,
            Drive::HerdrCore(core) => core.prompt(pane, prompt, wait_duration.is_some(), until)?,
            Drive::Tmux(_) => return Err(crate::tmux::Error::NotChat(pane.to_owned()).into()),
        }
    }
    Ok(true)
}
