//! The step catalog: the only things a script can make happen. Each step is
//! declared once below; the table gives the Luau global, the summary
//! `herdr-automate steps` prints, and the typed arguments.

use crate::args::{Site, Text};
use mlua::{Lua, MultiValue, Table, Value};
use serde::Serialize;
use std::{fmt, time::Duration};

mod chat_task;
use crate::ChatTask;
mod pr;
pub(crate) mod rail;
mod types;

pub use types::{AgentMode, Dedupe, IssueSort, MergeMethod, PrCheck, PrCondition, UsageWindow};

/// The `.herdr/worktree.toml` scripts `run` may start; `archive` removes
/// the worktree, so it stays behind the app's own dialog.
const WORKTREE_SCRIPTS: &[&str] = &["setup", "run"];

/// The longest a single step may be given to finish.
pub const MAX_STEP_TIMEOUT: Duration = Duration::from_secs(24 * 3_600);
/// The most agents one fan-out step may prompt or start in a run.
pub const MAX_FANOUT_LIMIT: u64 = 16;
/// The most prompts one multi-turn agent step may chain.
pub const MAX_PROMPTS: usize = 8;
/// The most labels one issue filter may list.
pub const MAX_LABELS: usize = 16;

macro_rules! kinds {
    ($($variant:ident => $name:literal, $usage:literal, $summary:literal;)*) => {
        /// Which step a script called.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum Kind {
            $($variant,)*
        }

        impl Kind {
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            /// The Luau global that calls this step.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }

            /// How a script calls it.
            pub fn usage(self) -> &'static str {
                match self {
                    $(Self::$variant => $usage,)*
                }
            }

            pub fn summary(self) -> &'static str {
                match self {
                    $(Self::$variant => $summary,)*
                }
            }
        }
    };
}

kinds! {
    // keep-sorted start
    Agent => "agent", "agent { harness = \"claude\", mode = \"chat\", prompt = \"...\", worktree = \"name\", base = \"main\" }", "Start an agent or native chat in a new worktree and send its prompt(s)";
    ChatTask => "chat_task", "chat_task { cwd, branch, workspace, harness, prompt, chat?, watch? }", "Run in one open checkout, optionally bound to one native chat and one GitHub PR";
    IssueAgents => "issue_agents", "issue_agents { harness = \"claude\", mode = \"chat\", sort = \"importance\", limit = 3, prompts = { \"...\" } }", "Pull open issues, sort them, and start agent chats in new worktrees";
    Notify => "notify", "notify(\"text\")", "Post a notification on the host, and in Sheprd when it is open";
    PrAgents => "pr_agents", "pr_agents { when = \"ci_failed\", prompt = \"...\", limit = 4 }", "Check open PRs that have an opened agent and prompt matching agents";
    PrCheck => "pr_check", "pr_check(\"ci_passed\", { wait = \"30m\", check = false })", "Check the current PR of a for_each = \"pr\" trigger: no_conflicts, ci_passed, greptile_5 or approved; waits while it is pending";
    PrLand => "pr_land", "pr_land { method = \"merge\", bypass_queue = false, rounds = 6, check = false }", "Merge the current PR of a manual for_each = \"pr\" trigger once CI passed, Greptile gives 5/5 and it has no conflicts; prompts its agent only with what there is to fix";
    PromptAgent => "prompt_agent", "prompt_agent { target = \"pane\", prompt = \"...\" }", "Send a prompt to an already-opened agent or native chat";
    Pull => "pull", "pull(\"main\")", "Fast-forward a branch in the repository's main checkout; fails if it is dirty or has diverged";
    RailPanel => "rail_panel", "rail_panel { id = \"security\", title = \"Security\", cwd = fire.space.path, below_header = { ... }, body = { ... } }", "Add or update a structured panel (such as progress or findings) in the worktree's chat right sidebar";
    RailRemove => "rail_remove", "rail_remove(\"security\", { cwd = fire.space.path })", "Remove a panel from the worktree's chat right sidebar";
    Run => "run", "run(\"setup\") or run(\"run\")", "Run the setup or run script from .herdr/worktree.toml and keep its output";
    Sh => "sh", "sh(\"command\")", "Run a shell command and keep its output; the plan marks it as an arbitrary command";
    UsageCheck => "usage_check", "usage_check(\"claude\", { window = \"weekly\", spare = 20, check = false })", "Check an AI provider's plan usage on this host: passes when, at the rate used so far, at least `spare` percent of each window is left at its reset";
    Worktree => "worktree", "worktree { name = \"name\", base = \"main\" }", "Create a worktree";
    // keep-sorted end
}

