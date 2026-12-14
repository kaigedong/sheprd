//! What each step does on the host. A step never errors out of a run: any
//! failure, from a dirty checkout to Sheprd not answering, becomes a failed
//! step with the reason at the end of its log.

use crate::{
    agents::{self, IssueAgentsStep, LaunchAgent, PrAgentsStep},
    drive::Drive,
    fingerprint::WorktreeScripts,
    herdr_core::HerdrCore,
    paths::{Paths, private_dir, private_file},
    pr_gate, pr_land,
    process::{self, Job},
    runner::Reservation,
    store::Store,
    usage_gate,
};
use sheprd_automation::{PrValues, Resolved, Step};
use sheprd_core_client::agent::Until;
use std::{
    cell::{Cell, RefCell},
    ffi::OsStr,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

/// Why a step failed before or instead of running its command.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("agent in pane {pane} is busy; skipped because idle_only is set")]
    AgentBusy { pane: String },
    #[error("the approved workspace, conversation or pull request changed; scheduling paused")]
    BoundTarget,
    #[error("watch reset while checking the pull request")]
    WatchReset,
    #[error("budget cap reached: {0}")]
    Budget(String),
    #[error(transparent)]
    Chat(#[from] crate::chat::Error),
    #[error("prompt delivery thread panicked for issue #{issue}")]
    DeliveryPanicked { issue: u64 },
    #[error("the checkout has uncommitted changes; the step does not stash or reset")]
    Dirty,
    #[error("git {command}: {stderr}")]
    Git {
        command: &'static str,
        stderr: String,
    },
    #[error(transparent)]
    GitHub(#[from] crate::github::Error),
    #[error(transparent)]
    Herdr(#[from] crate::herdr::Error),
    #[error(transparent)]
    HerdrCore(#[from] crate::herdr_core::Error),
    #[error(transparent)]
    Tmux(#[from] crate::tmux::Error),
    #[error("worktree scripts need a Unix shell")]
    NeedsUnixShell,
    #[error("{harness} cannot be started read-only; read_only works only for claude chats")]
    ReadOnlyHarness { harness: String },
    #[error("{} has no {name} script", path.display())]
    NoWorktreeScript { path: PathBuf, name: String },
    #[error("a personal script has no repository; move it to a repository's .herdr/automations")]
    NoRepository,
    #[error("no worktree directory is known for this step; pass `cwd` or run against a space/repo")]
    NoWorktree,
    #[error(transparent)]
    WorktreeRail(#[from] sheprd_chat_protocol::worktree_rail::Error),
    #[error("pr_check runs only in a pass of a for_each = \"pr\" trigger")]
    NoPullRequest,
    #[error(
        "pr_land merges only a pull request you picked: run it from that pull request's chat, or with --pr"
    )]
    NoPickedPullRequest,
    #[error(
        "spaces are Herdr 1 workspaces, and this host drives Herdr 2, whose spaces Sheprd keeps"
    )]
    SpacesNeedHerdr,
    #[error(transparent)]
    Notify(#[from] crate::notify::Error),
    #[error(transparent)]
    Run(#[from] crate::Error),
    #[error(
        "a command that uses an earlier step's output needs a Unix shell; cmd cannot keep it from being read as commands"
    )]
    TokensNeedUnixShell,
    #[error("{provider} is not a usage provider; use an id such as claude or codex")]
    UnknownUsageProvider { provider: String },
    #[error("could not read {provider} usage: {source}")]
    Usage {
        provider: String,
        #[source]
        source: sheprd_usage::Error,
    },
    #[error("{provider} has no sign-in on this host that can be read without asking")]
    UsageNotSignedIn { provider: String },
    #[error("could not start the usage read: {0}")]
    UsageThread(#[source] std::io::Error),
    #[error("the usage read was stopped on request")]
    UsageStopped,
    #[error("the usage read ran past the step's timeout")]
    UsageTimedOut,
    #[error("the checkout is on {current}, not {wanted}; the step does not switch branches")]
    WrongBranch { current: String, wanted: String },
}

/// Where and for whom a step runs.
pub struct StepContext<'a> {
    pub paths: &'a Paths,
    pub store: &'a Store,
    pub drive: &'a Drive,
    /// Optional explicit `gh` binary path (from host settings or tests).
    pub gh: Option<&'a Path>,
    /// Optional explicit `sheprd` binary path (from host settings or tests).
    pub sheprd: Option<&'a Path>,
    pub run: i64,
    pub script_path: &'a str,
    pub source_hash: &'a str,
    pub script_name: &'a str,
    /// The repository a repository script runs against.
    pub repo: Option<&'a Path>,
    /// The worktree directory targeted by the current pass, if any.
    pub worktree_cwd: Option<&'a Path>,
    /// Its worktree scripts as approved and read when the run started.
    pub worktree: Option<&'a WorktreeScripts>,
    pub stop: &'a Arc<AtomicBool>,
    /// The host slot the runner reserved for an agent step, released once
    /// the agent is recorded and counts itself.
    pub reserved: &'a Cell<Option<Reservation>>,
    /// Reserves an additional agent slot (checking script & host caps) for
    /// multi-agent steps such as `issue_agents`.
    pub reserve_agent: &'a dyn Fn() -> Result<Reservation, String>,
    /// The pull request of a `for_each = "pr"` pass, which `pr_check`
    /// reads and refreshes for the tokens of the steps after it.
    pub pr: Option<&'a RefCell<PrValues>>,
    /// The head commit of the pull request a person started the run for,
    /// as it was when the pass began; `None` when nobody picked one.
    pub picked: Option<&'a str>,
    pub now: fn() -> i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StepResult {
    pub ok: bool,
    pub exit: Option<i32>,
    pub log_tail: String,
    pub worktree: Option<String>,
    pub pane: Option<String>,
    /// What `{run_id:N}` fills in with: the agent's pane.
    pub run_id: Option<String>,
    pub cpu_ms: Option<u64>,
    pub peak_memory: Option<u64>,
}

/// Runs step `position` (from 1), given at most `timeout`.
pub fn execute(
    context: &StepContext<'_>,
    step: &Resolved,
    position: u32,
    timeout: Duration,
) -> StepResult {
    let log = context.paths.step_log(context.run, position);
    // Herdr calls end with the step too, as its commands do.
    let deadline = Instant::now() + timeout;
    let drive = context.drive.bounded(context.stop.clone(), deadline);
    let context = &StepContext {
        paths: context.paths,
        store: context.store,
        drive: &drive,
        gh: context.gh,
        sheprd: context.sheprd,
        run: context.run,
        script_path: context.script_path,
        source_hash: context.source_hash,
        script_name: context.script_name,
        repo: context.repo,
        worktree_cwd: context.worktree_cwd,
        worktree: context.worktree,
        stop: context.stop,
        reserved: context.reserved,
        reserve_agent: context.reserve_agent,
        pr: context.pr,
        picked: context.picked,
        now: context.now,
    };
    let until = Until {
        deadline,
        stop: context.stop,
    };
    let result = match &step.call.step {
        Step::Pull { branch } => pull(context, &log, branch, timeout),
        Step::RailPanel { cwd, panel } => rail_panel(context, cwd.as_deref(), panel),
        Step::RailRemove { id, cwd } => rail_remove(context, id, cwd.as_deref()),
        Step::Run { name } => worktree_script(context, &log, name, timeout),
        Step::Sh { command } => shell(context, &log, command, &step.env, timeout),
        Step::Worktree { name, base } => worktree(context, name, base.as_deref(), until),
        Step::Agent {
            harness,
            mode,
            prompt,
            follow_ups,
            worktree,
            base,
            space,
            cwd,
            wait,
            reuse,
            read_only,
        } => agents::execute_agent(
            context,
            &log,
            &LaunchAgent {
                position,
                harness,
                mode: *mode,
                prompt,
                follow_ups,
                worktree: worktree.as_deref(),
                base: base.as_deref(),
                space: space.as_deref(),
                cwd: cwd.as_deref(),
                wait: wait.then_some(timeout),
                reuse: *reuse,
                read_only: *read_only,
            },
            until,
        ),
        Step::ChatTask { task } => agents::bound::execute(context, &log, position, task, until),
        Step::PromptAgent {
            target,
            prompt,
            idle_only,
            wait,
        } => agents::execute_prompt_agent(
            context,
            &log,
            position,
            target,
            prompt,
            *idle_only,
            wait.then_some(timeout),
            until,
        ),
        Step::PrAgents {
            when,
            prompt,
            limit,
            idle_only,
            once_per,
            wait,
        } => agents::execute_pr_agents(
            context,
            &log,
            &PrAgentsStep {
                position,
                when: *when,
                prompt,
                limit: *limit,
                idle_only: *idle_only,
                once_per: *once_per,
                wait: wait.then_some(timeout),
            },
            until,
        ),
        Step::IssueAgents {
            harness,
            mode,
            prompt,
            follow_ups,
            base,
            sort,
            labels,
            exclude_labels,
            limit,
            once_per,
            wait,
        } => agents::execute_issue_agents(
            context,
            &log,
            &IssueAgentsStep {
                position,
                harness,
                mode: *mode,
                prompt,
                follow_ups,
                base: base.as_deref(),
                sort: *sort,
                labels,
                exclude_labels,
                limit: *limit,
                once_per: *once_per,
                wait: wait.then_some(timeout),
            },
            until,
        ),
        Step::Notify { text } => notify(context, text, until),
        Step::PrCheck {
            requires,
            wait_seconds,
        } => pr_gate::execute(
            context,
            &log,
            *requires,
            wait_seconds.map(Duration::from_secs),
            until,
        ),
        Step::PrLand {
            method,
            bypass_queue,
            rounds,
            ci,
            greptile,
        } => pr_land::execute(
            context,
            &log,
            pr_land::Land {
                position,
                method: *method,
                bypass_queue: *bypass_queue,
                rounds: *rounds,
                ci: *ci,
                greptile: *greptile,
            },
            until,
        ),
        Step::UsageCheck {
            provider,
            window,
            spare,
            max_used,
        } => usage_gate::execute(&log, provider, *window, *spare, *max_used, until),
    };
    match result {
        Ok(mut result) => {
            if result.log_tail.is_empty() {
                result.log_tail = process::tail(&log, process::TAIL_BYTES)
                    .map(|(text, _)| text)
                    .unwrap_or_default();
            }
            result
        }
        Err(error) => {
            // The display boundary: the reason becomes the step's log.
            let reason = error.to_string();
            note(&log, &reason);
            StepResult {
                log_tail: process::tail(&log, process::TAIL_BYTES)
                    .map(|(text, _)| text)
                    .unwrap_or(reason),
                ..StepResult::default()
            }
        }
    }
}

/// Appends a line to a step's log, best effort.
pub(crate) fn note(log: &Path, line: &str) {
    if let Some(parent) = log.parent() {
        let _ = private_dir(parent);
    }
    if let Ok(mut file) = private_file().create(true).append(true).open(log) {
        let _ = writeln!(file, "{line}");
    }
}

pub(crate) type Outcome = Result<StepResult, Error>;

fn repo<'a>(context: &StepContext<'a>) -> Result<&'a Path, Error> {
    context.repo.ok_or(Error::NoRepository)
}

fn finished(job: &Job<'_>) -> Outcome {
    let finished = process::run(job)?;
    if finished.timed_out {
        note(
            job.log,
            "sheprd-automate: the step ran past its timeout and was stopped",
        );
    }
    if finished.stopped {
        note(job.log, "sheprd-automate: the run was stopped");
    }
    Ok(StepResult {
        ok: finished.ok(),
        exit: finished.exit,
        log_tail: process::tail(job.log, process::TAIL_BYTES)
            .map(|(text, _)| text)
            .unwrap_or_default(),
        cpu_ms: finished.cpu_ms,
        peak_memory: finished.peak_memory,
        ..StepResult::default()
    })
}

/// Fast-forwards `branch` in the main checkout. Refuses a dirty checkout or
/// one on another branch rather than stash, reset or switch.
fn pull(context: &StepContext<'_>, log: &Path, branch: &str, timeout: Duration) -> Outcome {
    let repo = repo(context)?;
    let git = |command: &'static str, args: &[&str]| -> Result<String, Error> {
        let output = sheprd_client::new_command("git")
            .arg("-C")
            .arg(repo)
            .args(args)
            .output()
            .map_err(crate::Error::io("git"))?;
        if !output.status.success() {
            return Err(Error::Git {
                command,
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    let current = git("symbolic-ref", &["symbolic-ref", "--short", "HEAD"])?;
    if current != branch {
        return Err(Error::WrongBranch {
            current,
            wanted: branch.to_owned(),
        });
    }
    if !git("status", &["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
        return Err(Error::Dirty);
    }
    let args = [
        OsStr::new("-C"),
        repo.as_os_str(),
        OsStr::new("pull"),
        OsStr::new("--ff-only"),
    ];
    finished(&Job {
        program: OsStr::new("git"),
        args: &args,
        cwd: Some(repo),
        env: &[],
        log,
        timeout,
        stop: context.stop,
    })
}

/// The `setup` or `run` script of the repository's `.herdr/worktree.toml`,
/// as approved and read when the run started, run as Sheprd runs it.
fn worktree_script(
    context: &StepContext<'_>,
    log: &Path,
    name: &str,
    timeout: Duration,
) -> Outcome {
    let repo = repo(context)?;
    let script = context
        .worktree
        .and_then(|scripts| scripts.get(name))
        .ok_or_else(|| Error::NoWorktreeScript {
            path: repo.join(".herdr").join("worktree.toml"),
            name: name.to_owned(),
        })?;
    if cfg!(windows) {
        return Err(Error::NeedsUnixShell);
    }
    let env = [
        ("HERDR_WORKTREE_SCRIPT".to_owned(), script.to_owned()),
        (
            "HERDR_WORKTREE_PATH".to_owned(),
            repo.to_string_lossy().into_owned(),
        ),
    ];
    let args = [
        OsStr::new("-ec"),
        OsStr::new("eval \"$HERDR_WORKTREE_SCRIPT\""),
    ];
    finished(&Job {
        program: OsStr::new("/bin/sh"),
        args: &args,
        cwd: Some(repo),
        env: &env,
        log,
        timeout,
        stop: context.stop,
    })
}

fn shell(
    context: &StepContext<'_>,
    log: &Path,
    command: &str,
    env: &[(String, String)],
    timeout: Duration,
) -> Outcome {
    // `cmd` expands `%NAME%` before it parses the line, so a value would
    // be read as commands: refuse rather than hand it over.
    if cfg!(windows) && !env.is_empty() {
        return Err(Error::TokensNeedUnixShell);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let cwd = context.repo.map(Path::to_path_buf).or(home);
    let mut variables = env.to_vec();
    variables.push((
        "HERDR_AUTOMATION".to_owned(),
        context.script_name.to_owned(),
    ));
    variables.push(("HERDR_AUTOMATION_RUN".to_owned(), context.run.to_string()));
    let (program, args): (&OsStr, [&OsStr; 2]) = if cfg!(windows) {
        (OsStr::new("cmd"), [OsStr::new("/C"), OsStr::new(command)])
    } else {
        (
            OsStr::new("/bin/sh"),
            [OsStr::new("-c"), OsStr::new(command)],
        )
    };
    finished(&Job {
        program,
        args: &args,
        cwd: cwd.as_deref(),
        env: &variables,
        log,
        timeout,
        stop: context.stop,
    })
}

fn worktree(
    context: &StepContext<'_>,
    name: &str,
    base: Option<&str>,
    until: Until<'_>,
) -> Outcome {
    let repo = repo(context)?;
    let (path, pane) = match context.drive {
        Drive::Herdr(herdr) => {
            herdr.ensure_server()?;
            let created = herdr.create_worktree(repo, name, base)?;
            (created.path, Some(created.pane))
        }
        // herdr-core and tmux have no workspace to open a shell in; the
        // checkout is what later steps use.
        Drive::HerdrCore(_) | Drive::Tmux(_) => {
            let checkout = HerdrCore::create_worktree(repo, name, base, until)?;
            (checkout.to_string_lossy().into_owned(), None)
        }
    };
    Ok(StepResult {
        ok: true,
        log_tail: format!("created worktree {path} on {name}"),
        worktree: Some(path),
        pane,
        ..StepResult::default()
    })
}

fn notify(context: &StepContext<'_>, text: &str, until: Until<'_>) -> Outcome {
    match context.drive {
        Drive::Herdr(herdr) => {
            herdr.ensure_server()?;
            herdr.notify(context.script_name, text)?;
        }
        Drive::HerdrCore(_) | Drive::Tmux(_) => {
            crate::notify::show(context.script_name, text, || until.check().is_err())?
        }
    }
    Ok(StepResult {
        ok: true,
        log_tail: format!("notified: {text}"),
        ..StepResult::default()
    })
}

fn target_worktree<'a>(
    context: &'a StepContext<'a>,
    cwd: Option<&'a str>,
) -> Result<&'a Path, Error> {
    cwd.filter(|path| !path.is_empty())
        .map(Path::new)
        .or(context.worktree_cwd)
        .or(context.repo)
        .ok_or(Error::NoWorktree)
}

fn rail_panel(
    context: &StepContext<'_>,
    cwd: Option<&str>,
    panel: &sheprd_chat_protocol::RailPanel,
) -> Outcome {
    let target = target_worktree(context, cwd)?;
    let root = sheprd_chat_protocol::worktree_rail::resolve_worktree_root(target);
    let base = context
        .paths
        .worktree_rail
        .as_deref()
        .ok_or(sheprd_chat_protocol::worktree_rail::Error::NoDir)?;
    let owner = crate::rail_progress::clean_label(context.script_name, "automation");
    let entry = sheprd_chat_protocol::WorktreeRailPanel {
        panel: panel.clone(),
        source: sheprd_chat_protocol::RailSource::Automation,
        owner: Some(owner),
        run_id: Some(context.run),
        updated_at: Some((context.now)()),
    };
    sheprd_chat_protocol::worktree_rail::upsert_in(base, &root, &entry)?;
    Ok(StepResult {
        ok: true,
        log_tail: format!(
            "updated worktree rail panel `{}` ({}) for {}",
            panel.id,
            panel.title,
            root.display()
        ),
        worktree: Some(root.to_string_lossy().into_owned()),
        ..StepResult::default()
    })
}

fn rail_remove(context: &StepContext<'_>, id: &str, cwd: Option<&str>) -> Outcome {
    let target = target_worktree(context, cwd)?;
    let root = sheprd_chat_protocol::worktree_rail::resolve_worktree_root(target);
    let base = context
        .paths
        .worktree_rail
        .as_deref()
        .ok_or(sheprd_chat_protocol::worktree_rail::Error::NoDir)?;
    let removed = sheprd_chat_protocol::worktree_rail::remove_in(base, &root, id)?;
    let log_tail = if removed {
        format!("removed worktree rail panel `{id}` for {}", root.display())
    } else {
        format!(
            "worktree rail panel `{id}` was already absent for {}",
            root.display()
        )
    };
    Ok(StepResult {
        ok: true,
        log_tail,
        worktree: Some(root.to_string_lossy().into_owned()),
        ..StepResult::default()
    })
}
