//! The steps about pull requests: `pr_agents`, `pr_check` and `pr_land`.

use super::{
    Call, Dedupe, MAX_FANOUT_LIMIT, MAX_STEP_TIMEOUT, MergeMethod, PrCheck, PrCondition, Step,
};
use crate::args::{Site, Text};
use mlua::{Table, Value};
use std::{fmt, time::Duration};

/// How often `pr_land` prompts the agent unless the script says.
const DEFAULT_ROUNDS: u32 = 6;

pub(super) fn read_check(site: Site, first: Value, second: Value) -> mlua::Result<Call> {
    let text = site.text(first, Text::name("requirement"))?;
    let requires = PrCheck::parse(&text).ok_or_else(|| {
        site.refuse(crate::Problem::Range {
            field: "requirement",
            range: "`no_conflicts`, `ci_passed`, `greptile_5`, or `approved`",
        })
    })?;
    let (check, timeout, wait) = match second {
        Value::Nil => (true, None, None),
        Value::Table(table) => {
            site.only(&table, &["wait", "check", "timeout"])?;
            let (check, timeout) = super::options(site, &table)?;
            let wait = site.optional_duration(
                &table,
                "wait",
                Duration::from_secs(1),
                MAX_STEP_TIMEOUT,
                "between 1s and 1d",
            )?;
            (check, timeout, wait)
        }
        _ => {
            return Err(site.refuse(crate::Problem::Type {
                field: "options",
                expected: "a table such as { wait = \"30m\", check = false }",
            }));
        }
    };
    Ok(Call {
        step: Step::PrCheck {
            requires,
            wait_seconds: wait.map(|wait| wait.as_secs()),
        },
        check,
        timeout,
    })
}

pub(super) fn read_agents(site: Site, table: &Table) -> mlua::Result<Step> {
    site.only(
        table,
        &[
            "when",
            "prompt",
            "limit",
            "idle_only",
            "once_per",
            "wait",
            "check",
            "timeout",
        ],
    )?;
    let when_text = site.required_text(table, Text::name("when"))?;
    let when = PrCondition::parse(&when_text).ok_or_else(|| {
        site.refuse(crate::Problem::Range {
            field: "when",
            range: "`greptile_below_5`, `ci_failed`, `changes_requested`, `conflicts`, or `any`",
        })
    })?;
    let limit = site
        .optional_whole(table, "limit", 1, MAX_FANOUT_LIMIT, "1 to 16")?
        .unwrap_or(4) as u32;
    let default_once = match when {
        PrCondition::GreptileBelow5 => Dedupe::Review,
        _ => Dedupe::Commit,
    };
    let once_per = match site.optional_text(table, Text::name("once_per"))? {
        None => default_once,
        Some(text) => Dedupe::parse_pr(&text).ok_or_else(|| {
            site.refuse(crate::Problem::Range {
                field: "once_per",
                range: "`commit`, `review`, or `none`",
            })
        })?,
    };
    Ok(Step::PrAgents {
        when,
        prompt: site.required_text(table, Text::body("prompt", 64 * 1024))?,
        limit,
        idle_only: site.optional_bool(table, "idle_only")?.unwrap_or(true),
        once_per,
        wait: site.optional_bool(table, "wait")?.unwrap_or(false),
    })
}

pub(super) fn read_land(site: Site, table: &Table) -> mlua::Result<Step> {
    site.only(
        table,
        &[
            "method",
            "bypass_queue",
            "rounds",
            "ci",
            "greptile",
            "check",
            "timeout",
        ],
    )?;
    let method = match site.optional_text(table, Text::name("method"))? {
        None => MergeMethod::default(),
        Some(text) => MergeMethod::parse(&text).ok_or_else(|| {
            site.refuse(crate::Problem::Range {
                field: "method",
                range: "`merge`, `squash`, or `rebase`",
            })
        })?,
    };
    Ok(Step::PrLand {
        method,
        bypass_queue: site.optional_bool(table, "bypass_queue")?.unwrap_or(false),
        rounds: site
            .optional_whole(table, "rounds", 0, MAX_FANOUT_LIMIT, "0 to 16")?
            .map_or(DEFAULT_ROUNDS, |rounds| rounds as u32),
        ci: site.optional_bool(table, "ci")?.unwrap_or(true),
        greptile: site.optional_bool(table, "greptile")?.unwrap_or(true),
    })
}

/// Everything `pr_land` will do, as the plan shows it before approval.
pub(super) fn write_land(
    f: &mut fmt::Formatter<'_>,
    method: MergeMethod,
    bypass_queue: bool,
    rounds: u32,
    ci: bool,
    greptile: bool,
) -> fmt::Result {
    f.write_str("pr_land: waits for no conflicts")?;
    if ci {
        f.write_str(", CI")?;
    }
    if greptile {
        f.write_str(", Greptile 5/5")?;
    }
    match rounds {
        0 => f.write_str(", prompts no agent")?,
        1 => f.write_str(", prompts the PR's agent at most once to fix it")?,
        _ => write!(f, ", prompts the PR's agent up to {rounds} times to fix it")?,
    }
    write!(f, ", then MERGES the PR ({method}")?;
    if bypass_queue {
        f.write_str(", as admin past the merge queue and branch rules")?;
    }
    f.write_str(")")
}