/// One step a script asked for, with its arguments.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "step")]
pub enum Step {
    Agent {
        harness: String,
        #[serde(default, skip_serializing_if = "AgentMode::is_terminal")]
        mode: AgentMode,
        prompt: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        follow_ups: Vec<String>,
        worktree: Option<String>,
        base: Option<String>,
        /// A space (Herdr workspace) to open a new tab in, instead of a new
        /// worktree; usually `fire.space.id`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        space: Option<String>,
        /// An existing directory to start the agent in, instead of a new
        /// worktree; usually `fire.space.path` (required on Herdr 2 spaces).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        /// Whether the step waits for the agent to finish.
        wait: bool,
        /// Prompt the agent this script started in the same space or
        /// directory, when it is still open, instead of starting another.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        reuse: bool,
        /// Start the chat so it can read but not change anything: no shell,
        /// no edits, no network (Claude and Codex chats only).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        read_only: bool,
    },
    ChatTask {
        task: Box<ChatTask>,
    },
    IssueAgents {
        harness: String,
        mode: AgentMode,
        prompt: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        follow_ups: Vec<String>,
        base: Option<String>,
        sort: IssueSort,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        labels: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exclude_labels: Vec<String>,
        limit: u32,
        once_per: Dedupe,
        wait: bool,
    },
    Notify {
        text: String,
    },
    PrAgents {
        when: PrCondition,
        prompt: String,
        limit: u32,
        idle_only: bool,
        once_per: Dedupe,
        wait: bool,
    },
    PrCheck {
        requires: PrCheck,
        /// How long to wait while GitHub has not decided yet (checks
        /// running, no Greptile review); `None` decides at once.
        wait_seconds: Option<u64>,
    },
    /// Watches the pull request a person started the run for until it can
    /// merge, and merges it.
    PrLand {
        method: MergeMethod,
        /// Merge past the base branch's rules and merge queue, as an admin.
        bypass_queue: bool,
        /// The most times it prompts the agent before it gives up.
        rounds: u32,
        /// Whether CI must have run and passed.
        ci: bool,
        /// Whether Greptile must give the commit 5/5.
        greptile: bool,
    },
    PromptAgent {
        target: String,
        prompt: String,
        idle_only: bool,
        wait: bool,
    },
    Pull {
        branch: String,
    },
    RailPanel {
        /// Optional worktree directory; defaults to the current pass's worktree
        /// or repository checkout.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        panel: Box<sheprd_chat_protocol::RailPanel>,
    },
    RailRemove {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
    },
    Run {
        name: String,
    },
    Sh {
        command: String,
    },
    UsageCheck {
        /// The usage provider's id, such as `claude` or `codex`.
        provider: String,
        window: UsageWindow,
        /// The percent of the window that must be left over at its reset
        /// at the rate used so far.
        spare: u32,
        /// The most percent of the window that may already be used.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_used: Option<u32>,
    },
    Worktree {
        name: String,
        base: Option<String>,
    },
}

