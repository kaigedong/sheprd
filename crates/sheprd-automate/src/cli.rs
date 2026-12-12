//! The command line: parsing from OS strings, so script paths need not be
//! UTF-8, into commands that `run` carries out against any writer.

use crate::report::By;
use sheprd_automation::report::{InputKind, ItemRef, RunInput};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

mod help;
pub(crate) mod personal;
mod run;
mod sample;
mod watch;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

pub use help::HELP;
pub use run::run;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Approve {
        file: PathBuf,
        hash: Option<String>,
        json: bool,
    },
    Check {
        file: PathBuf,
        json: bool,
    },
    Disable {
        file: PathBuf,
        json: bool,
    },
    Enable {
        file: PathBuf,
        json: bool,
    },
    Help,
    InstallSample {
        id: String,
        /// The repository to copy it into; `None` installs it as a personal
        /// script, which runs on every registered repository.
        repo: Option<PathBuf>,
        json: bool,
    },
    InstallService {
        json: bool,
    },
    /// Sets the host's daily token cap in its `config.toml`.
    SetTokensPerDay {
        tokens: u64,
        json: bool,
    },
    Log {
        target: LogTarget,
        json: bool,
        follow: bool,
    },
    Pause {
        target: Target,
        json: bool,
    },
    Personal {
        action: PersonalAction,
        json: bool,
    },
    Repo {
        action: RepoAction,
        json: bool,
    },
    Resume {
        target: Target,
        json: bool,
    },
    RunNow {
        file: PathBuf,
        trigger: Option<String>,
        /// Limits a `for_each` trigger to a chat's PR (`--pane`) or to
        /// spaces (`--space`, repeated).
        input: Option<RunInput>,
        json: bool,
    },
    RunShow {
        id: i64,
        json: bool,
    },
    Runs {
        script: Option<PathBuf>,
        json: bool,
    },
    Samples {
        json: bool,
    },
    Serve,
    Shutdown {
        json: bool,
    },
    Start {
        json: bool,
    },
    Status {
        json: bool,
    },
    Steps {
        json: bool,
    },
    Stop {
        run: i64,
        json: bool,
    },
    UninstallService {
        json: bool,
    },
    Usage {
        script: Option<PathBuf>,
        since: Since,
        by: By,
        json: bool,
    },
    Version,
    Watch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    All,
    Script(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogTarget {
    Daemon { lines: usize },
    Run { id: i64, step: Option<u32> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PersonalAction {
    Put {
        name: String,
        sha256: Option<String>,
    },
    Remove {
        name: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RepoAction {
    Add(PathBuf),
    List,
    /// One or more paths, such as a repository and the worktrees it was
    /// also registered through.
    Remove(Vec<PathBuf>),
}

/// How far back `usage` looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Since {
    Day,
    Week,
    Month,
    All,
}

impl Since {
    pub fn start(self, now: i64) -> i64 {
        match self {
            Self::Day => now - 86_400,
            Self::Week => now - 7 * 86_400,
            Self::Month => now - 30 * 86_400,
            Self::All => 0,
        }
    }
}

/// The most daemon log lines one answer carries.
pub const MAX_LOG_LINES: usize = 5_000;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("`{flag}` does not take `{value}`")]
    BadValue { flag: &'static str, value: String },
    #[error("`{0}` is missing")]
    Missing(&'static str),
    #[error("no command given; try `sheprd-automate --help`")]
    NoCommand,
    #[error("unexpected argument `{0}`")]
    Unexpected(String),
    #[error("unknown command `{0}`; try `sheprd-automate --help`")]
    UnknownCommand(String),
}

/// One command's arguments: its positionals and the flags it may take.
#[derive(Default)]
struct Arguments {
    positional: Vec<OsString>,
    json: bool,
    all: bool,
    follow: bool,
    daemon: bool,
    hash: Option<String>,
    trigger: Option<String>,
    panes: Vec<String>,
    spaces: Vec<String>,
    prs: Vec<String>,
    issues: Vec<String>,
    files: Vec<OsString>,
    step: Option<String>,
    lines: Option<String>,
    since: Option<String>,
    by: Option<String>,
    repos: Vec<OsString>,
}

impl Arguments {
    fn read(args: impl Iterator<Item = OsString>, allowed: &[&'static str]) -> Result<Self, Error> {
        let mut parsed = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let Some(flag) = arg.to_str().filter(|text| text.starts_with("--")) else {
                parsed.positional.push(arg);
                continue;
            };
            let Some(flag) = allowed.iter().copied().find(|known| *known == flag) else {
                return Err(Error::Unexpected(flag.to_owned()));
            };
            if flag == "--repo" {
                let value = args.next().ok_or(Error::Missing(flag))?;
                parsed.repos.push(value);
                continue;
            }
            if flag == "--file" {
                let value = args.next().ok_or(Error::Missing(flag))?;
                parsed.files.push(value);
                continue;
            }
            let mut value = || -> Result<String, Error> {
                args.next()
                    .and_then(|value| value.into_string().ok())
                    .ok_or(Error::Missing(flag))
            };
            match flag {
                "--json" => parsed.json = true,
                "--all" => parsed.all = true,
                "--follow" => parsed.follow = true,
                "--daemon" => parsed.daemon = true,
                "--hash" | "--sha256" => parsed.hash = Some(value()?),
                "--trigger" => parsed.trigger = Some(value()?),
                "--pane" => parsed.panes.push(value()?),
                "--space" => parsed.spaces.push(value()?),
                "--pr" => parsed.prs.push(value()?),
                "--issue" => parsed.issues.push(value()?),
                "--step" => parsed.step = Some(value()?),
                "--lines" => parsed.lines = Some(value()?),
                "--since" => parsed.since = Some(value()?),
                _ => parsed.by = Some(value()?),
            }
        }
        Ok(parsed)
    }

    fn extra(&self, at: usize) -> Result<(), Error> {
        match self.positional.get(at) {
            Some(extra) => Err(Error::Unexpected(extra.to_string_lossy().into_owned())),
            None => Ok(()),
        }
    }

    fn none(&self) -> Result<(), Error> {
        self.extra(0)
    }

    fn one(&mut self, name: &'static str) -> Result<OsString, Error> {
        self.extra(1)?;
        self.positional.pop().ok_or(Error::Missing(name))
    }

    fn optional(&mut self) -> Result<Option<OsString>, Error> {
        self.extra(1)?;
        Ok(self.positional.pop())
    }

    /// The positional after a subcommand word such as `runs show`.
    fn second(&mut self, name: &'static str) -> Result<OsString, Error> {
        self.extra(2)?;
        self.positional
            .pop()
            .filter(|_| self.positional.len() == 1)
            .ok_or(Error::Missing(name))
    }
}

fn number<T: std::str::FromStr>(flag: &'static str, value: &str) -> Result<T, Error> {
    value.parse().map_err(|_| Error::BadValue {
        flag,
        value: value.to_owned(),
    })
}

fn os_number<T: std::str::FromStr>(flag: &'static str, value: &OsString) -> Result<T, Error> {
    number(flag, &value.to_string_lossy())
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, Error> {
    let mut args = args.into_iter();
    let command = args.next().ok_or(Error::NoCommand)?;
    let name = command.to_string_lossy().into_owned();
    let flags: &[&'static str] = match name.as_str() {
        "approve" => &["--json", "--hash"],
        "install-sample" => &["--json", "--repo"],
        "pause" | "resume" => &["--json", "--all"],
        "personal" => &["--json", "--sha256"],
        "run-now" => &[
            "--json",
            "--trigger",
            "--pane",
            "--space",
            "--pr",
            "--issue",
            "--repo",
            "--file",
        ],
        "log" => &["--json", "--follow", "--daemon", "--step", "--lines"],
        "usage" => &["--json", "--since", "--by"],
        "serve" | "watch" | "help" | "-h" | "--help" | "-V" | "--version" => &[],
        _ => &["--json"],
    };
    let mut parsed = Arguments::read(args, flags)?;
    let json = parsed.json;
    Ok(match name.as_str() {
        "-h" | "--help" | "help" => parsed.none().map(|()| Command::Help)?,
        "-V" | "--version" => parsed.none().map(|()| Command::Version)?,
        "approve" => Command::Approve {
            file: parsed.one("file")?.into(),
            hash: parsed.hash,
            json,
        },
        "check" => Command::Check {
            file: parsed.one("file")?.into(),
            json,
        },
        "disable" => Command::Disable {
            file: parsed.one("script")?.into(),
            json,
        },
        "enable" => Command::Enable {
            file: parsed.one("script")?.into(),
            json,
        },
        "caps" => {
            match parsed.positional.first().and_then(|word| word.to_str()) {
                Some("tokens-per-day") => {}
                Some(other) => return Err(Error::Unexpected(other.to_owned())),
                None => return Err(Error::Missing("tokens-per-day")),
            }
            let tokens = parsed.second("tokens")?;
            Command::SetTokensPerDay {
                tokens: os_number("tokens-per-day", &tokens)?,
                json,
            }
        }
        "install-sample" => {
            if parsed.repos.len() > 1 {
                return Err(Error::Unexpected("--repo".to_owned()));
            }
            Command::InstallSample {
                id: parsed.one("sample")?.to_string_lossy().into_owned(),
                repo: parsed.repos.pop().map(Into::into),
                json,
            }
        }
        "install-service" => parsed.none().map(|()| Command::InstallService { json })?,
        "uninstall-service" => parsed.none().map(|()| Command::UninstallService { json })?,
        "log" => {
            let target = if parsed.daemon {
                parsed.none()?;
                let lines = match &parsed.lines {
                    Some(lines) => number("--lines", lines)?,
                    None => 200,
                };
                LogTarget::Daemon {
                    lines: lines.min(MAX_LOG_LINES),
                }
            } else {
                let run = parsed.one("run")?;
                LogTarget::Run {
                    id: os_number("run", &run)?,
                    step: parsed
                        .step
                        .as_deref()
                        .map(|step| number("--step", step))
                        .transpose()?,
                }
            };
            if parsed.follow && json {
                return Err(Error::Unexpected("--follow with --json".to_owned()));
            }
            Command::Log {
                target,
                json,
                follow: parsed.follow,
            }
        }
        "pause" | "resume" => {
            let target = if parsed.all {
                parsed.none()?;
                Target::All
            } else {
                Target::Script(parsed.one("script or --all")?.into())
            };
            if name == "pause" {
                Command::Pause { target, json }
            } else {
                Command::Resume { target, json }
            }
        }
        "personal" => {
            let action = parsed
                .positional
                .first()
                .map(|action| action.to_string_lossy().into_owned());
            let action = match action.as_deref() {
                Some("put") => PersonalAction::Put {
                    name: parsed.second("name")?.to_string_lossy().into_owned(),
                    sha256: parsed.hash,
                },
                Some("remove") => {
                    if parsed.hash.is_some() {
                        return Err(Error::Unexpected("--sha256".to_owned()));
                    }
                    PersonalAction::Remove {
                        name: parsed.second("name")?.to_string_lossy().into_owned(),
                    }
                }
                Some(other) => return Err(Error::Unexpected(other.to_owned())),
                None => return Err(Error::Missing("put or remove")),
            };
            Command::Personal { action, json }
        }
        "repo" => {
            let action = parsed
                .positional
                .first()
                .map(|action| action.to_string_lossy().into_owned());
            let action = match action.as_deref() {
                Some("add") => RepoAction::Add(parsed.second("path")?.into()),
                Some("remove") => {
                    let paths: Vec<PathBuf> =
                        parsed.positional.drain(1..).map(PathBuf::from).collect();
                    if paths.is_empty() {
                        return Err(Error::Missing("path"));
                    }
                    RepoAction::Remove(paths)
                }
                Some("list") | None => {
                    parsed.extra(1)?;
                    RepoAction::List
                }
                Some(other) => return Err(Error::Unexpected(other.to_owned())),
            };
            Command::Repo { action, json }
        }
        "run-now" => Command::RunNow {
            file: parsed.one("script")?.into(),
            trigger: parsed.trigger,
            input: parse_run_input(
                parsed.panes,
                parsed.spaces,
                parsed.prs,
                parsed.issues,
                parsed.repos,
                parsed.files,
            )?,
            json,
        },
        "runs" => match parsed
            .positional
            .first()
            .map(|first| first.to_string_lossy().into_owned())
        {
            Some(show) if show == "show" => Command::RunShow {
                id: os_number("run", &parsed.second("run")?)?,
                json,
            },
            _ => Command::Runs {
                script: parsed.optional()?.map(PathBuf::from),
                json,
            },
        },
        "samples" => parsed.none().map(|()| Command::Samples { json })?,
        "serve" => parsed.none().map(|()| Command::Serve)?,
        "shutdown" => parsed.none().map(|()| Command::Shutdown { json })?,
        "start" => parsed.none().map(|()| Command::Start { json })?,
        "status" | "list" => parsed.none().map(|()| Command::Status { json })?,
        "steps" => parsed.none().map(|()| Command::Steps { json })?,
        "stop" => Command::Stop {
            run: os_number("run", &parsed.one("run")?)?,
            json,
        },
        "usage" => {
            let since = match parsed.since.as_deref() {
                None | Some("24h" | "1d") => Since::Day,
                Some("7d") => Since::Week,
                Some("30d") => Since::Month,
                Some("all") => Since::All,
                Some(other) => {
                    return Err(Error::BadValue {
                        flag: "--since",
                        value: other.to_owned(),
                    });
                }
            };
            let by = match parsed.by.as_deref() {
                None | Some("script") => By::Script,
                Some("run") => By::Run,
                Some("step") => By::Step,
                Some(other) => {
                    return Err(Error::BadValue {
                        flag: "--by",
                        value: other.to_owned(),
                    });
                }
            };
            Command::Usage {
                script: parsed.optional()?.map(PathBuf::from),
                since,
                by,
                json,
            }
        }
        "watch" => parsed.none().map(|()| Command::Watch)?,
        _ => return Err(Error::UnknownCommand(name)),
    })
}

fn parse_run_input(
    panes: Vec<String>,
    spaces: Vec<String>,
    prs: Vec<String>,
    issues: Vec<String>,
    repos: Vec<OsString>,
    files: Vec<OsString>,
) -> Result<Option<RunInput>, Error> {
    let mut chosen: Option<(&'static str, RunInput)> = None;
    let mut take = |flag: &'static str, input: RunInput| -> Result<(), Error> {
        if chosen.is_some() {
            return Err(Error::Unexpected(flag.to_owned()));
        }
        chosen = Some((flag, input));
        Ok(())
    };
    if !panes.is_empty() {
        take("--pane", RunInput::panes(panes))?;
    }
    if !spaces.is_empty() {
        let items = spaces
            .into_iter()
            .map(|value| {
                let is_path = value.starts_with('/')
                    || value.starts_with("./")
                    || value.starts_with("../")
                    || value.starts_with('~')
                    || Path::new(&value).is_dir();
                if is_path {
                    ItemRef::Space {
                        id: None,
                        path: Some(resolve_input_path(Path::new(&value))),
                        name: None,
                    }
                } else {
                    ItemRef::Space {
                        id: Some(value),
                        path: None,
                        name: None,
                    }
                }
            })
            .collect();
        take("--space", RunInput::new(InputKind::Space, items))?;
    }
    if !prs.is_empty() {
        let mut items = Vec::with_capacity(prs.len());
        for value in prs {
            let (repo, number) = parse_numbered_ref("--pr", &value)?;
            items.push(ItemRef::Pr {
                repo,
                number: Some(number),
                pane: None,
            });
        }
        take("--pr", RunInput::new(InputKind::Pr, items))?;
    }
    if !issues.is_empty() {
        let mut items = Vec::with_capacity(issues.len());
        for value in issues {
            let (repo, number) = parse_numbered_ref("--issue", &value)?;
            items.push(ItemRef::Issue { repo, number });
        }
        take("--issue", RunInput::new(InputKind::Issue, items))?;
    }
    if !repos.is_empty() {
        let items = repos
            .into_iter()
            .map(|path| ItemRef::Repo {
                path: resolve_input_path(Path::new(&path)),
            })
            .collect();
        take("--repo", RunInput::new(InputKind::Repo, items))?;
    }
    if !files.is_empty() {
        let items = files
            .into_iter()
            .map(|path| ItemRef::File {
                path: resolve_input_path(Path::new(&path)),
            })
            .collect();
        take("--file", RunInput::new(InputKind::File, items))?;
    }
    Ok(chosen.map(|(_, input)| input))
}

/// Resolves relative CLI path arguments against the caller's working directory
/// before crossing the daemon boundary, so the daemon never interprets them
/// relative to its own working directory.
fn resolve_input_path(path: &Path) -> String {
    if path.is_absolute() {
        return path.to_string_lossy().into_owned();
    }
    std::fs::canonicalize(path)
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// Parses `1862`, `#1862`, or `owner/repo#1862` (or `/path/to/repo#1862`).
fn parse_numbered_ref(flag: &'static str, value: &str) -> Result<(Option<String>, u64), Error> {
    let (repo, num_str) = match value.rsplit_once('#') {
        Some(("", num)) => (None, num),
        Some((repo, num)) => (Some(repo.to_owned()), num),
        None => (None, value),
    };
    let number = num_str.parse::<u64>().map_err(|_| Error::BadValue {
        flag,
        value: value.to_owned(),
    })?;
    if number == 0 {
        return Err(Error::BadValue {
            flag,
            value: value.to_owned(),
        });
    }
    Ok((repo, number))
}
