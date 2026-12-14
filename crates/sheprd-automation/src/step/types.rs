//! Closed option enums for automation steps.

use serde::Serialize;
use std::fmt;

/// How an automation starts an agent: a terminal CLI or a native Sheprd chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentMode {
    Chat,
    #[default]
    Terminal,
}

impl AgentMode {
    pub fn is_terminal(&self) -> bool {
        *self == Self::Terminal
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "chat" => Some(Self::Chat),
            "terminal" => Some(Self::Terminal),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Terminal => "terminal",
        }
    }
}

impl fmt::Display for AgentMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Which open pull requests `pr_agents` targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PrCondition {
    // keep-sorted start
    Any,
    ChangesRequested,
    CiFailed,
    Conflicts,
    GreptileBelow5,
    // keep-sorted end
}

impl PrCondition {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "any" => Some(Self::Any),
            "changes_requested" => Some(Self::ChangesRequested),
            "ci_failed" => Some(Self::CiFailed),
            "conflicts" => Some(Self::Conflicts),
            "greptile_below_5" => Some(Self::GreptileBelow5),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::ChangesRequested => "changes_requested",
            Self::CiFailed => "ci_failed",
            Self::Conflicts => "conflicts",
            Self::GreptileBelow5 => "greptile_below_5",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::Any => "any open PR",
            Self::ChangesRequested => "changes requested",
            Self::CiFailed => "CI failed",
            Self::Conflicts => "merge conflicts",
            Self::GreptileBelow5 => "Greptile below 5/5",
        }
    }
}

impl fmt::Display for PrCondition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.summary())
    }
}

/// What `pr_check` asks of the pull request a `for_each = "pr"` pass is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PrCheck {
    // keep-sorted start
    Approved,
    CiPassed,
    Greptile5,
    NoConflicts,
    // keep-sorted end
}

impl PrCheck {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "approved" => Some(Self::Approved),
            "ci_passed" => Some(Self::CiPassed),
            "greptile_5" => Some(Self::Greptile5),
            "no_conflicts" => Some(Self::NoConflicts),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::CiPassed => "ci_passed",
            Self::Greptile5 => "greptile_5",
            Self::NoConflicts => "no_conflicts",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::Approved => "approved by a reviewer",
            Self::CiPassed => "CI passed",
            Self::Greptile5 => "Greptile 5/5",
            Self::NoConflicts => "no merge conflicts",
        }
    }
}

impl fmt::Display for PrCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.summary())
    }
}

/// How `pr_land` merges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    // keep-sorted start
    #[default]
    Merge,
    Rebase,
    Squash,
    // keep-sorted end
}

impl MergeMethod {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "merge" => Some(Self::Merge),
            "rebase" => Some(Self::Rebase),
            "squash" => Some(Self::Squash),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Rebase => "rebase",
            Self::Squash => "squash",
        }
    }
}

impl fmt::Display for MergeMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Cross-run deduplication scope for `pr_agents` and `issue_agents`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Dedupe {
    // keep-sorted start
    Commit,
    Issue,
    None,
    Review,
    // keep-sorted end
}

impl Dedupe {
    pub fn parse_pr(text: &str) -> Option<Self> {
        match text {
            "commit" => Some(Self::Commit),
            "review" => Some(Self::Review),
            "none" => Some(Self::None),
            _ => None,
        }
    }

    pub fn parse_issue(text: &str) -> Option<Self> {
        match text {
            "issue" => Some(Self::Issue),
            "none" => Some(Self::None),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Commit => "commit",
            Self::Issue => "issue",
            Self::None => "none",
            Self::Review => "review",
        }
    }
}

impl fmt::Display for Dedupe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Commit => f.write_str("once per commit"),
            Self::Issue => f.write_str("once per issue"),
            Self::None => f.write_str("every run"),
            Self::Review => f.write_str("once per review"),
        }
    }
}

/// How `issue_agents` orders open issues before selecting up to `limit`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueSort {
    // keep-sorted start
    #[default]
    Importance,
    MostCommented,
    Newest,
    Oldest,
    // keep-sorted end
}

impl IssueSort {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "importance" => Some(Self::Importance),
            "most_commented" => Some(Self::MostCommented),
            "newest" => Some(Self::Newest),
            "oldest" => Some(Self::Oldest),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Importance => "importance",
            Self::MostCommented => "most_commented",
            Self::Newest => "newest",
            Self::Oldest => "oldest",
        }
    }
}

impl fmt::Display for IssueSort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Which of a provider's limit windows `usage_check` judges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageWindow {
    // keep-sorted start
    /// Every window the provider reports, each of which must pass.
    #[default]
    All,
    Daily,
    Monthly,
    Session,
    Weekly,
    // keep-sorted end
}

impl UsageWindow {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "all" => Some(Self::All),
            "daily" => Some(Self::Daily),
            "monthly" => Some(Self::Monthly),
            "session" => Some(Self::Session),
            "weekly" => Some(Self::Weekly),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Daily => "daily",
            Self::Monthly => "monthly",
            Self::Session => "session",
            Self::Weekly => "weekly",
        }
    }
}

impl fmt::Display for UsageWindow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::All => f.write_str("every window"),
            other => write!(f, "the {} window", other.name()),
        }
    }
}