impl Step {
    pub fn kind(&self) -> Kind {
        match self {
            Self::Agent { .. } => Kind::Agent,
            Self::ChatTask { .. } => Kind::ChatTask,
            Self::IssueAgents { .. } => Kind::IssueAgents,
            Self::Notify { .. } => Kind::Notify,
            Self::PrAgents { .. } => Kind::PrAgents,
            Self::PrCheck { .. } => Kind::PrCheck,
            Self::PrLand { .. } => Kind::PrLand,
            Self::PromptAgent { .. } => Kind::PromptAgent,
            Self::Pull { .. } => Kind::Pull,
            Self::RailPanel { .. } => Kind::RailPanel,
            Self::RailRemove { .. } => Kind::RailRemove,
            Self::Run { .. } => Kind::Run,
            Self::Sh { .. } => Kind::Sh,
            Self::UsageCheck { .. } => Kind::UsageCheck,
            Self::Worktree { .. } => Kind::Worktree,
        }
    }
}

/// A step and how the script wants it run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Call {
    #[serde(flatten)]
    pub step: Step,
    /// When true, a failure stops the run; when false the script gets the
    /// result and decides.
    pub check: bool,
    #[serde(rename = "timeout_seconds", serialize_with = "seconds")]
    pub timeout: Option<Duration>,
}

fn seconds<S: serde::Serializer>(
    timeout: &Option<Duration>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match timeout {
        Some(timeout) => serializer.serialize_some(&timeout.as_secs()),
        None => serializer.serialize_none(),
    }
}

impl Call {
    /// Reads a call to `kind` from the script's arguments.
    pub(crate) fn read(kind: Kind, args: MultiValue) -> mlua::Result<Self> {
        let site = Site {
            function: kind.name(),
        };
        let mut args = args.into_iter();
        let first = args.next().unwrap_or(Value::Nil);
        let second = args.next().unwrap_or(Value::Nil);
        match kind {
            Kind::Agent
            | Kind::ChatTask
            | Kind::IssueAgents
            | Kind::PrAgents
            | Kind::PrLand
            | Kind::PromptAgent
            | Kind::RailPanel
            | Kind::Worktree => {
                let Value::Table(table) = first else {
                    let expected = match kind {
                        Kind::ChatTask => "a table, as in chat_task { ... }",
                        Kind::IssueAgents => "a table, as in issue_agents { ... }",
                        Kind::PrAgents => "a table, as in pr_agents { ... }",
                        Kind::PrLand => "a table, as in pr_land { ... }",
                        Kind::PromptAgent => "a table, as in prompt_agent { ... }",
                        Kind::RailPanel => {
                            "a table, as in rail_panel { id = \"...\", title = \"...\", body = { ... } }"
                        }
                        Kind::Worktree => "a table, as in worktree { ... }",
                        _ => "a table, as in agent { ... }",
                    };
                    return Err(site.refuse(crate::Problem::Type {
                        field: "argument",
                        expected,
                    }));
                };
                let (check, timeout) = options(site, &table)?;
                let step = match kind {
                    Kind::ChatTask => chat_task::read(site, &table)?,
                    Kind::Agent => read_agent(site, &table)?,
                    Kind::IssueAgents => read_issue_agents(site, &table)?,
                    Kind::PrAgents => pr::read_agents(site, &table)?,
                    Kind::PrLand => pr::read_land(site, &table)?,
                    Kind::PromptAgent => read_prompt_agent(site, &table)?,
                    Kind::RailPanel => rail::read_rail_panel(site, &table)?,
                    _ => {
                        site.only(&table, &["name", "base", "check", "timeout"])?;
                        Step::Worktree {
                            name: site.required_text(&table, Text::reference("name"))?,
                            base: site.optional_text(&table, Text::reference("base"))?,
                        }
                    }
                };
                Ok(Self {
                    step,
                    check,
                    timeout,
                })
            }
            Kind::RailRemove => rail::read_rail_remove(site, first, second),
            Kind::UsageCheck => read_usage_check(site, first, second),
            Kind::Notify | Kind::PrCheck | Kind::Pull | Kind::Run | Kind::Sh => {
                if kind == Kind::PrCheck {
                    return pr::read_check(site, first, second);
                }
                let step = match kind {
                    Kind::Notify => Step::Notify {
                        text: site.text(first, Text::body("text", 1_024))?,
                    },
                    Kind::Pull => Step::Pull {
                        branch: site.text(first, Text::reference("branch"))?,
                    },
                    Kind::Run => {
                        let name = site.text(first, Text::name("name"))?;
                        if !WORKTREE_SCRIPTS.contains(&name.as_str()) {
                            return Err(site.refuse(crate::Problem::Range {
                                field: "name",
                                range: "`setup` or `run`, a script from .herdr/worktree.toml",
                            }));
                        }
                        Step::Run { name }
                    }
                    _ => {
                        let command = site.text(first, Text::body("command", 4_096))?;
                        if !crate::tokens::shell_tokens_placeable(&command) {
                            return Err(site.refuse(crate::Problem::Shape {
                                field: "command",
                                rule: "free of comments, heredocs, `$'…'`, `$\"…\"` and `${…}`, with \
                                       every quote closed, when it uses an earlier step's output, \
                                       so the output can be quoted safely",
                            }));
                        }
                        Step::Sh { command }
                    }
                };
                let (check, timeout) = match second {
                    Value::Nil => (true, None),
                    Value::Table(table) => {
                        site.only(&table, &["check", "timeout"])?;
                        options(site, &table)?
                    }
                    _ => {
                        return Err(site.refuse(crate::Problem::Type {
                            field: "options",
                            expected: "a table such as { check = false }",
                        }));
                    }
                };
                Ok(Self {
                    step,
                    check,
                    timeout,
                })
            }
        }
    }
}

