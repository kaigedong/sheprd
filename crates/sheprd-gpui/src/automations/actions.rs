//! What a click asks of a host: run a script now, pause or resume it or the
//! whole host, stop a run, start the daemon, approve a script. Each runs
//! `herdr-automate` on the background executor; the host is read again
//! once it answers, and a refusal is shown in the window's language, with
//! what the program said kept as it worded it.

use super::{Error, HostState, Machine, fetch};
use crate::{
    SheprdWindow,
    i18n::{Localize, fl},
    window::Flash,
};
use gpui::{prelude::*, *};
use sheprd_automation::report::{ItemRef, RunInput};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Approve exactly the content whose hash the dialog showed.
    Approve {
        path: String,
        hash: String,
    },
    /// Install a built-in sample as a personal script, which runs on every
    /// repository automations run on, or, with `repo`, copy it into
    /// `repo/.herdr/automations`.
    InstallSample {
        id: String,
        repo: Option<String>,
    },
    Pause {
        path: String,
    },
    PauseAll,
    /// Cap the tokens all scripts on the host use per day.
    SetTokensPerDay {
        tokens: u64,
    },
    /// Let automations run on the repository at `path`.
    RepoAdd {
        path: String,
    },
    /// Stop automations from running on a repository: every path it is
    /// registered through, its own and its worktrees'.
    RepoRemove {
        paths: Vec<String>,
    },
    Resume {
        path: String,
    },
    ResumeAll,
    RunNow {
        path: String,
        /// A trigger's name or its number from 1; `None` starts the first
        /// manual trigger, else the first.
        trigger: Option<String>,
        /// Typed items passed to an input-taking action or `for_each` trigger.
        input: Option<RunInput>,
    },
    Start,
    Stop {
        run: i64,
    },
}

impl Action {
    /// The command line after `herdr-automate`, before `--json`.
    pub(crate) fn args(&self) -> Vec<String> {
        let mut owned: Vec<String> = Vec::new();
        match self {
            Self::Approve { path, hash } => {
                owned.extend(["approve", path.as_str(), "--hash", hash.as_str()].map(str::to_owned))
            }
            Self::InstallSample { id, repo } => {
                owned.extend(["install-sample", id.as_str()].map(str::to_owned));
                if let Some(repo) = repo {
                    owned.extend(["--repo", repo.as_str()].map(str::to_owned));
                }
            }
            Self::SetTokensPerDay { tokens } => owned.extend([
                "caps".to_owned(),
                "tokens-per-day".to_owned(),
                tokens.to_string(),
            ]),
            Self::RepoAdd { path } => {
                owned.extend(["repo", "add", path.as_str()].map(str::to_owned))
            }
            Self::RepoRemove { paths } => {
                owned.extend(["repo", "remove"].map(str::to_owned));
                owned.extend(paths.iter().cloned());
            }
            Self::Pause { path } => owned.extend(["pause", path.as_str()].map(str::to_owned)),
            Self::PauseAll => owned.extend(["pause", "--all"].map(str::to_owned)),
            Self::Resume { path } => owned.extend(["resume", path.as_str()].map(str::to_owned)),
            Self::ResumeAll => owned.extend(["resume", "--all"].map(str::to_owned)),
            Self::RunNow {
                path,
                trigger,
                input,
            } => {
                owned.push("run-now".to_owned());
                owned.push(path.clone());
                if let Some(trigger) = trigger {
                    owned.push("--trigger".to_owned());
                    owned.push(trigger.clone());
                }
                if let Some(input) = input {
                    if let Some(pane) = input.single_pane_id() {
                        owned.push("--pane".to_owned());
                        owned.push(pane.to_owned());
                    } else {
                        for item in &input.items {
                            match item {
                                ItemRef::Space { id, path, .. } => {
                                    // Prefer path for Herdr 2 checkouts, ID for Herdr 1 workspaces.
                                    if let Some(val) = id.as_deref().or(path.as_deref()) {
                                        owned.push("--space".to_owned());
                                        owned.push(val.to_owned());
                                    }
                                }
                                ItemRef::Pane { id } => {
                                    owned.push("--pane".to_owned());
                                    owned.push(id.clone());
                                }
                                ItemRef::Pr { repo, number, pane } => {
                                    if let Some(number) = number {
                                        owned.push("--pr".to_owned());
                                        let arg = match repo.as_deref() {
                                            Some(r) if !r.is_empty() => format!("{r}#{number}"),
                                            _ => number.to_string(),
                                        };
                                        owned.push(arg);
                                    } else if let Some(pane) = pane {
                                        owned.push("--pane".to_owned());
                                        owned.push(pane.clone());
                                    }
                                }
                                ItemRef::Issue { repo, number } => {
                                    owned.push("--issue".to_owned());
                                    let arg = match repo.as_deref() {
                                        Some(r) if !r.is_empty() => format!("{r}#{number}"),
                                        _ => number.to_string(),
                                    };
                                    owned.push(arg);
                                }
                                ItemRef::Repo { path } => {
                                    owned.push("--repo".to_owned());
                                    owned.push(path.clone());
                                }
                                ItemRef::File { path } => {
                                    owned.push("--file".to_owned());
                                    owned.push(path.clone());
                                }
                            }
                        }
                    }
                }
            }
            Self::Start => owned.push("start".to_owned()),
            Self::Stop { run } => {
                owned.push("stop".to_owned());
                owned.push(run.to_string());
            }
        }
        owned
    }

