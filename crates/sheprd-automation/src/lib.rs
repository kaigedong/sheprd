//! Automation scripts for Sheprd: sandboxed Luau that declares triggers and
//! caps, and calls steps from a closed catalog. Steps are a script's only
//! effects, and what a script cannot know (the date, what a step printed)
//! reaches it only as tokens, so [`Plan::build`] can show every path it can
//! take before anyone approves it, and [`Walker`] keeps real runs on it.
//!
//! ```lua
//! sheprd.caps { agents_per_run = 1, tokens_per_day = 2_000_000, wall_time = "3h" }
//!
//! sheprd.at("03:00", { tz = "Europe/Paris" }, function(fire)
//!   pull("main")
//!   run("validation")
//!   agent { harness = "claude", prompt = "..." }
//! end)
//! ```

#[cfg(feature = "engine")]
mod args;
#[cfg(feature = "engine")]
mod caps;
#[cfg(feature = "client")]
mod chat_task;
#[cfg(feature = "client")]
mod display;
mod error;
#[cfg(feature = "engine")]
mod plan;
pub mod report;
pub mod samples;
#[cfg(feature = "engine")]
mod schedule;
#[cfg(feature = "engine")]
mod script;
#[cfg(feature = "client")]
mod source;
#[cfg(feature = "engine")]
mod step;
#[cfg(feature = "engine")]
mod tokens;
#[cfg(feature = "engine")]
mod vm;

#[cfg(feature = "engine")]
pub use caps::Caps;
#[cfg(feature = "client")]
pub use chat_task::{ChatTask, Watch};
#[cfg(feature = "client")]
pub use display::{invisible, visible};
#[cfg(feature = "engine")]
pub use error::{Budget, Problem, Refusal};
pub use error::{Error, Result};
#[cfg(feature = "engine")]
pub use plan::{Failure, MAX_PATHS, Plan, PlannedStep, TriggerPlan, Walker};
#[cfg(feature = "engine")]
pub use schedule::{
    ClockTime, CommitEvent, Cron, Days, Due, LATE_AFTER, PrEvent, PrScope, Schedule, Zone, due,
    format_duration, parse_duration,
};
#[cfg(feature = "engine")]
pub use script::{End, Script, Trigger};
#[cfg(feature = "client")]
pub use sheprd_chat_protocol::automation::chat_key;
#[cfg(feature = "client")]
pub use source::{MAX_SCRIPT_BYTES, Source};
#[cfg(feature = "engine")]
pub use step::{
    AgentMode, Call, Dedupe, IssueSort, Kind, MergeMethod, PrCheck, PrCondition, Step, UsageWindow,
    Verdict,
};
#[cfg(feature = "engine")]
pub use tokens::{
    BATCH_FIELDS, BatchValues, DATE, FILE_FIELDS, FileValues, ISSUE_FIELDS, IssueValues,
    PANE_FIELDS, PR_FIELDS, PaneValues, PrValues, REPO_FIELDS, RepoValues, Resolved, SPACE_FIELDS,
    SpaceValues, TIME, Values,
};
#[cfg(feature = "engine")]
pub use vm::Limits;

#[cfg(all(test, feature = "engine"))]
#[allow(clippy::unwrap_used)]
mod tests;