fn read_usage_check(site: Site, first: Value, second: Value) -> mlua::Result<Call> {
    let provider = site.text(first, Text::identifier("provider"))?;
    let (check, timeout, window, spare, max_used) = match second {
        Value::Nil => (true, None, UsageWindow::All, 0, None),
        Value::Table(table) => {
            site.only(&table, &["window", "spare", "max_used", "check", "timeout"])?;
            let (check, timeout) = options(site, &table)?;
            let window = match site.optional_text(&table, Text::identifier("window"))? {
                None => UsageWindow::All,
                Some(text) => UsageWindow::parse(&text).ok_or_else(|| {
                    site.refuse(crate::Problem::Range {
                        field: "window",
                        range: "`all`, `session`, `daily`, `weekly`, or `monthly`",
                    })
                })?,
            };
            let spare = site
                .optional_whole(&table, "spare", 0, 99, "0 to 99 percent")?
                .unwrap_or(0) as u32;
            let max_used = site
                .optional_whole(&table, "max_used", 0, 100, "0 to 100 percent")?
                .map(|used| used as u32);
            (check, timeout, window, spare, max_used)
        }
        _ => {
            return Err(site.refuse(crate::Problem::Type {
                field: "options",
                expected: "a table such as { window = \"weekly\", spare = 20, check = false }",
            }));
        }
    };
    Ok(Call {
        step: Step::UsageCheck {
            provider,
            window,
            spare,
            max_used,
        },
        check,
        timeout,
    })
}

fn read_prompts(site: Site, table: &Table) -> mlua::Result<(String, Vec<String>)> {
    let prompt = site.optional_text(table, Text::body("prompt", 64 * 1024))?;
    let prompts = site.optional_text_list(
        table,
        Text::body("prompts", 64 * 1024),
        MAX_PROMPTS,
        "1 to 8 prompts",
    )?;
    let follow_ups = site.optional_text_list(
        table,
        Text::body("follow_ups", 64 * 1024),
        MAX_PROMPTS - 1,
        "1 to 7 follow-up prompts",
    )?;
    match (prompt, prompts, follow_ups) {
        (Some(_), Some(_), _) => Err(site.refuse(crate::Problem::Shape {
            field: "prompts",
            rule: "pass either `prompt` or `prompts`, not both",
        })),
        (None, Some(_), Some(_)) => Err(site.refuse(crate::Problem::Shape {
            field: "follow_ups",
            rule: "use `prompts` alone rather than combining `prompts` and `follow_ups`",
        })),
        (Some(prompt), None, follow_ups) => Ok((prompt, follow_ups.unwrap_or_default())),
        (None, Some(mut list), None) => {
            let first = list.remove(0);
            Ok((first, list))
        }
        (None, None, _) => Err(site.refuse(crate::Problem::Missing("prompt"))),
    }
}