    /// Whether what changed shows by itself, so success needs no message.
    fn quiet(&self) -> bool {
        matches!(
            self,
            Self::RepoAdd { .. } | Self::RepoRemove { .. } | Self::SetTokensPerDay { .. }
        )
    }

    /// What the button says while the host works on it.
    pub(crate) fn doing(&self) -> String {
        match self {
            Self::Approve { .. } => fl!("automations-doing-approve"),
            Self::InstallSample { .. } => fl!("automations-doing-install-sample"),
            Self::Pause { .. } | Self::PauseAll => fl!("automations-doing-pause"),
            Self::RepoAdd { .. } | Self::RepoRemove { .. } | Self::SetTokensPerDay { .. } => {
                fl!("automations-updating")
            }
            Self::Resume { .. } | Self::ResumeAll => fl!("automations-doing-resume"),
            Self::RunNow { .. } => fl!("automations-doing-run"),
            Self::Start => fl!("automations-doing-start"),
            Self::Stop { .. } => fl!("automations-doing-stop"),
        }
    }
}

impl HostState {
    /// Whether `action` is what the host is busy with.
    pub(crate) fn doing(&self, action: &Action) -> bool {
        self.busy.as_ref().is_some_and(|(busy, _)| busy == action)
    }
}

impl SheprdWindow {
    /// Asks `machine` to do `action`, unless it is busy with another.
    pub(crate) fn automation_action(
        &mut self,
        machine: &Machine,
        action: Action,
        cx: &mut Context<Self>,
    ) {
        let cancelled = self.automations.cancelled();
        let Some(host) = self.automations.host_mut(machine) else {
            return;
        };
        if host.busy.is_some() {
            return;
        }
        let script_host = host.host.clone();
        let args = action.args();
        let work = cx.background_executor().spawn(async move {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            fetch::act(&script_host, &args, &cancelled)
        });
        let machine = machine.clone();
        let label = host.label.clone();
        let quiet = action.quiet();
        let cap = match action {
            Action::SetTokensPerDay { tokens } => Some(tokens),
            _ => None,
        };
        let task = cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |this, cx| {
                this.automation_acted(&machine, &label, done, quiet, cap, cx);
            });
        });
        host.busy = Some((action, task));
        cx.notify();
    }

    fn automation_acted(
        &mut self,
        machine: &Machine,
        label: &str,
        done: Result<sheprd_automation::report::Done, Error>,
        quiet: bool,
        cap: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        if let Some(host) = self.automations.host_mut(machine) {
            host.busy = None;
            // What changed shows at once rather than at the next tick.
            host.last = None;
        }
        match done {
            Ok(done) if !quiet && !done.message.trim().is_empty() => {
                self.show_flash(Flash::success(format!("{label}: {}", done.message)), cx);
            }
            Ok(_) => {}
            Err(error) => {
                // A cap the host refused goes back to the one it reports; a
                // cap moved since, or while another command ran, still saves.
                if cap.is_some() && self.automations.cap_pending.get(machine) == cap.as_ref() {
                    self.automations.cap_pending.remove(machine);
                }
                self.automation_failed(label, &error, cx);
            }
        }
        self.poll_automations(cx);
        cx.notify();
    }

    /// Says what went wrong on `label`.
    pub(crate) fn automation_failed(&mut self, label: &str, error: &Error, cx: &mut Context<Self>) {
        tracing::warn!(category = "automations", host = label, %error, "automation command failed");
        self.show_flash(Flash::warning(failure(label, error)), cx);
    }
}

/// The warning for a command that failed on the host named `label`.
pub(super) fn failure(label: &str, error: &Error) -> String {
    fl!(
        "automations-action-failed",
        host = label,
        error = error.localize()
    )
}