fn read_mode(site: Site, table: &Table, default: AgentMode) -> mlua::Result<AgentMode> {
    match site.optional_text(table, Text::identifier("mode"))? {
        None => Ok(default),
        Some(text) => AgentMode::parse(&text).ok_or_else(|| {
            site.refuse(crate::Problem::Range {
                field: "mode",
                range: "`terminal` or `chat`",
            })
        }),
    }
}

fn read_agent(site: Site, table: &Table) -> mlua::Result<Step> {
    site.only(
        table,
        &[
            "harness",
            "mode",
            "prompt",
            "prompts",
            "follow_ups",
            "worktree",
            "base",
            "space",
            "cwd",
            "wait",
            "reuse",
            "read_only",
            "check",
            "timeout",
        ],
    )?;
    let (prompt, follow_ups) = read_prompts(site, table)?;
    let reuse = site.optional_bool(table, "reuse")?.unwrap_or(false);
    let read_only = site.optional_bool(table, "read_only")?.unwrap_or(false);
    let mode = read_mode(site, table, AgentMode::Terminal)?;
    if read_only && mode != AgentMode::Chat {
        return Err(site.refuse(crate::Problem::Shape {
            field: "read_only",
            rule: "given with `mode = \"chat\"`: only a chat can be started read-only",
        }));
    }
    let space = site.optional_text(table, Text::name("space"))?;
    let cwd = site.optional_text(table, Text::body("cwd", 4_096))?;
    let worktree = site.optional_text(table, Text::reference("worktree"))?;
    let base = site.optional_text(table, Text::reference("base"))?;
    if space.is_some() && (worktree.is_some() || base.is_some()) {
        return Err(site.refuse(crate::Problem::Shape {
            field: "space",
            rule: "given without `worktree` and `base`: the agent opens in a new tab of the space",
        }));
    }
    if cwd.is_some() && (worktree.is_some() || base.is_some()) {
        return Err(site.refuse(crate::Problem::Shape {
            field: "cwd",
            rule: "given without `worktree` and `base`: the agent opens in that existing directory",
        }));
    }
    if read_only && space.is_none() && cwd.is_none() {
        return Err(site.refuse(crate::Problem::Shape {
            field: "read_only",
            rule: "given with `space` or `cwd`: a read-only agent reads a checkout that exists",
        }));
    }
    if reuse && space.is_none() && cwd.is_none() {
        return Err(site.refuse(crate::Problem::Shape {
            field: "reuse",
            rule: "given with `space` or `cwd`: it reuses the agent started there",
        }));
    }
    Ok(Step::Agent {
        harness: site.required_text(table, Text::identifier("harness"))?,
        mode,
        prompt,
        follow_ups,
        worktree,
        base,
        space,
        cwd,
        wait: site.optional_bool(table, "wait")?.unwrap_or(false),
        reuse,
        read_only,
    })
}

fn read_prompt_agent(site: Site, table: &Table) -> mlua::Result<Step> {
    site.only(
        table,
        &["target", "prompt", "idle_only", "wait", "check", "timeout"],
    )?;
    Ok(Step::PromptAgent {
        target: site.required_text(table, Text::name("target"))?,
        prompt: site.required_text(table, Text::body("prompt", 64 * 1024))?,
        idle_only: site.optional_bool(table, "idle_only")?.unwrap_or(true),
        wait: site.optional_bool(table, "wait")?.unwrap_or(false),
    })
}

fn read_issue_agents(site: Site, table: &Table) -> mlua::Result<Step> {
    site.only(
        table,
        &[
            "harness",
            "mode",
            "prompt",
            "prompts",
            "follow_ups",
            "base",
            "sort",
            "labels",
            "exclude_labels",
            "limit",
            "once_per",
            "wait",
            "check",
            "timeout",
        ],
    )?;
    let (prompt, follow_ups) = read_prompts(site, table)?;
    let sort = match site.optional_text(table, Text::name("sort"))? {
        None => IssueSort::Importance,
        Some(text) => IssueSort::parse(&text).ok_or_else(|| {
            site.refuse(crate::Problem::Range {
                field: "sort",
                range: "`importance`, `newest`, `oldest`, or `most_commented`",
            })
        })?,
    };
    let limit = site
        .optional_whole(table, "limit", 1, MAX_FANOUT_LIMIT, "1 to 16")?
        .unwrap_or(1) as u32;
    let once_per = match site.optional_text(table, Text::name("once_per"))? {
        None => Dedupe::Issue,
        Some(text) => Dedupe::parse_issue(&text).ok_or_else(|| {
            site.refuse(crate::Problem::Range {
                field: "once_per",
                range: "`issue` or `none`",
            })
        })?,
    };
    let labels = site
        .optional_text_list(table, Text::name("labels"), MAX_LABELS, "1 to 16 labels")?
        .unwrap_or_default();
    let exclude_labels = site
        .optional_text_list(
            table,
            Text::name("exclude_labels"),
            MAX_LABELS,
            "1 to 16 labels",
        )?
        .unwrap_or_default();
    Ok(Step::IssueAgents {
        harness: site.required_text(table, Text::identifier("harness"))?,
        mode: read_mode(site, table, AgentMode::Chat)?,
        prompt,
        follow_ups,
        base: site.optional_text(table, Text::reference("base"))?,
        sort,
        labels,
        exclude_labels,
        limit,
        once_per,
        wait: site.optional_bool(table, "wait")?.unwrap_or(false),
    })
}

fn options(site: Site, table: &Table) -> mlua::Result<(bool, Option<Duration>)> {
    let check = site.optional_bool(table, "check")?.unwrap_or(true);
    let timeout = site.optional_duration(
        table,
        "timeout",
        Duration::from_secs(1),
        MAX_STEP_TIMEOUT,
        "between 1s and 1d",
    )?;
    Ok((check, timeout))
}

impl fmt::Display for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.step {
            Step::ChatTask { task } => write!(f, "{task}")?,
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
            } => {
                if *read_only {
                    write!(f, "agent read-only chat {harness}")?;
                } else if *mode == AgentMode::Chat {
                    write!(f, "agent chat {harness}")?;
                } else {
                    write!(f, "agent {harness}")?;
                }
                match (space, cwd, worktree) {
                    (Some(space), _, _) => write!(f, " in a new tab of space {space}")?,
                    (None, Some(cwd), _) => write!(f, " in {cwd}")?,
                    (None, None, Some(worktree)) => write!(f, " in worktree {worktree}")?,
                    (None, None, None) => f.write_str(" in a new worktree")?,
                }
                if let Some(base) = base {
                    write!(f, " off {base}")?;
                }
                if *reuse {
                    f.write_str(", or the one it started there if still open")?;
                }
                write!(f, ", prompt {} chars", prompt.chars().count())?;
                if !follow_ups.is_empty() {
                    write!(f, " (+{} follow-up)", follow_ups.len())?;
                }
                if *wait {
                    f.write_str(", waits for it to finish")?;
                }
            }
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
            } => {
                write!(
                    f,
                    "issue_agents {harness} ({mode}) up to {limit}, sorted by {sort}, {once_per}"
                )?;
                if let Some(base) = base {
                    write!(f, " off {base}")?;
                }
                if !labels.is_empty() {
                    write!(f, ", labels [{}]", labels.join(", "))?;
                }
                if !exclude_labels.is_empty() {
                    write!(f, ", excluding [{}]", exclude_labels.join(", "))?;
                }
                write!(f, ", prompt {} chars", prompt.chars().count())?;
                if !follow_ups.is_empty() {
                    write!(f, " (+{} follow-up)", follow_ups.len())?;
                }
                if *wait {
                    f.write_str(", waits to finish")?;
                }
            }
            Step::Notify { text } => write!(f, "notify \"{}\"", shorten(text, 60))?,
            Step::PrAgents {
                when,
                prompt,
                limit,
                idle_only,
                once_per,
                wait,
            } => {
                let target = if *idle_only { "idle agents" } else { "agents" };
                write!(
                    f,
                    "pr_agents when {when}, up to {limit} {target}, {once_per}, prompt {} chars",
                    prompt.chars().count()
                )?;
                if *wait {
                    f.write_str(", waits to finish")?;
                }
            }
            Step::PrCheck {
                requires,
                wait_seconds,
            } => {
                write!(f, "pr_check {}: {requires}", requires.name())?;
                if let Some(wait) = wait_seconds {
                    write!(
                        f,
                        ", waits up to {} while pending",
                        crate::schedule::format_duration(Duration::from_secs(*wait))
                    )?;
                }
            }
            Step::PrLand {
                method,
                bypass_queue,
                rounds,
                ci,
                greptile,
            } => pr::write_land(f, *method, *bypass_queue, *rounds, *ci, *greptile)?,
            Step::PromptAgent {
                target,
                prompt,
                idle_only,
                wait,
            } => {
                write!(
                    f,
                    "prompt_agent {target}, prompt {} chars",
                    prompt.chars().count()
                )?;
                if !*idle_only {
                    f.write_str(", even if busy")?;
                }
                if *wait {
                    f.write_str(", waits to finish")?;
                }
            }
            Step::Pull { branch } => write!(f, "pull {branch}")?,
            Step::RailPanel { cwd, panel } => {
                write!(
                    f,
                    "rail_panel {} \"{}\"",
                    panel.id,
                    shorten(&panel.title, 48)
                )?;
                if let Some(cwd) = cwd {
                    write!(f, " in {cwd}")?;
                }
            }
            Step::RailRemove { id, cwd } => {
                write!(f, "rail_remove {id}")?;
                if let Some(cwd) = cwd {
                    write!(f, " in {cwd}")?;
                }
            }
            Step::Run { name } => write!(f, "run worktree script {name}")?,
            Step::Sh { command } => write!(f, "sh `{}` (arbitrary command)", shorten(command, 60))?,
            Step::UsageCheck {
                provider,
                window,
                spare,
                max_used,
            } => {
                write!(f, "usage_check {provider}: {window} ")?;
                if *spare == 0 {
                    f.write_str("lasts until its reset at the current pace")?;
                } else {
                    write!(f, "keeps {spare}% spare at its reset at the current pace")?;
                }
                if let Some(used) = max_used {
                    write!(f, ", at most {used}% used")?;
                }
            }
            Step::Worktree { name, base } => {
                write!(f, "worktree {name}")?;
                if let Some(base) = base {
                    write!(f, " off {base}")?;
                }
            }
        }
        if let Some(timeout) = self.timeout {
            write!(f, ", timeout {}", crate::schedule::format_duration(timeout))?;
        }
        if !self.check {
            f.write_str(" · the script handles failure")?;
        }
        Ok(())
    }
}

impl Call {
    /// Every full text block a step's one-line summary shortens or leaves out,
    /// which a plan shows in full under it: commands, prompts, follow-ups, or
    /// notifications.
    pub fn full_texts(&self) -> Vec<(&'static str, &str)> {
        match &self.step {
            Step::Agent {
                prompt, follow_ups, ..
            }
            | Step::IssueAgents {
                prompt, follow_ups, ..
            } => {
                let mut texts = vec![("prompt", prompt.as_str())];
                for follow_up in follow_ups {
                    texts.push(("follow-up prompt", follow_up.as_str()));
                }
                texts
            }
            Step::ChatTask { task } => vec![("prompt", task.prompt.as_str())],
            Step::PrAgents { prompt, .. } | Step::PromptAgent { prompt, .. } => {
                vec![("prompt", prompt.as_str())]
            }
            Step::Notify { text } if shorten(text, 60) != *text => vec![("text", text.as_str())],
            Step::RailPanel { panel, .. } => rail_panel_full_texts(panel),
            Step::Sh { command } if shorten(command, 60) != *command => {
                vec![("command", command.as_str())]
            }
            _ => Vec::new(),
        }
    }
}

fn push_rail_action<'a>(
    out: &mut Vec<(&'static str, &'a str)>,
    action: &'a sheprd_chat_protocol::RailAction,
) {
    use sheprd_chat_protocol::RailAction;
    match action {
        RailAction::Draft { prompt } => out.push(("draft action", prompt.as_str())),
        RailAction::Send { prompt } => out.push(("send action", prompt.as_str())),
        RailAction::OpenUrl { url } => out.push(("open url", url.as_str())),
        RailAction::Copy { text } => out.push(("copy action", text.as_str())),
        RailAction::MergePullRequest { url } => out.push(("merge pull request", url.as_str())),
    }
}

fn rail_panel_full_texts(panel: &sheprd_chat_protocol::RailPanel) -> Vec<(&'static str, &str)> {
    use sheprd_chat_protocol::RailComponent;
    let mut texts = Vec::new();
    if shorten(&panel.title, 48) != panel.title {
        texts.push(("title", panel.title.as_str()));
    }
    for component in &panel.body {
        match component {
            RailComponent::Text { text, .. } => texts.push(("text", text.as_str())),
            RailComponent::Callout { title, text, .. } => {
                if let Some(title) = title {
                    texts.push(("callout title", title.as_str()));
                }
                texts.push(("callout", text.as_str()));
            }
            RailComponent::Actions { buttons } => {
                for button in buttons {
                    push_rail_action(&mut texts, &button.action);
                }
            }
            RailComponent::List { items, .. } => {
                for item in items {
                    if let Some(action) = &item.action {
                        push_rail_action(&mut texts, action);
                    }
                }
            }
            RailComponent::Kv { rows } => {
                for row in rows {
                    if let Some(url) = &row.url {
                        texts.push(("link", url.as_str()));
                    }
                }
            }
            _ => {}
        }
    }
    texts
}

/// The first line of `text`, at most `limit` characters.
fn shorten(text: &str, limit: usize) -> String {
    let line = text.lines().next().unwrap_or_default();
    if line.chars().count() <= limit && line.len() == text.len() {
        return line.to_owned();
    }
    let mut short = line.chars().take(limit).collect::<String>();
    short.push('…');
    short
}

/// What the runner reports for a step. A script sees only whether it
/// succeeded; the rest of the result reaches later steps as tokens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict<H> {
    Succeeded,
    Failed,
    /// The runner stops the run for its own reason: a cap, a cancel, or a
    /// call the approved plan does not have.
    Halt(H),
}

impl<H> Verdict<H> {
    pub(crate) fn to_table(&self, lua: &Lua, step: usize, kind: Kind) -> mlua::Result<Table> {
        let table = lua.create_table()?;
        table.raw_set("ok", matches!(self, Self::Succeeded))?;
        table.raw_set("log_tail", crate::tokens::log_tail(step))?;
        if kind == Kind::Agent {
            table.raw_set("run_id", crate::tokens::run_id(step))?;
        }
        Ok(table)
    }
}
